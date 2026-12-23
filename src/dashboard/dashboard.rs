use std::sync::mpsc::{self, Receiver};
use std::{fs, io::Read, path::PathBuf};

#[derive(Clone)]
struct Entry {
    name: String,
    size: u64,
    is_directory: bool,
}

enum Operation {
    List(String),
    CreateFile { parent: String, name: String },
    CreateFolder { parent: String, name: String },
    UploadFile { parent: String, source: PathBuf },
    UploadFolder { parent: String, source: PathBuf },
    ReadFile(String),
    SaveFile { path: String, contents: String },
    Delete { path: String, is_directory: bool },
    Rename { path: String, new_name: String },
}

enum Reply {
    Listing {
        path: String,
        entries: Vec<Entry>,
        message: String,
    },
    FileLoaded {
        path: String,
        contents: String,
    },
    ImageLoaded {
        path: String,
        image: PixelImage,
    },
    PdfLoaded {
        path: String,
        pages: Vec<PixelImage>,
        total_pages: usize,
    },
    Error(String),
}

struct PixelImage {
    width: usize,
    height: usize,
    rgba: Vec<u8>,
}

struct SmbApp {
    username: String,
    password: String,
    connected: bool,
    busy: bool,
    status: String,
    path: String,
    entries: Vec<Entry>,
    selected: Option<Entry>,
    new_name: String,
    rename_to: String,
    editor_path: Option<String>,
    editor_contents: String,
    preview_title: Option<String>,
    preview_pages: Vec<PixelImage>,
    preview_page: usize,
    preview_total_pages: usize,
    preview_texture: Option<egui::TextureHandle>,
    confirm_delete: bool,
    reply_rx: Option<Receiver<Reply>>,
}

impl Default for SmbApp {
    fn default() -> Self {
        Self {
            username: String::new(),
            password: String::new(),
            connected: false,
            busy: false,
            status: "Sign in to your USB share.".into(),
            path: String::new(),
            entries: Vec::new(),
            selected: None,
            new_name: String::new(),
            rename_to: String::new(),
            editor_path: None,
            editor_contents: String::new(),
            preview_title: None,
            preview_pages: Vec::new(),
            preview_page: 0,
            preview_total_pages: 0,
            preview_texture: None,
            confirm_delete: false,
            reply_rx: None,
        }
    }
}

impl SmbApp {
    fn submit(&mut self, operation: Operation) {
        let username = self.username.clone();
        let password = self.password.clone();
        let (tx, rx) = mpsc::channel();
        self.reply_rx = Some(rx);
        self.busy = true;
        self.status = "Working…".into();

        std::thread::spawn(move || {
            let result = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|error| error.to_string())
                .and_then(|runtime| {
                    runtime
                        .block_on(run_operation(&username, &password, operation))
                        .map_err(|error| error.to_string())
                });
            let reply = result.unwrap_or_else(Reply::Error);
            let _ = tx.send(reply);
        });
    }

    fn apply_reply(&mut self, ctx: &egui::Context, reply: Reply) {
        self.busy = false;
        match reply {
            Reply::Listing {
                path,
                entries,
                message,
            } => {
                self.connected = true;
                self.path = path;
                self.entries = entries;
                self.selected = None;
                self.status = message;
            }
            Reply::FileLoaded { path, contents } => {
                self.editor_path = Some(path);
                self.editor_contents = contents;
                self.status = "File opened. Save to write changes to the share.".into();
            }
            Reply::ImageLoaded { path, image } => {
                self.preview_title = Some(path);
                self.preview_pages = vec![image];
                self.preview_page = 0;
                self.preview_total_pages = 1;
                self.load_preview_texture(ctx);
                self.status = "Image preview opened.".into();
            }
            Reply::PdfLoaded {
                path,
                pages,
                total_pages,
            } => {
                self.preview_title = Some(path);
                self.preview_pages = pages;
                self.preview_page = 0;
                self.preview_total_pages = total_pages;
                self.load_preview_texture(ctx);
                self.status = if total_pages > self.preview_pages.len() {
                    format!(
                        "PDF preview opened. Rendering the first {} of {total_pages} pages.",
                        self.preview_pages.len()
                    )
                } else {
                    format!("PDF preview opened: {total_pages} pages.")
                };
            }
            Reply::Error(error) => self.status = format!("Operation failed: {error}"),
        }
    }

    fn load_preview_texture(&mut self, ctx: &egui::Context) {
        if let Some(image) = self.preview_pages.get(self.preview_page) {
            let color_image =
                egui::ColorImage::from_rgba_unmultiplied([image.width, image.height], &image.rgba);
            self.preview_texture = Some(ctx.load_texture(
                format!("preview-{}", self.preview_page),
                color_image,
                egui::TextureOptions::LINEAR,
            ));
        }
    }
}

impl eframe::App for SmbApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(rx) = &self.reply_rx {
            match rx.try_recv() {
                Ok(reply) => {
                    self.reply_rx = None;
                    self.apply_reply(ctx, reply);
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.reply_rx = None;
                    self.busy = false;
                    self.status = "The SMB operation ended unexpectedly.".into();
                }
                Err(mpsc::TryRecvError::Empty) => {}
            }
        }

        egui::CentralPanel::default().show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.heading(if self.connected {
                    "USB Share"
                } else {
                    "Glitch Samba"
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if self.connected && ui.button("Sign out").clicked() {
                        self.connected = false;
                        self.password.clear();
                        self.entries.clear();
                        self.editor_path = None;
                        self.status = "Signed out.".into();
                    }
                });
            });
            ui.label(format!(
                "\\\\{}\\{}",
                crate::auth::authentication::SERVER,
                crate::auth::authentication::SHARE
            ));
            ui.separator();

            if !self.connected {
                ui.add_space(18.0);
                ui.label("Username");
                ui.add(egui::TextEdit::singleline(&mut self.username).hint_text("admin"));
                ui.add_space(8.0);
                ui.label("Password");
                ui.add(egui::TextEdit::singleline(&mut self.password).password(true));
                ui.add_space(14.0);
                if ui
                    .add_enabled(
                        !self.busy && !self.username.trim().is_empty(),
                        egui::Button::new("Sign in"),
                    )
                    .clicked()
                {
                    self.submit(Operation::List(String::new()));
                }
            } else {
                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(
                            !self.busy && !self.path.is_empty(),
                            egui::Button::new("↑ Up"),
                        )
                        .clicked()
                    {
                        self.submit(Operation::List(parent_path(&self.path)));
                    }
                    if ui
                        .add_enabled(!self.busy, egui::Button::new("Refresh"))
                        .clicked()
                    {
                        self.submit(Operation::List(self.path.clone()));
                    }
                    ui.label(format!("Path: /{}", self.path));
                });

                let folders = self
                    .entries
                    .iter()
                    .filter(|entry| entry.is_directory)
                    .count();
                let files = self.entries.len().saturating_sub(folders);
                let bytes: u64 = self
                    .entries
                    .iter()
                    .filter(|entry| !entry.is_directory)
                    .map(|entry| entry.size)
                    .sum();
                ui.horizontal(|ui| {
                    stat_card(ui, "Folders", &folders.to_string());
                    stat_card(ui, "Files", &files.to_string());
                    stat_card(ui, "Listed size", &format_bytes(bytes));
                });

                ui.separator();
                ui.horizontal(|ui| {
                    ui.add(
                        egui::TextEdit::singleline(&mut self.new_name).hint_text("New item name"),
                    );
                    if ui
                        .add_enabled(
                            !self.busy && valid_name(&self.new_name),
                            egui::Button::new("New folder"),
                        )
                        .clicked()
                    {
                        self.submit(Operation::CreateFolder {
                            parent: self.path.clone(),
                            name: self.new_name.trim().to_owned(),
                        });
                        self.new_name.clear();
                    }
                    if ui
                        .add_enabled(
                            !self.busy && valid_name(&self.new_name),
                            egui::Button::new("New file"),
                        )
                        .clicked()
                    {
                        self.submit(Operation::CreateFile {
                            parent: self.path.clone(),
                            name: self.new_name.trim().to_owned(),
                        });
                        self.new_name.clear();
                    }
                    if ui
                        .add_enabled(!self.busy, egui::Button::new("Upload file…"))
                        .clicked()
                    {
                        if let Some(source) = rfd::FileDialog::new().pick_file() {
                            self.submit(Operation::UploadFile {
                                parent: self.path.clone(),
                                source,
                            });
                        }
                    }
                    if ui
                        .add_enabled(!self.busy, egui::Button::new("Upload folder…"))
                        .clicked()
                    {
                        if let Some(source) = rfd::FileDialog::new().pick_folder() {
                            self.submit(Operation::UploadFolder {
                                parent: self.path.clone(),
                                source,
                            });
                        }
                    }
                });

                egui::ScrollArea::vertical()
                    .max_height(260.0)
                    .show(ui, |ui| {
                        egui::Grid::new("remote_file_list")
                            .striped(true)
                            .show(ui, |ui| {
                                ui.strong("Name");
                                ui.strong("Type");
                                ui.strong("Size");
                                ui.strong("Action");
                                ui.end_row();

                                for entry in self.entries.clone() {
                                    let is_selected = self
                                        .selected
                                        .as_ref()
                                        .is_some_and(|selected| selected.name == entry.name);
                                    if ui.selectable_label(is_selected, &entry.name).clicked() {
                                        self.rename_to = entry.name.clone();
                                        self.selected = Some(entry.clone());
                                    }
                                    ui.label(if entry.is_directory { "Folder" } else { "File" });
                                    ui.label(if entry.is_directory {
                                        "—".into()
                                    } else {
                                        format_bytes(entry.size)
                                    });
                                    let label = if entry.is_directory { "Open" } else { "Edit" };
                                    if ui
                                        .add_enabled(!self.busy, egui::Button::new(label))
                                        .clicked()
                                    {
                                        let path = join_path(&self.path, &entry.name);
                                        if entry.is_directory {
                                            self.submit(Operation::List(path));
                                        } else {
                                            self.submit(Operation::ReadFile(path));
                                        }
                                    }
                                    ui.end_row();
                                }
                            });
                    });

                if let Some(selected) = self.selected.clone() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.label(format!("Selected: {}", selected.name));
                        ui.add(
                            egui::TextEdit::singleline(&mut self.rename_to).hint_text("New name"),
                        );
                        if ui
                            .add_enabled(
                                !self.busy
                                    && valid_name(&self.rename_to)
                                    && self.rename_to.trim() != selected.name,
                                egui::Button::new("Rename"),
                            )
                            .clicked()
                        {
                            self.submit(Operation::Rename {
                                path: join_path(&self.path, &selected.name),
                                new_name: self.rename_to.trim().to_owned(),
                            });
                        }
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("Delete…"))
                            .clicked()
                        {
                            self.confirm_delete = true;
                        }
                    });
                }

                if let Some(path) = self.editor_path.clone() {
                    ui.separator();
                    ui.horizontal(|ui| {
                        ui.heading(format!("Edit: {}", path));
                        if ui
                            .add_enabled(!self.busy, egui::Button::new("Save changes"))
                            .clicked()
                        {
                            self.submit(Operation::SaveFile {
                                path,
                                contents: self.editor_contents.clone(),
                            });
                        }
                        if ui.button("Close editor").clicked() {
                            self.editor_path = None;
                            self.editor_contents.clear();
                        }
                    });
                    ui.add(
                        egui::TextEdit::multiline(&mut self.editor_contents)
                            .desired_rows(7)
                            .code_editor(),
                    );
                }
            }

            ui.add_space(8.0);
            ui.label(&self.status);
        });

        if self.confirm_delete {
            egui::Window::new("Delete item?")
                .collapsible(false)
                .resizable(false)
                .show(ctx, |ui| {
                    if let Some(entry) = self.selected.clone() {
                        ui.label(format!("Delete {}? This cannot be undone.", entry.name));
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(!self.busy, egui::Button::new("Delete"))
                                .clicked()
                            {
                                self.confirm_delete = false;
                                self.submit(Operation::Delete {
                                    path: join_path(&self.path, &entry.name),
                                    is_directory: entry.is_directory,
                                });
                            }
                            if ui.button("Cancel").clicked() {
                                self.confirm_delete = false;
                            }
                        });
                    } else {
                        self.confirm_delete = false;
                    }
                });
        }

        if let Some(title) = self.preview_title.clone() {
            let mut open = true;
            egui::Window::new(title)
                .open(&mut open)
                .default_size([760.0, 640.0])
                .show(ctx, |ui| {
                    if self.preview_total_pages > 1 {
                        ui.horizontal(|ui| {
                            if ui
                                .add_enabled(self.preview_page > 0, egui::Button::new("← Previous"))
                                .clicked()
                            {
                                self.preview_page -= 1;
                                self.load_preview_texture(ctx);
                            }
                            ui.label(format!(
                                "Page {} of {}",
                                self.preview_page + 1,
                                self.preview_total_pages
                            ));
                            if ui
                                .add_enabled(
                                    self.preview_page + 1 < self.preview_pages.len(),
                                    egui::Button::new("Next →"),
                                )
                                .clicked()
                            {
                                self.preview_page += 1;
                                self.load_preview_texture(ctx);
                            }
                        });
                    }
                    egui::ScrollArea::both().show(ui, |ui| {
                        if let Some(texture) = &self.preview_texture {
                            let available = ui.available_size();
                            let size = texture.size_vec2();
                            let scale = (available.x / size.x).min(available.y / size.y).min(1.0);
                            ui.image((texture.id(), size * scale.max(0.1)));
                        }
                    });
                });
            if !open {
                self.preview_title = None;
                self.preview_pages.clear();
                self.preview_texture = None;
            }
        }

        if self.busy {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
}

async fn run_operation(
    username: &str,
    password: &str,
    operation: Operation,
) -> Result<Reply, String> {
    let (mut client, mut tree) = crate::auth::authentication::connect_share(username, password)
        .await
        .map_err(|error| error.to_string())?;
    match operation {
        Operation::List(path) => {
            listing(
                &mut client,
                &mut tree,
                path,
                "Share contents loaded.".into(),
            )
            .await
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
                format!("Created file {name}."),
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
                format!("Created folder {name}."),
            )
            .await
        }
        Operation::UploadFile { parent, source } => {
            let name = local_name(&source)?;
            let remote_path = join_path(&parent, &name);
            let bytes = upload_file(&mut client, &tree, &source, &remote_path).await?;
            listing(
                &mut client,
                &mut tree,
                parent,
                format!("Uploaded {name} ({}).", format_bytes(bytes)),
            )
            .await
        }
        Operation::UploadFolder { parent, source } => {
            let name = local_name(&source)?;
            let remote_root = join_path(&parent, &name);
            ensure_remote_directory(&mut client, &mut tree, &remote_root).await?;
            let mut stack = vec![(source, remote_root)];
            let mut files = 0usize;
            let mut bytes = 0u64;

            while let Some((local_dir, remote_dir)) = stack.pop() {
                let children = fs::read_dir(&local_dir)
                    .map_err(|error| format!("Cannot read {}: {error}", local_dir.display()))?;
                for child in children {
                    let child = child.map_err(|error| error.to_string())?;
                    let kind = child.file_type().map_err(|error| error.to_string())?;
                    let local_child = child.path();
                    let child_name = local_name(&local_child)?;
                    let remote_child = join_path(&remote_dir, &child_name);

                    if kind.is_dir() {
                        ensure_remote_directory(&mut client, &mut tree, &remote_child).await?;
                        stack.push((local_child, remote_child));
                    } else if kind.is_file() {
                        bytes +=
                            upload_file(&mut client, &tree, &local_child, &remote_child).await?;
                        files += 1;
                    }
                }
            }

            listing(
                &mut client,
                &mut tree,
                parent,
                format!(
                    "Uploaded folder {name}: {files} files, {}.",
                    format_bytes(bytes)
                ),
            )
            .await
        }
        Operation::ReadFile(path) => {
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
            listing(
                &mut client,
                &mut tree,
                parent_path(&path),
                "Saved file changes.".into(),
            )
            .await
        }
        Operation::Delete { path, is_directory } => {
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
                "Item deleted.".into(),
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
                format!("Renamed item to {new_name}."),
            )
            .await
        }
    }
}

fn preview_file(path: String, data: Vec<u8>) -> Result<Reply, String> {
    let is_pdf = path.to_ascii_lowercase().ends_with(".pdf") || data.starts_with(b"%PDF-");
    if is_pdf {
        let pdf = hayro::hayro_syntax::Pdf::new(data)
            .map_err(|error| format!("Could not open PDF: {error:?}"))?;
        let total_pages = pdf.pages().len();
        if total_pages == 0 {
            return Err("The PDF has no pages.".into());
        }
        const MAX_PAGES: usize = 20;
        let cache = hayro::RenderCache::new();
        let interpreter_settings = hayro::hayro_interpret::InterpreterSettings::default();
        let render_settings = hayro::RenderSettings::default();
        let pixmap_settings = hayro::PixmapSettings {
            x_scale: 1.25,
            y_scale: 1.25,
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
        });
    }

    if let Ok(image) = image::load_from_memory(&data) {
        return Ok(Reply::ImageLoaded {
            path,
            image: pixel_image(image),
        });
    }

    match String::from_utf8(data) {
        Ok(contents) => Ok(Reply::FileLoaded { path, contents }),
        Err(_) => Err("This file format cannot be previewed here.".into()),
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
    local_path: &std::path::Path,
    remote_path: &str,
) -> Result<u64, String> {
    let mut local_file = fs::File::open(local_path)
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

fn local_name(path: &std::path::Path) -> Result<String, String> {
    let name = path
        .file_name()
        .ok_or_else(|| format!("{} has no file name", path.display()))?
        .to_string_lossy()
        .into_owned();
    if !valid_name(&name) {
        return Err(format!("Unsupported local item name: {name}"));
    }
    Ok(name)
}

async fn listing(
    client: &mut smb2::SmbClient,
    tree: &mut smb2::Tree,
    path: String,
    message: String,
) -> Result<Reply, String> {
    let entries = client
        .list_directory(tree, &path)
        .await
        .map_err(|error| error.to_string())?;
    let entries = entries
        .into_iter()
        .filter(|entry| entry.name != "." && entry.name != "..")
        .map(|entry| Entry {
            name: entry.name,
            size: entry.size,
            is_directory: entry.is_directory,
        })
        .collect();
    Ok(Reply::Listing {
        path,
        entries,
        message,
    })
}

fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

fn parent_path(path: &str) -> String {
    path.rsplit_once('/')
        .map(|(parent, _)| parent.to_owned())
        .unwrap_or_default()
}

fn valid_name(name: &str) -> bool {
    let name = name.trim();
    !name.is_empty() && !name.contains('/') && !name.contains('\\') && name != "." && name != ".."
}

fn format_bytes(bytes: u64) -> String {
    if bytes < 1024 {
        format!("{bytes} B")
    } else if bytes < 1024 * 1024 {
        format!("{:.1} KB", bytes as f64 / 1024.0)
    } else if bytes < 1024 * 1024 * 1024 {
        format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
    } else {
        format!("{:.1} GB", bytes as f64 / (1024.0 * 1024.0 * 1024.0))
    }
}

fn stat_card(ui: &mut egui::Ui, label: &str, value: &str) {
    ui.group(|ui| {
        ui.strong(value);
        ui.label(label);
    });
}

pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([900.0, 760.0]),
        ..Default::default()
    };
    eframe::run_native(
        "Glitch Samba",
        options,
        Box::new(|_creation_context| Ok(Box::<SmbApp>::default())),
    )
}
