//! Cold-start import progress (M8) — resumable `/flow-import` pipeline state.

use crate::config::{ensure_fixed_directory_chain, validate_fixed_directory_chain};
use crate::errors::{usage, Result};
use crate::knowledge::model::atomic_write;
use chrono::Local;
use serde_json::{json, Value};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

pub const IMPORT_STEPS: &[&str] = &["doc-collect", "codebase-profile", "knowledge-build", "done"];

const IMPORT_DIRECTORY: &str = "docs/knowledge-import";

fn import_path(root: &Path, create_directory: bool) -> Result<PathBuf> {
    let relative = Path::new(IMPORT_DIRECTORY);
    let directory = if create_directory {
        ensure_fixed_directory_chain(root, relative)?
    } else {
        let unchecked = root.join(relative);
        match std::fs::symlink_metadata(&unchecked) {
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return Err(usage(
                    "no import in progress; start one with `import init`.",
                ))
            }
            Err(error) => return Err(error.into()),
            Ok(_) => validate_fixed_directory_chain(root, relative)?,
        }
    };
    Ok(directory.join("import-state.json"))
}
fn now() -> String {
    Local::now().format("%Y-%m-%dT%H:%M:%S").to_string()
}

fn save(root: &Path, step: &str, done: &[String]) -> Result<()> {
    let path = import_path(root, true)?;
    let v = json!({"step": step, "done": done, "updated_at": now()});
    atomic_write(
        &path,
        serde_json::to_string_pretty(&v)
            .map_err(|error| usage(format!("failed to serialize import state: {error}")))?
            .as_bytes(),
    )
}

pub fn init_import(root: &Path) -> Result<Value> {
    let path = import_path(root, true)?;
    match std::fs::symlink_metadata(&path) {
        Ok(_) => {
            return Err(usage(
                "an import is already in progress or the state target is occupied; inspect it before using `import show`/`import advance`.",
            ))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    save(root, IMPORT_STEPS[0], &[])?;
    load_import(root)
}

pub fn load_import(root: &Path) -> Result<Value> {
    let path = import_path(root, false)?;
    let metadata = std::fs::symlink_metadata(&path).map_err(|error| {
        if error.kind() == ErrorKind::NotFound {
            usage("no import in progress; start one with `import init`.")
        } else {
            error.into()
        }
    })?;
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(usage(
            "import-state.json must be a regular non-symlink file inside the project",
        ));
    }
    let text = std::fs::read_to_string(&path)?;
    let state: Value = serde_json::from_str(&text)
        .map_err(|e| usage(format!("import-state.json corrupt: {e}")))?;
    let step = state.get("step").and_then(Value::as_str);
    let valid_done = state
        .get("done")
        .and_then(Value::as_array)
        .is_some_and(|items| items.iter().all(Value::is_string));
    if !step.is_some_and(|step| IMPORT_STEPS.contains(&step)) || !valid_done {
        return Err(usage(
            "import-state.json corrupt: expected a known step and a string-list done field",
        ));
    }
    Ok(state)
}

fn require_step_artifacts(root: &Path, step: &str) -> Result<()> {
    let directory = validate_fixed_directory_chain(root, Path::new(IMPORT_DIRECTORY))?;
    let required: &[&str] = match step {
        "doc-collect" => &["01-sources.md"],
        "codebase-profile" => &["02-profile.md"],
        "knowledge-build" => &["knowledge-candidates.json", "03-summary.md"],
        _ => &[],
    };
    for filename in required {
        let path = directory.join(filename);
        let valid = std::fs::symlink_metadata(&path)
            .map(|metadata| {
                metadata.is_file() && !metadata.file_type().is_symlink() && metadata.len() > 0
            })
            .unwrap_or(false);
        if !valid {
            return Err(usage(format!(
                "cannot advance import step {step}: required artifact {filename} is missing, empty, or not a regular file"
            )));
        }
    }
    Ok(())
}

pub fn advance_import(root: &Path) -> Result<Value> {
    let cur = load_import(root)?;
    let step = cur.get("step").and_then(|v| v.as_str()).unwrap_or("done");
    if step == "done" {
        return Err(usage("import already complete."));
    }
    require_step_artifacts(root, step)?;
    let idx = IMPORT_STEPS
        .iter()
        .position(|s| *s == step)
        .unwrap_or(IMPORT_STEPS.len() - 1);
    let mut done: Vec<String> = cur
        .get("done")
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default();
    done.push(step.to_string());
    save(root, IMPORT_STEPS[idx + 1], &done)?;
    load_import(root)
}
