//! Strict extraction gate (M6) — keep the knowledge base small and precise.

use crate::errors::{usage, Result};
use crate::knowledge::index::iter_entries;
use crate::knowledge::model::{serialize_entry, Entry, Evidence, FileTransaction};
use crate::knowledge::schema::iter_errors;
use crate::knowledge::secrets::contains_secret_pattern;
use crate::knowledge::{KNOWLEDGE_CLASSES, TYPES};
use chrono::Local;
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const MIN_BODY_CHARS: usize = 80;
pub const CANDIDATES_FILE: &str = "knowledge-candidates.json";

fn identifier_label(identifier: &str) -> &str {
    if contains_secret_pattern(identifier) {
        "<redacted identifier>"
    } else {
        identifier
    }
}

/// Decide whether a candidate dict passes the strict gate; return the rejection reasons.
pub fn evaluate(c: &Value) -> Vec<String> {
    let mut reasons = Vec::new();
    let s = |k: &str| c.get(k).and_then(|v| v.as_str()).unwrap_or("");
    if s("id").trim().is_empty() {
        reasons.push("missing id".to_string());
    }
    if s("category") == "tech" && !s("id").starts_with("TK-") {
        reasons.push("tech candidate id must start with TK-".to_string());
    }
    if s("category") == "biz" && !s("id").starts_with("BK-") {
        reasons.push("biz candidate id must start with BK-".to_string());
    }
    if s("body").trim().chars().count() < MIN_BODY_CHARS {
        reasons.push("insufficient depth (body too short)".to_string());
    }
    let phases_ok = c
        .get("applicable_phases")
        .and_then(|v| v.as_array())
        .map(|a| !a.is_empty())
        .unwrap_or(false);
    if !phases_ok {
        reasons.push("not transferable (no applicable_phases)".to_string());
    }
    if !TYPES.contains(&s("type")) {
        reasons.push("missing/invalid type".to_string());
    }
    let kc = c
        .get("knowledge_class")
        .and_then(|v| v.as_str())
        .unwrap_or("point");
    if !KNOWLEDGE_CLASSES.contains(&kc) {
        reasons.push("invalid knowledge_class".to_string());
    }
    if s("title").trim().is_empty() {
        reasons.push("missing title".to_string());
    }
    let layer = s("layer");
    if !layer.is_empty() && layer != "L3" {
        reasons.push("newly extracted knowledge must start at L3".to_string());
    }
    reasons
}

fn str_field(c: &Value, k: &str, default: &str) -> String {
    c.get(k)
        .and_then(|v| v.as_str())
        .unwrap_or(default)
        .to_string()
}
fn vec_field(c: &Value, k: &str) -> Vec<String> {
    c.get(k)
        .and_then(|v| v.as_array())
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(String::from))
                .collect()
        })
        .unwrap_or_default()
}

fn candidate_to_entry(c: &Value, now: &str) -> Entry {
    let domain = c.get("domain").and_then(|v| v.as_str()).map(String::from);
    let polarity = c
        .get("guideline_polarity")
        .and_then(|v| v.as_str())
        .map(String::from);
    let mut hist = serde_yaml::Mapping::new();
    hist.insert("date".into(), now.into());
    hist.insert("update_type".into(), "extract".into());
    hist.insert("by".into(), "archiver".into());
    let kc = {
        let v = str_field(c, "knowledge_class", "point");
        if v.is_empty() {
            "point".to_string()
        } else {
            v
        }
    };
    Entry {
        id: str_field(c, "id", ""),
        title: str_field(c, "title", ""),
        category: str_field(c, "category", ""),
        domain,
        kind: str_field(c, "type", ""),
        guideline_polarity: polarity,
        maturity: "draft".to_string(), // extraction always lands as draft
        knowledge_class: kc,
        layer: "L3".to_string(),
        tags: vec_field(c, "tags"),
        applicable_phases: vec_field(c, "applicable_phases"),
        evidence: Evidence {
            contributors: vec_field(c, "contributors"),
            ..Default::default()
        },
        history: vec![serde_yaml::Value::Mapping(hist)],
        body: str_field(c, "body", ""),
        path: None,
    }
}

fn entry_path(kb_root: &Path, e: &Entry) -> PathBuf {
    if e.category == "biz" {
        kb_root
            .join("biz-wiki")
            .join(e.domain.clone().unwrap_or_else(|| "_".to_string()))
            .join(format!("{}.md", e.id))
    } else {
        kb_root.join("tech-wiki").join(format!("{}.md", e.id))
    }
}

pub fn extract_from_run(run_dir: &Path, kb_root: &Path) -> Result<Value> {
    let now = Local::now().format("%Y-%m-%d").to_string();
    let cf = run_dir.join(CANDIDATES_FILE);
    match std::fs::symlink_metadata(&cf) {
        Ok(metadata) if metadata.file_type().is_symlink() => {
            return Err(usage(format!(
                "refusing to read symlinked {CANDIDATES_FILE} at {}",
                cf.display()
            )))
        }
        Ok(metadata) if !metadata.is_file() => {
            return Err(usage(format!(
                "{CANDIDATES_FILE} at {} must be a regular file",
                cf.display()
            )))
        }
        Ok(_) => {}
        Err(error) if error.kind() == ErrorKind::NotFound => {
            return Err(usage(format!(
                "missing {CANDIDATES_FILE} in {}; ARCHIVE must create a JSON list (use [] when nothing is durable)",
                run_dir.display()
            )))
        }
        Err(error) => {
            return Err(usage(format!(
                "cannot inspect {CANDIDATES_FILE} at {}: {error}",
                cf.display()
            )))
        }
    }
    let text = std::fs::read_to_string(&cf).map_err(|error| {
        usage(format!(
            "cannot read {CANDIDATES_FILE} at {}: {error}",
            cf.display()
        ))
    })?;
    if contains_secret_pattern(&text) {
        return Err(usage(format!(
            "{CANDIDATES_FILE} contains possible credential material; extraction aborted without printing or copying the value"
        )));
    }
    let candidates: Value = serde_json::from_str(&text)
        .map_err(|error| usage(format!("malformed {CANDIDATES_FILE}: {error}")))?;
    let normalized = serde_json::to_string(&candidates)
        .map_err(|error| usage(format!("cannot normalize {CANDIDATES_FILE}: {error}")))?;
    if contains_secret_pattern(&normalized) {
        return Err(usage(format!(
            "{CANDIDATES_FILE} decodes to possible credential material; extraction aborted without printing or copying the value"
        )));
    }
    let arr = candidates
        .as_array()
        .ok_or_else(|| usage(format!("{CANDIDATES_FILE} must be a JSON list")))?;

    let mut written = Vec::new();
    let mut rejected = Vec::new();
    let mut accepted = Vec::new();
    let existing_entries = iter_entries(kb_root);
    let existing_ids = existing_entries
        .iter()
        .map(|entry| entry.id.clone())
        .collect::<BTreeSet<_>>();
    let mut existing_portable_ids = BTreeMap::new();
    for id in &existing_ids {
        let key = id.to_ascii_lowercase();
        if existing_portable_ids
            .insert(key, id.clone())
            .is_some_and(|existing| existing != id.as_str())
        {
            return Err(usage(
                "existing knowledge IDs contain a portable path collision; resolve it before extraction",
            ));
        }
    }
    let mut portable_domains = BTreeMap::new();
    for domain in existing_entries
        .iter()
        .filter(|entry| entry.category == "biz")
        .filter_map(|entry| entry.domain.as_deref())
    {
        let key = domain.to_ascii_lowercase();
        if portable_domains
            .insert(key, domain.to_string())
            .is_some_and(|existing| existing != domain)
        {
            return Err(usage(
                "existing business domains contain a portable path collision; resolve it before extraction",
            ));
        }
    }
    let mut candidate_ids = BTreeSet::new();
    for c in arr {
        let reasons = evaluate(c);
        if !reasons.is_empty() {
            rejected.push(json!({"title": c.get("title").and_then(|v| v.as_str()).unwrap_or("<no title>"), "reasons": reasons}));
            continue;
        }
        let entry = candidate_to_entry(c, &now);
        if contains_secret_pattern(&serialize_entry(&entry)) {
            return Err(usage(format!(
                "knowledge candidate {} contains possible credential material; extraction aborted without copying the value",
                identifier_label(&entry.id)
            )));
        }
        let errs = iter_errors(&entry);
        if !errs.is_empty() {
            rejected.push(
                json!({"title": entry.title, "reasons": [format!("schema: {}", errs.join("; "))]}),
            );
            continue;
        }
        let path = entry_path(kb_root, &entry);
        if existing_ids.contains(&entry.id) {
            rejected.push(json!({
                "title": entry.title,
                "reasons": [format!("knowledge id {} already exists; refusing to overwrite", entry.id)]
            }));
            continue;
        }
        if existing_portable_ids.contains_key(&entry.id.to_ascii_lowercase()) {
            rejected.push(json!({
                "title": entry.title,
                "reasons": [format!("knowledge id {} has a portable path collision with an existing entry", entry.id)]
            }));
            continue;
        }
        if path.exists() {
            rejected.push(json!({
                "title": entry.title,
                "reasons": [format!("knowledge destination for {} already exists; refusing to overwrite", entry.id)]
            }));
            continue;
        }
        if let Some(domain) = entry.domain.as_deref().filter(|_| entry.category == "biz") {
            let key = domain.to_ascii_lowercase();
            if portable_domains
                .get(&key)
                .is_some_and(|existing| existing != domain)
            {
                rejected.push(json!({
                    "title": entry.title,
                    "reasons": [format!("business domain {domain} has a portable path collision with an existing domain")]
                }));
                continue;
            }
            portable_domains.insert(key, domain.to_string());
        }
        if !candidate_ids.insert(entry.id.clone()) {
            rejected.push(json!({
                "title": entry.title,
                "reasons": [format!("knowledge id {} is duplicated in this candidate list", entry.id)]
            }));
            continue;
        }
        accepted.push((path, entry));
    }
    let mut transaction = FileTransaction::new();
    let result = (|| -> Result<Value> {
        for (path, entry) in accepted {
            transaction.write_entry(&path, &entry)?;
            written.push(entry.id);
        }
        Ok(json!({"written": written, "rejected": rejected}))
    })();
    transaction.finish(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// A candidate that passes every gate rule; tests clone + mutate one field.
    fn valid_candidate() -> Value {
        json!({
            "id": "TK-X",
            "title": "A real transferable insight",
            "category": "tech",
            "type": "process",
            "knowledge_class": "point",
            "layer": "L3",
            "tags": ["a"],
            "applicable_phases": ["IMPLEMENT"],
            "contributors": ["archiver"],
            "body": "This body is comfortably over eighty characters so the strict extraction gate accepts it as real."
        })
    }

    // R5: a fully valid candidate is accepted (no reasons).
    #[test]
    fn evaluate_accepts_fully_valid_candidate() {
        assert!(evaluate(&valid_candidate()).is_empty());
    }

    // R6: each rule violation, applied one at a time to the valid base, yields its exact reason.
    #[test]
    fn evaluate_rejects_each_violated_rule() {
        let has = |c: &Value, reason: &str| evaluate(c).iter().any(|r| r == reason);

        // empty id
        let mut c = valid_candidate();
        c["id"] = json!("");
        assert!(has(&c, "missing id"));

        // body under MIN_BODY_CHARS (80)
        let mut c = valid_candidate();
        c["body"] = json!("too short");
        assert!(has(&c, "insufficient depth (body too short)"));

        // empty applicable_phases
        let mut c = valid_candidate();
        c["applicable_phases"] = json!([]);
        assert!(has(&c, "not transferable (no applicable_phases)"));

        // bad type
        let mut c = valid_candidate();
        c["type"] = json!("bogus");
        assert!(has(&c, "missing/invalid type"));

        // bad knowledge_class (non-empty bad value; absent would default to "point")
        let mut c = valid_candidate();
        c["knowledge_class"] = json!("bogus");
        assert!(has(&c, "invalid knowledge_class"));

        // empty title
        let mut c = valid_candidate();
        c["title"] = json!("");
        assert!(has(&c, "missing title"));

        let mut c = valid_candidate();
        c["id"] = json!("project-note");
        assert!(has(&c, "tech candidate id must start with TK-"));
    }
}
