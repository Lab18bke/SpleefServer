use crate::error::{AppError, AppResult, IoContext};
use crate::font::{build_font, parse_providers, BitmapProvider};
use crate::paths::{write_atomic, StorageLayout};
use crate::state::AppState;
use serde::{Deserialize, Serialize};
use sha1::{Digest, Sha1};
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

pub const CHANGED_EVENT: &str = "textures://changed";
pub const PROGRESS_EVENT: &str = "textures://progress";
const MANIFEST_FILE: &str = "manifest.json";
const LAYOUT_VERSION: u32 = 2;
const VERSION_MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const RESOURCES_URL: &str = "https://resources.download.minecraft.net";
const GRASS_TINT: [u8; 3] = [0x91, 0xBD, 0x59];
const FOLIAGE_TINT: [u8; 3] = [0x77, 0xAB, 0x2F];

const WIDGETS: &[&str] = &[
    "button", "button_highlighted", "button_disabled", "text_field", "text_field_highlighted", "tab", "tab_selected",
    "tab_highlighted", "tab_selected_highlighted", "checkbox", "checkbox_selected", "checkbox_highlighted",
    "checkbox_selected_highlighted", "slider", "slider_highlighted", "slider_handle", "slider_handle_highlighted", "scroller",
    "scroller_background", "cross_button", "cross_button_highlighted", "page_forward", "page_forward_highlighted",
    "page_backward", "page_backward_highlighted",
];
const SERVER_LIST: &[&str] = &[
    "ping_1", "ping_2", "ping_3", "ping_4", "ping_5", "pinging_1", "pinging_2", "pinging_3", "pinging_4", "pinging_5",
    "unreachable", "incompatible", "join", "join_highlighted", "move_up", "move_up_highlighted", "move_down",
    "move_down_highlighted",
];
const ICONS: &[&str] = &["ping_unknown", "info", "checkmark", "link", "search", "language", "news"];
const GUI_FILES: &[&str] = &[
    "demo_background", "menu_background", "menu_list_background", "header_separator", "footer_separator",
    "tab_header_background", "inworld_menu_list_background", "inworld_menu_background",
];
const OTHER_SPRITES: &[&str] = &[
    "toast/advancement", "toast/system", "toast/recipe", "popup/background", "world_list/error", "world_list/warning",
    "world_list/error_highlighted", "world_list/warning_highlighted", "hud/experience_bar_background",
    "hud/experience_bar_progress", "hud/heart/full", "hud/heart/container", "container/slot", "container/slot_highlight_back",
    "container/slot_highlight_front", "statistics/block_mined", "statistics/item_used", "icon/draft_report", "spectator/scroll_left",
];
const BLOCKS: &[&str] = &[
    "grass_block_top", "grass_block_side", "dirt", "stone", "cobblestone", "mossy_cobblestone", "deepslate", "deepslate_top",
    "cobbled_deepslate", "polished_deepslate", "deepslate_tiles", "deepslate_bricks", "chiseled_deepslate", "obsidian",
    "crying_obsidian", "netherrack", "blackstone", "blackstone_top", "polished_blackstone_bricks", "snow", "redstone_lamp",
    "redstone_lamp_on", "command_block_front", "command_block_side", "command_block_back", "purpur_block", "purpur_pillar",
    "oak_planks", "spruce_planks", "birch_planks", "cherry_planks", "anvil", "anvil_top", "crafting_table_front",
    "crafting_table_side", "crafting_table_top", "tnt_side", "tnt_top", "tnt_bottom", "bookshelf", "oak_log", "oak_log_top",
    "azalea_leaves", "flowering_azalea_leaves", "oak_leaves", "loom_front", "loom_side", "loom_top", "smithing_table_front",
    "smithing_table_side", "smithing_table_top", "white_wool", "pink_wool", "lime_wool", "orange_wool", "barrel_side",
    "barrel_top", "iron_block", "gold_block", "diamond_block", "emerald_block", "copper_block", "bedrock", "glass",
    "sculk", "ancient_debris_side", "ancient_debris_top", "end_stone", "furnace_front", "furnace_side", "furnace_top",
    "furnace_front_on", "lectern_front", "lectern_sides", "lectern_top", "note_block", "jukebox_side", "jukebox_top",
    "dispenser_front", "observer_front", "observer_side", "observer_top", "packed_ice", "blue_ice", "powder_snow",
    "honeycomb_block", "slime_block", "target_side", "target_top", "beacon", "respawn_anchor_side0", "respawn_anchor_top_off",
];
const ITEMS: &[&str] = &[
    "diamond_shovel", "iron_shovel", "snowball", "paper", "book", "writable_book", "written_book", "enchanted_book",
    "knowledge_book", "bundle", "map", "filled_map", "painting", "name_tag", "compass_00", "clock_00", "redstone", "bucket",
    "water_bucket", "lava_bucket", "ender_pearl", "ender_eye", "nether_star", "emerald", "diamond", "iron_ingot", "gold_ingot",
    "iron_pickaxe", "diamond_pickaxe", "barrier", "structure_void", "chest_minecart", "command_block_minecart", "clay_ball",
    "flint_and_steel", "spyglass", "recovery_compass_00", "totem_of_undying", "experience_bottle", "firework_rocket",
    "glow_ink_sac", "music_disc_cat", "music_disc_pigstep", "heart_of_the_sea", "amethyst_shard", "echo_shard", "trial_key",
];
const SOUND_OBJECTS: &[(&str, &str)] = &[
    ("minecraft/sounds/random/click.ogg", "sounds/click.ogg"),
    ("minecraft/sounds/ui/toast/in.ogg", "sounds/toast_in.ogg"),
    ("minecraft/sounds/ui/toast/out.ogg", "sounds/toast_out.ogg"),
    ("minecraft/sounds/random/orb.ogg", "sounds/orb.ogg"),
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct TextureStatus {
    pub layout: u32,
    pub ready: bool,
    pub version: Option<String>,
    pub origin: Option<String>,
    pub has_panorama: bool,
    pub has_font: bool,
    pub has_sounds: bool,
    pub file_count: usize,
    pub revision: i64,
    pub busy: bool,
    pub message: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct LocalVersion {
    pub id: String,
    pub kind: String,
    pub release_time: String,
    #[serde(skip)]
    pub jar: PathBuf,
    #[serde(skip)]
    pub asset_index: Option<String>,
}

#[derive(Default)]
pub struct TextureManager {
    status: Mutex<TextureStatus>,
}

impl TextureManager {
    pub fn status(&self) -> TextureStatus {
        self.status.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn set(&self, status: TextureStatus) {
        *self.status.lock().unwrap_or_else(|p| p.into_inner()) = status;
    }

    fn set_busy(&self, busy: bool) -> bool {
        let mut status = self.status.lock().unwrap_or_else(|p| p.into_inner());
        if busy && status.busy {
            return false;
        }
        status.busy = busy;
        true
    }

    pub fn load_cached(&self, layout: &StorageLayout) {
        let manifest = layout.assets().join(MANIFEST_FILE);
        if let Some(status) = std::fs::read(&manifest)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<TextureStatus>(&bytes).ok())
            .filter(|status| status.ready && status.layout == LAYOUT_VERSION && layout.assets().join("textures/gui/sprites/widget/button.png").is_file())
        {
            self.set(TextureStatus { busy: false, ..status });
        }
    }
}

fn minecraft_dir() -> Option<PathBuf> {
    std::env::var_os("APPDATA").map(|app_data| PathBuf::from(app_data).join(".minecraft"))
}

fn jar_has_sprites(jar: &Path) -> bool {
    std::fs::File::open(jar)
        .ok()
        .and_then(|file| zip::ZipArchive::new(std::io::BufReader::new(file)).ok())
        .is_some_and(|mut archive| archive.by_name("assets/minecraft/textures/gui/sprites/widget/button.png").is_ok())
}

pub fn local_versions() -> Vec<LocalVersion> {
    let Some(root) = minecraft_dir() else { return Vec::new() };
    let Ok(entries) = std::fs::read_dir(root.join("versions")) else { return Vec::new() };
    let mut versions: Vec<LocalVersion> = entries
        .flatten()
        .filter_map(|entry| {
            let id = entry.file_name().to_string_lossy().into_owned();
            let jar = entry.path().join(format!("{id}.jar"));
            let json_path = entry.path().join(format!("{id}.json"));
            let json: serde_json::Value = serde_json::from_slice(&std::fs::read(&json_path).ok()?).ok()?;
            if json.get("inheritsFrom").is_some() || !jar.is_file() {
                return None;
            }
            let kind = json.get("type")?.as_str()?.to_owned();
            if kind != "release" && kind != "snapshot" {
                return None;
            }
            if std::fs::metadata(&jar).ok()?.len() < 5 * 1024 * 1024 || !jar_has_sprites(&jar) {
                return None;
            }
            Some(LocalVersion {
                id,
                release_time: json.get("releaseTime").and_then(|v| v.as_str()).unwrap_or_default().to_owned(),
                asset_index: json.get("assetIndex").and_then(|a| a.get("id")).and_then(|v| v.as_str()).map(str::to_owned),
                kind,
                jar,
            })
        })
        .collect();
    versions.sort_by(|a, b| (b.kind == "release", &b.release_time).cmp(&(a.kind == "release", &a.release_time)));
    versions
}

fn sha1_hex(bytes: &[u8]) -> String {
    hex::encode(Sha1::digest(bytes))
}

fn object_keys() -> Vec<(String, String)> {
    let mut keys: Vec<(String, String)> = (0..6)
        .map(|index| {
            (
                format!("minecraft/textures/gui/title/background/panorama_{index}.png"),
                format!("panorama/panorama_{index}.png"),
            )
        })
        .collect();
    keys.extend(SOUND_OBJECTS.iter().map(|(key, out)| ((*key).to_owned(), (*out).to_owned())));
    keys
}

fn local_objects(asset_index: Option<&str>) -> HashMap<String, Vec<u8>> {
    let mut found = HashMap::new();
    let (Some(root), Some(index_id)) = (minecraft_dir(), asset_index) else { return found };
    let Ok(bytes) = std::fs::read(root.join("assets").join("indexes").join(format!("{index_id}.json"))) else {
        return found;
    };
    let Ok(index) = serde_json::from_slice::<serde_json::Value>(&bytes) else { return found };
    for (key, output) in object_keys() {
        let Some(hash) = index.pointer(&format!("/objects/{}/hash", key.replace('/', "~1"))).and_then(|v| v.as_str()) else {
            continue;
        };
        if hash.len() != 40 {
            continue;
        }
        let path = root.join("assets").join("objects").join(&hash[..2]).join(hash);
        if let Ok(data) = std::fs::read(path) {
            if sha1_hex(&data) == hash {
                found.insert(output, data);
            }
        }
    }
    found
}

fn tint(image: &mut image::RgbaImage, color: [u8; 3]) {
    for pixel in image.pixels_mut() {
        for channel in 0..3 {
            pixel[channel] = ((pixel[channel] as u16 * color[channel] as u16) / 255) as u8;
        }
    }
}

fn is_placeholder_png(bytes: &[u8]) -> bool {
    image::load_from_memory(bytes).map(|image| image.width() <= 2).unwrap_or(true)
}

fn extract(jar: &Path, mut objects: HashMap<String, Vec<u8>>, output: &Path) -> AppResult<(usize, bool, bool, bool)> {
    let file = std::fs::File::open(jar).io_ctx("open", jar)?;
    let mut archive = zip::ZipArchive::new(std::io::BufReader::new(file))
        .map_err(|error| AppError::new("invalid_client", "The Minecraft client JAR could not be read.").with_detail(error))?;
    let textures = output.join("textures");
    let mut written = 0usize;
    let mut wanted: Vec<(String, String)> = Vec::new();
    for name in WIDGETS {
        wanted.push((format!("gui/sprites/widget/{name}.png"), format!("gui/sprites/widget/{name}.png")));
    }
    for name in SERVER_LIST {
        wanted.push((format!("gui/sprites/server_list/{name}.png"), format!("gui/sprites/server_list/{name}.png")));
    }
    for name in ICONS {
        wanted.push((format!("gui/sprites/icon/{name}.png"), format!("gui/sprites/icon/{name}.png")));
    }
    for name in OTHER_SPRITES {
        wanted.push((format!("gui/sprites/{name}.png"), format!("gui/sprites/{name}.png")));
    }
    for name in GUI_FILES {
        wanted.push((format!("gui/{name}.png"), format!("gui/{name}.png")));
    }
    for name in BLOCKS {
        wanted.push((format!("block/{name}.png"), format!("block/{name}.png")));
    }
    for name in ITEMS {
        wanted.push((format!("item/{name}.png"), format!("item/{name}.png")));
    }
    for (source, destination) in wanted {
        let Ok(mut entry) = archive.by_name(&format!("assets/minecraft/textures/{source}")) else { continue };
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        if entry.read_to_end(&mut bytes).is_err() {
            continue;
        }
        drop(entry);
        let tint_color = match destination.as_str() {
            "block/grass_block_top.png" => Some(GRASS_TINT),
            "block/oak_leaves.png" => Some(FOLIAGE_TINT),
            _ => None,
        };
        if let Some(color) = tint_color {
            if let Ok(decoded) = image::load_from_memory(&bytes) {
                let mut rgba = decoded.to_rgba8();
                tint(&mut rgba, color);
                let mut encoded = std::io::Cursor::new(Vec::new());
                if rgba.write_to(&mut encoded, image::ImageFormat::Png).is_ok() {
                    bytes = encoded.into_inner();
                }
            }
        }
        let path = textures.join(&destination);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).io_ctx("create", parent)?;
        }
        std::fs::write(&path, &bytes).io_ctx("write", &path)?;
        written += 1;
    }

    for index in 0..6 {
        let key = format!("panorama/panorama_{index}.png");
        let usable = objects.get(&key).is_some_and(|bytes| !is_placeholder_png(bytes));
        if !usable {
            objects.remove(&key);
            if let Ok(mut entry) = archive.by_name(&format!("assets/minecraft/textures/gui/title/background/panorama_{index}.png")) {
                let mut bytes = Vec::new();
                if entry.read_to_end(&mut bytes).is_ok() && !is_placeholder_png(&bytes) {
                    objects.insert(key, bytes);
                }
            }
        }
    }
    let has_panorama = (0..6).all(|index| objects.contains_key(&format!("panorama/panorama_{index}.png")));
    let has_sounds = objects.contains_key("sounds/click.ogg");
    for (relative, bytes) in &objects {
        if relative.starts_with("panorama/") && !has_panorama {
            continue;
        }
        let path = output.join(relative);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).io_ctx("create", parent)?;
        }
        std::fs::write(&path, bytes).io_ctx("write", &path)?;
        written += 1;
    }

    let font_json = ["assets/minecraft/font/include/default.json", "assets/minecraft/font/default.json"]
        .iter()
        .find_map(|name| {
            let mut entry = archive.by_name(name).ok()?;
            let mut text = String::new();
            entry.read_to_string(&mut text).ok()?;
            Some(text)
        });
    let mut has_font = false;
    if let Some(json) = font_json {
        let mut providers = Vec::new();
        for (file, ascent, height, rows) in parse_providers(&json) {
            if !file.ends_with("font/ascii.png") {
                continue;
            }
            let Ok(mut entry) = archive.by_name("assets/minecraft/textures/font/ascii.png") else { continue };
            let mut bytes = Vec::new();
            if entry.read_to_end(&mut bytes).is_err() {
                continue;
            }
            if let Ok(decoded) = image::load_from_memory(&bytes) {
                providers.push(BitmapProvider { image: decoded.to_rgba8(), rows, ascent, height });
            }
        }
        if let Some(font) = build_font(&providers) {
            let path = output.join("font").join("minecraft.ttf");
            std::fs::create_dir_all(path.parent().unwrap_or(output)).io_ctx("create", output)?;
            std::fs::write(&path, font).io_ctx("write", &path)?;
            has_font = true;
            written += 1;
        }
    }
    Ok((written, has_panorama, has_font, has_sounds))
}

fn install_extracted(
    layout: &StorageLayout,
    jar: &Path,
    objects: HashMap<String, Vec<u8>>,
    version: &str,
    origin: &str,
) -> AppResult<TextureStatus> {
    let staging = layout.root.join(format!("assets.staging-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&staging).io_ctx("create", &staging)?;
    let result = extract(jar, objects, &staging);
    let (count, has_panorama, has_font, has_sounds) = match result {
        Ok(summary) => summary,
        Err(error) => {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(error);
        }
    };
    if !staging.join("textures/gui/sprites/widget/button.png").is_file() {
        let _ = std::fs::remove_dir_all(&staging);
        return Err(AppError::new(
            "textures_incomplete",
            "This Minecraft version doesn't include the interface textures SpleefServer needs (Minecraft 1.20.2 or newer is required).",
        ));
    }
    let status = TextureStatus {
        layout: LAYOUT_VERSION,
        ready: true,
        version: Some(version.to_owned()),
        origin: Some(origin.to_owned()),
        has_panorama,
        has_font,
        has_sounds,
        file_count: count,
        revision: spleef_supervisor_protocol::now_ms(),
        busy: false,
        message: None,
    };
    write_atomic(&staging.join(MANIFEST_FILE), &serde_json::to_vec_pretty(&status)?)?;
    let target = layout.assets();
    if target.exists() {
        std::fs::remove_dir_all(&target).io_ctx("replace", &target)?;
    }
    std::fs::rename(&staging, &target).io_ctx("install", &target)?;
    Ok(status)
}

pub async fn import_local(app: &AppHandle, preferred: Option<String>) -> AppResult<TextureStatus> {
    let state = app.state::<AppState>();
    if !state.textures.set_busy(true) {
        return Err(AppError::new("textures_busy", "Textures are already being loaded."));
    }
    let layout = state.layout();
    let outcome = tokio::task::spawn_blocking(move || {
        let versions = local_versions();
        let chosen = preferred
            .as_ref()
            .and_then(|id| versions.iter().find(|version| &version.id == id))
            .or_else(|| versions.first())
            .cloned()
            .ok_or_else(|| {
                AppError::new(
                    "minecraft_not_found",
                    "No Minecraft Java installation (1.20.2 or newer) was found in %APPDATA%\\.minecraft.",
                )
            })?;
        let objects = local_objects(chosen.asset_index.as_deref());
        install_extracted(&layout, &chosen.jar, objects, &chosen.id, "local")
    })
    .await;
    finish(app, outcome.map_err(AppError::from).and_then(|result| result))
}

fn finish(app: &AppHandle, outcome: AppResult<TextureStatus>) -> AppResult<TextureStatus> {
    let state = app.state::<AppState>();
    match &outcome {
        Ok(status) => state.textures.set(status.clone()),
        Err(_) => {
            state.textures.set_busy(false);
        }
    }
    let _ = app.emit(CHANGED_EVENT, state.textures.status());
    outcome
}

#[derive(Serialize, Clone)]
#[serde(rename_all = "camelCase")]
struct DownloadProgress {
    stage: String,
    downloaded_bytes: u64,
    total_bytes: u64,
}

async fn fetch_verified(http: &reqwest::Client, url: &str, sha1: &str) -> AppResult<Vec<u8>> {
    if !url.starts_with("https://") {
        return Err(AppError::new("insecure_download", "Refused a non-HTTPS download link."));
    }
    let bytes = http.get(url).send().await?.error_for_status()?.bytes().await?.to_vec();
    if sha1_hex(&bytes) != sha1.to_lowercase() {
        return Err(AppError::new("corrupt_download", "A downloaded Minecraft file failed its SHA-1 integrity check."));
    }
    Ok(bytes)
}

pub async fn download_official(app: &AppHandle) -> AppResult<TextureStatus> {
    let state = app.state::<AppState>();
    if !state.textures.set_busy(true) {
        return Err(AppError::new("textures_busy", "Textures are already being loaded."));
    }
    let result = download_official_inner(app).await;
    finish(app, result)
}

async fn download_official_inner(app: &AppHandle) -> AppResult<TextureStatus> {
    let state = app.state::<AppState>();
    let http = state.http.clone();
    let layout = state.layout();
    let emit = |stage: &str, downloaded: u64, total: u64| {
        let _ = app.emit(
            PROGRESS_EVENT,
            DownloadProgress { stage: stage.to_owned(), downloaded_bytes: downloaded, total_bytes: total },
        );
    };
    emit("manifest", 0, 0);
    let manifest: serde_json::Value = http.get(VERSION_MANIFEST_URL).send().await?.error_for_status()?.json().await?;
    let latest = manifest
        .pointer("/latest/release")
        .and_then(|v| v.as_str())
        .ok_or_else(|| AppError::new("invalid_manifest", "Mojang's version list could not be read."))?
        .to_owned();
    let entry = manifest
        .get("versions")
        .and_then(|v| v.as_array())
        .and_then(|versions| versions.iter().find(|v| v.get("id").and_then(|id| id.as_str()) == Some(latest.as_str())))
        .ok_or_else(|| AppError::new("invalid_manifest", "Mojang's version list is missing the latest release."))?;
    let version_url = entry.get("url").and_then(|v| v.as_str()).unwrap_or_default();
    let version_sha = entry.get("sha1").and_then(|v| v.as_str()).unwrap_or_default();
    let version_json: serde_json::Value = serde_json::from_slice(&fetch_verified(&http, version_url, version_sha).await?)?;
    let client_url = version_json.pointer("/downloads/client/url").and_then(|v| v.as_str()).unwrap_or_default().to_owned();
    let client_sha = version_json.pointer("/downloads/client/sha1").and_then(|v| v.as_str()).unwrap_or_default().to_owned();
    let client_size = version_json.pointer("/downloads/client/size").and_then(|v| v.as_u64()).unwrap_or(0);
    let index_url = version_json.pointer("/assetIndex/url").and_then(|v| v.as_str()).unwrap_or_default().to_owned();
    let index_sha = version_json.pointer("/assetIndex/sha1").and_then(|v| v.as_str()).unwrap_or_default().to_owned();

    if !client_url.starts_with("https://") {
        return Err(AppError::new("insecure_download", "Refused a non-HTTPS download link."));
    }
    std::fs::create_dir_all(layout.downloads()).io_ctx("create", &layout.downloads())?;
    let jar_path = layout.downloads().join(format!("minecraft-client-{}.jar", uuid::Uuid::new_v4().simple()));
    {
        use futures_util::StreamExt;
        let response = http.get(&client_url).send().await?.error_for_status()?;
        let mut stream = response.bytes_stream();
        let mut hasher = Sha1::new();
        let mut file = std::fs::File::create(&jar_path).io_ctx("create", &jar_path)?;
        let mut downloaded = 0u64;
        let mut last = std::time::Instant::now();
        while let Some(chunk) = stream.next().await {
            let chunk = match chunk {
                Ok(chunk) => chunk,
                Err(error) => {
                    drop(file);
                    let _ = std::fs::remove_file(&jar_path);
                    return Err(AppError::from(error));
                }
            };
            std::io::Write::write_all(&mut file, &chunk).io_ctx("write", &jar_path)?;
            hasher.update(&chunk);
            downloaded += chunk.len() as u64;
            if last.elapsed().as_millis() > 150 {
                last = std::time::Instant::now();
                emit("client", downloaded, client_size);
            }
        }
        drop(file);
        if hex::encode(hasher.finalize()) != client_sha.to_lowercase() {
            let _ = std::fs::remove_file(&jar_path);
            return Err(AppError::new("corrupt_download", "The Minecraft client download failed its SHA-1 integrity check."));
        }
    }

    emit("assets", 0, 0);
    let mut objects = HashMap::new();
    if let Ok(index_bytes) = fetch_verified(&http, &index_url, &index_sha).await {
        if let Ok(index) = serde_json::from_slice::<serde_json::Value>(&index_bytes) {
            for (key, output) in object_keys() {
                let Some(hash) = index.pointer(&format!("/objects/{}/hash", key.replace('/', "~1"))).and_then(|v| v.as_str()) else {
                    continue;
                };
                if hash.len() != 40 {
                    continue;
                }
                let url = format!("{RESOURCES_URL}/{}/{hash}", &hash[..2]);
                if let Ok(bytes) = fetch_verified(&http, &url, hash).await {
                    objects.insert(output, bytes);
                }
            }
        }
    }

    emit("extracting", 0, 0);
    let jar_for_task = jar_path.clone();
    let result = tokio::task::spawn_blocking(move || install_extracted(&layout, &jar_for_task, objects, &latest, "mojang")).await;
    let _ = std::fs::remove_file(&jar_path);
    result?
}

pub fn content_type(path: &str) -> &'static str {
    match path.rsplit('.').next().unwrap_or_default() {
        "png" => "image/png",
        "ogg" => "audio/ogg",
        "ttf" => "font/ttf",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

pub fn resolve_asset(layout: &StorageLayout, request_path: &str) -> Option<PathBuf> {
    let trimmed = request_path.trim_start_matches('/');
    let clean = trimmed.split(['?', '#']).next()?;
    if clean.is_empty() || clean.split('/').any(|part| part.is_empty() || part == ".." || part == "." || part.contains(['\\', ':'])) {
        return None;
    }
    let path = layout.assets().join(clean.replace('/', "\\"));
    path.is_file().then_some(path)
}
