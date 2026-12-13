use crate::compat::JavaRequirement;
use crate::jar::JarInspection;
use serde::{Deserialize, Serialize};

pub const INSTANCE_METADATA_FILE: &str = "spleefserver-instance.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeMode {
    Auto,
    Manual,
}

impl RuntimeMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            RuntimeMode::Auto => "auto",
            RuntimeMode::Manual => "manual",
        }
    }

    pub fn parse(value: &str) -> Self {
        if value == "manual" {
            RuntimeMode::Manual
        } else {
            RuntimeMode::Auto
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct InstanceRecord {
    pub id: String,
    pub name: String,
    pub directory: String,
    pub original_jar_name: String,
    pub jar_size: u64,
    pub jar_sha256: String,
    pub detection: JarInspection,
    pub requirement: JavaRequirement,
    pub runtime_mode: RuntimeMode,
    pub runtime_major: Option<u32>,
    pub min_ram_mb: u32,
    pub max_ram_mb: u32,
    pub jvm_args: Vec<String>,
    pub jvm_preset: String,
    pub server_args: Vec<String>,
    pub jar_trusted: bool,
    pub created_at: i64,
    pub last_started_at: Option<i64>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeRecord {
    pub major: u32,
    pub vendor: String,
    pub distribution: String,
    pub version: String,
    pub release_name: String,
    pub image_type: String,
    pub architecture: String,
    pub directory: String,
    pub java_path: String,
    pub size_bytes: u64,
    pub installed_at: i64,
    pub verified_at: Option<i64>,
    pub verified: bool,
    pub verification_message: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RecoveryRecord {
    pub instance_id: String,
    pub intended_running: bool,
    pub launch_spec: Option<String>,
    pub supervisor_pid: Option<u32>,
    pub supervisor_created_at: Option<u64>,
    pub java_pid: Option<u32>,
    pub java_created_at: Option<u64>,
    pub pipe_name: Option<String>,
    pub state_file: Option<String>,
    pub attempts: u32,
    pub last_attempt_at: Option<i64>,
    pub attention_reason: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct StartupConfigUpdate {
    pub runtime_mode: RuntimeMode,
    pub runtime_major: Option<u32>,
    pub min_ram_mb: u32,
    pub max_ram_mb: u32,
    pub jvm_args: Vec<String>,
    pub jvm_preset: String,
    pub server_args: Vec<String>,
}
