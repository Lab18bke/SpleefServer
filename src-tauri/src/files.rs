use crate::error::{display_path, AppError, AppResult, IoContext};
use crate::models::INSTANCE_METADATA_FILE;
use serde::Serialize;
use std::io::Read;
use std::path::{Component, Path, PathBuf};
use std::time::UNIX_EPOCH;

pub const MAX_EDITABLE_BYTES: u64 = 5 * 1024 * 1024;
const PROTECTED_FILES: [&str; 2] = ["server.jar", INSTANCE_METADATA_FILE];
const RESERVED_NAMES: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8", "com9", "lpt1", "lpt2",
    "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];
const TEXT_EXTENSIONS: [&str; 34] = [
    "properties", "txt", "yml", "yaml", "json", "json5", "jsonc", "toml", "conf", "cfg", "ini", "log", "md", "csv", "xml",
    "sh", "bat", "cmd", "ps1", "mcmeta", "lang", "snbt", "js", "ts", "html", "css", "list", "env", "secret", "mcfunction",
    "gitignore", "hocon", "lock", "sk",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FileEntry {
    pub name: String,
    pub path: String,
    pub kind: &'static str,
    pub size: u64,
    pub modified_ms: Option<i64>,
    pub is_world: bool,
    pub editable: bool,
    pub protected: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DirectoryListing {
    pub path: String,
    pub entries: Vec<FileEntry>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TextDocument {
    pub path: String,
    pub content: String,
    pub line_ending: &'static str,
    pub modified_ms: Option<i64>,
    pub size: u64,
}

pub struct InstanceFs {
    root: PathBuf,
}

fn modified_ms(metadata: &std::fs::Metadata) -> Option<i64> {
    metadata
        .modified()
        .ok()
        .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as i64)
}

pub fn validate_name(name: &str) -> AppResult<()> {
    let trimmed = name.trim();
    let invalid = trimmed.is_empty()
        || trimmed != name
        || name == "."
        || name == ".."
        || name.ends_with('.')
        || name.len() > 200
        || name.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'));
    let stem = name.split('.').next().unwrap_or_default().to_lowercase();
    if invalid || RESERVED_NAMES.contains(&stem.as_str()) {
        return Err(AppError::new(
            "invalid_name",
            format!("\"{name}\" is not a valid file name on Windows. Avoid the characters < > : \" / \\ | ? * and reserved names like CON."),
        ));
    }
    Ok(())
}

pub fn is_text_name(name: &str) -> bool {
    let lowered = name.to_lowercase();
    if matches!(lowered.as_str(), "eula" | "readme" | "license" | "ops" | "whitelist" | ".gitignore") {
        return true;
    }
    match lowered.rsplit_once('.') {
        Some((_, extension)) => TEXT_EXTENSIONS.contains(&extension),
        None => false,
    }
}

impl InstanceFs {
    pub fn new(root: &Path) -> AppResult<Self> {
        let root = std::fs::canonicalize(root).map_err(|error| {
            AppError::new("instance_missing", "This instance's folder is missing.").with_detail(error)
        })?;
        Ok(Self { root })
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    fn parse_relative(relative: &str) -> AppResult<Vec<String>> {
        let normalized = relative.replace('\\', "/");
        if normalized.starts_with('/') || normalized.contains(':') {
            return Err(unsafe_path());
        }
        let mut parts = Vec::new();
        for component in Path::new(&normalized).components() {
            match component {
                Component::Normal(part) => {
                    let text = part.to_str().ok_or_else(unsafe_path)?;
                    validate_name(text).map_err(|_| unsafe_path())?;
                    parts.push(text.to_owned());
                }
                Component::CurDir => {}
                _ => return Err(unsafe_path()),
            }
        }
        Ok(parts)
    }

    fn ensure_inside(&self, path: &Path) -> AppResult<()> {
        if path == self.root || path.starts_with(&self.root) {
            Ok(())
        } else {
            Err(unsafe_path())
        }
    }

    pub fn resolve_existing(&self, relative: &str) -> AppResult<PathBuf> {
        let parts = Self::parse_relative(relative)?;
        let joined = parts.iter().fold(self.root.clone(), |path, part| path.join(part));
        let canonical = std::fs::canonicalize(&joined).io_ctx("open", &joined)?;
        self.ensure_inside(&canonical)?;
        Ok(canonical)
    }

    fn resolve_entry_without_following(&self, relative: &str) -> AppResult<PathBuf> {
        let parts = Self::parse_relative(relative)?;
        let (name, parents) = parts.split_last().ok_or_else(|| {
            AppError::new("protected_path", "The instance folder itself cannot be changed this way.")
        })?;
        let parent_relative = parents.join("/");
        let parent = self.resolve_existing(&parent_relative)?;
        let entry = parent.join(name);
        std::fs::symlink_metadata(&entry).io_ctx("open", &entry)?;
        Ok(entry)
    }

    pub fn resolve_new(&self, parent_relative: &str, name: &str) -> AppResult<PathBuf> {
        validate_name(name)?;
        let parent = self.resolve_existing(parent_relative)?;
        if !parent.is_dir() {
            return Err(AppError::new("not_a_directory", "Files can only be created inside a folder."));
        }
        Ok(parent.join(name))
    }

    pub fn relative_of(&self, path: &Path) -> String {
        path.strip_prefix(&self.root)
            .map(|relative| relative.to_string_lossy().replace('\\', "/"))
            .unwrap_or_default()
    }

    fn is_protected(&self, path: &Path) -> bool {
        path.parent() == Some(self.root.as_path())
            && path
                .file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| PROTECTED_FILES.iter().any(|protected| protected.eq_ignore_ascii_case(name)))
    }

    pub fn list(&self, relative: &str) -> AppResult<DirectoryListing> {
        let directory = self.resolve_existing(relative)?;
        if !directory.is_dir() {
            return Err(AppError::new("not_a_directory", "That path is not a folder."));
        }
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(&directory).io_ctx("read", &directory)?.flatten() {
            let path = entry.path();
            let Ok(link_metadata) = std::fs::symlink_metadata(&path) else { continue };
            let name = entry.file_name().to_string_lossy().into_owned();
            let is_link = link_metadata.file_type().is_symlink();
            let target_inside = !is_link
                || std::fs::canonicalize(&path).map(|target| target.starts_with(&self.root)).unwrap_or(false);
            let metadata = if is_link && target_inside { std::fs::metadata(&path).unwrap_or(link_metadata.clone()) } else { link_metadata.clone() };
            let kind = if is_link && !target_inside {
                "link"
            } else if metadata.is_dir() {
                "directory"
            } else {
                "file"
            };
            let is_world = kind == "directory" && path.join("level.dat").is_file();
            entries.push(FileEntry {
                editable: kind == "file" && is_text_name(&name) && metadata.len() <= MAX_EDITABLE_BYTES,
                protected: self.is_protected(&path),
                path: self.relative_of(&path),
                size: if kind == "file" { metadata.len() } else { 0 },
                modified_ms: modified_ms(&metadata),
                name,
                kind,
                is_world,
            });
        }
        entries.sort_by(|left, right| {
            (left.kind != "directory", left.name.to_lowercase()).cmp(&(right.kind != "directory", right.name.to_lowercase()))
        });
        Ok(DirectoryListing { path: self.relative_of(&directory), entries })
    }

    pub fn read_text(&self, relative: &str) -> AppResult<TextDocument> {
        let path = self.resolve_existing(relative)?;
        let metadata = std::fs::metadata(&path).io_ctx("open", &path)?;
        if !metadata.is_file() {
            return Err(AppError::new("not_a_file", "Only files can be opened in the editor."));
        }
        if metadata.len() > MAX_EDITABLE_BYTES {
            return Err(AppError::new(
                "file_too_large",
                format!("This file is {} MB, which is too large for the editor (limit 5 MB).", metadata.len() / 1_048_576),
            ));
        }
        let mut bytes = Vec::with_capacity(metadata.len() as usize);
        std::fs::File::open(&path).io_ctx("open", &path)?.read_to_end(&mut bytes).io_ctx("read", &path)?;
        let sniff = &bytes[..bytes.len().min(8192)];
        if sniff.contains(&0) {
            return Err(AppError::new("binary_file", "This is a binary file and can't be edited as text."));
        }
        let content = match String::from_utf8(bytes) {
            Ok(text) => text,
            Err(error) => {
                let bytes = error.into_bytes();
                let printable = bytes.iter().filter(|b| b.is_ascii_graphic() || b.is_ascii_whitespace() || **b >= 0xA0).count();
                if printable * 10 < bytes.len() * 9 {
                    return Err(AppError::new("binary_file", "This is a binary file and can't be edited as text."));
                }
                bytes.iter().map(|b| *b as char).collect()
            }
        };
        let content = content.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(content);
        let line_ending = if content.contains("\r\n") { "crlf" } else { "lf" };
        Ok(TextDocument {
            path: self.relative_of(&path),
            content: content.replace("\r\n", "\n"),
            line_ending,
            modified_ms: modified_ms(&metadata),
            size: metadata.len(),
        })
    }

    pub fn write_text(&self, relative: &str, content: &str, line_ending: &str, expected_modified_ms: Option<i64>) -> AppResult<TextDocument> {
        let path = self.resolve_existing(relative)?;
        let metadata = std::fs::metadata(&path).io_ctx("open", &path)?;
        if !metadata.is_file() {
            return Err(AppError::new("not_a_file", "Only files can be saved from the editor."));
        }
        if let (Some(expected), Some(actual)) = (expected_modified_ms, modified_ms(&metadata)) {
            if expected != actual {
                return Err(AppError::new(
                    "file_changed",
                    "This file was changed on disk after you opened it (possibly by the server). Reload it or overwrite it.",
                ));
            }
        }
        let normalized = content.replace("\r\n", "\n");
        let output = if line_ending == "crlf" { normalized.replace('\n', "\r\n") } else { normalized };
        crate::paths::write_atomic(&path, output.as_bytes())?;
        self.read_text(relative)
    }

    pub fn create_directory(&self, parent: &str, name: &str) -> AppResult<String> {
        let path = self.resolve_new(parent, name)?;
        std::fs::create_dir(&path).io_ctx("create", &path)?;
        Ok(self.relative_of(&path))
    }

    pub fn create_file(&self, parent: &str, name: &str) -> AppResult<String> {
        let path = self.resolve_new(parent, name)?;
        std::fs::OpenOptions::new().write(true).create_new(true).open(&path).io_ctx("create", &path)?;
        Ok(self.relative_of(&path))
    }

    pub fn rename(&self, relative: &str, new_name: &str) -> AppResult<String> {
        validate_name(new_name)?;
        let source = self.resolve_entry_without_following(relative)?;
        if self.is_protected(&source) {
            return Err(protected_file());
        }
        let destination = source.with_file_name(new_name);
        if destination.exists() && !destination.to_string_lossy().eq_ignore_ascii_case(&source.to_string_lossy()) {
            return Err(AppError::new("already_exists", format!("Something named \"{new_name}\" already exists here.")));
        }
        if self.is_protected(&destination) {
            return Err(protected_file());
        }
        std::fs::rename(&source, &destination).io_ctx("rename", &source)?;
        Ok(self.relative_of(&destination))
    }

    pub fn delete(&self, relative: &str) -> AppResult<()> {
        let path = self.resolve_entry_without_following(relative)?;
        if path == self.root {
            return Err(AppError::new("protected_path", "The instance folder itself can't be deleted here."));
        }
        if self.is_protected(&path) {
            return Err(protected_file());
        }
        let metadata = std::fs::symlink_metadata(&path).io_ctx("open", &path)?;
        if metadata.file_type().is_symlink() {
            if std::fs::remove_file(&path).is_err() {
                std::fs::remove_dir(&path).io_ctx("delete", &path)?;
            }
        } else if metadata.is_dir() {
            std::fs::remove_dir_all(&path).io_ctx("delete", &path)?;
        } else {
            std::fs::remove_file(&path).io_ctx("delete", &path)?;
        }
        Ok(())
    }

    pub fn contains_world(&self, relative: &str) -> AppResult<bool> {
        let path = self.resolve_entry_without_following(relative)?;
        if path.join("level.dat").is_file() {
            return Ok(true);
        }
        let mut stack = vec![(path, 0)];
        while let Some((directory, depth)) = stack.pop() {
            if depth > 3 {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&directory) else { continue };
            for entry in entries.flatten() {
                let child = entry.path();
                if child.is_dir() && !entry.file_type().map(|t| t.is_symlink()).unwrap_or(true) {
                    if child.join("level.dat").is_file() {
                        return Ok(true);
                    }
                    stack.push((child, depth + 1));
                }
            }
        }
        Ok(false)
    }

    pub fn import(&self, parent: &str, sources: &[PathBuf], overwrite: bool) -> AppResult<ImportOutcome> {
        let destination_dir = self.resolve_existing(parent)?;
        if !destination_dir.is_dir() {
            return Err(AppError::new("not_a_directory", "Files can only be uploaded into a folder."));
        }
        let mut outcome = ImportOutcome { imported: Vec::new(), conflicts: Vec::new() };
        for source in sources {
            let name = source
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .ok_or_else(|| AppError::new("invalid_name", "One of the dropped items has no file name."))?;
            validate_name(&name)?;
            let destination = destination_dir.join(&name);
            if self.is_protected(&destination) {
                return Err(protected_file());
            }
            if crate::paths::is_within(&destination, source) {
                return Err(AppError::new("invalid_import", "A folder can't be uploaded into itself."));
            }
            if destination.exists() && !overwrite {
                outcome.conflicts.push(name);
                continue;
            }
            let metadata = std::fs::metadata(source).io_ctx("read", source)?;
            if metadata.is_dir() {
                if destination.exists() && !destination.is_dir() {
                    std::fs::remove_file(&destination).io_ctx("replace", &destination)?;
                }
                copy_tree(source, &destination)?;
            } else {
                if destination.is_dir() {
                    std::fs::remove_dir_all(&destination).io_ctx("replace", &destination)?;
                }
                std::fs::copy(source, &destination).io_ctx("copy", source)?;
            }
            outcome.imported.push(name);
        }
        Ok(outcome)
    }

    pub fn export(&self, relative: &str, destination: &Path) -> AppResult<()> {
        let source = self.resolve_existing(relative)?;
        if source.is_dir() {
            zip_directory(&source, destination)
        } else {
            std::fs::copy(&source, destination).io_ctx("copy", &source)?;
            Ok(())
        }
    }

    pub fn absolute_display(&self, relative: &str) -> AppResult<String> {
        Ok(display_path(&self.resolve_existing(relative)?))
    }
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ImportOutcome {
    pub imported: Vec<String>,
    pub conflicts: Vec<String>,
}

fn unsafe_path() -> AppError {
    AppError::new("unsafe_path", "That path points outside this instance's folder, so it was blocked.")
}

fn protected_file() -> AppError {
    AppError::new(
        "protected_file",
        "This file is managed by SpleefServer and can't be renamed, replaced or deleted here.",
    )
}

fn copy_tree(source: &Path, destination: &Path) -> AppResult<()> {
    std::fs::create_dir_all(destination).io_ctx("create", destination)?;
    for entry in std::fs::read_dir(source).io_ctx("read", source)?.flatten() {
        let file_type = entry.file_type().io_ctx("read", &entry.path())?;
        if file_type.is_symlink() {
            continue;
        }
        let target = destination.join(entry.file_name());
        if file_type.is_dir() {
            copy_tree(&entry.path(), &target)?;
        } else {
            std::fs::copy(entry.path(), &target).io_ctx("copy", &entry.path())?;
        }
    }
    Ok(())
}

fn zip_directory(source: &Path, destination: &Path) -> AppResult<()> {
    use std::io::Write;
    let file = std::fs::File::create(destination).io_ctx("create", destination)?;
    let mut writer = zip::ZipWriter::new(std::io::BufWriter::new(file));
    let options = zip::write::SimpleFileOptions::default()
        .compression_method(zip::CompressionMethod::Deflated)
        .large_file(true);
    let base_name = source.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let mut stack = vec![source.to_path_buf()];
    let mut buffer = vec![0u8; 256 * 1024];
    while let Some(directory) = stack.pop() {
        for entry in std::fs::read_dir(&directory).io_ctx("read", &directory)?.flatten() {
            let path = entry.path();
            let Ok(file_type) = entry.file_type() else { continue };
            if file_type.is_symlink() {
                continue;
            }
            let relative = path.strip_prefix(source).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            let archive_name = format!("{base_name}/{relative}");
            if file_type.is_dir() {
                writer.add_directory(format!("{archive_name}/"), options).map_err(zip_error)?;
                stack.push(path);
            } else {
                writer.start_file(archive_name, options).map_err(zip_error)?;
                let mut input = match std::fs::File::open(&path) {
                    Ok(input) => input,
                    Err(error) => return Err(AppError::io("read", &path, error)),
                };
                loop {
                    let read = input.read(&mut buffer).io_ctx("read", &path)?;
                    if read == 0 {
                        break;
                    }
                    writer.write_all(&buffer[..read]).io_ctx("write", destination)?;
                }
            }
        }
    }
    writer.finish().map_err(zip_error)?;
    Ok(())
}

fn zip_error(error: zip::result::ZipError) -> AppError {
    AppError::new("archive_failed", "The folder could not be packed into a zip file.").with_detail(error)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sandbox() -> (PathBuf, InstanceFs) {
        let base = std::env::temp_dir().join(format!("spleef-fs-test-{}", uuid::Uuid::new_v4().simple()));
        let root = base.join("instance");
        std::fs::create_dir_all(root.join("world")).unwrap();
        std::fs::write(root.join("world").join("level.dat"), b"x").unwrap();
        std::fs::write(root.join("server.jar"), b"jar").unwrap();
        std::fs::write(root.join("server.properties"), b"motd=Hi\r\nserver-port=25565\r\n").unwrap();
        std::fs::write(base.join("secret.txt"), b"outside").unwrap();
        let fs = InstanceFs::new(&root).unwrap();
        (base, fs)
    }

    #[test]
    fn blocks_traversal_and_absolute_paths() {
        let (base, fs) = sandbox();
        for attempt in ["../secret.txt", "..\\secret.txt", "world/../../secret.txt", "C:/Windows/win.ini", "/etc/passwd", "\\\\server\\share", "world/../../../"] {
            let result = fs.read_text(attempt);
            assert!(matches!(result, Err(ref error) if error.code == "unsafe_path"), "{attempt} -> {result:?}");
        }
        assert!(fs.delete("..").is_err());
        assert!(fs.create_file("..", "x.txt").is_err());
        assert!(fs.create_file("", "../x.txt").is_err());
        assert!(fs.rename("server.properties", "..\\escaped.properties").is_err());
        assert!(fs.list("").is_ok());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn rejects_reserved_names() {
        for name in ["CON", "nul.txt", "a:b", "trailing.", " lead", "a?b", ""] {
            assert!(validate_name(name).is_err(), "{name}");
        }
        assert!(validate_name("server.properties").is_ok());
    }

    #[test]
    fn protects_managed_files_and_root() {
        let (base, fs) = sandbox();
        assert_eq!(fs.delete("server.jar").unwrap_err().code, "protected_file");
        assert_eq!(fs.rename("server.jar", "x.jar").unwrap_err().code, "protected_file");
        assert_eq!(fs.delete("").unwrap_err().code, "protected_path");
        assert!(fs.contains_world("world").unwrap());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn preserves_line_endings_and_detects_conflicts() {
        let (base, fs) = sandbox();
        let document = fs.read_text("server.properties").unwrap();
        assert_eq!(document.line_ending, "crlf");
        assert!(!document.content.contains('\r'));
        let saved = fs
            .write_text("server.properties", "motd=Changed\nserver-port=25565\n", "crlf", document.modified_ms)
            .unwrap();
        assert_eq!(std::fs::read(fs.root().join("server.properties")).unwrap(), b"motd=Changed\r\nserver-port=25565\r\n");
        assert_eq!(fs.write_text("server.properties", "x", "lf", Some(1)).unwrap_err().code, "file_changed");
        assert!(saved.modified_ms.is_some());
        std::fs::remove_dir_all(base).unwrap();
    }

    #[test]
    fn blocks_symlink_escapes() {
        let (base, fs) = sandbox();
        let outside = base.join("outside-dir");
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("data.txt"), b"secret").unwrap();
        let link = fs.root().join("escape");
        let created = std::os::windows::fs::symlink_dir(&outside, &link).is_ok()
            || std::process::Command::new("cmd")
                .args(["/C", "mklink", "/J", &link.to_string_lossy(), &outside.to_string_lossy()])
                .output()
                .map(|output| output.status.success())
                .unwrap_or(false);
        assert!(created, "could not create a symlink or junction for the test");
        assert_eq!(fs.read_text("escape/data.txt").unwrap_err().code, "unsafe_path");
        assert_eq!(fs.list("escape").unwrap_err().code, "unsafe_path");
        let listing = fs.list("").unwrap();
        assert_eq!(listing.entries.iter().find(|e| e.name == "escape").unwrap().kind, "link");
        fs.delete("escape").unwrap();
        assert!(outside.join("data.txt").exists(), "deleting the link must not delete the target");
        std::fs::remove_dir_all(base).unwrap();
    }
}
