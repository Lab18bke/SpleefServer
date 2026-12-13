use crate::compat::{assess, choose_installed, Suitability};
use crate::db::Database;
use crate::error::{display_path, AppError, AppResult, IoContext};
use crate::models::{InstanceRecord, RuntimeMode, RuntimeRecord, StartupConfigUpdate};
use crate::network::SERVER_PORT;
use crate::system::memory_status;
use serde::Serialize;
use std::path::{Path, PathBuf};

pub const EULA_URL: &str = "https://aka.ms/MinecraftEULA";
pub const SERVER_JAR: &str = "server.jar";

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedRuntime {
    pub major: u32,
    pub java_path: PathBuf,
    pub automatic: bool,
    pub suitability: Suitability,
    pub record: RuntimeRecord,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LaunchPreview {
    pub program: Option<String>,
    pub args: Vec<String>,
    pub working_directory: String,
    pub display: String,
    pub runtime: Option<ResolvedRuntime>,
    pub missing_runtime: Option<u32>,
    pub automatic: bool,
}

pub fn runtime_missing(major: u32, automatic: bool) -> AppError {
    let message = if automatic {
        format!("Java {major} is required for this server, but it isn't installed yet.")
    } else {
        format!("The selected Java {major} runtime isn't installed. It needs to be downloaded again.")
    };
    AppError::new("runtime_missing", message).with_data(serde_json::json!({ "major": major }))
}

pub fn desired_runtime_major(instance: &InstanceRecord, installed: &[u32]) -> (u32, bool) {
    match (instance.runtime_mode, instance.runtime_major) {
        (RuntimeMode::Manual, Some(major)) => (major, false),
        _ => (
            choose_installed(&instance.requirement, installed).unwrap_or(instance.requirement.recommended),
            true,
        ),
    }
}

pub fn resolve_runtime(database: &Database, instance: &InstanceRecord) -> AppResult<ResolvedRuntime> {
    let runtimes = database.list_runtimes()?;
    let installed: Vec<u32> = runtimes.iter().map(|r| r.major).collect();
    let (major, automatic) = desired_runtime_major(instance, &installed);
    let record = runtimes
        .into_iter()
        .find(|runtime| runtime.major == major)
        .ok_or_else(|| runtime_missing(major, automatic))?;
    let java_path = PathBuf::from(&record.java_path);
    if !java_path.is_file() {
        return Err(runtime_missing(major, automatic));
    }
    Ok(ResolvedRuntime {
        major,
        java_path,
        automatic,
        suitability: assess(&instance.requirement, major),
        record,
    })
}

pub fn build_args(instance: &InstanceRecord) -> Vec<String> {
    let mut args = vec![format!("-Xms{}M", instance.min_ram_mb), format!("-Xmx{}M", instance.max_ram_mb)];
    args.extend(instance.jvm_args.iter().cloned());
    args.push("-jar".into());
    args.push(SERVER_JAR.into());
    args.extend(instance.server_args.iter().cloned());
    args
}

fn quote(argument: &str) -> String {
    if !argument.is_empty() && !argument.contains([' ', '\t', '"']) {
        return argument.to_owned();
    }
    format!("\"{}\"", argument.replace('"', "\\\""))
}

pub fn display_command(program: &str, args: &[String]) -> String {
    std::iter::once(quote(program)).chain(args.iter().map(|a| quote(a))).collect::<Vec<_>>().join(" ")
}

pub fn preview(database: &Database, instance: &InstanceRecord) -> AppResult<LaunchPreview> {
    let args = build_args(instance);
    let working_directory = display_path(Path::new(&instance.directory));
    match resolve_runtime(database, instance) {
        Ok(runtime) => {
            let program = display_path(&runtime.java_path);
            Ok(LaunchPreview {
                display: display_command(&program, &args),
                program: Some(program),
                args,
                working_directory,
                automatic: runtime.automatic,
                runtime: Some(runtime),
                missing_runtime: None,
            })
        }
        Err(error) if error.code == "runtime_missing" => {
            let installed: Vec<u32> = database.list_runtimes()?.iter().map(|r| r.major).collect();
            let (major, automatic) = desired_runtime_major(instance, &installed);
            Ok(LaunchPreview {
                display: display_command(&format!("<Java {major} — not installed>\\bin\\java.exe"), &args),
                program: None,
                args,
                working_directory,
                automatic,
                runtime: None,
                missing_runtime: Some(major),
            })
        }
        Err(error) => Err(error),
    }
}

pub fn validate_memory(min_mb: u32, max_mb: u32) -> AppResult<()> {
    if min_mb < 256 {
        return Err(AppError::new("invalid_memory", "Minimum memory must be at least 256 MB."));
    }
    if max_mb < 512 {
        return Err(AppError::new("invalid_memory", "Maximum memory must be at least 512 MB."));
    }
    if min_mb > max_mb {
        return Err(AppError::new("invalid_memory", "Minimum memory can't be larger than maximum memory."));
    }
    let total_mb = memory_status().total_bytes / 1_048_576;
    if total_mb > 0 && max_mb as u64 > total_mb {
        return Err(AppError::new(
            "insufficient_memory",
            format!("This computer only has {total_mb} MB of RAM, so {max_mb} MB can't be allocated to the server."),
        ));
    }
    Ok(())
}

pub fn validate_startup(update: &StartupConfigUpdate) -> AppResult<()> {
    validate_memory(update.min_ram_mb, update.max_ram_mb)?;
    if update.runtime_mode == RuntimeMode::Manual && update.runtime_major.is_none() {
        return Err(AppError::new("invalid_runtime", "Choose a Java runtime or switch back to automatic selection."));
    }
    for argument in &update.jvm_args {
        let trimmed = argument.trim();
        if trimmed.is_empty() {
            return Err(AppError::new("invalid_argument", "JVM arguments can't be empty."));
        }
        if trimmed != argument || argument.contains(['\n', '\r', '\0']) {
            return Err(AppError::new("invalid_argument", format!("\"{argument}\" contains leading/trailing spaces or line breaks.")));
        }
        let lowered = trimmed.to_lowercase();
        if lowered.starts_with("-xms") || lowered.starts_with("-xmx") {
            return Err(AppError::new("invalid_argument", "Set memory with the Minimum and Maximum memory fields instead of -Xms/-Xmx."));
        }
        if matches!(lowered.as_str(), "-jar" | "-cp" | "-classpath" | "--class-path") {
            return Err(AppError::new("invalid_argument", format!("\"{trimmed}\" is managed by SpleefServer and can't be added.")));
        }
        if !trimmed.starts_with('-') {
            return Err(AppError::new("invalid_argument", format!("JVM arguments must start with '-' (\"{trimmed}\").")));
        }
    }
    for argument in &update.server_args {
        if argument.trim().is_empty() || argument.contains(['\n', '\r', '\0']) {
            return Err(AppError::new("invalid_argument", "Server arguments can't be empty or contain line breaks."));
        }
    }
    Ok(())
}

pub fn jvm_preset(preset: &str, java_major: u32, max_ram_mb: u32) -> Option<Vec<String>> {
    match preset {
        "default" => Some(Vec::new()),
        "paper" => {
            let large = max_ram_mb >= 12 * 1024;
            let mut flags: Vec<String> = vec![
                "-XX:+UseG1GC".into(),
                "-XX:+ParallelRefProcEnabled".into(),
                "-XX:MaxGCPauseMillis=200".into(),
                "-XX:+UnlockExperimentalVMOptions".into(),
                "-XX:+DisableExplicitGC".into(),
                "-XX:+AlwaysPreTouch".into(),
                format!("-XX:G1NewSizePercent={}", if large { 40 } else { 30 }),
                format!("-XX:G1MaxNewSizePercent={}", if large { 50 } else { 40 }),
                format!("-XX:G1HeapRegionSize={}", if large { "16M" } else { "8M" }),
                format!("-XX:G1ReservePercent={}", if large { 15 } else { 20 }),
                "-XX:G1HeapWastePercent=5".into(),
                "-XX:G1MixedGCCountTarget=4".into(),
                format!("-XX:InitiatingHeapOccupancyPercent={}", if large { 20 } else { 15 }),
                "-XX:G1MixedGCLiveThresholdPercent=90".into(),
            ];
            if java_major < 20 {
                flags.push("-XX:G1RSetUpdatingPauseIntervalMillis=100".into());
            }
            flags.extend([
                "-XX:SurvivorRatio=32".into(),
                "-XX:+PerfDisableSharedMem".into(),
                "-XX:MaxTenuringThreshold=1".into(),
            ]);
            Some(flags)
        }
        _ => None,
    }
}

pub fn enforce_server_port(instance_dir: &Path) -> AppResult<Option<String>> {
    let path = instance_dir.join("server.properties");
    let Ok(content) = std::fs::read_to_string(&path) else {
        return Ok(None);
    };
    let newline = if content.contains("\r\n") { "\r\n" } else { "\n" };
    let mut previous: Option<String> = None;
    let lines: Vec<String> = content
        .lines()
        .map(|line| {
            let trimmed = line.trim_start();
            if let Some(value) = trimmed.strip_prefix("server-port").and_then(|rest| rest.trim_start().strip_prefix(['=', ':'])) {
                let value = value.trim();
                if value != SERVER_PORT.to_string() {
                    previous = Some(value.to_owned());
                    return format!("server-port={SERVER_PORT}");
                }
            }
            line.to_owned()
        })
        .collect();
    match previous {
        Some(old) => {
            let mut output = lines.join(newline);
            if content.ends_with('\n') {
                output.push_str(newline);
            }
            crate::paths::write_atomic(&path, output.as_bytes())?;
            Ok(Some(format!(
                "server.properties had server-port={old}; it was reset to {SERVER_PORT} because SpleefServer always hosts on port {SERVER_PORT}."
            )))
        }
        None => Ok(None),
    }
}

pub fn eula_accepted(instance_dir: &Path) -> bool {
    std::fs::read_to_string(instance_dir.join("eula.txt"))
        .map(|content| {
            content.lines().any(|line| {
                let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
                compact.eq_ignore_ascii_case("eula=true")
            })
        })
        .unwrap_or(false)
}

pub fn accept_eula(instance_dir: &Path) -> AppResult<()> {
    let path = instance_dir.join("eula.txt");
    let existing = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => String::new(),
        Err(error) => return Err(AppError::io("read", &path, error)),
    };
    let newline = if existing.contains("\r\n") { "\r\n" } else { "\n" };
    let mut replaced = false;
    let mut lines: Vec<String> = existing
        .lines()
        .map(|line| {
            let compact: String = line.chars().filter(|c| !c.is_whitespace()).collect();
            if compact.to_lowercase().starts_with("eula=") {
                replaced = true;
                "eula=true".to_owned()
            } else {
                line.to_owned()
            }
        })
        .collect();
    if !replaced {
        if lines.is_empty() {
            lines.push(format!("#By changing the setting below to TRUE you are indicating your agreement to our EULA ({EULA_URL})."));
        }
        lines.push("eula=true".into());
    }
    let mut output = lines.join(newline);
    output.push_str(newline);
    crate::paths::write_atomic(&path, output.as_bytes())
}

pub fn ensure_instance_ready(instance: &InstanceRecord) -> AppResult<PathBuf> {
    let directory = PathBuf::from(&instance.directory);
    if !directory.is_dir() {
        return Err(AppError::new(
            "instance_missing",
            format!("The folder for \"{}\" is missing ({}).", instance.name, display_path(&directory)),
        ));
    }
    let jar = directory.join(SERVER_JAR);
    std::fs::metadata(&jar).io_ctx("find", &jar).map_err(|_| {
        AppError::new("jar_missing", "server.jar is missing from this instance's folder, so it can't be started.")
    })?;
    Ok(directory)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir() -> PathBuf {
        let dir = std::env::temp_dir().join(format!("spleef-launch-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn accepts_eula_preserving_content() {
        let dir = temp_dir();
        std::fs::write(dir.join("eula.txt"), "#By changing the setting below to TRUE...\r\n#Mon Jan 01\r\neula=false\r\n").unwrap();
        assert!(!eula_accepted(&dir));
        accept_eula(&dir).unwrap();
        let content = std::fs::read_to_string(dir.join("eula.txt")).unwrap();
        assert_eq!(content, "#By changing the setting below to TRUE...\r\n#Mon Jan 01\r\neula=true\r\n");
        assert!(eula_accepted(&dir));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn creates_eula_when_missing() {
        let dir = temp_dir();
        accept_eula(&dir).unwrap();
        assert!(eula_accepted(&dir));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn enforces_port() {
        let dir = temp_dir();
        std::fs::write(dir.join("server.properties"), "motd=Hello\nserver-port=25570\nquery.port=25565\n").unwrap();
        let note = enforce_server_port(&dir).unwrap();
        assert!(note.unwrap().contains("25570"));
        assert_eq!(
            std::fs::read_to_string(dir.join("server.properties")).unwrap(),
            "motd=Hello\nserver-port=25565\nquery.port=25565\n"
        );
        assert!(enforce_server_port(&dir).unwrap().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn presets_respect_java_version() {
        let java17 = jvm_preset("paper", 17, 4096).unwrap();
        let java21 = jvm_preset("paper", 21, 16384).unwrap();
        assert!(java17.iter().any(|f| f.contains("G1RSetUpdatingPauseIntervalMillis")));
        assert!(!java21.iter().any(|f| f.contains("G1RSetUpdatingPauseIntervalMillis")));
        assert!(java21.contains(&"-XX:G1HeapRegionSize=16M".to_owned()));
        assert!(jvm_preset("default", 21, 4096).unwrap().is_empty());
    }

    #[test]
    fn quotes_display_command() {
        let display = display_command("C:\\Program Files\\java.exe", &["-Xmx1M".into(), "a b".into()]);
        assert_eq!(display, "\"C:\\Program Files\\java.exe\" -Xmx1M \"a b\"");
    }
}
