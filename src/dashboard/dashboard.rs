use std::sync::mpsc::{self, Receiver};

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
    Error(String),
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

    fn apply_reply(&mut self, reply: Reply) {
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
            Reply::Error(error) => self.status = format!("Operation failed: {error}"),
        }
    }
}

impl eframe::App for SmbApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        if let Some(rx) = &self.reply_rx {
            match rx.try_recv() {
                Ok(reply) => {
                    self.reply_rx = None;
                    self.apply_reply(reply);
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
        Operation::ReadFile(path) => {
            let data = client
                .read_file(&mut tree, &path)
                .await
                .map_err(|error| error.to_string())?;
            let contents = String::from_utf8(data)
                .map_err(|_| "This file is not UTF-8 text and cannot be edited here.".to_owned())?;
            Ok(Reply::FileLoaded { path, contents })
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
