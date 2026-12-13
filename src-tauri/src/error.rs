use serde::Serialize;
use std::fmt;
use std::path::Path;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AppError {
    pub code: String,
    pub message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub data: Option<serde_json::Value>,
}

pub type AppResult<T> = Result<T, AppError>;

impl AppError {
    pub fn new(code: &str, message: impl Into<String>) -> Self {
        Self {
            code: code.to_owned(),
            message: message.into(),
            detail: None,
            data: None,
        }
    }

    pub fn with_detail(mut self, detail: impl fmt::Display) -> Self {
        self.detail = Some(detail.to_string());
        self
    }

    pub fn with_data(mut self, data: serde_json::Value) -> Self {
        self.data = Some(data);
        self
    }

    pub fn internal(message: impl Into<String>) -> Self {
        Self::new("internal", message)
    }

    pub fn io(action: &str, path: &Path, error: std::io::Error) -> Self {
        let shown = display_path(path);
        let (code, message) = match error.kind() {
            std::io::ErrorKind::NotFound => (
                "not_found",
                format!("Could not {action} \"{shown}\" because it does not exist."),
            ),
            std::io::ErrorKind::PermissionDenied => (
                "permission_denied",
                format!(
                    "Windows denied permission to {action} \"{shown}\". Close any program using it and check the folder's permissions."
                ),
            ),
            std::io::ErrorKind::AlreadyExists => (
                "already_exists",
                format!("Could not {action} \"{shown}\" because something with that name already exists."),
            ),
            std::io::ErrorKind::StorageFull => (
                "disk_full",
                format!("Could not {action} \"{shown}\" because the disk is full."),
            ),
            _ if error.raw_os_error() == Some(32) || error.raw_os_error() == Some(33) => (
                "file_in_use",
                format!(
                    "Could not {action} \"{shown}\" because another process is using it. If the server is running, stop it first."
                ),
            ),
            _ => ("io", format!("Could not {action} \"{shown}\".")),
        };
        Self::new(code, message).with_detail(error)
    }
}

impl fmt::Display for AppError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match &self.detail {
            Some(detail) => write!(formatter, "{} ({detail})", self.message),
            None => write!(formatter, "{}", self.message),
        }
    }
}

impl std::error::Error for AppError {}

impl From<rusqlite::Error> for AppError {
    fn from(error: rusqlite::Error) -> Self {
        Self::new("database", "SpleefServer's database reported an error.").with_detail(error)
    }
}

impl From<serde_json::Error> for AppError {
    fn from(error: serde_json::Error) -> Self {
        Self::new("invalid_data", "Stored data could not be read.").with_detail(error)
    }
}

impl From<reqwest::Error> for AppError {
    fn from(error: reqwest::Error) -> Self {
        let message = if error.is_timeout() {
            "The download server took too long to respond. Check your internet connection and try again."
        } else if error.is_connect() {
            "Could not connect to the download server. Check your internet connection and try again."
        } else {
            "A network request failed."
        };
        Self::new("network", message).with_detail(error)
    }
}

impl From<tauri::Error> for AppError {
    fn from(error: tauri::Error) -> Self {
        Self::internal("The application window reported an error.").with_detail(error)
    }
}

impl From<tokio::task::JoinError> for AppError {
    fn from(error: tokio::task::JoinError) -> Self {
        Self::internal("A background task stopped unexpectedly.").with_detail(error)
    }
}

pub trait IoContext<T> {
    fn io_ctx(self, action: &str, path: &Path) -> AppResult<T>;
}

impl<T> IoContext<T> for std::io::Result<T> {
    fn io_ctx(self, action: &str, path: &Path) -> AppResult<T> {
        self.map_err(|error| AppError::io(action, path, error))
    }
}

pub fn display_path(path: &Path) -> String {
    let text = path.to_string_lossy();
    match text.strip_prefix(r"\\?\UNC\") {
        Some(rest) => format!(r"\\{rest}"),
        None => text.strip_prefix(r"\\?\").unwrap_or(&text).to_owned(),
    }
}
