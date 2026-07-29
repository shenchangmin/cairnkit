//! Knowledge entry model + Markdown-with-frontmatter (de)serialization (M4).

use crate::errors::{usage, Result};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::OpenOptions;
use std::io::ErrorKind;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

static TEMP_FILE_SEQUENCE: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Evidence {
    #[serde(default)]
    pub contributors: Vec<String>,
    #[serde(default)]
    pub sources: Vec<String>,
    #[serde(default)]
    pub projects: Vec<String>,
    #[serde(default)]
    pub last_referenced: Option<String>,
    #[serde(default)]
    pub ref_count: u64,
}

fn default_point() -> String {
    "point".to_string()
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Entry {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub domain: Option<String>,
    #[serde(default, rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub guideline_polarity: Option<String>,
    #[serde(default)]
    pub maturity: String,
    #[serde(default = "default_point")]
    pub knowledge_class: String,
    #[serde(default)]
    pub layer: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub applicable_phases: Vec<String>,
    #[serde(default)]
    pub evidence: Evidence,
    #[serde(default)]
    pub history: Vec<serde_yaml::Value>,
    #[serde(skip)]
    pub body: String,
    #[serde(skip)]
    pub path: Option<PathBuf>,
}

/// Split "---\n<frontmatter>\n---\n<body>" into (frontmatter, body).
fn split_frontmatter(text: &str) -> Result<(String, String)> {
    if !text.starts_with("---") {
        return Err(usage("entry missing leading '---' frontmatter block"));
    }
    let rest = &text[3..];
    let end = match rest.find("\n---") {
        Some(i) => i,
        None => return Err(usage("entry frontmatter is not terminated by '---'")),
    };
    let fm = &rest[..end];
    let after = &rest[end + 4..]; // skip "\n---"
    let body = match after.find('\n') {
        Some(nl) => &after[nl + 1..],
        None => "",
    };
    Ok((fm.to_string(), body.trim_matches('\n').to_string()))
}

/// Decode every frontmatter key and value without applying the typed Entry schema.
///
/// Security scans use this representation before deserializing `Entry`, because serde otherwise
/// drops unknown fields and could hide an escaped credential-shaped key from the scanner.
pub(crate) fn normalized_frontmatter(text: &str) -> Result<String> {
    let (frontmatter, _) = split_frontmatter(text)?;
    let value: serde_yaml::Value = serde_yaml::from_str(&frontmatter)
        .map_err(|_| usage("entry frontmatter is not valid YAML"))?;
    serde_yaml::to_string(&value)
        .map_err(|_| usage("entry frontmatter cannot be normalized safely"))
}

pub fn parse_entry(text: &str, path: Option<PathBuf>) -> Result<Entry> {
    let (fm, body) = split_frontmatter(text)?;
    let mut entry: Entry = serde_yaml::from_str(&fm)
        .map_err(|e| usage(format!("entry frontmatter is not valid YAML: {e}")))?;
    // each history item must be a mapping (matches Python)
    if entry.history.iter().any(|h| !h.is_mapping()) {
        return Err(usage("each history item must be a mapping"));
    }
    if entry.knowledge_class.is_empty() {
        entry.knowledge_class = "point".to_string();
    }
    entry.body = body;
    entry.path = path;
    Ok(entry)
}

pub fn load_entry(path: &Path) -> Result<Entry> {
    let text = std::fs::read_to_string(path)?;
    parse_entry(&text, Some(path.to_path_buf()))
}

pub fn serialize_entry(entry: &Entry) -> String {
    // serde_yaml writes the struct fields in declaration order (skip body/path)
    let fm = serde_yaml::to_string(entry).unwrap_or_default();
    format!("---\n{fm}---\n\n{}\n", entry.body.trim_matches('\n'))
}

pub(crate) fn ensure_regular_file_target(path: &Path) -> Result<()> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_symlink() => Err(usage(format!(
            "refusing to write through symlink at {}",
            path.display()
        ))),
        Ok(metadata) if !metadata.is_file() => Err(usage(format!(
            "refusing to replace non-file output target {}",
            path.display()
        ))),
        Ok(_) => Ok(()),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(usage(format!(
            "cannot inspect output target {}: {error}",
            path.display()
        ))),
    }
}

fn create_parent_directories(path: &Path) -> Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    Ok(())
}

#[cfg(not(windows))]
fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::rename(source, destination)
}

#[cfg(windows)]
fn replace_file_atomically(source: &Path, destination: &Path) -> std::io::Result<()> {
    use std::os::windows::ffi::OsStrExt;

    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileExW(
            existing_file_name: *const u16,
            new_file_name: *const u16,
            flags: u32,
        ) -> i32;
    }

    const MOVEFILE_REPLACE_EXISTING: u32 = 0x1;
    const MOVEFILE_WRITE_THROUGH: u32 = 0x8;
    let source = source
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let destination = destination
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect::<Vec<_>>();
    let replaced = unsafe {
        MoveFileExW(
            source.as_ptr(),
            destination.as_ptr(),
            MOVEFILE_REPLACE_EXISTING | MOVEFILE_WRITE_THROUGH,
        )
    };
    if replaced == 0 {
        Err(std::io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Replace one file atomically without ever truncating the live target in place.
///
/// The temporary file lives beside the target, so the final rename stays on one filesystem.
/// Existing permissions are retained. A failed write or rename removes only the temporary file.
pub(crate) fn atomic_write(path: &Path, contents: &[u8]) -> Result<()> {
    create_parent_directories(path)?;
    ensure_regular_file_target(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| usage(format!("output target {} has no parent", path.display())))?;
    let filename = path
        .file_name()
        .ok_or_else(|| usage(format!("output target {} has no filename", path.display())))?
        .to_string_lossy();
    let existing_permissions = std::fs::metadata(path)
        .ok()
        .map(|metadata| metadata.permissions());

    let mut last_collision = None;
    for _ in 0..64 {
        let sequence = TEMP_FILE_SEQUENCE.fetch_add(1, Ordering::Relaxed);
        let temp = parent.join(format!(
            ".{filename}.cairn-tmp-{}-{sequence}",
            std::process::id()
        ));
        let mut file = match OpenOptions::new().write(true).create_new(true).open(&temp) {
            Ok(file) => file,
            Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                last_collision = Some(error);
                continue;
            }
            Err(error) => return Err(error.into()),
        };

        let result = (|| -> std::io::Result<()> {
            if let Some(permissions) = existing_permissions.clone() {
                file.set_permissions(permissions)?;
            }
            file.write_all(contents)?;
            file.sync_all()?;
            drop(file);
            replace_file_atomically(&temp, path)?;
            if let Ok(directory) = std::fs::File::open(parent) {
                let _ = directory.sync_all();
            }
            Ok(())
        })();
        if let Err(error) = result {
            let _ = std::fs::remove_file(&temp);
            return Err(error.into());
        }
        return Ok(());
    }
    Err(usage(format!(
        "cannot reserve a temporary file beside {}: {}",
        path.display(),
        last_collision
            .map(|error| error.to_string())
            .unwrap_or_else(|| "temporary filename collisions".to_string())
    )))
}

#[derive(Debug)]
struct FileSnapshot {
    path: PathBuf,
    contents: Option<Vec<u8>>,
}

/// A small filesystem transaction for knowledge operations that touch several files.
///
/// Every target is snapshotted once. Call `finish` with the operation result: success commits;
/// failure restores all earlier targets and removes directories created only by the transaction.
pub(crate) struct FileTransaction {
    snapshots: Vec<FileSnapshot>,
    captured: BTreeSet<PathBuf>,
    case_folded_targets: BTreeMap<String, PathBuf>,
    created_directories: Vec<PathBuf>,
    finished: bool,
}

impl FileTransaction {
    pub(crate) fn new() -> Self {
        Self {
            snapshots: Vec::new(),
            captured: BTreeSet::new(),
            case_folded_targets: BTreeMap::new(),
            created_directories: Vec::new(),
            finished: false,
        }
    }

    fn register_target(&mut self, path: &Path) -> Result<()> {
        // Knowledge repositories are routinely shared between case-sensitive and
        // case-insensitive filesystems. Apply one conservative policy everywhere so
        // two logical outputs can never alias and silently replace each other later.
        let portable_key = path.as_os_str().to_string_lossy().to_lowercase();
        match self.case_folded_targets.get(&portable_key) {
            Some(existing) if existing != path => Err(usage(
                "portable path collision: transaction targets differ only by case",
            )),
            Some(_) => Ok(()),
            None => {
                self.case_folded_targets
                    .insert(portable_key, path.to_path_buf());
                Ok(())
            }
        }
    }

    fn create_parents(&mut self, path: &Path) -> Result<()> {
        let Some(parent) = path.parent() else {
            return Err(usage(format!(
                "output target {} has no parent",
                path.display()
            )));
        };
        let mut missing = Vec::new();
        let mut cursor = parent;
        loop {
            match std::fs::symlink_metadata(cursor) {
                Ok(metadata) if metadata.file_type().is_symlink() => {
                    return Err(usage(format!(
                        "refusing to write through symlinked directory {}",
                        cursor.display()
                    )))
                }
                Ok(metadata) if !metadata.is_dir() => {
                    return Err(usage(format!(
                        "output parent path {} is not a directory",
                        cursor.display()
                    )))
                }
                Ok(_) => break,
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    missing.push(cursor.to_path_buf());
                    cursor = cursor.parent().ok_or_else(|| {
                        usage(format!(
                            "cannot resolve parent directory for {}",
                            path.display()
                        ))
                    })?;
                }
                Err(error) => return Err(error.into()),
            }
        }
        missing.reverse();
        for directory in missing {
            match std::fs::create_dir(&directory) {
                Ok(()) => self.created_directories.push(directory),
                Err(error) if error.kind() == ErrorKind::AlreadyExists => {
                    let metadata = std::fs::symlink_metadata(&directory)?;
                    if metadata.file_type().is_symlink() || !metadata.is_dir() {
                        return Err(usage(format!(
                            "output parent path {} changed to an unsafe target",
                            directory.display()
                        )));
                    }
                }
                Err(error) => return Err(error.into()),
            }
        }
        Ok(())
    }

    fn capture(&mut self, path: &Path) -> Result<()> {
        if self.captured.contains(path) {
            return Ok(());
        }
        ensure_regular_file_target(path)?;
        let contents = match std::fs::read(path) {
            Ok(contents) => Some(contents),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        self.captured.insert(path.to_path_buf());
        self.snapshots.push(FileSnapshot {
            path: path.to_path_buf(),
            contents,
        });
        Ok(())
    }

    pub(crate) fn write(&mut self, path: &Path, contents: &[u8]) -> Result<()> {
        self.register_target(path)?;
        self.capture(path)?;
        self.create_parents(path)?;
        atomic_write(path, contents)
    }

    pub(crate) fn write_entry(&mut self, path: &Path, entry: &Entry) -> Result<()> {
        self.write(path, serialize_entry(entry).as_bytes())
    }

    pub(crate) fn remove(&mut self, path: &Path) -> Result<()> {
        self.register_target(path)?;
        self.capture(path)?;
        match std::fs::remove_file(path) {
            Ok(()) => Ok(()),
            Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }

    fn rollback(&mut self) -> Result<()> {
        let mut failures = Vec::new();
        for snapshot in self.snapshots.iter().rev() {
            let result = match &snapshot.contents {
                Some(contents) => atomic_write(&snapshot.path, contents),
                None => match std::fs::remove_file(&snapshot.path) {
                    Ok(()) => Ok(()),
                    Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
                    Err(error) => Err(error.into()),
                },
            };
            if let Err(error) = result {
                failures.push(format!("{}: {}", snapshot.path.display(), error.message()));
            }
        }
        for directory in self.created_directories.iter().rev() {
            match std::fs::remove_dir(directory) {
                Ok(()) => {}
                Err(error)
                    if matches!(
                        error.kind(),
                        ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty
                    ) => {}
                Err(error) => failures.push(format!("{}: {error}", directory.display())),
            }
        }
        self.finished = true;
        if failures.is_empty() {
            Ok(())
        } else {
            Err(usage(format!(
                "filesystem rollback was incomplete: {}",
                failures.join("; ")
            )))
        }
    }

    pub(crate) fn finish<T>(mut self, result: Result<T>) -> Result<T> {
        match result {
            Ok(value) => {
                self.finished = true;
                Ok(value)
            }
            Err(error) => match self.rollback() {
                Ok(()) => Err(error),
                Err(rollback_error) => Err(usage(format!(
                    "{}; {}",
                    error.message(),
                    rollback_error.message()
                ))),
            },
        }
    }
}

impl Drop for FileTransaction {
    fn drop(&mut self) {
        if !self.finished {
            let _ = self.rollback();
        }
    }
}

#[allow(dead_code)] // convenient single-entry API used by focused module tests
pub fn save_entry(path: &Path, entry: &Entry) -> Result<()> {
    atomic_write(path, serialize_entry(entry).as_bytes())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample() -> &'static str {
        "---\nid: TK-001\ntitle: Pagination\ncategory: tech\ndomain: null\ntype: decision\n\
         guideline_polarity: null\nmaturity: draft\nknowledge_class: causal\nlayer: L1\n\
         tags: [mysql]\napplicable_phases: [ARCHITECT_BACKEND]\n\
         evidence:\n  contributors: [you]\n  sources: []\n  projects: []\n  last_referenced: null\n  ref_count: 0\n\
         history: []\n---\nBody line.\n- bullet"
    }

    #[test]
    fn roundtrip_preserves_body_with_dash() {
        let e = parse_entry(sample(), None).unwrap();
        assert_eq!(e.id, "TK-001");
        assert_eq!(e.kind, "decision");
        assert!(e.body.contains("- bullet"));
        let again = parse_entry(&serialize_entry(&e), None).unwrap();
        assert_eq!(again.body, e.body);
        assert_eq!(again.id, "TK-001");
    }

    #[test]
    fn missing_frontmatter_errs() {
        assert!(parse_entry("no frontmatter", None).is_err());
    }

    #[test]
    fn knowledge_class_defaults_point() {
        let t = "---\nid: TK-9\ntitle: t\ncategory: tech\ntype: decision\nmaturity: draft\nlayer: L1\n---\nbody";
        assert_eq!(parse_entry(t, None).unwrap().knowledge_class, "point");
    }

    #[test]
    fn file_transaction_rolls_back_earlier_writes_when_a_later_target_fails() {
        let dir = tempfile::tempdir().unwrap();
        let first = dir.path().join("first.md");
        let impossible = dir.path().join("not-a-file");
        std::fs::create_dir(&impossible).unwrap();
        let mut transaction = FileTransaction::new();
        let result = (|| -> Result<()> {
            transaction.write(&first, b"new")?;
            transaction.write(&impossible, b"cannot replace a directory")?;
            Ok(())
        })();
        assert!(transaction.finish(result).is_err());
        assert!(!first.exists());
        assert!(impossible.is_dir());
    }

    #[test]
    fn atomic_write_does_not_follow_a_preexisting_temporary_path() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target.md");
        std::fs::write(&target, "before").unwrap();
        let temp_blocker = dir.path().join(format!(
            ".target.md.cairn-tmp-{}-{}",
            std::process::id(),
            TEMP_FILE_SEQUENCE.load(Ordering::Relaxed)
        ));
        std::fs::create_dir(&temp_blocker).unwrap();
        atomic_write(&target, b"after").unwrap();
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "after");
        assert!(temp_blocker.is_dir());
    }
}
