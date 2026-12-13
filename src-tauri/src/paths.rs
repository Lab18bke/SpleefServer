use crate::error::{AppError, AppResult, IoContext};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub const APP_FOLDER: &str = "SpleefServer";
const POINTER_FILE: &str = "storage.json";

#[derive(Debug, Clone)]
pub struct StorageLayout {
    pub root: PathBuf,
}

impl StorageLayout {
    pub fn new(root: PathBuf) -> Self {
        Self { root }
    }

    pub fn runtimes(&self) -> PathBuf {
        self.root.join("runtimes")
    }

    pub fn downloads(&self) -> PathBuf {
        self.root.join("downloads")
    }

    pub fn instances(&self) -> PathBuf {
        self.root.join("instances")
    }

    pub fn database_dir(&self) -> PathBuf {
        self.root.join("database")
    }

    pub fn database_file(&self) -> PathBuf {
        self.database_dir().join("spleefserver.db")
    }

    pub fn config(&self) -> PathBuf {
        self.root.join("config")
    }

    pub fn sessions(&self) -> PathBuf {
        self.config().join("sessions")
    }

    pub fn assets(&self) -> PathBuf {
        self.root.join("assets")
    }

    pub fn runtime_dir(&self, major: u32) -> PathBuf {
        self.runtimes().join(format!("java-{major}"))
    }

    pub fn instance_dir(&self, id: &str) -> PathBuf {
        self.instances().join(id)
    }

    pub fn managed_subdirectories() -> [&'static str; 6] {
        ["runtimes", "downloads", "instances", "database", "config", "assets"]
    }

    pub fn ensure(&self) -> AppResult<()> {
        for directory in [
            self.root.clone(),
            self.downloads(),
            self.instances(),
            self.database_dir(),
            self.config(),
            self.sessions(),
        ] {
            std::fs::create_dir_all(&directory).io_ctx("create", &directory)?;
        }
        Ok(())
    }
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct StoragePointer {
    root: PathBuf,
}

pub fn default_root() -> AppResult<PathBuf> {
    let app_data = std::env::var_os("APPDATA").ok_or_else(|| {
        AppError::new(
            "appdata_missing",
            "The APPDATA environment variable is not set, so SpleefServer cannot find its data folder.",
        )
    })?;
    Ok(PathBuf::from(app_data).join(APP_FOLDER))
}

fn pointer_path() -> AppResult<PathBuf> {
    Ok(default_root()?.join("config").join(POINTER_FILE))
}

pub fn resolve_active_root() -> AppResult<PathBuf> {
    let default = default_root()?;
    let pointer = pointer_path()?;
    if let Ok(bytes) = std::fs::read(&pointer) {
        if let Ok(parsed) = serde_json::from_slice::<StoragePointer>(&bytes) {
            if parsed.root.is_absolute() && parsed.root.join("database").is_dir() {
                return Ok(parsed.root);
            }
        }
    }
    Ok(default)
}

pub fn write_pointer(root: &Path) -> AppResult<()> {
    let default = default_root()?;
    let pointer = pointer_path()?;
    if same_path(root, &default) {
        if pointer.exists() {
            std::fs::remove_file(&pointer).io_ctx("remove", &pointer)?;
        }
        return Ok(());
    }
    if let Some(parent) = pointer.parent() {
        std::fs::create_dir_all(parent).io_ctx("create", parent)?;
    }
    let bytes = serde_json::to_vec_pretty(&StoragePointer { root: root.to_path_buf() })?;
    write_atomic(&pointer, &bytes)
}

pub fn same_path(left: &Path, right: &Path) -> bool {
    let normalize = |path: &Path| {
        std::fs::canonicalize(path)
            .unwrap_or_else(|_| path.to_path_buf())
            .to_string_lossy()
            .trim_end_matches(['\\', '/'])
            .to_lowercase()
    };
    normalize(left) == normalize(right)
}

pub fn is_within(child: &Path, parent: &Path) -> bool {
    let child = child.to_string_lossy().to_lowercase().replace('/', "\\");
    let parent = parent.to_string_lossy().to_lowercase().replace('/', "\\");
    let parent = parent.trim_end_matches('\\');
    child == parent || child.starts_with(&format!("{parent}\\"))
}

pub fn write_atomic(path: &Path, bytes: &[u8]) -> AppResult<()> {
    let file_name = path
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_else(|| "file".into());
    let temporary = path.with_file_name(format!(".{file_name}.{}.tmp", uuid::Uuid::new_v4().simple()));
    std::fs::write(&temporary, bytes).io_ctx("write", &temporary)?;
    if let Err(error) = std::fs::rename(&temporary, path) {
        let _ = std::fs::remove_file(&temporary);
        return Err(AppError::io("save", path, error));
    }
    Ok(())
}
