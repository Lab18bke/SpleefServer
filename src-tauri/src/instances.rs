use crate::error::{AppError, AppResult, IoContext};
use crate::launch::{desired_runtime_major, eula_accepted, validate_memory, SERVER_JAR};
use crate::models::{InstanceRecord, RuntimeMode};
use crate::state::AppState;
use crate::system::free_disk_space;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spleef_supervisor_protocol::now_ms;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use tauri::{AppHandle, Emitter, Manager};

pub const COPY_PROGRESS_EVENT: &str = "instance://copy-progress";

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CreateInstanceRequest {
    pub name: String,
    pub jar_token: String,
    pub min_ram_mb: u32,
    pub max_ram_mb: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceView {
    #[serde(flatten)]
    pub record: InstanceRecord,
    pub motd: Option<String>,
    pub icon_revision: Option<i64>,
    pub effective_runtime: u32,
    pub runtime_automatic: bool,
    pub runtime_installed: bool,
    pub eula_accepted: bool,
    pub attention_reason: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedJar {
    pub token: String,
    pub file_name: String,
    pub size: u64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct CopyProgress {
    token: String,
    copied: u64,
    total: u64,
}

pub fn validate_instance_name(name: &str) -> AppResult<String> {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return Err(AppError::new("invalid_name", "Give the instance a name."));
    }
    if trimmed.chars().count() > 48 {
        return Err(AppError::new("invalid_name", "Instance names can be at most 48 characters long."));
    }
    if trimmed.chars().any(char::is_control) {
        return Err(AppError::new("invalid_name", "Instance names can't contain control characters."));
    }
    Ok(trimmed.to_owned())
}

pub fn read_motd(directory: &Path) -> Option<String> {
    let content = std::fs::read_to_string(directory.join("server.properties")).ok()?;
    content.lines().find_map(|line| {
        let value = line.trim_start().strip_prefix("motd=")?;
        Some(unescape_properties(value))
    })
}

fn unescape_properties(value: &str) -> String {
    let mut output = String::with_capacity(value.len());
    let mut chars = value.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '\\' {
            output.push(c);
            continue;
        }
        match chars.next() {
            Some('u') => {
                let hex: String = chars.by_ref().take(4).collect();
                if let Some(decoded) = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32) {
                    output.push(decoded);
                }
            }
            Some('n') => output.push('\n'),
            Some('t') => output.push('\t'),
            Some(other) => output.push(other),
            None => {}
        }
    }
    output
}

pub fn view(state: &AppState, record: InstanceRecord, installed: &[u32]) -> InstanceView {
    let directory = PathBuf::from(&record.directory);
    let icon_revision = std::fs::metadata(directory.join("server-icon.png"))
        .ok()
        .and_then(|m| m.modified().ok())
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_millis() as i64);
    let (effective_runtime, runtime_automatic) = desired_runtime_major(&record, installed);
    let attention_reason = state.db().recovery_for(&record.id).ok().flatten().and_then(|r| r.attention_reason);
    InstanceView {
        motd: read_motd(&directory),
        icon_revision,
        runtime_installed: installed.contains(&effective_runtime),
        effective_runtime,
        runtime_automatic,
        eula_accepted: eula_accepted(&directory),
        attention_reason,
        record,
    }
}

pub fn list(state: &AppState) -> AppResult<Vec<InstanceView>> {
    let database = state.db();
    let installed: Vec<u32> = database.list_runtimes()?.iter().map(|r| r.major).collect();
    Ok(database.list_instances()?.into_iter().map(|record| view(state, record, &installed)).collect())
}

pub fn get(state: &AppState, id: &str) -> AppResult<InstanceView> {
    let database = state.db();
    let installed: Vec<u32> = database.list_runtimes()?.iter().map(|r| r.major).collect();
    Ok(view(state, database.get_instance(id)?, &installed))
}

pub fn describe_pick(state: &AppState, token: &str) -> AppResult<PickedJar> {
    let paths = state.peek_pick(token).ok_or_else(expired_pick)?;
    let jar = single_jar(&paths)?;
    let metadata = std::fs::metadata(&jar).io_ctx("read", &jar)?;
    Ok(PickedJar {
        token: token.to_owned(),
        file_name: jar.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default(),
        size: metadata.len(),
    })
}

fn expired_pick() -> AppError {
    AppError::new("selection_expired", "The selected file is no longer available. Choose it again.")
}

fn single_jar(paths: &[PathBuf]) -> AppResult<PathBuf> {
    let [path] = paths else {
        return Err(AppError::new("invalid_selection", "Choose exactly one server .jar file."));
    };
    let is_jar = path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("jar"));
    if !is_jar || !path.is_file() {
        return Err(AppError::new("invalid_jar", "That isn't a .jar file. Choose the Minecraft server JAR."));
    }
    Ok(path.clone())
}

fn copy_with_progress(app: &AppHandle, token: &str, source: &Path, destination: &Path) -> AppResult<(u64, String)> {
    let mut input = std::fs::File::open(source).io_ctx("open", source)?;
    let total = input.metadata().map(|m| m.len()).unwrap_or(0);
    let mut output = std::fs::File::create(destination).io_ctx("create", destination)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    let mut copied = 0u64;
    let mut last = std::time::Instant::now() - std::time::Duration::from_secs(1);
    loop {
        let read = input.read(&mut buffer).io_ctx("read", source)?;
        if read == 0 {
            break;
        }
        output.write_all(&buffer[..read]).io_ctx("write", destination)?;
        hasher.update(&buffer[..read]);
        copied += read as u64;
        if last.elapsed().as_millis() >= 80 || copied == total {
            last = std::time::Instant::now();
            let _ = app.emit(COPY_PROGRESS_EVENT, CopyProgress { token: token.to_owned(), copied, total });
        }
    }
    output.flush().io_ctx("write", destination)?;
    Ok((copied, hex::encode(hasher.finalize())))
}

pub async fn create(app: &AppHandle, request: CreateInstanceRequest) -> AppResult<InstanceView> {
    let state = app.state::<AppState>();
    let name = validate_instance_name(&request.name)?;
    validate_memory(request.min_ram_mb, request.max_ram_mb)?;
    let paths = state.peek_pick(&request.jar_token).ok_or_else(expired_pick)?;
    let source = single_jar(&paths)?;
    let original_name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "server.jar".into());
    let layout = state.layout();
    let source_size = std::fs::metadata(&source).io_ctx("read", &source)?.len();
    if let Some(free) = free_disk_space(&layout.instances()) {
        if free < source_size.saturating_mul(2) + 200 * 1_048_576 {
            return Err(AppError::new("insufficient_disk", "There isn't enough free disk space to create this instance."));
        }
    }

    let id = uuid::Uuid::new_v4().simple().to_string();
    let directory = layout.instance_dir(&id);
    std::fs::create_dir_all(&directory).io_ctx("create", &directory)?;
    let cleanup = |directory: &Path| {
        let _ = std::fs::remove_dir_all(directory);
    };

    let task_app = app.clone();
    let token = request.jar_token.clone();
    let jar_path = directory.join(SERVER_JAR);
    let copy_source = source.clone();
    let copy_target = jar_path.clone();
    let copied = tokio::task::spawn_blocking(move || copy_with_progress(&task_app, &token, &copy_source, &copy_target)).await;
    let (jar_size, jar_sha256) = match copied.map_err(AppError::from).and_then(|r| r) {
        Ok(result) => result,
        Err(error) => {
            cleanup(&directory);
            return Err(error);
        }
    };

    let inspect_path = jar_path.clone();
    let inspection = match tokio::task::spawn_blocking(move || crate::jar::inspect(&inspect_path)).await.map_err(AppError::from).and_then(|r| r) {
        Ok(inspection) => inspection,
        Err(error) => {
            cleanup(&directory);
            return Err(error);
        }
    };
    let requirement = state.compat.read().unwrap_or_else(|p| p.into_inner()).resolve(&inspection);

    let record = InstanceRecord {
        id: id.clone(),
        name,
        directory: directory.to_string_lossy().into_owned(),
        original_jar_name: original_name,
        jar_size,
        jar_sha256,
        detection: inspection,
        requirement,
        runtime_mode: RuntimeMode::Auto,
        runtime_major: None,
        min_ram_mb: request.min_ram_mb,
        max_ram_mb: request.max_ram_mb,
        jvm_args: Vec::new(),
        jvm_preset: "default".into(),
        server_args: vec!["--nogui".into()],
        jar_trusted: false,
        created_at: now_ms(),
        last_started_at: None,
    };
    let database = state.db();
    if let Err(error) = database.insert_instance(&record) {
        cleanup(&directory);
        return Err(error);
    }
    state.take_pick(&request.jar_token);
    let installed: Vec<u32> = database.list_runtimes()?.iter().map(|r| r.major).collect();
    Ok(view(&state, record, &installed))
}

pub fn delete(app: &AppHandle, id: &str) -> AppResult<()> {
    let state = app.state::<AppState>();
    if state.server.active_instance().as_deref() == Some(id) {
        return Err(AppError::new("instance_running", "Stop the server before deleting this instance."));
    }
    let database = state.db();
    let record = database.get_instance(id)?;
    let layout = state.layout();
    let directory = PathBuf::from(&record.directory);
    if !crate::paths::is_within(&directory, &layout.instances()) || crate::paths::same_path(&directory, &layout.instances()) {
        return Err(AppError::new("unsafe_path", "This instance's folder is outside SpleefServer's instances directory, so it was not deleted."));
    }
    if directory.exists() {
        std::fs::remove_dir_all(&directory).io_ctx("delete", &directory)?;
    }
    database.delete_instance(id)?;
    for suffix in ["launch.json", "state.json"] {
        let _ = std::fs::remove_file(layout.sessions().join(format!("{id}.{suffix}")));
    }
    state.server.forget(id);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unescapes_motd() {
        assert_eq!(unescape_properties(r"A Minecraft Server"), "A Minecraft Server");
        assert_eq!(unescape_properties(r"§aGreen §rnormal"), "§aGreen §rnormal");
        assert_eq!(unescape_properties(r"Line\nTwo \= ok"), "Line\nTwo = ok");
    }

    #[test]
    fn validates_names() {
        assert!(validate_instance_name("  ").is_err());
        assert_eq!(validate_instance_name("  Survival ").unwrap(), "Survival");
        assert!(validate_instance_name(&"x".repeat(49)).is_err());
    }
}
