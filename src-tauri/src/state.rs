use crate::compat::CompatibilityDatabase;
use crate::db::Database;
use crate::paths::StorageLayout;
use crate::runtimes::ActiveDownload;
use crate::server::ServerManager;
use crate::settings::AppSettings;
use crate::textures::TextureManager;
use serde::Serialize;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock};

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Notice {
    pub id: String,
    pub kind: &'static str,
    pub title: String,
    pub message: String,
    pub instance_id: Option<String>,
}

#[derive(Debug, Clone)]
pub struct PickedFiles {
    pub paths: Vec<PathBuf>,
    pub created_at: std::time::Instant,
}

pub struct AppState {
    layout: RwLock<StorageLayout>,
    database: RwLock<Arc<Database>>,
    pub settings: RwLock<AppSettings>,
    pub compat: RwLock<CompatibilityDatabase>,
    pub http: reqwest::Client,
    pub downloads: Mutex<HashMap<u32, ActiveDownload>>,
    pub server: ServerManager,
    pub textures: TextureManager,
    pub picks: Mutex<HashMap<String, PickedFiles>>,
    pub notices: Mutex<Vec<Notice>>,
    pub migration: tokio::sync::Mutex<()>,
}

impl AppState {
    pub fn new(layout: StorageLayout, database: Database, settings: AppSettings, compat: CompatibilityDatabase) -> Self {
        let http = reqwest::Client::builder()
            .user_agent(concat!("SpleefServer/", env!("CARGO_PKG_VERSION")))
            .connect_timeout(std::time::Duration::from_secs(20))
            .https_only(true)
            .build()
            .unwrap_or_default();
        Self {
            layout: RwLock::new(layout),
            database: RwLock::new(Arc::new(database)),
            settings: RwLock::new(settings),
            compat: RwLock::new(compat),
            http,
            downloads: Mutex::new(HashMap::new()),
            server: ServerManager::default(),
            textures: TextureManager::default(),
            picks: Mutex::new(HashMap::new()),
            notices: Mutex::new(Vec::new()),
            migration: tokio::sync::Mutex::new(()),
        }
    }

    pub fn layout(&self) -> StorageLayout {
        self.layout.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn db(&self) -> Arc<Database> {
        self.database.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn replace_storage(&self, layout: StorageLayout, database: Database) {
        *self.layout.write().unwrap_or_else(|p| p.into_inner()) = layout;
        *self.database.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(database);
    }

    pub fn settings(&self) -> AppSettings {
        self.settings.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    pub fn push_notice(&self, kind: &'static str, title: impl Into<String>, message: impl Into<String>, instance_id: Option<String>) -> Notice {
        let notice = Notice {
            id: uuid::Uuid::new_v4().simple().to_string(),
            kind,
            title: title.into(),
            message: message.into(),
            instance_id,
        };
        self.notices.lock().unwrap_or_else(|p| p.into_inner()).push(notice.clone());
        notice
    }

    pub fn register_pick(&self, paths: Vec<PathBuf>) -> String {
        let token = uuid::Uuid::new_v4().simple().to_string();
        let mut picks = self.picks.lock().unwrap_or_else(|p| p.into_inner());
        picks.retain(|_, pick| pick.created_at.elapsed() < std::time::Duration::from_secs(1800));
        picks.insert(token.clone(), PickedFiles { paths, created_at: std::time::Instant::now() });
        token
    }

    pub fn take_pick(&self, token: &str) -> Option<Vec<PathBuf>> {
        self.picks.lock().unwrap_or_else(|p| p.into_inner()).remove(token).map(|pick| pick.paths)
    }

    pub fn peek_pick(&self, token: &str) -> Option<Vec<PathBuf>> {
        self.picks.lock().unwrap_or_else(|p| p.into_inner()).get(token).map(|pick| pick.paths.clone())
    }
}
