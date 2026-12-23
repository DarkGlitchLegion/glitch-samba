use std::path::Path;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileKind {
    Folder,
    Image,
    Pdf,
    Text,
    Code,
    Audio,
    Video,
    Archive,
    Binary,
}

impl FileKind {
    pub fn from_entry(name: &str, is_directory: bool) -> Self {
        if is_directory {
            return Self::Folder;
        }
        let ext = name
            .rsplit_once('.')
            .map(|(_, ext)| ext.to_ascii_lowercase())
            .unwrap_or_default();
        match ext.as_str() {
            "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "ico" | "svg" => {
                Self::Image
            }
            "pdf" => Self::Pdf,
            "txt" | "md" | "markdown" | "log" | "csv" | "tsv" | "ini" | "cfg" | "conf" | "env"
            | "rtf" | "nfo" => Self::Text,
            "rs" | "py" | "js" | "mjs" | "cjs" | "ts" | "tsx" | "jsx" | "json" | "toml"
            | "yaml" | "yml" | "xml" | "html" | "htm" | "css" | "scss" | "sh" | "bash"
            | "zsh" | "fish" | "c" | "h" | "cpp" | "hpp" | "cc" | "go" | "java" | "kt"
            | "swift" | "rb" | "php" | "sql" | "lua" | "zig" | "nix" | "vue" | "svelte" => {
                Self::Code
            }
            "mp3" | "wav" | "flac" | "ogg" | "opus" | "m4a" | "aac" | "wma" => Self::Audio,
            "mp4" | "mkv" | "avi" | "mov" | "webm" | "wmv" | "flv" | "m4v" => Self::Video,
            "zip" | "tar" | "gz" | "tgz" | "bz2" | "xz" | "7z" | "rar" | "zst" => Self::Archive,
            _ => Self::Binary,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Folder => "Folder",
            Self::Image => "Image",
            Self::Pdf => "PDF",
            Self::Text => "Text",
            Self::Code => "Code",
            Self::Audio => "Audio",
            Self::Video => "Video",
            Self::Archive => "Archive",
            Self::Binary => "File",
        }
    }

    pub fn primary_action_label(self) -> &'static str {
        match self {
            Self::Folder => "Open",
            Self::Image | Self::Pdf => "Preview",
            Self::Text | Self::Code => "Edit",
            Self::Audio | Self::Video | Self::Archive | Self::Binary => "Open",
        }
    }

    pub fn is_likely_text(self) -> bool {
        matches!(self, Self::Text | Self::Code)
    }
}

pub fn join_path(parent: &str, name: &str) -> String {
    if parent.is_empty() {
        name.to_owned()
    } else {
        format!("{parent}/{name}")
    }
}

pub fn parent_path(path: &str) -> String {
    path.rsplit_once('/')
        .map(|(parent, _)| parent.to_owned())
        .unwrap_or_default()
}

pub fn file_name_from_path(path: &str) -> &str {
    path.rsplit_once('/').map(|(_, name)| name).unwrap_or(path)
}

pub fn local_name(path: &Path) -> Result<String, String> {
    let name = path
        .file_name()
        .ok_or_else(|| format!("{} has no file name", path.display()))?
        .to_string_lossy()
        .into_owned();
    if let Some(reason) = validate_name(&name) {
        return Err(format!("Unsupported local item name \"{name}\": {reason}"));
    }
    Ok(name)
}

/// Returns `None` if valid, or a friendly human-readable validation message if invalid.
pub fn validate_name(name: &str) -> Option<&'static str> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Some("Name cannot be empty.");
    }
    if trimmed == "." || trimmed == ".." {
        return Some("Name cannot be \".\" or \"..\".");
    }
    if trimmed.contains('/') || trimmed.contains('\\') {
        return Some("Name cannot contain slashes (/ or \\).");
    }
    if trimmed
        .chars()
        .any(|c| matches!(c, ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control())
    {
        return Some("Name contains invalid characters (: * ? \" < > |).");
    }
    None
}

pub fn format_bytes(bytes: u64) -> String {
    const KB: f64 = 1024.0;
    const MB: f64 = KB * 1024.0;
    const GB: f64 = MB * 1024.0;
    const TB: f64 = GB * 1024.0;
    let b = bytes as f64;
    if bytes < 1024 {
        format!("{bytes} B")
    } else if b < MB {
        format!("{:.1} KB", b / KB)
    } else if b < GB {
        format!("{:.1} MB", b / MB)
    } else if b < TB {
        format!("{:.2} GB", b / GB)
    } else {
        format!("{:.2} TB", b / TB)
    }
}

/// Formats a Windows FILETIME (100-ns intervals since 1601-01-01 UTC) as `YYYY-MM-DD HH:MM`.
pub fn format_filetime(filetime: u64) -> String {
    const UNIX_EPOCH_OFFSET: u64 = 116_444_736_000_000_000;
    if filetime <= UNIX_EPOCH_OFFSET {
        return "—".into();
    }
    let secs = (filetime - UNIX_EPOCH_OFFSET) / 10_000_000;
    let days = (secs / 86_400) as i64;
    let secs_of_day = secs % 86_400;
    let hour = secs_of_day / 3600;
    let minute = (secs_of_day % 3600) / 60;

    // Howard Hinnant's civil_from_days (UTC).
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = (yoe as i64) + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = if m <= 2 { y + 1 } else { y };

    format!("{y:04}-{m:02}-{d:02} {hour:02}:{minute:02}")
}

/// Turns raw SMB / IO errors into friendlier messages for end users while preserving detail.
pub fn friendly_error(raw: &str) -> String {
    let lower = raw.to_ascii_lowercase();
    if lower.contains("logon failure")
        || lower.contains("status_logon_failure")
        || lower.contains("invalid credentials")
        || lower.contains("wrong password")
    {
        "Incorrect username or password. Please check your credentials and try again.".into()
    } else if lower.contains("connection refused") {
        "Could not connect to the server (port 445 refused). Check that the device is online and SMB sharing is enabled.".into()
    } else if lower.contains("timed out") || lower.contains("timeout") {
        "The connection timed out. Check your network connection and server address.".into()
    } else if lower.contains("network is unreachable") || lower.contains("no route to host") {
        "The server is unreachable on your current network.".into()
    } else if lower.contains("bad_network_name") || lower.contains("share not found") {
        "The requested share name was not found on the server.".into()
    } else if lower.contains("access_denied") || lower.contains("permission denied") {
        "Access denied. Your account may not have permission for this action.".into()
    } else if lower.contains("object_name_collision")
        || lower.contains("already exists")
        || lower.contains("file exists")
    {
        "An item with that name already exists in this folder.".into()
    } else if lower.contains("directory_not_empty") || lower.contains("not empty") {
        "This folder is not empty. Remove the items inside it before deleting.".into()
    } else if lower.contains("object_name_not_found") || lower.contains("no such file") {
        "The file or folder could not be found. It may have been moved or deleted.".into()
    } else if lower.contains("sharing_violation") {
        "This file is currently in use by another program or device.".into()
    } else {
        raw.to_owned()
    }
}
