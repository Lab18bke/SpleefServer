use crate::db::Database;
use crate::error::{AppError, AppResult, IoContext};
use crate::models::RuntimeRecord;
use crate::paths::{write_atomic, StorageLayout};
use crate::state::AppState;
use crate::system::{directory_size, free_disk_space};
use futures_util::StreamExt;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use spleef_supervisor_protocol::now_ms;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};
use tauri::{AppHandle, Emitter, Manager};
use tokio::io::AsyncWriteExt;
use tokio::sync::watch;

const ADOPTIUM_API: &str = "https://api.adoptium.net/v3/assets/latest";
const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const RUNTIME_METADATA_FILE: &str = "runtime.json";
pub const PROGRESS_EVENT: &str = "runtime://progress";

pub type DownloadResult = Option<Result<RuntimeRecord, AppError>>;

pub struct ActiveDownload {
    pub cancel: Arc<AtomicBool>,
    pub result: watch::Receiver<DownloadResult>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RuntimeProgress {
    pub major: u32,
    pub phase: &'static str,
    pub downloaded_bytes: u64,
    pub total_bytes: u64,
    pub bytes_per_second: u64,
    pub extracted_entries: u64,
    pub total_entries: u64,
    pub message: Option<String>,
}

impl RuntimeProgress {
    fn phase(major: u32, phase: &'static str) -> Self {
        Self {
            major,
            phase,
            downloaded_bytes: 0,
            total_bytes: 0,
            bytes_per_second: 0,
            extracted_entries: 0,
            total_entries: 0,
            message: None,
        }
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteRuntime {
    pub major: u32,
    pub image_type: String,
    pub release_name: String,
    pub version: String,
    pub size_bytes: u64,
    pub file_name: String,
    #[serde(skip)]
    pub link: String,
    #[serde(skip)]
    pub checksum: String,
}

#[derive(Deserialize)]
struct AdoptiumAsset {
    binary: AdoptiumBinary,
    release_name: String,
    version: AdoptiumVersion,
}

#[derive(Deserialize)]
struct AdoptiumBinary {
    image_type: String,
    package: Option<AdoptiumPackage>,
}

#[derive(Deserialize)]
struct AdoptiumPackage {
    name: String,
    link: String,
    size: u64,
    checksum: Option<String>,
}

#[derive(Deserialize)]
struct AdoptiumVersion {
    semver: String,
}

pub fn parse_java_version(output: &str) -> Option<(u32, String)> {
    let line = output.lines().find(|line| line.contains("version \""))?;
    let start = line.find('"')? + 1;
    let end = line[start..].find('"')? + start;
    let version = &line[start..end];
    let mut parts = version.split(['.', '_', '-', '+']);
    let first: u32 = parts.next()?.parse().ok()?;
    let major = if first == 1 { parts.next()?.parse().ok()? } else { first };
    Some((major, version.to_owned()))
}

pub async fn probe_java(java_path: &Path) -> AppResult<(u32, String)> {
    if !java_path.is_file() {
        return Err(AppError::new("java_missing", format!("Java was not found at \"{}\".", crate::error::display_path(java_path))));
    }
    let output = tokio::time::timeout(
        Duration::from_secs(30),
        tokio::process::Command::new(java_path)
            .arg("-version")
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(std::process::Stdio::null())
            .output(),
    )
    .await
    .map_err(|_| AppError::new("java_unresponsive", "Java did not respond when asked for its version."))?
    .map_err(|error| AppError::new("java_unusable", "Java could not be executed.").with_detail(error))?;
    let text = format!("{}\n{}", String::from_utf8_lossy(&output.stderr), String::from_utf8_lossy(&output.stdout));
    parse_java_version(&text)
        .ok_or_else(|| AppError::new("java_unusable", "Java started but did not report a recognisable version.").with_detail(text.trim()))
}

pub fn java_executable(runtime_dir: &Path) -> PathBuf {
    runtime_dir.join("bin").join("java.exe")
}

pub fn reconcile(database: &Database, layout: &StorageLayout) -> AppResult<()> {
    for record in database.list_runtimes()? {
        if !Path::new(&record.java_path).is_file() {
            database.delete_runtime(record.major)?;
        }
    }
    let Ok(entries) = std::fs::read_dir(layout.runtimes()) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        let metadata = entry.path().join(RUNTIME_METADATA_FILE);
        let Ok(bytes) = std::fs::read(&metadata) else { continue };
        let Ok(mut record) = serde_json::from_slice::<RuntimeRecord>(&bytes) else { continue };
        if database.get_runtime(record.major)?.is_some() {
            continue;
        }
        record.directory = entry.path().to_string_lossy().into_owned();
        record.java_path = java_executable(&entry.path()).to_string_lossy().into_owned();
        if Path::new(&record.java_path).is_file() {
            database.upsert_runtime(&record)?;
        }
    }
    Ok(())
}

pub async fn remote_runtime(http: &reqwest::Client, major: u32) -> AppResult<RemoteRuntime> {
    for image_type in ["jre", "jdk"] {
        let url = format!(
            "{ADOPTIUM_API}/{major}/hotspot?architecture=x64&image_type={image_type}&os=windows&vendor=eclipse"
        );
        let response = http.get(&url).send().await?;
        if response.status() == reqwest::StatusCode::NOT_FOUND {
            continue;
        }
        let response = response.error_for_status()?;
        let assets: Vec<AdoptiumAsset> = response.json().await?;
        let found = assets.into_iter().find_map(|asset| {
            let package = asset.binary.package?;
            let checksum = package.checksum?;
            (package.name.ends_with(".zip") && checksum.len() == 64).then(|| RemoteRuntime {
                major,
                image_type: asset.binary.image_type,
                release_name: asset.release_name,
                version: asset.version.semver,
                size_bytes: package.size,
                file_name: package.name,
                link: package.link,
                checksum: checksum.to_lowercase(),
            })
        });
        if let Some(remote) = found {
            if !remote.link.starts_with("https://") {
                return Err(AppError::new("insecure_download", "The Java download link is not secure (HTTPS), so it was refused."));
            }
            return Ok(remote);
        }
    }
    Err(AppError::new(
        "runtime_unavailable",
        format!("Eclipse Temurin does not publish a Windows x64 build of Java {major}."),
    ))
}

pub async fn install(app: AppHandle, major: u32) -> AppResult<RuntimeRecord> {
    let state = app.state::<AppState>();
    let mut receiver = {
        let mut downloads = state.downloads.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Some(active) = downloads.get(&major) {
            active.result.clone()
        } else {
            let (sender, receiver) = watch::channel(None);
            let cancel = Arc::new(AtomicBool::new(false));
            downloads.insert(major, ActiveDownload { cancel: cancel.clone(), result: receiver.clone() });
            let task_app = app.clone();
            tokio::spawn(async move {
                let outcome = perform_install(&task_app, major, cancel).await;
                let progress = match &outcome {
                    Ok(_) => RuntimeProgress::phase(major, "installed"),
                    Err(error) if error.code == "cancelled" => RuntimeProgress::phase(major, "cancelled"),
                    Err(error) => RuntimeProgress { message: Some(error.message.clone()), ..RuntimeProgress::phase(major, "failed") },
                };
                let _ = task_app.emit(PROGRESS_EVENT, progress);
                let task_state = task_app.state::<AppState>();
                task_state
                    .downloads
                    .lock()
                    .unwrap_or_else(|poisoned| poisoned.into_inner())
                    .remove(&major);
                let _ = sender.send(Some(outcome));
            });
            receiver
        }
    };
    loop {
        if let Some(result) = receiver.borrow().clone() {
            return result;
        }
        if receiver.changed().await.is_err() {
            return Err(AppError::internal("The Java download task ended unexpectedly."));
        }
    }
}

pub fn cancel(state: &AppState, major: u32) -> bool {
    let downloads = state.downloads.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    match downloads.get(&major) {
        Some(active) => {
            active.cancel.store(true, Ordering::SeqCst);
            true
        }
        None => false,
    }
}

fn cancelled() -> AppError {
    AppError::new("cancelled", "The Java download was cancelled.")
}

async fn perform_install(app: &AppHandle, major: u32, cancel: Arc<AtomicBool>) -> AppResult<RuntimeRecord> {
    let state = app.state::<AppState>();
    let layout = state.layout();
    let http = state.http.clone();
    let _ = app.emit(PROGRESS_EVENT, RuntimeProgress::phase(major, "resolving"));
    let remote = remote_runtime(&http, major).await?;

    let downloads_dir = layout.downloads();
    std::fs::create_dir_all(&downloads_dir).io_ctx("create", &downloads_dir)?;
    let required = remote.size_bytes.saturating_mul(4).max(300 * 1024 * 1024);
    if let Some(free) = free_disk_space(&downloads_dir) {
        if free < required {
            return Err(AppError::new(
                "insufficient_disk",
                format!(
                    "There isn't enough free disk space to install Java {major}. About {} MB is needed but only {} MB is free.",
                    required / 1_048_576,
                    free / 1_048_576
                ),
            ));
        }
    }

    let safe_name: String = remote
        .file_name
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_') { c } else { '_' })
        .collect();
    let archive_path = downloads_dir.join(&safe_name);
    let partial_path = downloads_dir.join(format!("{safe_name}.part"));

    let archive_ready = archive_path.is_file() && sha256_file(&archive_path)? == remote.checksum;
    if !archive_ready {
        let _ = std::fs::remove_file(&archive_path);
        let download = download_with_resume(app, &http, &remote, &partial_path, &cancel).await;
        if let Err(error) = download {
            if error.code == "cancelled" || error.code == "corrupt_download" {
                let _ = std::fs::remove_file(&partial_path);
            }
            return Err(error);
        }
        std::fs::rename(&partial_path, &archive_path).io_ctx("finalise", &archive_path)?;
    }

    if cancel.load(Ordering::SeqCst) {
        return Err(cancelled());
    }

    let extract_dir = downloads_dir.join(format!("extract-java-{major}-{}", uuid::Uuid::new_v4().simple()));
    let extraction = {
        let app = app.clone();
        let archive = archive_path.clone();
        let target = extract_dir.clone();
        let cancel_flag = cancel.clone();
        tokio::task::spawn_blocking(move || extract_archive(&app, major, &archive, &target, &cancel_flag)).await?
    };
    let extracted_root = match extraction {
        Ok(root) => root,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&extract_dir);
            if error.code == "corrupt_archive" {
                let _ = std::fs::remove_file(&archive_path);
            }
            return Err(error);
        }
    };

    let _ = app.emit(PROGRESS_EVENT, RuntimeProgress::phase(major, "validating"));
    let java_path = java_executable(&extracted_root);
    let (detected_major, version) = match probe_java(&java_path).await {
        Ok(result) => result,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&extract_dir);
            return Err(AppError::new("runtime_invalid", "The downloaded Java runtime did not pass validation.").with_detail(error));
        }
    };
    if detected_major != major {
        let _ = std::fs::remove_dir_all(&extract_dir);
        return Err(AppError::new(
            "runtime_invalid",
            format!("The downloaded runtime reports Java {detected_major}, but Java {major} was requested."),
        ));
    }

    if state.server.runtime_in_use(major) {
        let _ = std::fs::remove_dir_all(&extract_dir);
        return Err(AppError::new("runtime_in_use", format!("Java {major} is being used by the running server.")));
    }
    let runtimes_dir = layout.runtimes();
    std::fs::create_dir_all(&runtimes_dir).io_ctx("create", &runtimes_dir)?;
    let final_dir = layout.runtime_dir(major);
    if final_dir.exists() {
        std::fs::remove_dir_all(&final_dir).io_ctx("replace", &final_dir)?;
    }
    std::fs::rename(&extracted_root, &final_dir).io_ctx("install", &final_dir)?;
    let _ = std::fs::remove_dir_all(&extract_dir);
    let _ = std::fs::remove_file(&archive_path);

    let now = now_ms();
    let record = RuntimeRecord {
        major,
        vendor: "Eclipse Adoptium".into(),
        distribution: "Temurin".into(),
        version,
        release_name: remote.release_name.clone(),
        image_type: remote.image_type.to_uppercase(),
        architecture: "x64".into(),
        directory: final_dir.to_string_lossy().into_owned(),
        java_path: java_executable(&final_dir).to_string_lossy().into_owned(),
        size_bytes: directory_size(&final_dir),
        installed_at: now,
        verified_at: Some(now),
        verified: true,
        verification_message: Some("Checksum verified and java.exe -version succeeded.".into()),
    };
    write_atomic(&final_dir.join(RUNTIME_METADATA_FILE), &serde_json::to_vec_pretty(&record)?)?;
    state.db().upsert_runtime(&record)?;
    Ok(record)
}

fn sha256_file(path: &Path) -> AppResult<String> {
    let mut file = std::fs::File::open(path).io_ctx("open", path)?;
    let mut hasher = Sha256::new();
    let mut buffer = vec![0u8; 1024 * 1024];
    loop {
        let read = file.read(&mut buffer).io_ctx("read", path)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

async fn download_with_resume(
    app: &AppHandle,
    http: &reqwest::Client,
    remote: &RemoteRuntime,
    partial_path: &Path,
    cancel: &AtomicBool,
) -> AppResult<()> {
    let major = remote.major;
    let mut existing = std::fs::metadata(partial_path).map(|m| m.len()).unwrap_or(0);
    if existing > remote.size_bytes {
        let _ = std::fs::remove_file(partial_path);
        existing = 0;
    }
    let mut request = http.get(&remote.link);
    if existing > 0 {
        request = request.header(reqwest::header::RANGE, format!("bytes={existing}-"));
    }
    let response = request.send().await?.error_for_status()?;
    let resumed = existing > 0 && response.status() == reqwest::StatusCode::PARTIAL_CONTENT;
    let mut hasher = Sha256::new();
    let mut file = if resumed {
        let mut prior = std::fs::File::open(partial_path).io_ctx("open", partial_path)?;
        let mut buffer = vec![0u8; 1024 * 1024];
        loop {
            let read = prior.read(&mut buffer).io_ctx("read", partial_path)?;
            if read == 0 {
                break;
            }
            hasher.update(&buffer[..read]);
        }
        tokio::fs::OpenOptions::new().append(true).open(partial_path).await.io_ctx("open", partial_path)?
    } else {
        existing = 0;
        tokio::fs::File::create(partial_path).await.io_ctx("create", partial_path)?
    };

    let total = remote.size_bytes;
    let mut downloaded = existing;
    let mut stream = response.bytes_stream();
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    let mut window_start = Instant::now();
    let mut window_bytes: u64 = 0;
    let mut speed: u64 = 0;
    let stall_limit = Duration::from_secs(45);
    loop {
        if cancel.load(Ordering::SeqCst) {
            drop(file);
            return Err(cancelled());
        }
        let next = match tokio::time::timeout(stall_limit, stream.next()).await {
            Ok(next) => next,
            Err(_) => {
                return Err(AppError::new(
                    "download_interrupted",
                    "The Java download stalled. Your progress was kept; try again to resume.",
                ))
            }
        };
        let Some(chunk) = next else { break };
        let chunk = chunk.map_err(|error| {
            AppError::new("download_interrupted", "The Java download was interrupted. Your progress was kept; try again to resume.")
                .with_detail(error)
        })?;
        file.write_all(&chunk).await.io_ctx("write", partial_path)?;
        hasher.update(&chunk);
        downloaded += chunk.len() as u64;
        window_bytes += chunk.len() as u64;
        let window = window_start.elapsed();
        if window >= Duration::from_millis(750) {
            let instant = (window_bytes as f64 / window.as_secs_f64()) as u64;
            speed = if speed == 0 { instant } else { (speed * 3 + instant) / 4 };
            window_start = Instant::now();
            window_bytes = 0;
        }
        if last_emit.elapsed() >= Duration::from_millis(120) {
            last_emit = Instant::now();
            let _ = app.emit(
                PROGRESS_EVENT,
                RuntimeProgress {
                    downloaded_bytes: downloaded,
                    total_bytes: total,
                    bytes_per_second: speed,
                    ..RuntimeProgress::phase(major, "downloading")
                },
            );
        }
    }
    file.flush().await.io_ctx("write", partial_path)?;
    drop(file);

    if downloaded != total {
        return Err(AppError::new(
            "download_interrupted",
            "The Java download ended early. Your progress was kept; try again to resume.",
        ));
    }
    let _ = app.emit(
        PROGRESS_EVENT,
        RuntimeProgress { downloaded_bytes: downloaded, total_bytes: total, ..RuntimeProgress::phase(major, "verifying") },
    );
    let digest = hex::encode(hasher.finalize());
    if digest != remote.checksum {
        return Err(AppError::new(
            "corrupt_download",
            "The downloaded Java archive failed its SHA-256 integrity check and was deleted. Please try again.",
        )
        .with_detail(format!("expected {}, got {digest}", remote.checksum)));
    }
    Ok(())
}

fn extract_archive(app: &AppHandle, major: u32, archive_path: &Path, target: &Path, cancel: &AtomicBool) -> AppResult<PathBuf> {
    let corrupt = |error: zip::result::ZipError| {
        AppError::new("corrupt_archive", "The Java archive is damaged and could not be extracted. It was deleted; please try again.")
            .with_detail(error)
    };
    let file = std::fs::File::open(archive_path).io_ctx("open", archive_path)?;
    let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file)).map_err(corrupt)?;
    std::fs::create_dir_all(target).io_ctx("create", target)?;
    let total = archive.len() as u64;
    let mut last_emit = Instant::now() - Duration::from_secs(1);
    for index in 0..archive.len() {
        if cancel.load(Ordering::SeqCst) {
            return Err(cancelled());
        }
        let mut entry = archive.by_index(index).map_err(corrupt)?;
        let Some(relative) = entry.enclosed_name() else {
            return Err(AppError::new("corrupt_archive", "The Java archive contains an unsafe file path and was rejected."));
        };
        let destination = target.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&destination).io_ctx("create", &destination)?;
        } else {
            if let Some(parent) = destination.parent() {
                std::fs::create_dir_all(parent).io_ctx("create", parent)?;
            }
            let mut output = std::fs::File::create(&destination).io_ctx("create", &destination)?;
            std::io::copy(&mut entry, &mut output).map_err(|error| {
                if error.kind() == std::io::ErrorKind::InvalidData {
                    AppError::new("corrupt_archive", "The Java archive is damaged and could not be extracted.").with_detail(error)
                } else {
                    AppError::io("extract", &destination, error)
                }
            })?;
            output.flush().io_ctx("write", &destination)?;
        }
        if last_emit.elapsed() >= Duration::from_millis(100) || index as u64 + 1 == total {
            last_emit = Instant::now();
            let _ = app.emit(
                PROGRESS_EVENT,
                RuntimeProgress {
                    extracted_entries: index as u64 + 1,
                    total_entries: total,
                    ..RuntimeProgress::phase(major, "extracting")
                },
            );
        }
    }
    if java_executable(target).is_file() {
        return Ok(target.to_path_buf());
    }
    let roots: Vec<PathBuf> = std::fs::read_dir(target)
        .io_ctx("read", target)?
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| java_executable(path).is_file())
        .collect();
    match roots.as_slice() {
        [root] => Ok(root.clone()),
        _ => Err(AppError::new("corrupt_archive", "The Java archive does not contain bin\\java.exe.")),
    }
}

pub async fn verify(app: &AppHandle, major: u32) -> AppResult<RuntimeRecord> {
    let state = app.state::<AppState>();
    let database = state.db();
    let mut record = database
        .get_runtime(major)?
        .ok_or_else(|| AppError::new("runtime_missing", format!("Java {major} is not installed.")))?;
    let now = now_ms();
    match probe_java(Path::new(&record.java_path)).await {
        Ok((detected, version)) if detected == major => {
            record.verified = true;
            record.version = version;
            record.verification_message = Some("java.exe -version succeeded.".into());
        }
        Ok((detected, _)) => {
            record.verified = false;
            record.verification_message = Some(format!("This runtime reports Java {detected} instead of Java {major}."));
        }
        Err(error) => {
            record.verified = false;
            record.verification_message = Some(error.message);
        }
    }
    record.verified_at = Some(now);
    let directory = PathBuf::from(&record.directory);
    record.size_bytes = tokio::task::spawn_blocking(move || directory_size(&directory)).await.unwrap_or(record.size_bytes);
    database.upsert_runtime(&record)?;
    Ok(record)
}

pub fn remove(state: &AppState, major: u32) -> AppResult<()> {
    if state.server.runtime_in_use(major) {
        return Err(AppError::new(
            "runtime_in_use",
            format!("Java {major} is being used by the running server. Stop the server before removing it."),
        ));
    }
    if state.downloads.lock().unwrap_or_else(|p| p.into_inner()).contains_key(&major) {
        return Err(AppError::new("runtime_busy", format!("Java {major} is currently being downloaded.")));
    }
    let database = state.db();
    let layout = state.layout();
    let directory = match database.get_runtime(major)? {
        Some(record) => PathBuf::from(record.directory),
        None => layout.runtime_dir(major),
    };
    if !crate::paths::is_within(&directory, &layout.runtimes()) || crate::paths::same_path(&directory, &layout.runtimes()) {
        return Err(AppError::new("unsafe_path", "The runtime folder is outside SpleefServer's runtime directory and was not removed."));
    }
    if directory.exists() {
        std::fs::remove_dir_all(&directory).io_ctx("remove", &directory)?;
    }
    database.delete_runtime(major)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_java_versions() {
        assert_eq!(parse_java_version("openjdk version \"17.0.9\" 2023-10-17").unwrap().0, 17);
        assert_eq!(parse_java_version("openjdk version \"1.8.0_392\"\nOpenJDK Runtime").unwrap().0, 8);
        assert_eq!(parse_java_version("openjdk version \"25\" 2025-09-16").unwrap().0, 25);
        assert_eq!(parse_java_version("java version \"21.0.2\" 2024-01-16 LTS").unwrap().0, 21);
        assert!(parse_java_version("garbage").is_none());
    }
}
