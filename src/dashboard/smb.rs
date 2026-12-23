use std::collections::HashSet;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc::{self, Receiver, Sender}};
use std::thread;

use smb2::{SmbClient, Tree};

use super::helpers::{format_bytes, join_path, local_name, parent_path};

#[derive(Clone, Debug)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub is_directory: bool,
    pub modified: u64,
}

#[derive(Clone, Copy, Debug)]
pub struct DiskUsage {
    pub total_bytes: u64,
    pub free_bytes: u64,
}

#[derive(Clone, PartialEq, Eq)]
pub struct ConnectionConfig {
    pub server: String,
    pub share: String,
    pub domain: String,
    pub username: String,
    pub password: String,
}

pub struct SmbWorker {
    commands: Sender<WorkerCommand>,
}

enum WorkerCommand {
    Run {
        config: ConnectionConfig,
        operation: Operation,
        control: Option<TransferControl>,
        reply: Sender<Reply>,
    },
    Disconnect,
}

impl SmbWorker {
    pub fn new() -> Self {
        let (commands, command_rx) = mpsc::channel();
        thread::Builder::new()
            .name("glitch-samba-smb-worker".into())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    return;
                };
                let mut session: Option<(ConnectionConfig, SmbClient, Tree)> = None;
                while let Ok(command) = command_rx.recv() {
                    match command {
                        WorkerCommand::Disconnect => session = None,
                        WorkerCommand::Run {
                            config,
                            operation,
                            control,
                            reply: reply_tx,
                        } => {
                            if session
                                .as_ref()
                                .is_none_or(|(current, _, _)| current != &config)
                            {
                                session = None;
                                let connected = runtime.block_on(async {
                                    crate::auth::authentication::connect_share_to(
                                        config.server.trim(),
                                        config.share.trim(),
                                        config.domain.trim(),
                                        config.username.trim(),
                                        &config.password,
                                    )
                                    .await
                                    .map_err(|error| error.to_string())
                                });
                                match connected {
                                    Ok((client, tree)) => {
                                        session = Some((config.clone(), client, tree));
                                    }
                                    Err(error) => {
                                        let _ = reply_tx.send(Reply::Error(error));
                                        continue;
                                    }
                                }
                            }

                            let result = if let Some((_, client, tree)) = &mut session {
                                runtime.block_on(run_connected(client, tree, operation, control))
                            } else {
                                Err("SMB session is not connected.".into())
                            };
                            if result.is_err() {
                                session = None;
                            }
                            let response = result.unwrap_or_else(Reply::Error);
                            let _ = reply_tx.send(response);
                        }
                    }
                }
            })
            .expect("could not start SMB worker thread");
        Self { commands }
    }

    pub fn submit(
        &self,
        config: ConnectionConfig,
        operation: Operation,
        control: Option<TransferControl>,
    ) -> Receiver<Reply> {
        let (reply_tx, reply_rx) = mpsc::channel();
        let command = WorkerCommand::Run {
            config,
            operation,
            control,
            reply: reply_tx.clone(),
        };
        if self.commands.send(command).is_err() {
            let _ = reply_tx.send(Reply::Error("SMB worker is unavailable.".into()));
        }
        reply_rx
    }

    pub fn disconnect(&self) {
        let _ = self.commands.send(WorkerCommand::Disconnect);
    }
}

#[derive(Clone)]
pub enum Operation {
    List {
        path: String,
        fetch_disk_usage: bool,
    },
    CreateFile {
        parent: String,
        name: String,
    },
    CreateFolder {
        parent: String,
        name: String,
    },
    UploadItems {
        parent: String,
        sources: Vec<PathBuf>,
        transfer_id: u64,
    },
    DownloadFile {
        path: String,
        dest: PathBuf,
        transfer_id: u64,
    },
    ReadFile(String),
    SaveFile {
        path: String,
        contents: String,
    },
    Delete {
        path: String,
        is_directory: bool,
    },
    Rename {
        path: String,
        new_name: String,
    },
}

pub struct PixelImage {
    pub width: usize,
    pub height: usize,
    pub rgba: Vec<u8>,
}

pub enum Reply {
    Listing {
        path: String,
        entries: Vec<Entry>,
        disk_usage: Option<DiskUsage>,
        message: Option<String>,
    },
    FileLoaded {
        path: String,
        contents: String,
    },
    FileSaved {
        path: String,
        entries: Vec<Entry>,
        disk_usage: Option<DiskUsage>,
    },
    ImageLoaded {
        path: String,
        image: PixelImage,
        size: u64,
    },
    PdfLoaded {
        path: String,
        pages: Vec<PixelImage>,
        total_pages: usize,
        size: u64,
    },
    UnsupportedPreview {
        path: String,
        size: u64,
    },
    Downloaded {
        name: String,
        dest: PathBuf,
        bytes: u64,
    },
    TransferCancelled,
    Error(String),
}

#[derive(Clone, Debug)]
pub struct TransferProgress {
    pub current_name: String,
    pub completed_bytes: u64,
    pub total_bytes: u64,
}

#[derive(Clone)]
pub struct TransferControl {
    pub cancel: Arc<AtomicBool>,
    pub progress: Sender<TransferProgress>,
    pub completed_uploads: Arc<Mutex<HashSet<String>>>,
}

impl TransferControl {
    fn send_progress(&self, name: &str, completed_bytes: u64, total_bytes: u64) {
        let _ = self.progress.send(TransferProgress {
            current_name: name.to_owned(),
            completed_bytes,
            total_bytes,
        });
    }

    fn is_cancelled(&self) -> bool {
        self.cancel.load(Ordering::Relaxed)
    }
}

pub async fn run_connected(
    mut client: &mut SmbClient,
    mut tree: &mut Tree,
    operation: Operation,
    control: Option<TransferControl>,
) -> Result<Reply, String> {
    match operation {
        Operation::List {
            path,
            fetch_disk_usage,
        } => {
            let message = None;
            listing(&mut client, &mut tree, path, message, fetch_disk_usage).await
        }
        Operation::CreateFile { parent, name } => {
            let path = join_path(&parent, &name);
            client
                .write_file_compound_exclusive(&tree, &path, b"")
                .await
                .map_err(|error| error.to_string())?;
            listing(
                &mut client,
                &mut tree,
                parent,
                Some(format!("Created file \"{name}\".")),
                true,
            )
            .await
        }
        Operation::CreateFolder { parent, name } => {
            let path = join_path(&parent, &name);
            client
                .create_directory(&tree, &path)
                .await
                .map_err(|error| error.to_string())?;
            listing(
                &mut client,
                &mut tree,
                parent,
                Some(format!("Created folder \"{name}\".")),
                true,
            )
            .await
        }
        Operation::UploadItems {
            parent,
            sources,
            transfer_id,
        } => {
            let mut uploaded_files = 0usize;
            let mut uploaded_folders = 0usize;
            let mut total_bytes = 0u64;
            let mut upload_jobs = Vec::new();
            let mut remote_folders = Vec::new();
            let mut single_label: Option<String> = None;

            for source in &sources {
                let meta = fs::metadata(source)
                    .map_err(|error| format!("Cannot read {}: {error}", source.display()))?;
                let name = local_name(source)?;
                if single_label.is_none() && sources.len() == 1 {
                    single_label = Some(name.clone());
                }

                if meta.is_dir() {
                    let remote_root = join_path(&parent, &name);
                    collect_upload_tree(
                        source,
                        &remote_root,
                        &mut remote_folders,
                        &mut upload_jobs,
                    )?;
                    uploaded_folders += 1;
                } else if meta.is_file() {
                    let remote_path = join_path(&parent, &name);
                    upload_jobs.push((source.clone(), remote_path, meta.len()));
                }
            }

            for folder in &remote_folders {
                ensure_remote_directory(&mut client, &mut tree, folder).await?;
            }
            let all_bytes: u64 = upload_jobs.iter().map(|(_, _, size)| *size).sum();
            let mut completed_bytes = 0u64;
            for (source, remote_path, file_size) in upload_jobs {
                if control.as_ref().is_some_and(TransferControl::is_cancelled) {
                    return Ok(Reply::TransferCancelled);
                }
                let current_name = source
                    .file_name()
                    .unwrap_or_default()
                    .to_string_lossy()
                    .into_owned();
                let Some(written) = upload_file(
                    &mut client,
                    &mut tree,
                    &source,
                    &remote_path,
                    transfer_id,
                    completed_bytes,
                    all_bytes,
                    file_size,
                    control.as_ref(),
                    &current_name,
                )
                .await?
                else {
                    return Ok(Reply::TransferCancelled);
                };
                total_bytes += written;
                completed_bytes += file_size;
                uploaded_files += 1;
            }

            let summary = if let Some(name) = single_label {
                if uploaded_folders == 1 {
                    format!(
                        "Uploaded folder \"{name}\" ({uploaded_files} {}, {}).",
                        if uploaded_files == 1 { "file" } else { "files" },
                        format_bytes(total_bytes)
                    )
                } else {
                    format!("Uploaded \"{name}\" ({}).", format_bytes(total_bytes))
                }
            } else {
                format!(
                    "Uploaded {uploaded_files} {} ({}).",
                    if uploaded_files == 1 { "file" } else { "files" },
                    format_bytes(total_bytes)
                )
            };

            listing(&mut client, &mut tree, parent, Some(summary), true).await
        }
        Operation::DownloadFile {
            path,
            dest,
            transfer_id,
        } => {
            let name = super::helpers::file_name_from_path(&path).to_owned();
            let metadata = client
                .stat(&mut tree, &path)
                .await
                .map_err(|error| error.to_string())?;
            let bytes = download_file(
                &mut client,
                &tree,
                &path,
                &dest,
                transfer_id,
                metadata.size,
                control.as_ref(),
                &name,
            )
            .await?;
            match bytes {
                Some(bytes) => Ok(Reply::Downloaded { name, dest, bytes }),
                None => Ok(Reply::TransferCancelled),
            }
        }
        Operation::ReadFile(path) => {
            const MAX_PREVIEW_FILE_SIZE: u64 = 64 * 1024 * 1024;
            // This compound request gets the file data and its size in one
            // SMB round trip, avoiding a separate stat for common small files.
            let (mut data, metadata) = client
                .read_file_compound_with_info(&mut tree, &path)
                .await
                .map_err(|error| error.to_string())?;
            if metadata.size > MAX_PREVIEW_FILE_SIZE {
                return Ok(Reply::UnsupportedPreview {
                    path,
                    size: metadata.size,
                });
            }
            if metadata.size > data.len() as u64 {
                data = client
                    .read_file(&mut tree, &path)
                    .await
                    .map_err(|error| error.to_string())?;
            }
            preview_file(path, data)
        }
        Operation::SaveFile { path, contents } => {
            client
                .write_file_compound(&tree, &path, contents.as_bytes())
                .await
                .map_err(|error| error.to_string())?;
            let entries = fetch_entries(&mut client, &mut tree, &parent_path(&path)).await?;
            let disk_usage = fetch_disk_usage_opt(&mut client, &mut tree).await;
            Ok(Reply::FileSaved {
                path,
                entries,
                disk_usage,
            })
        }
        Operation::Delete { path, is_directory } => {
            let name = super::helpers::file_name_from_path(&path).to_owned();
            if is_directory {
                client
                    .delete_directory(&tree, &path)
                    .await
                    .map_err(|error| error.to_string())?;
            } else {
                client
                    .delete_file(&tree, &path)
                    .await
                    .map_err(|error| error.to_string())?;
            }
            listing(
                &mut client,
                &mut tree,
                parent_path(&path),
                Some(format!("Deleted \"{name}\".")),
                true,
            )
            .await
        }
        Operation::Rename { path, new_name } => {
            let renamed = join_path(&parent_path(&path), &new_name);
            client
                .rename(&tree, &path, &renamed)
                .await
                .map_err(|error| error.to_string())?;
            listing(
                &mut client,
                &mut tree,
                parent_path(&path),
                Some(format!("Renamed to \"{new_name}\".")),
                false,
            )
            .await
        }
    }
}

fn preview_file(path: String, data: Vec<u8>) -> Result<Reply, String> {
    let size = data.len() as u64;
    let is_pdf = path.to_ascii_lowercase().ends_with(".pdf") || data.starts_with(b"%PDF-");
    if is_pdf {
        let pdf = hayro::hayro_syntax::Pdf::new(data)
            .map_err(|error| format!("Could not open PDF: {error:?}"))?;
        let total_pages = pdf.pages().len();
        if total_pages == 0 {
            return Err("This PDF has no pages.".into());
        }
        const MAX_PAGES: usize = 20;
        let cache = hayro::RenderCache::new();
        let interpreter_settings = hayro::hayro_interpret::InterpreterSettings::default();
        let render_settings = hayro::RenderSettings::default();
        let pixmap_settings = hayro::PixmapSettings {
            x_scale: 1.5,
            y_scale: 1.5,
            bg_color: hayro::vello_cpu::color::palette::css::WHITE,
        };
        let mut pages = Vec::new();
        for page in pdf.pages().iter().take(MAX_PAGES) {
            let png = hayro::render(
                page,
                &cache,
                &interpreter_settings,
                &render_settings,
                &pixmap_settings,
            )
            .into_png()
            .map_err(|error| format!("Could not render PDF page: {error:?}"))?;
            let image = image::load_from_memory(&png)
                .map_err(|error| format!("Could not decode rendered PDF page: {error}"))?;
            pages.push(pixel_image(image));
        }
        return Ok(Reply::PdfLoaded {
            path,
            pages,
            total_pages,
            size,
        });
    }

    if image::guess_format(&data).is_ok() {
        let mut limits = image::Limits::default();
        limits.max_image_width = Some(4_096);
        limits.max_image_height = Some(4_096);
        limits.max_alloc = Some(128 * 1024 * 1024);
        let mut reader = image::ImageReader::new(std::io::Cursor::new(data))
            .with_guessed_format()
            .map_err(|error| format!("Could not inspect image: {error}"))?;
        reader.limits(limits);
        let image = reader
            .decode()
            .map_err(|error| format!("Could not decode image: {error}"))?;
        // Keep preview textures bounded. The source can be a full-resolution
        // camera image, while the preview window is only a fraction of that.
        let image = image.thumbnail(2_400, 2_400);
        return Ok(Reply::ImageLoaded {
            path,
            image: pixel_image(image),
            size,
        });
    }

    match String::from_utf8(data) {
        Ok(contents) => Ok(Reply::FileLoaded { path, contents }),
        Err(_) => Ok(Reply::UnsupportedPreview { path, size }),
    }
}

fn pixel_image(image: image::DynamicImage) -> PixelImage {
    let rgba = image.to_rgba8();
    let (width, height) = rgba.dimensions();
    PixelImage {
        width: width as usize,
        height: height as usize,
        rgba: rgba.into_raw(),
    }
}

async fn upload_file(
    client: &mut smb2::SmbClient,
    tree: &mut smb2::Tree,
    local_path: &Path,
    remote_path: &str,
    transfer_id: u64,
    completed_before: u64,
    total_bytes: u64,
    file_size: u64,
    control: Option<&TransferControl>,
    display_name: &str,
) -> Result<Option<u64>, String> {
    let mut local_file = File::open(local_path)
        .map_err(|error| format!("Cannot open {}: {error}", local_path.display()))?;
    let temporary_path = upload_temp_path(remote_path, transfer_id);
    let existing_temp = client
        .stat(tree, &temporary_path)
        .await
        .ok()
        .map(|info| info.size);
    if let Ok(existing_target) = client.stat(tree, remote_path).await {
        let is_completed_by_this_transfer = control.is_some_and(|control| {
            control
                .completed_uploads
                .lock()
                .is_ok_and(|completed| completed.contains(remote_path))
        });
        if is_completed_by_this_transfer && existing_target.size == file_size {
            if let Some(control) = control {
                control.send_progress(display_name, completed_before + file_size, total_bytes);
            }
            return Ok(Some(file_size));
        }
        return Err(format!(
            "A remote file named \"{}\" already exists.",
            super::helpers::file_name_from_path(remote_path)
        ));
    }
    let mut writer = if let Some(offset) = existing_temp.filter(|size| *size <= file_size) {
        client
            .create_file_writer_at(tree, &temporary_path, offset)
            .await
            .map_err(|error| error.to_string())?
    } else {
        if existing_temp.is_some() {
            client
                .delete_file(tree, &temporary_path)
                .await
                .map_err(|error| error.to_string())?;
        }
        client
            .create_file_writer_exclusive(tree, &temporary_path)
            .await
            .map_err(|error| error.to_string())?
    };
    let offset = existing_temp.unwrap_or(0).min(file_size);
    local_file
        .seek(SeekFrom::Start(offset))
        .map_err(|error| error.to_string())?;
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut bytes = offset;
    if let Some(control) = control {
        control.send_progress(display_name, completed_before + bytes, total_bytes);
    }
    loop {
        if control.is_some_and(TransferControl::is_cancelled) {
            writer
                .flush_checkpoint()
                .await
                .map_err(|error| error.to_string())?;
            writer.abort().await.map_err(|error| error.to_string())?;
            return Ok(None);
        }
        let count = local_file
            .read(&mut buffer)
            .map_err(|error| format!("Cannot read {}: {error}", local_path.display()))?;
        if count == 0 {
            break;
        }
        writer
            .write_chunk(&buffer[..count])
            .await
            .map_err(|error| error.to_string())?;
        bytes += count as u64;
        if let Some(control) = control {
            control.send_progress(display_name, completed_before + bytes, total_bytes);
        }
    }
    writer.finish().await.map_err(|error| error.to_string())?;
    client
        .rename(tree, &temporary_path, remote_path)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(control) = control {
        if let Ok(mut completed) = control.completed_uploads.lock() {
            completed.insert(remote_path.to_owned());
        }
    }
    Ok(Some(bytes))
}

fn upload_temp_path(remote_path: &str, transfer_id: u64) -> String {
    let parent = parent_path(remote_path);
    let name = super::helpers::file_name_from_path(remote_path);
    join_path(&parent, &format!(".{name}.glitch-samba-{transfer_id}.part"))
}

fn collect_upload_tree(
    local_root: &Path,
    remote_root: &str,
    folders: &mut Vec<String>,
    files: &mut Vec<(PathBuf, String, u64)>,
) -> Result<(), String> {
    let mut stack = vec![(local_root.to_owned(), remote_root.to_owned())];
    folders.push(remote_root.to_owned());
    while let Some((local_dir, remote_dir)) = stack.pop() {
        let children = fs::read_dir(&local_dir)
            .map_err(|error| format!("Cannot read {}: {error}", local_dir.display()))?;
        for child in children {
            let child = child.map_err(|error| error.to_string())?;
            let kind = child.file_type().map_err(|error| error.to_string())?;
            let local_child = child.path();
            let remote_child = join_path(&remote_dir, &local_name(&local_child)?);
            if kind.is_dir() {
                folders.push(remote_child.clone());
                stack.push((local_child, remote_child));
            } else if kind.is_file() {
                let size = child.metadata().map_err(|error| error.to_string())?.len();
                files.push((local_child, remote_child, size));
            }
        }
    }
    Ok(())
}

async fn download_file(
    client: &mut smb2::SmbClient,
    tree: &smb2::Tree,
    remote_path: &str,
    dest: &Path,
    transfer_id: u64,
    total_bytes: u64,
    control: Option<&TransferControl>,
    display_name: &str,
) -> Result<Option<u64>, String> {
    let dest_name = dest.file_name().unwrap_or_default().to_string_lossy();
    let partial = dest.with_file_name(format!(".{dest_name}.glitch-samba-{transfer_id}.part"));
    let mut output = std::fs::OpenOptions::new()
        .create(true)
        .read(true)
        .write(true)
        .open(&partial)
        .map_err(|error| format!("Could not create {}: {error}", partial.display()))?;
    let mut offset = output
        .metadata()
        .map_err(|error| error.to_string())?
        .len()
        .min(total_bytes);
    output.set_len(offset).map_err(|error| error.to_string())?;
    output
        .seek(SeekFrom::Start(offset))
        .map_err(|error| error.to_string())?;

    let reader = client
        .open_file_reader(tree, remote_path)
        .await
        .map_err(|error| error.to_string())?;
    if let Some(control) = control {
        control.send_progress(display_name, offset, total_bytes);
    }
    while offset < total_bytes {
        if control.is_some_and(TransferControl::is_cancelled) {
            reader.close().await.map_err(|error| error.to_string())?;
            return Ok(None);
        }
        let chunk = reader
            .read_at(offset, (1024 * 1024) as u64)
            .await
            .map_err(|error| error.to_string())?;
        if chunk.is_empty() {
            break;
        }
        output
            .write_all(&chunk)
            .map_err(|error| format!("Could not write {}: {error}", partial.display()))?;
        offset += chunk.len() as u64;
        if let Some(control) = control {
            control.send_progress(display_name, offset, total_bytes);
        }
    }
    reader.close().await.map_err(|error| error.to_string())?;
    output.flush().map_err(|error| error.to_string())?;
    if offset != total_bytes {
        return Err(format!(
            "Download ended early at {} of {} bytes.",
            format_bytes(offset),
            format_bytes(total_bytes)
        ));
    }
    drop(output);
    fs::rename(&partial, dest)
        .map_err(|error| format!("Could not finish download to {}: {error}", dest.display()))?;
    Ok(Some(offset))
}

async fn ensure_remote_directory(
    client: &mut smb2::SmbClient,
    tree: &mut smb2::Tree,
    remote_path: &str,
) -> Result<(), String> {
    if let Err(create_error) = client.create_directory(tree, remote_path).await {
        if client.list_directory(tree, remote_path).await.is_err() {
            return Err(create_error.to_string());
        }
    }
    Ok(())
}

async fn fetch_entries(
    client: &mut smb2::SmbClient,
    tree: &mut smb2::Tree,
    path: &str,
) -> Result<Vec<Entry>, String> {
    let raw_entries = client
        .list_directory(tree, path)
        .await
        .map_err(|error| error.to_string())?;
    Ok(raw_entries
        .into_iter()
        .filter(|entry| entry.name != "." && entry.name != "..")
        .map(|entry| Entry {
            name: entry.name,
            size: entry.size,
            is_directory: entry.is_directory,
            modified: entry.modified.0,
        })
        .collect())
}

async fn fetch_disk_usage_opt(
    client: &mut smb2::SmbClient,
    tree: &mut smb2::Tree,
) -> Option<DiskUsage> {
    client.fs_info(tree).await.ok().map(|info| DiskUsage {
        total_bytes: info.total_bytes,
        free_bytes: info.free_bytes,
    })
}

async fn listing(
    client: &mut smb2::SmbClient,
    tree: &mut smb2::Tree,
    path: String,
    message: Option<String>,
    fetch_disk_usage: bool,
) -> Result<Reply, String> {
    let entries = fetch_entries(client, tree, &path).await?;
    let disk_usage = if fetch_disk_usage {
        fetch_disk_usage_opt(client, tree).await
    } else {
        None
    };
    Ok(Reply::Listing {
        path,
        entries,
        disk_usage,
        message,
    })
}
