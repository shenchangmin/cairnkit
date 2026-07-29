//! Three-level progressive index generation (M5).

use crate::config::is_safe_path_component;
use crate::errors::{usage, Result};
use crate::knowledge::model::{load_entry, Entry, FileTransaction};
use crate::knowledge::schema::is_reserved_entry_id;
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

pub const CATALOG_A: &str = "knowledge-catalog.md";
pub const CATALOG_B: &str = "catalog.md";

fn collect_md(dir: &Path, out: &mut Vec<PathBuf>) {
    let root_metadata = match std::fs::symlink_metadata(dir) {
        Ok(metadata) if metadata.is_dir() && !metadata.file_type().is_symlink() => metadata,
        _ => return,
    };
    debug_assert!(root_metadata.is_dir());
    if let Ok(rd) = std::fs::read_dir(dir) {
        let mut paths: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
        paths.sort();
        for p in paths {
            let metadata = match std::fs::symlink_metadata(&p) {
                Ok(metadata) if !metadata.file_type().is_symlink() => metadata,
                _ => continue,
            };
            if metadata.is_dir() {
                collect_md(&p, out);
            } else if p.extension().map(|e| e == "md").unwrap_or(false)
                && p.file_name().map(|n| n != CATALOG_B).unwrap_or(true)
            {
                out.push(p);
            }
        }
    }
}

/// Load every entry under tech-wiki/ and biz-wiki/, skipping catalogs and unparseable files.
pub fn iter_entries(kb_root: &Path) -> Vec<Entry> {
    let mut paths = Vec::new();
    for wiki in ["tech-wiki", "biz-wiki"] {
        collect_md(&kb_root.join(wiki), &mut paths);
    }
    paths
        .iter()
        .filter_map(|p| load_entry(p).ok()) // a stray non-entry .md must not crash the scan
        .collect()
}

fn line(e: &Entry) -> String {
    format!(
        "{} | {} | {} | {} | {}",
        e.id,
        e.title,
        e.maturity,
        e.knowledge_class,
        e.tags.join(",")
    )
}

fn render_catalog(title: &str, entries: &mut Vec<&Entry>) -> Vec<u8> {
    entries.sort_by(|a, b| a.id.cmp(&b.id));
    let mut lines = vec![
        format!("# {title}"),
        String::new(),
        "ID | title | maturity | class | tags".to_string(),
        "--- | --- | --- | --- | ---".to_string(),
    ];
    lines.extend(entries.iter().map(|e| line(e)));
    (lines.join("\n") + "\n").into_bytes()
}

fn reject_entry_at_generated_catalog_path(path: &Path) -> Result<()> {
    if path.exists() && load_entry(path).is_ok() {
        return Err(usage(format!(
            "refusing to overwrite a knowledge entry at reserved generated catalog path {}",
            path.display()
        )));
    }
    Ok(())
}

fn reject_existing_catalog_entry_collisions(kb_root: &Path) -> Result<()> {
    reject_entry_at_generated_catalog_path(&kb_root.join(CATALOG_A))?;
    reject_entry_at_generated_catalog_path(&kb_root.join("tech-wiki").join(CATALOG_B))?;
    let biz_root = kb_root.join("biz-wiki");
    if let Ok(domains) = std::fs::read_dir(&biz_root) {
        for domain in domains {
            let path = domain?.path();
            if path.is_dir() {
                reject_entry_at_generated_catalog_path(&path.join(CATALOG_B))?;
            }
        }
    }
    Ok(())
}

pub(crate) fn build_index_in_transaction(
    kb_root: &Path,
    transaction: &mut FileTransaction,
) -> Result<BTreeMap<String, i64>> {
    reject_existing_catalog_entry_collisions(kb_root)?;
    let entries = iter_entries(kb_root);

    let mut portable_ids = BTreeMap::new();
    let mut portable_domains = BTreeMap::new();
    for entry in &entries {
        if entry.id.len() > 220 || !is_safe_path_component(&entry.id) {
            return Err(usage(
                "knowledge index contains a non-portable entry identifier",
            ));
        }
        let portable_id = entry.id.to_ascii_lowercase();
        if portable_ids
            .insert(portable_id, entry.id.clone())
            .is_some_and(|existing| existing != entry.id)
        {
            return Err(usage(
                "knowledge index contains entry IDs with a portable path collision",
            ));
        }
        if is_reserved_entry_id(&entry.id) {
            return Err(usage(format!(
                "knowledge entry {} uses a reserved generated catalog name",
                entry.id
            )));
        }
    }
    for entry in entries.iter().filter(|entry| entry.category == "biz") {
        let domain = entry.domain.as_deref().unwrap_or("_");
        if domain.len() > 220 || !is_safe_path_component(domain) {
            return Err(usage(
                "knowledge index contains an unsafe domain path component (portable ASCII required)",
            ));
        }
        let portable_domain = domain.to_ascii_lowercase();
        if portable_domains
            .insert(portable_domain, domain.to_string())
            .is_some_and(|existing| existing != domain)
        {
            return Err(usage(
                "knowledge index contains business domains with a portable path collision",
            ));
        }
    }
    for entry in &entries {
        let expected = if entry.category == "biz" {
            kb_root
                .join("biz-wiki")
                .join(entry.domain.as_deref().unwrap_or("_"))
                .join(format!("{}.md", entry.id))
        } else {
            kb_root.join("tech-wiki").join(format!("{}.md", entry.id))
        };
        if entry.path.as_deref() != Some(expected.as_path()) {
            return Err(usage(
                "knowledge index contains an entry at a non-canonical storage path",
            ));
        }
    }
    let mut tech: Vec<&Entry> = entries.iter().filter(|e| e.category == "tech").collect();
    let mut desired_catalogs = BTreeSet::new();
    if !tech.is_empty() {
        let path = kb_root.join("tech-wiki").join(CATALOG_B);
        reject_entry_at_generated_catalog_path(&path)?;
        transaction.write(&path, &render_catalog("Technical knowledge", &mut tech))?;
        desired_catalogs.insert(path);
    }
    let mut biz_by_domain: BTreeMap<String, Vec<&Entry>> = BTreeMap::new();
    for e in entries.iter().filter(|e| e.category == "biz") {
        biz_by_domain
            .entry(e.domain.clone().unwrap_or_else(|| "_".to_string()))
            .or_default()
            .push(e);
    }
    for (domain, mut items) in biz_by_domain.clone() {
        let path = kb_root.join("biz-wiki").join(&domain).join(CATALOG_B);
        reject_entry_at_generated_catalog_path(&path)?;
        transaction.write(
            &path,
            &render_catalog(&format!("Business knowledge — {domain}"), &mut items),
        )?;
        desired_catalogs.insert(path);
    }

    let tech_catalog = kb_root.join("tech-wiki").join(CATALOG_B);
    if tech_catalog.exists() && !desired_catalogs.contains(&tech_catalog) {
        transaction.remove(&tech_catalog)?;
    }
    let biz_root = kb_root.join("biz-wiki");
    if let Ok(domains) = std::fs::read_dir(&biz_root) {
        for domain in domains {
            let path = domain?.path();
            if path.is_dir() {
                let catalog = path.join(CATALOG_B);
                if catalog.exists() && !desired_catalogs.contains(&catalog) {
                    transaction.remove(&catalog)?;
                }
            }
        }
    }

    let panorama = kb_root.join(CATALOG_A);
    reject_entry_at_generated_catalog_path(&panorama)?;
    transaction.write(&panorama, &render_panorama(&entries))?;

    let mut stats = BTreeMap::new();
    stats.insert("total".to_string(), entries.len() as i64);
    stats.insert(
        "tech".to_string(),
        entries.iter().filter(|e| e.category == "tech").count() as i64,
    );
    stats.insert(
        "biz".to_string(),
        entries.iter().filter(|e| e.category == "biz").count() as i64,
    );
    stats.insert("domains".to_string(), biz_by_domain.len() as i64);
    Ok(stats)
}

pub fn build_index(kb_root: &Path) -> Result<BTreeMap<String, i64>> {
    let mut transaction = FileTransaction::new();
    let result = build_index_in_transaction(kb_root, &mut transaction);
    transaction.finish(result)
}

fn render_panorama(entries: &[Entry]) -> Vec<u8> {
    let count = |pred: &dyn Fn(&Entry) -> bool| entries.iter().filter(|e| pred(e)).count();
    let mat = |m: &str| count(&|e| e.maturity == m);
    let cls = |c: &str| count(&|e| e.knowledge_class == c);

    let mut stage_counts: BTreeMap<String, usize> = BTreeMap::new();
    for e in entries {
        for ph in &e.applicable_phases {
            *stage_counts.entry(ph.clone()).or_insert(0) += 1;
        }
    }

    let mut lines = vec![
        "# Knowledge catalog (panorama)".to_string(),
        String::new(),
        format!(
            "- total: {}  ·  tech: {}  ·  biz: {}",
            entries.len(),
            count(&|e| e.category == "tech"),
            count(&|e| e.category == "biz")
        ),
        format!(
            "- maturity: draft={}, verified={}, proven={}",
            mat("draft"),
            mat("verified"),
            mat("proven")
        ),
        format!(
            "- class: point={}, causal={}, spatiotemporal={}",
            cls("point"),
            cls("causal"),
            cls("spatiotemporal")
        ),
        String::new(),
        "## Entries applicable per stage".to_string(),
        String::new(),
        "stage | count".to_string(),
        "--- | ---".to_string(),
    ];
    for (stage, n) in &stage_counts {
        lines.push(format!("{stage} | {n}"));
    }
    lines.push(String::new());
    lines.push("> Drill down: read a wiki `catalog.md` (B) for one-line entries, then the entry `.md` (C).".to_string());
    (lines.join("\n") + "\n").into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::knowledge::model::{save_entry, Evidence};
    use tempfile::tempdir;

    fn write_entry(root: &Path, id: &str, category: &str, domain: Option<&str>) -> PathBuf {
        let entry = Entry {
            id: id.to_string(),
            title: format!("title for {id}"),
            category: category.to_string(),
            domain: domain.map(String::from),
            kind: "decision".to_string(),
            guideline_polarity: None,
            maturity: "draft".to_string(),
            knowledge_class: "point".to_string(),
            layer: "L1".to_string(),
            tags: vec![],
            applicable_phases: vec![],
            evidence: Evidence::default(),
            history: vec![],
            body: "b".to_string(),
            path: None,
        };
        let path = if category == "biz" {
            root.join("biz-wiki")
                .join(domain.unwrap_or("_"))
                .join(format!("{id}.md"))
        } else {
            root.join("tech-wiki").join(format!("{id}.md"))
        };
        save_entry(&path, &entry).unwrap();
        path
    }

    // R4a: stats reflect total / tech / biz / distinct-domain counts.
    #[test]
    fn build_index_counts_total_tech_biz_domains() {
        let dir = tempdir().unwrap();
        let _ = write_entry(dir.path(), "TK-1", "tech", None);
        let _ = write_entry(dir.path(), "TK-2", "tech", None);
        let _ = write_entry(dir.path(), "BK-1", "biz", Some("ecommerce"));
        let _ = write_entry(dir.path(), "BK-2", "biz", Some("ads"));

        let stats = build_index(dir.path()).unwrap();

        assert_eq!(stats["total"], 4);
        assert_eq!(stats["tech"], 2);
        assert_eq!(stats["biz"], 2);
        assert_eq!(stats["domains"], 2);
    }

    // R4b: a null-domain biz entry is grouped under "_" (index lenient; schema strict).
    #[test]
    fn biz_null_domain_grouped_under_underscore() {
        let dir = tempdir().unwrap();
        let _ = write_entry(dir.path(), "BK-X", "biz", None);

        let stats = build_index(dir.path()).unwrap();

        assert!(stats["domains"] >= 1);
        assert!(dir
            .path()
            .join("biz-wiki")
            .join("_")
            .join(CATALOG_B)
            .exists());
    }

    // R4c: empty KB -> ok, all stats zero, no panic.
    #[test]
    fn empty_kb_does_not_panic_all_zero() {
        let dir = tempdir().unwrap();
        let stats = build_index(dir.path()).unwrap();
        assert_eq!(stats["total"], 0);
        assert_eq!(stats["tech"], 0);
        assert_eq!(stats["biz"], 0);
        assert_eq!(stats["domains"], 0);
    }

    #[test]
    fn rebuild_removes_catalogs_for_categories_that_no_longer_have_entries() {
        let dir = tempdir().unwrap();
        let tech = write_entry(dir.path(), "TK-STALE-CATALOG", "tech", None);
        let biz = write_entry(dir.path(), "BK-STALE-CATALOG", "biz", Some("ads"));
        build_index(dir.path()).unwrap();
        let tech_catalog = dir.path().join("tech-wiki").join(CATALOG_B);
        let biz_catalog = dir.path().join("biz-wiki/ads").join(CATALOG_B);
        assert!(tech_catalog.exists());
        assert!(biz_catalog.exists());

        std::fs::remove_file(tech).unwrap();
        std::fs::remove_file(biz).unwrap();
        build_index(dir.path()).unwrap();

        assert!(!tech_catalog.exists());
        assert!(!biz_catalog.exists());
        assert!(dir.path().join(CATALOG_A).exists());
    }

    #[cfg(unix)]
    #[test]
    fn entry_scan_does_not_follow_a_symlinked_wiki_root() {
        use std::os::unix::fs::symlink;

        let kb = tempdir().unwrap();
        let outside = tempdir().unwrap();
        write_entry(outside.path(), "TK-OUTSIDE", "tech", None);
        symlink(
            outside.path().join("tech-wiki"),
            kb.path().join("tech-wiki"),
        )
        .unwrap();

        assert!(iter_entries(kb.path()).is_empty());
    }
}
