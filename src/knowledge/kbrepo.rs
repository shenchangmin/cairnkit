//! Cross-project knowledge Git repository (M7) — the moat itself. Git via subprocess.

use crate::config::is_safe_path_component;
use crate::errors::{usage, Result};
use crate::knowledge::index::{self, iter_entries};
use crate::knowledge::lifecycle;
use crate::knowledge::model::{
    atomic_write, ensure_regular_file_target, normalized_frontmatter, parse_entry, serialize_entry,
    Entry, Evidence, FileTransaction,
};
use crate::knowledge::schema;
use crate::knowledge::secrets::{
    contains_secret_pattern, contains_secret_pattern_after_escape_decode,
};
use chrono::{Local, NaiveDate};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

pub const LOG_FILE: &str = "log.md";
pub const CONFLICTS_DIR: &str = "contributions/conflicts";

#[allow(dead_code)] // contribution-flow API (tested; not yet CLI-wired)
const AUTO_MERGE: &[&str] = &["add", "evidence", "promote_verified"];
#[allow(dead_code)]
const NEEDS_REVIEW: &[&str] = &["conflict", "promote_proven", "team_convention"];

fn git_command(repo: &Path) -> Command {
    let mut command = Command::new("git");
    for variable in [
        "GIT_ALTERNATE_OBJECT_DIRECTORIES",
        "GIT_COMMON_DIR",
        "GIT_CONFIG",
        "GIT_CONFIG_COUNT",
        "GIT_CONFIG_GLOBAL",
        "GIT_CONFIG_NOSYSTEM",
        "GIT_CONFIG_PARAMETERS",
        "GIT_CONFIG_SYSTEM",
        "GIT_DIR",
        "GIT_GLOB_PATHSPECS",
        "GIT_GRAFT_FILE",
        "GIT_ICASE_PATHSPECS",
        "GIT_IMPLICIT_WORK_TREE",
        "GIT_INDEX_FILE",
        "GIT_INTERNAL_SUPER_PREFIX",
        "GIT_LITERAL_PATHSPECS",
        "GIT_NAMESPACE",
        "GIT_NOGLOB_PATHSPECS",
        "GIT_OBJECT_DIRECTORY",
        "GIT_PREFIX",
        "GIT_QUARANTINE_PATH",
        "GIT_REPLACE_REF_BASE",
        "GIT_SHALLOW_FILE",
        "GIT_WORK_TREE",
    ] {
        command.env_remove(variable);
    }
    command
        .env("GIT_NO_REPLACE_OBJECTS", "1")
        .env("GIT_LITERAL_PATHSPECS", "1")
        .arg("-c")
        .arg("core.hooksPath=/dev/null")
        .arg("-c")
        .arg("core.fsmonitor=false")
        .arg("-c")
        .arg("push.followTags=false")
        .arg("-c")
        .arg("commit.gpgSign=false")
        .arg("-C")
        .arg(repo);
    command
}

fn git_error(args: &[&str], stderr: &[u8]) -> crate::errors::CairnError {
    let operation = args.first().copied().unwrap_or("operation");
    let detail = String::from_utf8_lossy(stderr);
    let detail = if matches!(operation, "ls-remote" | "fetch" | "pull" | "push") {
        "remote details redacted".to_string()
    } else if contains_secret_pattern(&detail) {
        "details redacted because they may contain credential material".to_string()
    } else {
        detail.trim().to_string()
    };
    usage(format!("git {operation} failed: {detail}"))
}

fn git_output(repo: &Path, args: &[&str]) -> Result<Output> {
    let out = git_command(repo)
        .args(args)
        .output()
        .map_err(|e| usage(format!("failed to run git: {e}")))?;
    if !out.status.success() {
        return Err(git_error(args, &out.stderr));
    }
    Ok(out)
}

fn git_optional(repo: &Path, args: &[&str]) -> Result<Option<Output>> {
    let out = git_command(repo)
        .args(args)
        .output()
        .map_err(|e| usage(format!("failed to run git: {e}")))?;
    if out.status.success() {
        Ok(Some(out))
    } else if out.status.code() == Some(1) {
        Ok(None)
    } else {
        Err(git_error(args, &out.stderr))
    }
}

pub fn git(repo: &Path, args: &[&str]) -> Result<String> {
    let out = git_output(repo, args)?;
    Ok(String::from_utf8_lossy(&out.stdout).trim().to_string())
}

fn validate_git_checkout(path: &Path) -> Result<PathBuf> {
    let root = std::fs::canonicalize(path).map_err(|error| {
        usage(format!(
            "cannot resolve shared knowledge repository {}: {error}",
            path.display()
        ))
    })?;
    match std::fs::symlink_metadata(root.join(".git")) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(usage(format!(
                "shared knowledge repository {} has a forbidden .git symlink",
                root.display()
            )))
        }
        Ok(metadata) if !metadata.is_dir() => {
            return Err(usage(format!(
                "shared knowledge repository {} must own a .git directory; linked worktrees and gitdir indirection are not supported",
                root.display()
            )))
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(usage(format!(
                "shared knowledge repository {} is not initialized; run `cairn --root . kbrepo init` first",
                root.display()
            )))
        }
        Err(error) => {
            return Err(usage(format!(
                "cannot inspect Git metadata in {}: {error}",
                root.display()
            )))
        }
    }
    if git(&root, &["rev-parse", "--is-inside-work-tree"])? != "true" {
        return Err(usage(format!(
            "shared knowledge repository {} is not a Git working tree",
            root.display()
        )));
    }
    let top_level = git(&root, &["rev-parse", "--show-toplevel"])?;
    let top_level = std::fs::canonicalize(&top_level).map_err(|error| {
        usage(format!(
            "cannot resolve Git top-level path {top_level:?}: {error}"
        ))
    })?;
    if top_level != root {
        return Err(usage(format!(
            "configured shared knowledge path {} is not the Git checkout root {}",
            root.display(),
            top_level.display()
        )));
    }
    Ok(root)
}

pub fn is_git_repo(path: &Path) -> bool {
    validate_git_checkout(path).is_ok()
}

pub fn init_repo(repo: &Path) -> Result<()> {
    std::fs::create_dir_all(repo)?;
    let has_git_metadata = match std::fs::symlink_metadata(repo.join(".git")) {
        Ok(_) => true,
        Err(error) if error.kind() == ErrorKind::NotFound => false,
        Err(error) => {
            return Err(usage(format!(
                "cannot inspect Git metadata in {}: {error}",
                repo.display()
            )))
        }
    };
    if !has_git_metadata {
        git(repo, &["init", "-q"])?;
    }
    let repo = safe_repository_root(repo)?;
    for sub in ["tech-wiki", "biz-wiki", "team-conventions", CONFLICTS_DIR] {
        std::fs::create_dir_all(repo.join(sub))?;
    }
    let log = repo.join(LOG_FILE);
    if log.exists() {
        ensure_regular_file_target(&log)?;
    } else {
        atomic_write(&log, b"# Knowledge contribution log (append-only)\n")?;
    }
    Ok(())
}

pub fn pull(repo: &Path) -> Result<Value> {
    let repo = safe_repository_root(repo)?;
    pull_from_local_tracking(&repo, "no remote configured (local-only mode)")
}

fn pull_for_sync(repo: &Path) -> Result<Value> {
    pull_from_local_tracking(repo, "no remote configured (local checkout only)")
}

fn pull_from_local_tracking(repo: &Path, no_remote_reason: &str) -> Result<Value> {
    let Some(target) = resolve_pull_target(repo)? else {
        validate_sync_checkout(repo)?;
        return Ok(json!({"pulled": false, "reason": no_remote_reason}));
    };
    git(
        repo,
        &[
            "pull",
            "--ff-only",
            "--no-rebase",
            "--no-tags",
            "--no-recurse-submodules",
            "--",
            target.fetch_url.as_str(),
            target.remote_ref.as_str(),
        ],
    )?;
    let repo = safe_repository_root(repo)?;
    validate_sync_checkout(&repo)?;
    Ok(json!({"pulled": true, "detail": "fast-forward completed"}))
}

fn reject_symlinks_recursively(path: &Path) -> Result<()> {
    let metadata = match std::fs::symlink_metadata(path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => {
            return Err(usage(format!(
                "cannot inspect shared knowledge path {}: {error}",
                path.display()
            )))
        }
    };
    if metadata.file_type().is_symlink() {
        return Err(usage(format!(
            "shared knowledge repository contains a forbidden symlink at {}",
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

fn safe_repository_root(repo: &Path) -> Result<PathBuf> {
    let root = validate_git_checkout(repo)?;
    for entry in std::fs::read_dir(&root)? {
        let entry = entry?;
        if entry.file_name() == ".git" {
            continue;
        }
        reject_symlinks_recursively(&entry.path())?;
    }
    Ok(root)
}

fn is_wiki_entry_path(relative: &Path) -> bool {
    let components = relative.components().collect::<Vec<_>>();
    matches!(
        components.first(),
        Some(std::path::Component::Normal(name)) if *name == "tech-wiki" || *name == "biz-wiki"
    ) && relative
        .file_name()
        .is_some_and(|name| name != "catalog.md")
}

fn decoded_yaml_contains_secret(text: &str) -> Result<bool> {
    if contains_secret_pattern_after_escape_decode(text) {
        return Ok(true);
    }
    if text.starts_with("---\n") {
        if let Ok(normalized) = normalized_frontmatter(text) {
            return Ok(contains_secret_pattern(&normalized));
        }
    }
    let value = match serde_yaml::from_str::<serde_yaml::Value>(text) {
        Ok(value) => value,
        Err(_) => return Ok(false),
    };
    let normalized = serde_yaml::to_string(&value)
        .map_err(|_| usage("YAML content cannot be normalized safely"))?;
    Ok(contains_secret_pattern(&normalized))
}

fn validate_sync_checkout(repo: &Path) -> Result<()> {
    match std::fs::symlink_metadata(repo) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => {}
        Ok(_) => {
            return Err(usage(
                "knowledge sync root must be a regular non-symlink directory",
            ))
        }
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()),
        Err(error) => return Err(error.into()),
    }

    fn visit(
        repo: &Path,
        current: &Path,
        portable_paths: &mut BTreeMap<String, String>,
    ) -> Result<()> {
        for item in std::fs::read_dir(current)? {
            let path = item?.path();
            if path == repo.join(".git") {
                continue;
            }
            let metadata = std::fs::symlink_metadata(&path)?;
            if metadata.file_type().is_symlink() {
                return Err(usage(
                    "shared knowledge checkout contains a forbidden symlink",
                ));
            }
            if metadata.is_dir() {
                visit(repo, &path, portable_paths)?;
                continue;
            }
            if !metadata.is_file() {
                return Err(usage(
                    "shared knowledge checkout contains a non-regular filesystem entry",
                ));
            }
            let relative = path
                .strip_prefix(repo)
                .map_err(|_| usage("shared knowledge checkout scan escaped the repository root"))?;
            if !allowed_publish_path(relative) {
                continue;
            }
            register_portable_publish_path(portable_paths, relative)?;
            let relative_text = relative.to_str().ok_or_else(|| {
                usage("shared knowledge checkout contains a non-UTF-8 knowledge path")
            })?;
            if contains_secret_pattern(relative_text) {
                return Err(usage(
                    "shared knowledge checkout contains possible credential material in a path; operation aborted without printing the value",
                ));
            }
            let text = std::fs::read_to_string(&path).map_err(|_| {
                usage("shared knowledge checkout contains non-UTF-8 knowledge content")
            })?;
            let decoded_secret = decoded_yaml_contains_secret(&text)?;
            if is_wiki_entry_path(relative) {
                let normalized = normalized_frontmatter(&text).map_err(|_| {
                    usage("shared knowledge checkout contains invalid entry frontmatter")
                })?;
                if contains_secret_pattern(&text)
                    || decoded_secret
                    || contains_secret_pattern(&normalized)
                {
                    let identifier = parse_entry(&text, None)
                        .ok()
                        .map(|entry| identifier_label(&entry.id).to_string())
                        .unwrap_or_else(|| "<unknown entry>".to_string());
                    return Err(usage(format!(
                        "knowledge entry {identifier} in the checkout contains possible credential material; operation aborted without printing the value"
                    )));
                }
            } else if contains_secret_pattern(&text) || decoded_secret {
                return Err(usage(
                    "shared knowledge checkout contains possible credential material; operation aborted without printing the value",
                ));
            }
        }
        Ok(())
    }

    visit(repo, repo, &mut BTreeMap::new())
}

fn validate_checkout_portability(repo: &Path) -> Result<()> {
    fn visit(
        repo: &Path,
        current: &Path,
        portable_paths: &mut BTreeMap<String, String>,
    ) -> Result<()> {
        for item in std::fs::read_dir(current)? {
            let path = item?.path();
            if path == repo.join(".git") {
                continue;
            }
            let metadata = std::fs::symlink_metadata(&path)?;
            if metadata.file_type().is_symlink() {
                return Err(usage("knowledge checkout contains a forbidden symlink"));
            }
            if metadata.is_dir() {
                visit(repo, &path, portable_paths)?;
            } else if metadata.is_file() {
                let relative = path
                    .strip_prefix(repo)
                    .map_err(|_| usage("knowledge path escaped the checkout root"))?;
                if allowed_publish_path(relative) {
                    register_portable_publish_path(portable_paths, relative)?;
                }
            } else {
                return Err(usage(
                    "knowledge checkout contains a non-regular filesystem entry",
                ));
            }
        }
        Ok(())
    }

    visit(repo, repo, &mut BTreeMap::new())
}

fn entry_relative_path(entry: &Entry) -> Result<PathBuf> {
    schema::validate(entry)?;
    let filename = format!("{}.md", entry.id);
    if entry.category == "biz" {
        let domain = entry
            .domain
            .as_deref()
            .ok_or_else(|| usage(format!("{}: biz knowledge requires a domain", entry.id)))?;
        Ok(PathBuf::from("biz-wiki").join(domain).join(filename))
    } else {
        Ok(PathBuf::from("tech-wiki").join(filename))
    }
}

fn contains_possible_secret(entry: &Entry) -> bool {
    contains_secret_pattern(&serialize_entry(entry))
}

fn identifier_label(identifier: &str) -> &str {
    if contains_secret_pattern(identifier) {
        "<redacted identifier>"
    } else {
        identifier
    }
}

fn include_all_entries(_: &Entry) -> bool {
    true
}

fn include_shared_entries_for_project(entry: &Entry) -> bool {
    matches!(entry.layer.as_str(), "L1" | "L2" | "L0-T")
}

fn include_project_entries_for_shared(entry: &Entry) -> bool {
    entry.layer != "L0-P"
}

fn validated_entries(
    root: &Path,
    label: &str,
    include: fn(&Entry) -> bool,
) -> Result<BTreeMap<String, Entry>> {
    let mut by_id = BTreeMap::new();
    let mut portable_ids = BTreeMap::new();
    for entry in iter_entries(root) {
        if contains_possible_secret(&entry) {
            return Err(usage(format!(
                "knowledge entry {} in {label} contains possible credential material; sync aborted without printing or copying the value",
                identifier_label(&entry.id)
            )));
        }
        entry_relative_path(&entry)?;
        if !include(&entry) {
            continue;
        }
        let id = entry.id.clone();
        let portable_id = id.to_ascii_lowercase();
        if portable_ids
            .insert(portable_id, id.clone())
            .is_some_and(|existing| existing != id)
        {
            return Err(usage(format!(
                "knowledge IDs in {label} contain a portable path collision; sync aborted"
            )));
        }
        if by_id.insert(id.clone(), entry).is_some() {
            return Err(usage(format!(
                "duplicate knowledge id {id} in {label}; sync aborted"
            )));
        }
    }
    Ok(by_id)
}

fn same_knowledge_content(left: &Entry, right: &Entry) -> bool {
    left.id == right.id
        && left.title == right.title
        && left.category == right.category
        && left.domain == right.domain
        && left.kind == right.kind
        && left.guideline_polarity == right.guideline_polarity
        && left.knowledge_class == right.knowledge_class
        && left.tags == right.tags
        && left.applicable_phases == right.applicable_phases
        && left.body == right.body
}

fn union_strings(left: &[String], right: &[String]) -> Vec<String> {
    left.iter()
        .chain(right)
        .cloned()
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

#[derive(Clone, Copy)]
enum SharedSide {
    Source,
    Destination,
}

fn reviewed_layer(entry: &Entry) -> Option<&'static str> {
    match entry.category.as_str() {
        "tech" => Some("L1"),
        "biz" => Some("L2"),
        _ => None,
    }
}

fn shared_layer_is_authoritative(shared: &Entry, project: &Entry, shared_side: SharedSide) -> bool {
    if matches!(shared_side, SharedSide::Source) {
        return true;
    }
    if shared.layer == project.layer {
        return true;
    }
    project.layer == "L3"
        && (shared.layer == "L0-T" || reviewed_layer(shared) == Some(shared.layer.as_str()))
        && project_history_is_safe_request(shared, project)
}

fn lifecycle_request_event(event: &serde_yaml::Value) -> bool {
    let Some(mapping) = event.as_mapping() else {
        return false;
    };
    let field = |key: &str| {
        mapping
            .get(serde_yaml::Value::String(key.to_string()))
            .and_then(serde_yaml::Value::as_str)
    };
    matches!(field("update_type"), Some("promote" | "decay"))
        && field("by") == Some("system")
        && field("date")
            .and_then(|date| NaiveDate::parse_from_str(date, "%Y-%m-%d").ok())
            .is_some()
}

fn project_history_is_safe_request(shared: &Entry, project: &Entry) -> bool {
    let common_prefix = shared
        .history
        .iter()
        .zip(project.history.iter())
        .take_while(|(shared_event, project_event)| shared_event == project_event)
        .count();
    project.history[common_prefix..]
        .iter()
        .all(lifecycle_request_event)
}

fn constrained_project_evidence(shared: &Entry, project: &Entry, project_name: &str) -> Evidence {
    let current_project_is_attributed = project
        .evidence
        .projects
        .iter()
        .any(|candidate| candidate == project_name);
    let mut projects = shared.evidence.projects.clone();
    if current_project_is_attributed && !projects.iter().any(|candidate| candidate == project_name)
    {
        projects.push(project_name.to_string());
        projects.sort();
    }
    Evidence {
        contributors: union_strings(
            &shared.evidence.contributors,
            &project.evidence.contributors,
        ),
        sources: union_strings(&shared.evidence.sources, &project.evidence.sources),
        projects,
        last_referenced: if current_project_is_attributed {
            shared
                .evidence
                .last_referenced
                .iter()
                .chain(project.evidence.last_referenced.iter())
                .max()
                .cloned()
        } else {
            shared.evidence.last_referenced.clone()
        },
        ref_count: if current_project_is_attributed {
            shared.evidence.ref_count.max(project.evidence.ref_count)
        } else {
            shared.evidence.ref_count
        },
    }
}

fn apply_requested_maturity(
    shared: &Entry,
    requested_maturity: &str,
    evidence: &Evidence,
) -> Option<Entry> {
    let maturity_rank = |maturity: &str| match maturity {
        "draft" => Some(0),
        "verified" => Some(1),
        "proven" => Some(2),
        _ => None,
    };
    let requested_rank = maturity_rank(requested_maturity)?;
    let mut candidate = shared.clone();
    candidate.evidence = evidence.clone();
    let current_rank = maturity_rank(&candidate.maturity)?;
    if requested_rank == current_rank {
        return Some(candidate);
    }
    for _ in 0..2 {
        let before = candidate.maturity.clone();
        candidate = if requested_rank > current_rank {
            lifecycle::promote(&candidate, None)
        } else {
            lifecycle::decay(&candidate, None)
        };
        if candidate.maturity == before || candidate.maturity == requested_maturity {
            break;
        }
    }
    (candidate.maturity == requested_maturity).then_some(candidate)
}

fn history_is_prefix(prefix: &[serde_yaml::Value], history: &[serde_yaml::Value]) -> bool {
    prefix.len() <= history.len()
        && prefix
            .iter()
            .zip(history.iter())
            .all(|(left, right)| left == right)
}

fn merged_metadata(
    source: &Entry,
    destination: &Entry,
    shared_side: SharedSide,
    project_name: Option<&str>,
) -> Option<Entry> {
    let (shared, project) = match shared_side {
        SharedSide::Source => (source, destination),
        SharedSide::Destination => (destination, source),
    };
    if !shared_layer_is_authoritative(shared, project, shared_side) {
        return None;
    }
    let evidence = constrained_project_evidence(shared, project, project_name?);
    let requested_maturity = if project.maturity != shared.maturity
        && history_is_prefix(&project.history, &shared.history)
    {
        shared.maturity.as_str()
    } else {
        project.maturity.as_str()
    };
    apply_requested_maturity(shared, requested_maturity, &evidence)
}

struct BridgePlan {
    copies: Vec<(String, PathBuf, Entry)>,
    merges: Vec<(String, PathBuf, Entry)>,
    unchanged: Vec<String>,
    conflicts: Vec<(String, Entry)>,
}

fn plan_bridge(
    source_root: &Path,
    destination_root: &Path,
    include_source: fn(&Entry) -> bool,
    shared_side: SharedSide,
    new_entries_require_l3: bool,
    project_name: Option<&str>,
) -> Result<BridgePlan> {
    let source = validated_entries(source_root, "sync source", include_source)?;
    let destination = validated_entries(destination_root, "sync destination", include_all_entries)?;
    let mut plan = BridgePlan {
        copies: Vec::new(),
        merges: Vec::new(),
        unchanged: Vec::new(),
        conflicts: Vec::new(),
    };
    for (id, entry) in source {
        match destination.get(&id) {
            None => {
                if new_entries_require_l3 && (entry.layer != "L3" || entry.maturity != "draft") {
                    return Err(usage(format!(
                        "new knowledge entry {id} must enter the shared repository at L3 with draft maturity and be explicitly promoted after review"
                    )));
                }
                let mut admitted = entry;
                if new_entries_require_l3 {
                    let project_name = project_name.ok_or_else(|| {
                        usage("shared contribution admission requires the current project identity")
                    })?;
                    let has_current_project = admitted
                        .evidence
                        .projects
                        .iter()
                        .any(|project| project == project_name);
                    admitted.evidence.projects = if has_current_project {
                        vec![project_name.to_string()]
                    } else {
                        admitted.evidence.ref_count = 0;
                        admitted.evidence.last_referenced = None;
                        Vec::new()
                    };
                    admitted
                        .history
                        .retain(|event| !lifecycle_request_event(event));
                }
                let path = destination_root.join(entry_relative_path(&admitted)?);
                if path.exists() {
                    plan.conflicts.push((id, admitted));
                } else {
                    plan.copies.push((id, path, admitted));
                }
            }
            Some(existing) if same_knowledge_content(&entry, existing) => {
                match merged_metadata(&entry, existing, shared_side, project_name) {
                    Some(merged) if serialize_entry(&merged) == serialize_entry(existing) => {
                        plan.unchanged.push(id);
                    }
                    Some(merged) => {
                        let path = existing.path.clone().ok_or_else(|| {
                            usage(format!("knowledge entry {id} has no destination path"))
                        })?;
                        plan.merges.push((id, path, merged));
                    }
                    None => plan.conflicts.push((id, entry)),
                }
            }
            Some(_) => plan.conflicts.push((id, entry)),
        }
    }
    Ok(plan)
}

fn apply_copies_and_merges(
    plan: &BridgePlan,
    transaction: &mut FileTransaction,
) -> Result<(Vec<String>, Vec<String>)> {
    let mut copied = Vec::new();
    let mut merged = Vec::new();
    for (id, path, entry) in &plan.copies {
        transaction.write_entry(path, entry)?;
        copied.push(id.clone());
    }
    for (id, path, entry) in &plan.merges {
        transaction.write_entry(path, entry)?;
        merged.push(id.clone());
    }
    Ok((copied, merged))
}

/// Pull an explicitly configured shared checkout, then hydrate project-local knowledge.
pub fn sync_in(repo: &Path, local_root: &Path, project_name: &str) -> Result<Value> {
    let repo = safe_repository_root(repo)?;
    let pull = pull_for_sync(&repo)?;
    let repo = safe_repository_root(&repo)?;
    validate_sync_checkout(&repo)?;
    validate_sync_checkout(local_root)?;
    let plan = plan_bridge(
        &repo,
        local_root,
        include_shared_entries_for_project,
        SharedSide::Source,
        false,
        Some(project_name),
    )?;
    if !plan.conflicts.is_empty() {
        let ids = plan
            .conflicts
            .iter()
            .map(|(id, _)| id.as_str())
            .collect::<Vec<_>>()
            .join(", ");
        return Err(usage(format!(
            "shared knowledge conflicts with project-local entries: {ids}; sync-in made no project knowledge changes"
        )));
    }
    let mut transaction = FileTransaction::new();
    let result = (|| -> Result<Value> {
        let (copied, merged) = apply_copies_and_merges(&plan, &mut transaction)?;
        Ok(json!({
            "configured": true,
            "pull": pull,
            "copied": copied,
            "merged": merged,
            "unchanged": plan.unchanged,
            "conflicts": [],
        }))
    })();
    transaction.finish(result)
}

/// Contribute local knowledge to the shared checkout without committing or pushing Git state.
pub fn sync_out(repo: &Path, local_root: &Path, project_name: &str) -> Result<Value> {
    let repo = safe_repository_root(repo)?;
    validate_sync_checkout(&repo)?;
    validate_sync_checkout(local_root)?;
    let plan = plan_bridge(
        local_root,
        &repo,
        include_project_entries_for_shared,
        SharedSide::Destination,
        true,
        Some(project_name),
    )?;
    let mut transaction = FileTransaction::new();
    let result = (|| -> Result<Value> {
        let (copied, merged) = apply_copies_and_merges(&plan, &mut transaction)?;
        let mut conflicts = Vec::new();
        let mut staged = Vec::new();
        for (id, entry) in &plan.conflicts {
            let path = stage_conflict_in_transaction(
                &repo,
                id,
                &serialize_entry(entry),
                None,
                &mut transaction,
            )?;
            conflicts.push(id.clone());
            staged.push(
                path.strip_prefix(&repo)
                    .unwrap_or(&path)
                    .to_string_lossy()
                    .to_string(),
            );
        }
        index::build_index_in_transaction(&repo, &mut transaction)?;
        Ok(json!({
            "configured": true,
            "copied": copied,
            "merged": merged,
            "unchanged": plan.unchanged,
            "conflicts": conflicts,
            "staged_conflicts": staged,
            "committed": false,
            "pushed": false,
            "note": "shared checkout updated locally; commit/push require a separate explicit knowledge sync request",
        }))
    })();
    transaction.finish(result)
}

fn dirty_paths(repo: &Path) -> Result<Vec<String>> {
    let output = git_output(
        repo,
        &["status", "--porcelain=v1", "-z", "--untracked-files=all"],
    )?;
    let records = output.stdout.split(|byte| *byte == 0).collect::<Vec<_>>();
    let mut paths = BTreeSet::new();
    let mut index = 0;
    while index < records.len() {
        let record = records[index];
        if record.is_empty() {
            index += 1;
            continue;
        }
        if record.len() < 4 || record[2] != b' ' {
            return Err(usage("git status returned an unsupported porcelain record"));
        }
        let status = &record[..2];
        let path = std::str::from_utf8(&record[3..])
            .map_err(|_| usage("knowledge checkout contains a non-UTF-8 dirty path"))?;
        paths.insert(path.to_string());
        if status.iter().any(|code| matches!(code, b'R' | b'C')) {
            index += 1;
            let source = records
                .get(index)
                .filter(|record| !record.is_empty())
                .ok_or_else(|| usage("git status returned an incomplete rename/copy record"))?;
            let source = std::str::from_utf8(source)
                .map_err(|_| usage("knowledge checkout contains a non-UTF-8 dirty path"))?;
            paths.insert(source.to_string());
        }
        index += 1;
    }
    Ok(paths.into_iter().collect())
}

fn allowed_publish_path(path: &Path) -> bool {
    if path.is_absolute()
        || path
            .components()
            .any(|component| !matches!(component, std::path::Component::Normal(_)))
    {
        return false;
    }
    let components = path
        .components()
        .filter_map(|component| match component {
            std::path::Component::Normal(name) => Some(name),
            _ => None,
        })
        .collect::<Vec<_>>();
    if components.len() == 1
        && matches!(
            components[0].to_str(),
            Some(LOG_FILE | "knowledge-catalog.md")
        )
    {
        return true;
    }
    let in_allowed_tree = matches!(
        components.first().and_then(|component| component.to_str()),
        Some("tech-wiki" | "biz-wiki" | "team-conventions")
    ) || (components.first().and_then(|component| component.to_str())
        == Some("contributions")
        && components.get(1).and_then(|component| component.to_str()) == Some("conflicts"));
    in_allowed_tree && path.extension().is_some_and(|extension| extension == "md")
}

fn register_portable_publish_path(
    registry: &mut BTreeMap<String, String>,
    relative: &Path,
) -> Result<()> {
    let mut exact = Vec::new();
    let mut folded = Vec::new();
    for component in relative.components() {
        let std::path::Component::Normal(component) = component else {
            return Err(usage("knowledge path is not a portable relative path"));
        };
        let component = component
            .to_str()
            .ok_or_else(|| usage("knowledge path contains a non-UTF-8 component"))?;
        if !is_safe_path_component(component) {
            return Err(usage(
                "knowledge path contains a non-portable filesystem component",
            ));
        }
        exact.push(component);
        folded.push(component.to_ascii_lowercase());
        let exact_prefix = exact.join("/");
        let folded_prefix = folded.join("/");
        match registry.get(&folded_prefix) {
            Some(existing) if existing != &exact_prefix => {
                return Err(usage(
                    "knowledge repository contains a portable path collision",
                ))
            }
            Some(_) => {}
            None => {
                registry.insert(folded_prefix, exact_prefix);
            }
        }
    }
    Ok(())
}

fn publish_path_label(path: &Path) -> String {
    let text = path.to_string_lossy();
    if contains_secret_pattern(&text) {
        "<redacted knowledge path>".to_string()
    } else {
        text.to_string()
    }
}

fn validate_publish_text(relative: &Path, text: &str, source: &str) -> Result<()> {
    let label = publish_path_label(relative);
    if contains_secret_pattern(text) {
        return Err(usage(format!(
            "{source} contains possible credential material at {label}; push aborted without printing the value"
        )));
    }
    if decoded_yaml_contains_secret(text)? {
        return Err(usage(format!(
            "{source} decoded YAML content at {label} contains possible credential material; push aborted without printing the value"
        )));
    }

    if is_wiki_entry_path(relative) {
        let normalized = normalized_frontmatter(text).map_err(|_| {
            usage(format!(
                "{source} knowledge path {label} has frontmatter that cannot be decoded safely"
            ))
        })?;
        if contains_secret_pattern(&normalized) {
            return Err(usage(format!(
                "{source} decoded knowledge entry at {label} contains possible credential material; push aborted without printing the value"
            )));
        }
        let entry = parse_entry(text, None).map_err(|error| {
            usage(format!(
                "{source} knowledge path {label} is not a valid entry: {}",
                error.message()
            ))
        })?;
        if contains_possible_secret(&entry) {
            return Err(usage(format!(
                "{source} decoded knowledge entry at {label} contains possible credential material; push aborted without printing the value"
            )));
        }
        schema::validate(&entry)?;
        let expected = entry_relative_path(&entry)?;
        if expected != relative {
            return Err(usage(format!(
                "knowledge entry {} is stored at non-canonical {source} path {label}",
                entry.id
            )));
        }
    }
    Ok(())
}

fn validate_publish_file(repo: &Path, relative: &Path) -> Result<()> {
    let label = publish_path_label(relative);
    if !allowed_publish_path(relative) {
        return Err(usage(format!(
            "knowledge checkout has a dirty path outside allowed knowledge paths: {label}"
        )));
    }
    if contains_secret_pattern(&relative.to_string_lossy()) {
        return Err(usage(
            "knowledge checkout has possible credential material in a dirty path; push aborted without printing the value",
        ));
    }
    let path = repo.join(relative);
    let metadata = match std::fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(()), // tracked deletion
        Err(error) => {
            return Err(usage(format!(
                "cannot inspect knowledge publish path {label}: {error}"
            )))
        }
    };
    if metadata.file_type().is_symlink() || !metadata.is_file() {
        return Err(usage(format!(
            "refusing to publish non-regular knowledge path {label}"
        )));
    }
    let text = std::fs::read_to_string(&path).map_err(|_| {
        usage(format!(
            "knowledge publish path {label} is not UTF-8 text and cannot be scanned safely"
        ))
    })?;
    validate_publish_text(relative, &text, "working tree")
}

fn optional_git_text(repo: &Path, args: &[&str]) -> Result<Option<String>> {
    git_optional(repo, args).map(|output| {
        output.map(|output| String::from_utf8_lossy(&output.stdout).trim().to_string())
    })
}

struct PushTarget {
    push_url: String,
    remote_ref: String,
}

struct PullTarget {
    fetch_url: String,
    remote_ref: String,
}

fn git_config_values(repo: &Path, key: &str) -> Result<Vec<String>> {
    let Some(output) = git_optional(repo, &["config", "--local", "--null", "--get-all", key])?
    else {
        return Ok(Vec::new());
    };
    output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .map(|record| {
            let value = std::str::from_utf8(record)
                .map_err(|_| usage("Git remote configuration contains a non-UTF-8 value"))?;
            if value.chars().any(char::is_control) {
                return Err(usage(
                    "Git remote configuration contains a control character and cannot be published safely",
                ));
            }
            Ok(value.to_string())
        })
        .collect()
}

fn local_remote_names(repo: &Path) -> Result<Vec<String>> {
    let Some(output) = git_optional(
        repo,
        &["config", "--local", "--null", "--get-regexp", "^remote\\."],
    )?
    else {
        return Ok(Vec::new());
    };
    let mut remotes = BTreeSet::new();
    for record in output.stdout.split(|byte| *byte == 0) {
        if record.is_empty() {
            continue;
        }
        let separator = record
            .iter()
            .position(|byte| *byte == b'\n')
            .ok_or_else(|| usage("local Git remote configuration is malformed"))?;
        let key = std::str::from_utf8(&record[..separator])
            .map_err(|_| usage("local Git remote configuration contains a non-UTF-8 key"))?;
        let lower_key = key.to_ascii_lowercase();
        let suffix = if lower_key.ends_with(".pushurl") {
            ".pushurl"
        } else if lower_key.ends_with(".url") {
            ".url"
        } else {
            continue;
        };
        let name = &key["remote.".len()..key.len() - suffix.len()];
        if name.is_empty() || name.chars().any(char::is_control) {
            return Err(usage("local Git remote name is unsafe"));
        }
        remotes.insert(name.to_string());
    }
    Ok(remotes.into_iter().collect())
}

fn ensure_url_is_not_rewritten(repo: &Path, url: &str, for_push: bool) -> Result<()> {
    let Some(output) = git_optional(repo, &["config", "--null", "--get-regexp", "^url\\."])? else {
        return Ok(());
    };
    for record in output.stdout.split(|byte| *byte == 0) {
        if record.is_empty() {
            continue;
        }
        let key = record
            .split(|byte| *byte == b'\n')
            .next()
            .ok_or_else(|| usage("Git URL configuration returned malformed metadata"))?;
        let key = std::str::from_utf8(key)
            .map_err(|_| usage("Git URL configuration contains a non-UTF-8 key"))?;
        let lower_key = key.to_ascii_lowercase();
        let applies = lower_key.ends_with(".insteadof")
            || (for_push && lower_key.ends_with(".pushinsteadof"));
        if applies {
            let separator = record
                .iter()
                .position(|byte| *byte == b'\n')
                .ok_or_else(|| usage("Git URL rewrite configuration is malformed"))?;
            let prefix = &record[separator + 1..];
            let prefix = std::str::from_utf8(prefix)
                .map_err(|_| usage("Git URL rewrite configuration is not UTF-8"))?;
            if !url.starts_with(prefix) {
                continue;
            }
            let message = if for_push {
                "knowledge push refuses a Git URL rewrite that matches the publication target because the audited endpoint must remain exact"
            } else {
                "knowledge pull refuses a Git URL rewrite that matches the fetch target because the hydrated endpoint must remain exact"
            };
            return Err(usage(message));
        }
    }
    Ok(())
}

fn looks_like_local_repository_path(value: &str) -> bool {
    let path = Path::new(value);
    path.is_absolute()
        || value.starts_with("./")
        || value.starts_with("../")
        || (!value.contains("://") && !value.contains(':'))
}

fn lexical_absolute_path(path: &Path) -> Result<PathBuf> {
    let mut normalized = PathBuf::new();
    for component in path.components() {
        match component {
            std::path::Component::Prefix(_) | std::path::Component::RootDir => {
                normalized.push(component.as_os_str());
            }
            std::path::Component::CurDir => {}
            std::path::Component::ParentDir => {
                if !normalized.pop() {
                    return Err(usage("Git repository path escapes its filesystem root"));
                }
            }
            std::path::Component::Normal(name) => normalized.push(name),
        }
    }
    if !normalized.is_absolute() {
        return Err(usage("Git repository path could not be made absolute"));
    }
    Ok(normalized)
}

fn literal_remote_operand(repo: &Path, configured: &str, for_push: bool) -> Result<String> {
    if configured.is_empty() || contains_secret_pattern(configured) {
        return Err(usage(
            "Git remote target is empty or contains possible credential material; operation aborted without printing the value",
        ));
    }
    if configured.contains("::") && !configured.contains("://") {
        return Err(usage(
            "Git remote-helper targets are not supported for knowledge synchronization",
        ));
    }
    ensure_url_is_not_rewritten(repo, configured, for_push)?;
    let operand = if looks_like_local_repository_path(configured) {
        let path = Path::new(configured);
        let candidate = if path.is_absolute() {
            path.to_path_buf()
        } else {
            repo.join(path)
        };
        let canonical = match std::fs::canonicalize(&candidate) {
            Ok(canonical) => canonical,
            Err(error) if error.kind() == ErrorKind::NotFound => lexical_absolute_path(&candidate)?,
            Err(_) => {
                return Err(usage(
                    "checkout-local Git repository path cannot be resolved to one literal target",
                ))
            }
        };
        canonical
            .to_str()
            .ok_or_else(|| usage("checkout-local Git repository path is not UTF-8"))?
            .to_string()
    } else {
        configured.to_string()
    };

    ensure_url_is_not_rewritten(repo, &operand, for_push)?;

    let remote_names = git_output(repo, &["remote"])?;
    let remote_names = std::str::from_utf8(&remote_names.stdout)
        .map_err(|_| usage("Git remote names are not UTF-8"))?;
    if remote_names.lines().any(|name| name == operand) {
        return Err(usage(
            "Git repository target collides with an effective remote name and cannot be used as a literal endpoint",
        ));
    }

    let resolved = git_output(repo, &["ls-remote", "--get-url", "--", &operand])?;
    let resolved = std::str::from_utf8(&resolved.stdout)
        .map_err(|_| usage("Git repository target resolved to a non-UTF-8 endpoint"))?
        .trim_end_matches(['\r', '\n']);
    if resolved != operand {
        return Err(usage(
            "Git repository target was reinterpreted as an alias instead of one literal endpoint",
        ));
    }
    Ok(operand)
}

fn resolve_pull_target(repo: &Path) -> Result<Option<PullTarget>> {
    let remotes = local_remote_names(repo)?;
    if remotes.is_empty() {
        return Ok(None);
    }
    let branch = git(repo, &["branch", "--show-current"])?;
    if branch.is_empty() {
        return Err(usage(
            "knowledge pull requires an attached current branch; detached HEAD is not hydratable",
        ));
    }
    let remote_key = format!("branch.{branch}.remote");
    let merge_key = format!("branch.{branch}.merge");
    let configured_remote = optional_git_text(repo, &["config", "--local", "--get", &remote_key])?;
    let configured_ref = optional_git_text(repo, &["config", "--local", "--get", &merge_key])?;
    let (remote, remote_ref) = match (configured_remote, configured_ref) {
        (Some(remote), Some(remote_ref)) => (remote, remote_ref),
        _ => {
            return Err(usage(
                "knowledge pull requires checkout-local upstream remote and merge configuration for the current branch",
            ))
        }
    };
    if remote == "." || !remotes.iter().any(|candidate| candidate == &remote) {
        return Err(usage(
            "knowledge pull upstream must name one checkout-local Git remote",
        ));
    }
    git(repo, &["check-ref-format", &remote_ref])?;
    if !remote_ref.starts_with("refs/heads/") {
        return Err(usage(
            "knowledge pull only accepts an upstream branch under refs/heads/",
        ));
    }
    let fetch_key = format!("remote.{remote}.url");
    let mut fetch_urls = git_config_values(repo, &fetch_key)?;
    if fetch_urls.len() != 1 {
        return Err(usage(
            "knowledge pull requires exactly one checkout-local fetch URL for the selected remote",
        ));
    }
    let fetch_url = literal_remote_operand(repo, &fetch_urls.remove(0), false)?;
    Ok(Some(PullTarget {
        fetch_url,
        remote_ref,
    }))
}

fn resolve_push_target(repo: &Path) -> Result<Option<PushTarget>> {
    let remotes = local_remote_names(repo)?;
    if remotes.is_empty() {
        return Ok(None);
    }
    let branch = git(repo, &["branch", "--show-current"])?;
    if branch.is_empty() {
        return Err(usage(
            "knowledge push requires an attached current branch; detached HEAD is not publishable",
        ));
    }
    let remote_key = format!("branch.{branch}.remote");
    let merge_key = format!("branch.{branch}.merge");
    let configured_remote = optional_git_text(repo, &["config", "--local", "--get", &remote_key])?;
    let configured_ref = optional_git_text(repo, &["config", "--local", "--get", &merge_key])?;
    let (remote, remote_ref) = match (configured_remote, configured_ref) {
        (Some(remote), Some(remote_ref)) => (remote, remote_ref),
        (None, None) if remotes.len() == 1 => (
            remotes[0].clone(),
            format!("refs/heads/{branch}"),
        ),
        (None, None) => {
            return Err(usage(
                "knowledge push requires one configured upstream when multiple remotes exist",
            ))
        }
        _ => {
            return Err(usage(
                "current branch has incomplete upstream configuration; set both branch remote and merge ref",
            ))
        }
    };
    if remote == "." {
        return Err(usage(
            "knowledge push refuses a local-dot upstream; configure one explicit remote checkout",
        ));
    }
    git(repo, &["check-ref-format", &remote_ref])?;
    if !remote_ref.starts_with("refs/heads/") {
        return Err(usage(
            "knowledge push only publishes an explicit remote branch under refs/heads/",
        ));
    }
    if !remotes.iter().any(|candidate| candidate == &remote) {
        return Err(usage(
            "current branch upstream does not name a configured Git remote",
        ));
    }
    let push_key = format!("remote.{remote}.pushurl");
    let mut push_urls = git_config_values(repo, &push_key)?;
    if push_urls.is_empty() {
        let fetch_key = format!("remote.{remote}.url");
        push_urls = git_config_values(repo, &fetch_key)?;
    }
    if push_urls.len() != 1 {
        return Err(usage(
            "knowledge push requires exactly one resolved push URL for the selected remote",
        ));
    }
    let push_url = literal_remote_operand(repo, &push_urls.remove(0), true)?;
    Ok(Some(PushTarget {
        push_url,
        remote_ref,
    }))
}

fn remote_tip(repo: &Path, target: &PushTarget) -> Result<Option<String>> {
    let output = git_output(
        repo,
        &[
            "ls-remote",
            "--refs",
            "--",
            &target.push_url,
            &target.remote_ref,
        ],
    )?;
    let text = std::str::from_utf8(&output.stdout)
        .map_err(|_| usage("remote ref query returned non-UTF-8 output"))?;
    let lines = text
        .lines()
        .filter(|line| !line.trim().is_empty())
        .collect::<Vec<_>>();
    if lines.is_empty() {
        return Ok(None);
    }
    if lines.len() != 1 {
        return Err(usage(
            "remote ref query returned more than one exact branch result",
        ));
    }
    let fields = lines[0].split_whitespace().collect::<Vec<_>>();
    if fields.len() != 2
        || fields[1] != target.remote_ref
        || !matches!(fields[0].len(), 40 | 64)
        || !fields[0].bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(usage("remote ref query returned malformed branch metadata"));
    }
    let tip = fields[0].to_ascii_lowercase();
    git(
        repo,
        &[
            "fetch",
            "--no-tags",
            "--no-write-fetch-head",
            "--",
            &target.push_url,
            &target.remote_ref,
        ],
    )?;
    let commit = git(
        repo,
        &["rev-parse", "--verify", &format!("{tip}^{{commit}}")],
    )?;
    if commit != tip {
        return Err(usage(
            "remote branch tip did not resolve to the exact fetched commit",
        ));
    }
    Ok(Some(tip))
}

fn current_head(repo: &Path) -> Result<Option<String>> {
    optional_git_text(repo, &["rev-parse", "--verify", "--quiet", "HEAD"])
}

fn ensure_fast_forward(repo: &Path, base: Option<&str>, tip: Option<&str>) -> Result<()> {
    let Some(base) = base else {
        return Ok(());
    };
    let Some(tip) = tip else {
        return Err(usage(
            "remote knowledge branch exists but the local checkout has no commit to advance it",
        ));
    };
    if git_optional(repo, &["merge-base", "--is-ancestor", base, tip])?.is_none() {
        return Err(usage(
            "remote knowledge branch is not an ancestor of the audited local tip; fetch and reconcile before publishing",
        ));
    }
    Ok(())
}

fn outgoing_commits(repo: &Path, base: Option<&str>, tip: Option<&str>) -> Result<Vec<String>> {
    let Some(tip) = tip else {
        return Ok(Vec::new());
    };
    let range = base
        .map(|base| format!("{base}..{tip}"))
        .unwrap_or_else(|| tip.to_string());
    Ok(git(repo, &["rev-list", "--reverse", &range])?
        .lines()
        .filter(|commit| !commit.is_empty())
        .map(String::from)
        .collect())
}

fn commit_changed_paths(repo: &Path, commit: &str) -> Result<Vec<(char, String)>> {
    let output = git_output(
        repo,
        &[
            "diff-tree",
            "--root",
            "-m",
            "--no-commit-id",
            "--name-status",
            "--no-renames",
            "-r",
            "-z",
            commit,
        ],
    )?;
    let records = output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .collect::<Vec<_>>();
    let mut changed = Vec::new();
    let mut index = 0;
    while index < records.len() {
        let record = std::str::from_utf8(records[index])
            .map_err(|_| usage("outgoing history contains a non-UTF-8 path record"))?;
        let (status, path, consumed) = if let Some((status, path)) = record.split_once('\t') {
            (status, path, 1)
        } else {
            let path = records
                .get(index + 1)
                .ok_or_else(|| usage("outgoing history has an incomplete path record"))?;
            let path = std::str::from_utf8(path)
                .map_err(|_| usage("outgoing history contains a non-UTF-8 path"))?;
            (record, path, 2)
        };
        let status = status
            .chars()
            .next()
            .ok_or_else(|| usage("outgoing history has an empty path status"))?;
        if !matches!(status, 'A' | 'M' | 'D' | 'T') {
            return Err(usage(format!(
                "outgoing history contains unsupported Git path status {status:?}"
            )));
        }
        changed.push((status, path.to_string()));
        index += consumed;
    }
    Ok(changed)
}

fn validate_outgoing_blob(repo: &Path, commit: &str, relative: &Path) -> Result<()> {
    let label = publish_path_label(relative);
    let output = git_output(
        repo,
        &["ls-tree", "-z", commit, "--", &relative.to_string_lossy()],
    )?;
    let records = output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
        .collect::<Vec<_>>();
    if records.len() != 1 {
        return Err(usage(format!(
            "outgoing history path {label} did not resolve to one regular blob"
        )));
    }
    let record = std::str::from_utf8(records[0])
        .map_err(|_| usage("outgoing history contains non-UTF-8 tree metadata"))?;
    let header = record
        .split_once('\t')
        .map(|(header, _)| header)
        .ok_or_else(|| usage("outgoing history contains malformed tree metadata"))?;
    let fields = header.split_whitespace().collect::<Vec<_>>();
    if fields.len() != 3 || !matches!(fields[0], "100644" | "100755") || fields[1] != "blob" {
        return Err(usage(format!(
            "outgoing history path {label} is not a regular file blob"
        )));
    }
    let blob = git_output(repo, &["cat-file", "blob", fields[2]])?.stdout;
    let text = std::str::from_utf8(&blob).map_err(|_| {
        usage(format!(
            "outgoing history path {label} is not UTF-8 text and cannot be scanned safely"
        ))
    })?;
    validate_publish_text(relative, text, "outgoing history")
}

fn validate_outgoing_tree_layout(repo: &Path, commit: &str) -> Result<()> {
    let output = git_output(repo, &["ls-tree", "-r", "-z", "--name-only", commit])?;
    let mut portable_paths = BTreeMap::new();
    for record in output
        .stdout
        .split(|byte| *byte == 0)
        .filter(|record| !record.is_empty())
    {
        let path = std::str::from_utf8(record)
            .map_err(|_| usage("outgoing history contains a non-UTF-8 tree path"))?;
        let relative = Path::new(path);
        if !allowed_publish_path(relative) {
            continue;
        }
        register_portable_publish_path(&mut portable_paths, relative)?;
        if contains_secret_pattern(path) {
            return Err(usage(
                "outgoing history contains possible credential material in a path; push aborted without printing the value",
            ));
        }
    }
    Ok(())
}

fn audit_outgoing_history(repo: &Path, base: Option<&str>, tip: Option<&str>) -> Result<usize> {
    let commits = outgoing_commits(repo, base, tip)?;
    for commit in &commits {
        validate_outgoing_tree_layout(repo, commit)?;
        let raw_commit = git_output(repo, &["cat-file", "commit", commit])?.stdout;
        let raw_commit = std::str::from_utf8(&raw_commit)
            .map_err(|_| usage("outgoing history contains non-UTF-8 commit metadata"))?;
        if contains_secret_pattern(raw_commit) {
            return Err(usage(
                "outgoing history contains possible credential material in commit metadata; push aborted without printing the value",
            ));
        }
        for (status, path) in commit_changed_paths(repo, commit)? {
            let relative = Path::new(&path);
            let label = publish_path_label(relative);
            if !allowed_publish_path(relative) {
                return Err(usage(format!(
                    "outgoing history contains a path outside allowed knowledge paths: {label}"
                )));
            }
            if contains_secret_pattern(&path) {
                return Err(usage(
                    "outgoing history contains possible credential material in a path; push aborted without printing the value",
                ));
            }
            if status != 'D' {
                validate_outgoing_blob(repo, commit, relative)?;
            }
        }
    }
    Ok(commits.len())
}

fn ensure_no_unmerged_entries(repo: &Path) -> Result<()> {
    if !git_output(repo, &["ls-files", "-u", "-z"])?
        .stdout
        .is_empty()
    {
        return Err(usage(
            "knowledge checkout has unmerged Git index entries; resolve or abort the merge before publishing",
        ));
    }
    Ok(())
}

fn ensure_canonical_history_view(repo: &Path) -> Result<()> {
    if git(repo, &["rev-parse", "--is-shallow-repository"])? == "true" {
        return Err(usage(
            "knowledge push refuses a shallow Git history because every outgoing ancestor must be auditable",
        ));
    }
    if !git(
        repo,
        &["for-each-ref", "--format=%(refname)", "refs/replace/"],
    )?
    .is_empty()
    {
        return Err(usage(
            "knowledge push refuses Git replace refs because publication must audit the original object graph",
        ));
    }
    let git_dir = PathBuf::from(git(repo, &["rev-parse", "--absolute-git-dir"])?);
    let grafts = git_dir.join("info/grafts");
    match std::fs::symlink_metadata(&grafts) {
        Ok(_) => Err(usage(
            "knowledge push refuses a Git grafts file because publication must audit the original object graph",
        )),
        Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn validate_commit_identity(repo: &Path) -> Result<()> {
    for variable in ["GIT_AUTHOR_IDENT", "GIT_COMMITTER_IDENT"] {
        let identity = git(repo, &["var", variable])?;
        if contains_secret_pattern(&identity) {
            return Err(usage(
                "Git commit identity contains possible credential material; push aborted without printing the value",
            ));
        }
    }
    Ok(())
}

struct GitIndexSnapshot {
    path: PathBuf,
    bytes: Option<Vec<u8>>,
}

impl GitIndexSnapshot {
    fn capture(repo: &Path) -> Result<Self> {
        let git_dir = PathBuf::from(git(repo, &["rev-parse", "--absolute-git-dir"])?);
        let path = git_dir.join("index");
        let bytes = match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => {
                return Err(usage("Git index must be a regular non-symlink file"))
            }
            Ok(_) => Some(std::fs::read(&path)?),
            Err(error) if error.kind() == ErrorKind::NotFound => None,
            Err(error) => return Err(error.into()),
        };
        Ok(Self { path, bytes })
    }

    fn restore(&self) -> Result<()> {
        match &self.bytes {
            Some(bytes) => atomic_write(&self.path, bytes),
            None => match std::fs::symlink_metadata(&self.path) {
                Ok(metadata) if metadata.file_type().is_symlink() || !metadata.is_file() => Err(
                    usage("cannot restore a Git index replaced by a non-regular path"),
                ),
                Ok(_) => {
                    std::fs::remove_file(&self.path)?;
                    Ok(())
                }
                Err(error) if error.kind() == ErrorKind::NotFound => Ok(()),
                Err(error) => Err(error.into()),
            },
        }
    }
}

fn git_failure_after_index_restore(
    snapshot: &GitIndexSnapshot,
    operation: &str,
    error: crate::errors::CairnError,
) -> crate::errors::CairnError {
    match snapshot.restore() {
        Ok(()) => error,
        Err(restore_error) => usage(format!(
            "git {operation} failed and the previous index could not be restored: {}",
            restore_error.message()
        )),
    }
}

pub fn push(repo: &Path, message: &str) -> Result<Value> {
    let repo = safe_repository_root(repo)?;
    validate_checkout_portability(&repo)?;
    if contains_secret_pattern(message) {
        return Err(usage(
            "knowledge commit message contains possible credential material; push aborted without printing the value",
        ));
    }
    ensure_no_unmerged_entries(&repo)?;
    ensure_canonical_history_view(&repo)?;
    let target = resolve_push_target(&repo)?;
    let observation = target.as_ref().map(|target| remote_tip(&repo, target));
    let (remote_base, remote_error) = match observation {
        Some(Ok(base)) => (base, None),
        Some(Err(error)) => (None, Some(error)),
        None => (None, None),
    };
    let head_before = current_head(&repo)?;
    if remote_error.is_none() {
        ensure_fast_forward(&repo, remote_base.as_deref(), head_before.as_deref())?;
    }
    audit_outgoing_history(&repo, remote_base.as_deref(), head_before.as_deref())?;
    let dirty = dirty_paths(&repo)?;
    for path in &dirty {
        validate_publish_file(&repo, Path::new(path))?;
    }
    let committed = if dirty.is_empty() {
        false
    } else {
        validate_commit_identity(&repo)?;
        let index = GitIndexSnapshot::capture(&repo)?;
        let mut add_args = vec!["add", "-A", "--"];
        add_args.extend(dirty.iter().map(String::as_str));
        if let Err(error) = git(&repo, &add_args) {
            return Err(git_failure_after_index_restore(&index, "add", error));
        }
        if let Err(error) = git(&repo, &["commit", "-q", "-m", message]) {
            return Err(git_failure_after_index_restore(&index, "commit", error));
        }
        true
    };
    let audited_tip = current_head(&repo)?;
    if remote_error.is_none() {
        ensure_fast_forward(&repo, remote_base.as_deref(), audited_tip.as_deref())?;
    }
    let outgoing =
        match audit_outgoing_history(&repo, remote_base.as_deref(), audited_tip.as_deref()) {
            Ok(outgoing) => outgoing,
            Err(error) if committed => {
                return Err(usage(format!(
                    "knowledge changes were committed locally, but post-commit audit failed: {}",
                    error.message()
                )))
            }
            Err(error) => return Err(error),
        };
    if let Some(error) = remote_error {
        let local_state = if committed {
            "were committed locally and validated"
        } else {
            "were already committed locally and validated"
        };
        return Err(usage(format!(
            "knowledge changes {local_state}, but git push failed during remote preflight: {}",
            error.message()
        )));
    }
    let Some(target) = target else {
        if !committed {
            return Ok(
                json!({"committed": false, "pushed": false, "reason": "nothing to commit and no remote configured"}),
            );
        }
        return Ok(
            json!({"committed": true, "pushed": false, "reason": "no remote (committed locally)"}),
        );
    };
    if outgoing == 0 {
        return Ok(json!({"committed": committed, "pushed": false, "reason": "nothing to push"}));
    }
    let audited_tip = audited_tip.ok_or_else(|| usage("audited local Git tip disappeared"))?;
    let refspec = format!("{audited_tip}:{}", target.remote_ref);
    let lease = format!(
        "--force-with-lease={}:{}",
        target.remote_ref,
        remote_base.as_deref().unwrap_or("")
    );
    let push_args = [
        "push",
        "--no-follow-tags",
        lease.as_str(),
        "--",
        target.push_url.as_str(),
        refspec.as_str(),
    ];
    git(&repo, &push_args).map_err(|error| {
        let local_state = if committed {
            "were committed locally and validated"
        } else {
            "were already committed locally and validated"
        };
        usage(format!(
            "knowledge changes {local_state}, but git push failed: {}",
            error.message()
        ))
    })?;
    Ok(json!({"committed": committed, "pushed": true, "outgoing_commits": outgoing}))
}

#[allow(dead_code)] // retained as the single-log transaction API for future contribution commands
pub fn append_log(repo: &Path, line: &str) -> Result<()> {
    let mut transaction = FileTransaction::new();
    let result = append_log_in_transaction(repo, line, &mut transaction);
    transaction.finish(result)
}

fn append_log_in_transaction(
    repo: &Path,
    line: &str,
    transaction: &mut FileTransaction,
) -> Result<()> {
    let log = repo.join(LOG_FILE);
    ensure_regular_file_target(&log)?;
    let mut contents = match std::fs::read(&log) {
        Ok(contents) => contents,
        Err(error) if error.kind() == ErrorKind::NotFound => {
            b"# Knowledge contribution log (append-only)\n".to_vec()
        }
        Err(error) => return Err(error.into()),
    };
    if !contents.ends_with(b"\n") {
        contents.push(b'\n');
    }
    contents.extend_from_slice(line.replace('\n', " ").trim_end().as_bytes());
    contents.push(b'\n');
    transaction.write(&log, &contents)
}

#[allow(dead_code)]
pub fn classify_contribution(kind: &str) -> Result<&'static str> {
    if AUTO_MERGE.contains(&kind) {
        Ok("auto")
    } else if NEEDS_REVIEW.contains(&kind) {
        Ok("review")
    } else {
        Err(usage(format!("unknown contribution kind {kind:?}")))
    }
}

fn safe_id(id: &str) -> Result<&str> {
    if contains_secret_pattern(id) {
        return Err(usage(
            "identifier contains possible credential material; operation aborted without printing it",
        ));
    }
    let ok = id.len() <= 220
        && is_safe_path_component(id)
        && !id.contains("..")
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    if ok {
        Ok(id)
    } else {
        Err(usage(format!(
            "invalid id {id:?} (allowed: letters, digits, . _ -)"
        )))
    }
}

fn staged_conflict_name_matches(name: &str, entry_id: &str) -> bool {
    let Some(suffix) = name.strip_prefix(&format!("{entry_id}-")) else {
        return false;
    };
    if suffix.len() < 13 || !suffix.ends_with(".md") {
        return false;
    }
    let date = &suffix[..10];
    let bytes = date.as_bytes();
    let valid_date = bytes.len() == 10
        && bytes[4] == b'-'
        && bytes[7] == b'-'
        && bytes
            .iter()
            .enumerate()
            .all(|(index, byte)| matches!(index, 4 | 7) || byte.is_ascii_digit());
    if !valid_date {
        return false;
    }
    let collision_suffix = &suffix[10..suffix.len() - 3];
    collision_suffix.is_empty()
        || collision_suffix.strip_prefix('-').is_some_and(|number| {
            !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
        })
}

pub fn stage_conflict(
    repo: &Path,
    entry_id: &str,
    body: &str,
    today: Option<&str>,
) -> Result<PathBuf> {
    safe_id(entry_id)?;
    if contains_secret_pattern(body) {
        return Err(usage(format!(
            "conflict candidate {} contains possible credential material; staging aborted without printing the value",
            identifier_label(entry_id)
        )));
    }
    let repo = safe_repository_root(repo)?;
    let mut transaction = FileTransaction::new();
    let result = stage_conflict_in_transaction(&repo, entry_id, body, today, &mut transaction);
    transaction.finish(result)
}

fn stage_conflict_in_transaction(
    repo: &Path,
    entry_id: &str,
    body: &str,
    today: Option<&str>,
    transaction: &mut FileTransaction,
) -> Result<PathBuf> {
    safe_id(entry_id)?;
    if contains_secret_pattern(body) {
        return Err(usage(format!(
            "conflict candidate {} contains possible credential material; staging aborted without printing the value",
            identifier_label(entry_id)
        )));
    }
    let today = today
        .map(String::from)
        .unwrap_or_else(|| Local::now().format("%Y-%m-%d").to_string());
    let target = repo.join(CONFLICTS_DIR);
    if target.exists() {
        for candidate in std::fs::read_dir(&target)? {
            let candidate = candidate?;
            let name = candidate.file_name();
            let name = name.to_string_lossy();
            if staged_conflict_name_matches(&name, entry_id)
                && std::fs::read_to_string(candidate.path())? == body
            {
                return Ok(candidate.path());
            }
        }
    }
    let mut path = target.join(format!("{entry_id}-{today}.md"));
    let mut n = 1;
    while path.exists() {
        path = target.join(format!("{entry_id}-{today}-{n}.md"));
        n += 1;
    }
    transaction.write(&path, body.as_bytes())?;
    append_log_in_transaction(
        repo,
        &format!(
            "- {today} CONFLICT staged for {entry_id} -> {}",
            path.file_name().unwrap().to_string_lossy()
        ),
        transaction,
    )?;
    Ok(path)
}

pub fn promote_entry(repo: &Path, entry_id: &str, target_layer: &str) -> Result<PathBuf> {
    safe_id(entry_id)?;
    if target_layer != "L1" && target_layer != "L2" {
        return Err(usage("promotion target must be L1 or L2"));
    }
    let repo = safe_repository_root(repo)?;
    let entries = iter_entries(&repo);
    let matches = entries
        .iter()
        .filter(|entry| entry.id == entry_id && entry.layer == "L3")
        .collect::<Vec<_>>();
    let entry = match matches.as_slice() {
        [entry] if entry.path.is_some() => *entry,
        [] => {
            return Err(usage(format!(
                "no L3 entry with id {entry_id} found in {}",
                repo.display()
            )))
        }
        _ => {
            return Err(usage(format!(
                "multiple L3 entries with id {entry_id} found in {}; resolve duplicates before promotion",
                repo.display()
            )))
        }
    };
    let expected_target = match entry.category.as_str() {
        "tech" => "L1",
        "biz" => "L2",
        category => {
            return Err(usage(format!(
                "entry {entry_id} has unsupported category {category:?}"
            )))
        }
    };
    if target_layer != expected_target {
        return Err(usage(format!(
            "{} entry {entry_id} must promote to {expected_target}, not {target_layer}",
            entry.category
        )));
    }
    let src = entry.path.clone().unwrap();
    let mut promoted = entry.clone();
    promoted.layer = target_layer.to_string();
    let dest = repo.join(entry_relative_path(&promoted)?);
    if dest.exists() && dest != src {
        return Err(usage(format!(
            "destination {} already exists — refusing to overwrite",
            dest.strip_prefix(&repo).unwrap_or(&dest).display()
        )));
    }
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let today = Local::now().format("%Y-%m-%d").to_string();
    let mut history = serde_yaml::Mapping::new();
    history.insert("date".into(), today.clone().into());
    history.insert("update_type".into(), "layer_promote".into());
    history.insert("by".into(), "system".into());
    history.insert("from_layer".into(), entry.layer.clone().into());
    history.insert("to_layer".into(), target_layer.into());
    promoted.history.push(serde_yaml::Value::Mapping(history));
    schema::validate(&promoted)?;
    let mut transaction = FileTransaction::new();
    let result = (|| -> Result<PathBuf> {
        transaction.write_entry(&dest, &promoted)?;
        if src != dest {
            transaction.remove(&src)?;
        }
        append_log_in_transaction(
            &repo,
            &format!("- {} PROMOTE {entry_id} -> {target_layer}", today),
            &mut transaction,
        )?;
        Ok(dest)
    })();
    transaction.finish(result)
}

pub fn stats(repo: &Path) -> Value {
    let entries = iter_entries(repo);
    let mut by_mat: BTreeMap<String, i64> = BTreeMap::new();
    let mut by_cat: BTreeMap<String, i64> = BTreeMap::new();
    for e in &entries {
        *by_mat.entry(e.maturity.clone()).or_insert(0) += 1;
        *by_cat.entry(e.category.clone()).or_insert(0) += 1;
    }
    let referenced = entries.iter().filter(|e| e.evidence.ref_count > 0).count();
    let orphans: Vec<String> = entries
        .iter()
        .filter(|e| e.evidence.ref_count == 0 && e.maturity != "draft")
        .map(|e| e.id.clone())
        .collect();
    let rate = if entries.is_empty() {
        0.0
    } else {
        (referenced as f64 / entries.len() as f64 * 100.0).round() / 100.0
    };
    json!({
        "total": entries.len(),
        "by_maturity": by_mat,
        "by_category": by_cat,
        "referenced": referenced,
        "reference_rate": rate,
        "orphans": orphans,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn classify() {
        assert_eq!(classify_contribution("add").unwrap(), "auto");
        assert_eq!(classify_contribution("promote_verified").unwrap(), "auto");
        assert_eq!(classify_contribution("conflict").unwrap(), "review");
        assert_eq!(classify_contribution("promote_proven").unwrap(), "review");
        assert!(classify_contribution("bogus").is_err());
    }

    #[test]
    fn init_creates_skeleton() {
        let d = tempfile::tempdir().unwrap();
        let repo = d.path().join("kb");
        init_repo(&repo).unwrap();
        assert!(repo.join("tech-wiki").is_dir());
        assert!(repo.join("biz-wiki").is_dir());
        assert!(repo.join(LOG_FILE).exists());
        assert!(is_git_repo(&repo));
    }

    #[test]
    fn safe_id_blocks_traversal() {
        assert!(safe_id("../evil").is_err());
        assert!(safe_id("TK-1").is_ok());
    }

    #[test]
    fn publish_allowlist_accepts_native_and_git_style_knowledge_paths() {
        let native_entry = PathBuf::from("tech-wiki").join("TK-1.md");
        let native_conflict = PathBuf::from("contributions")
            .join("conflicts")
            .join("TK-1.md");
        assert!(allowed_publish_path(&native_entry));
        assert!(allowed_publish_path(&native_conflict));
        assert!(allowed_publish_path(Path::new("biz-wiki/ads/BK-1.md")));
        assert!(allowed_publish_path(Path::new("team-conventions/team.md")));
        assert!(allowed_publish_path(Path::new(LOG_FILE)));
        assert!(!allowed_publish_path(Path::new("../tech-wiki/TK-1.md")));
        assert!(!allowed_publish_path(Path::new("unrelated/TK-1.md")));

        #[cfg(windows)]
        assert!(allowed_publish_path(Path::new(r"tech-wiki\TK-1.md")));
        #[cfg(not(windows))]
        assert!(!allowed_publish_path(Path::new(r"tech-wiki\TK-1.md")));
    }
}
