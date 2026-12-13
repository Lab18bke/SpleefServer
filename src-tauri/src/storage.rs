use crate::db::Database;
use crate::error::{display_path, AppError, AppResult, IoContext};
use crate::paths::{default_root, is_within, same_path, write_pointer, StorageLayout, APP_FOLDER};
use crate::state::AppState;
use crate::system::{directory_size, free_disk_space};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageInfo {
    pub root: String,
    pub default_root: String,
    pub is_default: bool,
    pub instances_dir: String,
    pub runtimes_dir: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct StorageUsage {
    pub instances_bytes: u64,
    pub runtimes_bytes: u64,
    pub assets_bytes: u64,
    pub other_bytes: u64,
    pub free_bytes: Option<u64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MigrationResult {
    pub info: StorageInfo,
    pub cleanup_warning: Option<String>,
}

pub fn info(layout: &StorageLayout) -> StorageInfo {
    let default = default_root().unwrap_or_default();
    StorageInfo {
        root: display_path(&layout.root),
        is_default: same_path(&layout.root, &default),
        default_root: display_path(&default),
        instances_dir: display_path(&layout.instances()),
        runtimes_dir: display_path(&layout.runtimes()),
    }
}

pub fn usage(layout: &StorageLayout) -> StorageUsage {
    let instances_bytes = directory_size(&layout.instances());
    let runtimes_bytes = directory_size(&layout.runtimes());
    let assets_bytes = directory_size(&layout.assets());
    let other_bytes = directory_size(&layout.database_dir()) + directory_size(&layout.config()) + directory_size(&layout.downloads());
    StorageUsage { instances_bytes, runtimes_bytes, assets_bytes, other_bytes, free_bytes: free_disk_space(&layout.root) }
}

pub fn target_root_for(chosen: &Path) -> PathBuf {
    let already_named = chosen
        .file_name()
        .map(|name| name.to_string_lossy().eq_ignore_ascii_case(APP_FOLDER))
        .unwrap_or(false);
    if already_named {
        chosen.to_path_buf()
    } else {
        chosen.join(APP_FOLDER)
    }
}

fn copy_verified(source: &Path, destination: &Path, skip: &[PathBuf]) -> AppResult<u64> {
    let mut copied = 0u64;
    std::fs::create_dir_all(destination).io_ctx("create", destination)?;
    for entry in std::fs::read_dir(source).io_ctx("read", source)?.flatten() {
        let path = entry.path();
        if skip.iter().any(|excluded| same_path(excluded, &path)) {
            continue;
        }
        let file_type = entry.file_type().io_ctx("read", &path)?;
        let target = destination.join(entry.file_name());
        if file_type.is_symlink() {
            continue;
        }
        if file_type.is_dir() {
            copied += copy_verified(&path, &target, skip)?;
        } else {
            let expected = entry.metadata().io_ctx("read", &path)?.len();
            let written = std::fs::copy(&path, &target).io_ctx("copy", &path)?;
            let actual = std::fs::metadata(&target).io_ctx("verify", &target)?.len();
            if written != expected || actual != expected {
                return Err(AppError::new(
                    "migration_verify_failed",
                    format!("\"{}\" did not copy correctly, so the move was cancelled.", display_path(&path)),
                ));
            }
            copied += 1;
        }
    }
    Ok(copied)
}

pub async fn migrate(app: &AppHandle, chosen: PathBuf) -> AppResult<MigrationResult> {
    let state = app.state::<AppState>();
    let _guard = state.migration.lock().await;
    if state.server.has_active() {
        return Err(AppError::new("server_running", "Stop the running server before moving SpleefServer's storage."));
    }
    if !state.downloads.lock().unwrap_or_else(|p| p.into_inner()).is_empty() {
        return Err(AppError::new("downloads_running", "Wait for Java downloads to finish before moving storage."));
    }
    let old_layout = state.layout();
    let target_root = target_root_for(&chosen);
    if !target_root.is_absolute() {
        return Err(AppError::new("invalid_location", "Choose a full folder path for the new storage location."));
    }
    if same_path(&target_root, &old_layout.root) {
        return Err(AppError::new("same_location", "SpleefServer is already stored there."));
    }
    if is_within(&target_root, &old_layout.root) || is_within(&old_layout.root, &target_root) {
        return Err(AppError::new("nested_location", "The new location can't be inside the current storage folder (or the other way round)."));
    }
    let created_root = !target_root.exists();
    if !created_root {
        let mut entries = std::fs::read_dir(&target_root).io_ctx("read", &target_root)?;
        if entries.next().is_some() {
            return Err(AppError::new(
                "location_not_empty",
                format!("\"{}\" already contains files. Choose an empty folder.", display_path(&target_root)),
            ));
        }
    }
    let required = directory_size(&old_layout.root);
    if let Some(free) = free_disk_space(&target_root) {
        if free < required + 100 * 1_048_576 {
            return Err(AppError::new(
                "insufficient_disk",
                format!("The new location needs about {} MB free but only has {} MB.", required / 1_048_576 + 100, free / 1_048_576),
            ));
        }
    }

    state.db().checkpoint()?;
    let new_layout = StorageLayout::new(target_root.clone());
    let pointer = default_root().map(|root| root.join("config").join("storage.json")).ok();
    let copy_old = old_layout.clone();
    let copy_new = new_layout.clone();
    let copy_result = tokio::task::spawn_blocking(move || -> AppResult<()> {
        std::fs::create_dir_all(&copy_new.root).io_ctx("create", &copy_new.root)?;
        let skip: Vec<PathBuf> = pointer.into_iter().chain([copy_old.downloads()]).collect();
        for sub in StorageLayout::managed_subdirectories() {
            let source = copy_old.root.join(sub);
            if source.is_dir() && sub != "downloads" {
                copy_verified(&source, &copy_new.root.join(sub), &skip)?;
            }
        }
        copy_new.ensure()
    })
    .await
    .map_err(AppError::from)
    .and_then(|result| result);

    let rollback = |root: &Path| {
        if created_root {
            let _ = std::fs::remove_dir_all(root);
        } else if let Ok(entries) = std::fs::read_dir(root) {
            for entry in entries.flatten() {
                let _ = std::fs::remove_dir_all(entry.path()).or_else(|_| std::fs::remove_file(entry.path()));
            }
        }
    };
    if let Err(error) = copy_result {
        rollback(&target_root);
        return Err(error);
    }

    let old_count = state.db().list_instances()?.len();
    let opened = Database::open(&new_layout.database_file(), &new_layout.instances());
    let new_database = match opened {
        Ok(outcome) => outcome.database,
        Err(error) => {
            rollback(&target_root);
            return Err(error);
        }
    };
    let old_root_text = old_layout.root.to_string_lossy().into_owned();
    let new_root_text = new_layout.root.to_string_lossy().into_owned();
    let verified = new_database
        .rewrite_root(&old_root_text, &new_root_text)
        .and_then(|_| new_database.list_instances())
        .map(|instances| instances.len() == old_count && instances.iter().all(|i| is_within(Path::new(&i.directory), &new_layout.instances())));
    match verified {
        Ok(true) => {}
        Ok(false) => {
            drop(new_database);
            rollback(&target_root);
            return Err(AppError::new("migration_verify_failed", "The moved database didn't match the original, so the move was cancelled."));
        }
        Err(error) => {
            drop(new_database);
            rollback(&target_root);
            return Err(error);
        }
    }
    for record in new_database.list_instances()? {
        let _ = new_database.save_instance(&record);
    }
    if let Err(error) = write_pointer(&new_layout.root) {
        drop(new_database);
        rollback(&target_root);
        return Err(error);
    }

    state.replace_storage(new_layout.clone(), new_database);
    state.textures.load_cached(&new_layout);

    let mut failures = Vec::new();
    let default = default_root().unwrap_or_default();
    for sub in StorageLayout::managed_subdirectories() {
        let path = old_layout.root.join(sub);
        if !path.exists() {
            continue;
        }
        if sub == "config" && same_path(&old_layout.root, &default) {
            if let Ok(entries) = std::fs::read_dir(&path) {
                for entry in entries.flatten() {
                    if entry.file_name().to_string_lossy().eq_ignore_ascii_case("storage.json") {
                        continue;
                    }
                    let result = if entry.path().is_dir() { std::fs::remove_dir_all(entry.path()) } else { std::fs::remove_file(entry.path()) };
                    if result.is_err() {
                        failures.push(display_path(&entry.path()));
                    }
                }
            }
            continue;
        }
        if std::fs::remove_dir_all(&path).is_err() {
            failures.push(display_path(&path));
        }
    }
    if !same_path(&old_layout.root, &default) {
        let _ = std::fs::remove_dir(&old_layout.root);
    }
    let cleanup_warning = (!failures.is_empty()).then(|| {
        format!("Your data was moved successfully, but some old files couldn't be removed and can be deleted manually: {}", failures.join(", "))
    });
    Ok(MigrationResult { info: info(&new_layout), cleanup_warning })
}
