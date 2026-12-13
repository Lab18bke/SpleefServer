use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

pub const PROTOCOL_VERSION: u32 = 1;
pub const HISTORY_CAPACITY: usize = 1500;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchSpec {
    pub protocol_version: u32,
    pub instance_id: String,
    pub program: PathBuf,
    pub args: Vec<String>,
    pub working_dir: PathBuf,
    pub pipe_name: String,
    pub auth_token: String,
    pub state_file: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ProcessIdentity {
    pub pid: u32,
    pub created_at: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum OutputStream {
    Stdout,
    Stderr,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutputLine {
    pub seq: u64,
    pub stream: OutputStream,
    pub text: String,
    pub timestamp_ms: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum SessionPhase {
    Launching,
    Running,
    #[serde(rename_all = "camelCase")]
    SpawnFailed { message: String },
    #[serde(rename_all = "camelCase")]
    Exited {
        exit_code: Option<i32>,
        stop_requested: bool,
        killed: bool,
        exited_at_ms: i64,
    },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SessionState {
    pub protocol_version: u32,
    pub instance_id: String,
    pub supervisor: ProcessIdentity,
    pub java: Option<ProcessIdentity>,
    pub pipe_name: String,
    pub started_at_ms: i64,
    pub phase: SessionPhase,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum ClientMessage {
    Auth { token: String },
    Command { line: String },
    Stop,
    Kill,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum SupervisorMessage {
    #[serde(rename_all = "camelCase")]
    Hello {
        state: SessionState,
        history: Vec<OutputLine>,
        history_truncated: bool,
    },
    Output { line: OutputLine },
    #[serde(rename_all = "camelCase")]
    Exited {
        exit_code: Option<i32>,
        stop_requested: bool,
        killed: bool,
    },
    Notice { message: String },
    Rejected { reason: String },
}

pub fn encode_line<T: Serialize>(message: &T) -> Vec<u8> {
    let mut bytes = serde_json::to_vec(message).unwrap_or_default();
    bytes.push(b'\n');
    bytes
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or_default()
}

pub fn decode_console_bytes(bytes: &[u8]) -> String {
    let trimmed = trim_line_ending(bytes);
    match std::str::from_utf8(trimmed) {
        Ok(text) => text.to_owned(),
        Err(_) => trimmed.iter().map(|byte| windows_1252_char(*byte)).collect(),
    }
}

fn trim_line_ending(bytes: &[u8]) -> &[u8] {
    let mut end = bytes.len();
    while end > 0 && (bytes[end - 1] == b'\n' || bytes[end - 1] == b'\r') {
        end -= 1;
    }
    &bytes[..end]
}

fn windows_1252_char(byte: u8) -> char {
    const HIGH: [char; 32] = [
        '€', '\u{81}', '‚', 'ƒ', '„', '…', '†', '‡', 'ˆ', '‰', 'Š', '‹', 'Œ', '\u{8d}', 'Ž',
        '\u{8f}', '\u{90}', '‘', '’', '“', '”', '•', '–', '—', '˜', '™', 'š', '›', 'œ', '\u{9d}',
        'ž', 'Ÿ',
    ];
    match byte {
        0x80..=0x9f => HIGH[(byte - 0x80) as usize],
        _ => byte as char,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_utf8_and_legacy_bytes() {
        assert_eq!(decode_console_bytes(b"hello\r\n"), "hello");
        assert_eq!(decode_console_bytes(&[0x93, b'h', b'i', 0x94]), "“hi”");
        assert_eq!(decode_console_bytes("§aDone".as_bytes()), "§aDone");
    }

    #[test]
    fn messages_round_trip() {
        let message = SupervisorMessage::Exited {
            exit_code: Some(0),
            stop_requested: true,
            killed: false,
        };
        let encoded = encode_line(&message);
        let decoded: SupervisorMessage = serde_json::from_slice(&encoded).unwrap();
        assert!(matches!(
            decoded,
            SupervisorMessage::Exited {
                exit_code: Some(0),
                ..
            }
        ));
    }
}

#[cfg(windows)]
pub mod process;
