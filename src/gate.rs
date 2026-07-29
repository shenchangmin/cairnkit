//! Stage admission gate (mirrors Python `cairnkit.gate`).
//!
//! `check(next_stage, state, config)` answers: may the run move current -> next_stage?
//! Path-mode agnostic: allowed only when not blocked, any CLARIFY pause is approved, and the
//! current stage's produced artifact exists and is non-empty.

use crate::config::{Config, State};
use crate::stages;

pub struct GateResult {
    pub ok: bool,
    pub stage: String,
    pub missing: Vec<String>,
    pub message: String,
}

pub fn check(next_stage: &str, state: &State, config: &Config) -> GateResult {
    let current = &state.stage;
    let ok = |msg: &str| GateResult {
        ok: true,
        stage: next_stage.to_string(),
        missing: vec![],
        message: msg.to_string(),
    };
    let fail = |msg: String, missing: Vec<String>| GateResult {
        ok: false,
        stage: next_stage.to_string(),
        missing,
        message: msg,
    };

    if let Some(reason) = &state.blocked_reason {
        return fail(format!("run is blocked: {reason}"), vec![]);
    }

    if current == "INIT" && next_stage == "INTENT_GATE" {
        if config.root.join("cairnkit.yaml").exists() {
            return ok("ok");
        }
        return fail(
            "cairnkit.yaml missing — use the team-init entrypoint first.".to_string(),
            vec!["cairnkit.yaml".to_string()],
        );
    }

    if stages::is_clarify(current) && state.pending_clarify.is_some() {
        return fail(
            format!(
                "CLARIFY not yet approved (pending: {}). Approve with `cairn state approve-clarify`.",
                state.pending_clarify.as_deref().unwrap_or("")
            ),
            vec![],
        );
    }

    if let Some(produced) = stages::stage_artifact(current) {
        let run_dir = match crate::config::validate_fixed_directory_chain(
            &config.root,
            std::path::Path::new("docs/workflows")
                .join(&state.run_id)
                .as_path(),
        ) {
            Ok(path) => path,
            Err(error) => {
                return fail(
                    format!(
                        "Cannot leave {current}: its run directory is missing or unsafe: {}",
                        error.message()
                    ),
                    vec![],
                )
            }
        };
        let path = run_dir.join(produced);
        let valid = std::fs::symlink_metadata(&path)
            .map(|metadata| {
                metadata.is_file() && !metadata.file_type().is_symlink() && metadata.len() > 0
            })
            .unwrap_or(false);
        if !valid {
            let rel = path
                .strip_prefix(&config.root)
                .unwrap_or(&path)
                .to_string_lossy()
                .to_string();
            return fail(
                format!("Cannot leave {current}: its artifact is missing/empty: {rel}"),
                vec![rel],
            );
        }
    }

    if current == "ARCHIVE" {
        let run_dir = match crate::config::validate_fixed_directory_chain(
            &config.root,
            std::path::Path::new("docs/workflows")
                .join(&state.run_id)
                .as_path(),
        ) {
            Ok(path) => path,
            Err(error) => {
                return fail(
                    format!(
                        "Cannot leave ARCHIVE: its run directory is missing or unsafe: {}",
                        error.message()
                    ),
                    vec![],
                )
            }
        };
        let path = run_dir.join(crate::knowledge::extract_gate::CANDIDATES_FILE);
        let rel = path
            .strip_prefix(&config.root)
            .unwrap_or(&path)
            .to_string_lossy()
            .to_string();
        let regular = std::fs::symlink_metadata(&path)
            .map(|metadata| metadata.is_file() && !metadata.file_type().is_symlink())
            .unwrap_or(false);
        if !regular {
            return fail(
                format!(
                    "Cannot leave ARCHIVE: required knowledge candidate list is not a regular file: {rel}"
                ),
                vec![rel],
            );
        }
        let text = match std::fs::read_to_string(&path) {
            Ok(text) => text,
            Err(_) => {
                return fail(
                    format!(
                        "Cannot leave ARCHIVE: required knowledge candidate list is missing/unreadable: {rel}"
                    ),
                    vec![rel],
                )
            }
        };
        let is_list = serde_json::from_str::<serde_json::Value>(&text)
            .map(|value| value.is_array())
            .unwrap_or(false);
        if !is_list {
            return fail(
                format!(
                    "Cannot leave ARCHIVE: {rel} must be a valid JSON list (use [] when nothing is durable)"
                ),
                vec![rel],
            );
        }
    }

    ok("ok")
}
