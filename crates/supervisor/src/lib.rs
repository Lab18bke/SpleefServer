mod job;

use spleef_supervisor_protocol::process::{current_process_identity, identity_of};
use spleef_supervisor_protocol::{
    decode_console_bytes, encode_line, now_ms, ClientMessage, LaunchSpec, OutputLine,
    OutputStream, SessionPhase, SessionState, SupervisorMessage, HISTORY_CAPACITY,
    PROTOCOL_VERSION,
};
use std::collections::VecDeque;
use std::path::Path;
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncRead, AsyncWriteExt, BufReader};
use tokio::net::windows::named_pipe::{NamedPipeServer, ServerOptions};
use tokio::process::Command;
use tokio::sync::{broadcast, mpsc, Notify};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const AUTH_TIMEOUT: Duration = Duration::from_secs(5);
const EXIT_LINGER: Duration = Duration::from_millis(1500);

struct Shared {
    spec: LaunchSpec,
    state: Mutex<SessionState>,
    history: Mutex<VecDeque<OutputLine>>,
    history_truncated: AtomicBool,
    next_seq: AtomicU64,
    events: broadcast::Sender<SupervisorMessage>,
    stdin: mpsc::UnboundedSender<String>,
    stop_requested: AtomicBool,
    killed: AtomicBool,
    kill: Notify,
}

impl Shared {
    fn record_output(&self, stream: OutputStream, text: String) {
        let line = OutputLine {
            seq: self.next_seq.fetch_add(1, Ordering::SeqCst),
            stream,
            text,
            timestamp_ms: now_ms(),
        };
        {
            let mut history = self.history.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            if history.len() >= HISTORY_CAPACITY {
                history.pop_front();
                self.history_truncated.store(true, Ordering::SeqCst);
            }
            history.push_back(line.clone());
        }
        let _ = self.events.send(SupervisorMessage::Output { line });
    }

    fn set_phase(&self, phase: SessionPhase) {
        let snapshot = {
            let mut state = self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            state.phase = phase;
            state.clone()
        };
        write_state(&self.spec.state_file, &snapshot);
    }

    fn snapshot(&self) -> (SessionState, Vec<OutputLine>, bool) {
        let state = self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).clone();
        let history: Vec<OutputLine> = self
            .history
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .iter()
            .cloned()
            .collect();
        (state, history, self.history_truncated.load(Ordering::SeqCst))
    }
}

pub const SUPERVISE_FLAG: &str = "--supervise";

pub fn run_if_requested() -> Option<i32> {
    if std::env::args().nth(1).as_deref() != Some(SUPERVISE_FLAG) {
        return None;
    }
    let code = match read_spec_from_args() {
        Some(spec) => match tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime.block_on(run(spec)),
            Err(_) => 3,
        },
        None => 64,
    };
    Some(code)
}

fn read_spec_from_args() -> Option<LaunchSpec> {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--spec" {
            let path = args.next()?;
            let bytes = std::fs::read(path).ok()?;
            let spec: LaunchSpec = serde_json::from_slice(&bytes).ok()?;
            if spec.protocol_version == PROTOCOL_VERSION {
                return Some(spec);
            }
            return None;
        }
    }
    None
}

fn write_state(path: &Path, state: &SessionState) {
    let Ok(bytes) = serde_json::to_vec_pretty(state) else {
        return;
    };
    let temporary = path.with_extension("json.tmp");
    if std::fs::write(&temporary, bytes).is_ok() {
        let _ = std::fs::rename(&temporary, path);
    }
}

async fn run(spec: LaunchSpec) -> i32 {
    let job_contained = job::contain_current_process();
    let supervisor_identity = current_process_identity();
    let initial_state = SessionState {
        protocol_version: PROTOCOL_VERSION,
        instance_id: spec.instance_id.clone(),
        supervisor: supervisor_identity,
        java: None,
        pipe_name: spec.pipe_name.clone(),
        started_at_ms: now_ms(),
        phase: SessionPhase::Launching,
    };
    write_state(&spec.state_file, &initial_state);

    let first_server = match ServerOptions::new()
        .first_pipe_instance(true)
        .reject_remote_clients(true)
        .create(&spec.pipe_name)
    {
        Ok(server) => server,
        Err(error) => {
            let mut failed = initial_state;
            failed.phase = SessionPhase::SpawnFailed {
                message: format!("The supervisor could not open its communication pipe: {error}"),
            };
            write_state(&spec.state_file, &failed);
            return 2;
        }
    };

    let mut child = match Command::new(&spec.program)
        .args(&spec.args)
        .current_dir(&spec.working_dir)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .creation_flags(CREATE_NO_WINDOW)
        .kill_on_drop(true)
        .spawn()
    {
        Ok(child) => child,
        Err(error) => {
            let mut failed = initial_state;
            failed.phase = SessionPhase::SpawnFailed {
                message: format!("Java could not be started: {error}"),
            };
            write_state(&spec.state_file, &failed);
            return 2;
        }
    };

    let java_identity = child.id().and_then(identity_of);
    let (stdin_tx, mut stdin_rx) = mpsc::unbounded_channel::<String>();
    let (events, _) = broadcast::channel(8192);
    let mut running_state = initial_state;
    running_state.java = java_identity;
    running_state.phase = SessionPhase::Running;
    write_state(&spec.state_file, &running_state);

    let shared = Arc::new(Shared {
        spec,
        state: Mutex::new(running_state),
        history: Mutex::new(VecDeque::with_capacity(HISTORY_CAPACITY)),
        history_truncated: AtomicBool::new(false),
        next_seq: AtomicU64::new(1),
        events,
        stdin: stdin_tx,
        stop_requested: AtomicBool::new(false),
        killed: AtomicBool::new(false),
        kill: Notify::new(),
    });

    if !job_contained {
        let _ = shared.events.send(SupervisorMessage::Notice {
            message: "The supervisor could not attach a Windows job object; Java may outlive the supervisor if it is terminated.".into(),
        });
    }

    let stdout_task = child
        .stdout
        .take()
        .map(|stdout| tokio::spawn(pump_output(stdout, OutputStream::Stdout, shared.clone())));
    let stderr_task = child
        .stderr
        .take()
        .map(|stderr| tokio::spawn(pump_output(stderr, OutputStream::Stderr, shared.clone())));

    if let Some(mut stdin) = child.stdin.take() {
        let notice_shared = shared.clone();
        tokio::spawn(async move {
            while let Some(line) = stdin_rx.recv().await {
                let mut payload = line.into_bytes();
                payload.push(b'\n');
                let result = async {
                    stdin.write_all(&payload).await?;
                    stdin.flush().await
                }
                .await;
                if let Err(error) = result {
                    let _ = notice_shared.events.send(SupervisorMessage::Notice {
                        message: format!("The command could not be delivered to the server: {error}"),
                    });
                }
            }
        });
    }

    tokio::spawn(serve_clients(first_server, shared.clone()));

    let exit_code = loop {
        tokio::select! {
            status = child.wait() => {
                break status.ok().and_then(|status| status.code());
            }
            _ = shared.kill.notified() => {
                shared.killed.store(true, Ordering::SeqCst);
                let _ = child.start_kill();
            }
        }
    };

    for task in [stdout_task, stderr_task].into_iter().flatten() {
        let _ = tokio::time::timeout(Duration::from_secs(3), task).await;
    }

    let stop_requested = shared.stop_requested.load(Ordering::SeqCst);
    let killed = shared.killed.load(Ordering::SeqCst);
    shared.set_phase(SessionPhase::Exited {
        exit_code,
        stop_requested,
        killed,
        exited_at_ms: now_ms(),
    });
    let _ = shared.events.send(SupervisorMessage::Exited {
        exit_code,
        stop_requested,
        killed,
    });
    tokio::time::sleep(EXIT_LINGER).await;
    0
}

async fn pump_output<R: AsyncRead + Unpin>(reader: R, stream: OutputStream, shared: Arc<Shared>) {
    let mut reader = BufReader::with_capacity(64 * 1024, reader);
    let mut buffer = Vec::with_capacity(512);
    loop {
        buffer.clear();
        match reader.read_until(b'\n', &mut buffer).await {
            Ok(0) | Err(_) => break,
            Ok(_) => shared.record_output(stream, decode_console_bytes(&buffer)),
        }
    }
}

async fn serve_clients(mut server: NamedPipeServer, shared: Arc<Shared>) {
    loop {
        if server.connect().await.is_err() {
            tokio::time::sleep(Duration::from_millis(250)).await;
        } else {
            let connected = server;
            tokio::spawn(handle_client(connected, shared.clone()));
        }
        server = loop {
            match ServerOptions::new()
                .reject_remote_clients(true)
                .create(&shared.spec.pipe_name)
            {
                Ok(next) => break next,
                Err(_) => tokio::time::sleep(Duration::from_millis(500)).await,
            }
        };
    }
}

async fn handle_client(pipe: NamedPipeServer, shared: Arc<Shared>) {
    let (read_half, mut write_half) = tokio::io::split(pipe);
    let mut lines = BufReader::new(read_half).lines();

    let authenticated = match tokio::time::timeout(AUTH_TIMEOUT, lines.next_line()).await {
        Ok(Ok(Some(line))) => matches!(
            serde_json::from_str::<ClientMessage>(&line),
            Ok(ClientMessage::Auth { token }) if token == shared.spec.auth_token
        ),
        _ => false,
    };
    if !authenticated {
        let rejection = SupervisorMessage::Rejected { reason: "authentication failed".into() };
        let _ = write_half.write_all(&encode_line(&rejection)).await;
        return;
    }

    let mut events = shared.events.subscribe();
    let (state, history, history_truncated) = shared.snapshot();
    let last_seen = history.last().map(|line| line.seq).unwrap_or(0);
    let hello = SupervisorMessage::Hello { state, history, history_truncated };
    if write_half.write_all(&encode_line(&hello)).await.is_err() {
        return;
    }

    let writer = tokio::spawn(async move {
        loop {
            let message = match events.recv().await {
                Ok(SupervisorMessage::Output { line }) if line.seq <= last_seen => continue,
                Ok(message) => message,
                Err(broadcast::error::RecvError::Lagged(skipped)) => SupervisorMessage::Notice {
                    message: format!("{skipped} console lines were skipped because output arrived faster than it could be delivered."),
                },
                Err(broadcast::error::RecvError::Closed) => break,
            };
            if write_half.write_all(&encode_line(&message)).await.is_err() {
                break;
            }
        }
    });

    while let Ok(Some(line)) = lines.next_line().await {
        match serde_json::from_str::<ClientMessage>(&line) {
            Ok(ClientMessage::Command { line }) => {
                let _ = shared.stdin.send(line);
            }
            Ok(ClientMessage::Stop) => {
                shared.stop_requested.store(true, Ordering::SeqCst);
                let _ = shared.stdin.send("stop".into());
            }
            Ok(ClientMessage::Kill) => {
                shared.stop_requested.store(true, Ordering::SeqCst);
                shared.kill.notify_one();
            }
            Ok(ClientMessage::Auth { .. }) | Err(_) => {}
        }
    }
    writer.abort();
}
