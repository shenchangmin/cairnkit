//! The state machine (mirrors Python `cairnkit.state`).

use crate::config::{
    ensure_valid_run_id, init_state, initial_state, load_state, reserve_run_dir, save_state,
    Config, State,
};
use crate::errors::{usage, CairnError, Result};
use crate::{gate, stages};
use chrono::Local;
use std::path::{Path, PathBuf};

pub fn advance(state_path: &Path, config: &Config) -> Result<State> {
    let state = load_state(state_path)?;
    let current = state.stage.clone();
    let nxt = match stages::next_stage(&current, &state.path_mode) {
        Some(s) => s,
        None => {
            return Err(usage(format!(
                "{current} is the terminal stage; nothing to advance to."
            )))
        }
    };

    let result = gate::check(nxt, &state, config);
    if !result.ok {
        return Err(CairnError::Gate {
            message: result.message,
            missing: result.missing,
        });
    }

    let mut new = state.clone();
    new.history.push(current.clone());
    if let Some(produced) = stages::stage_artifact(&current) {
        let rel = config
            .run_dir(&new.run_id)
            .join(produced)
            .strip_prefix(&config.root)
            .map(|p| p.to_string_lossy().to_string())
            .unwrap_or_default();
        new.artifacts.insert(current.clone(), rel);
    }
    // entering a CLARIFY stage pauses for async approval
    new.pending_clarify = if stages::is_clarify(nxt) {
        let after = stages::next_stage(nxt, &new.path_mode).unwrap_or("DONE");
        Some(format!("Awaiting approval before {after}"))
    } else {
        None
    };
    new.stage = nxt.to_string();

    save_state(state_path, &new)?;
    Ok(new)
}

pub fn record_failure(state_path: &Path, stage: &str) -> Result<State> {
    if !stages::RETRY_STAGES.contains(&stage) {
        return Err(usage(format!(
            "{stage} is not a retryable verify stage {:?}.",
            stages::RETRY_STAGES
        )));
    }
    let state = load_state(state_path)?;
    let mut new = state.clone();
    let n = new.retries.entry(stage.to_string()).or_insert(0);
    *n += 1;
    let count = *n;
    new.blocked_reason = if count >= stages::RETRY_CAP {
        Some(format!(
            "{stage} failed {count} times (cap {})",
            stages::RETRY_CAP
        ))
    } else {
        None
    };
    save_state(state_path, &new)?;
    Ok(new)
}

pub fn set_path_mode(state_path: &Path, path_mode: &str) -> Result<State> {
    if !stages::is_valid_path_mode(path_mode) {
        return Err(usage(format!(
            "Unknown path mode {path_mode:?}. Valid: {:?}.",
            stages::PATH_MODES
        )));
    }
    let state = load_state(state_path)?;
    let new = state.with(|s| s.path_mode = path_mode.to_string());
    save_state(state_path, &new)?;
    Ok(new)
}

pub fn approve_clarify(state_path: &Path) -> Result<State> {
    let state = load_state(state_path)?;
    let new = state.with(|s| s.pending_clarify = None);
    save_state(state_path, &new)?;
    Ok(new)
}

pub fn set_stage(state_path: &Path, stage: &str) -> Result<State> {
    if !stages::is_valid_stage(stage) {
        return Err(usage(format!(
            "Unknown stage {stage:?}. Valid stages: {}.",
            stages::FULL_SEQUENCE.join(", ")
        )));
    }
    let state = load_state(state_path)?;
    let prev = state.stage.clone();
    let new = state.with(|s| {
        s.history.push(prev);
        s.stage = stage.to_string();
    });
    save_state(state_path, &new)?;
    Ok(new)
}

pub fn unblock(state_path: &Path) -> Result<State> {
    let state = load_state(state_path)?;
    let new = state.with(|s| {
        s.blocked_reason = None;
        s.retries.clear();
    });
    save_state(state_path, &new)?;
    Ok(new)
}

pub fn resume(state_path: &Path) -> Result<State> {
    load_state(state_path)
}

pub fn show(state_path: &Path) -> Result<State> {
    load_state(state_path)
}

pub fn is_paused(state: &State) -> bool {
    state.pending_clarify.is_some()
}

/// Archive an existing STATE non-destructively, then start a fresh run.
///
/// Returns `(fresh_state, Some(archive_path))` when an old STATE was archived,
/// or `(fresh_state, None)` when there was none. Refuses an in-progress run
/// (stage != "DONE") unless `force`. Never clobbers an archive target.
/// A corrupt STATE is archived (as `STATE.unknown.<TS>.yaml`) and reset without
/// `--force`, since its stage can't be read to apply the in-progress guard.
pub fn new_run(
    state_path: &Path,
    config: &Config,
    run_id: &str,
    force: bool,
) -> Result<(State, Option<PathBuf>)> {
    let archive_timestamp = Local::now().format("%Y%m%dT%H%M%S").to_string();
    new_run_at(state_path, config, run_id, force, &archive_timestamp)
}

fn new_run_at(
    state_path: &Path,
    config: &Config,
    run_id: &str,
    force: bool,
    archive_timestamp: &str,
) -> Result<(State, Option<PathBuf>)> {
    // Validate before any archive rename so invalid user input cannot move the current STATE.
    ensure_valid_run_id(run_id)?;
    if !state_path.exists() {
        return Ok((init_state(config, run_id)?, None));
    }
    match load_state(state_path) {
        Ok(old) if old.stage == "DONE" => {
            replace_run(state_path, config, run_id, &old.run_id, archive_timestamp)
        }
        Ok(old) => {
            if !force {
                return Err(usage(format!(
                    "run {:?} is in progress at {}; pass --force to reset.",
                    old.run_id, old.stage
                )));
            }
            replace_run(state_path, config, run_id, &old.run_id, archive_timestamp)
        }
        Err(CairnError::StateCorrupt(_)) => {
            // Do not block a fresh start on a corrupt file (product instruction).
            replace_run(state_path, config, run_id, "unknown", archive_timestamp)
        }
        Err(e) => Err(e),
    }
}

fn replace_run(
    state_path: &Path,
    config: &Config,
    run_id: &str,
    old_run_id: &str,
    archive_timestamp: &str,
) -> Result<(State, Option<PathBuf>)> {
    let fresh = initial_state(run_id)?;
    let run_dir = reserve_run_dir(config, run_id)?;
    let archive = match archive_state(state_path, old_run_id, archive_timestamp) {
        Ok(archive) => archive,
        Err(error) => {
            let _ = std::fs::remove_dir(&run_dir);
            return Err(error);
        }
    };
    if let Err(error) = save_state(state_path, &fresh) {
        let restored = link_then_unlink(&archive, state_path);
        let _ = std::fs::remove_dir(&run_dir);
        if let Err(restore_error) = restored {
            return Err(usage(format!(
                "failed to start new run: {}; previous STATE remains at {} because restoration also failed: {restore_error}",
                error.message(),
                archive.display()
            )));
        }
        return Err(error);
    }
    Ok((fresh, Some(archive)))
}

/// Rename an existing STATE.yaml to a colon-free, timestamped sibling. Never overwrites.
fn archive_state(state_path: &Path, old_run_id: &str, timestamp: &str) -> Result<PathBuf> {
    // `load_state` validates persisted run IDs before this path is constructed. The only
    // non-state sentinel supplied here is the fixed, safe string "unknown".
    let target = state_path.with_file_name(format!("STATE.{old_run_id}.{timestamp}.yaml"));
    match std::fs::symlink_metadata(state_path) {
        Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
            return Err(usage(format!(
                "STATE source {} must be a regular non-symlink file",
                state_path.display()
            )))
        }
        Ok(_) => {}
        Err(error) => return Err(error.into()),
    }
    if let Err(error) = link_then_unlink(state_path, &target) {
        if error.kind() == std::io::ErrorKind::AlreadyExists {
            return Err(usage(format!(
                "archive target {} already exists; not clobbering.",
                target.display()
            )));
        }
        return Err(error.into());
    }
    Ok(target)
}

fn link_then_unlink(source: &Path, destination: &Path) -> std::io::Result<()> {
    std::fs::hard_link(source, destination)?;
    if let Err(error) = std::fs::remove_file(source) {
        let _ = std::fs::remove_file(destination);
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Repo;
    use std::path::PathBuf;
    use tempfile::tempdir;

    fn test_config(root: &Path) -> Config {
        Config {
            project: "demo".to_string(),
            domain: None,
            repos: vec![Repo {
                name: "demo".to_string(),
                path: ".".to_string(),
            }],
            root: root.to_path_buf(),
            knowledge_root: root.join("kb"),
            knowledge_root_relative: PathBuf::from("kb"),
            knowledge_repo_url: None,
            knowledge_repo_local: None,
            notify_webhook_env: None,
        }
    }

    /// Seed a STATE.yaml at a given stage so new_run has something to archive.
    fn seed_state(config: &Config, run_id: &str, stage: &str) {
        let s = init_state_at(config, run_id, stage);
        save_state(&config.state_path(), &s).unwrap();
    }

    fn init_state_at(config: &Config, run_id: &str, stage: &str) -> State {
        crate::config::init_state(config, run_id)
            .unwrap()
            .with(|s| s.stage = stage.to_string())
    }

    fn archive_siblings(config: &Config) -> Vec<PathBuf> {
        let dir = config.state_path().parent().unwrap().to_path_buf();
        std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .map(|n| n.starts_with("STATE.") && n != "STATE.yaml")
                    .unwrap_or(false)
            })
            .collect()
    }

    #[test]
    fn new_run_fresh_when_no_state() {
        let d = tempdir().unwrap();
        let c = test_config(d.path());
        let (s, archived) = new_run(&c.state_path(), &c, "r1", false).unwrap();
        assert!(archived.is_none());
        assert_eq!(s.stage, "INIT");
        assert_eq!(s.run_id, "r1");
        assert!(c.state_path().exists());
    }

    #[test]
    fn new_run_archives_on_done() {
        let d = tempdir().unwrap();
        let c = test_config(d.path());
        seed_state(&c, "old", "DONE");
        let old_text = std::fs::read_to_string(c.state_path()).unwrap();

        let (s, archived) = new_run(&c.state_path(), &c, "r2", false).unwrap();

        let archive = archived.expect("an existing STATE must be archived");
        assert!(archive.exists());
        assert_eq!(std::fs::read_to_string(&archive).unwrap(), old_text);
        assert_eq!(s.stage, "INIT");
        assert_eq!(s.run_id, "r2");
        // fresh STATE.yaml exists and reads back as the new run.
        let reloaded = load_state(&c.state_path()).unwrap();
        assert_eq!(reloaded.run_id, "r2");
    }

    #[test]
    fn new_run_refuses_in_progress_without_force() {
        let d = tempdir().unwrap();
        let c = test_config(d.path());
        seed_state(&c, "old", "IMPLEMENT");
        let before = std::fs::read_to_string(c.state_path()).unwrap();

        let err = new_run(&c.state_path(), &c, "r2", false).unwrap_err();
        assert_eq!(err.code(), 2);
        // STATE untouched, no archive written.
        assert_eq!(std::fs::read_to_string(c.state_path()).unwrap(), before);
        assert!(archive_siblings(&c).is_empty());
    }

    #[test]
    fn new_run_force_resets_in_progress() {
        let d = tempdir().unwrap();
        let c = test_config(d.path());
        seed_state(&c, "old", "IMPLEMENT");

        let (s, archived) = new_run(&c.state_path(), &c, "r2", true).unwrap();
        assert!(archived.unwrap().exists());
        assert_eq!(s.stage, "INIT");
        assert_eq!(s.run_id, "r2");
    }

    #[test]
    fn new_run_archive_collision_errors() {
        let d = tempdir().unwrap();
        let c = test_config(d.path());
        seed_state(&c, "old", "DONE");
        let before = std::fs::read_to_string(c.state_path()).unwrap();

        // Inject a fixed timestamp so the collision cannot race a wall-clock second boundary.
        let ts = "20260728T120000";
        let target = c
            .state_path()
            .with_file_name(format!("STATE.old.{ts}.yaml"));
        std::fs::write(&target, "occupied").unwrap();

        let err = new_run_at(&c.state_path(), &c, "r2", false, ts).unwrap_err();
        assert_eq!(err.code(), 2);
        // Original STATE not renamed/lost; pre-existing archive not clobbered.
        assert_eq!(std::fs::read_to_string(c.state_path()).unwrap(), before);
        assert_eq!(std::fs::read_to_string(&target).unwrap(), "occupied");
    }

    #[cfg(unix)]
    #[test]
    fn new_run_archive_never_replaces_a_dangling_symlink() {
        use std::os::unix::fs::symlink;

        let d = tempdir().unwrap();
        let c = test_config(d.path());
        seed_state(&c, "old", "DONE");
        let before = std::fs::read_to_string(c.state_path()).unwrap();
        let ts = "20260728T120001";
        let target = c
            .state_path()
            .with_file_name(format!("STATE.old.{ts}.yaml"));
        symlink("missing-state", &target).unwrap();

        let err = new_run_at(&c.state_path(), &c, "r2", false, ts).unwrap_err();
        assert_eq!(err.code(), 2);
        assert_eq!(std::fs::read_to_string(c.state_path()).unwrap(), before);
        assert!(std::fs::symlink_metadata(target)
            .unwrap()
            .file_type()
            .is_symlink());
    }

    #[test]
    fn new_run_corrupt_state_archives_and_proceeds() {
        let d = tempdir().unwrap();
        let c = test_config(d.path());
        std::fs::create_dir_all(c.state_path().parent().unwrap()).unwrap();
        std::fs::write(c.state_path(), "this is not valid state yaml: [").unwrap();

        let (s, archived) = new_run(&c.state_path(), &c, "r2", false).unwrap();
        let archive = archived.expect("corrupt STATE must be archived, not blocked");
        assert!(archive.exists());
        assert!(archive
            .file_name()
            .unwrap()
            .to_str()
            .unwrap()
            .starts_with("STATE.unknown."));
        assert_eq!(s.stage, "INIT");
        assert_eq!(s.run_id, "r2");
    }
}
