use crate::error::AppResult;
use crate::paths::{write_atomic, StorageLayout};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    Panorama,
    Deepslate,
    Classic,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub struct AppSettings {
    pub theme: Theme,
    pub default_min_ram_mb: u32,
    pub default_max_ram_mb: u32,
    pub console_timestamps: bool,
    pub confirm_stop: bool,
    pub confirm_file_delete: bool,
    pub ui_sounds: bool,
    pub panorama_motion: bool,
    pub texture_source: Option<String>,
}

impl Default for AppSettings {
    fn default() -> Self {
        Self {
            theme: Theme::Panorama,
            default_min_ram_mb: 1024,
            default_max_ram_mb: 4096,
            console_timestamps: true,
            confirm_stop: true,
            confirm_file_delete: true,
            ui_sounds: true,
            panorama_motion: true,
            texture_source: None,
        }
    }
}

impl AppSettings {
    pub fn load(layout: &StorageLayout) -> Self {
        let path = layout.config().join("settings.json");
        std::fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<AppSettings>(&bytes).ok())
            .map(AppSettings::sanitized)
            .unwrap_or_default()
    }

    pub fn save(&self, layout: &StorageLayout) -> AppResult<()> {
        let path = layout.config().join("settings.json");
        write_atomic(&path, &serde_json::to_vec_pretty(self)?)
    }

    pub fn sanitized(mut self) -> Self {
        self.default_max_ram_mb = self.default_max_ram_mb.clamp(512, 262_144);
        self.default_min_ram_mb = self.default_min_ram_mb.clamp(256, self.default_max_ram_mb);
        self
    }
}
