use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver};
use std::sync::{Arc, Mutex};
use std::collections::HashSet;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use egui::{
    Align, Align2, Color32, CornerRadius, FontId, Frame, Id, Key, Layout, Margin, Order, Pos2,
    Rect, RichText, Sense, Stroke, StrokeKind, Vec2,
};

use super::helpers::{
    FileKind, file_name_from_path, format_bytes, format_filetime, friendly_error, join_path,
    parent_path, validate_name,
};
use super::smb::{
    ConnectionConfig, DiskUsage, Entry, Operation, PixelImage, Reply, SmbWorker,
    TransferControl, TransferProgress,
};
use super::theme::{
    Icon, Palette, apply_theme, danger_button, draw_logo_mark, icon_button, paint_entry_icon,
    primary_button, secondary_button, subtle_button,
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortColumn {
    Name,
    Type,
    Size,
    Modified,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Modal {
    CreateFolder,
    CreateFile,
    Rename,
    Delete,
    UnsavedChanges(PendingEditorAction),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum PendingEditorAction {
    CloseEditor,
    OpenPath,
    SignOut,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ToastKind {
    Success,
    Info,
    Error,
}

struct Toast {
    kind: ToastKind,
    message: String,
    created_at: Instant,
    duration: Duration,
}

struct PreviewState {
    path: String,
    size: u64,
    pages: Vec<PixelImage>,
    page: usize,
    total_pages: usize,
    texture: Option<egui::TextureHandle>,
    fit_to_view: bool,
    zoom: f32,
}

struct EditorState {
    path: String,
    contents: String,
    saved_contents: String,
}

impl EditorState {
    fn is_dirty(&self) -> bool {
        self.contents != self.saved_contents
    }
}

struct UnsupportedState {
    path: String,
    size: u64,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TransferStatus {
    Queued,
    Running,
    Cancelling,
    Complete,
    Cancelled,
    Failed,
}

struct TransferItem {
    id: u64,
    label: String,
    operation: Operation,
    status: TransferStatus,
    current_name: String,
    completed_bytes: u64,
    total_bytes: u64,
    error: Option<String>,
    completed_uploads: Arc<Mutex<HashSet<String>>>,
}

struct SmbApp {
    // Theme
    dark_mode: bool,
    theme_initialized: bool,

    // Connection settings
    server: String,
    share: String,
    domain: String,
    show_conn_settings: bool,
    username: String,
    password: String,
    show_password: bool,
    login_error: Option<String>,
    login_error_raw: Option<String>,
    show_raw_login_error: bool,
    focus_username: bool,

    // Session state
    connected: bool,
    busy: bool,
    busy_label: String,
    path: String,
    history_back: Vec<String>,
    history_forward: Vec<String>,
    pending_nav_from_history: bool,
    disk_usage: Option<DiskUsage>,

    // Directory listing
    entries: Vec<Entry>,
    selected_name: Option<String>,
    search: String,
    focus_search: bool,
    sort_col: SortColumn,
    sort_asc: bool,

    // Modals & forms
    modal: Option<Modal>,
    modal_input: String,
    modal_needs_focus: bool,
    pending_open_path: Option<String>,

    // Editor & previews
    editor: Option<EditorState>,
    preview: Option<PreviewState>,
    unsupported: Option<UnsupportedState>,

    // Notifications
    toasts: Vec<Toast>,
    status_text: String,

    // Async worker
    worker: SmbWorker,
    reply_rx: Option<Receiver<Reply>>,
    progress_rx: Option<Receiver<TransferProgress>>,
    transfer_queue: Vec<TransferItem>,
    show_transfer_queue: bool,
    next_transfer_id: u64,
    active_transfer_id: Option<u64>,
    active_cancel: Option<Arc<AtomicBool>>,
}

impl Default for SmbApp {
    fn default() -> Self {
        Self {
            dark_mode: true,
            theme_initialized: false,
            server: crate::auth::authentication::SERVER.into(),
            share: crate::auth::authentication::SHARE.into(),
            domain: crate::auth::authentication::DOMAIN.into(),
            show_conn_settings: false,
            username: String::new(),
            password: String::new(),
            show_password: false,
            login_error: None,
            login_error_raw: None,
            show_raw_login_error: false,
            focus_username: true,
            connected: false,
            busy: false,
            busy_label: String::new(),
            path: String::new(),
            history_back: Vec::new(),
            history_forward: Vec::new(),
            pending_nav_from_history: false,
            disk_usage: None,
            entries: Vec::new(),
            selected_name: None,
            search: String::new(),
            focus_search: false,
            sort_col: SortColumn::Name,
            sort_asc: true,
            modal: None,
            modal_input: String::new(),
            modal_needs_focus: false,
            pending_open_path: None,
            editor: None,
            preview: None,
            unsupported: None,
            toasts: Vec::new(),
            status_text: "Ready".into(),
            reply_rx: None,
            worker: SmbWorker::new(),
            progress_rx: None,
            transfer_queue: Vec::new(),
            show_transfer_queue: false,
            next_transfer_id: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos() as u64,
            active_transfer_id: None,
            active_cancel: None,
        }
    }
}

impl SmbApp {
    fn connection_config(&self) -> ConnectionConfig {
        ConnectionConfig {
            server: self.server.clone(),
            share: self.share.clone(),
            domain: self.domain.clone(),
            username: self.username.clone(),
            password: self.password.clone(),
        }
    }

    fn selected_entry(&self) -> Option<&Entry> {
        let name = self.selected_name.as_deref()?;
        self.entries.iter().find(|entry| entry.name == name)
    }

    fn push_toast(&mut self, kind: ToastKind, message: impl Into<String>) {
        let duration = match kind {
            ToastKind::Success | ToastKind::Info => Duration::from_secs(4),
            ToastKind::Error => Duration::from_secs(7),
        };
        let message = message.into();
        self.status_text = message.clone();
        self.toasts.push(Toast {
            kind,
            message,
            created_at: Instant::now(),
            duration,
        });
        if self.toasts.len() > 4 {
            self.toasts.remove(0);
        }
    }

    fn submit(&mut self, mut operation: Operation, label: impl Into<String>) {
        let label = label.into();
        match &mut operation {
            Operation::UploadItems { transfer_id, .. }
            | Operation::DownloadFile { transfer_id, .. } => {
                let id = self.next_transfer_id;
                self.next_transfer_id = self.next_transfer_id.wrapping_add(1).max(1);
                *transfer_id = id;
                self.transfer_queue.push(TransferItem {
                    id,
                    label,
                    operation,
                    status: TransferStatus::Queued,
                    current_name: String::new(),
                    completed_bytes: 0,
                    total_bytes: 0,
                    error: None,
                    completed_uploads: Arc::new(Mutex::new(HashSet::new())),
                });
                self.show_transfer_queue = true;
                self.start_next_transfer();
                return;
            }
            _ => {}
        }
        if self.busy {
            return;
        }
        let config = self.connection_config();
        self.reply_rx = Some(self.worker.submit(config, operation, None));
        self.busy = true;
        self.busy_label = label;
        self.status_text = self.busy_label.clone();
    }

    fn start_next_transfer(&mut self) {
        if self.busy {
            return;
        }
        let Some(index) = self
            .transfer_queue
            .iter()
            .position(|item| item.status == TransferStatus::Queued)
        else {
            return;
        };
        let (id, operation, label, completed_uploads) = {
            let item = &mut self.transfer_queue[index];
            item.status = TransferStatus::Running;
            item.error = None;
            item.completed_bytes = 0;
            item.total_bytes = 0;
            item.current_name.clear();
            (
                item.id,
                item.operation.clone(),
                item.label.clone(),
                item.completed_uploads.clone(),
            )
        };
        let config = self.connection_config();
        let (progress_tx, progress_rx) = mpsc::channel();
        let cancel = Arc::new(AtomicBool::new(false));
        self.busy = true;
        self.busy_label = label;
        self.status_text = self.busy_label.clone();
        self.active_transfer_id = Some(id);
        self.active_cancel = Some(cancel.clone());
        self.progress_rx = Some(progress_rx);
        let control = TransferControl {
            cancel,
            progress: progress_tx,
            completed_uploads,
        };
        self.reply_rx = Some(self.worker.submit(config, operation, Some(control)));
    }

    fn apply_transfer_progress(&mut self, progress: TransferProgress) {
        let Some(id) = self.active_transfer_id else {
            return;
        };
        if let Some(item) = self.transfer_queue.iter_mut().find(|item| item.id == id) {
            item.current_name = progress.current_name;
            item.completed_bytes = progress.completed_bytes;
            item.total_bytes = progress.total_bytes;
        }
    }

    fn finish_transfer(&mut self, reply: &Reply) {
        let Some(id) = self.active_transfer_id.take() else {
            return;
        };
        if let Some(item) = self.transfer_queue.iter_mut().find(|item| item.id == id) {
            match reply {
                Reply::TransferCancelled => item.status = TransferStatus::Cancelled,
                Reply::Error(error) => {
                    item.status = TransferStatus::Failed;
                    item.error = Some(error.clone());
                }
                _ => {
                    item.status = TransferStatus::Complete;
                    item.completed_bytes = item.total_bytes;
                }
            }
        }
        self.active_cancel = None;
        self.progress_rx = None;
    }

    fn navigate_to(&mut self, target: String) {
        if target == self.path && self.connected {
            self.refresh();
            return;
        }
        if self.connected && !self.pending_nav_from_history && target != self.path {
            self.history_back.push(self.path.clone());
            self.history_forward.clear();
        }
        self.pending_nav_from_history = false;
        let label = if target.is_empty() {
            "Opening share root…".to_owned()
        } else {
            format!("Opening \"{}\"…", file_name_from_path(&target))
        };
        self.submit(
            Operation::List {
                path: target,
                fetch_disk_usage: !self.connected,
            },
            label,
        );
    }

    fn navigate_back(&mut self) {
        if let Some(prev) = self.history_back.pop() {
            self.history_forward.push(self.path.clone());
            self.pending_nav_from_history = true;
            self.navigate_to(prev);
        }
    }

    fn navigate_forward(&mut self) {
        if let Some(next) = self.history_forward.pop() {
            self.history_back.push(self.path.clone());
            self.pending_nav_from_history = true;
            self.navigate_to(next);
        }
    }

    fn refresh(&mut self) {
        self.submit(
            Operation::List {
                path: self.path.clone(),
                fetch_disk_usage: true,
            },
            "Refreshing folder…",
        );
    }

    fn request_open_entry(&mut self, entry: &Entry) {
        let full_path = join_path(&self.path, &entry.name);
        if entry.is_directory {
            self.search.clear();
            self.navigate_to(full_path);
        } else {
            self.request_open_file(full_path);
        }
    }

    fn request_open_file(&mut self, path: String) {
        if self.editor.as_ref().is_some_and(|ed| ed.is_dirty() && ed.path != path) {
            self.pending_open_path = Some(path);
            self.modal = Some(Modal::UnsavedChanges(PendingEditorAction::OpenPath));
            return;
        }
        let name = file_name_from_path(&path).to_owned();
        self.submit(Operation::ReadFile(path), format!("Opening \"{name}\"…"));
    }

    fn request_download(&mut self, path: &str) {
        let name = file_name_from_path(path);
        if let Some(dest) = rfd::FileDialog::new().set_file_name(name).save_file() {
            self.submit(
                Operation::DownloadFile {
                    path: path.to_owned(),
                    dest,
                    transfer_id: 0,
                },
                format!("Downloading \"{name}\"…"),
            );
        }
    }

    fn request_close_editor(&mut self) {
        if self.editor.as_ref().is_some_and(EditorState::is_dirty) {
            self.modal = Some(Modal::UnsavedChanges(PendingEditorAction::CloseEditor));
        } else {
            self.editor = None;
        }
    }

    fn request_sign_out(&mut self) {
        if self.editor.as_ref().is_some_and(EditorState::is_dirty) {
            self.modal = Some(Modal::UnsavedChanges(PendingEditorAction::SignOut));
        } else {
            self.sign_out();
        }
    }

    fn sign_out(&mut self) {
        self.worker.disconnect();
        self.connected = false;
        self.password.clear();
        self.entries.clear();
        self.selected_name = None;
        self.path.clear();
        self.history_back.clear();
        self.history_forward.clear();
        self.disk_usage = None;
        self.search.clear();
        self.editor = None;
        self.preview = None;
        self.unsupported = None;
        self.modal = None;
        self.login_error = None;
        self.login_error_raw = None;
        self.status_text = "Signed out.".into();
    }

    fn open_modal_create_folder(&mut self) {
        self.modal = Some(Modal::CreateFolder);
        self.modal_input.clear();
        self.modal_needs_focus = true;
    }

    fn open_modal_create_file(&mut self) {
        self.modal = Some(Modal::CreateFile);
        self.modal_input.clear();
        self.modal_needs_focus = true;
    }

    fn open_modal_rename(&mut self) {
        if let Some(entry) = self.selected_entry() {
            self.modal_input = entry.name.clone();
            self.modal = Some(Modal::Rename);
            self.modal_needs_focus = true;
        }
    }

    fn open_modal_delete(&mut self) {
        if self.selected_entry().is_some() {
            self.modal = Some(Modal::Delete);
        }
    }

    fn attempt_sign_in(&mut self) {
        if self.busy {
            return;
        }
        if self.server.trim().is_empty() || self.share.trim().is_empty() {
            self.login_error = Some("Please enter both a server address and share name.".into());
            self.login_error_raw = None;
            return;
        }
        if self.username.trim().is_empty() {
            self.login_error = Some("Please enter your username.".into());
            self.login_error_raw = None;
            return;
        }
        self.login_error = None;
        self.login_error_raw = None;
        self.show_raw_login_error = false;
        self.submit(
            Operation::List {
                path: String::new(),
                fetch_disk_usage: true,
            },
            "Connecting to share…",
        );
    }

    fn apply_reply(&mut self, ctx: &egui::Context, reply: Reply) {
        self.busy = false;
        self.busy_label.clear();

        match reply {
            Reply::Listing {
                path,
                entries,
                disk_usage,
                message,
            } => {
                let first_connect = !self.connected;
                self.connected = true;
                self.login_error = None;
                self.login_error_raw = None;
                if path != self.path {
                    self.selected_name = None;
                }
                self.path = path;
                self.entries = entries;
                if let Some(usage) = disk_usage {
                    self.disk_usage = Some(usage);
                }
                // Keep selection only if still present.
                if let Some(sel) = &self.selected_name {
                    if !self.entries.iter().any(|e| &e.name == sel) {
                        self.selected_name = None;
                    }
                }
                if let Some(msg) = message {
                    self.push_toast(ToastKind::Success, msg);
                } else if first_connect {
                    self.push_toast(ToastKind::Success, format!("Connected to {}", self.share.trim()));
                } else {
                    self.status_text = format!("{} items", self.entries.len());
                }
            }
            Reply::FileLoaded { path, contents } => {
                let name = file_name_from_path(&path).to_owned();
                self.editor = Some(EditorState {
                    path,
                    saved_contents: contents.clone(),
                    contents,
                });
                self.status_text = format!("Editing \"{name}\"");
            }
            Reply::FileSaved {
                path,
                entries,
                disk_usage,
            } => {
                let name = file_name_from_path(&path).to_owned();
                if let Some(editor) = &mut self.editor {
                    if editor.path == path {
                        editor.saved_contents = editor.contents.clone();
                    }
                }
                if parent_path(&path) == self.path {
                    self.entries = entries;
                }
                if let Some(usage) = disk_usage {
                    self.disk_usage = Some(usage);
                }
                self.push_toast(ToastKind::Success, format!("Saved \"{name}\"."));
            }
            Reply::ImageLoaded { path, image, size } => {
                let name = file_name_from_path(&path).to_owned();
                let mut preview = PreviewState {
                    path,
                    size,
                    pages: vec![image],
                    page: 0,
                    total_pages: 1,
                    texture: None,
                    fit_to_view: true,
                    zoom: 1.0,
                };
                load_preview_texture(&mut preview, ctx);
                self.preview = Some(preview);
                self.status_text = format!("Previewing \"{name}\"");
            }
            Reply::PdfLoaded {
                path,
                pages,
                total_pages,
                size,
            } => {
                let name = file_name_from_path(&path).to_owned();
                let rendered = pages.len();
                let mut preview = PreviewState {
                    path,
                    size,
                    pages,
                    page: 0,
                    total_pages,
                    texture: None,
                    fit_to_view: true,
                    zoom: 1.0,
                };
                load_preview_texture(&mut preview, ctx);
                self.preview = Some(preview);
                if total_pages > rendered {
                    self.push_toast(
                        ToastKind::Info,
                        format!("Showing first {rendered} of {total_pages} PDF pages."),
                    );
                } else {
                    self.status_text = format!("Previewing \"{name}\" ({total_pages} pages)");
                }
            }
            Reply::UnsupportedPreview { path, size } => {
                self.unsupported = Some(UnsupportedState { path, size });
                self.status_text = "Preview unavailable for this file type.".into();
            }
            Reply::Downloaded { name, dest, bytes } => {
                self.push_toast(
                    ToastKind::Success,
                    format!(
                        "Downloaded \"{name}\" ({}) to {}.",
                        format_bytes(bytes),
                        dest.display()
                    ),
                );
            }
            Reply::TransferCancelled => {
                self.push_toast(ToastKind::Info, "Transfer cancelled. You can retry it from Transfers.");
            }
            Reply::Error(raw) => {
                let friendly = friendly_error(&raw);
                if !self.connected {
                    self.login_error = Some(friendly);
                    self.login_error_raw = Some(raw);
                    self.status_text = "Sign-in failed.".into();
                } else {
                    self.push_toast(ToastKind::Error, friendly);
                }
            }
        }
    }

    fn visible_entries(&self) -> Vec<Entry> {
        let query = self.search.trim().to_ascii_lowercase();
        let mut items: Vec<Entry> = self
            .entries
            .iter()
            .filter(|entry| query.is_empty() || entry.name.to_ascii_lowercase().contains(&query))
            .cloned()
            .collect();

        let sort_col = self.sort_col;
        let sort_asc = self.sort_asc;
        items.sort_by(|a, b| {
            // Folders always stay above files for easy scanning.
            let dir_ord = b.is_directory.cmp(&a.is_directory);
            if dir_ord != std::cmp::Ordering::Equal {
                return dir_ord;
            }
            let ord = match sort_col {
                SortColumn::Name => a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()),
                SortColumn::Type => {
                    let ka = FileKind::from_entry(&a.name, a.is_directory).label();
                    let kb = FileKind::from_entry(&b.name, b.is_directory).label();
                    ka.cmp(kb)
                        .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase()))
                }
                SortColumn::Size => a
                    .size
                    .cmp(&b.size)
                    .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())),
                SortColumn::Modified => a
                    .modified
                    .cmp(&b.modified)
                    .then_with(|| a.name.to_ascii_lowercase().cmp(&b.name.to_ascii_lowercase())),
            };
            if sort_asc { ord } else { ord.reverse() }
        });
        items
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        let typing = ctx.wants_keyboard_input();

        if self.connected && self.modal.is_none() && self.preview.is_none() && self.unsupported.is_none() {
            // Ctrl+F focuses search
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::F)) {
                self.focus_search = true;
            }
            // Ctrl+S saves editor
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::S)) {
                if let Some(editor) = &self.editor {
                    if !self.busy {
                        let path = editor.path.clone();
                        let contents = editor.contents.clone();
                        let name = file_name_from_path(&path).to_owned();
                        self.submit(
                            Operation::SaveFile { path, contents },
                            format!("Saving \"{name}\"…"),
                        );
                    }
                }
            }
            // F5 refreshes
            if ctx.input(|i| i.key_pressed(Key::F5)) && !self.busy {
                self.refresh();
            }
            // Alt+Left / Alt+Right history
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowLeft)) && !self.busy {
                self.navigate_back();
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::ALT, Key::ArrowRight)) && !self.busy {
                self.navigate_forward();
            }

            if !typing {
                if ctx.input(|i| i.key_pressed(Key::F2)) && !self.busy {
                    self.open_modal_rename();
                }
                if ctx.input(|i| i.key_pressed(Key::Delete)) && !self.busy {
                    self.open_modal_delete();
                }
                if ctx.input(|i| i.key_pressed(Key::Backspace)) && !self.busy && !self.path.is_empty() {
                    let parent = parent_path(&self.path);
                    self.search.clear();
                    self.navigate_to(parent);
                }
                if ctx.input(|i| i.key_pressed(Key::Enter)) && !self.busy {
                    if let Some(entry) = self.selected_entry().cloned() {
                        self.request_open_entry(&entry);
                    }
                }
                if ctx.input(|i| i.key_pressed(Key::Escape)) {
                    if !self.search.is_empty() {
                        self.search.clear();
                    } else if self.selected_name.is_some() {
                        self.selected_name = None;
                    }
                }
            }
        } else if self.preview.is_some() {
            if ctx.input(|i| i.key_pressed(Key::Escape)) {
                self.preview = None;
            }
            if let Some(preview) = &mut self.preview {
                if preview.pages.len() > 1 {
                    if ctx.input(|i| i.key_pressed(Key::ArrowLeft)) && preview.page > 0 {
                        preview.page -= 1;
                        load_preview_texture(preview, ctx);
                    }
                    if ctx.input(|i| i.key_pressed(Key::ArrowRight))
                        && preview.page + 1 < preview.pages.len()
                    {
                        preview.page += 1;
                        load_preview_texture(preview, ctx);
                    }
                }
            }
        } else if self.unsupported.is_some() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            self.unsupported = None;
        }
    }

    fn handle_drag_drop(&mut self, ctx: &egui::Context, p: Palette) {
        if !self.connected || self.modal.is_some() || self.preview.is_some() {
            return;
        }

        let hovering = ctx.input(|i| !i.raw.hovered_files.is_empty());
        if hovering {
            let screen = ctx.screen_rect();
            let painter = ctx.layer_painter(egui::LayerId::new(
                Order::Foreground,
                Id::new("drop_overlay"),
            ));
            painter.rect_filled(screen, CornerRadius::ZERO, p.backdrop);
            let card = Rect::from_center_size(screen.center(), Vec2::new(400.0, 170.0));
            painter.rect_filled(card, CornerRadius::same(16), p.surface);
            painter.rect_stroke(
                card,
                CornerRadius::same(16),
                Stroke::new(2.0, p.accent),
                StrokeKind::Inside,
            );
            let target = if self.path.is_empty() {
                "share root".to_owned()
            } else {
                format!("/{}", self.path)
            };
            painter.text(
                card.center() - Vec2::new(0.0, 14.0),
                Align2::CENTER_CENTER,
                "Drop files or folders to upload",
                FontId::proportional(18.0),
                p.text,
            );
            painter.text(
                card.center() + Vec2::new(0.0, 18.0),
                Align2::CENTER_CENTER,
                format!("Destination: {target}"),
                FontId::proportional(13.0),
                p.text_secondary,
            );
        }

        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() {
            let count = dropped.len();
            self.submit(
                Operation::UploadItems {
                    parent: self.path.clone(),
                    sources: dropped,
                    transfer_id: 0,
                },
                if count == 1 {
                    "Uploading item…".into()
                } else {
                    format!("Uploading {count} items…")
                },
            );
        }
    }

    fn render_login(&mut self, ctx: &egui::Context, p: Palette) {
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.bg))
            .show(ctx, |ui| {
                // Top-right theme switch
                ui.with_layout(Layout::right_to_left(Align::TOP), |ui| {
                    ui.add_space(12.0);
                    ui.vertical(|ui| {
                        ui.add_space(10.0);
                        let icon = if self.dark_mode { Icon::Sun } else { Icon::Moon };
                        let tip = if self.dark_mode {
                            "Switch to light theme"
                        } else {
                            "Switch to dark theme"
                        };
                        if icon_button(ui, icon, tip, true, p).clicked() {
                            self.dark_mode = !self.dark_mode;
                            apply_theme(ctx, Palette::for_mode(self.dark_mode));
                        }
                    });
                });

                let available = ui.available_size();
                let card_w = 400.0_f32.min(available.x - 32.0);
                let top_pad = ((available.y - 460.0) * 0.42).max(16.0);

                egui::ScrollArea::vertical().show(ui, |ui| {
                    ui.add_space(top_pad);
                    ui.vertical_centered(|ui| {
                        Frame::new()
                            .fill(p.surface)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(CornerRadius::same(16))
                            .inner_margin(Margin::same(28))
                            .show(ui, |ui| {
                                ui.set_width(card_w - 56.0);
                                ui.with_layout(Layout::top_down(Align::LEFT), |ui| {
                                    ui.horizontal(|ui| {
                                        draw_logo_mark(ui, 40.0, p);
                                        ui.add_space(4.0);
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new("Glitch Samba")
                                                    .size(21.0)
                                                    .strong()
                                                    .color(p.text),
                                            );
                                            ui.label(
                                                RichText::new("Network file browser")
                                                    .size(12.5)
                                                    .color(p.text_secondary),
                                            );
                                        });
                                    });

                                    ui.add_space(16.0);

                                    // Target share pill + expandable settings
                                    Frame::new()
                                        .fill(p.panel)
                                        .stroke(Stroke::new(1.0, p.border))
                                        .corner_radius(CornerRadius::same(10))
                                        .inner_margin(Margin::symmetric(10, 7))
                                        .show(ui, |ui| {
                                            ui.horizontal(|ui| {
                                                ui.label(
                                                    RichText::new(format!(
                                                        "\\\\{}\\{}",
                                                        self.server.trim(),
                                                        self.share.trim()
                                                    ))
                                                    .monospace()
                                                    .size(12.0)
                                                    .color(p.text_secondary),
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        let label = if self.show_conn_settings {
                                                            "Hide"
                                                        } else {
                                                            "Change"
                                                        };
                                                        if ui
                                                            .add(subtle_button(label, p))
                                                            .clicked()
                                                        {
                                                            self.show_conn_settings =
                                                                !self.show_conn_settings;
                                                        }
                                                    },
                                                );
                                            });
                                        });

                                    if self.show_conn_settings {
                                        ui.add_space(8.0);
                                        Frame::new()
                                            .fill(p.panel)
                                            .stroke(Stroke::new(1.0, p.border))
                                            .corner_radius(CornerRadius::same(10))
                                            .inner_margin(Margin::same(12))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new("Server address")
                                                        .size(12.0)
                                                        .color(p.text_secondary),
                                                );
                                                ui.add_sized(
                                                    [ui.available_width(), 30.0],
                                                    egui::TextEdit::singleline(&mut self.server)
                                                        .hint_text("192.168.1.1"),
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    RichText::new("Share name")
                                                        .size(12.0)
                                                        .color(p.text_secondary),
                                                );
                                                ui.add_sized(
                                                    [ui.available_width(), 30.0],
                                                    egui::TextEdit::singleline(&mut self.share)
                                                        .hint_text("usb-share"),
                                                );
                                                ui.add_space(4.0);
                                                ui.label(
                                                    RichText::new("Workgroup / Domain")
                                                        .size(12.0)
                                                        .color(p.text_secondary),
                                                );
                                                ui.add_sized(
                                                    [ui.available_width(), 30.0],
                                                    egui::TextEdit::singleline(&mut self.domain)
                                                        .hint_text("WORKGROUP"),
                                                );
                                            });
                                    }

                                    ui.add_space(16.0);

                                    let mut submit_now = false;

                                    ui.label(
                                        RichText::new("Username")
                                            .size(12.5)
                                            .strong()
                                            .color(p.text_secondary),
                                    );
                                    let user_resp = ui.add_sized(
                                        [ui.available_width(), 34.0],
                                        egui::TextEdit::singleline(&mut self.username)
                                            .hint_text("Enter your username")
                                            .margin(Margin::symmetric(10, 7)),
                                    );
                                    if self.focus_username {
                                        user_resp.request_focus();
                                        self.focus_username = false;
                                    }
                                    if user_resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(Key::Enter))
                                    {
                                        submit_now = true;
                                    }

                                    ui.add_space(10.0);

                                    ui.label(
                                        RichText::new("Password")
                                            .size(12.5)
                                            .strong()
                                            .color(p.text_secondary),
                                    );
                                    let pw_width = ui.available_width() - 62.0;
                                    let pw_resp = ui
                                        .horizontal(|ui| {
                                            let r = ui.add_sized(
                                                [pw_width.max(120.0), 34.0],
                                                egui::TextEdit::singleline(&mut self.password)
                                                    .password(!self.show_password)
                                                    .hint_text("Enter your password")
                                                    .margin(Margin::symmetric(10, 7)),
                                            );
                                            let toggle =
                                                if self.show_password { "Hide" } else { "Show" };
                                            if ui
                                                .add_sized([54.0, 34.0], secondary_button(toggle, p))
                                                .clicked()
                                            {
                                                self.show_password = !self.show_password;
                                            }
                                            r
                                        })
                                        .inner;
                                    if pw_resp.lost_focus()
                                        && ui.input(|i| i.key_pressed(Key::Enter))
                                    {
                                        submit_now = true;
                                    }

                                    if let Some(err) = self.login_error.clone() {
                                        ui.add_space(12.0);
                                        Frame::new()
                                            .fill(p.danger_soft)
                                            .stroke(Stroke::new(1.0, p.danger.gamma_multiply(0.6)))
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(10, 8))
                                            .show(ui, |ui| {
                                                ui.label(
                                                    RichText::new(err)
                                                        .size(12.5)
                                                        .color(p.danger),
                                                );
                                                if let Some(raw) = &self.login_error_raw {
                                                    let link = if self.show_raw_login_error {
                                                        "Hide technical details"
                                                    } else {
                                                        "Show technical details"
                                                    };
                                                    if ui.link(RichText::new(link).size(11.5)).clicked() {
                                                        self.show_raw_login_error =
                                                            !self.show_raw_login_error;
                                                    }
                                                    if self.show_raw_login_error {
                                                        ui.label(
                                                            RichText::new(raw)
                                                                .monospace()
                                                                .size(11.0)
                                                                .color(p.text_secondary),
                                                        );
                                                    }
                                                }
                                            });
                                    }

                                    ui.add_space(18.0);

                                    let can_submit = !self.busy
                                        && !self.username.trim().is_empty()
                                        && !self.server.trim().is_empty()
                                        && !self.share.trim().is_empty();

                                    if self.busy {
                                        Frame::new()
                                            .fill(p.accent.gamma_multiply(0.85))
                                            .corner_radius(CornerRadius::same(8))
                                            .inner_margin(Margin::symmetric(12, 8))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.horizontal(|ui| {
                                                    ui.add(
                                                        egui::Spinner::new()
                                                            .size(16.0)
                                                            .color(Color32::WHITE),
                                                    );
                                                    ui.label(
                                                        RichText::new("Connecting to share…")
                                                            .strong()
                                                            .color(Color32::WHITE),
                                                    );
                                                });
                                            });
                                    } else if ui
                                        .add_enabled(
                                            can_submit,
                                            primary_button("Sign in", p)
                                                .min_size(Vec2::new(ui.available_width(), 38.0)),
                                        )
                                        .clicked()
                                    {
                                        submit_now = true;
                                    }

                                    if submit_now && can_submit {
                                        self.attempt_sign_in();
                                    }

                                    ui.add_space(10.0);
                                    ui.label(
                                        RichText::new("Press Enter to sign in. Credentials are kept only for this session.")
                                            .size(11.5)
                                            .color(p.text_muted),
                                    );
                                });
                            });
                    });
                });
            });
    }

    fn render_header(&mut self, ctx: &egui::Context, p: Palette) {
        egui::TopBottomPanel::top("header")
            .frame(
                Frame::new()
                    .fill(p.panel)
                    .inner_margin(Margin::symmetric(16, 10))
                    .stroke(Stroke::new(1.0, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    draw_logo_mark(ui, 30.0, p);
                    ui.add_space(2.0);
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(self.share.trim())
                                    .size(15.5)
                                    .strong()
                                    .color(p.text),
                            );
                            // Green online dot
                            let (dot_rect, _) =
                                ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                            ui.painter().circle_filled(dot_rect.center(), 4.0, p.success);
                        });
                        ui.label(
                            RichText::new(format!(
                                "{}  ·  {}",
                                self.server.trim(),
                                self.username.trim()
                            ))
                            .size(11.5)
                            .color(p.text_muted),
                        );
                    });

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if icon_button(ui, Icon::SignOut, "Sign out", !self.busy, p).clicked() {
                            self.request_sign_out();
                        }

                        let theme_icon = if self.dark_mode { Icon::Sun } else { Icon::Moon };
                        let theme_tip = if self.dark_mode {
                            "Switch to light theme"
                        } else {
                            "Switch to dark theme"
                        };
                        if icon_button(ui, theme_icon, theme_tip, true, p).clicked() {
                            self.dark_mode = !self.dark_mode;
                            apply_theme(ctx, Palette::for_mode(self.dark_mode));
                        }

                        if let Some(usage) = self.disk_usage {
                            ui.add_space(6.0);
                            draw_storage_pill(ui, usage, p);
                        }

                        let pending = self
                            .transfer_queue
                            .iter()
                            .filter(|item| {
                                matches!(
                                    item.status,
                                    TransferStatus::Queued
                                        | TransferStatus::Running
                                        | TransferStatus::Cancelling
                                )
                            })
                            .count();
                        let transfer_label = if pending == 0 {
                            format!("Transfers ({})", self.transfer_queue.len())
                        } else {
                            format!("Transfers ({pending} active)")
                        };
                        if ui
                            .add(secondary_button(&transfer_label, p))
                            .on_hover_text("View, cancel, and retry file transfers")
                            .clicked()
                        {
                            self.show_transfer_queue = true;
                        }
                    });
                });
            });
    }

    fn render_status_bar(&mut self, ctx: &egui::Context, p: Palette) {
        egui::TopBottomPanel::bottom("status_bar")
            .frame(
                Frame::new()
                    .fill(p.panel)
                    .inner_margin(Margin::symmetric(14, 6))
                    .stroke(Stroke::new(1.0, p.border)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if self.busy {
                        ui.add(egui::Spinner::new().size(13.0).color(p.accent));
                        ui.label(
                            RichText::new(&self.busy_label)
                                .size(12.0)
                                .color(p.text),
                        );
                    } else {
                        ui.label(
                            RichText::new(&self.status_text)
                                .size(12.0)
                                .color(p.text_secondary),
                        );
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(
                            RichText::new("Ctrl+F Search  ·  F2 Rename  ·  F5 Refresh  ·  Del Delete")
                                .size(11.0)
                                .color(p.text_muted),
                        );
                    });
                });
            });
    }

    fn render_transfer_queue(&mut self, ctx: &egui::Context, p: Palette) {
        if !self.show_transfer_queue {
            return;
        }
        let mut open = true;
        let mut cancel_id = None;
        let mut retry_id = None;
        let mut clear_finished = false;
        egui::Window::new("Transfer queue")
            .open(&mut open)
            .default_width(620.0)
            .show(ctx, |ui| {
                ui.label(
                    RichText::new("Transfers run one at a time. Cancelled transfers keep partial data for retry.")
                        .size(12.0)
                        .color(p.text_secondary),
                );
                ui.add_space(8.0);
                if self.transfer_queue.is_empty() {
                    ui.label("No transfers yet.");
                }
                egui::ScrollArea::vertical().max_height(420.0).show(ui, |ui| {
                    for item in &self.transfer_queue {
                        Frame::new()
                            .fill(p.surface)
                            .stroke(Stroke::new(1.0, p.border))
                            .corner_radius(CornerRadius::same(9))
                            .inner_margin(Margin::symmetric(10, 8))
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    ui.label(RichText::new(&item.label).strong().color(p.text));
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.label(
                                            RichText::new(transfer_status_label(item.status))
                                                .size(11.5)
                                                .color(transfer_status_color(item.status, p)),
                                        );
                                    });
                                });
                                if item.status == TransferStatus::Running
                                    || item.status == TransferStatus::Cancelling
                                {
                                    if !item.current_name.is_empty() {
                                        ui.label(
                                            RichText::new(format!(
                                                "{} · {} of {}",
                                                item.current_name,
                                                format_bytes(item.completed_bytes),
                                                format_bytes(item.total_bytes)
                                            ))
                                            .size(11.5)
                                            .color(p.text_secondary),
                                        );
                                    }
                                    let fraction = if item.total_bytes == 0 {
                                        0.0
                                    } else {
                                        item.completed_bytes as f32 / item.total_bytes as f32
                                    };
                                    ui.add(
                                        egui::ProgressBar::new(fraction.clamp(0.0, 1.0))
                                            .show_percentage(),
                                    );
                                } else if item.status == TransferStatus::Complete {
                                    ui.add(egui::ProgressBar::new(1.0).show_percentage());
                                }
                                if let Some(error) = &item.error {
                                    ui.label(RichText::new(error).size(11.0).color(p.danger));
                                }
                                ui.horizontal(|ui| {
                                    if item.status == TransferStatus::Running {
                                        if ui.add(danger_button("Cancel", p)).clicked() {
                                            cancel_id = Some(item.id);
                                        }
                                    } else if matches!(item.status, TransferStatus::Failed | TransferStatus::Cancelled) {
                                        if ui.add(primary_button("Retry", p)).clicked() {
                                            retry_id = Some(item.id);
                                        }
                                    }
                                });
                            });
                        ui.add_space(5.0);
                    }
                });
                if ui
                    .add_enabled(
                        self.transfer_queue.iter().any(|item| {
                            matches!(item.status, TransferStatus::Complete | TransferStatus::Cancelled)
                        }),
                        subtle_button("Clear finished", p),
                    )
                    .clicked()
                {
                    clear_finished = true;
                }
            });

        self.show_transfer_queue = open;
        if let Some(id) = cancel_id {
            if let Some(cancel) = &self.active_cancel {
                cancel.store(true, Ordering::Relaxed);
            }
            if let Some(item) = self.transfer_queue.iter_mut().find(|item| item.id == id) {
                item.status = TransferStatus::Cancelling;
            }
        }
        if let Some(id) = retry_id {
            if let Some(item) = self.transfer_queue.iter_mut().find(|item| item.id == id) {
                item.status = TransferStatus::Queued;
                item.completed_bytes = 0;
                item.total_bytes = 0;
                item.error = None;
            }
            self.start_next_transfer();
        }
        if clear_finished {
            self.transfer_queue.retain(|item| {
                !matches!(item.status, TransferStatus::Complete | TransferStatus::Cancelled)
            });
        }
    }

    fn render_editor_panel(&mut self, ctx: &egui::Context, p: Palette) {
        if self.editor.is_none() {
            return;
        }
        let mut trigger_save = false;
        let mut trigger_close = false;
        let mut trigger_download: Option<String> = None;

        egui::SidePanel::right("editor_panel")
            .resizable(true)
            .default_width(440.0)
            .width_range(320.0..=780.0)
            .frame(
                Frame::new()
                    .fill(p.panel)
                    .inner_margin(Margin::same(14))
                    .stroke(Stroke::new(1.0, p.border)),
            )
            .show(ctx, |ui| {
                if let Some(editor) = &mut self.editor {
                    let name = file_name_from_path(&editor.path).to_owned();
                    let kind = FileKind::from_entry(&name, false);
                    let dirty = editor.is_dirty();

                    ui.horizontal(|ui| {
                        let (icon_rect, _) =
                            ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                        paint_entry_icon(ui.painter(), icon_rect, kind, p);
                        ui.label(
                            RichText::new(&name)
                                .strong()
                                .size(14.5)
                                .color(p.text),
                        );
                        if dirty {
                            Frame::new()
                                .fill(p.warning.gamma_multiply(0.18))
                                .corner_radius(CornerRadius::same(6))
                                .inner_margin(Margin::symmetric(6, 2))
                                .show(ui, |ui| {
                                    ui.label(
                                        RichText::new("Unsaved")
                                            .size(11.0)
                                            .strong()
                                            .color(p.warning),
                                    );
                                });
                        }
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if icon_button(ui, Icon::Close, "Close editor", true, p).clicked() {
                                trigger_close = true;
                            }
                            if icon_button(ui, Icon::Download, "Download file", true, p)
                                .clicked()
                            {
                                trigger_download = Some(editor.path.clone());
                            }
                        });
                    });

                    ui.label(
                        RichText::new(format!("/{}", editor.path))
                            .size(11.5)
                            .color(p.text_muted),
                    );
                    ui.add_space(6.0);

                    ui.horizontal(|ui| {
                        let save_label = if dirty { "Save changes *" } else { "Saved" };
                        if ui
                            .add_enabled(!self.busy && dirty, primary_button(save_label, p))
                            .on_hover_text("Save to share (Ctrl+S)")
                            .clicked()
                        {
                            trigger_save = true;
                        }
                        if dirty
                            && ui
                                .add_enabled(!self.busy, secondary_button("Revert", p))
                                .clicked()
                        {
                            editor.contents = editor.saved_contents.clone();
                        }
                    });

                    ui.add_space(8.0);

                    let avail_h = (ui.available_height() - 28.0).max(160.0);
                    Frame::new()
                        .fill(if p.is_dark {
                            Color32::from_rgb(14, 17, 23)
                        } else {
                            Color32::WHITE
                        })
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            egui::ScrollArea::both()
                                .id_salt("editor_scroll")
                                .max_height(avail_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    ui.add_sized(
                                        [ui.available_width(), avail_h - 16.0],
                                        egui::TextEdit::multiline(&mut editor.contents)
                                            .code_editor()
                                            .frame(false)
                                            .lock_focus(true),
                                    );
                                });
                        });

                    ui.add_space(6.0);
                    let lines = editor.contents.lines().count().max(1);
                    let chars = editor.contents.chars().count();
                    let bytes = editor.contents.len();
                    ui.label(
                        RichText::new(format!(
                            "{lines} lines  ·  {chars} chars  ·  {}  ·  UTF-8",
                            format_bytes(bytes as u64)
                        ))
                        .size(11.5)
                        .color(p.text_muted),
                    );
                }
            });

        if trigger_save {
            if let Some(editor) = &self.editor {
                let path = editor.path.clone();
                let contents = editor.contents.clone();
                let name = file_name_from_path(&path).to_owned();
                self.submit(
                    Operation::SaveFile { path, contents },
                    format!("Saving \"{name}\"…"),
                );
            }
        }
        if let Some(path) = trigger_download {
            self.request_download(&path);
        }
        if trigger_close {
            self.request_close_editor();
        }
    }

    fn render_browser(&mut self, ctx: &egui::Context, p: Palette) {
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(p.bg)
                    .inner_margin(Margin::symmetric(16, 12)),
            )
            .show(ctx, |ui| {
                // Navigation + Breadcrumbs + Search row
                ui.horizontal(|ui| {
                    if icon_button(
                        ui,
                        Icon::Back,
                        "Back (Alt+Left)",
                        !self.busy && !self.history_back.is_empty(),
                        p,
                    )
                    .clicked()
                    {
                        self.navigate_back();
                    }
                    if icon_button(
                        ui,
                        Icon::Forward,
                        "Forward (Alt+Right)",
                        !self.busy && !self.history_forward.is_empty(),
                        p,
                    )
                    .clicked()
                    {
                        self.navigate_forward();
                    }
                    if icon_button(
                        ui,
                        Icon::Up,
                        "Parent folder (Backspace)",
                        !self.busy && !self.path.is_empty(),
                        p,
                    )
                    .clicked()
                    {
                        let parent = parent_path(&self.path);
                        self.search.clear();
                        self.navigate_to(parent);
                    }
                    if icon_button(ui, Icon::Home, "Share root", !self.busy && !self.path.is_empty(), p)
                        .clicked()
                    {
                        self.search.clear();
                        self.navigate_to(String::new());
                    }
                    if icon_button(ui, Icon::Refresh, "Refresh (F5)", !self.busy, p).clicked() {
                        self.refresh();
                    }

                    // Breadcrumbs
                    let search_w = 220.0_f32;
                    let crumb_w = (ui.available_width() - search_w - 16.0).max(160.0);
                    let mut nav_target: Option<String> = None;

                    Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.set_min_width(crumb_w);
                            ui.set_max_width(crumb_w);
                            ui.set_min_height(22.0);
                            egui::ScrollArea::horizontal()
                                .id_salt("breadcrumbs_scroll")
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let is_root = self.path.is_empty();
                                        let root_text = RichText::new("Home")
                                            .size(13.0)
                                            .color(if is_root { p.text } else { p.text_secondary });
                                        let root_text = if is_root { root_text.strong() } else { root_text };
                                        if ui
                                            .add(egui::Button::new(root_text).frame(false))
                                            .clicked()
                                            && !self.busy
                                            && !is_root
                                        {
                                            nav_target = Some(String::new());
                                        }

                                        if !is_root {
                                            let parts: Vec<&str> = self.path.split('/').collect();
                                            let mut acc = String::new();
                                            for (idx, part) in parts.iter().enumerate() {
                                                ui.label(
                                                    RichText::new("/")
                                                        .size(12.5)
                                                        .color(p.text_muted),
                                                );
                                                acc = join_path(&acc, part);
                                                let last = idx + 1 == parts.len();
                                                let label = RichText::new(*part).size(13.0).color(
                                                    if last { p.text } else { p.text_secondary },
                                                );
                                                let label = if last { label.strong() } else { label };
                                                if ui
                                                    .add(egui::Button::new(label).frame(false))
                                                    .clicked()
                                                    && !self.busy
                                                    && !last
                                                {
                                                    nav_target = Some(acc.clone());
                                                }
                                            }
                                        }
                                    });
                                });
                        });

                    if let Some(target) = nav_target {
                        self.search.clear();
                        self.navigate_to(target);
                    }

                    // Search box
                    Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::symmetric(8, 3))
                        .show(ui, |ui| {
                            ui.set_width(search_w - 16.0);
                            ui.horizontal(|ui| {
                                let (sr, _) =
                                    ui.allocate_exact_size(Vec2::splat(15.0), Sense::hover());
                                super::theme::paint_icon(
                                    ui.painter(),
                                    sr,
                                    Icon::Search,
                                    p.text_muted,
                                );
                                let edit_w = if self.search.is_empty() {
                                    ui.available_width()
                                } else {
                                    ui.available_width() - 22.0
                                };
                                let resp = ui.add_sized(
                                    [edit_w.max(60.0), 22.0],
                                    egui::TextEdit::singleline(&mut self.search)
                                        .hint_text("Search folder…")
                                        .frame(false),
                                );
                                if self.focus_search {
                                    resp.request_focus();
                                    self.focus_search = false;
                                }
                                if !self.search.is_empty()
                                    && ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("×").size(15.0).color(p.text_muted),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_text("Clear search")
                                        .clicked()
                                {
                                    self.search.clear();
                                }
                            });
                        });
                });

                ui.add_space(10.0);

                // Action toolbar + summary stats
                let total_folders = self.entries.iter().filter(|e| e.is_directory).count();
                let total_files = self.entries.len().saturating_sub(total_folders);
                let total_bytes: u64 = self
                    .entries
                    .iter()
                    .filter(|e| !e.is_directory)
                    .map(|e| e.size)
                    .sum();

                ui.horizontal(|ui| {
                    if ui
                        .add_enabled(true, primary_button("+ Upload file", p))
                        .on_hover_text("Pick local files to upload (or drag & drop anywhere)")
                        .clicked()
                    {
                        if let Some(files) = rfd::FileDialog::new().pick_files() {
                            if !files.is_empty() {
                                let count = files.len();
                                self.submit(
                                    Operation::UploadItems {
                                        parent: self.path.clone(),
                                        sources: files,
                                        transfer_id: 0,
                                    },
                                    if count == 1 {
                                        "Uploading file…".into()
                                    } else {
                                        format!("Uploading {count} files…")
                                    },
                                );
                            }
                        }
                    }
                    if ui
                        .add_enabled(true, secondary_button("Upload folder", p))
                        .clicked()
                    {
                        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
                            let name = file_name_from_path(&folder.to_string_lossy()).to_owned();
                            self.submit(
                                Operation::UploadItems {
                                    parent: self.path.clone(),
                                    sources: vec![folder],
                                    transfer_id: 0,
                                },
                                format!("Uploading folder \"{name}\"…"),
                            );
                        }
                    }
                    if ui
                        .add_enabled(!self.busy, secondary_button("New folder", p))
                        .clicked()
                    {
                        self.open_modal_create_folder();
                    }
                    if ui
                        .add_enabled(!self.busy, secondary_button("New file", p))
                        .clicked()
                    {
                        self.open_modal_create_file();
                    }

                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let summary = format!(
                            "{total_folders} {}  ·  {total_files} {}  ·  {}",
                            if total_folders == 1 { "folder" } else { "folders" },
                            if total_files == 1 { "file" } else { "files" },
                            format_bytes(total_bytes)
                        );
                        ui.label(RichText::new(summary).size(12.0).color(p.text_muted));
                    });
                });

                ui.add_space(10.0);

                // Reserve space for selection bar if an item is selected
                let selection_bar_h = if self.selected_entry().is_some() { 54.0 } else { 0.0 };
                let table_h = (ui.available_height() - selection_bar_h).max(120.0);

                let visible = self.visible_entries();

                let mut open_entry: Option<Entry> = None;
                let mut download_path: Option<String> = None;
                let mut rename_entry: Option<String> = None;
                let mut delete_entry: Option<String> = None;
                let mut copy_path: Option<String> = None;

                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(0))
                    .show(ui, |ui| {
                        ui.set_min_size(Vec2::new(ui.available_width(), table_h));
                        ui.set_max_height(table_h);

                        let full_w = ui.available_width();
                        let col_type_w = 80.0_f32;
                        let col_size_w = 92.0_f32;
                        let col_mod_w = 136.0_f32;
                        let col_actions_w = 96.0_f32;
                        let col_name_w = (full_w
                            - col_type_w
                            - col_size_w
                            - col_mod_w
                            - col_actions_w
                            - 36.0)
                            .max(180.0);

                        // Header row
                        let (hdr_rect, _) =
                            ui.allocate_exact_size(Vec2::new(full_w, 36.0), Sense::hover());
                        ui.painter().rect_filled(
                            hdr_rect,
                            CornerRadius {
                                nw: 12,
                                ne: 12,
                                sw: 0,
                                se: 0,
                            },
                            p.panel,
                        );
                        ui.painter().line_segment(
                            [hdr_rect.left_bottom(), hdr_rect.right_bottom()],
                            Stroke::new(1.0, p.border),
                        );

                        let mut x = hdr_rect.left() + 14.0;
                        let hdr_cols = [
                            ("Name", SortColumn::Name, col_name_w),
                            ("Type", SortColumn::Type, col_type_w),
                            ("Size", SortColumn::Size, col_size_w),
                            ("Modified", SortColumn::Modified, col_mod_w),
                        ];
                        for (label, col, width) in hdr_cols {
                            let rect = Rect::from_min_size(
                                Pos2::new(x, hdr_rect.top()),
                                Vec2::new(width, hdr_rect.height()),
                            );
                            let resp = ui.interact(
                                rect,
                                Id::new(("sort_col", label)),
                                Sense::click(),
                            );
                            let active = self.sort_col == col;
                            let txt = if active {
                                format!("{label} {}", if self.sort_asc { "▲" } else { "▼" })
                            } else {
                                label.to_owned()
                            };
                            let color = if active || resp.hovered() {
                                p.text
                            } else {
                                p.text_secondary
                            };
                            ui.painter().text(
                                Pos2::new(rect.left() + 2.0, rect.center().y),
                                Align2::LEFT_CENTER,
                                txt,
                                FontId::proportional(12.0),
                                color,
                            );
                            if resp.clicked() {
                                if self.sort_col == col {
                                    self.sort_asc = !self.sort_asc;
                                } else {
                                    self.sort_col = col;
                                    self.sort_asc = true;
                                }
                            }
                            x += width;
                        }

                        // Rows or empty state
                        let body_h = (table_h - 36.0).max(60.0);
                        if visible.is_empty() {
                            let (empty_rect, _) =
                                ui.allocate_exact_size(Vec2::new(full_w, body_h), Sense::hover());
                            ui.allocate_new_ui(
                                egui::UiBuilder::new().max_rect(empty_rect),
                                |ui| {
                                    ui.vertical_centered(|ui| {
                                        ui.add_space((body_h * 0.30).max(20.0));
                                        if self.entries.is_empty() {
                                            ui.label(
                                                RichText::new("This folder is empty")
                                                    .size(16.0)
                                                    .strong()
                                                    .color(p.text),
                                            );
                                            ui.add_space(4.0);
                                            ui.label(
                                                RichText::new(
                                                    "Drag and drop files here, or use the buttons below to get started.",
                                                )
                                                .size(13.0)
                                                .color(p.text_secondary),
                                            );
                                            ui.add_space(14.0);
                                            ui.horizontal(|ui| {
                                                let offset = (ui.available_width() - 230.0) * 0.5;
                                                if offset > 0.0 {
                                                    ui.add_space(offset);
                                                }
                                                if ui
                                                    .add_enabled(
                                                        true,
                                                        primary_button("Upload files", p),
                                                    )
                                                    .clicked()
                                                {
                                                    if let Some(files) =
                                                        rfd::FileDialog::new().pick_files()
                                                    {
                                                        if !files.is_empty() {
                                                            self.submit(
                                                                Operation::UploadItems {
                                                                    parent: self.path.clone(),
                                                                    sources: files,
                                                                    transfer_id: 0,
                                                                },
                                                                "Uploading files…",
                                                            );
                                                        }
                                                    }
                                                }
                                                if ui
                                                    .add_enabled(
                                                        !self.busy,
                                                        secondary_button("New folder", p),
                                                    )
                                                    .clicked()
                                                {
                                                    self.open_modal_create_folder();
                                                }
                                            });
                                        } else {
                                            ui.label(
                                                RichText::new(format!(
                                                    "No items match \"{}\"",
                                                    self.search.trim()
                                                ))
                                                .size(15.5)
                                                .strong()
                                                .color(p.text),
                                            );
                                            ui.add_space(8.0);
                                            if ui.add(secondary_button("Clear search", p)).clicked()
                                            {
                                                self.search.clear();
                                            }
                                        }
                                    });
                                },
                            );
                        } else {
                            egui::ScrollArea::vertical()
                                .id_salt("file_rows")
                                .max_height(body_h)
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    for (idx, entry) in visible.iter().enumerate() {
                                        let row_h = 40.0;
                                        let is_selected = self
                                            .selected_name
                                            .as_deref()
                                            .is_some_and(|s| s == entry.name);
                                        let kind =
                                            FileKind::from_entry(&entry.name, entry.is_directory);

                                        let (row_rect, row_resp) = ui.allocate_exact_size(
                                            Vec2::new(full_w, row_h),
                                            Sense::click(),
                                        );
                                        let hovered = row_resp.hovered();

                                        let bg = if is_selected {
                                            p.accent_soft
                                        } else if hovered {
                                            p.surface_hover
                                        } else if idx % 2 == 1 {
                                            if p.is_dark {
                                                Color32::from_rgba_unmultiplied(255, 255, 255, 6)
                                            } else {
                                                Color32::from_rgba_unmultiplied(15, 23, 42, 6)
                                            }
                                        } else {
                                            Color32::TRANSPARENT
                                        };
                                        ui.painter().rect_filled(row_rect, CornerRadius::ZERO, bg);
                                        if is_selected {
                                            ui.painter().rect_filled(
                                                Rect::from_min_size(
                                                    row_rect.left_top(),
                                                    Vec2::new(3.0, row_h),
                                                ),
                                                CornerRadius::ZERO,
                                                p.accent,
                                            );
                                        }

                                        let mut cx = row_rect.left() + 14.0;
                                        // Icon
                                        let icon_rect = Rect::from_center_size(
                                            Pos2::new(cx + 11.0, row_rect.center().y),
                                            Vec2::splat(22.0),
                                        );
                                        paint_entry_icon(ui.painter(), icon_rect, kind, p);

                                        // Name (clipped gracefully)
                                        let name_rect = Rect::from_min_size(
                                            Pos2::new(cx + 30.0, row_rect.top()),
                                            Vec2::new((col_name_w - 34.0).max(60.0), row_h),
                                        );
                                        let name_color = if is_selected { p.text } else { p.text };
                                        let name_painter = ui.painter().with_clip_rect(name_rect);
                                        name_painter.text(
                                            Pos2::new(name_rect.left(), name_rect.center().y),
                                            Align2::LEFT_CENTER,
                                            &entry.name,
                                            FontId::proportional(13.5),
                                            name_color,
                                        );
                                        cx += col_name_w;

                                        // Type
                                        ui.painter().text(
                                            Pos2::new(cx, row_rect.center().y),
                                            Align2::LEFT_CENTER,
                                            kind.label(),
                                            FontId::proportional(12.5),
                                            p.text_secondary,
                                        );
                                        cx += col_type_w;

                                        // Size
                                        let size_txt = if entry.is_directory {
                                            "—".into()
                                        } else {
                                            format_bytes(entry.size)
                                        };
                                        ui.painter().text(
                                            Pos2::new(cx, row_rect.center().y),
                                            Align2::LEFT_CENTER,
                                            size_txt,
                                            FontId::proportional(12.5),
                                            p.text_secondary,
                                        );
                                        cx += col_size_w;

                                        // Modified
                                        ui.painter().text(
                                            Pos2::new(cx, row_rect.center().y),
                                            Align2::LEFT_CENTER,
                                            format_filetime(entry.modified),
                                            FontId::proportional(12.0),
                                            p.text_muted,
                                        );

                                        // Subtle quick actions on hover or selection
                                        if hovered || is_selected {
                                            let actions_rect = Rect::from_min_max(
                                                Pos2::new(row_rect.right() - col_actions_w - 6.0, row_rect.top() + 5.0),
                                                Pos2::new(row_rect.right() - 8.0, row_rect.bottom() - 5.0),
                                            );
                                            ui.allocate_new_ui(
                                                egui::UiBuilder::new().max_rect(actions_rect),
                                                |ui| {
                                                    ui.with_layout(
                                                        Layout::right_to_left(Align::Center),
                                                        |ui| {
                                                            if icon_button(
                                                                ui,
                                                                Icon::Trash,
                                                                "Delete (Del)",
                                                                !self.busy,
                                                                p,
                                                            )
                                                            .clicked()
                                                            {
                                                                delete_entry =
                                                                    Some(entry.name.clone());
                                                            }
                                                            if icon_button(
                                                                ui,
                                                                Icon::Edit,
                                                                "Rename (F2)",
                                                                !self.busy,
                                                                p,
                                                            )
                                                            .clicked()
                                                            {
                                                                rename_entry =
                                                                    Some(entry.name.clone());
                                                            }
                                                            if !entry.is_directory
                                                                && icon_button(
                                                                    ui,
                                                                    Icon::Download,
                                                                    "Download",
                                                                    !self.busy,
                                                                    p,
                                                                )
                                                                .clicked()
                                                            {
                                                                download_path = Some(join_path(
                                                                    &self.path,
                                                                    &entry.name,
                                                                ));
                                                            }
                                                        },
                                                    );
                                                },
                                            );
                                        }

                                        // Click / double-click
                                        if row_resp.clicked() {
                                            self.selected_name = Some(entry.name.clone());
                                        }
                                        if row_resp.double_clicked() && !self.busy {
                                            self.selected_name = Some(entry.name.clone());
                                            open_entry = Some(entry.clone());
                                        }

                                        // Context menu
                                        row_resp.context_menu(|ui| {
                                            self.selected_name = Some(entry.name.clone());
                                            let open_lbl = kind.primary_action_label();
                                            if ui.button(open_lbl).clicked() {
                                                open_entry = Some(entry.clone());
                                                ui.close_menu();
                                            }
                                            if !entry.is_directory
                                                && ui.button("Download…").clicked()
                                            {
                                                download_path =
                                                    Some(join_path(&self.path, &entry.name));
                                                ui.close_menu();
                                            }
                                            if ui.button("Rename…").clicked() {
                                                rename_entry = Some(entry.name.clone());
                                                ui.close_menu();
                                            }
                                            if ui.button("Copy path").clicked() {
                                                copy_path = Some(format!(
                                                    "/{}",
                                                    join_path(&self.path, &entry.name)
                                                ));
                                                ui.close_menu();
                                            }
                                            ui.separator();
                                            if ui
                                                .button(
                                                    RichText::new("Delete…").color(p.danger),
                                                )
                                                .clicked()
                                            {
                                                delete_entry = Some(entry.name.clone());
                                                ui.close_menu();
                                            }
                                        });
                                    }
                                });
                        }
                    });

                // Contextual selection bar
                if let Some(selected) = self.selected_entry().cloned() {
                    ui.add_space(10.0);
                    let kind = FileKind::from_entry(&selected.name, selected.is_directory);
                    Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0, p.border_strong))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::symmetric(14, 8))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                let (ir, _) =
                                    ui.allocate_exact_size(Vec2::splat(22.0), Sense::hover());
                                paint_entry_icon(ui.painter(), ir, kind, p);
                                ui.vertical(|ui| {
                                    ui.label(
                                        RichText::new(&selected.name)
                                            .strong()
                                            .size(13.0)
                                            .color(p.text),
                                    );
                                    let meta = if selected.is_directory {
                                        format!("Folder  ·  {}", format_filetime(selected.modified))
                                    } else {
                                        format!(
                                            "{}  ·  {}  ·  {}",
                                            kind.label(),
                                            format_bytes(selected.size),
                                            format_filetime(selected.modified)
                                        )
                                    };
                                    ui.label(
                                        RichText::new(meta)
                                            .size(11.5)
                                            .color(p.text_muted),
                                    );
                                });

                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if icon_button(ui, Icon::Close, "Clear selection", true, p)
                                        .clicked()
                                    {
                                        self.selected_name = None;
                                    }
                                    if ui
                                        .add_enabled(!self.busy, danger_button("Delete", p))
                                        .clicked()
                                    {
                                        self.open_modal_delete();
                                    }
                                    if ui
                                        .add_enabled(!self.busy, secondary_button("Rename", p))
                                        .clicked()
                                    {
                                        self.open_modal_rename();
                                    }
                                    if !selected.is_directory
                                        && ui
                                            .add_enabled(
                                                true,
                                                secondary_button("Download", p),
                                            )
                                            .clicked()
                                    {
                                        download_path =
                                            Some(join_path(&self.path, &selected.name));
                                    }
                                    if ui
                                        .add_enabled(
                                            !self.busy,
                                            primary_button(kind.primary_action_label(), p),
                                        )
                                        .clicked()
                                    {
                                        open_entry = Some(selected.clone());
                                    }
                                });
                            });
                        });
                }

                // Process deferred row actions
                if let Some(entry) = open_entry {
                    self.request_open_entry(&entry);
                }
                if let Some(path) = download_path {
                    self.request_download(&path);
                }
                if let Some(name) = rename_entry {
                    self.selected_name = Some(name);
                    self.open_modal_rename();
                }
                if let Some(name) = delete_entry {
                    self.selected_name = Some(name);
                    self.open_modal_delete();
                }
                if let Some(path) = copy_path {
                    ctx.copy_text(path.clone());
                    self.push_toast(ToastKind::Info, format!("Copied path: {path}"));
                }
            });
    }

    fn render_modals(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(modal) = self.modal else {
            return;
        };

        // Dimmed backdrop
        let screen = ctx.screen_rect();
        let backdrop_layer = egui::LayerId::new(Order::Middle, Id::new("modal_backdrop"));
        ctx.layer_painter(backdrop_layer)
            .rect_filled(screen, CornerRadius::ZERO, p.backdrop);

        let mut close_modal = false;

        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            close_modal = true;
        }

        let title = match modal {
            Modal::CreateFolder => "Create new folder",
            Modal::CreateFile => "Create new file",
            Modal::Rename => "Rename item",
            Modal::Delete => "Delete item?",
            Modal::UnsavedChanges(_) => "Unsaved changes",
        };

        egui::Window::new(title)
            .id(Id::new("active_modal"))
            .collapsible(false)
            .resizable(false)
            .title_bar(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(410.0, 0.0))
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(22))
                    .shadow(ctx.style().visuals.window_shadow),
            )
            .show(ctx, |ui| {
                ui.label(RichText::new(title).size(17.5).strong().color(p.text));
                ui.add_space(10.0);

                match modal {
                    Modal::CreateFolder | Modal::CreateFile | Modal::Rename => {
                        let (hint, confirm_label) = match modal {
                            Modal::CreateFolder => ("Folder name", "Create folder"),
                            Modal::CreateFile => ("e.g. notes.txt", "Create file"),
                            _ => ("New name", "Rename"),
                        };

                        let original_name = if modal == Modal::Rename {
                            self.selected_entry().map(|e| e.name.clone())
                        } else {
                            None
                        };

                        let resp = ui.add_sized(
                            [ui.available_width(), 34.0],
                            egui::TextEdit::singleline(&mut self.modal_input)
                                .hint_text(hint)
                                .margin(Margin::symmetric(10, 7)),
                        );
                        if self.modal_needs_focus {
                            resp.request_focus();
                            self.modal_needs_focus = false;
                        }

                        let trimmed = self.modal_input.trim().to_owned();
                        let validation_err = if self.modal_input.is_empty() {
                            None
                        } else if let Some(msg) = validate_name(&trimmed) {
                            Some(msg.to_owned())
                        } else if original_name.as_deref() != Some(trimmed.as_str())
                            && self
                                .entries
                                .iter()
                                .any(|e| e.name.eq_ignore_ascii_case(&trimmed))
                        {
                            Some(format!("\"{trimmed}\" already exists in this folder."))
                        } else {
                            None
                        };

                        if let Some(err) = &validation_err {
                            ui.add_space(6.0);
                            ui.label(RichText::new(err).size(12.0).color(p.danger));
                        } else {
                            ui.add_space(6.0);
                            let help = match modal {
                                Modal::CreateFolder => "A new folder will be created inside the current directory.",
                                Modal::CreateFile => "Creates an empty file you can open and edit right away.",
                                _ => "Enter a new name without slashes or special characters.",
                            };
                            ui.label(RichText::new(help).size(12.0).color(p.text_muted));
                        }

                        let changed_from_orig = match &original_name {
                            Some(orig) => orig != &trimmed,
                            None => true,
                        };
                        let valid = !trimmed.is_empty() && validation_err.is_none() && changed_from_orig;

                        let enter_pressed =
                            resp.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));

                        ui.add_space(16.0);
                        let mut do_confirm = enter_pressed && valid;
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui
                                .add_enabled(!self.busy && valid, primary_button(confirm_label, p))
                                .clicked()
                            {
                                do_confirm = true;
                            }
                            if ui.add(secondary_button("Cancel", p)).clicked() {
                                close_modal = true;
                            }
                        });

                        if do_confirm && !self.busy {
                            match modal {
                                Modal::CreateFolder => {
                                    self.submit(
                                        Operation::CreateFolder {
                                            parent: self.path.clone(),
                                            name: trimmed.clone(),
                                        },
                                        format!("Creating folder \"{trimmed}\"…"),
                                    );
                                }
                                Modal::CreateFile => {
                                    self.submit(
                                        Operation::CreateFile {
                                            parent: self.path.clone(),
                                            name: trimmed.clone(),
                                        },
                                        format!("Creating file \"{trimmed}\"…"),
                                    );
                                }
                                Modal::Rename => {
                                    if let Some(orig) = original_name {
                                        self.submit(
                                            Operation::Rename {
                                                path: join_path(&self.path, &orig),
                                                new_name: trimmed.clone(),
                                            },
                                            format!("Renaming \"{orig}\"…"),
                                        );
                                        self.selected_name = Some(trimmed);
                                    }
                                }
                                _ => {}
                            }
                            close_modal = true;
                        }
                    }
                    Modal::Delete => {
                        if let Some(entry) = self.selected_entry().cloned() {
                            let kind = FileKind::from_entry(&entry.name, entry.is_directory);
                            Frame::new()
                                .fill(p.panel)
                                .stroke(Stroke::new(1.0, p.border))
                                .corner_radius(CornerRadius::same(10))
                                .inner_margin(Margin::same(12))
                                .show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let (ir, _) = ui.allocate_exact_size(
                                            Vec2::splat(26.0),
                                            Sense::hover(),
                                        );
                                        paint_entry_icon(ui.painter(), ir, kind, p);
                                        ui.vertical(|ui| {
                                            ui.label(
                                                RichText::new(&entry.name)
                                                    .strong()
                                                    .size(13.5)
                                                    .color(p.text),
                                            );
                                            let detail = if entry.is_directory {
                                                "Folder (must be empty to delete)".to_owned()
                                            } else {
                                                format!(
                                                    "{} · {}",
                                                    kind.label(),
                                                    format_bytes(entry.size)
                                                )
                                            };
                                            ui.label(
                                                RichText::new(detail)
                                                    .size(12.0)
                                                    .color(p.text_muted),
                                            );
                                        });
                                    });
                                });
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(
                                    "This will permanently delete the item from the network share. This action cannot be undone.",
                                )
                                .size(12.5)
                                .color(p.text_secondary),
                            );
                            ui.add_space(16.0);
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui
                                    .add_enabled(!self.busy, danger_button("Delete permanently", p))
                                    .clicked()
                                {
                                    self.submit(
                                        Operation::Delete {
                                            path: join_path(&self.path, &entry.name),
                                            is_directory: entry.is_directory,
                                        },
                                        format!("Deleting \"{}\"…", entry.name),
                                    );
                                    self.selected_name = None;
                                    close_modal = true;
                                }
                                if ui.add(secondary_button("Cancel", p)).clicked() {
                                    close_modal = true;
                                }
                            });
                        } else {
                            close_modal = true;
                        }
                    }
                    Modal::UnsavedChanges(action) => {
                        let name = self
                            .editor
                            .as_ref()
                            .map(|e| file_name_from_path(&e.path).to_owned())
                            .unwrap_or_default();
                        ui.label(
                            RichText::new(format!(
                                "\"{name}\" has unsaved changes. If you leave without saving, your edits will be lost."
                            ))
                            .size(13.0)
                            .color(p.text_secondary),
                        );
                        ui.add_space(16.0);
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(danger_button("Discard changes", p)).clicked() {
                                close_modal = true;
                                match action {
                                    PendingEditorAction::CloseEditor => {
                                        self.editor = None;
                                    }
                                    PendingEditorAction::OpenPath => {
                                        self.editor = None;
                                        if let Some(next_path) = self.pending_open_path.take() {
                                            let next_name =
                                                file_name_from_path(&next_path).to_owned();
                                            self.submit(
                                                Operation::ReadFile(next_path),
                                                format!("Opening \"{next_name}\"…"),
                                            );
                                        }
                                    }
                                    PendingEditorAction::SignOut => {
                                        self.sign_out();
                                    }
                                }
                            }
                            if ui.add(secondary_button("Keep editing", p)).clicked() {
                                self.pending_open_path = None;
                                close_modal = true;
                            }
                        });
                    }
                }
            });

        if close_modal {
            self.modal = None;
        }
    }

    fn render_preview(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(preview_path) = self.preview.as_ref().map(|pr| pr.path.clone()) else {
            return;
        };
        let name = file_name_from_path(&preview_path).to_owned();
        let mut open = true;
        let mut download_now = false;

        egui::Window::new(format!("Preview: {name}"))
            .id(Id::new("preview_window"))
            .open(&mut open)
            .default_size([840.0, 680.0])
            .min_size([440.0, 340.0])
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(12)),
            )
            .show(ctx, |ui| {
                if let Some(preview) = &mut self.preview {
                    // Toolbar
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new(format_bytes(preview.size))
                                .size(12.0)
                                .color(p.text_muted),
                        );

                        if preview.total_pages > 1 {
                            ui.separator();
                            if ui
                                .add_enabled(preview.page > 0, secondary_button("← Prev", p))
                                .clicked()
                            {
                                preview.page -= 1;
                                load_preview_texture(preview, ctx);
                            }
                            ui.label(
                                RichText::new(format!(
                                    "Page {} of {}",
                                    preview.page + 1,
                                    preview.total_pages
                                ))
                                .size(12.5)
                                .color(p.text),
                            );
                            if ui
                                .add_enabled(
                                    preview.page + 1 < preview.pages.len(),
                                    secondary_button("Next →", p),
                                )
                                .clicked()
                            {
                                preview.page += 1;
                                load_preview_texture(preview, ctx);
                            }
                        }

                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.add(secondary_button("Download", p)).clicked() {
                                download_now = true;
                            }
                            ui.separator();
                            if ui.add(secondary_button("+", p)).on_hover_text("Zoom in").clicked() {
                                preview.fit_to_view = false;
                                preview.zoom = (preview.zoom * 1.25).min(4.0);
                            }
                            let fit_label = if preview.fit_to_view {
                                "Fit"
                            } else {
                                "100%"
                            };
                            if ui
                                .add(secondary_button(
                                    if preview.fit_to_view {
                                        "100%"
                                    } else {
                                        fit_label
                                    },
                                    p,
                                ))
                                .clicked()
                            {
                                if preview.fit_to_view {
                                    preview.fit_to_view = false;
                                    preview.zoom = 1.0;
                                } else {
                                    preview.fit_to_view = true;
                                }
                            }
                            if ui.add(secondary_button("-", p)).on_hover_text("Zoom out").clicked()
                            {
                                preview.fit_to_view = false;
                                preview.zoom = (preview.zoom / 1.25).max(0.2);
                            }
                            let zoom_txt = if preview.fit_to_view {
                                "Fit".to_owned()
                            } else {
                                format!("{:.0}%", preview.zoom * 100.0)
                            };
                            ui.label(RichText::new(zoom_txt).size(12.0).color(p.text_secondary));
                        });
                    });

                    ui.add_space(8.0);

                    Frame::new()
                        .fill(if p.is_dark {
                            Color32::from_rgb(12, 14, 19)
                        } else {
                            Color32::from_rgb(232, 236, 243)
                        })
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(Margin::same(8))
                        .show(ui, |ui| {
                            egui::ScrollArea::both()
                                .id_salt("preview_canvas")
                                .auto_shrink([false, false])
                                .show(ui, |ui| {
                                    if let Some(texture) = &preview.texture {
                                        let available = ui.available_size();
                                        let size = texture.size_vec2();
                                        let scale = if preview.fit_to_view {
                                            (available.x / size.x)
                                                .min(available.y / size.y)
                                                .min(1.0)
                                                .max(0.1)
                                        } else {
                                            preview.zoom
                                        };
                                        let display = size * scale;
                                        ui.vertical_centered(|ui| {
                                            if display.y < available.y {
                                                ui.add_space((available.y - display.y) * 0.5);
                                            }
                                            ui.image((texture.id(), display));
                                        });
                                    }
                                });
                        });
                }
            });

        if download_now {
            self.request_download(&preview_path);
        }
        if !open {
            self.preview = None;
        }
    }

    fn render_unsupported(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(info) = self.unsupported.as_ref() else {
            return;
        };
        let path = info.path.clone();
        let size = info.size;
        let name = file_name_from_path(&path).to_owned();
        let kind = FileKind::from_entry(&name, false);

        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            Order::Middle,
            Id::new("unsupported_backdrop"),
        ))
        .rect_filled(screen, CornerRadius::ZERO, p.backdrop);

        let mut close = false;
        let mut download = false;

        egui::Window::new("Preview unavailable")
            .id(Id::new("unsupported_modal"))
            .title_bar(false)
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
            .fixed_size(Vec2::new(380.0, 0.0))
            .frame(
                Frame::new()
                    .fill(p.surface)
                    .stroke(Stroke::new(1.0, p.border_strong))
                    .corner_radius(CornerRadius::same(14))
                    .inner_margin(Margin::same(24)),
            )
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    let (ir, _) = ui.allocate_exact_size(Vec2::splat(44.0), Sense::hover());
                    paint_entry_icon(ui.painter(), ir, kind, p);
                    ui.add_space(10.0);
                    ui.label(RichText::new(&name).strong().size(15.5).color(p.text));
                    ui.label(
                        RichText::new(format!("{}  ·  {}", kind.label(), format_bytes(size)))
                            .size(12.5)
                            .color(p.text_muted),
                    );
                    ui.add_space(12.0);
                    ui.label(
                        RichText::new(
                            "This file format cannot be previewed or edited inside Glitch Samba. Download it to open on your computer.",
                        )
                        .size(13.0)
                        .color(p.text_secondary),
                    );
                    ui.add_space(18.0);
                    ui.horizontal(|ui| {
                        let offset = (ui.available_width() - 210.0) * 0.5;
                        if offset > 0.0 {
                            ui.add_space(offset);
                        }
                        if ui.add(primary_button("Download file", p)).clicked() {
                            download = true;
                            close = true;
                        }
                        if ui.add(secondary_button("Close", p)).clicked() {
                            close = true;
                        }
                    });
                });
            });

        if download {
            self.request_download(&path);
        }
        if close {
            self.unsupported = None;
        }
    }

    fn render_toasts(&mut self, ctx: &egui::Context, p: Palette) {
        let now = Instant::now();
        self.toasts
            .retain(|toast| now.duration_since(toast.created_at) < toast.duration);
        if self.toasts.is_empty() {
            return;
        }

        let mut dismiss_idx: Option<usize> = None;
        let mut copy_msg: Option<String> = None;

        egui::Area::new(Id::new("toasts_area"))
            .order(Order::Foreground)
            .anchor(Align2::RIGHT_BOTTOM, Vec2::new(-18.0, -40.0))
            .show(ctx, |ui| {
                ui.vertical(|ui| {
                    for (idx, toast) in self.toasts.iter().enumerate() {
                        let accent = match toast.kind {
                            ToastKind::Success => p.success,
                            ToastKind::Info => p.accent,
                            ToastKind::Error => p.danger,
                        };
                        Frame::new()
                            .fill(p.surface)
                            .stroke(Stroke::new(1.0, accent.gamma_multiply(0.65)))
                            .corner_radius(CornerRadius::same(10))
                            .inner_margin(Margin::symmetric(12, 9))
                            .shadow(ctx.style().visuals.popup_shadow)
                            .show(ui, |ui| {
                                ui.set_max_width(360.0);
                                ui.horizontal(|ui| {
                                    let (dot, _) =
                                        ui.allocate_exact_size(Vec2::splat(8.0), Sense::hover());
                                    ui.painter().circle_filled(dot.center(), 4.0, accent);
                                    ui.label(
                                        RichText::new(&toast.message)
                                            .size(12.5)
                                            .color(p.text),
                                    );
                                    if toast.kind == ToastKind::Error
                                        && ui
                                            .add(subtle_button("Copy", p))
                                            .clicked()
                                    {
                                        copy_msg = Some(toast.message.clone());
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                RichText::new("×").size(15.0).color(p.text_muted),
                                            )
                                            .frame(false),
                                        )
                                        .clicked()
                                    {
                                        dismiss_idx = Some(idx);
                                    }
                                });
                            });
                        ui.add_space(6.0);
                    }
                });
            });

        if let Some(msg) = copy_msg {
            ctx.copy_text(msg);
        }
        if let Some(idx) = dismiss_idx {
            self.toasts.remove(idx);
        }
        ctx.request_repaint_after(Duration::from_millis(250));
    }
}

impl eframe::App for SmbApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        let p = Palette::for_mode(self.dark_mode);
        if !self.theme_initialized {
            apply_theme(ctx, p);
            self.theme_initialized = true;
        }

        let progress_updates = self
            .progress_rx
            .as_ref()
            .map(|rx| rx.try_iter().collect::<Vec<_>>())
            .unwrap_or_default();
        for progress in progress_updates {
            self.apply_transfer_progress(progress);
        }

        let received = self.reply_rx.as_ref().map(Receiver::try_recv);
        match received {
            Some(Ok(reply)) => {
                self.reply_rx = None;
                self.finish_transfer(&reply);
                self.apply_reply(ctx, reply);
                self.start_next_transfer();
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.reply_rx = None;
                self.busy = false;
                self.busy_label.clear();
                if let Some(id) = self.active_transfer_id.take() {
                    if let Some(item) = self.transfer_queue.iter_mut().find(|item| item.id == id) {
                        item.status = TransferStatus::Failed;
                        item.error = Some("Transfer worker ended unexpectedly.".into());
                    }
                }
                self.active_cancel = None;
                self.progress_rx = None;
                self.push_toast(ToastKind::Error, "The background operation ended unexpectedly.");
                self.start_next_transfer();
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }

        self.handle_shortcuts(ctx);

        if !self.connected {
            self.render_login(ctx, p);
        } else {
            self.render_header(ctx, p);
            self.render_status_bar(ctx, p);
            self.render_transfer_queue(ctx, p);
            self.render_editor_panel(ctx, p);
            self.render_browser(ctx, p);
            self.render_preview(ctx, p);
            self.render_unsupported(ctx, p);
            self.render_modals(ctx, p);
            self.handle_drag_drop(ctx, p);
        }

        self.render_toasts(ctx, p);

        if self.busy {
            ctx.request_repaint_after(Duration::from_millis(80));
        }
    }
}

fn draw_storage_pill(ui: &mut egui::Ui, usage: DiskUsage, p: Palette) {
    if usage.total_bytes == 0 {
        return;
    }
    let used = usage.total_bytes.saturating_sub(usage.free_bytes);
    let ratio = (used as f32 / usage.total_bytes as f32).clamp(0.0, 1.0);
    let bar_color = if ratio > 0.9 {
        p.danger
    } else if ratio > 0.75 {
        p.warning
    } else {
        p.accent
    };

    Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(8))
        .inner_margin(Margin::symmetric(10, 5))
        .show(ui, |ui| {
            ui.horizontal(|ui| {
                let (bar_rect, _) =
                    ui.allocate_exact_size(Vec2::new(64.0, 6.0), Sense::hover());
                ui.painter()
                    .rect_filled(bar_rect, CornerRadius::same(3), p.border);
                let fill_rect = Rect::from_min_size(
                    bar_rect.left_top(),
                    Vec2::new(bar_rect.width() * ratio, bar_rect.height()),
                );
                ui.painter()
                    .rect_filled(fill_rect, CornerRadius::same(3), bar_color);
                ui.label(
                    RichText::new(format!("{} free", format_bytes(usage.free_bytes)))
                        .size(11.5)
                        .color(p.text_secondary),
                );
            });
        })
        .response
        .on_hover_text(format!(
            "{} used of {} ({:.0}% full)",
            format_bytes(used),
            format_bytes(usage.total_bytes),
            ratio * 100.0
        ));
}

fn transfer_status_label(status: TransferStatus) -> &'static str {
    match status {
        TransferStatus::Queued => "Queued",
        TransferStatus::Running => "Transferring",
        TransferStatus::Cancelling => "Cancelling…",
        TransferStatus::Complete => "Complete",
        TransferStatus::Cancelled => "Cancelled",
        TransferStatus::Failed => "Failed",
    }
}

fn transfer_status_color(status: TransferStatus, p: Palette) -> Color32 {
    match status {
        TransferStatus::Complete => p.success,
        TransferStatus::Failed => p.danger,
        TransferStatus::Cancelled | TransferStatus::Cancelling => p.warning,
        TransferStatus::Queued | TransferStatus::Running => p.text_secondary,
    }
}

fn load_preview_texture(preview: &mut PreviewState, ctx: &egui::Context) {
    if let Some(image) = preview.pages.get(preview.page) {
        let color_image =
            egui::ColorImage::from_rgba_unmultiplied([image.width, image.height], &image.rgba);
        preview.texture = Some(ctx.load_texture(
            format!("preview-{}-{}", preview.path, preview.page),
            color_image,
            egui::TextureOptions::LINEAR,
        ));
    }
}

pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([1120.0, 740.0])
            .with_min_inner_size([760.0, 500.0])
            .with_title("Glitch Samba"),
        ..Default::default()
    };
    eframe::run_native(
        "Glitch Samba",
        options,
        Box::new(|_creation_context| Ok(Box::<SmbApp>::default())),
    )
}
