use crate::error::{display_path, AppError, AppResult};
use crate::files::{DirectoryListing, ImportOutcome, InstanceFs, TextDocument};
use crate::instances::{self, CreateInstanceRequest, InstanceView, PickedJar};
use crate::launch::{self, LaunchPreview, EULA_URL};
use crate::models::{RuntimeMode, RuntimeRecord, StartupConfigUpdate};
use crate::network::{connection_info, ConnectionInfo};
use crate::runtimes::{self, RemoteRuntime};
use crate::server::{ConsoleLine, ServerOverview, ServerSnapshot};
use crate::settings::AppSettings;
use crate::state::{AppState, Notice};
use crate::storage::{self, MigrationResult, StorageInfo, StorageUsage};
use crate::system::{memory_status, MemoryStatus};
use crate::textures::{self, LocalVersion, TextureStatus};
use serde::Serialize;
use std::path::{Path, PathBuf};
use tauri::{AppHandle, Manager, State};
use tauri_plugin_dialog::DialogExt;
use tauri_plugin_opener::OpenerExt;
use tokio::sync::oneshot;

type CommandResult<T> = Result<T, AppError>;

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Bootstrap {
    version: String,
    settings: AppSettings,
    storage: StorageInfo,
    textures: TextureStatus,
    overview: ServerOverview,
    notices: Vec<Notice>,
    memory: MemoryStatus,
    eula_url: String,
    compatibility_revision: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeView {
    #[serde(flatten)]
    record: RuntimeRecord,
    in_use: bool,
    used_by: Vec<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PickedLocation {
    token: String,
    path: String,
    target: String,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UploadResult {
    #[serde(flatten)]
    outcome: ImportOutcome,
    token: Option<String>,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DeleteInspection {
    is_directory: bool,
    contains_world: bool,
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ArgumentTest {
    ok: bool,
    output: String,
}

fn instance_fs(state: &AppState, id: &str) -> AppResult<InstanceFs> {
    let record = state.db().get_instance(id)?;
    InstanceFs::new(Path::new(&record.directory))
}

async fn pick_files(app: &AppHandle, title: &str, multiple: bool, filter: Option<(&str, &[&str])>) -> Option<Vec<PathBuf>> {
    let (sender, receiver) = oneshot::channel();
    let mut dialog = app.dialog().file().set_title(title);
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    if let Some((name, extensions)) = filter {
        dialog = dialog.add_filter(name, extensions);
    }
    if multiple {
        dialog.pick_files(move |paths| {
            let _ = sender.send(paths.map(|list| list.into_iter().filter_map(|p| p.into_path().ok()).collect()));
        });
    } else {
        dialog.pick_file(move |path| {
            let _ = sender.send(path.and_then(|p| p.into_path().ok()).map(|p| vec![p]));
        });
    }
    receiver.await.ok().flatten()
}

#[tauri::command]
pub fn app_bootstrap(state: State<'_, AppState>) -> CommandResult<Bootstrap> {
    let notices = std::mem::take(&mut *state.notices.lock().unwrap_or_else(|p| p.into_inner()));
    Ok(Bootstrap {
        version: env!("CARGO_PKG_VERSION").into(),
        settings: state.settings(),
        storage: storage::info(&state.layout()),
        textures: state.textures.status(),
        overview: state.server.overview(),
        notices,
        memory: memory_status(),
        eula_url: EULA_URL.into(),
        compatibility_revision: state.compat.read().unwrap_or_else(|p| p.into_inner()).revision.clone(),
    })
}

#[tauri::command]
pub fn app_take_notices(state: State<'_, AppState>) -> Vec<Notice> {
    std::mem::take(&mut *state.notices.lock().unwrap_or_else(|p| p.into_inner()))
}

#[tauri::command]
pub fn app_exit(app: AppHandle, state: State<'_, AppState>, stop_server: bool) -> CommandResult<()> {
    if stop_server {
        if let Some(id) = state.server.active_instance() {
            state.server.stop(&app, &id)?;
        }
    }
    app.exit(0);
    Ok(())
}

#[tauri::command]
pub fn system_memory() -> MemoryStatus {
    memory_status()
}

#[tauri::command]
pub fn connection_details() -> ConnectionInfo {
    connection_info()
}

#[tauri::command]
pub fn open_app_data_dir(app: AppHandle, state: State<'_, AppState>) -> CommandResult<()> {
    let root = state.layout().root;
    app.opener().open_path(display_path(&root), None::<&str>).map_err(|e| AppError::new("open_failed", "The folder could not be opened.").with_detail(e))
}

#[tauri::command]
pub fn open_instances_dir(app: AppHandle, state: State<'_, AppState>) -> CommandResult<()> {
    let directory = state.layout().instances();
    app.opener().open_path(display_path(&directory), None::<&str>).map_err(|e| AppError::new("open_failed", "The folder could not be opened.").with_detail(e))
}

#[tauri::command]
pub fn open_instance_dir(app: AppHandle, state: State<'_, AppState>, id: String) -> CommandResult<()> {
    let fs = instance_fs(&state, &id)?;
    app.opener().open_path(display_path(fs.root()), None::<&str>).map_err(|e| AppError::new("open_failed", "The folder could not be opened.").with_detail(e))
}

#[tauri::command]
pub fn open_eula(app: AppHandle) -> CommandResult<()> {
    app.opener().open_url(EULA_URL, None::<&str>).map_err(|e| AppError::new("open_failed", "The EULA page could not be opened.").with_detail(e))
}

#[tauri::command]
pub fn settings_update(state: State<'_, AppState>, settings: AppSettings) -> CommandResult<AppSettings> {
    let sanitized = settings.sanitized();
    sanitized.save(&state.layout())?;
    *state.settings.write().unwrap_or_else(|p| p.into_inner()) = sanitized.clone();
    Ok(sanitized)
}

#[tauri::command]
pub fn textures_status(state: State<'_, AppState>) -> TextureStatus {
    state.textures.status()
}

#[tauri::command]
pub async fn textures_local_versions() -> Vec<LocalVersion> {
    tokio::task::spawn_blocking(textures::local_versions).await.unwrap_or_default()
}

#[tauri::command]
pub async fn textures_import_local(app: AppHandle, version: Option<String>) -> CommandResult<TextureStatus> {
    let result = textures::import_local(&app, version.clone()).await?;
    let state = app.state::<AppState>();
    let mut settings = state.settings();
    settings.texture_source = version;
    let _ = settings.save(&state.layout());
    *state.settings.write().unwrap_or_else(|p| p.into_inner()) = settings;
    Ok(result)
}

#[tauri::command]
pub async fn textures_download_official(app: AppHandle) -> CommandResult<TextureStatus> {
    textures::download_official(&app).await
}

#[tauri::command]
pub fn instances_list(state: State<'_, AppState>) -> CommandResult<Vec<InstanceView>> {
    instances::list(&state)
}

#[tauri::command]
pub fn instance_get(state: State<'_, AppState>, id: String) -> CommandResult<InstanceView> {
    instances::get(&state, &id)
}

#[tauri::command]
pub async fn pick_server_jar(app: AppHandle) -> CommandResult<Option<PickedJar>> {
    let Some(paths) = pick_files(&app, "Choose a Minecraft server JAR", false, Some(("Minecraft server JAR", &["jar"]))).await else {
        return Ok(None);
    };
    let state = app.state::<AppState>();
    let token = state.register_pick(paths);
    instances::describe_pick(&state, &token).map(Some)
}

#[tauri::command]
pub fn describe_dropped_jar(state: State<'_, AppState>, token: String) -> CommandResult<PickedJar> {
    instances::describe_pick(&state, &token)
}

#[tauri::command]
pub async fn instance_create(app: AppHandle, request: CreateInstanceRequest) -> CommandResult<InstanceView> {
    instances::create(&app, request).await
}

#[tauri::command]
pub fn instance_rename(state: State<'_, AppState>, id: String, name: String) -> CommandResult<InstanceView> {
    let database = state.db();
    let mut record = database.get_instance(&id)?;
    record.name = instances::validate_instance_name(&name)?;
    database.save_instance(&record)?;
    instances::get(&state, &id)
}

#[tauri::command]
pub fn instance_delete(app: AppHandle, id: String) -> CommandResult<()> {
    instances::delete(&app, &id)
}

#[tauri::command]
pub fn instance_trust_jar(state: State<'_, AppState>, id: String) -> CommandResult<InstanceView> {
    let database = state.db();
    let mut record = database.get_instance(&id)?;
    record.jar_trusted = true;
    database.save_instance(&record)?;
    instances::get(&state, &id)
}

#[tauri::command]
pub fn instance_update_startup(state: State<'_, AppState>, id: String, update: StartupConfigUpdate) -> CommandResult<InstanceView> {
    launch::validate_startup(&update)?;
    let database = state.db();
    if update.runtime_mode == RuntimeMode::Manual {
        let major = update.runtime_major.unwrap_or_default();
        if database.get_runtime(major)?.is_none() {
            return Err(AppError::new("runtime_missing", format!("Java {major} isn't installed. Install it from Settings first.")));
        }
    }
    let mut record = database.get_instance(&id)?;
    record.runtime_mode = update.runtime_mode;
    record.runtime_major = if update.runtime_mode == RuntimeMode::Manual { update.runtime_major } else { None };
    record.min_ram_mb = update.min_ram_mb;
    record.max_ram_mb = update.max_ram_mb;
    record.jvm_args = update.jvm_args;
    record.jvm_preset = update.jvm_preset;
    record.server_args = update.server_args;
    database.save_instance(&record)?;
    instances::get(&state, &id)
}

#[tauri::command]
pub fn instance_preview(state: State<'_, AppState>, id: String) -> CommandResult<LaunchPreview> {
    let database = state.db();
    let record = database.get_instance(&id)?;
    launch::preview(&database, &record)
}

#[tauri::command]
pub fn instance_jvm_preset(preset: String, java_major: u32, max_ram_mb: u32) -> CommandResult<Vec<String>> {
    launch::jvm_preset(&preset, java_major, max_ram_mb).ok_or_else(|| AppError::new("unknown_preset", "That preset doesn't exist."))
}

#[tauri::command]
pub async fn instance_test_jvm_args(state: State<'_, AppState>, java_major: u32, args: Vec<String>) -> CommandResult<ArgumentTest> {
    let record = state
        .db()
        .get_runtime(java_major)?
        .ok_or_else(|| AppError::new("runtime_missing", format!("Java {java_major} isn't installed.")))?;
    for argument in &args {
        if argument.contains(['\n', '\r', '\0']) || !argument.starts_with('-') {
            return Err(AppError::new("invalid_argument", format!("\"{argument}\" isn't a valid JVM option.")));
        }
    }
    let output = tokio::time::timeout(
        std::time::Duration::from_secs(30),
        tokio::process::Command::new(&record.java_path)
            .args(&args)
            .arg("-version")
            .creation_flags(0x0800_0000)
            .stdin(std::process::Stdio::null())
            .output(),
    )
    .await
    .map_err(|_| AppError::new("java_unresponsive", "Java didn't respond while testing the arguments."))?
    .map_err(|e| AppError::new("java_unusable", "Java could not be started.").with_detail(e))?;
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    Ok(ArgumentTest { ok: output.status.success(), output: text.trim().to_owned() })
}

#[tauri::command]
pub fn instance_eula_status(state: State<'_, AppState>, id: String) -> CommandResult<bool> {
    let record = state.db().get_instance(&id)?;
    Ok(launch::eula_accepted(Path::new(&record.directory)))
}

#[tauri::command]
pub fn instance_accept_eula(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    let record = state.db().get_instance(&id)?;
    launch::accept_eula(Path::new(&record.directory))
}

#[tauri::command]
pub fn instance_clear_attention(app: AppHandle, state: State<'_, AppState>, id: String) -> CommandResult<()> {
    state.db().clear_attention(&id)?;
    state.server.set_outcome(&app, &id, None);
    Ok(())
}

#[tauri::command]
pub fn server_overview(state: State<'_, AppState>) -> ServerOverview {
    state.server.overview()
}

#[tauri::command]
pub async fn server_start(app: AppHandle, id: String) -> CommandResult<ServerSnapshot> {
    let state = app.state::<AppState>();
    let _ = state.db().clear_attention(&id);
    state.server.start(&app, &id, false).await
}

#[tauri::command]
pub fn server_stop(app: AppHandle, state: State<'_, AppState>, id: String) -> CommandResult<()> {
    state.server.stop(&app, &id)
}

#[tauri::command]
pub fn server_force_stop(app: AppHandle, state: State<'_, AppState>, id: String) -> CommandResult<()> {
    state.server.force_stop(&app, &id)
}

#[tauri::command]
pub fn server_send_command(app: AppHandle, state: State<'_, AppState>, id: String, command: String) -> CommandResult<()> {
    state.server.send_command(&app, &id, &command)
}

#[tauri::command]
pub fn server_console(state: State<'_, AppState>, id: String) -> Vec<ConsoleLine> {
    state.server.console(&id)
}

#[tauri::command]
pub fn server_clear_console(state: State<'_, AppState>, id: String) {
    state.server.clear_console(&id)
}

#[tauri::command]
pub fn files_list(state: State<'_, AppState>, id: String, path: String) -> CommandResult<DirectoryListing> {
    instance_fs(&state, &id)?.list(&path)
}

#[tauri::command]
pub fn files_read(state: State<'_, AppState>, id: String, path: String) -> CommandResult<TextDocument> {
    instance_fs(&state, &id)?.read_text(&path)
}

#[tauri::command]
pub fn files_write(
    state: State<'_, AppState>,
    id: String,
    path: String,
    content: String,
    line_ending: String,
    expected_modified_ms: Option<i64>,
) -> CommandResult<TextDocument> {
    instance_fs(&state, &id)?.write_text(&path, &content, &line_ending, expected_modified_ms)
}

#[tauri::command]
pub fn files_create_dir(state: State<'_, AppState>, id: String, parent: String, name: String) -> CommandResult<String> {
    instance_fs(&state, &id)?.create_directory(&parent, &name)
}

#[tauri::command]
pub fn files_create_file(state: State<'_, AppState>, id: String, parent: String, name: String) -> CommandResult<String> {
    instance_fs(&state, &id)?.create_file(&parent, &name)
}

#[tauri::command]
pub fn files_rename(state: State<'_, AppState>, id: String, path: String, new_name: String) -> CommandResult<String> {
    instance_fs(&state, &id)?.rename(&path, &new_name)
}

#[tauri::command]
pub fn files_inspect_delete(state: State<'_, AppState>, id: String, path: String) -> CommandResult<DeleteInspection> {
    let fs = instance_fs(&state, &id)?;
    let absolute = fs.resolve_existing(&path)?;
    let is_directory = absolute.is_dir();
    Ok(DeleteInspection { is_directory, contains_world: is_directory && fs.contains_world(&path)? })
}

#[tauri::command]
pub fn files_delete(state: State<'_, AppState>, id: String, path: String) -> CommandResult<()> {
    let fs = instance_fs(&state, &id)?;
    let running = state.server.active_instance().as_deref() == Some(id.as_str());
    if running && fs.resolve_existing(&path).map(|p| p.is_dir()).unwrap_or(false) && fs.contains_world(&path)? {
        return Err(AppError::new("server_running", "Stop the server before deleting a world folder."));
    }
    fs.delete(&path)
}

async fn import_paths(state: &AppState, id: &str, parent: &str, paths: Vec<PathBuf>, overwrite: bool) -> CommandResult<UploadResult> {
    let fs = instance_fs(state, id)?;
    let parent = parent.to_owned();
    let import_paths = paths.clone();
    let outcome = tokio::task::spawn_blocking(move || fs.import(&parent, &import_paths, overwrite)).await??;
    let token = if outcome.conflicts.is_empty() {
        None
    } else {
        let conflicting: Vec<PathBuf> = paths
            .into_iter()
            .filter(|path| path.file_name().is_some_and(|name| outcome.conflicts.iter().any(|c| c.as_str() == name.to_string_lossy())))
            .collect();
        Some(state.register_pick(conflicting))
    };
    Ok(UploadResult { outcome, token })
}

#[tauri::command]
pub async fn files_pick_upload(app: AppHandle, id: String, parent: String) -> CommandResult<Option<UploadResult>> {
    let Some(paths) = pick_files(&app, "Upload files to the server", true, None).await else {
        return Ok(None);
    };
    let state = app.state::<AppState>();
    import_paths(&state, &id, &parent, paths, false).await.map(Some)
}

#[tauri::command]
pub async fn files_import_token(app: AppHandle, id: String, parent: String, token: String, overwrite: bool) -> CommandResult<UploadResult> {
    let state = app.state::<AppState>();
    let paths = state.take_pick(&token).ok_or_else(|| AppError::new("selection_expired", "The dropped files are no longer available. Drop them again."))?;
    import_paths(&state, &id, &parent, paths, overwrite).await
}

#[tauri::command]
pub async fn files_download(app: AppHandle, id: String, path: String) -> CommandResult<bool> {
    let state = app.state::<AppState>();
    let fs = instance_fs(&state, &id)?;
    let source = fs.resolve_existing(&path)?;
    let is_dir = source.is_dir();
    let base = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "server".into());
    let suggested = if is_dir { format!("{base}.zip") } else { base };
    let (sender, receiver) = oneshot::channel();
    let mut dialog = app.dialog().file().set_title("Save a copy").set_file_name(&suggested);
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    if is_dir {
        dialog = dialog.add_filter("Zip archive", &["zip"]);
    }
    dialog.save_file(move |chosen| {
        let _ = sender.send(chosen.and_then(|p| p.into_path().ok()));
    });
    let Some(destination) = receiver.await.ok().flatten() else {
        return Ok(false);
    };
    tokio::task::spawn_blocking(move || fs.export(&path, &destination)).await??;
    Ok(true)
}

#[tauri::command]
pub fn files_absolute_path(state: State<'_, AppState>, id: String, path: String) -> CommandResult<String> {
    instance_fs(&state, &id)?.absolute_display(&path)
}

#[tauri::command]
pub fn runtimes_list(state: State<'_, AppState>) -> CommandResult<Vec<RuntimeView>> {
    let database = state.db();
    let instances = database.list_instances()?;
    let installed: Vec<u32> = database.list_runtimes()?.iter().map(|r| r.major).collect();
    let active = state.server.active_instance();
    Ok(database
        .list_runtimes()?
        .into_iter()
        .map(|record| {
            let used_by = instances
                .iter()
                .filter(|instance| launch::desired_runtime_major(instance, &installed).0 == record.major)
                .map(|instance| instance.name.clone())
                .collect();
            RuntimeView { in_use: state.server.runtime_in_use(record.major) && active.is_some(), used_by, record }
        })
        .collect())
}

#[tauri::command]
pub async fn runtime_remote_info(state: State<'_, AppState>, major: u32) -> CommandResult<RemoteRuntime> {
    runtimes::remote_runtime(&state.http, major).await
}

#[tauri::command]
pub async fn runtime_install(app: AppHandle, major: u32) -> CommandResult<RuntimeRecord> {
    if !(8..=99).contains(&major) {
        return Err(AppError::new("invalid_runtime", "That Java version isn't valid."));
    }
    runtimes::install(app, major).await
}

#[tauri::command]
pub fn runtime_cancel(state: State<'_, AppState>, major: u32) -> bool {
    runtimes::cancel(&state, major)
}

#[tauri::command]
pub fn runtime_downloads(state: State<'_, AppState>) -> Vec<u32> {
    state.downloads.lock().unwrap_or_else(|p| p.into_inner()).keys().copied().collect()
}

#[tauri::command]
pub async fn runtime_verify(app: AppHandle, major: u32) -> CommandResult<RuntimeRecord> {
    runtimes::verify(&app, major).await
}

#[tauri::command]
pub fn runtime_remove(state: State<'_, AppState>, major: u32) -> CommandResult<()> {
    runtimes::remove(&state, major)
}

#[tauri::command]
pub fn storage_info(state: State<'_, AppState>) -> StorageInfo {
    storage::info(&state.layout())
}

#[tauri::command]
pub async fn storage_usage(state: State<'_, AppState>) -> CommandResult<StorageUsage> {
    let layout = state.layout();
    Ok(tokio::task::spawn_blocking(move || storage::usage(&layout)).await?)
}

#[tauri::command]
pub async fn storage_pick_location(app: AppHandle) -> CommandResult<Option<PickedLocation>> {
    let (sender, receiver) = oneshot::channel();
    let mut dialog = app.dialog().file().set_title("Choose where SpleefServer stores its data");
    if let Some(window) = app.get_webview_window("main") {
        dialog = dialog.set_parent(&window);
    }
    dialog.pick_folder(move |folder| {
        let _ = sender.send(folder.and_then(|p| p.into_path().ok()));
    });
    let Some(folder) = receiver.await.ok().flatten() else {
        return Ok(None);
    };
    let state = app.state::<AppState>();
    let target = storage::target_root_for(&folder);
    let token = state.register_pick(vec![folder.clone()]);
    Ok(Some(PickedLocation { token, path: display_path(&folder), target: display_path(&target) }))
}

#[tauri::command]
pub async fn storage_migrate(app: AppHandle, token: String) -> CommandResult<MigrationResult> {
    let state = app.state::<AppState>();
    let folder = state
        .take_pick(&token)
        .and_then(|paths| paths.into_iter().next())
        .ok_or_else(|| AppError::new("selection_expired", "Choose the new location again."))?;
    storage::migrate(&app, folder).await
}
