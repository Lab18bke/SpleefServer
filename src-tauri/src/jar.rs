use crate::error::{AppError, AppResult, IoContext};
use regex::Regex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs::File;
use std::io::{BufReader, Cursor, Read, Seek};
use std::path::Path;
use std::sync::LazyLock;
use zip::ZipArchive;

const MAX_TEXT_ENTRY: u64 = 256 * 1024;
const MAX_NESTED_JAR: u64 = 160 * 1024 * 1024;
const CLASS_SAMPLE_LIMIT: usize = 600;

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Confidence {
    Unknown,
    Low,
    Medium,
    High,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct JarInspection {
    pub software_id: String,
    pub software_name: String,
    pub minecraft_version: Option<String>,
    pub version_confidence: Confidence,
    pub version_source: Option<String>,
    pub loader_version: Option<String>,
    pub main_class: Option<String>,
    pub class_file_major: Option<u16>,
    pub class_file_java: Option<u32>,
    pub declared_java: Option<u32>,
    pub notes: Vec<String>,
}

static VERSION_PATTERN: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(?:1\.\d{1,2}(?:\.\d{1,2})?|(?:2[5-9]|3\d)\.\d{1,2}(?:\.\d{1,2})?)(?:-(?:pre|rc|snapshot)-?\d+)?$|^\d{2}w\d{2}[a-z]$")
        .expect("valid regex")
});
static MANIFEST_MC: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\(MC:\s*([0-9][0-9A-Za-z.\-]*)\)").expect("valid regex"));
static EMBEDDED_VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?:^|[^0-9A-Za-z.])(1\.\d{1,2}(?:\.\d{1,2})?|(?:2[5-9]|3\d)\.\d{1,2}(?:\.\d{1,2})?)(?:-R\d|-SNAPSHOT|[^0-9.]|$)").expect("valid regex")
});
static FORGE_VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"forge[/:\-](1\.\d{1,2}(?:\.\d{1,2})?)-(\d+\.\d+\.\d+(?:\.\d+)?)").expect("valid regex")
});
static NEOFORGE_VERSION: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"neoforge[/:\-](\d{2}\.\d{1,2}\.\d+(?:\.\d+)?(?:-beta)?)").expect("valid regex")
});

pub fn is_plausible_version(text: &str) -> bool {
    VERSION_PATTERN.is_match(text)
}

struct Archive<R: Read + Seek> {
    zip: ZipArchive<R>,
    names: Vec<String>,
}

impl<R: Read + Seek> Archive<R> {
    fn open(reader: R) -> Option<Self> {
        let zip = ZipArchive::new(reader).ok()?;
        let names = zip.file_names().filter_map(|name| name.ok().map(|name| name.into_owned())).collect();
        Some(Self { zip, names })
    }

    fn has(&self, name: &str) -> bool {
        self.names.iter().any(|entry| entry == name)
    }

    fn has_prefix(&self, prefix: &str) -> bool {
        self.names.iter().any(|entry| entry.starts_with(prefix))
    }

    fn read_text(&mut self, name: &str) -> Option<String> {
        let mut entry = self.zip.by_name(name).ok()?;
        if entry.size() > MAX_TEXT_ENTRY {
            return None;
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes).ok()?;
        Some(String::from_utf8_lossy(&bytes).into_owned())
    }

    fn read_head(&mut self, name: &str, length: usize) -> Option<Vec<u8>> {
        let entry = self.zip.by_name(name).ok()?;
        let mut bytes = vec![0u8; length];
        let mut limited = entry.take(length as u64);
        limited.read_exact(&mut bytes).ok()?;
        Some(bytes)
    }

    fn read_all(&mut self, name: &str, limit: u64) -> Option<Vec<u8>> {
        let mut entry = self.zip.by_name(name).ok()?;
        if entry.size() > limit {
            return None;
        }
        let mut bytes = Vec::with_capacity(entry.size() as usize);
        entry.read_to_end(&mut bytes).ok()?;
        Some(bytes)
    }

    fn class_major(&mut self, name: &str) -> Option<u16> {
        let head = self.read_head(name, 8)?;
        if head[0..4] != [0xCA, 0xFE, 0xBA, 0xBE] {
            return None;
        }
        Some(u16::from_be_bytes([head[6], head[7]]))
    }

    fn sampled_class_major(&mut self, preferred: &[String]) -> Option<u16> {
        let mut highest: Option<u16> = None;
        for name in preferred {
            if let Some(major) = self.class_major(name) {
                highest = Some(highest.map_or(major, |current| current.max(major)));
            }
        }
        let candidates: Vec<String> = self
            .names
            .iter()
            .filter(|name| name.ends_with(".class") && !name.starts_with("META-INF/"))
            .take(CLASS_SAMPLE_LIMIT)
            .cloned()
            .collect();
        for name in candidates {
            if let Some(major) = self.class_major(&name) {
                highest = Some(highest.map_or(major, |current| current.max(major)));
            }
        }
        highest
    }
}

fn parse_manifest(text: &str) -> HashMap<String, String> {
    let mut attributes = HashMap::new();
    let mut current: Option<(String, String)> = None;
    for raw in text.lines() {
        if let Some(continuation) = raw.strip_prefix(' ') {
            if let Some((_, value)) = current.as_mut() {
                value.push_str(continuation);
            }
            continue;
        }
        if let Some((key, value)) = current.take() {
            attributes.entry(key).or_insert(value);
        }
        if raw.trim().is_empty() {
            continue;
        }
        if let Some((key, value)) = raw.split_once(':') {
            current = Some((key.trim().to_owned(), value.trim().to_owned()));
        }
    }
    if let Some((key, value)) = current {
        attributes.entry(key).or_insert(value);
    }
    attributes
}

fn parse_properties(text: &str) -> HashMap<String, String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#') && !line.starts_with('!'))
        .filter_map(|line| {
            let index = line.find(['=', ':'])?;
            Some((line[..index].trim().to_owned(), line[index + 1..].trim().to_owned()))
        })
        .collect()
}

struct VersionsListEntry {
    id: String,
    path: String,
}

fn parse_versions_list(text: &str) -> Vec<VersionsListEntry> {
    text.lines()
        .filter_map(|line| {
            let parts: Vec<&str> = line.split('\t').collect();
            if parts.len() >= 3 {
                Some(VersionsListEntry { id: parts[1].to_owned(), path: parts[2].to_owned() })
            } else {
                None
            }
        })
        .collect()
}

struct Finding {
    version: Option<(String, Confidence, String)>,
}

impl Finding {
    fn offer(&mut self, candidate: &str, confidence: Confidence, source: &str) {
        let cleaned = candidate.trim().trim_end_matches("-R0.1-SNAPSHOT").trim_end_matches("-SNAPSHOT");
        if !is_plausible_version(cleaned) {
            return;
        }
        let better = match &self.version {
            Some((_, existing, _)) => confidence > *existing,
            None => true,
        };
        if better {
            self.version = Some((cleaned.to_owned(), confidence, source.to_owned()));
        }
    }
}

const PAPERCLIP_FAMILY: [(&str, &str); 8] = [
    ("purpur", "Purpur"),
    ("folia", "Folia"),
    ("pufferfish", "Pufferfish"),
    ("leaves", "Leaves"),
    ("leaf", "Leaf"),
    ("gale", "Gale"),
    ("divinemc", "DivineMC"),
    ("paper", "Paper"),
];

fn software_from_prefix(id: &str) -> Option<(String, String)> {
    let lowered = id.to_lowercase();
    for (prefix, name) in PAPERCLIP_FAMILY {
        if lowered.starts_with(&format!("{prefix}-")) {
            return Some((prefix.to_owned(), name.to_owned()));
        }
    }
    for (prefix, id_value, name) in [
        ("spigot-", "spigot", "Spigot"),
        ("craftbukkit-", "bukkit", "CraftBukkit"),
        ("bukkit-", "bukkit", "Bukkit"),
    ] {
        if lowered.starts_with(prefix) {
            return Some((id_value.to_owned(), name.to_owned()));
        }
    }
    None
}

fn strip_software_prefix(id: &str) -> &str {
    match id.find('-') {
        Some(index) if !id[..index].chars().any(|c| c.is_ascii_digit()) => &id[index + 1..],
        _ => id,
    }
}

fn first_embedded_version(text: &str) -> Option<String> {
    EMBEDDED_VERSION
        .captures_iter(text)
        .filter_map(|captures| captures.get(1).map(|m| m.as_str().to_owned()))
        .find(|candidate| is_plausible_version(candidate))
}

pub fn neoforge_minecraft_version(loader: &str) -> Option<String> {
    let mut parts = loader.split('.');
    let major: u32 = parts.next()?.parse().ok()?;
    let minor: u32 = parts.next()?.parse().ok()?;
    if major >= 26 {
        Some(if minor == 0 { format!("{major}.1") } else { format!("{major}.{minor}") })
    } else if minor == 0 {
        Some(format!("1.{major}"))
    } else {
        Some(format!("1.{major}.{minor}"))
    }
}

pub fn inspect(path: &Path) -> AppResult<JarInspection> {
    let file = File::open(path).io_ctx("open", path)?;
    let mut archive = Archive::open(BufReader::new(file)).ok_or_else(|| {
        AppError::new(
            "invalid_jar",
            "This file is not a valid Java archive. Choose the server's .jar file.",
        )
    })?;

    let manifest = archive
        .read_text("META-INF/MANIFEST.MF")
        .map(|text| parse_manifest(&text))
        .unwrap_or_default();
    let main_class = manifest.get("Main-Class").cloned();
    let has_classes = archive.names.iter().any(|name| name.ends_with(".class"));
    if main_class.is_none() || !has_classes {
        return Err(AppError::new(
            "invalid_jar",
            "This JAR has no runnable main class, so it cannot be started as a Minecraft server.",
        ));
    }
    let main_class_value = main_class.clone().unwrap_or_default();
    let main_lower = main_class_value.to_lowercase();
    let manifest_text = manifest
        .iter()
        .map(|(key, value)| format!("{key}: {value}"))
        .collect::<Vec<_>>()
        .join("\n");
    let manifest_lower = manifest_text.to_lowercase();

    let version_json = archive
        .read_text("version.json")
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    let versions_list = archive
        .read_text("META-INF/versions.list")
        .map(|text| parse_versions_list(&text))
        .unwrap_or_default();
    let install_properties = archive
        .read_text("install.properties")
        .map(|text| parse_properties(&text))
        .unwrap_or_default();
    let patch_properties = archive
        .read_text("patch.properties")
        .map(|text| parse_properties(&text))
        .unwrap_or_default();
    let pom_entries: Vec<String> = archive
        .names
        .iter()
        .filter(|name| name.starts_with("META-INF/maven/") && name.ends_with("/pom.properties"))
        .cloned()
        .collect();
    let mut poms: Vec<(String, String, String)> = Vec::new();
    for entry in pom_entries {
        if let Some(text) = archive.read_text(&entry) {
            let properties = parse_properties(&text);
            if let (Some(group), Some(artifact), Some(version)) = (
                properties.get("groupId"),
                properties.get("artifactId"),
                properties.get("version"),
            ) {
                poms.push((group.clone(), artifact.clone(), version.clone()));
            }
        }
    }
    let list_texts: Vec<String> = {
        let names: Vec<String> = archive
            .names
            .iter()
            .filter(|name| {
                (name.starts_with("META-INF/") && name.ends_with(".list")) || name.as_str() == "bootstrap-shim.list"
            })
            .cloned()
            .collect();
        names.iter().filter_map(|name| archive.read_text(name)).collect()
    };
    let combined_lists = list_texts.join("\n").to_lowercase();

    let mut notes = Vec::new();
    let mut finding = Finding { version: None };
    let mut loader_version: Option<String> = None;
    let is_paperclip = main_lower.contains("paperclip");
    let is_neoforge = !is_paperclip
        && (archive.has_prefix("net/neoforged/neoforge/")
            || archive.has_prefix("net/neoforged/fml/")
            || main_lower.contains("neoforged")
            || combined_lists.contains("net/neoforged/neoforge/")
            || combined_lists.contains("net.neoforged:neoforge:"));
    let is_forge = !is_paperclip
        && (archive.has_prefix("net/minecraftforge/fml/")
            || archive.has_prefix("net/minecraftforge/common/")
            || archive.has_prefix("net/minecraftforge/bootstrap/")
            || archive.has_prefix("cpw/mods/fml/")
            || main_lower.contains("minecraftforge")
            || manifest_lower.contains("minecraftforge")
            || combined_lists.contains("net/minecraftforge/forge/")
            || combined_lists.contains("net.minecraftforge:forge:"));

    let (software_id, software_name): (String, String) = if install_properties.contains_key("fabric-loader-version")
        || main_lower.starts_with("net.fabricmc")
    {
        if let Some(game) = install_properties.get("game-version") {
            finding.offer(game, Confidence::High, "install.properties");
        }
        loader_version = install_properties.get("fabric-loader-version").cloned();
        ("fabric".into(), "Fabric".into())
    } else if main_lower.contains("quiltmc") || archive.has_prefix("org/quiltmc/") {
        if let Some(game) = install_properties.get("game-version") {
            finding.offer(game, Confidence::High, "install.properties");
        }
        loader_version = install_properties
            .iter()
            .find(|(key, _)| key.contains("loader-version"))
            .map(|(_, value)| value.clone());
        ("quilt".into(), "Quilt".into())
    } else if is_neoforge {
        let haystack = format!("{manifest_lower}\n{combined_lists}");
        if let Some(captures) = NEOFORGE_VERSION.captures(&haystack) {
            let loader = captures[1].to_owned();
            if let Some(minecraft) = neoforge_minecraft_version(&loader) {
                finding.offer(&minecraft, Confidence::Medium, "NeoForge version number");
            }
            loader_version = Some(loader);
        }
        ("neoforge".into(), "NeoForge".into())
    } else if is_forge {
        let haystack = format!("{manifest_lower}\n{combined_lists}");
        if let Some(captures) = FORGE_VERSION.captures(&haystack) {
            finding.offer(&captures[1], Confidence::High, "Forge version string");
            loader_version = Some(captures[2].to_owned());
        }
        ("forge".into(), "Forge".into())
    } else if is_paperclip {
        let mut family = None;
        for entry in &versions_list {
            let file_name = entry.path.rsplit('/').next().unwrap_or(&entry.path).trim_end_matches(".jar");
            if let Some(found) = software_from_prefix(&entry.id).or_else(|| software_from_prefix(file_name)) {
                let from_id = software_from_prefix(&entry.id).is_some();
                let version = if from_id { strip_software_prefix(&entry.id) } else { &entry.id };
                finding.offer(version, Confidence::High, "META-INF/versions.list");
                family = Some(found);
                break;
            }
        }
        if family.is_none() {
            for value in [manifest.get("Implementation-Title"), manifest.get("Specification-Title")]
                .into_iter()
                .flatten()
            {
                if let Some(found) = software_from_prefix(&format!("{value}-")) {
                    family = Some(found);
                    break;
                }
            }
        }
        if let Some(version) = patch_properties.get("version") {
            finding.offer(version, Confidence::High, "patch.properties");
        }
        family.unwrap_or_else(|| ("paper".into(), "Paper".into()))
    } else if archive.has_prefix("org/bukkit/craftbukkit/") || main_lower.starts_with("org.bukkit.craftbukkit") {
        let mut family: Option<(String, String)> = None;
        for (group, artifact, version) in &poms {
            let resolved = match (group.as_str(), artifact.as_str()) {
                ("com.destroystokyo.paper" | "io.papermc.paper", _) => Some(("paper", "Paper")),
                ("org.spigotmc", "spigot") => Some(("spigot", "Spigot")),
                ("org.bukkit", "craftbukkit") => Some(("bukkit", "CraftBukkit")),
                _ => None,
            };
            if let Some((id, name)) = resolved {
                finding.offer(version, Confidence::High, "embedded Maven metadata");
                if family.is_none() || id == "paper" || (id == "spigot" && family.as_ref().is_some_and(|(current, _)| current == "bukkit")) {
                    family = Some((id.into(), name.into()));
                }
            }
        }
        for entry in &versions_list {
            if let Some(found) = software_from_prefix(&entry.path).or_else(|| software_from_prefix(&entry.id)) {
                if let Some(version) = first_embedded_version(&entry.path) {
                    finding.offer(&version, Confidence::High, "META-INF/versions.list");
                }
                if family.is_none() {
                    family = Some(found);
                }
            }
        }
        family.unwrap_or_else(|| ("bukkit".into(), "CraftBukkit".into()))
    } else if main_lower.starts_with("net.minecraft.bundler")
        || main_lower == "net.minecraft.server.main"
        || main_lower == "net.minecraft.server.minecraftserver"
        || archive.has("net/minecraft/server/MinecraftServer.class")
    {
        for entry in &versions_list {
            finding.offer(&entry.id, Confidence::High, "META-INF/versions.list");
        }
        ("vanilla".into(), "Vanilla".into())
    } else {
        let title = manifest
            .get("Implementation-Title")
            .or_else(|| manifest.get("Specification-Title"))
            .cloned();
        match title {
            Some(title) if !title.trim().is_empty() => {
                notes.push("This server software is not specifically recognised. SpleefServer will treat it as a custom server.".into());
                (title.to_lowercase().replace(' ', "-"), title)
            }
            _ => {
                notes.push("This server software could not be identified. It will be treated as a custom server.".into());
                ("custom".into(), "Custom server".into())
            }
        }
    };

    let mut declared_java = None;
    if let Some(json) = &version_json {
        for key in ["id", "name"] {
            if let Some(value) = json.get(key).and_then(|value| value.as_str()) {
                finding.offer(value, Confidence::High, "version.json");
            }
        }
        declared_java = json
            .get("java_version")
            .and_then(|value| value.as_u64())
            .map(|value| value as u32);
    }
    if let Some(captures) = MANIFEST_MC.captures(&manifest_text) {
        finding.offer(&captures[1], Confidence::High, "JAR manifest");
    }
    for key in ["Minecraft-Version", "Implementation-Version", "Specification-Version"] {
        if let Some(value) = manifest.get(key) {
            if is_plausible_version(value) {
                finding.offer(value, Confidence::Medium, "JAR manifest");
            }
        }
    }
    if finding.version.is_none() {
        for entry in &versions_list {
            if let Some(version) = first_embedded_version(&entry.path) {
                finding.offer(&version, Confidence::Medium, "META-INF/versions.list");
            }
        }
    }
    if finding.version.is_none() {
        if let Some(version) = first_embedded_version(&combined_lists) {
            finding.offer(&version, Confidence::Low, "embedded library list");
        }
    }

    let main_class_entry = format!("{}.class", main_class_value.replace('.', "/"));
    let mut class_major = archive.sampled_class_major(&[main_class_entry]);
    let nested_jar = archive
        .names
        .iter()
        .find(|name| name.starts_with("META-INF/versions/") && name.ends_with(".jar"))
        .cloned();
    if let Some(nested_name) = nested_jar {
        if let Some(bytes) = archive.read_all(&nested_name, MAX_NESTED_JAR) {
            if let Some(mut nested) = Archive::open(Cursor::new(bytes)) {
                let nested_main = nested
                    .read_text("META-INF/MANIFEST.MF")
                    .map(|text| parse_manifest(&text))
                    .and_then(|attributes| attributes.get("Main-Class").cloned())
                    .map(|class| format!("{}.class", class.replace('.', "/")));
                let preferred: Vec<String> = nested_main
                    .into_iter()
                    .chain(["net/minecraft/server/Main.class".to_owned()])
                    .collect();
                if let Some(major) = nested.sampled_class_major(&preferred) {
                    class_major = Some(class_major.map_or(major, |current| current.max(major)));
                }
                if finding.version.is_none() {
                    if let Some(value) = nested
                        .read_text("version.json")
                        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
                        .and_then(|json| json.get("id").and_then(|id| id.as_str()).map(str::to_owned))
                    {
                        finding.offer(&value, Confidence::High, "embedded version.json");
                    }
                }
            }
        }
    }
    let class_file_java = class_major.filter(|major| *major >= 45).map(|major| major as u32 - 44);

    let (minecraft_version, version_confidence, version_source) = match finding.version {
        Some((version, confidence, source)) => (Some(version), confidence, Some(source)),
        None => {
            notes.push("The Minecraft version could not be determined from this JAR's metadata.".into());
            (None, Confidence::Unknown, None)
        }
    };
    if main_lower.contains("paperclip") {
        notes.push("On its first start this server downloads and patches the matching Mojang server files, which needs an internet connection.".into());
    }

    Ok(JarInspection {
        software_id,
        software_name,
        minecraft_version,
        version_confidence,
        version_source,
        loader_version,
        main_class,
        class_file_major: class_major,
        class_file_java,
        declared_java,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn recognises_versions() {
        for valid in ["1.8.9", "1.20.4", "1.21", "26.1", "26.1.2", "24w14a", "1.21-pre1", "26.1-snapshot-3", "1.20.5-rc1"] {
            assert!(is_plausible_version(valid), "{valid}");
        }
        for invalid in ["git-Paper-1618", "R0.1", "47.2.0", "2.0", "1.20.4.5.6"] {
            assert!(!is_plausible_version(invalid), "{invalid}");
        }
    }

    #[test]
    fn parses_manifest_continuations() {
        let manifest = parse_manifest("Manifest-Version: 1.0\r\nImplementation-Version: git-Spigot-79a30d7-acbc348 (MC: 1.1\r\n 2.2)\r\nMain-Class: org.bukkit.craftbukkit.Main\r\n");
        assert_eq!(manifest.get("Main-Class").unwrap(), "org.bukkit.craftbukkit.Main");
        let captures = MANIFEST_MC.captures(manifest.get("Implementation-Version").unwrap()).unwrap();
        assert_eq!(&captures[1], "1.12.2");
    }

    #[test]
    fn maps_neoforge_versions() {
        assert_eq!(neoforge_minecraft_version("21.1.73").as_deref(), Some("1.21.1"));
        assert_eq!(neoforge_minecraft_version("20.4.237").as_deref(), Some("1.20.4"));
        assert_eq!(neoforge_minecraft_version("21.0.10-beta").as_deref(), Some("1.21"));
    }

    #[test]
    fn strips_prefixes() {
        assert_eq!(strip_software_prefix("paper-1.21.1"), "1.21.1");
        assert_eq!(strip_software_prefix("1.21.1"), "1.21.1");
        assert_eq!(software_from_prefix("purpur-1.21.1").unwrap().0, "purpur");
        assert_eq!(first_embedded_version("spigot-1.20.4-R0.1-SNAPSHOT.jar").as_deref(), Some("1.20.4"));
    }
}

