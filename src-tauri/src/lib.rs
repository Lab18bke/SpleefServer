mod commands;
mod compat;
mod db;
mod error;
mod files;
mod font;
mod instances;
mod jar;
mod launch;
mod models;
mod network;
mod paths;
mod recovery;
mod runtimes;
mod server;
mod settings;
mod state;
mod storage;
mod system;
mod textures;

use crate::compat::CompatibilityDatabase;
use crate::db::Database;
use crate::paths::{resolve_active_root, StorageLayout};
use crate::settings::AppSettings;
use crate::state::AppState;
use serde::Serialize;
use tauri::http::{Response, StatusCode};
use tauri::{AppHandle, DragDropEvent, Emitter, Manager, WindowEvent};
use tauri_plugin_dialog::{DialogExt, MessageDialogKind};

#[derive(Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct DragPayload {
    kind: &'static str,
    token: Option<String>,
    names: Vec<String>,
    x: f64,
    y: f64,
}

fn initialise(app: &AppHandle) -> Result<AppState, error::AppError> {
    let layout = StorageLayout::new(resolve_active_root()?);
    layout.ensure()?;
    let settings = AppSettings::load(&layout);
    let (compat, compat_warning) = CompatibilityDatabase::load(&layout.config());
    let outcome = Database::open(&layout.database_file(), &layout.instances())?;
    runtimes::reconcile(&outcome.database, &layout)?;
    let state = AppState::new(layout.clone(), outcome.database, settings, compat);
    state.textures.load_cached(&layout);
    if let Some(notice) = outcome.notice {
        state.push_notice("warning", "Database rebuilt", notice, None);
    }
    if let Some(warning) = compat_warning {
        state.push_notice("warning", "Compatibility data", warning, None);
    }
    let _ = app;
    Ok(state)
}

fn serve_asset(app: &AppHandle, path: &str) -> Response<Vec<u8>> {
    let state = app.state::<AppState>();
    let layout = state.layout();
    let not_found = || Response::builder().status(StatusCode::NOT_FOUND).body(Vec::new()).unwrap_or_default();
    let trimmed = path.trim_start_matches('/');
    let file = if let Some(rest) = trimmed.strip_prefix("instance-icon/") {
        let id = rest.split(['/', '?']).next().unwrap_or_default();
        if id.is_empty() || !id.chars().all(|c| c.is_ascii_alphanumeric()) {
            return not_found();
        }
        match state.db().get_instance(id) {
            Ok(record) => {
                let icon = std::path::Path::new(&record.directory).join("server-icon.png");
                if icon.is_file() { Some(icon) } else { None }
            }
            Err(_) => None,
        }
    } else {
        textures::resolve_asset(&layout, trimmed)
    };
    let Some(file) = file else { return not_found() };
    match std::fs::read(&file) {
        Ok(bytes) => Response::builder()
            .status(StatusCode::OK)
            .header("Content-Type", textures::content_type(&file.to_string_lossy()))
            .header("Cache-Control", "no-cache")
            .header("Access-Control-Allow-Origin", "*")
            .body(bytes)
            .unwrap_or_default(),
        Err(_) => not_found(),
    }
}

pub fn run() {
    tauri::Builder::default()
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            if let Some(window) = app.get_webview_window("main") {
                let _ = window.unminimize();
                let _ = window.show();
                let _ = window.set_focus();
            }
        }))
        .plugin(tauri_plugin_dialog::init())
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_clipboard_manager::init())
        .register_asynchronous_uri_scheme_protocol("mcasset", |context, request, responder| {
            let app = context.app_handle().clone();
            let path = request.uri().path().to_owned();
            tauri::async_runtime::spawn_blocking(move || responder.respond(serve_asset(&app, &path)));
        })
        .setup(|app| {
            let handle = app.handle().clone();
            match initialise(&handle) {
                Ok(state) => {
                    app.manage(state);
                }
                Err(error) => {
                    handle
                        .dialog()
                        .message(format!("SpleefServer could not start.\n\n{error}"))
                        .title("SpleefServer")
                        .kind(MessageDialogKind::Error)
                        .blocking_show();
                    std::process::exit(1);
                }
            }
            if let Some(window) = handle.get_webview_window("main") {
                if let Ok(Some(monitor)) = window.current_monitor() {
                    let area = monitor.work_area().size.to_logical::<f64>(monitor.scale_factor());
                    if area.width < 1300.0 || area.height < 860.0 {
                        let _ = window.maximize();
                    }
                }
            }
            let texture_app = handle.clone();
            tauri::async_runtime::spawn(async move {
                let state = texture_app.state::<AppState>();
                if !state.textures.status().ready {
                    let preferred = state.settings().texture_source;
                    let _ = textures::import_local(&texture_app, preferred).await;
                }
            });
            let recovery_app = handle.clone();
            tauri::async_runtime::spawn(async move {
                recovery::run(recovery_app).await;
            });
            Ok(())
        })
        .on_window_event(|window, event| match event {
            WindowEvent::CloseRequested { api, .. } => {
                let app = window.app_handle();
                if app.state::<AppState>().server.has_active() {
                    api.prevent_close();
                    let _ = app.emit("app://close-requested", ());
                }
            }
            WindowEvent::DragDrop(drag) => {
                let app = window.app_handle();
                let payload = match drag {
                    DragDropEvent::Enter { paths, position } => DragPayload {
                        kind: "enter",
                        token: None,
                        names: paths.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect(),
                        x: position.x,
                        y: position.y,
                    },
                    DragDropEvent::Over { position } => DragPayload { kind: "over", token: None, names: vec![], x: position.x, y: position.y },
                    DragDropEvent::Drop { paths, position } => {
                        let names = paths.iter().filter_map(|p| p.file_name().map(|n| n.to_string_lossy().into_owned())).collect();
                        let token = app.state::<AppState>().register_pick(paths.clone());
                        DragPayload { kind: "drop", token: Some(token), names, x: position.x, y: position.y }
                    }
                    DragDropEvent::Leave => DragPayload { kind: "leave", token: None, names: vec![], x: 0.0, y: 0.0 },
                    _ => return,
                };
                let _ = app.emit("app://drag", payload);
            }
            _ => {}
        })
        .invoke_handler(tauri::generate_handler![
            commands::app_bootstrap,
            commands::app_take_notices,
            commands::app_exit,
            commands::system_memory,
            commands::connection_details,
            commands::open_app_data_dir,
            commands::open_instances_dir,
            commands::open_instance_dir,
            commands::open_eula,
            commands::settings_update,
            commands::textures_status,
            commands::textures_local_versions,
            commands::textures_import_local,
            commands::textures_download_official,
            commands::instances_list,
            commands::instance_get,
            commands::pick_server_jar,
            commands::describe_dropped_jar,
            commands::instance_create,
            commands::instance_rename,
            commands::instance_delete,
            commands::instance_trust_jar,
            commands::instance_update_startup,
            commands::instance_preview,
            commands::instance_jvm_preset,
            commands::instance_test_jvm_args,
            commands::instance_eula_status,
            commands::instance_accept_eula,
            commands::instance_clear_attention,
            commands::server_overview,
            commands::server_start,
            commands::server_stop,
            commands::server_force_stop,
            commands::server_send_command,
            commands::server_console,
            commands::server_clear_console,
            commands::files_list,
            commands::files_read,
            commands::files_write,
            commands::files_create_dir,
            commands::files_create_file,
            commands::files_rename,
            commands::files_inspect_delete,
            commands::files_delete,
            commands::files_pick_upload,
            commands::files_import_token,
            commands::files_download,
            commands::files_absolute_path,
            commands::runtimes_list,
            commands::runtime_remote_info,
            commands::runtime_install,
            commands::runtime_cancel,
            commands::runtime_downloads,
            commands::runtime_verify,
            commands::runtime_remove,
            commands::storage_info,
            commands::storage_usage,
            commands::storage_pick_location,
            commands::storage_migrate,
        ])
        .run(tauri::generate_context!())
        .expect("SpleefServer failed to start");
}
