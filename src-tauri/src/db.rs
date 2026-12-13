use crate::error::{AppError, AppResult};
use crate::models::{InstanceRecord, RecoveryRecord, RuntimeMode, RuntimeRecord, INSTANCE_METADATA_FILE};
use rusqlite::{params, Connection, OptionalExtension, Row};
use spleef_supervisor_protocol::now_ms;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};

const SCHEMA_VERSION: i32 = 1;

const MIGRATION_V1: &str = r#"
CREATE TABLE IF NOT EXISTS instances (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    directory TEXT NOT NULL,
    original_jar_name TEXT NOT NULL,
    jar_size INTEGER NOT NULL,
    jar_sha256 TEXT NOT NULL,
    minecraft_version TEXT,
    software_id TEXT NOT NULL,
    detection_json TEXT NOT NULL,
    requirement_json TEXT NOT NULL,
    runtime_mode TEXT NOT NULL DEFAULT 'auto',
    runtime_major INTEGER,
    min_ram_mb INTEGER NOT NULL,
    max_ram_mb INTEGER NOT NULL,
    jvm_args_json TEXT NOT NULL,
    jvm_preset TEXT NOT NULL,
    server_args_json TEXT NOT NULL,
    jar_trusted INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    last_started_at INTEGER
);
CREATE TABLE IF NOT EXISTS runtimes (
    major INTEGER PRIMARY KEY,
    vendor TEXT NOT NULL,
    distribution TEXT NOT NULL,
    version TEXT NOT NULL,
    release_name TEXT NOT NULL,
    image_type TEXT NOT NULL,
    architecture TEXT NOT NULL,
    directory TEXT NOT NULL,
    java_path TEXT NOT NULL,
    size_bytes INTEGER NOT NULL,
    installed_at INTEGER NOT NULL,
    verified_at INTEGER,
    verified INTEGER NOT NULL DEFAULT 0,
    verification_message TEXT
);
CREATE TABLE IF NOT EXISTS recovery (
    instance_id TEXT PRIMARY KEY REFERENCES instances(id) ON DELETE CASCADE,
    intended_running INTEGER NOT NULL DEFAULT 0,
    launch_spec TEXT,
    supervisor_pid INTEGER,
    supervisor_created_at INTEGER,
    java_pid INTEGER,
    java_created_at INTEGER,
    pipe_name TEXT,
    state_file TEXT,
    attempts INTEGER NOT NULL DEFAULT 0,
    last_attempt_at INTEGER,
    attention_reason TEXT,
    updated_at INTEGER NOT NULL
);
"#;

pub struct Database {
    connection: Mutex<Connection>,
}

pub struct OpenOutcome {
    pub database: Database,
    pub notice: Option<String>,
}

impl Database {
    pub fn open(path: &Path, instances_dir: &Path) -> AppResult<OpenOutcome> {
        match Self::try_open(path) {
            Ok(database) => Ok(OpenOutcome { database, notice: None }),
            Err(error) if path.exists() => {
                let quarantine = path.with_file_name(format!("spleefserver.corrupt-{}.db", now_ms()));
                std::fs::rename(path, &quarantine).map_err(|rename_error| {
                    AppError::new(
                        "database_unusable",
                        "SpleefServer's database is damaged and could not be moved aside. Close other programs that might be using it and restart SpleefServer.",
                    )
                    .with_detail(rename_error)
                })?;
                for suffix in ["-wal", "-shm"] {
                    let sidecar = PathBuf::from(format!("{}{suffix}", path.display()));
                    let _ = std::fs::remove_file(sidecar);
                }
                let database = Self::try_open(path)?;
                let restored = database.restore_from_metadata(instances_dir);
                Ok(OpenOutcome {
                    database,
                    notice: Some(format!(
                        "SpleefServer's database was damaged ({}). It was moved to \"{}\" and rebuilt; {restored} instance(s) were restored from their folders.",
                        error.message,
                        quarantine.display()
                    )),
                })
            }
            Err(error) => Err(error),
        }
    }

    fn try_open(path: &Path) -> AppResult<Self> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| AppError::io("create", parent, error))?;
        }
        let connection = Connection::open(path)?;
        connection.pragma_update(None, "journal_mode", "WAL")?;
        connection.pragma_update(None, "foreign_keys", true)?;
        connection.pragma_update(None, "synchronous", "NORMAL")?;
        connection.busy_timeout(std::time::Duration::from_secs(5))?;
        let check: String = connection.query_row("PRAGMA quick_check", [], |row| row.get(0))?;
        if check != "ok" {
            return Err(AppError::new("database_corrupt", "The database failed its integrity check.").with_detail(check));
        }
        let version: i32 = connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(AppError::new(
                "database_newer",
                "This database was created by a newer version of SpleefServer.",
            ));
        }
        if version < 1 {
            let transaction = connection.unchecked_transaction()?;
            transaction.execute_batch(MIGRATION_V1)?;
            transaction.pragma_update(None, "user_version", SCHEMA_VERSION)?;
            transaction.commit()?;
        }
        Ok(Self { connection: Mutex::new(connection) })
    }

    fn lock(&self) -> MutexGuard<'_, Connection> {
        self.connection.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn checkpoint(&self) -> AppResult<()> {
        self.lock().execute_batch("PRAGMA wal_checkpoint(TRUNCATE);")?;
        Ok(())
    }

    fn restore_from_metadata(&self, instances_dir: &Path) -> usize {
        let Ok(entries) = std::fs::read_dir(instances_dir) else {
            return 0;
        };
        let mut restored = 0;
        for entry in entries.flatten() {
            let metadata_path = entry.path().join(INSTANCE_METADATA_FILE);
            let Ok(bytes) = std::fs::read(&metadata_path) else { continue };
            let Ok(mut record) = serde_json::from_slice::<InstanceRecord>(&bytes) else { continue };
            record.directory = entry.path().to_string_lossy().into_owned();
            if self.insert_instance(&record).is_ok() {
                restored += 1;
            }
        }
        restored
    }

    pub fn insert_instance(&self, record: &InstanceRecord) -> AppResult<()> {
        self.lock().execute(
            "INSERT INTO instances (id, name, directory, original_jar_name, jar_size, jar_sha256, minecraft_version, software_id,
                detection_json, requirement_json, runtime_mode, runtime_major, min_ram_mb, max_ram_mb, jvm_args_json, jvm_preset,
                server_args_json, jar_trusted, created_at, last_started_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)",
            params![
                record.id,
                record.name,
                record.directory,
                record.original_jar_name,
                record.jar_size as i64,
                record.jar_sha256,
                record.detection.minecraft_version,
                record.detection.software_id,
                serde_json::to_string(&record.detection)?,
                serde_json::to_string(&record.requirement)?,
                record.runtime_mode.as_str(),
                record.runtime_major,
                record.min_ram_mb,
                record.max_ram_mb,
                serde_json::to_string(&record.jvm_args)?,
                record.jvm_preset,
                serde_json::to_string(&record.server_args)?,
                record.jar_trusted,
                record.created_at,
                record.last_started_at,
            ],
        )?;
        write_metadata_mirror(record);
        Ok(())
    }

    pub fn save_instance(&self, record: &InstanceRecord) -> AppResult<()> {
        let changed = self.lock().execute(
            "UPDATE instances SET name = ?2, directory = ?3, minecraft_version = ?4, software_id = ?5, detection_json = ?6,
                requirement_json = ?7, runtime_mode = ?8, runtime_major = ?9, min_ram_mb = ?10, max_ram_mb = ?11,
                jvm_args_json = ?12, jvm_preset = ?13, server_args_json = ?14, jar_trusted = ?15, last_started_at = ?16
             WHERE id = ?1",
            params![
                record.id,
                record.name,
                record.directory,
                record.detection.minecraft_version,
                record.detection.software_id,
                serde_json::to_string(&record.detection)?,
                serde_json::to_string(&record.requirement)?,
                record.runtime_mode.as_str(),
                record.runtime_major,
                record.min_ram_mb,
                record.max_ram_mb,
                serde_json::to_string(&record.jvm_args)?,
                record.jvm_preset,
                serde_json::to_string(&record.server_args)?,
                record.jar_trusted,
                record.last_started_at,
            ],
        )?;
        if changed == 0 {
            return Err(instance_not_found());
        }
        write_metadata_mirror(record);
        Ok(())
    }

    pub fn list_instances(&self) -> AppResult<Vec<InstanceRecord>> {
        let connection = self.lock();
        let mut statement = connection.prepare("SELECT * FROM instances ORDER BY created_at ASC")?;
        let rows = statement.query_map([], instance_from_row)?;
        let mut records = Vec::new();
        for row in rows {
            records.push(row??);
        }
        Ok(records)
    }

    pub fn get_instance(&self, id: &str) -> AppResult<InstanceRecord> {
        let connection = self.lock();
        let record = connection
            .query_row("SELECT * FROM instances WHERE id = ?1", [id], instance_from_row)
            .optional()?;
        match record {
            Some(result) => result,
            None => Err(instance_not_found()),
        }
    }

    pub fn delete_instance(&self, id: &str) -> AppResult<()> {
        self.lock().execute("DELETE FROM instances WHERE id = ?1", [id])?;
        Ok(())
    }

    pub fn list_runtimes(&self) -> AppResult<Vec<RuntimeRecord>> {
        let connection = self.lock();
        let mut statement = connection.prepare("SELECT * FROM runtimes ORDER BY major ASC")?;
        let rows = statement.query_map([], runtime_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn get_runtime(&self, major: u32) -> AppResult<Option<RuntimeRecord>> {
        Ok(self
            .lock()
            .query_row("SELECT * FROM runtimes WHERE major = ?1", [major], runtime_from_row)
            .optional()?)
    }

    pub fn upsert_runtime(&self, record: &RuntimeRecord) -> AppResult<()> {
        self.lock().execute(
            "INSERT INTO runtimes (major, vendor, distribution, version, release_name, image_type, architecture, directory, java_path,
                size_bytes, installed_at, verified_at, verified, verification_message)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)
             ON CONFLICT(major) DO UPDATE SET vendor = excluded.vendor, distribution = excluded.distribution, version = excluded.version,
                release_name = excluded.release_name, image_type = excluded.image_type, architecture = excluded.architecture,
                directory = excluded.directory, java_path = excluded.java_path, size_bytes = excluded.size_bytes,
                installed_at = excluded.installed_at, verified_at = excluded.verified_at, verified = excluded.verified,
                verification_message = excluded.verification_message",
            params![
                record.major,
                record.vendor,
                record.distribution,
                record.version,
                record.release_name,
                record.image_type,
                record.architecture,
                record.directory,
                record.java_path,
                record.size_bytes as i64,
                record.installed_at,
                record.verified_at,
                record.verified,
                record.verification_message,
            ],
        )?;
        Ok(())
    }

    pub fn delete_runtime(&self, major: u32) -> AppResult<()> {
        self.lock().execute("DELETE FROM runtimes WHERE major = ?1", [major])?;
        Ok(())
    }

    pub fn recovery_records(&self) -> AppResult<Vec<RecoveryRecord>> {
        let connection = self.lock();
        let mut statement = connection.prepare("SELECT * FROM recovery")?;
        let rows = statement.query_map([], recovery_from_row)?;
        Ok(rows.collect::<Result<Vec<_>, _>>()?)
    }

    pub fn recovery_for(&self, instance_id: &str) -> AppResult<Option<RecoveryRecord>> {
        Ok(self
            .lock()
            .query_row("SELECT * FROM recovery WHERE instance_id = ?1", [instance_id], recovery_from_row)
            .optional()?)
    }

    pub fn record_launch_intent(&self, instance_id: &str, launch_spec: &str, state_file: &str, pipe_name: &str, is_recovery: bool) -> AppResult<()> {
        let now = now_ms();
        self.lock().execute(
            "INSERT INTO recovery (instance_id, intended_running, launch_spec, state_file, pipe_name, attempts, last_attempt_at,
                attention_reason, supervisor_pid, supervisor_created_at, java_pid, java_created_at, updated_at)
             VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6, NULL, NULL, NULL, NULL, NULL, ?6)
             ON CONFLICT(instance_id) DO UPDATE SET intended_running = 1, launch_spec = excluded.launch_spec,
                state_file = excluded.state_file, pipe_name = excluded.pipe_name,
                attempts = CASE WHEN ?7 THEN recovery.attempts + 1 ELSE 0 END,
                last_attempt_at = excluded.last_attempt_at, attention_reason = NULL, supervisor_pid = NULL,
                supervisor_created_at = NULL, java_pid = NULL, java_created_at = NULL, updated_at = excluded.updated_at",
            params![instance_id, launch_spec, state_file, pipe_name, if is_recovery { 1 } else { 0 }, now, is_recovery],
        )?;
        Ok(())
    }

    pub fn record_process_identities(
        &self,
        instance_id: &str,
        supervisor: (u32, u64),
        java: Option<(u32, u64)>,
    ) -> AppResult<()> {
        self.lock().execute(
            "UPDATE recovery SET supervisor_pid = ?2, supervisor_created_at = ?3, java_pid = ?4, java_created_at = ?5, updated_at = ?6
             WHERE instance_id = ?1",
            params![
                instance_id,
                supervisor.0,
                supervisor.1 as i64,
                java.map(|identity| identity.0),
                java.map(|identity| identity.1 as i64),
                now_ms()
            ],
        )?;
        Ok(())
    }

    pub fn reset_recovery_attempts(&self, instance_id: &str) -> AppResult<()> {
        self.lock().execute(
            "UPDATE recovery SET attempts = 0, attention_reason = NULL, updated_at = ?2 WHERE instance_id = ?1",
            params![instance_id, now_ms()],
        )?;
        Ok(())
    }

    pub fn clear_launch_intent(&self, instance_id: &str) -> AppResult<()> {
        self.lock().execute(
            "UPDATE recovery SET intended_running = 0, updated_at = ?2 WHERE instance_id = ?1",
            params![instance_id, now_ms()],
        )?;
        Ok(())
    }

    pub fn mark_needs_attention(&self, instance_id: &str, reason: &str) -> AppResult<()> {
        self.lock().execute(
            "UPDATE recovery SET intended_running = 0, attention_reason = ?2, updated_at = ?3 WHERE instance_id = ?1",
            params![instance_id, reason, now_ms()],
        )?;
        Ok(())
    }

    pub fn clear_attention(&self, instance_id: &str) -> AppResult<()> {
        self.lock().execute(
            "UPDATE recovery SET attention_reason = NULL, attempts = 0, updated_at = ?2 WHERE instance_id = ?1",
            params![instance_id, now_ms()],
        )?;
        Ok(())
    }

    pub fn rewrite_root(&self, old_root: &str, new_root: &str) -> AppResult<()> {
        let mut connection = self.lock();
        let transaction = connection.transaction()?;
        let replace = |column: &str, table: &str| -> String {
            format!(
                "UPDATE {table} SET {column} = ?2 || substr({column}, length(?1) + 1) WHERE substr(lower({column}), 1, length(?1)) = lower(?1)"
            )
        };
        transaction.execute(&replace("directory", "instances"), params![old_root, new_root])?;
        transaction.execute(&replace("directory", "runtimes"), params![old_root, new_root])?;
        transaction.execute(&replace("java_path", "runtimes"), params![old_root, new_root])?;
        transaction.execute(&replace("state_file", "recovery"), params![old_root, new_root])?;
        transaction.commit()?;
        Ok(())
    }
}

fn instance_not_found() -> AppError {
    AppError::new("instance_not_found", "That server instance no longer exists.")
}

fn write_metadata_mirror(record: &InstanceRecord) {
    let path = Path::new(&record.directory).join(INSTANCE_METADATA_FILE);
    if let Ok(bytes) = serde_json::to_vec_pretty(record) {
        let _ = crate::paths::write_atomic(&path, &bytes);
    }
}

fn instance_from_row(row: &Row<'_>) -> rusqlite::Result<AppResult<InstanceRecord>> {
    let detection: String = row.get("detection_json")?;
    let requirement: String = row.get("requirement_json")?;
    let jvm_args: String = row.get("jvm_args_json")?;
    let server_args: String = row.get("server_args_json")?;
    let runtime_mode: String = row.get("runtime_mode")?;
    let jar_size: i64 = row.get("jar_size")?;
    let base = (
        row.get::<_, String>("id")?,
        row.get::<_, String>("name")?,
        row.get::<_, String>("directory")?,
        row.get::<_, String>("original_jar_name")?,
        row.get::<_, String>("jar_sha256")?,
        row.get::<_, Option<u32>>("runtime_major")?,
        row.get::<_, u32>("min_ram_mb")?,
        row.get::<_, u32>("max_ram_mb")?,
        row.get::<_, String>("jvm_preset")?,
        row.get::<_, bool>("jar_trusted")?,
        row.get::<_, i64>("created_at")?,
        row.get::<_, Option<i64>>("last_started_at")?,
    );
    Ok((|| {
        Ok(InstanceRecord {
            id: base.0,
            name: base.1,
            directory: base.2,
            original_jar_name: base.3,
            jar_size: jar_size.max(0) as u64,
            jar_sha256: base.4,
            detection: serde_json::from_str(&detection)?,
            requirement: serde_json::from_str(&requirement)?,
            runtime_mode: RuntimeMode::parse(&runtime_mode),
            runtime_major: base.5,
            min_ram_mb: base.6,
            max_ram_mb: base.7,
            jvm_args: serde_json::from_str(&jvm_args)?,
            jvm_preset: base.8,
            server_args: serde_json::from_str(&server_args)?,
            jar_trusted: base.9,
            created_at: base.10,
            last_started_at: base.11,
        })
    })())
}

fn runtime_from_row(row: &Row<'_>) -> rusqlite::Result<RuntimeRecord> {
    Ok(RuntimeRecord {
        major: row.get("major")?,
        vendor: row.get("vendor")?,
        distribution: row.get("distribution")?,
        version: row.get("version")?,
        release_name: row.get("release_name")?,
        image_type: row.get("image_type")?,
        architecture: row.get("architecture")?,
        directory: row.get("directory")?,
        java_path: row.get("java_path")?,
        size_bytes: row.get::<_, i64>("size_bytes")?.max(0) as u64,
        installed_at: row.get("installed_at")?,
        verified_at: row.get("verified_at")?,
        verified: row.get("verified")?,
        verification_message: row.get("verification_message")?,
    })
}

fn recovery_from_row(row: &Row<'_>) -> rusqlite::Result<RecoveryRecord> {
    Ok(RecoveryRecord {
        instance_id: row.get("instance_id")?,
        intended_running: row.get("intended_running")?,
        launch_spec: row.get("launch_spec")?,
        supervisor_pid: row.get("supervisor_pid")?,
        supervisor_created_at: row.get::<_, Option<i64>>("supervisor_created_at")?.map(|value| value as u64),
        java_pid: row.get("java_pid")?,
        java_created_at: row.get::<_, Option<i64>>("java_created_at")?.map(|value| value as u64),
        pipe_name: row.get("pipe_name")?,
        state_file: row.get("state_file")?,
        attempts: row.get("attempts")?,
        last_attempt_at: row.get("last_attempt_at")?,
        attention_reason: row.get("attention_reason")?,
    })
}
