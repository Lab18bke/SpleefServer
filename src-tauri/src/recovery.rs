use crate::launch::{ensure_instance_ready, resolve_runtime};
use crate::server::{read_session_state, Outcome, ReconnectTarget, ServerStatus};
use crate::state::AppState;
use spleef_supervisor_protocol::process::is_identity_alive;
use spleef_supervisor_protocol::{now_ms, LaunchSpec, ProcessIdentity, SessionPhase};
use std::path::PathBuf;
use tauri::{AppHandle, Emitter, Manager};

pub const NOTICE_EVENT: &str = "app://notice";
pub const MAX_RECOVERY_ATTEMPTS: u32 = 3;

fn notify(app: &AppHandle, kind: &'static str, title: &str, message: String, instance_id: &str) {
    let state = app.state::<AppState>();
    let notice = state.push_notice(kind, title, message, Some(instance_id.to_owned()));
    let _ = app.emit(NOTICE_EVENT, notice);
}

fn needs_attention(app: &AppHandle, instance_id: &str, name: &str, reason: String) {
    let state = app.state::<AppState>();
    let _ = state.db().mark_needs_attention(instance_id, &reason);
    state.server.set_outcome(
        app,
        instance_id,
        Some(Outcome { status: ServerStatus::Error, message: reason.clone(), exit_code: None, at_ms: now_ms() }),
    );
    notify(app, "error", &format!("{name} needs attention"), reason, instance_id);
}

pub async fn run(app: AppHandle) {
    let state = app.state::<AppState>();
    let database = state.db();
    let Ok(records) = database.recovery_records() else { return };

    for record in records.iter().filter(|record| !record.intended_running) {
        if let Some(reason) = &record.attention_reason {
            state.server.set_outcome(
                &app,
                &record.instance_id,
                Some(Outcome { status: ServerStatus::Error, message: reason.clone(), exit_code: None, at_ms: now_ms() }),
            );
        }
    }

    let Some(record) = records.into_iter().find(|record| record.intended_running) else { return };
    let instance_id = record.instance_id.clone();
    let Ok(instance) = database.get_instance(&instance_id) else {
        let _ = database.clear_launch_intent(&instance_id);
        return;
    };
    let name = instance.name.clone();
    let spec: Option<LaunchSpec> = record.launch_spec.as_deref().and_then(|json| serde_json::from_str(json).ok());
    let state_file = record.state_file.as_ref().map(PathBuf::from);
    let session_state = state_file.as_deref().and_then(read_session_state);

    let supervisor = match (record.supervisor_pid, record.supervisor_created_at) {
        (Some(pid), Some(created_at)) => Some(ProcessIdentity { pid, created_at }),
        _ => session_state.as_ref().map(|s| s.supervisor),
    };
    let java = match (record.java_pid, record.java_created_at) {
        (Some(pid), Some(created_at)) => Some(ProcessIdentity { pid, created_at }),
        _ => session_state.as_ref().and_then(|s| s.java),
    };
    let supervisor_alive = supervisor.is_some_and(|identity| is_identity_alive(&identity));
    let java_alive = java.is_some_and(|identity| is_identity_alive(&identity));

    if supervisor_alive || java_alive {
        let Some(spec) = spec else {
            needs_attention(
                &app,
                &instance_id,
                &name,
                "The server is still running, but SpleefServer's recovery information is incomplete, so it can't reconnect. End the Java process from Task Manager if you need to stop it.".into(),
            );
            return;
        };
        let runtime_major = resolve_runtime(&database, &instance).map(|runtime| runtime.major).unwrap_or(instance.requirement.recommended);
        let target = ReconnectTarget {
            instance_id: instance_id.clone(),
            spec,
            supervisor: supervisor.unwrap_or(ProcessIdentity { pid: 0, created_at: 0 }),
            java,
            runtime_major,
            max_ram_mb: instance.max_ram_mb,
        };
        match state.server.reconnect(&app, target).await {
            Ok(true) => notify(
                &app,
                "success",
                "Server reconnected",
                format!("{name} kept running while SpleefServer was closed. SpleefServer reconnected to it without starting a second copy."),
                &instance_id,
            ),
            Ok(false) => notify(
                &app,
                "warning",
                "Server still running",
                format!("{name} is still running, but its console couldn't be reconnected. Live output and commands are unavailable until it is restarted."),
                &instance_id,
            ),
            Err(error) => needs_attention(&app, &instance_id, &name, error.message),
        }
        return;
    }

    if let Some(SessionPhase::Exited { exit_code, stop_requested, killed, .. }) = session_state.as_ref().map(|s| s.phase.clone()) {
        if stop_requested || killed || exit_code == Some(0) {
            let _ = database.clear_launch_intent(&instance_id);
            if let Some(path) = &state_file {
                let _ = std::fs::remove_file(path);
            }
            notify(
                &app,
                "info",
                "Server stopped while closed",
                format!("{name} was stopped from inside the game while SpleefServer was closed, so it was not restarted."),
                &instance_id,
            );
            return;
        }
    }

    if record.attempts >= MAX_RECOVERY_ATTEMPTS {
        needs_attention(
            &app,
            &instance_id,
            &name,
            format!(
                "{name} failed to recover after {} automatic restart attempts. Check the console and logs/latest.log, then start it manually.",
                record.attempts
            ),
        );
        return;
    }

    if let Err(error) = ensure_instance_ready(&instance) {
        needs_attention(&app, &instance_id, &name, format!("Automatic recovery was skipped: {}", error.message));
        return;
    }
    if let Err(error) = resolve_runtime(&database, &instance) {
        needs_attention(&app, &instance_id, &name, format!("Automatic recovery was skipped: {}", error.message));
        return;
    }

    notify(
        &app,
        "info",
        "Recovering server",
        format!("{name} was running when SpleefServer closed unexpectedly. Restarting it with its saved startup configuration."),
        &instance_id,
    );
    match state.server.start(&app, &instance_id, true).await {
        Ok(_) => {}
        Err(error) => needs_attention(&app, &instance_id, &name, format!("Automatic recovery failed: {}", error.message)),
    }
}
