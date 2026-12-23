use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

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

#[derive(Clone)]
pub struct ConnectionConfig {
    pub server: String,
    pub share: String,
    pub domain: String,
    pub username: String,
    pub password: String,
}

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
    },
    DownloadFile {
        path: String,
        dest: PathBuf,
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
    Error(String),
}

pub async fn run_operation(
    config: &ConnectionConfig,
    operation: Operation,
) -> Result<Reply, String> {
    let (mut client, mut tree) = crate::auth::authentication::connect_share_to(
        config.server.trim(),
        config.share.trim(),
        config.domain.trim(),
        config.username.trim(),
        &config.password,
    )
    .await
    .map_err(|error| error.to_string())?;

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
        Operation::UploadItems { parent, sources } => {
            let mut uploaded_files = 0usize;
            let mut uploaded_folders = 0usize;
            let mut total_bytes = 0u64;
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
                    ensure_remote_directory(&mut client, &mut tree, &remote_root).await?;
                    let mut stack = vec![(source.clone(), remote_root)];
                    while let Some((local_dir, remote_dir)) = stack.pop() {
                        let children = fs::read_dir(&local_dir).map_err(|error| {
                            format!("Cannot read {}: {error}", local_dir.display())
                        })?;
                        for child in children {
                            let child = child.map_err(|error| error.to_string())?;
                            let kind = child.file_type().map_err(|error| error.to_string())?;
                            let local_child = child.path();
                            let child_name = local_name(&local_child)?;
                            let remote_child = join_path(&remote_dir, &child_name);

                            if kind.is_dir() {
                                ensure_remote_directory(&mut client, &mut tree, &remote_child)
                                    .await?;
                                stack.push((local_child, remote_child));
                            } else if kind.is_file() {
                                total_bytes +=
                                    upload_file(&mut client, &tree, &local_child, &remote_child)
                                        .await?;
                                uploaded_files += 1;
                            }
                        }
                    }
                    uploaded_folders += 1;
                } else if meta.is_file() {
                    let remote_path = join_path(&parent, &name);
                    total_bytes += upload_file(&mut client, &tree, source, &remote_path).await?;
                    uploaded_files += 1;
                }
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
        Operation::DownloadFile { path, dest } => {
            let data = client
                .read_file(&mut tree, &path)
                .await
                .map_err(|error| error.to_string())?;
            let bytes = data.len() as u64;
            let mut file = File::create(&dest)
                .map_err(|error| format!("Could not create {}: {error}", dest.display()))?;
            file.write_all(&data)
                .map_err(|error| format!("Could not write {}: {error}", dest.display()))?;
            let name = super::helpers::file_name_from_path(&path).to_owned();
            Ok(Reply::Downloaded { name, dest, bytes })
        }
        Operation::ReadFile(path) => {
            const MAX_PREVIEW_FILE_SIZE: u64 = 64 * 1024 * 1024;
            let metadata = client
                .stat(&mut tree, &path)
                .await
                .map_err(|error| error.to_string())?;
            if metadata.size > MAX_PREVIEW_FILE_SIZE {
                return Ok(Reply::UnsupportedPreview {
                    path,
                    size: metadata.size,
                });
            }
            let data = client
                .read_file(&mut tree, &path)
                .await
                .map_err(|error| error.to_string())?;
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
    tree: &smb2::Tree,
    local_path: &Path,
    remote_path: &str,
) -> Result<u64, String> {
    let mut local_file = File::open(local_path)
        .map_err(|error| format!("Cannot open {}: {error}", local_path.display()))?;
    let mut writer = client
        .create_file_writer_exclusive(tree, remote_path)
        .await
        .map_err(|error| error.to_string())?;
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut bytes = 0u64;
    loop {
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
    }
    writer.finish().await.map_err(|error| error.to_string())?;
    Ok(bytes)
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
