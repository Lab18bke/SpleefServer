use crate::error::{display_path, AppError, AppResult};
use crate::launch::{build_args, display_command, enforce_server_port, ensure_instance_ready, resolve_runtime};
use crate::network::{ping_local_server, PingResult, SERVER_PORT};
use crate::state::AppState;
use crate::system::{free_disk_space, memory_status, port_occupant, process_usage, CpuSample, ProcessUsage};
use regex::Regex;
use serde::Serialize;
use spleef_supervisor_protocol::process::{identity_of, is_identity_alive, terminate_verified};
use spleef_supervisor_protocol::{
    encode_line, now_ms, ClientMessage, LaunchSpec, OutputLine, OutputStream, ProcessIdentity, SessionPhase, SessionState,
    SupervisorMessage, PROTOCOL_VERSION,
};
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader, ReadHalf, WriteHalf};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient};
use tokio::sync::mpsc;

pub const OVERVIEW_EVENT: &str = "server://overview";
pub const CONSOLE_EVENT: &str = "server://console";
pub const EULA_EVENT: &str = "server://eula";
const CONSOLE_CAPACITY: usize = 2500;
const RETAINED_CONSOLES: usize = 6;
const DETACHED_PROCESS: u32 = 0x0000_0008;
const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
const MAX_COMMAND_LENGTH: usize = 32 * 1024;

type PipeReader = BufReader<ReadHalf<NamedPipeClient>>;
type PipeWriter = WriteHalf<NamedPipeClient>;
type Handshake = (PipeReader, PipeWriter, SessionState, Vec<OutputLine>, bool);

static READY_PATTERN: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"Done \(\d+(?:[.,]\d+)?s\)!").expect("valid regex"));

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ServerStatus {
    Stopped,
    Starting,
    Running,
    Stopping,
    Crashed,
    Recovering,
    Error,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ConsoleLine {
    pub seq: u64,
    pub stream: &'static str,
    pub text: String,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerSnapshot {
    pub instance_id: String,
    pub status: ServerStatus,
    pub pid: Option<u32>,
    pub supervisor_pid: u32,
    pub started_at_ms: i64,
    pub runtime_major: u32,
    pub max_ram_mb: u32,
    pub ping: Option<PingResult>,
    pub usage: Option<ProcessUsage>,
    pub console_available: bool,
    pub reconnected: bool,
    pub history_truncated: bool,
    pub stop_requested_at_ms: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Outcome {
    pub status: ServerStatus,
    pub message: String,
    pub exit_code: Option<i32>,
    pub at_ms: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ServerOverview {
    pub active: Option<ServerSnapshot>,
    pub outcomes: HashMap<String, Outcome>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
struct ConsoleBatch {
    instance_id: String,
    lines: Vec<ConsoleLine>,
    reset: bool,
}

struct Active {
    instance_id: String,
    session: String,
    status: ServerStatus,
    supervisor: Option<ProcessIdentity>,
    java: Option<ProcessIdentity>,
    started_at_ms: i64,
    runtime_major: u32,
    max_ram_mb: u32,
    commands: Option<mpsc::UnboundedSender<ClientMessage>>,
    ping: Option<PingResult>,
    usage: Option<ProcessUsage>,
    eula_required: bool,
    stop_requested_at_ms: Option<i64>,
    history_truncated: bool,
    reconnected: bool,
    session_files: Vec<PathBuf>,
}

impl Active {
    fn snapshot(&self) -> ServerSnapshot {
        ServerSnapshot {
            instance_id: self.instance_id.clone(),
            status: self.status,
            pid: self.java.map(|identity| identity.pid),
            supervisor_pid: self.supervisor.map(|identity| identity.pid).unwrap_or(0),
            started_at_ms: self.started_at_ms,
            runtime_major: self.runtime_major,
            max_ram_mb: self.max_ram_mb,
            ping: self.ping.clone(),
            usage: self.usage,
            console_available: self.commands.is_some(),
            reconnected: self.reconnected,
            history_truncated: self.history_truncated,
            stop_requested_at_ms: self.stop_requested_at_ms,
        }
    }
}

#[derive(Default)]
struct Inner {
    active: Option<Active>,
    outcomes: HashMap<String, Outcome>,
    consoles: HashMap<String, VecDeque<ConsoleLine>>,
    console_order: VecDeque<String>,
}

pub struct ServerManager {
    lifecycle: tokio::sync::Mutex<()>,
    inner: Mutex<Inner>,
    sequence: AtomicU64,
}

pub struct ReconnectTarget {
    pub instance_id: String,
    pub spec: LaunchSpec,
    pub supervisor: ProcessIdentity,
    pub java: Option<ProcessIdentity>,
    pub runtime_major: u32,
    pub max_ram_mb: u32,
}

impl Default for ServerManager {
    fn default() -> Self {
        Self { lifecycle: tokio::sync::Mutex::new(()), inner: Mutex::new(Inner::default()), sequence: AtomicU64::new(1) }
    }
}

fn session_file_paths(sessions: &Path, instance_id: &str) -> (PathBuf, PathBuf) {
    (sessions.join(format!("{instance_id}.launch.json")), sessions.join(format!("{instance_id}.state.json")))
}

pub fn read_session_state(path: &Path) -> Option<SessionState> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

impl ServerManager {
    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn overview(&self) -> ServerOverview {
        let inner = self.lock();
        ServerOverview { active: inner.active.as_ref().map(Active::snapshot), outcomes: inner.outcomes.clone() }
    }

    pub fn active_instance(&self) -> Option<String> {
        self.lock().active.as_ref().map(|active| active.instance_id.clone())
    }

    pub fn has_active(&self) -> bool {
        self.lock().active.is_some()
    }

    pub fn runtime_in_use(&self, major: u32) -> bool {
        self.lock().active.as_ref().is_some_and(|active| active.runtime_major == major)
    }

    pub fn console(&self, instance_id: &str) -> Vec<ConsoleLine> {
        self.lock().consoles.get(instance_id).map(|lines| lines.iter().cloned().collect()).unwrap_or_default()
    }

    pub fn clear_console(&self, instance_id: &str) {
        if let Some(lines) = self.lock().consoles.get_mut(instance_id) {
            lines.clear();
        }
    }

    pub fn set_outcome(&self, app: &AppHandle, instance_id: &str, outcome: Option<Outcome>) {
        {
            let mut inner = self.lock();
            match outcome {
                Some(outcome) => {
                    inner.outcomes.insert(instance_id.to_owned(), outcome);
                }
                None => {
                    inner.outcomes.remove(instance_id);
                }
            }
        }
        self.emit_overview(app);
    }

    pub fn forget(&self, instance_id: &str) {
        let mut inner = self.lock();
        inner.outcomes.remove(instance_id);
        inner.consoles.remove(instance_id);
        inner.console_order.retain(|id| id != instance_id);
    }

    pub fn emit_overview(&self, app: &AppHandle) {
        let _ = app.emit(OVERVIEW_EVENT, self.overview());
    }

    fn next_seq(&self) -> u64 {
        self.sequence.fetch_add(1, Ordering::SeqCst)
    }

    fn push_lines(&self, instance_id: &str, lines: &[ConsoleLine]) {
        let mut inner = self.lock();
        if !inner.consoles.contains_key(instance_id) {
            inner.console_order.push_back(instance_id.to_owned());
            while inner.console_order.len() > RETAINED_CONSOLES {
                if let Some(evicted) = inner.console_order.pop_front() {
                    let keep = inner.active.as_ref().is_some_and(|active| active.instance_id == evicted);
                    if keep {
                        inner.console_order.push_back(evicted);
                        break;
                    }
                    inner.consoles.remove(&evicted);
                }
            }
        }
        let buffer = inner.consoles.entry(instance_id.to_owned()).or_default();
        for line in lines {
            if buffer.len() >= CONSOLE_CAPACITY {
                buffer.pop_front();
            }
            buffer.push_back(line.clone());
        }
    }

    pub fn system_line(&self, app: &AppHandle, instance_id: &str, text: impl Into<String>) {
        self.emit_lines(app, instance_id, "system", vec![text.into()]);
    }

    fn emit_lines(&self, app: &AppHandle, instance_id: &str, stream: &'static str, texts: Vec<String>) {
        let lines: Vec<ConsoleLine> = texts
            .into_iter()
            .map(|text| ConsoleLine { seq: self.next_seq(), stream, text, timestamp_ms: now_ms() })
            .collect();
        self.push_lines(instance_id, &lines);
        let _ = app.emit(CONSOLE_EVENT, ConsoleBatch { instance_id: instance_id.to_owned(), lines, reset: false });
    }

    fn convert(&self, line: OutputLine) -> ConsoleLine {
        ConsoleLine {
            seq: self.next_seq(),
            stream: match line.stream {
                OutputStream::Stdout => "stdout",
                OutputStream::Stderr => "stderr",
            },
            text: line.text,
            timestamp_ms: line.timestamp_ms,
        }
    }

    fn update_active<F: FnOnce(&mut Active)>(&self, session: &str, change: F) -> bool {
        let mut inner = self.lock();
        match inner.active.as_mut() {
            Some(active) if active.session == session => {
                change(active);
                true
            }
            _ => false,
        }
    }

    pub async fn start(&self, app: &AppHandle, instance_id: &str, is_recovery: bool) -> AppResult<ServerSnapshot> {
        let _guard = self.lifecycle.lock().await;
        let state = app.state::<AppState>();
        let database = state.db();
        let layout = state.layout();

        if let Some(active) = self.lock().active.as_ref() {
            if active.instance_id == instance_id {
                return Err(AppError::new("already_running", "This server is already running."));
            }
            let owner = database.get_instance(&active.instance_id).map(|i| i.name).unwrap_or_else(|_| "another instance".into());
            return Err(AppError::new(
                "server_slot_busy",
                format!("\"{owner}\" is already running. SpleefServer runs one server at a time on port {SERVER_PORT}; stop it first."),
            )
            .with_data(serde_json::json!({ "instanceId": active.instance_id, "name": owner })));
        }

        let mut instance = database.get_instance(instance_id)?;
        let directory = ensure_instance_ready(&instance)?;
        if !instance.jar_trusted {
            return Err(AppError::new(
                "jar_not_trusted",
                "This server JAR hasn't been approved to run yet. Server JARs run code on your computer, so confirm you trust it first.",
            ));
        }
        let runtime = resolve_runtime(&database, &instance)?;

        let memory = memory_status();
        let requested = instance.max_ram_mb as u64 * 1_048_576;
        if memory.total_bytes > 0 && requested > memory.total_bytes {
            return Err(AppError::new(
                "insufficient_memory",
                format!(
                    "The server is set to use up to {} MB, but this computer only has {} MB of RAM. Lower the maximum memory on the Startup tab.",
                    instance.max_ram_mb,
                    memory.total_bytes / 1_048_576
                ),
            ));
        }
        if let Some(free) = free_disk_space(&directory) {
            if free < 256 * 1_048_576 {
                return Err(AppError::new(
                    "insufficient_disk",
                    format!("Only {} MB of disk space is free. Free up space before starting the server.", free / 1_048_576),
                ));
            }
        }
        if let Some(occupant) = port_occupant(SERVER_PORT) {
            let who = match (&occupant.process_name, occupant.pid) {
                (Some(name), Some(pid)) => format!("{name} (PID {pid})"),
                (None, Some(pid)) => format!("process {pid}"),
                _ => "another program".into(),
            };
            return Err(AppError::new(
                "port_in_use",
                format!("Port {SERVER_PORT} is already in use by {who}. Close that program and try again; SpleefServer will never stop it for you."),
            )
            .with_data(serde_json::to_value(&occupant).unwrap_or_default()));
        }

        let session = uuid::Uuid::new_v4().simple().to_string();
        let sessions = layout.sessions();
        std::fs::create_dir_all(&sessions).map_err(|e| AppError::io("create", &sessions, e))?;
        let (spec_path, state_path) = session_file_paths(&sessions, instance_id);
        let _ = std::fs::remove_file(&state_path);
        let spec = LaunchSpec {
            protocol_version: PROTOCOL_VERSION,
            instance_id: instance_id.to_owned(),
            program: runtime.java_path.clone(),
            args: build_args(&instance),
            working_dir: directory.clone(),
            pipe_name: format!(r"\\.\pipe\spleefserver-{session}"),
            auth_token: format!("{}{}", uuid::Uuid::new_v4().simple(), uuid::Uuid::new_v4().simple()),
            state_file: state_path.clone(),
        };
        let spec_json = serde_json::to_string_pretty(&spec)?;
        crate::paths::write_atomic(&spec_path, spec_json.as_bytes())?;
        database.record_launch_intent(
            instance_id,
            &spec_json,
            &state_path.to_string_lossy(),
            &spec.pipe_name,
            is_recovery,
        )?;

        {
            let mut inner = self.lock();
            inner.outcomes.remove(instance_id);
            inner.active = Some(Active {
                instance_id: instance_id.to_owned(),
                session: session.clone(),
                status: if is_recovery { ServerStatus::Recovering } else { ServerStatus::Starting },
                supervisor: None,
                java: None,
                started_at_ms: now_ms(),
                runtime_major: runtime.major,
                max_ram_mb: instance.max_ram_mb,
                commands: None,
                ping: None,
                usage: None,
                eula_required: false,
                stop_requested_at_ms: None,
                history_truncated: false,
                reconnected: false,
                session_files: vec![spec_path.clone(), state_path.clone()],
            });
        }
        self.emit_overview(app);
        if is_recovery {
            self.system_line(app, instance_id, "SpleefServer is automatically restarting this server because it was running when SpleefServer last closed unexpectedly.");
        }
        if let Ok(Some(note)) = enforce_server_port(&directory) {
            self.system_line(app, instance_id, note);
        }
        self.system_line(
            app,
            instance_id,
            format!(
                "Starting with Java {} ({} {}): {}",
                runtime.major,
                runtime.record.distribution,
                runtime.record.version,
                display_command(&display_path(&runtime.java_path), &spec.args)
            ),
        );
        if memory.available_bytes > 0 && requested > memory.available_bytes {
            self.system_line(
                app,
                instance_id,
                format!(
                    "Warning: only {} MB of RAM is currently free, but the server may use up to {} MB. Windows may slow down if memory runs out.",
                    memory.available_bytes / 1_048_576,
                    instance.max_ram_mb
                ),
            );
        }

        let launched = self.launch_supervisor(&spec, &spec_path).await;
        let (reader, writer, hello_state, history, truncated) = match launched {
            Ok(result) => result,
            Err(error) => {
                self.fail_start(app, instance_id, &session, &error);
                return Err(error);
            }
        };

        let supervisor = hello_state.supervisor;
        let java = hello_state.java;
        let _ = database.record_process_identities(
            instance_id,
            (supervisor.pid, supervisor.created_at),
            java.map(|identity| (identity.pid, identity.created_at)),
        );
        instance.last_started_at = Some(now_ms());
        let _ = database.save_instance(&instance);

        self.update_active(&session, |active| {
            active.supervisor = Some(supervisor);
            active.java = java;
            active.history_truncated = truncated;
        });
        self.attach(app.clone(), session.clone(), instance_id.to_owned(), reader, writer, history, hello_state.phase);
        self.spawn_monitor(app.clone(), session.clone());
        self.emit_overview(app);
        Ok(self.overview().active.ok_or_else(|| AppError::internal("The server stopped immediately after starting."))?)
    }

    fn fail_start(&self, app: &AppHandle, instance_id: &str, session: &str, error: &AppError) {
        let state = app.state::<AppState>();
        let _ = state.db().clear_launch_intent(instance_id);
        let files = {
            let mut inner = self.lock();
            let files = match inner.active.as_ref() {
                Some(active) if active.session == session => active.session_files.clone(),
                _ => Vec::new(),
            };
            if inner.active.as_ref().is_some_and(|active| active.session == session) {
                inner.active = None;
            }
            inner.outcomes.insert(
                instance_id.to_owned(),
                Outcome { status: ServerStatus::Error, message: error.message.clone(), exit_code: None, at_ms: now_ms() },
            );
            files
        };
        for file in files {
            let _ = std::fs::remove_file(file);
        }
        self.system_line(app, instance_id, format!("The server could not be started: {}", error.message));
        self.emit_overview(app);
    }

    async fn launch_supervisor(
        &self,
        spec: &LaunchSpec,
        spec_path: &Path,
    ) -> AppResult<Handshake> {
        let supervisor_path = std::env::current_exe()
            .map_err(|error| AppError::new("spawn_failed", "SpleefServer could not locate its own executable to supervise the server.").with_detail(error))?;
        let spawn = |flags: u32| {
            use std::os::windows::process::CommandExt;
            std::process::Command::new(&supervisor_path)
                .arg(spleef_supervisor::SUPERVISE_FLAG)
                .arg("--spec")
                .arg(spec_path)
                .stdin(std::process::Stdio::null())
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .creation_flags(flags)
                .spawn()
        };
        let base_flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP;
        let child = spawn(base_flags | CREATE_BREAKAWAY_FROM_JOB)
            .or_else(|_| spawn(base_flags))
            .map_err(|error| AppError::new("spawn_failed", "The process supervisor could not be started.").with_detail(error))?;
        let supervisor_identity = identity_of(child.id());
        drop(child);

        let deadline = tokio::time::Instant::now() + Duration::from_secs(20);
        let client = loop {
            match ClientOptions::new().open(&spec.pipe_name) {
                Ok(client) => break client,
                Err(error) => {
                    if let Some(state) = read_session_state(&spec.state_file) {
                        if let SessionPhase::SpawnFailed { message } = state.phase {
                            return Err(AppError::new("spawn_failed", message));
                        }
                    }
                    let alive = supervisor_identity.map(|identity| is_identity_alive(&identity)).unwrap_or(true);
                    if !alive || tokio::time::Instant::now() >= deadline {
                        return Err(AppError::new(
                            "supervisor_unreachable",
                            "SpleefServer could not communicate with the process supervisor.",
                        )
                        .with_detail(error));
                    }
                    tokio::time::sleep(Duration::from_millis(100)).await;
                }
            }
        };
        let handshake = handshake(client, &spec.auth_token).await?;
        if let SessionPhase::SpawnFailed { message } = &handshake.2.phase {
            return Err(AppError::new("spawn_failed", message.clone()));
        }
        Ok(handshake)
    }

    pub async fn reconnect(&self, app: &AppHandle, target: ReconnectTarget) -> AppResult<bool> {
        let _guard = self.lifecycle.lock().await;
        if self.has_active() {
            return Err(AppError::new("server_slot_busy", "Another server is already active."));
        }
        let session = uuid::Uuid::new_v4().simple().to_string();
        let state = app.state::<AppState>();
        let (spec_path, state_path) = session_file_paths(&state.layout().sessions(), &target.instance_id);
        let connection = match ClientOptions::new().open(&target.spec.pipe_name) {
            Ok(client) => handshake(client, &target.spec.auth_token).await.ok(),
            Err(_) => None,
        };
        let java = connection.as_ref().and_then(|(_, _, hello, _, _)| hello.java).or(target.java);
        {
            let mut inner = self.lock();
            inner.outcomes.remove(&target.instance_id);
            inner.active = Some(Active {
                instance_id: target.instance_id.clone(),
                session: session.clone(),
                status: ServerStatus::Starting,
                supervisor: Some(target.supervisor),
                java,
                started_at_ms: connection.as_ref().map(|(_, _, hello, _, _)| hello.started_at_ms).unwrap_or_else(now_ms),
                runtime_major: target.runtime_major,
                max_ram_mb: target.max_ram_mb,
                commands: None,
                ping: None,
                usage: None,
                eula_required: false,
                stop_requested_at_ms: None,
                history_truncated: connection.as_ref().map(|(_, _, _, _, truncated)| *truncated).unwrap_or(false),
                reconnected: true,
                session_files: vec![spec_path, state_path],
            });
        }
        let connected = connection.is_some();
        match connection {
            Some((reader, writer, hello, history, _)) => {
                let restored = history.len();
                self.attach(app.clone(), session.clone(), target.instance_id.clone(), reader, writer, history, hello.phase);
                self.system_line(
                    app,
                    &target.instance_id,
                    format!("Reconnected to the running server after SpleefServer restarted. Restored the last {restored} console lines kept by the supervisor."),
                );
            }
            None => {
                self.system_line(
                    app,
                    &target.instance_id,
                    "The server process is still running, but its console could not be reconnected. Live output and commands are unavailable; use Force Stop to end it.",
                );
            }
        }
        self.spawn_monitor(app.clone(), session);
        self.emit_overview(app);
        Ok(connected)
    }

    fn attach(
        &self,
        app: AppHandle,
        session: String,
        instance_id: String,
        reader: PipeReader,
        mut write_half: PipeWriter,
        history: Vec<OutputLine>,
        phase: SessionPhase,
    ) {
        let (command_tx, mut command_rx) = mpsc::unbounded_channel::<ClientMessage>();
        self.update_active(&session, |active| active.commands = Some(command_tx));

        tokio::spawn(async move {
            while let Some(message) = command_rx.recv().await {
                if write_half.write_all(&encode_line(&message)).await.is_err() {
                    break;
                }
            }
        });

        let history_lines: Vec<ConsoleLine> = {
            let state = app.state::<AppState>();
            history.into_iter().map(|line| state.server.convert(line)).collect()
        };
        {
            let state = app.state::<AppState>();
            let manager = &state.server;
            if !history_lines.is_empty() {
                manager.push_lines(&instance_id, &history_lines);
                let _ = app.emit(CONSOLE_EVENT, ConsoleBatch { instance_id: instance_id.clone(), lines: history_lines.clone(), reset: false });
            }
            let ready = history_lines.iter().any(|line| READY_PATTERN.is_match(&line.text));
            if ready {
                manager.update_active(&session, |active| active.status = ServerStatus::Running);
            }
        }

        tokio::spawn(async move {
            let state = app.state::<AppState>();
            let manager = &state.server;
            if let SessionPhase::Exited { exit_code, stop_requested, killed, .. } = phase {
                manager.handle_exit(&app, &session, exit_code, stop_requested, killed, None);
                return;
            }
            let mut lines = reader.lines();
            let mut pending: Vec<ConsoleLine> = Vec::new();
            let mut flush = tokio::time::interval(Duration::from_millis(50));
            let mut exit: Option<(Option<i32>, bool, bool)> = None;
            loop {
                tokio::select! {
                    line = lines.next_line() => {
                        match line {
                            Ok(Some(text)) => match serde_json::from_str::<SupervisorMessage>(&text) {
                                Ok(SupervisorMessage::Output { line }) => {
                                    let converted = manager.convert(line);
                                    manager.inspect_line(&app, &session, &instance_id, &converted.text);
                                    pending.push(converted);
                                }
                                Ok(SupervisorMessage::Notice { message }) => {
                                    pending.push(ConsoleLine { seq: manager.next_seq(), stream: "system", text: message, timestamp_ms: now_ms() });
                                }
                                Ok(SupervisorMessage::Exited { exit_code, stop_requested, killed }) => {
                                    exit = Some((exit_code, stop_requested, killed));
                                    break;
                                }
                                Ok(_) | Err(_) => {}
                            },
                            Ok(None) | Err(_) => break,
                        }
                    }
                    _ = flush.tick() => {
                        if !pending.is_empty() {
                            let batch = std::mem::take(&mut pending);
                            manager.push_lines(&instance_id, &batch);
                            let _ = app.emit(CONSOLE_EVENT, ConsoleBatch { instance_id: instance_id.clone(), lines: batch, reset: false });
                        }
                    }
                }
            }
            if !pending.is_empty() {
                manager.push_lines(&instance_id, &pending);
                let _ = app.emit(CONSOLE_EVENT, ConsoleBatch { instance_id: instance_id.clone(), lines: pending, reset: false });
            }
            match exit {
                Some((exit_code, stop_requested, killed)) => manager.handle_exit(&app, &session, exit_code, stop_requested, killed, None),
                None => manager.handle_disconnect(&app, &session).await,
            }
        });
    }

    fn inspect_line(&self, app: &AppHandle, session: &str, instance_id: &str, text: &str) {
        if READY_PATTERN.is_match(text) {
            let changed = self.update_active(session, |active| {
                if matches!(active.status, ServerStatus::Starting | ServerStatus::Recovering) {
                    active.status = ServerStatus::Running;
                }
            });
            if changed {
                let _ = app.state::<AppState>().db().reset_recovery_attempts(instance_id);
                self.emit_overview(app);
            }
        }
        if text.contains("You need to agree to the EULA") || text.contains("Failed to load eula.txt") {
            self.update_active(session, |active| active.eula_required = true);
        }
    }

    async fn handle_disconnect(&self, app: &AppHandle, session: &str) {
        let (state_file, java, instance_id) = {
            let inner = self.lock();
            match inner.active.as_ref() {
                Some(active) if active.session == session => {
                    (active.session_files.get(1).cloned(), active.java, active.instance_id.clone())
                }
                _ => return,
            }
        };
        tokio::time::sleep(Duration::from_millis(300)).await;
        if let Some(SessionState { phase: SessionPhase::Exited { exit_code, stop_requested, killed, .. }, .. }) =
            state_file.as_deref().and_then(read_session_state)
        {
            self.handle_exit(app, session, exit_code, stop_requested, killed, None);
            return;
        }
        if java.is_some_and(|identity| is_identity_alive(&identity)) {
            self.update_active(session, |active| active.commands = None);
            self.system_line(
                app,
                &instance_id,
                "Lost contact with the process supervisor, but the Java process is still running. Commands are unavailable; use Force Stop to end it.",
            );
            self.emit_overview(app);
            return;
        }
        self.handle_exit(app, session, None, false, false, Some("The process supervisor stopped unexpectedly and the server is no longer running.".into()));
    }

    fn handle_exit(
        &self,
        app: &AppHandle,
        session: &str,
        exit_code: Option<i32>,
        stop_requested: bool,
        killed: bool,
        failure: Option<String>,
    ) {
        let state = app.state::<AppState>();
        let (instance_id, eula_required, files, user_stopped) = {
            let mut inner = self.lock();
            let Some(active) = inner.active.as_ref() else { return };
            if active.session != session {
                return;
            }
            let active = inner.active.take().expect("active present");
            let user_stopped = stop_requested || active.stop_requested_at_ms.is_some();
            let (status, message) = if let Some(failure) = failure.clone() {
                (ServerStatus::Crashed, failure)
            } else if active.eula_required {
                (ServerStatus::Stopped, "The server stopped because the Minecraft EULA hasn't been accepted.".to_owned())
            } else if killed {
                (ServerStatus::Stopped, "The server was force stopped.".to_owned())
            } else if user_stopped || exit_code == Some(0) {
                (ServerStatus::Stopped, "The server stopped.".to_owned())
            } else {
                (
                    ServerStatus::Crashed,
                    match exit_code {
                        Some(code) => format!("The server stopped unexpectedly (exit code {code}). Check the console and logs/latest.log for details."),
                        None => "The server stopped unexpectedly. Check the console and logs/latest.log for details.".to_owned(),
                    },
                )
            };
            inner.outcomes.insert(
                active.instance_id.clone(),
                Outcome { status, message, exit_code, at_ms: now_ms() },
            );
            (active.instance_id, active.eula_required, active.session_files, user_stopped)
        };
        let _ = state.db().clear_launch_intent(&instance_id);
        for file in files {
            let _ = std::fs::remove_file(file);
        }
        let description = match (killed, exit_code) {
            (true, _) => "The server process was terminated.".to_owned(),
            (false, Some(code)) => format!("The server process exited with code {code}."),
            (false, None) => "The server process has ended.".to_owned(),
        };
        self.system_line(app, &instance_id, description);
        if eula_required && !user_stopped {
            let _ = app.emit(EULA_EVENT, serde_json::json!({ "instanceId": instance_id }));
        }
        self.emit_overview(app);
    }

    fn spawn_monitor(&self, app: AppHandle, session: String) {
        tokio::spawn(async move {
            let mut cpu: Option<CpuSample> = None;
            let mut tick: u64 = 0;
            loop {
                tokio::time::sleep(Duration::from_secs(2)).await;
                tick += 1;
                let state = app.state::<AppState>();
                let manager = &state.server;
                let (java, status, has_commands) = {
                    let inner = manager.lock();
                    match inner.active.as_ref() {
                        Some(active) if active.session == session => (active.java, active.status, active.commands.is_some()),
                        _ => break,
                    }
                };
                let usage = java.and_then(|identity| process_usage(&identity, &mut cpu));
                if usage.is_none() && !has_commands {
                    if java.is_none_or(|identity| !is_identity_alive(&identity)) {
                        manager.handle_exit(&app, &session, None, false, false, None);
                        break;
                    }
                }
                let ping = if tick % 2 == 0 && matches!(status, ServerStatus::Starting | ServerStatus::Running | ServerStatus::Recovering) {
                    ping_local_server().await
                } else {
                    None
                };
                let mut became_ready = false;
                manager.update_active(&session, |active| {
                    if usage.is_some() {
                        active.usage = usage;
                    }
                    if let Some(result) = ping.clone() {
                        if matches!(active.status, ServerStatus::Starting | ServerStatus::Recovering) {
                            active.status = ServerStatus::Running;
                            became_ready = true;
                        }
                        active.ping = Some(result);
                    } else if tick % 2 == 0 && active.status == ServerStatus::Running {
                        active.ping = None;
                    }
                });
                if became_ready {
                    if let Some(id) = manager.active_instance() {
                        let _ = state.db().reset_recovery_attempts(&id);
                    }
                }
                manager.emit_overview(&app);
            }
        });
    }

    fn active_for(&self, instance_id: &str) -> AppResult<(String, Option<mpsc::UnboundedSender<ClientMessage>>, Option<ProcessIdentity>)> {
        let inner = self.lock();
        match inner.active.as_ref() {
            Some(active) if active.instance_id == instance_id => Ok((active.session.clone(), active.commands.clone(), active.java)),
            _ => Err(AppError::new("not_running", "This server isn't running.")),
        }
    }

    pub fn send_command(&self, app: &AppHandle, instance_id: &str, command: &str) -> AppResult<()> {
        let command = command.trim_end_matches(['\r', '\n']);
        if command.trim().is_empty() {
            return Err(AppError::new("empty_command", "Type a command to send."));
        }
        if command.contains(['\n', '\r', '\0']) || command.len() > MAX_COMMAND_LENGTH {
            return Err(AppError::new("invalid_command", "Commands must be a single line."));
        }
        let (_, commands, _) = self.active_for(instance_id)?;
        let sender = commands.ok_or_else(|| AppError::new("console_unavailable", "The server's console isn't connected, so commands can't be sent."))?;
        let normalized = command.strip_prefix('/').unwrap_or(command).to_owned();
        self.emit_lines(app, instance_id, "input", vec![normalized.clone()]);
        sender
            .send(ClientMessage::Command { line: normalized })
            .map_err(|_| AppError::new("console_unavailable", "The connection to the server's console was lost."))
    }

    pub fn stop(&self, app: &AppHandle, instance_id: &str) -> AppResult<()> {
        let (session, commands, _) = self.active_for(instance_id)?;
        let sender = commands.ok_or_else(|| {
            AppError::new(
                "console_unavailable",
                "The server's console isn't connected, so it can't be asked to stop gracefully. Use Force Stop instead.",
            )
        })?;
        let state = app.state::<AppState>();
        let _ = state.db().clear_launch_intent(instance_id);
        sender
            .send(ClientMessage::Stop)
            .map_err(|_| AppError::new("console_unavailable", "The connection to the server's console was lost."))?;
        self.update_active(&session, |active| {
            active.status = ServerStatus::Stopping;
            active.stop_requested_at_ms = Some(now_ms());
        });
        self.system_line(app, instance_id, "Sent \"stop\" to the server. It will save the world and shut down.");
        self.emit_overview(app);
        Ok(())
    }

    pub fn force_stop(&self, app: &AppHandle, instance_id: &str) -> AppResult<()> {
        let (session, commands, java) = self.active_for(instance_id)?;
        let state = app.state::<AppState>();
        let _ = state.db().clear_launch_intent(instance_id);
        self.update_active(&session, |active| {
            active.status = ServerStatus::Stopping;
            active.stop_requested_at_ms.get_or_insert(now_ms());
        });
        self.system_line(app, instance_id, "Force stopping the server. Unsaved world changes may be lost.");
        match commands.and_then(|sender| sender.send(ClientMessage::Kill).ok()) {
            Some(()) => {}
            None => {
                let terminated = java.is_some_and(|identity| terminate_verified(&identity));
                if !terminated && java.is_some_and(|identity| is_identity_alive(&identity)) {
                    return Err(AppError::new("terminate_failed", "Windows refused to terminate the server process."));
                }
                self.handle_exit(app, &session, None, true, true, None);
            }
        }
        self.emit_overview(app);
        Ok(())
    }
}

async fn handshake(client: NamedPipeClient, token: &str) -> AppResult<Handshake> {
    let (read_half, mut write_half) = tokio::io::split(client);
    write_half
        .write_all(&encode_line(&ClientMessage::Auth { token: token.to_owned() }))
        .await
        .map_err(|error| AppError::new("supervisor_unreachable", "Could not talk to the process supervisor.").with_detail(error))?;
    let mut reader = BufReader::with_capacity(256 * 1024, read_half);
    let mut line = String::new();
    match tokio::time::timeout(Duration::from_secs(10), reader.read_line(&mut line)).await {
        Ok(Ok(count)) if count > 0 => {}
        Ok(Ok(_)) => return Err(AppError::new("supervisor_unreachable", "The process supervisor closed the connection.")),
        Ok(Err(error)) => {
            return Err(AppError::new("supervisor_unreachable", "The process supervisor closed the connection.").with_detail(error))
        }
        Err(_) => return Err(AppError::new("supervisor_unreachable", "The process supervisor did not respond in time.")),
    }
    match serde_json::from_str::<SupervisorMessage>(line.trim_end())? {
        SupervisorMessage::Hello { state, history, history_truncated } => Ok((reader, write_half, state, history, history_truncated)),
        SupervisorMessage::Rejected { reason } => Err(AppError::new("supervisor_rejected", format!("The supervisor refused the connection: {reason}"))),
        _ => Err(AppError::new("supervisor_unreachable", "The supervisor sent an unexpected response.")),
    }
}
