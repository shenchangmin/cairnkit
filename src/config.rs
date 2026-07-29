//! Data models + file persistence (mirrors Python `cairnkit.config`).
//!
//! Owns the Config / State models and YAML read/write for cairnkit.yaml and STATE.yaml.
//! Files are the single source of truth; writes are atomic (temp + rename) and the STATE
//! field order is the struct declaration order (stable diffs).

use crate::errors::{corrupt, usage, Result};
use crate::knowledge::model::atomic_write;
use crate::stages;
use chrono::Local;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Component, Path, PathBuf};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Repo {
    pub name: String,
    #[serde(default = "dot")]
    pub path: String,
}
fn dot() -> String {
    ".".to_string()
}

#[derive(Clone, Debug)]
pub struct Config {
    pub project: String,
    pub domain: Option<String>,
    pub repos: Vec<Repo>,
    pub root: PathBuf,
    pub knowledge_root: PathBuf,
    pub(crate) knowledge_root_relative: PathBuf,
    #[allow(dead_code)] // parsed for completeness; cloning uses .local
    pub knowledge_repo_url: Option<String>,
    pub knowledge_repo_local: Option<PathBuf>,
    pub notify_webhook_env: Option<String>,
}

impl Config {
    pub fn state_path(&self) -> PathBuf {
        self.root.join(".cairnkit").join("STATE.yaml")
    }
    pub fn run_dir(&self, run_id: &str) -> PathBuf {
        self.root.join("docs").join("workflows").join(run_id)
    }

    /// Re-check the local knowledge tree immediately before a mutating KB command.
    pub fn ensure_knowledge_root_write_safe(&self) -> Result<()> {
        ensure_knowledge_root_path_is_safe(&self.root, &self.knowledge_root_relative)?;
        reject_symlinks_recursively(&self.knowledge_root)
    }
}

pub fn is_valid_run_id(run_id: &str) -> bool {
    let bytes = run_id.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 128
        && bytes[0].is_ascii_alphanumeric()
        && bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_' || *byte == b'-')
}

pub fn ensure_valid_run_id(run_id: &str) -> Result<()> {
    if !is_valid_run_id(run_id) {
        return Err(usage(
            "invalid run-id: use 1-128 ASCII letters or digits, followed only by ASCII letters, digits, '_' or '-'",
        ));
    }
    Ok(())
}

/// True when a user-controlled value is exactly one portable filename component.
pub fn is_safe_path_component(value: &str) -> bool {
    let bytes = value.as_bytes();
    if bytes.is_empty()
        || bytes.len() > 240
        || bytes[0] == b'.'
        || bytes.last() == Some(&b'.')
        || !bytes
            .iter()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'-' | b'_' | b'.'))
    {
        return false;
    }
    let stem = value
        .split('.')
        .next()
        .unwrap_or_default()
        .to_ascii_uppercase();
    let windows_device = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.strip_prefix(prefix).is_some_and(|suffix| {
                matches!(suffix, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
            })
        });
    if windows_device {
        return false;
    }
    let mut components = Path::new(value).components();
    matches!(components.next(), Some(Component::Normal(_))) && components.next().is_none()
}

fn normalized_knowledge_root(value: &str) -> Result<PathBuf> {
    let looks_like_drive_prefix = value.as_bytes().get(1) == Some(&b':')
        && value
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic);
    let invalid_component = value
        .split('/')
        .any(|part| part.is_empty() || part == "." || part == "..");
    let path = Path::new(value);
    let components_are_normal = path
        .components()
        .all(|part| matches!(part, Component::Normal(_)));
    if value.is_empty()
        || value.contains(['\\', '\0'])
        || value.chars().any(char::is_control)
        || looks_like_drive_prefix
        || path.is_absolute()
        || invalid_component
        || !components_are_normal
    {
        return Err(usage(
            "invalid knowledge_root: use a normalized project-relative path with non-empty components; absolute paths, '.', '..', repeated/trailing separators, backslashes, drive prefixes, and control characters are forbidden",
        ));
    }
    Ok(path.to_path_buf())
}

fn ensure_knowledge_root_path_is_safe(root: &Path, relative: &Path) -> Result<()> {
    let canonical_root = std::fs::canonicalize(root).map_err(|e| {
        usage(format!(
            "cannot validate project root {} for knowledge_root: {e}",
            root.display()
        ))
    })?;
    let components: Vec<_> = relative
        .components()
        .map(|component| match component {
            Component::Normal(name) => Ok(name.to_os_string()),
            _ => Err(usage(
                "invalid knowledge_root: every path component must be a normal relative name",
            )),
        })
        .collect::<Result<Vec<_>>>()?;

    let mut current = canonical_root;
    for (index, component) in components.iter().enumerate() {
        current.push(component);
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(usage(format!(
                    "invalid knowledge_root: symlink path component {} is forbidden",
                    current.display()
                )))
            }
            Ok(metadata) if !metadata.is_dir() && index + 1 < components.len() => {
                return Err(usage(format!(
                    "invalid knowledge_root: non-directory path component {}",
                    current.display()
                )))
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(usage(format!(
                    "invalid knowledge_root: {} is not a directory",
                    current.display()
                )))
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => {
                return Err(usage(format!(
                    "cannot validate knowledge_root path {}: {error}",
                    current.display()
                )))
            }
        }
    }
    Ok(())
}

fn reject_symlinks_recursively(path: &Path) -> Result<()> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(usage(format!(
                "cannot inspect knowledge_root path {}: {error}",
                path.display()
            )))
        }
    };
    if metadata.file_type().is_symlink() {
        return Err(usage(format!(
            "invalid knowledge_root: symlink {} is forbidden",
            path.display()
        )));
    }
    if metadata.is_dir() {
        for entry in std::fs::read_dir(path)? {
            reject_symlinks_recursively(&entry?.path())?;
        }
    }
    Ok(())
}

// Raw deserialization shapes for cairnkit.yaml.
#[derive(Deserialize)]
struct RawRepoCfg {
    url: Option<String>,
    local: Option<String>,
}
#[derive(Deserialize)]
struct RawNotify {
    feishu_webhook_env: Option<String>,
}
#[derive(Deserialize)]
struct RawConfig {
    project: String,
    domain: Option<String>,
    #[serde(default)]
    repos: Vec<Repo>,
    knowledge_root: Option<String>,
    knowledge_repo: Option<RawRepoCfg>,
    notify: Option<RawNotify>,
}

pub fn load_config(root: &Path) -> Result<Config> {
    let path = root.join("cairnkit.yaml");
    if !path.exists() {
        return Err(usage(format!(
            "cairnkit.yaml not found in {}. Use the team-init entrypoint to initialise the project.",
            root.display()
        )));
    }
    let text = std::fs::read_to_string(&path)?;
    let raw: RawConfig =
        serde_yaml::from_str(&text).map_err(|e| usage(format!("cairnkit.yaml is invalid: {e}")))?;

    let mut repos = raw.repos;
    if repos.is_empty() {
        repos.push(Repo {
            name: raw.project.clone(),
            path: ".".to_string(),
        });
    }
    let knowledge_root_relative =
        normalized_knowledge_root(raw.knowledge_root.as_deref().unwrap_or("docs/knowledge"))?;
    ensure_knowledge_root_path_is_safe(root, &knowledge_root_relative)?;
    let knowledge_root = root.join(&knowledge_root_relative);
    let (url, local) = match raw.knowledge_repo {
        Some(r) => (
            r.url,
            r.local.map(expand_user).map(|path| {
                if path.is_absolute() {
                    path
                } else {
                    root.join(path)
                }
            }),
        ),
        None => (None, None),
    };
    let local = local
        .map(|repo| resolve_disjoint_shared_repo(root, &repo))
        .transpose()?;
    Ok(Config {
        project: raw.project,
        domain: raw.domain,
        repos,
        root: root.to_path_buf(),
        knowledge_root,
        knowledge_root_relative,
        knowledge_repo_url: url,
        knowledge_repo_local: local,
        notify_webhook_env: raw.notify.and_then(|n| n.feishu_webhook_env),
    })
}

fn expand_user(p: String) -> PathBuf {
    if let Some(rest) = p.strip_prefix("~/") {
        if let Some(home) = std::env::var_os("HOME") {
            return PathBuf::from(home).join(rest);
        }
    }
    PathBuf::from(p)
}

fn resolve_existing_ancestor(path: &Path) -> Result<PathBuf> {
    let mut current = path.to_path_buf();
    let mut missing: Vec<OsString> = Vec::new();
    loop {
        match std::fs::symlink_metadata(&current) {
            Ok(_) => {
                let mut resolved = std::fs::canonicalize(&current).map_err(|error| {
                    usage(format!(
                        "cannot resolve path {}: {error}",
                        current.display()
                    ))
                })?;
                for component in missing.iter().rev() {
                    resolved.push(component);
                }
                return Ok(resolved);
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                let name = current.file_name().ok_or_else(|| {
                    usage(format!(
                        "cannot resolve non-existing path {}",
                        path.display()
                    ))
                })?;
                missing.push(name.to_os_string());
                current = current
                    .parent()
                    .ok_or_else(|| {
                        usage(format!(
                            "cannot resolve non-existing path {}",
                            path.display()
                        ))
                    })?
                    .to_path_buf();
            }
            Err(error) => {
                return Err(usage(format!(
                    "cannot inspect path {}: {error}",
                    current.display()
                )))
            }
        }
    }
}

fn resolve_disjoint_shared_repo(project_root: &Path, repo: &Path) -> Result<PathBuf> {
    let project = std::fs::canonicalize(project_root).map_err(|error| {
        usage(format!(
            "cannot resolve project root {}: {error}",
            project_root.display()
        ))
    })?;
    let repo = resolve_existing_ancestor(repo)?;
    if repo == project || repo.starts_with(&project) || project.starts_with(&repo) {
        return Err(usage(format!(
            "knowledge_repo.local must not overlap the host project; configure an independent checkout (project: {}, shared: {})",
            project.display(),
            repo.display()
        )));
    }
    Ok(repo)
}

/// STATE.yaml — field declaration order IS the on-disk order.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct State {
    pub run_id: String,
    pub stage: String,
    pub path_mode: String,
    pub history: Vec<String>,
    pub artifacts: BTreeMap<String, String>,
    pub retries: BTreeMap<String, u32>,
    pub pending_clarify: Option<String>,
    #[serde(default)]
    pub blocked_reason: Option<String>,
    pub updated_at: String,
}

fn now() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

pub(crate) fn initial_state(run_id: &str) -> Result<State> {
    ensure_valid_run_id(run_id)?;
    Ok(State {
        run_id: run_id.to_string(),
        stage: "INIT".to_string(),
        path_mode: "full".to_string(),
        history: Vec::new(),
        artifacts: BTreeMap::new(),
        retries: BTreeMap::new(),
        pending_clarify: None,
        blocked_reason: None,
        updated_at: now(),
    })
}

pub(crate) fn validate_fixed_directory_chain(root: &Path, relative: &Path) -> Result<PathBuf> {
    let canonical_root = std::fs::canonicalize(root).map_err(|error| {
        usage(format!(
            "cannot resolve project root {}: {error}",
            root.display()
        ))
    })?;
    let mut current = canonical_root;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(usage("internal project directory path is not normalized"));
        };
        current.push(name);
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(usage(format!(
                    "project workflow path contains a forbidden symlink at {}",
                    current.display()
                )))
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(usage(format!(
                    "project workflow path component {} is not a directory",
                    current.display()
                )))
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => return Err(error.into()),
            Err(error) => {
                return Err(usage(format!(
                    "cannot inspect project workflow path {}: {error}",
                    current.display()
                )))
            }
        }
    }
    Ok(current)
}

pub(crate) fn validate_project_input_directory(root: &Path, input: &Path) -> Result<PathBuf> {
    let canonical_root = std::fs::canonicalize(root).map_err(|error| {
        usage(format!(
            "cannot resolve project root {}: {error}",
            root.display()
        ))
    })?;
    let relative = if input.is_absolute() {
        input
            .strip_prefix(root)
            .or_else(|_| input.strip_prefix(&canonical_root))
            .map_err(|_| {
                usage(format!(
                    "knowledge input directory {} must stay inside project root {}",
                    input.display(),
                    canonical_root.display()
                ))
            })?
    } else {
        input
    };
    if relative.as_os_str().is_empty() {
        return Err(usage(
            "knowledge input directory must be a project subdirectory, not the project root",
        ));
    }
    validate_fixed_directory_chain(&canonical_root, relative)
}

pub(crate) fn ensure_fixed_directory_chain(root: &Path, relative: &Path) -> Result<PathBuf> {
    let canonical_root = std::fs::canonicalize(root).map_err(|error| {
        usage(format!(
            "cannot resolve project root {}: {error}",
            root.display()
        ))
    })?;
    let mut current = canonical_root;
    for component in relative.components() {
        let Component::Normal(name) = component else {
            return Err(usage("internal project directory path is not normalized"));
        };
        current.push(name);
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(usage(format!(
                    "project workflow path contains a forbidden symlink at {}",
                    current.display()
                )))
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(usage(format!(
                    "project workflow path component {} is not a directory",
                    current.display()
                )))
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {
                std::fs::create_dir(&current)?;
            }
            Err(error) => {
                return Err(usage(format!(
                    "cannot inspect project workflow path {}: {error}",
                    current.display()
                )))
            }
        }
    }
    Ok(current)
}

pub(crate) fn reserve_run_dir(config: &Config, run_id: &str) -> Result<PathBuf> {
    ensure_valid_run_id(run_id)?;
    let workflows = ensure_fixed_directory_chain(&config.root, Path::new("docs/workflows"))?;
    let run_dir = workflows.join(run_id);
    match std::fs::create_dir(&run_dir) {
        Ok(()) => Ok(run_dir),
        Err(error) if error.kind() == ErrorKind::AlreadyExists => Err(usage(format!(
            "run directory {} already exists; choose a unique run-id so stale artifacts cannot satisfy a new run",
            run_dir.display()
        ))),
        Err(error) => Err(usage(format!(
            "cannot reserve run directory {}: {error}",
            run_dir.display()
        ))),
    }
}

pub fn init_state(config: &Config, run_id: &str) -> Result<State> {
    let state = initial_state(run_id)?;
    let run_dir = reserve_run_dir(config, run_id)?;
    if let Err(error) = save_state(&config.state_path(), &state) {
        let _ = std::fs::remove_dir(&run_dir);
        return Err(error);
    }
    Ok(state)
}

pub fn load_state(state_path: &Path) -> Result<State> {
    if let Some(parent) = state_path.parent() {
        if std::fs::symlink_metadata(parent)
            .map(|metadata| metadata.file_type().is_symlink())
            .unwrap_or(false)
        {
            return Err(corrupt(format!(
                "STATE parent directory is a forbidden symlink: {}",
                parent.display()
            )));
        }
    }
    if std::fs::symlink_metadata(state_path)
        .map(|metadata| metadata.file_type().is_symlink())
        .unwrap_or(false)
    {
        return Err(corrupt(format!(
            "STATE.yaml is a forbidden symlink: {}",
            state_path.display()
        )));
    }
    if !state_path.exists() {
        return Err(corrupt(format!(
            "STATE.yaml not found at {}. Start a run with the flow-run entrypoint.",
            state_path.display()
        )));
    }
    let text = std::fs::read_to_string(state_path)
        .map_err(|e| corrupt(format!("STATE.yaml unreadable: {e}")))?;
    let state: State = serde_yaml::from_str(&text).map_err(|e| {
        corrupt(format!(
            "STATE.yaml is corrupt: {e}. Expected fields: run_id, stage, path_mode, history, \
             artifacts, retries, pending_clarify, blocked_reason, updated_at."
        ))
    })?;
    if !is_valid_run_id(&state.run_id) {
        return Err(corrupt(
            "STATE.yaml has an invalid run_id; expected 1-128 ASCII letters/digits with only '_' or '-' after the first character. Start a fresh safe run with `cairn --root . state new --run-id <safe-id>`; the current STATE will be archived.",
        ));
    }
    if !stages::is_valid_stage(&state.stage) {
        return Err(corrupt(format!(
            "STATE.yaml has an unknown stage {:?}.",
            state.stage
        )));
    }
    if !stages::is_valid_path_mode(&state.path_mode) {
        return Err(corrupt(format!(
            "STATE.yaml has an unknown path_mode {:?}.",
            state.path_mode
        )));
    }
    Ok(state)
}

pub fn save_state(state_path: &Path, state: &State) -> Result<()> {
    ensure_valid_run_id(&state.run_id)?;
    if let Some(parent) = state_path.parent() {
        match std::fs::symlink_metadata(parent) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(usage(format!(
                    "refusing to write STATE through symlinked directory {}",
                    parent.display()
                )))
            }
            Ok(metadata) if !metadata.is_dir() => {
                return Err(usage(format!(
                    "STATE parent path {} is not a directory",
                    parent.display()
                )))
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => std::fs::create_dir(parent)?,
            Err(error) => return Err(error.into()),
        }
    }
    for target in [
        state_path.to_path_buf(),
        state_path.with_extension("yaml.tmp"),
    ] {
        match std::fs::symlink_metadata(&target) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(usage(format!(
                    "refusing to write STATE through symlink target {}",
                    target.display()
                )))
            }
            Ok(metadata) if !metadata.is_file() => {
                return Err(usage(format!(
                    "STATE output target {} is not a regular file",
                    target.display()
                )))
            }
            Ok(_) if target != state_path => {
                return Err(usage(format!(
                "STATE temporary target {} already exists; remove it after verifying its ownership",
                target.display()
            )))
            }
            Ok(_) => {}
            Err(error) if error.kind() == ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }
    }
    let mut to_write = state.clone();
    to_write.updated_at = now(); // Python/Rust owns the timestamp
    let yaml = serde_yaml::to_string(&to_write)
        .map_err(|e| usage(format!("failed to serialize STATE: {e}")))?;
    atomic_write(state_path, yaml.as_bytes())
}

impl State {
    /// Functional update helper (immutability-friendly).
    pub fn with(mut self, f: impl FnOnce(&mut State)) -> State {
        f(&mut self);
        self
    }
}

#[cfg(test)]
mod tests {
    use super::{is_safe_path_component, is_valid_run_id};

    #[test]
    fn run_id_validation_accepts_only_safe_path_components() {
        assert!(is_valid_run_id("2026-07-28-codex-plugin"));
        assert!(is_valid_run_id("r_1"));
        assert!(is_valid_run_id(&"a".repeat(128)));

        for invalid in ["", ".", "..", "../escape", "a/b", "-leading", "含中文"] {
            assert!(!is_valid_run_id(invalid), "accepted {invalid:?}");
        }
        assert!(!is_valid_run_id(&"a".repeat(129)));
    }

    #[test]
    fn knowledge_path_components_are_portable_across_supported_filesystems() {
        for valid in ["TK-001", "BK_entry-2", "ads.platform"] {
            assert!(is_safe_path_component(valid), "rejected {valid:?}");
        }

        for invalid in [
            "TK-é",
            "TK-e\u{301}",
            "TK-question?",
            "TK-star*",
            "TK-angle<",
            "TK-pipe|",
            "CON",
            "aux.txt",
            "COM1",
            "lpt9.log",
            ".hidden",
            "trailing.",
            "has space",
        ] {
            assert!(!is_safe_path_component(invalid), "accepted {invalid:?}");
        }
        assert!(!is_safe_path_component(&"a".repeat(241)));
    }
}
