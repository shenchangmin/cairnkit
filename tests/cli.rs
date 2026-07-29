//! Integration tests — drive the real `cairn` binary (mirrors the Python subprocess contract tests).

use std::path::{Path, PathBuf};
use std::process::Command;
use tempfile::TempDir;

fn bin() -> &'static str {
    env!("CARGO_BIN_EXE_cairn")
}

struct Out {
    code: i32,
    stdout: String,
    stderr: String,
}

fn run(root: &Path, args: &[&str]) -> Out {
    run_with_env(root, args, &[])
}

fn run_with_env(root: &Path, args: &[&str], environment: &[(&str, &Path)]) -> Out {
    let mut command = Command::new(bin());
    command.arg("--root").arg(root).args(args);
    for (name, value) in environment {
        command.env(name, value);
    }
    let o = command.output().unwrap();
    Out {
        code: o.status.code().unwrap_or(-1),
        stdout: String::from_utf8_lossy(&o.stdout).to_string(),
        stderr: String::from_utf8_lossy(&o.stderr).to_string(),
    }
}

fn project() -> TempDir {
    let d = tempfile::tempdir().unwrap();
    std::fs::write(
        d.path().join("cairnkit.yaml"),
        "project: demo\ndomain: ads\nknowledge_root: kb\nrepos:\n  - name: demo\n    path: .\n",
    )
    .unwrap();
    d
}

fn write_project_config(root: &Path, knowledge_root: &str) {
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(
        root.join("cairnkit.yaml"),
        format!(
            "project: demo\ndomain: ads\nknowledge_root: {knowledge_root}\nrepos:\n  - name: demo\n    path: .\n"
        ),
    )
    .unwrap();
}

fn write_shared_project_config(root: &Path, shared: &Path) {
    std::fs::create_dir_all(root).unwrap();
    std::fs::write(
        root.join("cairnkit.yaml"),
        format!(
            "project: demo\ndomain: ads\nknowledge_root: kb\nknowledge_repo:\n  local: {}\nrepos:\n  - name: demo\n    path: .\n",
            shared.display()
        ),
    )
    .unwrap();
}

fn git(root: &Path, args: &[&str]) -> std::process::Output {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .unwrap()
}

fn git_ok(root: &Path, args: &[&str]) {
    let output = git(root, args);
    assert!(
        output.status.success(),
        "git {args:?} failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
}

fn seed_remote_with_entry(remote: &Path, producer: &Path, id: &str) {
    std::fs::create_dir_all(remote).unwrap();
    git_ok(remote, &["init", "--bare"]);
    git_ok(remote, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    git_ok(
        producer.parent().unwrap(),
        &["init", "-b", "main", producer.to_str().unwrap()],
    );
    git_ok(producer, &["config", "user.email", "test@example.invalid"]);
    git_ok(producer, &["config", "user.name", "cairnkit test"]);
    write_tech_entry(
        producer,
        id,
        "A checkout-local remote is the only authorized source for cross-project knowledge hydration.",
    );
    git_ok(producer, &["add", "-A"]);
    git_ok(producer, &["commit", "-m", "seed shared knowledge"]);
    git_ok(
        producer,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git_ok(producer, &["push", "-u", "origin", "main"]);
}

fn write_tech_entry(kb_root: &Path, id: &str, body: &str) -> PathBuf {
    let path = kb_root.join("tech-wiki").join(format!("{id}.md"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        format!(
            "---\nid: {id}\ntitle: {id} title\ncategory: tech\ndomain: null\ntype: decision\nguideline_polarity: null\nmaturity: draft\nknowledge_class: causal\nlayer: L1\ntags: [shared]\napplicable_phases: [ARCHITECT_BACKEND]\nevidence: {{contributors: [test], sources: [], projects: [], last_referenced: null, ref_count: 0}}\nhistory: []\n---\n{body}\n"
        ),
    )
    .unwrap();
    path
}

fn write_biz_entry(kb_root: &Path, id: &str, domain: &str, body: &str) -> PathBuf {
    let path = kb_root
        .join("biz-wiki")
        .join(domain)
        .join(format!("{id}.md"));
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(
        &path,
        format!(
            "---\nid: {id}\ntitle: {id} title\ncategory: biz\ndomain: {domain}\ntype: decision\nguideline_polarity: null\nmaturity: draft\nknowledge_class: causal\nlayer: L2\ntags: [shared]\napplicable_phases: [ANALYSE_PRODUCT]\nevidence: {{contributors: [test], sources: [], projects: [], last_referenced: null, ref_count: 0}}\nhistory: []\n---\n{body}\n"
        ),
    )
    .unwrap();
    path
}

fn set_entry_layer(path: &Path, from: &str, to: &str) {
    let original = std::fs::read_to_string(path).unwrap();
    let needle = format!("layer: {from}");
    assert!(original.contains(&needle), "entry did not contain {needle}");
    std::fs::write(path, original.replace(&needle, &format!("layer: {to}"))).unwrap();
}

fn init(root: &Path) {
    assert_eq!(run(root, &["state", "init", "--run-id", "r1"]).code, 0);
}

fn write_artifact(root: &Path, name: &str) {
    let dir = root.join("docs/workflows/r1");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join(name), "x").unwrap();
}

fn json(s: &str) -> serde_json::Value {
    serde_json::from_str(s.trim()).unwrap()
}

// ---- state machine ----

#[test]
fn config_show_then_init() {
    let d = project();
    let r = run(d.path(), &["config", "show"]);
    assert_eq!(r.code, 0);
    assert_eq!(json(&r.stdout)["has_run"], false);
    init(d.path());
    assert_eq!(
        json(&run(d.path(), &["config", "show"]).stdout)["has_run"],
        true
    );
}

#[test]
fn config_rejects_non_normalized_or_external_knowledge_roots_before_writing() {
    let cases = [
        "../outside-traversal",
        "./docs/knowledge",
        "docs//knowledge",
        "docs/knowledge/",
    ];
    for knowledge_root in cases {
        let outer = tempfile::tempdir().unwrap();
        let root = outer.path().join("project");
        write_project_config(&root, knowledge_root);

        let r = run(&root, &["kb", "build-index"]);

        assert_eq!(r.code, 2, "accepted knowledge_root {knowledge_root:?}");
        assert!(r.stderr.contains("knowledge_root"), "{}", r.stderr);
        assert!(!outer.path().join("outside-traversal").exists());
        assert!(!root.join("docs/knowledge/knowledge-catalog.md").exists());
    }

    let outer = tempfile::tempdir().unwrap();
    let root = outer.path().join("project");
    let outside = outer.path().join("absolute-outside");
    write_project_config(&root, outside.to_str().unwrap());

    let r = run(&root, &["kb", "build-index"]);

    assert_eq!(r.code, 2, "accepted absolute knowledge_root");
    assert!(r.stderr.contains("knowledge_root"), "{}", r.stderr);
    assert!(!outside.exists());
}

#[test]
fn shared_repository_must_not_overlap_the_host_project() {
    for local in [".", "shared/knowledge"] {
        let outer = tempfile::tempdir().unwrap();
        let root = outer.path().join("project");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(
            root.join("cairnkit.yaml"),
            format!(
                "project: demo\nknowledge_root: kb\nknowledge_repo:\n  local: {local}\nrepos:\n  - name: demo\n    path: .\n"
            ),
        )
        .unwrap();

        let result = run(&root, &["kbrepo", "init"]);

        assert_eq!(result.code, 2, "accepted overlapping path {local:?}");
        assert!(result.stderr.contains("must not overlap"));
        assert!(!root.join(".git").exists());
        assert!(!root.join("shared/knowledge").exists());
    }
}

#[cfg(unix)]
#[test]
fn config_and_every_kb_write_entrypoint_reject_symlink_escape() {
    use std::os::unix::fs::symlink;

    let outer = tempfile::tempdir().unwrap();
    let root = outer.path().join("project");
    let outside = outer.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();

    write_project_config(&root, "linked-kb");
    symlink(&outside, root.join("linked-kb")).unwrap();
    let r = run(&root, &["config", "show"]);
    assert_eq!(r.code, 2, "accepted a symlinked knowledge_root");
    assert!(r.stderr.contains("symlink"), "{}", r.stderr);

    std::fs::remove_file(root.join("linked-kb")).unwrap();
    write_project_config(&root, "kb");
    std::fs::create_dir_all(root.join("kb")).unwrap();
    symlink(&outside, root.join("kb/tech-wiki")).unwrap();
    let from = root.join("docs/workflows/r1");
    let from = from.to_str().unwrap();
    let commands = vec![
        vec!["kb", "build-index"],
        vec!["kb", "extract", "--from", from],
        vec!["kb", "touch", "--from", from],
        vec!["lifecycle", "promote"],
        vec!["lifecycle", "decay"],
        vec!["lint", "--fix"],
    ];
    for command in commands {
        let r = run(&root, &command);
        assert_eq!(r.code, 2, "write entrypoint accepted symlink: {command:?}");
        assert!(r.stderr.contains("symlink"), "{}", r.stderr);
    }
    assert_eq!(std::fs::read_dir(&outside).unwrap().count(), 0);
    assert!(!root.join("kb/knowledge-catalog.md").exists());
}

#[test]
fn build_index_rejects_a_traversal_domain_before_catalog_write() {
    let outer = tempfile::tempdir().unwrap();
    let root = outer.path().join("project");
    write_project_config(&root, "kb");
    let entry_dir = root.join("kb/biz-wiki");
    std::fs::create_dir_all(&entry_dir).unwrap();
    std::fs::write(
        entry_dir.join("BK-X.md"),
        "---\nid: BK-X\ntitle: unsafe domain\ncategory: biz\ndomain: ../../../outside\ntype: decision\nmaturity: draft\nknowledge_class: point\nlayer: L1\ntags: []\napplicable_phases: [ARCHIVE]\nevidence: {}\nhistory: []\n---\nbody\n",
    )
    .unwrap();

    let r = run(&root, &["kb", "build-index"]);

    assert_eq!(r.code, 2, "build-index accepted a traversal domain");
    assert!(r.stderr.contains("domain"), "{}", r.stderr);
    assert!(!outer.path().join("outside/catalog.md").exists());
}

#[test]
fn generated_catalog_names_are_reserved_and_existing_entries_are_not_overwritten() {
    let d = project();
    let root = d.path();
    let reserved = root.join("kb/tech-wiki/catalog.md");
    std::fs::create_dir_all(reserved.parent().unwrap()).unwrap();
    let original = "---\nid: catalog\ntitle: must survive\ncategory: tech\ntype: decision\nmaturity: draft\nlayer: L3\napplicable_phases: [ARCHIVE]\n---\nThis manually created entry must not be replaced by a generated catalog file.\n";
    std::fs::write(&reserved, original).unwrap();

    let validate = run(root, &["kb", "validate", reserved.to_str().unwrap()]);
    assert_eq!(validate.code, 2);
    assert!(validate.stderr.contains("reserved"));
    let build = run(root, &["kb", "build-index"]);
    assert_eq!(build.code, 2);
    assert!(build.stderr.contains("catalog"));
    assert_eq!(std::fs::read_to_string(reserved).unwrap(), original);
}

#[test]
fn state_init_rejects_run_ids_that_can_escape_the_workflow_directory() {
    for run_id in ["../escape", "a/b", ".", "..", "-leading", "含中文"] {
        let d = project();
        let run_id_arg = format!("--run-id={run_id}");
        let r = run(d.path(), &["state", "init", run_id_arg.as_str()]);
        assert_eq!(r.code, 2, "unsafe run id accepted: {run_id:?}");
        assert!(r.stderr.contains("invalid run-id"));
        assert!(!d.path().join(".cairnkit/STATE.yaml").exists());
    }

    let d = project();
    let too_long = "a".repeat(129);
    let r = run(d.path(), &["state", "init", "--run-id", too_long.as_str()]);
    assert_eq!(r.code, 2);
    assert!(!d.path().join(".cairnkit/STATE.yaml").exists());
}

#[test]
fn state_new_rejects_an_unsafe_id_before_archiving_the_current_state() {
    let d = project();
    let root = d.path();
    init(root);
    let before = std::fs::read_to_string(root.join(".cairnkit/STATE.yaml")).unwrap();

    let r = run(root, &["state", "new", "--run-id", "../escape", "--force"]);

    assert_eq!(r.code, 2);
    assert_eq!(
        std::fs::read_to_string(root.join(".cairnkit/STATE.yaml")).unwrap(),
        before
    );
    let siblings: Vec<_> = std::fs::read_dir(root.join(".cairnkit"))
        .unwrap()
        .flatten()
        .map(|entry| entry.file_name().to_string_lossy().to_string())
        .filter(|name| name.starts_with("STATE.") && name != "STATE.yaml")
        .collect();
    assert!(siblings.is_empty());
}

#[test]
fn state_init_and_new_reject_existing_run_directories_before_state_mutation() {
    let d = project();
    let root = d.path();
    let stale = root.join("docs/workflows/r1/05-implement.md");
    std::fs::create_dir_all(stale.parent().unwrap()).unwrap();
    std::fs::write(&stale, "stale artifact\n").unwrap();

    let init_collision = run(root, &["state", "init", "--run-id", "r1"]);
    assert_eq!(init_collision.code, 2);
    assert!(init_collision.stderr.contains("already exists"));
    assert!(!root.join(".cairnkit/STATE.yaml").exists());
    assert_eq!(std::fs::read_to_string(&stale).unwrap(), "stale artifact\n");

    std::fs::remove_dir_all(root.join("docs/workflows/r1")).unwrap();
    init(root);
    run(root, &["state", "set-stage", "DONE"]);
    let before = std::fs::read_to_string(root.join(".cairnkit/STATE.yaml")).unwrap();
    let collision = root.join("docs/workflows/r2/01-product.md");
    std::fs::create_dir_all(collision.parent().unwrap()).unwrap();
    std::fs::write(&collision, "older run\n").unwrap();
    let new_collision = run(root, &["state", "new", "--run-id", "r2"]);
    assert_eq!(new_collision.code, 2);
    assert!(new_collision.stderr.contains("already exists"));
    assert_eq!(
        std::fs::read_to_string(root.join(".cairnkit/STATE.yaml")).unwrap(),
        before
    );
    assert_eq!(std::fs::read_to_string(collision).unwrap(), "older run\n");
}

#[cfg(unix)]
#[test]
fn state_writes_reject_symlinked_state_directories_and_temp_targets() {
    use std::os::unix::fs::symlink;

    let outer = tempfile::tempdir().unwrap();
    let root = outer.path().join("project");
    let outside = outer.path().join("outside");
    write_project_config(&root, "kb");
    std::fs::create_dir_all(&outside).unwrap();
    symlink(&outside, root.join(".cairnkit")).unwrap();

    let linked_dir = run(root.as_path(), &["state", "init", "--run-id", "r1"]);
    assert_eq!(linked_dir.code, 2);
    assert!(linked_dir.stderr.contains("symlink"));
    assert!(!outside.join("STATE.yaml").exists());
    assert!(!outside.join("STATE.yaml.tmp").exists());

    std::fs::remove_file(root.join(".cairnkit")).unwrap();
    std::fs::create_dir_all(root.join(".cairnkit")).unwrap();
    let outside_tmp = outside.join("outside-state.tmp");
    std::fs::write(&outside_tmp, "UNCHANGED\n").unwrap();
    symlink(&outside_tmp, root.join(".cairnkit/STATE.yaml.tmp")).unwrap();
    let linked_tmp = run(root.as_path(), &["state", "init", "--run-id", "r1"]);
    assert_eq!(linked_tmp.code, 2);
    assert!(linked_tmp.stderr.contains("symlink"));
    assert_eq!(std::fs::read_to_string(outside_tmp).unwrap(), "UNCHANGED\n");
    assert!(!root.join(".cairnkit/STATE.yaml").exists());
}

#[test]
fn state_load_treats_an_unsafe_persisted_run_id_as_corrupt() {
    let d = project();
    init(d.path());
    let path = d.path().join(".cairnkit/STATE.yaml");
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::write(&path, text.replace("run_id: r1", "run_id: ../escape")).unwrap();

    let r = run(d.path(), &["state", "show"]);
    assert_eq!(r.code, 4);
    assert!(r.stderr.contains("invalid run_id"));
}

#[test]
fn first_advance_is_intent_gate() {
    let d = project();
    init(d.path());
    let r = run(d.path(), &["state", "advance"]);
    assert_eq!(json(&r.stdout)["stage"], "INTENT_GATE");
}

#[test]
fn gate_refuses_missing_artifact_code_3() {
    let d = project();
    init(d.path());
    run(d.path(), &["state", "set-stage", "ANALYSE_PRODUCT"]);
    let r = run(d.path(), &["state", "advance"]);
    assert_eq!(r.code, 3);
    assert!(r.stderr.contains("missing"));
}

#[cfg(unix)]
#[test]
fn stage_gate_rejects_symlinked_directory_and_escaped_run_artifacts() {
    use std::os::unix::fs::symlink;

    let linked = project();
    init(linked.path());
    run(linked.path(), &["state", "set-stage", "ANALYSE_PRODUCT"]);
    let outside = tempfile::tempdir().unwrap();
    let outside_artifact = outside.path().join("01-product.md");
    std::fs::write(&outside_artifact, "outside artifact\n").unwrap();
    symlink(
        &outside_artifact,
        linked.path().join("docs/workflows/r1/01-product.md"),
    )
    .unwrap();
    let result = run(linked.path(), &["state", "advance"]);
    assert_eq!(result.code, 3);
    assert_eq!(
        json(&run(linked.path(), &["state", "show"]).stdout)["stage"],
        "ANALYSE_PRODUCT"
    );

    let directory = project();
    init(directory.path());
    run(directory.path(), &["state", "set-stage", "ANALYSE_PRODUCT"]);
    std::fs::create_dir(directory.path().join("docs/workflows/r1/01-product.md")).unwrap();
    assert_eq!(run(directory.path(), &["state", "advance"]).code, 3);

    let escaped = project();
    init(escaped.path());
    run(escaped.path(), &["state", "set-stage", "ANALYSE_PRODUCT"]);
    std::fs::remove_dir(escaped.path().join("docs/workflows/r1")).unwrap();
    symlink(outside.path(), escaped.path().join("docs/workflows/r1")).unwrap();
    assert_eq!(run(escaped.path(), &["state", "advance"]).code, 3);
}

#[cfg(unix)]
#[test]
fn import_state_and_artifact_gates_reject_symlinks_without_external_writes() {
    use std::os::unix::fs::symlink;

    let linked_state = project();
    let outside = tempfile::tempdir().unwrap();
    let outside_state = outside.path().join("outside-import-state.json");
    std::fs::create_dir_all(linked_state.path().join("docs/knowledge-import")).unwrap();
    symlink(
        &outside_state,
        linked_state
            .path()
            .join("docs/knowledge-import/import-state.json"),
    )
    .unwrap();
    let init_result = run(linked_state.path(), &["import", "init"]);
    assert_eq!(init_result.code, 2);
    assert!(!outside_state.exists());

    let linked_directory = project();
    std::fs::create_dir_all(linked_directory.path().join("docs")).unwrap();
    symlink(
        outside.path(),
        linked_directory.path().join("docs/knowledge-import"),
    )
    .unwrap();
    assert_eq!(run(linked_directory.path(), &["import", "init"]).code, 2);
    assert!(!outside.path().join("import-state.json").exists());

    let artifacts = project();
    assert_eq!(run(artifacts.path(), &["import", "init"]).code, 0);
    let outside_sources = outside.path().join("01-sources.md");
    std::fs::write(&outside_sources, "outside sources\n").unwrap();
    symlink(
        &outside_sources,
        artifacts.path().join("docs/knowledge-import/01-sources.md"),
    )
    .unwrap();
    let advanced = run(artifacts.path(), &["import", "advance"]);
    assert_eq!(advanced.code, 2);
    assert_eq!(
        json(&run(artifacts.path(), &["import", "show"]).stdout)["step"],
        "doc-collect"
    );
}

#[test]
fn clarify_pause_and_approval() {
    let d = project();
    init(d.path());
    run(d.path(), &["state", "set-stage", "ANALYSE_PRODUCT"]);
    write_artifact(d.path(), "01-product.md");
    run(d.path(), &["state", "advance"]); // -> CLARIFY_PRODUCT
    assert_eq!(
        json(&run(d.path(), &["state", "resume"]).stdout)["paused"],
        true
    );
    assert_eq!(run(d.path(), &["state", "advance"]).code, 3); // not approved
    run(d.path(), &["state", "approve-clarify"]);
    assert_eq!(
        json(&run(d.path(), &["state", "advance"]).stdout)["stage"],
        "ANALYSE_TECH"
    );
}

#[test]
fn advance_past_terminal_code_2() {
    let d = project();
    init(d.path());
    run(d.path(), &["state", "set-stage", "DONE"]);
    assert_eq!(run(d.path(), &["state", "advance"]).code, 2);
}

#[test]
fn corrupt_state_code_4() {
    let d = project();
    init(d.path());
    std::fs::write(d.path().join(".cairnkit/STATE.yaml"), "stage: INIT\n").unwrap();
    assert_eq!(run(d.path(), &["state", "show"]).code, 4);
}

#[test]
fn retry_then_block_then_unblock() {
    let d = project();
    init(d.path());
    for _ in 0..5 {
        run(d.path(), &["state", "fail", "--stage", "BUILD_VERIFY"]);
    }
    let s = run(d.path(), &["state", "show"]);
    assert!(json(&s.stdout)["blocked_reason"].is_string());
    assert_eq!(
        run(d.path(), &["state", "fail", "--stage", "IMPLEMENT"]).code,
        2
    );
    assert_eq!(run(d.path(), &["state", "unblock"]).code, 0);
}

#[test]
fn set_path_mode_validation() {
    let d = project();
    init(d.path());
    assert_eq!(run(d.path(), &["state", "set-path-mode", "lite"]).code, 0);
    assert_eq!(
        run(d.path(), &["state", "set-path-mode", "tooling"]).code,
        0
    );
    assert_eq!(run(d.path(), &["state", "set-path-mode", "turbo"]).code, 2);
    // typo close to the new mode is still rejected with code 2.
    assert_eq!(run(d.path(), &["state", "set-path-mode", "toling"]).code, 2);
}

/// A `tooling` run walks INIT -> DONE without E2E_VERIFY ever appearing or
/// `08-e2e.md` ever being demanded by the gate.
#[test]
fn tooling_walk_skips_e2e() {
    let d = project();
    let root = d.path();
    init(root);

    // tooling artifacts in advance-order; note 07-visual.md / 08-e2e.md are absent.
    let artifact_for = |stage: &str| -> Option<&'static str> {
        match stage {
            "ANALYSE_PRODUCT" => Some("01-product.md"),
            "ANALYSE_TECH" => Some("02-tech.md"),
            "ARCHITECT_BACKEND" => Some("03-arch.md"),
            "IMPLEMENT" => Some("05-implement.md"),
            "BUILD_VERIFY" => Some("06-build.md"),
            "TEST" => Some("09-test.md"),
            "ARCHIVE" => Some("10-archive.md"),
            _ => None,
        }
    };

    let stage_now = |root: &Path| -> String {
        json(&run(root, &["state", "show"]).stdout)["stage"]
            .as_str()
            .unwrap()
            .to_string()
    };

    let mut guard = 0;
    loop {
        let s = stage_now(root);
        if s == "DONE" {
            break;
        }
        assert_ne!(s, "E2E_VERIFY", "tooling must never enter E2E_VERIFY");
        if s == "INTENT_GATE" {
            assert_eq!(run(root, &["state", "set-path-mode", "tooling"]).code, 0);
            assert_eq!(
                json(&run(root, &["state", "show"]).stdout)["path_mode"],
                "tooling"
            );
        }
        if let Some(f) = artifact_for(&s) {
            write_artifact(root, f);
            if s == "ARCHIVE" {
                write_candidates(
                    &root.join("docs/workflows/r1"),
                    serde_json::Value::Array(vec![]),
                );
            }
        }
        // clear any CLARIFY pause
        if json(&run(root, &["state", "resume"]).stdout)["paused"] == true {
            run(root, &["state", "approve-clarify"]);
        }
        let adv = run(root, &["state", "advance"]);
        assert_eq!(
            adv.code, 0,
            "advance from {s} failed (code {}): {}",
            adv.code, adv.stderr
        );
        guard += 1;
        assert!(guard < 30, "tooling walk did not terminate");
    }

    let final_state = json(&run(root, &["state", "show"]).stdout);
    assert_eq!(final_state["stage"], "DONE");
    let history: Vec<String> = final_state["history"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    assert!(!history.contains(&"E2E_VERIFY".to_string()));
    assert!(!history.contains(&"VISUAL_REVIEW".to_string()));
    assert!(history.contains(&"BUILD_VERIFY".to_string()));
    assert!(history.contains(&"TEST".to_string()));
}

#[test]
fn archive_gate_requires_a_valid_candidate_list_even_when_it_is_empty() {
    let d = project();
    let root = d.path();
    init(root);
    run(root, &["state", "set-stage", "ARCHIVE"]);
    let run_dir = root.join("docs/workflows/r1");
    std::fs::create_dir_all(&run_dir).unwrap();
    std::fs::write(run_dir.join("10-archive.md"), "archive summary\n").unwrap();

    let missing = run(root, &["state", "advance"]);
    assert_eq!(missing.code, 3);
    assert!(missing.stderr.contains("knowledge-candidates.json"));

    std::fs::write(run_dir.join("knowledge-candidates.json"), "{}\n").unwrap();
    let malformed = run(root, &["state", "advance"]);
    assert_eq!(malformed.code, 3);
    assert!(malformed.stderr.contains("JSON list"));

    std::fs::write(run_dir.join("knowledge-candidates.json"), "[]\n").unwrap();
    let valid_empty = run(root, &["state", "advance"]);
    assert_eq!(valid_empty.code, 0, "{}", valid_empty.stderr);
    assert_eq!(json(&valid_empty.stdout)["stage"], "DONE");
}

#[test]
fn state_new_archives_after_done() {
    let d = project();
    let root = d.path();
    init(root);
    run(root, &["state", "set-stage", "DONE"]);

    let r = run(root, &["state", "new", "--run-id", "r2"]);
    assert_eq!(r.code, 0);
    let v = json(&r.stdout);
    assert_eq!(v["stage"], "INIT");
    assert_eq!(v["run_id"], "r2");
    // archive notice on stderr; a timestamped sibling exists.
    assert!(r.stderr.contains("archived previous STATE"));
    let siblings: Vec<_> = std::fs::read_dir(root.join(".cairnkit"))
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().to_string())
        .filter(|n| n.starts_with("STATE.") && n != "STATE.yaml")
        .collect();
    assert_eq!(siblings.len(), 1, "exactly one archive sibling expected");
}

#[test]
fn state_new_refuses_in_progress_without_force() {
    let d = project();
    let root = d.path();
    init(root);
    run(root, &["state", "set-stage", "ANALYSE_PRODUCT"]);

    // in-progress without --force -> code 2.
    assert_eq!(run(root, &["state", "new", "--run-id", "r2"]).code, 2);
    // STATE still on the old run.
    assert_eq!(json(&run(root, &["state", "show"]).stdout)["run_id"], "r1");

    // with --force -> code 0 and a fresh run.
    let forced = run(root, &["state", "new", "--run-id", "r2", "--force"]);
    assert_eq!(forced.code, 0);
    let v = json(&forced.stdout);
    assert_eq!(v["stage"], "INIT");
    assert_eq!(v["run_id"], "r2");
}

#[test]
fn intent_classify() {
    let d = project();
    assert_eq!(
        json(&run(d.path(), &["intent", "classify", "--text", "fix a typo"]).stdout)["path_mode"],
        "single"
    );
}

// ---- knowledge layer ----

fn kb_entry(root: &Path) -> PathBuf {
    let p = root.join("kb/tech-wiki/TK-001.md");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(&p, "---\nid: TK-001\ntitle: Pagination\ncategory: tech\ndomain: null\ntype: decision\nguideline_polarity: null\nmaturity: draft\nknowledge_class: causal\nlayer: L1\ntags: [mysql]\napplicable_phases: [ARCHITECT_BACKEND]\nevidence: {contributors: [you], sources: [], projects: [], last_referenced: null, ref_count: 0}\nhistory: []\n---\nKeyset beats OFFSET under deep paging because it avoids scanning and discarding rows here.\n").unwrap();
    p
}

#[test]
fn kb_validate_build_query() {
    let d = project();
    let p = kb_entry(d.path());
    assert_eq!(
        run(d.path(), &["kb", "validate", p.to_str().unwrap()]).code,
        0
    );
    assert_eq!(
        json(&run(d.path(), &["kb", "build-index"]).stdout)["total"],
        1
    );
    let q = run(
        d.path(),
        &[
            "kb",
            "query",
            "--stage",
            "ARCHITECT_BACKEND",
            "--budget",
            "2",
        ],
    );
    let v = json(&q.stdout);
    assert_eq!(v["injected_ids"][0], "TK-001");
    assert_eq!(v["over_budget"], true); // never-silent budget
}

#[test]
fn kb_validate_rejects_bad_entry() {
    let d = project();
    let p = d.path().join("kb/tech-wiki/TK-9.md");
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    // tech entry with a domain -> schema violation
    std::fs::write(&p, "---\nid: TK-9\ntitle: t\ncategory: tech\ndomain: oops\ntype: decision\nmaturity: draft\nlayer: L1\napplicable_phases: [IMPLEMENT]\n---\nbody here long enough.\n").unwrap();
    assert_eq!(
        run(d.path(), &["kb", "validate", p.to_str().unwrap()]).code,
        2
    );
}

#[test]
fn kb_extract_requires_valid_candidates_and_never_overwrites_an_existing_entry() {
    let d = project();
    let root = d.path();
    let run_dir = root.join("docs/workflows/r1");
    std::fs::create_dir_all(&run_dir).unwrap();

    let missing = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );
    assert_eq!(missing.code, 2);
    assert!(missing.stderr.contains("knowledge-candidates.json"));

    std::fs::write(run_dir.join("knowledge-candidates.json"), "{malformed\n").unwrap();
    let malformed = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );
    assert_eq!(malformed.code, 2);
    assert!(malformed.stderr.contains("malformed"));

    std::fs::write(run_dir.join("knowledge-candidates.json"), "{}\n").unwrap();
    let not_a_list = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );
    assert_eq!(not_a_list.code, 2);
    assert!(not_a_list.stderr.contains("JSON list"));

    let existing = kb_entry(root);
    let original = std::fs::read_to_string(&existing).unwrap();
    write_candidates(
        &run_dir,
        serde_json::json!([{
            "id": "TK-001",
            "title": "Do not overwrite",
            "category": "tech",
            "type": "decision",
            "knowledge_class": "causal",
            "layer": "L3",
            "tags": ["safety"],
            "applicable_phases": ["IMPLEMENT"],
            "body": "A newly extracted candidate with a reused identifier must be rejected so established maturity, evidence, history, and content remain intact."
        }]),
    );
    let conflict = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );
    assert_eq!(conflict.code, 0, "{}", conflict.stderr);
    let report = json(&conflict.stdout);
    assert!(report["written"].as_array().unwrap().is_empty());
    assert!(report["rejected"][0]["reasons"][0]
        .as_str()
        .unwrap()
        .contains("already exists"));
    assert_eq!(std::fs::read_to_string(existing).unwrap(), original);
}

#[test]
fn kb_extract_propagates_a_destination_write_failure() {
    let d = project();
    let root = d.path();
    let run_dir = root.join("docs/workflows/r1");
    write_candidates(&run_dir, serde_json::json!([candidate_pass()]));
    std::fs::create_dir_all(root.join("kb")).unwrap();
    std::fs::write(root.join("kb/tech-wiki"), "not a directory\n").unwrap();

    let result = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );

    assert_eq!(result.code, 2);
    assert!(!root.join("kb/tech-wiki/TK-100.md").exists());
}

#[test]
fn kb_extract_rolls_back_earlier_entries_when_a_later_write_fails() {
    let d = project();
    let root = d.path();
    let run_dir = root.join("docs/workflows/r1");
    write_candidates(
        &run_dir,
        serde_json::json!([
            candidate_pass(),
            {
                "id": "BK-ATOMIC",
                "title": "Atomic extraction",
                "category": "biz",
                "domain": "blocked",
                "type": "process",
                "knowledge_class": "causal",
                "layer": "L3",
                "tags": ["atomic"],
                "applicable_phases": ["ANALYSE_PRODUCT"],
                "body": "A later destination failure must roll back every earlier accepted knowledge entry so extraction is all-or-nothing."
            }
        ]),
    );
    std::fs::create_dir_all(root.join("kb/biz-wiki")).unwrap();
    std::fs::write(root.join("kb/biz-wiki/blocked"), "not a directory\n").unwrap();

    let result = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );

    assert_eq!(result.code, 2);
    assert!(!root.join("kb/tech-wiki/TK-100.md").exists());
    assert_eq!(
        std::fs::read_to_string(root.join("kb/biz-wiki/blocked")).unwrap(),
        "not a directory\n"
    );
}

#[test]
fn kb_extract_rejects_case_aliased_destination_paths_portably() {
    let d = project();
    let root = d.path();
    let run_dir = root.join("docs/workflows/r1");
    let mut upper = candidate_pass();
    upper["id"] = serde_json::json!("TK-CASE");
    upper["title"] = serde_json::json!("Uppercase portable path");
    let mut lower = candidate_pass();
    lower["id"] = serde_json::json!("TK-case");
    lower["title"] = serde_json::json!("Lowercase portable path");
    write_candidates(&run_dir, serde_json::json!([upper, lower]));

    let result = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );

    assert_eq!(result.code, 2, "{}", result.stdout);
    assert!(result.stderr.contains("portable path collision"));
    assert!(!root.join("kb/tech-wiki/TK-CASE.md").exists());
    assert!(!root.join("kb/tech-wiki/TK-case.md").exists());
}

#[test]
fn kb_extract_rejects_a_case_alias_of_an_existing_entry_portably() {
    let d = project();
    let root = d.path();
    let first_run = root.join("docs/workflows/first");
    let mut upper = candidate_pass();
    upper["id"] = serde_json::json!("TK-CASE-EXISTING");
    upper["title"] = serde_json::json!("Portable existing identifier");
    write_candidates(&first_run, serde_json::json!([upper]));
    let first = run(
        root,
        &["kb", "extract", "--from", first_run.to_str().unwrap()],
    );
    assert_eq!(first.code, 0, "{}", first.stderr);
    let existing = root.join("kb/tech-wiki/TK-CASE-EXISTING.md");
    let original = std::fs::read_to_string(&existing).unwrap();

    let second_run = root.join("docs/workflows/second");
    let mut lower = candidate_pass();
    lower["id"] = serde_json::json!("TK-case-existing");
    lower["title"] = serde_json::json!("Portable colliding identifier");
    write_candidates(&second_run, serde_json::json!([lower]));
    let second = run(
        root,
        &["kb", "extract", "--from", second_run.to_str().unwrap()],
    );

    assert_eq!(second.code, 0, "{}", second.stderr);
    let report = json(&second.stdout);
    assert!(report["written"].as_array().unwrap().is_empty());
    assert!(report["rejected"][0]["reasons"][0]
        .as_str()
        .unwrap()
        .contains("portable path collision"));
    assert_eq!(std::fs::read_to_string(existing).unwrap(), original);
}

#[test]
fn kb_extract_rejects_unicode_normalization_aliases_before_writing() {
    let d = project();
    let root = d.path();
    let run_dir = root.join("docs/workflows/r1");
    let mut composed = candidate_pass();
    composed["id"] = serde_json::json!("TK-é");
    composed["title"] = serde_json::json!("Composed Unicode path");
    let mut decomposed = candidate_pass();
    decomposed["id"] = serde_json::json!("TK-e\u{301}");
    decomposed["title"] = serde_json::json!("Decomposed Unicode path");
    write_candidates(&run_dir, serde_json::json!([composed, decomposed]));

    let result = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );

    assert_eq!(result.code, 0, "{}", result.stderr);
    let report = json(&result.stdout);
    assert!(report["written"].as_array().unwrap().is_empty());
    assert_eq!(report["rejected"].as_array().unwrap().len(), 2);
    assert!(!root.join("kb/tech-wiki/TK-é.md").exists());
    assert!(!root.join("kb/tech-wiki/TK-e\u{301}.md").exists());
}

#[test]
fn kb_extract_blocks_raw_credentials_without_disclosing_or_copying_them() {
    let d = project();
    let root = d.path();
    let run_dir = root.join("docs/workflows/r1");
    let token = "ghp_abcdefghijklmnopqrstuvwxyz123456";
    let mut candidate = candidate_pass();
    candidate["body"] = serde_json::json!(format!(
        "This otherwise valid candidate accidentally contains a raw credential {token} and must never enter knowledge."
    ));
    write_candidates(&run_dir, serde_json::json!([candidate]));

    let result = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );

    assert_eq!(result.code, 2);
    assert!(result.stderr.contains("credential material"));
    assert!(!result.stderr.contains(token));
    assert!(!root.join("kb/tech-wiki/TK-100.md").exists());
}

#[test]
fn kb_extract_redacts_a_credential_shaped_id_decoded_from_json_escapes() {
    let d = project();
    let root = d.path();
    let run_dir = root.join("docs/workflows/r1");
    std::fs::create_dir_all(&run_dir).unwrap();
    let decoded_id = "TK-ghp_abcdefghijklmnopqrstuvwxyz654321";
    let encoded_candidates = r#"[{"id":"TK-ghp_\u0061bcdefghijklmnopqrstuvwxyz654321","title":"Escaped identifier","category":"tech","type":"pitfall","knowledge_class":"causal","layer":"L3","applicable_phases":["IMPLEMENT"],"tags":["security"],"body":"A decoded credential-shaped identifier must be rejected without ever echoing the sensitive value in diagnostics."}]"#;
    std::fs::write(
        run_dir.join("knowledge-candidates.json"),
        encoded_candidates,
    )
    .unwrap();

    let result = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );

    assert_eq!(result.code, 2);
    assert!(result.stderr.contains("credential material"));
    assert!(!result.stderr.contains(decoded_id));
    assert!(!root
        .join("kb/tech-wiki")
        .join(format!("{decoded_id}.md"))
        .exists());
}

#[test]
fn kb_extract_scans_decoded_json_before_echoing_rejected_candidate_fields() {
    let d = project();
    let root = d.path();
    let run_dir = root.join("docs/workflows/r1");
    std::fs::create_dir_all(&run_dir).unwrap();
    let decoded_title = "ghp_abcdefghijklmnopqrstuvwxyz778811";
    let encoded_candidates = r#"[{"id":"TK-SHORT-ESCAPED","title":"ghp_\u0061bcdefghijklmnopqrstuvwxyz778811","category":"tech","type":"pitfall","knowledge_class":"causal","layer":"L3","applicable_phases":["IMPLEMENT"],"tags":[],"body":"too short"}]"#;
    std::fs::write(
        run_dir.join("knowledge-candidates.json"),
        encoded_candidates,
    )
    .unwrap();

    let result = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );

    assert_eq!(result.code, 2);
    assert!(result.stderr.contains("credential material"));
    assert!(!result.stderr.contains(decoded_title));
    assert!(!result.stdout.contains(decoded_title));
}

#[test]
fn kb_build_index_rolls_back_earlier_catalogs_when_a_later_target_fails() {
    let d = project();
    let root = d.path();
    write_tech_entry(
        &root.join("kb"),
        "TK-INDEX-ATOMIC",
        "The technical entry forces the first generated catalog write in this regression test.",
    );
    write_biz_entry(
        &root.join("kb"),
        "BK-INDEX-ATOMIC",
        "blocked",
        "The business entry forces a later domain catalog write that cannot replace a directory.",
    );
    std::fs::create_dir(root.join("kb/biz-wiki/blocked/catalog.md")).unwrap();

    let result = run(root, &["kb", "build-index"]);

    assert_eq!(result.code, 2);
    assert!(!root.join("kb/tech-wiki/catalog.md").exists());
    assert!(!root.join("kb/knowledge-catalog.md").exists());
    assert!(root.join("kb/biz-wiki/blocked/catalog.md").is_dir());
}

#[test]
fn kb_build_index_rejects_case_aliased_domain_catalog_paths_portably() {
    let d = project();
    let root = d.path();
    write_biz_entry(
        &root.join("kb"),
        "BK-DOMAIN-UPPER",
        "Ads",
        "A portable knowledge repository cannot assign two generated catalogs to domain paths that differ only by case.",
    );
    write_biz_entry(
        &root.join("kb"),
        "BK-DOMAIN-LOWER",
        "ads",
        "Case-insensitive filesystems would alias these domain directories and silently replace one generated catalog.",
    );

    let result = run(root, &["kb", "build-index"]);

    assert_eq!(result.code, 2, "{}", result.stdout);
    assert!(result.stderr.contains("portable path collision"));
    assert!(!root.join("kb/biz-wiki/Ads/catalog.md").exists());
    assert!(!root.join("kb/biz-wiki/ads/catalog.md").exists());
    assert!(!root.join("kb/knowledge-catalog.md").exists());
}

#[test]
fn kb_extract_rejects_a_case_alias_of_an_existing_business_domain() {
    let d = project();
    let root = d.path();
    let candidate = |id: &str, domain: &str| {
        serde_json::json!({
            "id": id,
            "title": format!("Portable domain {domain}"),
            "category": "biz",
            "domain": domain,
            "type": "process",
            "knowledge_class": "causal",
            "layer": "L3",
            "applicable_phases": ["ANALYSE_PRODUCT"],
            "tags": ["portable"],
            "body": "Business domain directories must remain unambiguous when a knowledge repository moves between supported filesystems."
        })
    };
    let first_run = root.join("docs/workflows/domain-first");
    write_candidates(&first_run, serde_json::json!([candidate("BK-A", "Ads")]));
    let first = run(
        root,
        &["kb", "extract", "--from", first_run.to_str().unwrap()],
    );
    assert_eq!(first.code, 0, "{}", first.stderr);

    let second_run = root.join("docs/workflows/domain-second");
    write_candidates(&second_run, serde_json::json!([candidate("BK-B", "ads")]));
    let second = run(
        root,
        &["kb", "extract", "--from", second_run.to_str().unwrap()],
    );

    assert_eq!(second.code, 0, "{}", second.stderr);
    let report = json(&second.stdout);
    assert!(report["written"].as_array().unwrap().is_empty());
    assert!(report["rejected"][0]["reasons"][0]
        .as_str()
        .unwrap()
        .contains("portable path collision"));
    assert!(!root.join("kb/biz-wiki/ads/BK-B.md").exists());
}

#[test]
fn reference_loop_drives_promotion() {
    let d = project();
    kb_entry(d.path());
    let run_dir = d.path().join("docs/workflows/r1");
    std::fs::create_dir_all(&run_dir).unwrap();
    std::fs::write(
        run_dir.join("03-arch.md"),
        r#"{"knowledgeReferences":[{"id":"TK-001"}]}"#,
    )
    .unwrap();
    assert_eq!(
        run(
            d.path(),
            &["kb", "touch", "--from", run_dir.to_str().unwrap()]
        )
        .code,
        0
    );
    assert!(
        json(&run(d.path(), &["lifecycle", "promote"]).stdout)["promoted"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("TK-001"))
    );
}

#[test]
fn lifecycle_rejects_noncanonical_or_impossible_reference_dates() {
    let d = project();
    let entry = write_tech_entry(
        &d.path().join("kb"),
        "TK-INVALID-REFERENCE-DATE",
        "Lifecycle decisions must never use an invalid evidence date.",
    );
    let invalid = std::fs::read_to_string(&entry)
        .unwrap()
        .replace("last_referenced: null", "last_referenced: 2026-99-99");
    std::fs::write(&entry, &invalid).unwrap();

    let result = run(d.path(), &["lifecycle", "decay"]);

    assert_eq!(result.code, 2);
    assert!(result
        .stderr
        .contains("last_referenced must use YYYY-MM-DD"));
    assert_eq!(std::fs::read_to_string(entry).unwrap(), invalid);
}

#[test]
fn shared_sync_in_pulls_then_hydrates_the_project_knowledge_root() {
    let outer = tempfile::tempdir().unwrap();
    let remote = outer.path().join("remote.git");
    let producer = outer.path().join("producer");
    let shared = outer.path().join("shared");
    let project = outer.path().join("project");

    let output = Command::new("git")
        .args(["init", "--bare", remote.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    git_ok(&remote, &["symbolic-ref", "HEAD", "refs/heads/main"]);
    let output = Command::new("git")
        .args(["init", "-b", "main", producer.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    git_ok(&producer, &["config", "user.email", "test@example.invalid"]);
    git_ok(&producer, &["config", "user.name", "cairnkit test"]);
    write_tech_entry(
        &producer,
        "TK-SHARED-1",
        "The first shared decision is long enough to be a durable cross-project knowledge entry.",
    );
    git_ok(&producer, &["add", "-A"]);
    git_ok(&producer, &["commit", "-m", "seed shared knowledge"]);
    git_ok(
        &producer,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git_ok(&producer, &["push", "-u", "origin", "main"]);
    let output = Command::new("git")
        .args(["clone", remote.to_str().unwrap(), shared.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    write_tech_entry(
        &producer,
        "TK-SHARED-2",
        "The second decision exists only on the remote until workflow initialization pulls it.",
    );
    git_ok(&producer, &["add", "-A"]);
    git_ok(&producer, &["commit", "-m", "add second shared entry"]);
    git_ok(&producer, &["push"]);
    assert!(!shared.join("tech-wiki/TK-SHARED-2.md").exists());

    write_shared_project_config(&project, &shared);
    let synced = run(&project, &["kbrepo", "sync-in"]);

    assert_eq!(synced.code, 0, "{}", synced.stderr);
    let report = json(&synced.stdout);
    assert_eq!(report["configured"], true);
    assert_eq!(report["pull"]["pulled"], true);
    assert!(project.join("kb/tech-wiki/TK-SHARED-1.md").exists());
    assert!(project.join("kb/tech-wiki/TK-SHARED-2.md").exists());
    let query = run(
        &project,
        &[
            "kb",
            "query",
            "--stage",
            "ARCHITECT_BACKEND",
            "--budget",
            "300",
        ],
    );
    assert_eq!(query.code, 0, "{}", query.stderr);
    assert!(json(&query.stdout)["injected_ids"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("TK-SHARED-2")));
}

#[test]
fn shared_sync_in_ignores_global_remote_injection_and_uses_only_local_tracking_config() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let decoy_remote = outer.path().join("decoy.git");
    let decoy_producer = outer.path().join("decoy-producer");
    let legitimate_remote = outer.path().join("legitimate.git");
    let legitimate_producer = outer.path().join("legitimate-producer");
    let fake_home = outer.path().join("fake-home");
    seed_remote_with_entry(&decoy_remote, &decoy_producer, "TK-GLOBAL-DECOY");
    seed_remote_with_entry(&legitimate_remote, &legitimate_producer, "TK-LOCAL-SOURCE");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    std::fs::create_dir_all(&fake_home).unwrap();
    let global_config = fake_home.join(".gitconfig");
    for (key, value) in [
        (
            "remote.decoy.url".to_string(),
            decoy_remote.to_string_lossy().to_string(),
        ),
        (format!("branch.{branch}.remote"), "decoy".to_string()),
        (
            format!("branch.{branch}.merge"),
            "refs/heads/main".to_string(),
        ),
    ] {
        git_ok(
            outer.path(),
            &[
                "config",
                "--file",
                global_config.to_str().unwrap(),
                &key,
                &value,
            ],
        );
    }

    let local_only = run_with_env(
        &project,
        &["kbrepo", "sync-in"],
        &[("HOME", fake_home.as_path())],
    );
    assert_eq!(local_only.code, 0, "{}", local_only.stderr);
    assert_eq!(json(&local_only.stdout)["pull"]["pulled"], false);
    assert!(!shared.join("tech-wiki/TK-GLOBAL-DECOY.md").exists());
    assert!(!project.join("kb/tech-wiki/TK-GLOBAL-DECOY.md").exists());

    git_ok(
        &shared,
        &[
            "remote",
            "add",
            "legitimate",
            legitimate_remote.to_str().unwrap(),
        ],
    );
    git_ok(
        &shared,
        &["config", &format!("branch.{branch}.remote"), "legitimate"],
    );
    git_ok(
        &shared,
        &[
            "config",
            &format!("branch.{branch}.merge"),
            "refs/heads/main",
        ],
    );
    let pulled = run_with_env(
        &project,
        &["kbrepo", "sync-in"],
        &[("HOME", fake_home.as_path())],
    );
    assert_eq!(pulled.code, 0, "{}", pulled.stderr);
    assert_eq!(json(&pulled.stdout)["pull"]["pulled"], true);
    assert!(project.join("kb/tech-wiki/TK-LOCAL-SOURCE.md").exists());
    assert!(!project.join("kb/tech-wiki/TK-GLOBAL-DECOY.md").exists());
}

#[test]
fn shared_sync_in_treats_a_checkout_local_relative_url_as_a_literal_path() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let legitimate_remote = outer.path().join("literal-legitimate.git");
    let legitimate_producer = outer.path().join("literal-legitimate-producer");
    let decoy_remote = outer.path().join("literal-decoy.git");
    let decoy_producer = outer.path().join("literal-decoy-producer");
    let fake_home = outer.path().join("fake-home");
    let relative_url = "../literal-legitimate.git";
    seed_remote_with_entry(
        &legitimate_remote,
        &legitimate_producer,
        "TK-LITERAL-LOCAL-PULL",
    );
    seed_remote_with_entry(&decoy_remote, &decoy_producer, "TK-REMOTE-NAME-DECOY");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    git_ok(&shared, &["remote", "add", "local", relative_url]);
    git_ok(
        &shared,
        &["config", &format!("branch.{branch}.remote"), "local"],
    );
    git_ok(
        &shared,
        &[
            "config",
            &format!("branch.{branch}.merge"),
            "refs/heads/main",
        ],
    );
    std::fs::create_dir_all(&fake_home).unwrap();
    git_ok(
        outer.path(),
        &[
            "config",
            "--file",
            fake_home.join(".gitconfig").to_str().unwrap(),
            &format!("remote.{relative_url}.url"),
            decoy_remote.to_str().unwrap(),
        ],
    );

    let result = run_with_env(
        &project,
        &["kbrepo", "sync-in"],
        &[("HOME", fake_home.as_path())],
    );

    assert_eq!(result.code, 0, "{}", result.stderr);
    assert!(project
        .join("kb/tech-wiki/TK-LITERAL-LOCAL-PULL.md")
        .exists());
    assert!(!project
        .join("kb/tech-wiki/TK-REMOTE-NAME-DECOY.md")
        .exists());
}

#[test]
fn shared_pull_rewrite_error_names_the_fetch_operation() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let configured_remote = outer.path().join("pull-configured.git");
    let rewritten_remote = outer.path().join("pull-rewritten.git");
    let producer = outer.path().join("pull-producer");
    seed_remote_with_entry(&configured_remote, &producer, "TK-PULL-REWRITE");
    std::fs::create_dir_all(&rewritten_remote).unwrap();
    git_ok(&rewritten_remote, &["init", "--bare"]);
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    git_ok(
        &shared,
        &[
            "remote",
            "add",
            "origin",
            configured_remote.to_str().unwrap(),
        ],
    );
    git_ok(
        &shared,
        &["config", &format!("branch.{branch}.remote"), "origin"],
    );
    git_ok(
        &shared,
        &[
            "config",
            &format!("branch.{branch}.merge"),
            "refs/heads/main",
        ],
    );
    git_ok(
        &shared,
        &[
            "config",
            &format!("url.{}.insteadOf", rewritten_remote.display()),
            configured_remote.to_str().unwrap(),
        ],
    );

    let result = run(&project, &["kbrepo", "pull"]);

    assert_eq!(result.code, 2);
    assert!(
        result.stderr.contains("knowledge pull"),
        "{}",
        result.stderr
    );
    assert!(result.stderr.contains("fetch target"), "{}", result.stderr);
    assert!(!result.stderr.contains("publication"), "{}", result.stderr);
}

#[test]
fn shared_sync_in_rejects_secret_paths_without_echoing_pull_details() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let remote = outer.path().join("secret-path-remote.git");
    let producer = outer.path().join("secret-path-producer");
    let token = "ghp_abcdefghijklmnopqrstuvwxyz667788";
    seed_remote_with_entry(&remote, &producer, "TK-SAFE-PULL-ENTRY");
    std::fs::create_dir_all(producer.join("team-conventions")).unwrap();
    std::fs::write(
        producer
            .join("team-conventions")
            .join(format!("{token}.md")),
        "Benign text under a credential-shaped remote path.\n",
    )
    .unwrap();
    git_ok(&producer, &["add", "-A"]);
    git_ok(&producer, &["commit", "-m", "add unsafe remote path"]);
    git_ok(&producer, &["push", "origin", "main"]);
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    git_ok(
        &shared,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git_ok(
        &shared,
        &["config", &format!("branch.{branch}.remote"), "origin"],
    );
    git_ok(
        &shared,
        &[
            "config",
            &format!("branch.{branch}.merge"),
            "refs/heads/main",
        ],
    );

    let result = run(&project, &["kbrepo", "sync-in"]);

    assert_eq!(result.code, 2);
    assert!(result.stderr.contains("credential material"));
    assert!(!result.stdout.contains(token));
    assert!(!result.stderr.contains(token));
    assert!(!project.join("kb/tech-wiki/TK-SAFE-PULL-ENTRY.md").exists());
}

#[test]
fn shared_sync_in_rolls_back_every_file_when_a_later_copy_fails() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    write_biz_entry(
        &shared,
        "BK-ATOMIC-IN",
        "ads",
        "This business entry is hydrated first and must be removed if a later hydration fails.",
    );
    write_tech_entry(
        &shared,
        "TK-ATOMIC-IN",
        "This technical entry targets the deliberately invalid project-local wiki path.",
    );
    std::fs::create_dir_all(project.join("kb")).unwrap();
    std::fs::write(project.join("kb/tech-wiki"), "not a directory\n").unwrap();

    let result = run(&project, &["kbrepo", "sync-in"]);

    assert_eq!(result.code, 2);
    assert!(!project.join("kb/biz-wiki/ads/BK-ATOMIC-IN.md").exists());
    assert_eq!(
        std::fs::read_to_string(project.join("kb/tech-wiki")).unwrap(),
        "not a directory\n"
    );
}

#[test]
fn shared_sync_degrades_without_remote_and_contributes_without_commit_or_push() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    let local_entry = write_tech_entry(
        &project.join("kb"),
        "TK-LOCAL-1",
        "A locally extracted insight should be contributed to the configured shared checkout.",
    );
    set_entry_layer(&local_entry, "L1", "L3");

    let inbound = run(&project, &["kbrepo", "sync-in"]);
    assert_eq!(inbound.code, 0, "{}", inbound.stderr);
    assert_eq!(json(&inbound.stdout)["pull"]["pulled"], false);
    let outbound = run(&project, &["kbrepo", "sync-out"]);

    assert_eq!(outbound.code, 0, "{}", outbound.stderr);
    let report = json(&outbound.stdout);
    assert_eq!(report["configured"], true);
    assert!(report["copied"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("TK-LOCAL-1")));
    assert!(shared.join("tech-wiki/TK-LOCAL-1.md").exists());
    assert!(!git(&shared, &["status", "--porcelain"]).stdout.is_empty());
    assert!(!git(&shared, &["rev-parse", "--verify", "HEAD"])
        .status
        .success());
}

#[test]
fn shared_sync_out_requires_new_entries_to_enter_as_unreviewed_l3() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    write_tech_entry(
        &project.join("kb"),
        "TK-FORGED-REVIEW",
        "A project-local entry must not become reviewed cross-project knowledge without promotion.",
    );

    let result = run(&project, &["kbrepo", "sync-out"]);

    assert_eq!(result.code, 2);
    assert!(result
        .stderr
        .contains("must enter the shared repository at L3"));
    assert!(!shared.join("tech-wiki/TK-FORGED-REVIEW.md").exists());
}

#[test]
fn shared_sync_out_sanitizes_new_entry_evidence_before_maturity_derivation() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let local = write_tech_entry(
        &project.join("kb"),
        "TK-FORGED-NEW-EVIDENCE",
        "A new project contribution cannot pre-seed cross-project evidence before shared review.",
    );
    set_entry_layer(&local, "L1", "L3");
    let forged_evidence = std::fs::read_to_string(&local)
        .unwrap()
        .replace("projects: []", "projects: [forged-a, forged-b]")
        .replace("ref_count: 0", "ref_count: 1")
        .replace(
            "history: []",
            "history:\n- date: 2026-07-28\n  update_type: promote\n  by: system\n- date: 2026-07-28\n  update_type: promote\n  by: system",
        );
    std::fs::write(&local, forged_evidence).unwrap();

    let admitted = run(&project, &["kbrepo", "sync-out"]);
    assert_eq!(admitted.code, 0, "{}", admitted.stderr);
    let shared_entry = shared.join("tech-wiki/TK-FORGED-NEW-EVIDENCE.md");
    let shared_text = std::fs::read_to_string(&shared_entry).unwrap();
    assert!(shared_text.contains("maturity: draft"));
    assert!(!shared_text.contains("forged-a"));
    assert!(!shared_text.contains("forged-b"));
    assert!(!shared_text.contains("update_type: promote"));

    let forged_promotion = std::fs::read_to_string(&local)
        .unwrap()
        .replace("maturity: draft", "maturity: proven");
    std::fs::write(&local, forged_promotion).unwrap();
    let rejected = run(&project, &["kbrepo", "sync-out"]);
    assert_eq!(rejected.code, 0, "{}", rejected.stderr);
    assert!(json(&rejected.stdout)["conflicts"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("TK-FORGED-NEW-EVIDENCE")));
    assert!(std::fs::read_to_string(shared_entry)
        .unwrap()
        .contains("maturity: draft"));
}

#[test]
fn shared_sync_out_keeps_layer_authority_in_the_shared_checkout() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let local = write_tech_entry(
        &project.join("kb"),
        "TK-FORGED-LAYER",
        "A local edit must not promote an existing unreviewed shared entry across the review gate.",
    );
    set_entry_layer(&local, "L1", "L3");
    assert_eq!(run(&project, &["kbrepo", "sync-out"]).code, 0);

    let forged = std::fs::read_to_string(&local)
        .unwrap()
        .replace("layer: L3", "layer: L1")
        .replace(
            "history: []",
            "history:\n- date: 2026-07-28\n  update_type: arbitrary_manual_edit\n  by: system",
        );
    std::fs::write(&local, forged).unwrap();
    let result = run(&project, &["kbrepo", "sync-out"]);

    assert_eq!(result.code, 0, "{}", result.stderr);
    assert!(json(&result.stdout)["conflicts"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("TK-FORGED-LAYER")));
    assert!(
        std::fs::read_to_string(shared.join("tech-wiki/TK-FORGED-LAYER.md"))
            .unwrap()
            .contains("layer: L3")
    );
}

#[test]
fn shared_sync_requires_current_project_attribution_for_reference_evidence() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    write_tech_entry(
        &shared,
        "TK-UNATTRIBUTED-PROMOTION",
        "Reference counts without the current project attribution cannot promote shared knowledge.",
    );
    let aged = write_tech_entry(
        &shared,
        "TK-UNATTRIBUTED-FRESHNESS",
        "An unattributed local date cannot make stale shared evidence appear fresh.",
    );
    let aged_text = std::fs::read_to_string(&aged)
        .unwrap()
        .replace("maturity: draft", "maturity: proven")
        .replace("projects: []", "projects: [foreign-a, foreign-b]")
        .replace("last_referenced: null", "last_referenced: 2024-01-01")
        .replace("ref_count: 0", "ref_count: 2")
        .replace(
            "history: []",
            "history:\n- date: 2024-01-01\n  update_type: promote\n  by: system\n- date: 2024-01-01\n  update_type: promote\n  by: system",
        );
    std::fs::write(&aged, aged_text).unwrap();
    assert_eq!(run(&project, &["kbrepo", "sync-in"]).code, 0);

    let promotion = project.join("kb/tech-wiki/TK-UNATTRIBUTED-PROMOTION.md");
    let promotion_text = std::fs::read_to_string(&promotion)
        .unwrap()
        .replace("maturity: draft", "maturity: verified")
        .replace("ref_count: 0", "ref_count: 1")
        .replace(
            "history: []",
            "history:\n- date: 2026-07-28\n  update_type: promote\n  by: system",
        );
    std::fs::write(&promotion, promotion_text).unwrap();
    let local_aged = project.join("kb/tech-wiki/TK-UNATTRIBUTED-FRESHNESS.md");
    let fresh_text = std::fs::read_to_string(&local_aged)
        .unwrap()
        .replace("last_referenced: 2024-01-01", "last_referenced: 2026-07-28")
        .replace("sources: []", "sources: [local-artifact]");
    std::fs::write(&local_aged, fresh_text).unwrap();

    let result = run(&project, &["kbrepo", "sync-out"]);

    assert_eq!(result.code, 0, "{}", result.stderr);
    assert!(json(&result.stdout)["conflicts"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("TK-UNATTRIBUTED-PROMOTION")));
    let shared_promotion =
        std::fs::read_to_string(shared.join("tech-wiki/TK-UNATTRIBUTED-PROMOTION.md")).unwrap();
    assert!(shared_promotion.contains("maturity: draft"));
    assert!(shared_promotion.contains("ref_count: 0"));
    let shared_aged =
        std::fs::read_to_string(shared.join("tech-wiki/TK-UNATTRIBUTED-FRESHNESS.md")).unwrap();
    assert!(shared_aged.contains("last_referenced: 2024-01-01"));
    assert!(!shared_aged.contains("last_referenced: 2026-07-28"));
    assert!(shared_aged.contains("sources:\n  - local-artifact"));
}

#[test]
fn shared_sync_rejects_forged_maturity_but_merges_independent_valid_axes() {
    let outer = tempfile::tempdir().unwrap();
    let forged_project = outer.path().join("forged-project");
    let forged_shared = outer.path().join("forged-shared");
    write_shared_project_config(&forged_project, &forged_shared);
    assert_eq!(run(&forged_project, &["kbrepo", "init"]).code, 0);
    write_tech_entry(
        &forged_shared,
        "TK-FORGED-MATURITY",
        "Maturity changes must be justified by lifecycle evidence rather than arbitrary history.",
    );
    assert_eq!(run(&forged_project, &["kbrepo", "sync-in"]).code, 0);
    let forged_local = forged_project.join("kb/tech-wiki/TK-FORGED-MATURITY.md");
    let forged = std::fs::read_to_string(&forged_local)
        .unwrap()
        .replace("maturity: draft", "maturity: proven")
        .replace(
            "projects: []",
            "projects:\n  - forged-a\n  - forged-b",
        )
        .replace("ref_count: 0", "ref_count: 1")
        .replace(
            "history: []",
            "history:\n- date: 2026-07-28\n  update_type: promote\n  by: system\n- date: 2026-07-28\n  update_type: promote\n  by: system",
        );
    std::fs::write(&forged_local, forged).unwrap();
    let rejected = run(&forged_project, &["kbrepo", "sync-out"]);
    assert_eq!(rejected.code, 0, "{}", rejected.stderr);
    assert!(json(&rejected.stdout)["conflicts"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("TK-FORGED-MATURITY")));
    assert!(
        std::fs::read_to_string(forged_shared.join("tech-wiki/TK-FORGED-MATURITY.md"))
            .unwrap()
            .contains("maturity: draft")
    );

    let project = outer.path().join("concurrent-project");
    let shared = outer.path().join("concurrent-shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let local = write_tech_entry(
        &project.join("kb"),
        "TK-INDEPENDENT-AXES",
        "A legitimate maturity promotion and shared layer review must merge without blocking INIT.",
    );
    set_entry_layer(&local, "L1", "L3");
    let with_evidence = std::fs::read_to_string(&local)
        .unwrap()
        .replace("ref_count: 0", "ref_count: 1")
        .replace("projects: []", "projects: [demo]");
    std::fs::write(&local, with_evidence).unwrap();
    assert_eq!(run(&project, &["kbrepo", "sync-out"]).code, 0);
    assert_eq!(
        run(
            &project,
            &[
                "kbrepo",
                "promote",
                "--id",
                "TK-INDEPENDENT-AXES",
                "--to",
                "L1",
            ],
        )
        .code,
        0
    );
    assert!(
        json(&run(&project, &["lifecycle", "promote"]).stdout)["promoted"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("TK-INDEPENDENT-AXES"))
    );

    let inbound = run(&project, &["kbrepo", "sync-in"]);
    assert_eq!(inbound.code, 0, "{}", inbound.stderr);
    let merged_local = std::fs::read_to_string(&local).unwrap();
    assert!(merged_local.contains("layer: L1"));
    assert!(merged_local.contains("maturity: verified"));
    assert_eq!(run(&project, &["kbrepo", "sync-out"]).code, 0);
    let merged_shared =
        std::fs::read_to_string(shared.join("tech-wiki/TK-INDEPENDENT-AXES.md")).unwrap();
    assert!(merged_shared.contains("layer: L1"));
    assert!(merged_shared.contains("maturity: verified"));
}

#[test]
fn shared_sync_preserves_authoritative_duplicate_history_events() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let shared_entry = write_tech_entry(
        &shared,
        "TK-DUPLICATE-HISTORY",
        "Two same-day promotions are distinct lifecycle transitions and must retain their multiplicity.",
    );
    assert_eq!(run(&project, &["kbrepo", "sync-in"]).code, 0);

    let proven = std::fs::read_to_string(&shared_entry)
        .unwrap()
        .replace("maturity: draft", "maturity: proven")
        .replace("projects: []", "projects: [project-a, project-b]")
        .replace("ref_count: 0", "ref_count: 1")
        .replace(
            "history: []",
            "history:\n- date: 2026-07-28\n  update_type: promote\n  by: system\n- date: 2026-07-28\n  update_type: promote\n  by: system",
        );
    std::fs::write(&shared_entry, proven).unwrap();

    let inbound = run(&project, &["kbrepo", "sync-in"]);
    assert_eq!(inbound.code, 0, "{}", inbound.stderr);
    let local =
        std::fs::read_to_string(project.join("kb/tech-wiki/TK-DUPLICATE-HISTORY.md")).unwrap();
    assert_eq!(local.matches("update_type: promote").count(), 2, "{local}");
    assert!(local.contains("maturity: proven"));
}

#[test]
fn shared_sync_out_rolls_back_every_file_when_a_later_copy_fails() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let biz = write_biz_entry(
        &project.join("kb"),
        "BK-ATOMIC-SYNC",
        "ads",
        "This business entry is copied first and must disappear again when the later copy fails.",
    );
    set_entry_layer(&biz, "L2", "L3");
    let tech = write_tech_entry(
        &project.join("kb"),
        "TK-ATOMIC-SYNC",
        "This technical entry targets a deliberately invalid shared wiki path.",
    );
    set_entry_layer(&tech, "L1", "L3");
    std::fs::remove_dir(shared.join("tech-wiki")).unwrap();
    std::fs::write(shared.join("tech-wiki"), "not a directory\n").unwrap();

    let result = run(&project, &["kbrepo", "sync-out"]);

    assert_eq!(result.code, 2);
    assert!(!shared.join("biz-wiki/ads/BK-ATOMIC-SYNC.md").exists());
    assert_eq!(
        std::fs::read_to_string(shared.join("tech-wiki")).unwrap(),
        "not a directory\n"
    );
    assert!(!shared.join("knowledge-catalog.md").exists());
}

#[test]
fn project_local_l3_knowledge_is_not_hydrated_cross_project_until_promoted() {
    let outer = tempfile::tempdir().unwrap();
    let project_a = outer.path().join("project-a");
    let project_b = outer.path().join("project-b");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project_a, &shared);
    write_shared_project_config(&project_b, &shared);
    assert_eq!(run(&project_a, &["kbrepo", "init"]).code, 0);
    let local = write_tech_entry(
        &project_a.join("kb"),
        "TK-PROJECT-ONLY",
        "This unreviewed project observation must remain invisible to every other project.",
    );
    let l3 = std::fs::read_to_string(&local)
        .unwrap()
        .replace("layer: L1", "layer: L3");
    std::fs::write(&local, l3).unwrap();

    let contributed = run(&project_a, &["kbrepo", "sync-out"]);
    assert_eq!(contributed.code, 0, "{}", contributed.stderr);
    assert!(shared.join("tech-wiki/TK-PROJECT-ONLY.md").exists());
    let before_review = run(&project_b, &["kbrepo", "sync-in"]);
    assert_eq!(before_review.code, 0, "{}", before_review.stderr);
    assert!(!project_b.join("kb/tech-wiki/TK-PROJECT-ONLY.md").exists());

    let promoted = run(
        &project_a,
        &["kbrepo", "promote", "--id", "TK-PROJECT-ONLY", "--to", "L1"],
    );
    assert_eq!(promoted.code, 0, "{}", promoted.stderr);
    let after_review = run(&project_b, &["kbrepo", "sync-in"]);
    assert_eq!(after_review.code, 0, "{}", after_review.stderr);
    assert!(
        std::fs::read_to_string(project_b.join("kb/tech-wiki/TK-PROJECT-ONLY.md"))
            .unwrap()
            .contains("layer: L1")
    );
}

#[test]
fn shared_sync_never_overwrites_conflicts_and_blocks_secret_material() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let shared_conflict = write_tech_entry(
        &shared,
        "TK-CONFLICT",
        "The shared canonical body must never be overwritten by a divergent local contribution.",
    );
    write_tech_entry(
        &project.join("kb"),
        "TK-CONFLICT",
        "The local divergent body is staged for review instead of replacing shared knowledge.",
    );
    let original = std::fs::read_to_string(&shared_conflict).unwrap();

    let outbound = run(&project, &["kbrepo", "sync-out"]);

    assert_eq!(outbound.code, 0, "{}", outbound.stderr);
    assert!(json(&outbound.stdout)["conflicts"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("TK-CONFLICT")));
    assert_eq!(std::fs::read_to_string(&shared_conflict).unwrap(), original);
    assert!(std::fs::read_dir(shared.join("contributions/conflicts"))
        .unwrap()
        .flatten()
        .any(|entry| entry.file_name().to_string_lossy().contains("TK-CONFLICT")));

    write_tech_entry(
        &project.join("kb"),
        "TK-SECRET",
        "api_key = do-not-copy-this-secret-value",
    );
    let secret = run(&project, &["kbrepo", "sync-out"]);
    assert_eq!(secret.code, 2);
    assert!(secret.stderr.contains("TK-SECRET"));
    assert!(!secret.stderr.contains("do-not-copy-this-secret-value"));
    assert!(!shared.join("tech-wiki/TK-SECRET.md").exists());
}

#[test]
fn repeated_shared_sync_out_reuses_an_identical_staged_conflict() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    write_tech_entry(
        &shared,
        "TK-IDEMPOTENT-CONFLICT",
        "The shared body remains unchanged until someone resolves the staged candidate.",
    );
    write_tech_entry(
        &project.join("kb"),
        "TK-IDEMPOTENT-CONFLICT",
        "The same local candidate should only be staged once across workflow resumes.",
    );

    let first = run(&project, &["kbrepo", "sync-out"]);
    let second = run(&project, &["kbrepo", "sync-out"]);

    assert_eq!(first.code, 0, "{}", first.stderr);
    assert_eq!(second.code, 0, "{}", second.stderr);
    let conflicts = std::fs::read_dir(shared.join("contributions/conflicts"))
        .unwrap()
        .flatten()
        .collect::<Vec<_>>();
    assert_eq!(conflicts.len(), 1);
    let log = std::fs::read_to_string(shared.join("log.md")).unwrap();
    assert_eq!(
        log.matches("CONFLICT staged for TK-IDEMPOTENT-CONFLICT")
            .count(),
        1
    );
    assert_eq!(
        json(&first.stdout)["staged_conflicts"],
        json(&second.stdout)["staged_conflicts"]
    );
}

#[test]
fn shared_sync_in_is_atomic_when_local_content_conflicts() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    write_tech_entry(
        &project.join("kb"),
        "TK-CONFLICT",
        "The local body remains authoritative until a human resolves this incoming conflict.",
    );
    let local_conflict = project.join("kb/tech-wiki/TK-CONFLICT.md");
    let original = std::fs::read_to_string(&local_conflict).unwrap();
    write_tech_entry(
        &shared,
        "TK-CONFLICT",
        "The shared divergent body must not overwrite the project's existing local knowledge.",
    );
    write_tech_entry(
        &shared,
        "TK-NEW",
        "This otherwise valid shared entry must not be partially copied before conflict resolution.",
    );

    let inbound = run(&project, &["kbrepo", "sync-in"]);

    assert_eq!(inbound.code, 2);
    assert!(inbound.stderr.contains("TK-CONFLICT"));
    assert_eq!(std::fs::read_to_string(local_conflict).unwrap(), original);
    assert!(!project.join("kb/tech-wiki/TK-NEW.md").exists());
}

#[test]
fn shared_sync_in_blocks_secret_material_without_copying_or_disclosing_it() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    write_tech_entry(
        &shared,
        "TK-SHARED-SECRET",
        "authorization: Bearer do-not-disclose-this-value",
    );

    let inbound = run(&project, &["kbrepo", "sync-in"]);

    assert_eq!(inbound.code, 2);
    assert!(inbound.stderr.contains("TK-SHARED-SECRET"));
    assert!(!inbound.stderr.contains("do-not-disclose-this-value"));
    assert!(!project.join("kb/tech-wiki/TK-SHARED-SECRET.md").exists());
}

#[test]
fn shared_sync_in_rejects_malformed_git_metadata_before_hydration() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    std::fs::create_dir_all(&shared).unwrap();
    std::fs::write(shared.join(".git"), "this is not valid git metadata\n").unwrap();
    write_tech_entry(
        &shared,
        "TK-MALFORMED-GIT",
        "This entry must not hydrate a project when the configured shared checkout is invalid.",
    );

    let inbound = run(&project, &["kbrepo", "sync-in"]);

    assert_eq!(inbound.code, 2);
    assert!(inbound.stderr.to_ascii_lowercase().contains("git"));
    assert!(!project.join("kb/tech-wiki/TK-MALFORMED-GIT.md").exists());
}

#[test]
fn shared_sync_blocks_prefixed_credentials_in_both_directions() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);

    let local_secret = write_tech_entry(
        &project.join("kb"),
        "TK-PREFIXED-LOCAL-SECRET",
        "OPENAI_API_KEY=sk-local-value-must-not-be-copied",
    );
    let outbound = run(&project, &["kbrepo", "sync-out"]);
    assert_eq!(outbound.code, 2);
    assert!(outbound.stderr.contains("TK-PREFIXED-LOCAL-SECRET"));
    assert!(!outbound
        .stderr
        .contains("sk-local-value-must-not-be-copied"));
    assert!(!shared
        .join("tech-wiki/TK-PREFIXED-LOCAL-SECRET.md")
        .exists());

    std::fs::remove_file(local_secret).unwrap();
    write_tech_entry(
        &shared,
        "TK-PREFIXED-SHARED-SECRET",
        "AWS_SECRET_ACCESS_KEY=shared-value-must-not-be-copied",
    );
    let inbound = run(&project, &["kbrepo", "sync-in"]);
    assert_eq!(inbound.code, 2);
    assert!(inbound.stderr.contains("TK-PREFIXED-SHARED-SECRET"));
    assert!(!inbound.stderr.contains("shared-value-must-not-be-copied"));
    assert!(!project
        .join("kb/tech-wiki/TK-PREFIXED-SHARED-SECRET.md")
        .exists());
}

#[test]
fn shared_sync_blocks_algorithm_specific_private_key_headers() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    write_tech_entry(
        &project.join("kb"),
        "TK-EC-PRIVATE-KEY",
        "-----BEGIN EC PRIVATE KEY-----\nprivate-material-must-not-be-copied",
    );

    let outbound = run(&project, &["kbrepo", "sync-out"]);

    assert_eq!(outbound.code, 2);
    assert!(outbound.stderr.contains("TK-EC-PRIVATE-KEY"));
    assert!(!outbound
        .stderr
        .contains("private-material-must-not-be-copied"));
    assert!(!shared.join("tech-wiki/TK-EC-PRIVATE-KEY.md").exists());
}

#[test]
fn shared_sync_blocks_unassigned_provider_tokens_without_disclosing_them() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let token = "ghp_abcdefghijklmnopqrstuvwxyz123456";
    write_tech_entry(
        &project.join("kb"),
        "TK-RAW-PROVIDER-TOKEN",
        &format!("A raw provider token must be stopped even without an assignment: {token}"),
    );

    let outbound = run(&project, &["kbrepo", "sync-out"]);

    assert_eq!(outbound.code, 2);
    assert!(outbound.stderr.contains("TK-RAW-PROVIDER-TOKEN"));
    assert!(!outbound.stderr.contains(token));
    assert!(!shared.join("tech-wiki/TK-RAW-PROVIDER-TOKEN.md").exists());
}

#[test]
fn stage_conflict_blocks_credentials_before_mutating_the_shared_checkout() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let candidate = outer.path().join("candidate.md");
    let token = "sk-proj-abcdefghijklmnopqrstuvwxyz123456";
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    std::fs::write(&candidate, format!("candidate contains {token}\n")).unwrap();
    let log_before = std::fs::read_to_string(shared.join("log.md")).unwrap();

    let staged = run(
        &project,
        &[
            "kbrepo",
            "stage-conflict",
            "--id",
            "TK-STAGE-SECRET",
            "--file",
            candidate.to_str().unwrap(),
        ],
    );

    assert_eq!(staged.code, 2);
    assert!(staged.stderr.contains("TK-STAGE-SECRET"));
    assert!(!staged.stderr.contains(token));
    assert_eq!(
        std::fs::read_dir(shared.join("contributions/conflicts"))
            .unwrap()
            .count(),
        0
    );
    assert_eq!(
        std::fs::read_to_string(shared.join("log.md")).unwrap(),
        log_before
    );
}

#[test]
fn stage_conflict_rolls_back_the_candidate_when_log_update_fails() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let candidate = outer.path().join("candidate.md");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    std::fs::write(
        &candidate,
        "A safe conflict candidate whose staging must remain atomic with the append-only log.\n",
    )
    .unwrap();
    std::fs::remove_file(shared.join("log.md")).unwrap();
    std::fs::create_dir(shared.join("log.md")).unwrap();

    let result = run(
        &project,
        &[
            "kbrepo",
            "stage-conflict",
            "--id",
            "TK-ATOMIC-CONFLICT",
            "--file",
            candidate.to_str().unwrap(),
        ],
    );

    assert_eq!(result.code, 2);
    assert_eq!(
        std::fs::read_dir(shared.join("contributions/conflicts"))
            .unwrap()
            .count(),
        0
    );
    assert!(shared.join("log.md").is_dir());
}

#[test]
fn shared_promotion_rolls_back_the_entry_when_log_update_fails() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let entry = write_tech_entry(
        &shared,
        "TK-ATOMIC-PROMOTE",
        "Promotion and its audit log must succeed or fail as one knowledge transaction.",
    );
    let original = std::fs::read_to_string(&entry)
        .unwrap()
        .replace("layer: L1", "layer: L3");
    std::fs::write(&entry, &original).unwrap();
    std::fs::remove_file(shared.join("log.md")).unwrap();
    std::fs::create_dir(shared.join("log.md")).unwrap();

    let result = run(
        &project,
        &[
            "kbrepo",
            "promote",
            "--id",
            "TK-ATOMIC-PROMOTE",
            "--to",
            "L1",
        ],
    );

    assert_eq!(result.code, 2);
    assert_eq!(std::fs::read_to_string(entry).unwrap(), original);
    assert!(shared.join("log.md").is_dir());
}

#[test]
fn shared_push_rejects_unrelated_files_and_raw_tokens_without_committing() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    write_tech_entry(
        &shared,
        "TK-PUSH-SAFE",
        "A valid shared entry should not authorize committing an unrelated worktree file.",
    );
    std::fs::write(shared.join("unrelated.txt"), "must remain uncommitted\n").unwrap();

    let unrelated = run(
        &project,
        &["kbrepo", "push", "--message", "publish knowledge"],
    );
    assert_eq!(unrelated.code, 2);
    assert!(unrelated.stderr.contains("outside allowed knowledge paths"));
    assert!(!git(&shared, &["rev-parse", "--verify", "HEAD"])
        .status
        .success());

    std::fs::remove_file(shared.join("unrelated.txt")).unwrap();
    let token = "ghp_abcdefghijklmnopqrstuvwxyz123456";
    write_tech_entry(
        &shared,
        "TK-PUSH-RAW-TOKEN",
        &format!("This raw credential must prevent an explicit publish: {token}"),
    );
    let secret = run(
        &project,
        &["kbrepo", "push", "--message", "publish knowledge"],
    );
    assert_eq!(secret.code, 2);
    assert!(secret.stderr.contains("TK-PUSH-RAW-TOKEN.md"));
    assert!(!secret.stderr.contains(token));
    assert!(!git(&shared, &["rev-parse", "--verify", "HEAD"])
        .status
        .success());
}

#[test]
fn shared_push_failure_is_nonzero_after_the_local_commit() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let missing_remote = outer.path().join("missing-remote.git");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    git_ok(
        &shared,
        &["remote", "add", "origin", missing_remote.to_str().unwrap()],
    );
    write_tech_entry(
        &shared,
        "TK-PUSH-FAILURE",
        "The local commit may succeed while publication fails, which must return a nonzero status.",
    );

    let pushed = run(
        &project,
        &["kbrepo", "push", "--message", "publish knowledge"],
    );

    assert_eq!(pushed.code, 2);
    assert!(pushed.stderr.contains("committed locally"));
    assert!(pushed.stderr.contains("push failed"));
    assert!(git(&shared, &["rev-parse", "--verify", "HEAD"])
        .status
        .success());

    let created = Command::new("git")
        .args(["init", "--bare", missing_remote.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(created.status.success());
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    let retried = run(
        &project,
        &["kbrepo", "push", "--message", "publish knowledge"],
    );
    assert_eq!(retried.code, 0, "{}", retried.stderr);
    let report = json(&retried.stdout);
    assert_eq!(report["committed"], false);
    assert_eq!(report["pushed"], true);
    assert!(git(
        &missing_remote,
        &["rev-parse", "--verify", &format!("refs/heads/{branch}")]
    )
    .status
    .success());
}

#[test]
fn shared_push_audits_existing_outgoing_history_before_publication() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let remote = outer.path().join("remote.git");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    let created = Command::new("git")
        .args(["init", "--bare", remote.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(created.status.success());
    git_ok(
        &shared,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    let token = "ghp_abcdefghijklmnopqrstuvwxyz123456";
    write_tech_entry(
        &shared,
        "TK-OUTGOING-SECRET",
        &format!(
            "An earlier local commit contains a credential that must never be published: {token}"
        ),
    );
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "unsafe historical commit"]);

    let result = run(
        &project,
        &["kbrepo", "push", "--message", "publish knowledge"],
    );

    assert_eq!(result.code, 2);
    assert!(result.stderr.contains("outgoing history"));
    assert!(!result.stderr.contains(token));
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    assert!(!git(
        &remote,
        &["rev-parse", "--verify", &format!("refs/heads/{branch}")]
    )
    .status
    .success());

    let forbidden_project = outer.path().join("forbidden-project");
    let forbidden_shared = outer.path().join("forbidden-shared");
    let forbidden_remote = outer.path().join("forbidden-remote.git");
    write_shared_project_config(&forbidden_project, &forbidden_shared);
    assert_eq!(run(&forbidden_project, &["kbrepo", "init"]).code, 0);
    git_ok(
        &forbidden_shared,
        &["config", "user.email", "test@example.invalid"],
    );
    git_ok(&forbidden_shared, &["config", "user.name", "cairnkit test"]);
    let created = Command::new("git")
        .args(["init", "--bare", forbidden_remote.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(created.status.success());
    git_ok(
        &forbidden_shared,
        &[
            "remote",
            "add",
            "origin",
            forbidden_remote.to_str().unwrap(),
        ],
    );
    std::fs::write(
        forbidden_shared.join("unrelated.txt"),
        "This path is outside the explicit knowledge publication allowlist.\n",
    )
    .unwrap();
    git_ok(&forbidden_shared, &["add", "-A"]);
    git_ok(
        &forbidden_shared,
        &["commit", "-m", "forbidden historical path"],
    );
    let forbidden = run(
        &forbidden_project,
        &["kbrepo", "push", "--message", "publish knowledge"],
    );
    assert_eq!(forbidden.code, 2);
    assert!(forbidden.stderr.contains("outside allowed knowledge paths"));
}

#[test]
fn shared_push_audits_from_the_live_remote_tip_not_stale_tracking_state() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let remote = outer.path().join("remote.git");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    std::fs::create_dir_all(&remote).unwrap();
    git_ok(&remote, &["init", "--bare"]);
    git_ok(
        &shared,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    write_tech_entry(
        &shared,
        "TK-LIVE-BASE",
        "The safe base is the only commit that the real remote has accepted before the audit.",
    );
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "safe remote base"]);
    git_ok(&shared, &["push", "-u", "origin", "HEAD"]);
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    let remote_ref = format!("refs/heads/{branch}");
    let remote_before = String::from_utf8_lossy(&git(&remote, &["rev-parse", &remote_ref]).stdout)
        .trim()
        .to_string();

    let token = "ghp_abcdefghijklmnopqrstuvwxyz112233";
    write_tech_entry(
        &shared,
        "TK-STALE-TRACKING-SECRET",
        &format!("This unpushed ancestor contains a credential and must be audited: {token}"),
    );
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "unsafe unpushed ancestor"]);
    let unsafe_tip = String::from_utf8_lossy(&git(&shared, &["rev-parse", "HEAD"]).stdout)
        .trim()
        .to_string();
    git_ok(
        &shared,
        &[
            "update-ref",
            &format!("refs/remotes/origin/{branch}"),
            &unsafe_tip,
        ],
    );
    write_tech_entry(
        &shared,
        "TK-SAFE-DIRTY-AFTER-SECRET",
        "A later safe dirty entry must not hide the unsafe ancestor from the outgoing audit.",
    );

    let result = run(
        &project,
        &["kbrepo", "push", "--message", "publish safe knowledge"],
    );

    assert_eq!(result.code, 2, "{}", result.stderr);
    assert!(result.stderr.contains("outgoing history"));
    assert!(!result.stderr.contains(token));
    let remote_after = String::from_utf8_lossy(&git(&remote, &["rev-parse", &remote_ref]).stdout)
        .trim()
        .to_string();
    assert_eq!(remote_after, remote_before);
}

#[test]
fn shared_push_audits_the_resolved_push_url_not_the_fetch_tracking_ref() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let fetch_remote = outer.path().join("fetch-remote.git");
    let push_remote = outer.path().join("push-remote.git");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    for remote in [&fetch_remote, &push_remote] {
        std::fs::create_dir_all(remote).unwrap();
        git_ok(remote, &["init", "--bare"]);
    }
    git_ok(
        &shared,
        &["remote", "add", "origin", fetch_remote.to_str().unwrap()],
    );
    write_tech_entry(
        &shared,
        "TK-PUSHURL-BASE",
        "The fetch destination contains the initial safe history for this push URL test.",
    );
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "safe fetch base"]);
    git_ok(&shared, &["push", "-u", "origin", "HEAD"]);
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    let remote_ref = format!("refs/heads/{branch}");

    let token = "ghp_abcdefghijklmnopqrstuvwxyz778899";
    write_tech_entry(
        &shared,
        "TK-PUSHURL-SECRET",
        &format!("A credential-bearing ancestor must not reach a different push URL: {token}"),
    );
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "unsafe fetch-side ancestor"]);
    git_ok(&shared, &["push", "origin", "HEAD"]);
    git_ok(
        &shared,
        &[
            "config",
            "remote.origin.pushurl",
            push_remote.to_str().unwrap(),
        ],
    );
    write_tech_entry(
        &shared,
        "TK-PUSHURL-SAFE-DIRTY",
        "A safe later change cannot narrow the audit to the fetch tracking ref.",
    );

    let result = run(
        &project,
        &["kbrepo", "push", "--message", "publish to push URL"],
    );

    assert_eq!(result.code, 2);
    assert!(result.stderr.contains("outgoing history"));
    assert!(!result.stderr.contains(token));
    assert!(!git(&push_remote, &["rev-parse", "--verify", &remote_ref])
        .status
        .success());
}

#[test]
fn shared_push_rejects_url_rewrites_before_resolving_the_publication_target() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let configured_remote = outer.path().join("configured.git");
    let first_rewrite = outer.path().join("first-rewrite.git");
    let second_rewrite = outer.path().join("second-rewrite.git");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    for remote in [&configured_remote, &first_rewrite, &second_rewrite] {
        std::fs::create_dir_all(remote).unwrap();
        git_ok(remote, &["init", "--bare"]);
    }
    git_ok(
        &shared,
        &[
            "remote",
            "add",
            "origin",
            configured_remote.to_str().unwrap(),
        ],
    );
    write_tech_entry(
        &shared,
        "TK-REWRITE-TARGET",
        "A publication target must not change after its live tip is audited.",
    );
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "safe local knowledge"]);
    let head_before = git(&shared, &["rev-parse", "HEAD"]).stdout;

    git_ok(
        &shared,
        &[
            "config",
            &format!("url.{}.pushInsteadOf", first_rewrite.display()),
            configured_remote.to_str().unwrap(),
        ],
    );
    git_ok(
        &shared,
        &[
            "config",
            &format!("url.{}.pushInsteadOf", second_rewrite.display()),
            first_rewrite.to_str().unwrap(),
        ],
    );

    let result = run(
        &project,
        &["kbrepo", "push", "--message", "publish knowledge"],
    );

    assert_eq!(result.code, 2, "{}", result.stderr);
    assert!(result.stderr.contains("URL rewrite"), "{}", result.stderr);
    assert_eq!(git(&shared, &["rev-parse", "HEAD"]).stdout, head_before);
    for remote in [&configured_remote, &first_rewrite, &second_rewrite] {
        assert!(!git(remote, &["show-ref", "--heads"]).status.success());
    }
}

#[test]
fn shared_push_allows_url_rewrites_that_cannot_match_the_publication_target() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let remote = outer.path().join("remote.git");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    std::fs::create_dir_all(&remote).unwrap();
    git_ok(&remote, &["init", "--bare"]);
    git_ok(
        &shared,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git_ok(
        &shared,
        &[
            "config",
            "url.ssh://unrelated.invalid/.pushInsteadOf",
            "https://unrelated.invalid/",
        ],
    );
    write_tech_entry(
        &shared,
        "TK-UNRELATED-REWRITE",
        "An unrelated Git URL preference must not disable a local knowledge publication.",
    );

    let result = run(
        &project,
        &["kbrepo", "push", "--message", "publish knowledge"],
    );

    assert_eq!(result.code, 0, "{}", result.stderr);
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    assert!(git(
        &remote,
        &["rev-parse", "--verify", &format!("refs/heads/{branch}")]
    )
    .status
    .success());
}

#[test]
fn shared_push_ignores_inherited_repository_binding_environment() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let decoy = outer.path().join("decoy");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    std::fs::create_dir_all(&decoy).unwrap();
    git_ok(&decoy, &["init"]);
    git_ok(&decoy, &["config", "user.email", "test@example.invalid"]);
    git_ok(&decoy, &["config", "user.name", "cairnkit test"]);
    git_ok(&decoy, &["commit", "--allow-empty", "-m", "decoy base"]);
    let decoy_head = git(&decoy, &["rev-parse", "HEAD"]).stdout;
    write_tech_entry(
        &shared,
        "TK-BOUND-REPOSITORY",
        "Repository environment variables must not redirect knowledge publication state.",
    );
    let decoy_git = decoy.join(".git");
    let alternate_index = decoy_git.join("alternate-index");

    let result = run_with_env(
        &project,
        &["kbrepo", "push", "--message", "publish knowledge"],
        &[
            ("GIT_DIR", decoy_git.as_path()),
            ("GIT_INDEX_FILE", alternate_index.as_path()),
        ],
    );

    assert_eq!(result.code, 0, "{}", result.stderr);
    assert_eq!(git(&decoy, &["rev-parse", "HEAD"]).stdout, decoy_head);
    assert!(!alternate_index.exists());
    assert!(git(&shared, &["rev-parse", "--verify", "HEAD"])
        .status
        .success());
}

#[test]
fn shared_push_ignores_inherited_git_config_target_overrides() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let decoy_remote = outer.path().join("decoy-remote.git");
    let legitimate_remote = outer.path().join("legitimate-remote.git");
    let injected_global = outer.path().join("injected-global.gitconfig");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    std::fs::create_dir_all(&decoy_remote).unwrap();
    git_ok(&decoy_remote, &["init", "--bare"]);
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    git_ok(
        outer.path(),
        &[
            "config",
            "--file",
            injected_global.to_str().unwrap(),
            "remote.origin.url",
            decoy_remote.to_str().unwrap(),
        ],
    );
    git_ok(
        outer.path(),
        &[
            "config",
            "--file",
            injected_global.to_str().unwrap(),
            &format!("branch.{branch}.remote"),
            "origin",
        ],
    );
    git_ok(
        outer.path(),
        &[
            "config",
            "--file",
            injected_global.to_str().unwrap(),
            &format!("branch.{branch}.merge"),
            "refs/heads/injected",
        ],
    );
    write_tech_entry(
        &shared,
        "TK-CONFIG-BOUND-REPOSITORY",
        "Inherited config overrides must not inject a knowledge publication destination.",
    );

    let result = run_with_env(
        &project,
        &["kbrepo", "push", "--message", "publish knowledge"],
        &[("GIT_CONFIG_GLOBAL", injected_global.as_path())],
    );

    assert_eq!(result.code, 0, "{}", result.stderr);
    assert_eq!(json(&result.stdout)["pushed"], serde_json::json!(false));
    assert!(!git(&decoy_remote, &["show-ref", "--heads"])
        .status
        .success());

    std::fs::create_dir_all(&legitimate_remote).unwrap();
    git_ok(&legitimate_remote, &["init", "--bare"]);
    git_ok(
        &shared,
        &[
            "remote",
            "add",
            "legitimate",
            legitimate_remote.to_str().unwrap(),
        ],
    );
    write_tech_entry(
        &shared,
        "TK-LOCAL-CONFIG-TARGET",
        "Checkout-local remote configuration remains authoritative over inherited config.",
    );
    let local_result = run_with_env(
        &project,
        &["kbrepo", "push", "--message", "publish local target"],
        &[("GIT_CONFIG_GLOBAL", injected_global.as_path())],
    );
    assert_eq!(local_result.code, 0, "{}", local_result.stderr);
    assert_eq!(
        json(&local_result.stdout)["pushed"],
        serde_json::json!(true)
    );
    assert!(git(
        &legitimate_remote,
        &["rev-parse", "--verify", &format!("refs/heads/{branch}")]
    )
    .status
    .success());
    assert!(!git(&decoy_remote, &["show-ref", "--heads"])
        .status
        .success());
}

#[test]
fn shared_push_treats_a_checkout_local_relative_url_as_a_literal_path() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let legitimate_remote = outer.path().join("literal-push-legitimate.git");
    let decoy_remote = outer.path().join("literal-push-decoy.git");
    let fake_home = outer.path().join("fake-home");
    let relative_url = "../literal-push-legitimate.git";
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    for remote in [&legitimate_remote, &decoy_remote] {
        std::fs::create_dir_all(remote).unwrap();
        git_ok(remote, &["init", "--bare"]);
    }
    git_ok(&shared, &["remote", "add", "local", relative_url]);
    std::fs::create_dir_all(&fake_home).unwrap();
    git_ok(
        outer.path(),
        &[
            "config",
            "--file",
            fake_home.join(".gitconfig").to_str().unwrap(),
            &format!("remote.{relative_url}.url"),
            decoy_remote.to_str().unwrap(),
        ],
    );
    write_tech_entry(
        &shared,
        "TK-LITERAL-LOCAL-PUSH",
        "A checkout-local relative repository path must remain the literal publication target.",
    );

    let result = run_with_env(
        &project,
        &["kbrepo", "push", "--message", "publish literal local path"],
        &[("HOME", fake_home.as_path())],
    );

    assert_eq!(result.code, 0, "{}", result.stderr);
    assert_eq!(json(&result.stdout)["pushed"], serde_json::json!(true));
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    assert!(git(
        &legitimate_remote,
        &["rev-parse", "--verify", &format!("refs/heads/{branch}")]
    )
    .status
    .success());
    assert!(!git(&decoy_remote, &["show-ref", "--heads"])
        .status
        .success());
}

#[test]
fn shared_push_rejects_replace_refs_that_hide_the_original_commit() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let remote = outer.path().join("remote.git");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    std::fs::create_dir_all(&remote).unwrap();
    git_ok(&remote, &["init", "--bare"]);
    git_ok(
        &shared,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    let token = "ghp_abcdefghijklmnopqrstuvwxyz991122";
    let entry = write_tech_entry(
        &shared,
        "TK-REPLACE-SECRET",
        &format!(
            "The original commit contains a credential that replacement refs cannot hide: {token}"
        ),
    );
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "unsafe original object"]);
    let original = String::from_utf8_lossy(&git(&shared, &["rev-parse", "HEAD"]).stdout)
        .trim()
        .to_string();

    let safe = std::fs::read_to_string(&entry)
        .unwrap()
        .replace(token, "[REDACTED]");
    std::fs::write(&entry, safe).unwrap();
    git_ok(&shared, &["add", "-A"]);
    let safe_tree = String::from_utf8_lossy(&git(&shared, &["write-tree"]).stdout)
        .trim()
        .to_string();
    let safe_commit = String::from_utf8_lossy(
        &git(
            &shared,
            &["commit-tree", &safe_tree, "-m", "safe replacement view"],
        )
        .stdout,
    )
    .trim()
    .to_string();
    git_ok(&shared, &["reset", "--hard", "HEAD"]);
    git_ok(&shared, &["replace", &original, &safe_commit]);

    let result = run(
        &project,
        &["kbrepo", "push", "--message", "must audit original"],
    );

    assert_eq!(result.code, 2);
    assert!(result.stderr.contains("replace refs"));
    assert!(!result.stderr.contains(token));
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    assert!(!git(
        &remote,
        &["rev-parse", "--verify", &format!("refs/heads/{branch}")]
    )
    .status
    .success());
}

#[test]
fn shared_push_rejects_secret_identity_before_staging_or_committing() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let token = "ghp_abcdefghijklmnopqrstuvwxyz445566";
    git_ok(&shared, &["config", "user.name", token]);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    write_tech_entry(
        &shared,
        "TK-IDENTITY-PREFLIGHT",
        "A safe entry must remain dirty when Git author metadata contains a credential.",
    );

    let result = run(&project, &["kbrepo", "push", "--message", "safe message"]);

    assert_eq!(result.code, 2);
    assert!(!result.stderr.contains(token));
    assert!(!git(&shared, &["rev-parse", "--verify", "HEAD"])
        .status
        .success());
    assert!(git(&shared, &["diff", "--cached", "--quiet"])
        .status
        .success());
}

#[test]
fn shared_push_rejects_unmerged_index_without_resolving_or_publishing_it() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let remote = outer.path().join("remote.git");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    std::fs::create_dir_all(&remote).unwrap();
    git_ok(&remote, &["init", "--bare"]);
    git_ok(
        &shared,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    let entry = write_tech_entry(
        &shared,
        "TK-UNMERGED",
        "The common body is safe before two branches create an unresolved merge conflict.",
    );
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "safe conflict base"]);
    git_ok(&shared, &["push", "-u", "origin", "HEAD"]);
    let branch = String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
        .trim()
        .to_string();
    let remote_ref = format!("refs/heads/{branch}");
    let remote_before = String::from_utf8_lossy(&git(&remote, &["rev-parse", &remote_ref]).stdout)
        .trim()
        .to_string();

    git_ok(&shared, &["switch", "-c", "conflicting-side"]);
    let side = std::fs::read_to_string(&entry)
        .unwrap()
        .replace("The common body", "The side body");
    std::fs::write(&entry, side).unwrap();
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "side edit"]);
    git_ok(&shared, &["switch", &branch]);
    let current = std::fs::read_to_string(&entry)
        .unwrap()
        .replace("The common body", "The current body");
    std::fs::write(&entry, current).unwrap();
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "current edit"]);
    assert!(!git(&shared, &["merge", "conflicting-side"])
        .status
        .success());
    assert!(!git(&shared, &["ls-files", "-u"]).stdout.is_empty());

    let result = run(
        &project,
        &["kbrepo", "push", "--message", "must not resolve conflict"],
    );

    assert_eq!(result.code, 2);
    assert!(result.stderr.contains("unmerged"));
    assert!(!git(&shared, &["ls-files", "-u"]).stdout.is_empty());
    let remote_after = String::from_utf8_lossy(&git(&remote, &["rev-parse", &remote_ref]).stdout)
        .trim()
        .to_string();
    assert_eq!(remote_after, remote_before);
}

#[cfg(unix)]
#[test]
fn kb_extract_and_touch_reject_symlinked_source_files() {
    use std::os::unix::fs::symlink;

    let d = project();
    let root = d.path();
    let run_dir = root.join("docs/workflows/r1");
    std::fs::create_dir_all(&run_dir).unwrap();
    let outside = tempfile::tempdir().unwrap();
    let outside_run = outside.path().join("run");
    std::fs::create_dir_all(&outside_run).unwrap();
    let outside_candidates = outside_run.join("knowledge-candidates.json");
    let mut candidate = candidate_pass();
    candidate["id"] = serde_json::json!("TK-LINK-EXFIL");
    std::fs::write(
        &outside_candidates,
        serde_json::to_string(&serde_json::json!([candidate])).unwrap(),
    )
    .unwrap();
    symlink(
        &outside_candidates,
        run_dir.join("knowledge-candidates.json"),
    )
    .unwrap();

    let extract = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );
    assert_eq!(extract.code, 2);
    assert!(extract.stderr.contains("symlink"));
    assert!(!root.join("kb/tech-wiki/TK-LINK-EXFIL.md").exists());

    std::fs::remove_file(run_dir.join("knowledge-candidates.json")).unwrap();
    let entry = seed_entry(root, "TK-LINK-TOUCH", "causal");
    let before = std::fs::read_to_string(&entry).unwrap();
    let outside_artifact = outside_run.join("05-implement.md");
    std::fs::write(
        &outside_artifact,
        "knowledgeReferences:\n- id: TK-LINK-TOUCH\n",
    )
    .unwrap();
    symlink(&outside_artifact, run_dir.join("05-implement.md")).unwrap();

    let touch = run(root, &["kb", "touch", "--from", run_dir.to_str().unwrap()]);
    assert_eq!(touch.code, 2);
    assert!(touch.stderr.contains("symlink"));
    assert_eq!(std::fs::read_to_string(&entry).unwrap(), before);

    std::fs::remove_file(run_dir.join("05-implement.md")).unwrap();
    std::fs::remove_dir(&run_dir).unwrap();
    symlink(&outside_run, &run_dir).unwrap();
    let directory_extract = run(
        root,
        &["kb", "extract", "--from", run_dir.to_str().unwrap()],
    );
    assert_eq!(directory_extract.code, 2);
    assert!(directory_extract.stderr.contains("symlink"));
    let directory_touch = run(root, &["kb", "touch", "--from", run_dir.to_str().unwrap()]);
    assert_eq!(directory_touch.code, 2);
    assert!(directory_touch.stderr.contains("symlink"));
    assert_eq!(std::fs::read_to_string(entry).unwrap(), before);
}

#[test]
fn shared_push_rejects_secret_commit_messages_and_redacts_secret_identifiers() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    write_tech_entry(
        &shared,
        "TK-SAFE-MESSAGE",
        "A safe entry must remain uncommitted when the requested commit message contains a secret.",
    );
    let message_token = "ghp_abcdefghijklmnopqrstuvwxyz123456";
    let message = run(&project, &["kbrepo", "push", "--message", message_token]);
    assert_eq!(message.code, 2);
    assert!(!message.stderr.contains(message_token));
    assert!(!git(&shared, &["rev-parse", "--verify", "HEAD"])
        .status
        .success());

    std::fs::remove_file(shared.join("tech-wiki/TK-SAFE-MESSAGE.md")).unwrap();
    let identifier_token = "ghp_abcdefghijklmnopqrstuvwxyz654321";
    write_tech_entry(
        &shared,
        &format!("TK-{identifier_token}"),
        "A credential-shaped identifier must be blocked without echoing its value in an error.",
    );
    let identifier = run(
        &project,
        &["kbrepo", "push", "--message", "publish knowledge"],
    );
    assert_eq!(identifier.code, 2);
    assert!(!identifier.stderr.contains(identifier_token));
    assert!(!git(&shared, &["rev-parse", "--verify", "HEAD"])
        .status
        .success());
}

#[test]
fn shared_push_blocks_credentials_decoded_from_yaml_escapes_in_dirty_and_history() {
    let decoded_token = "ghp_abcdefghijklmnopqrstuvwxyz112244";
    for already_committed in [false, true] {
        let outer = tempfile::tempdir().unwrap();
        let project = outer.path().join("project");
        let shared = outer.path().join("shared");
        let remote = outer.path().join("remote.git");
        write_shared_project_config(&project, &shared);
        assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
        git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
        git_ok(&shared, &["config", "user.name", "cairnkit test"]);
        std::fs::create_dir_all(&remote).unwrap();
        git_ok(&remote, &["init", "--bare"]);
        git_ok(
            &shared,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        let entry = write_tech_entry(
            &shared,
            "TK-ESCAPED-CREDENTIAL",
            "A YAML escape must not hide credential material from the publication boundary.",
        );
        let encoded = std::fs::read_to_string(&entry).unwrap().replace(
            "contributors: [test]",
            "contributors: [\"ghp_\\u0061bcdefghijklmnopqrstuvwxyz112244\"]",
        );
        assert!(!encoded.contains(decoded_token));
        std::fs::write(&entry, encoded).unwrap();
        if already_committed {
            git_ok(&shared, &["add", "-A"]);
            git_ok(&shared, &["commit", "-m", "encoded credential history"]);
        }

        let result = run(
            &project,
            &["kbrepo", "push", "--message", "publish knowledge"],
        );

        assert_eq!(result.code, 2, "{}", result.stderr);
        assert!(result.stderr.contains("credential material"));
        assert!(!result.stderr.contains(decoded_token));
        assert!(!git(&remote, &["show-ref", "--heads"]).status.success());
    }
}

#[test]
fn shared_push_scans_decoded_unknown_yaml_fields_in_dirty_and_history() {
    let decoded_key = "api_key";
    let sensitive_value = "generic-sensitive-value-778899";
    for already_committed in [false, true] {
        let outer = tempfile::tempdir().unwrap();
        let project = outer.path().join("project");
        let shared = outer.path().join("shared");
        let remote = outer.path().join("remote.git");
        write_shared_project_config(&project, &shared);
        assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
        git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
        git_ok(&shared, &["config", "user.name", "cairnkit test"]);
        std::fs::create_dir_all(&remote).unwrap();
        git_ok(&remote, &["init", "--bare"]);
        git_ok(
            &shared,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        let entry = write_tech_entry(
            &shared,
            "TK-UNKNOWN-ESCAPED-CREDENTIAL",
            "Unknown frontmatter fields must remain inside the decoded credential scan boundary.",
        );
        let original = std::fs::read_to_string(&entry).unwrap();
        let encoded = original.replacen(
            "---\n",
            &format!("---\n\"api\\u005fkey\": {sensitive_value}\n"),
            1,
        );
        assert!(!encoded.contains(decoded_key));
        std::fs::write(&entry, encoded).unwrap();
        if already_committed {
            git_ok(&shared, &["add", "-A"]);
            git_ok(&shared, &["commit", "-m", "encoded unknown field"]);
        }

        let result = run(
            &project,
            &["kbrepo", "push", "--message", "publish knowledge"],
        );

        assert_eq!(result.code, 2, "{}", result.stderr);
        assert!(result.stderr.contains("credential material"));
        assert!(!result.stderr.contains(sensitive_value));
        assert!(!git(&remote, &["show-ref", "--heads"]).status.success());
    }
}

#[test]
fn shared_push_scans_decoded_yaml_in_every_allowed_content_tree() {
    let sensitive_value = "generic-sensitive-value-889900";
    for relative in [
        "team-conventions/encoded.md",
        "contributions/conflicts/encoded.md",
    ] {
        for already_committed in [false, true] {
            let outer = tempfile::tempdir().unwrap();
            let project = outer.path().join("project");
            let shared = outer.path().join("shared");
            let remote = outer.path().join("remote.git");
            write_shared_project_config(&project, &shared);
            assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
            git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
            git_ok(&shared, &["config", "user.name", "cairnkit test"]);
            std::fs::create_dir_all(&remote).unwrap();
            git_ok(&remote, &["init", "--bare"]);
            git_ok(
                &shared,
                &["remote", "add", "origin", remote.to_str().unwrap()],
            );
            let path = shared.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(
                &path,
                format!(
                    "---\ntitle: Encoded field in Markdown body\n---\n\n```yaml\n\"api\\u005fkey\": {sensitive_value}\n```\n"
                ),
            )
            .unwrap();
            if already_committed {
                git_ok(&shared, &["add", "-A"]);
                git_ok(&shared, &["commit", "-m", "encoded allowed content"]);
            }

            let result = run(
                &project,
                &["kbrepo", "push", "--message", "publish knowledge"],
            );

            assert_eq!(result.code, 2, "{relative}: {}", result.stderr);
            assert!(result.stderr.contains("credential material"));
            assert!(!result.stderr.contains(sensitive_value));
            assert!(!git(&remote, &["show-ref", "--heads"]).status.success());
        }
    }
}

#[test]
fn shared_push_scans_json_string_escapes_in_markdown_bodies() {
    let sensitive_value = "json-password-value-334455";
    for relative in [
        "team-conventions/encoded-json.md",
        "contributions/conflicts/encoded-json.md",
    ] {
        for already_committed in [false, true] {
            let outer = tempfile::tempdir().unwrap();
            let project = outer.path().join("project");
            let shared = outer.path().join("shared");
            let remote = outer.path().join("remote.git");
            write_shared_project_config(&project, &shared);
            assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
            git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
            git_ok(&shared, &["config", "user.name", "cairnkit test"]);
            std::fs::create_dir_all(&remote).unwrap();
            git_ok(&remote, &["init", "--bare"]);
            git_ok(
                &shared,
                &["remote", "add", "origin", remote.to_str().unwrap()],
            );
            let path = shared.join(relative);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(
                &path,
                format!(
                    "---\ntitle: Encoded URI in Markdown body\n---\n\n```json\n{{\"endpoint\":\"https:\\/\\/user:{sensitive_value}@example.invalid\"}}\n```\n"
                ),
            )
            .unwrap();
            if already_committed {
                git_ok(&shared, &["add", "-A"]);
                git_ok(&shared, &["commit", "-m", "encoded JSON content"]);
            }

            let result = run(
                &project,
                &["kbrepo", "push", "--message", "publish knowledge"],
            );

            assert_eq!(result.code, 2, "{relative}: {}", result.stderr);
            assert!(result.stderr.contains("credential material"));
            assert!(!result.stderr.contains(sensitive_value));
            assert!(!git(&remote, &["show-ref", "--heads"]).status.success());
        }
    }
}

#[test]
fn shared_push_rejects_secret_shaped_paths_in_dirty_and_history() {
    let token = "ghp_abcdefghijklmnopqrstuvwxyz556677";
    for already_committed in [false, true] {
        let outer = tempfile::tempdir().unwrap();
        let project = outer.path().join("project");
        let shared = outer.path().join("shared");
        let remote = outer.path().join("remote.git");
        write_shared_project_config(&project, &shared);
        assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
        git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
        git_ok(&shared, &["config", "user.name", "cairnkit test"]);
        std::fs::create_dir_all(&remote).unwrap();
        git_ok(&remote, &["init", "--bare"]);
        git_ok(
            &shared,
            &["remote", "add", "origin", remote.to_str().unwrap()],
        );
        let path = shared.join("team-conventions").join(format!("{token}.md"));
        std::fs::write(&path, "Benign body under a credential-shaped path.\n").unwrap();
        if already_committed {
            git_ok(&shared, &["add", "-A"]);
            git_ok(&shared, &["commit", "-m", "credential shaped path"]);
        }

        let result = run(
            &project,
            &["kbrepo", "push", "--message", "publish knowledge"],
        );

        assert_eq!(result.code, 2, "{}", result.stderr);
        assert!(result.stderr.contains("credential material"));
        assert!(!result.stderr.contains(token));
        assert!(!git(&remote, &["show-ref", "--heads"]).status.success());
    }
}

#[test]
fn shared_push_rejects_a_committed_case_aliased_tree() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let remote = outer.path().join("remote.git");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    git_ok(&shared, &["config", "core.ignorecase", "false"]);
    std::fs::create_dir_all(&remote).unwrap();
    git_ok(&remote, &["init", "--bare"]);
    git_ok(
        &shared,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );

    let upper_source = write_tech_entry(
        &outer.path().join("upper-source"),
        "TK-CASE-TREE",
        "A committed tree must not contain paths that alias after portable case folding.",
    );
    let lower_source = write_tech_entry(
        &outer.path().join("lower-source"),
        "TK-case-tree",
        "A case-sensitive producer must not publish a tree that another filesystem cannot checkout.",
    );
    let upper_blob = String::from_utf8_lossy(
        &git(
            &shared,
            &["hash-object", "-w", upper_source.to_str().unwrap()],
        )
        .stdout,
    )
    .trim()
    .to_string();
    let lower_blob = String::from_utf8_lossy(
        &git(
            &shared,
            &["hash-object", "-w", lower_source.to_str().unwrap()],
        )
        .stdout,
    )
    .trim()
    .to_string();
    git_ok(&shared, &["add", "log.md"]);
    let upper_cache = format!("100644,{upper_blob},tech-wiki/TK-CASE-TREE.md");
    let lower_cache = format!("100644,{lower_blob},tech-wiki/TK-case-tree.md");
    git_ok(
        &shared,
        &["update-index", "--add", "--cacheinfo", &upper_cache],
    );
    git_ok(
        &shared,
        &["update-index", "--add", "--cacheinfo", &lower_cache],
    );
    git_ok(&shared, &["commit", "-m", "case aliased tree"]);
    git_ok(
        &shared,
        &[
            "update-index",
            "--skip-worktree",
            "tech-wiki/TK-CASE-TREE.md",
            "tech-wiki/TK-case-tree.md",
        ],
    );
    assert!(git(&shared, &["status", "--porcelain"]).stdout.is_empty());

    let result = run(
        &project,
        &["kbrepo", "push", "--message", "publish knowledge"],
    );

    assert_eq!(result.code, 2, "{}", result.stderr);
    assert!(result.stderr.contains("portable path collision"));
    assert!(!git(&remote, &["show-ref", "--heads"]).status.success());
}

#[test]
fn shared_push_targets_only_the_current_branch_and_never_follows_tags() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    let remote = outer.path().join("remote.git");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    git_ok(&shared, &["config", "user.email", "test@example.invalid"]);
    git_ok(&shared, &["config", "user.name", "cairnkit test"]);
    let created = Command::new("git")
        .args(["init", "--bare", remote.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(created.status.success());
    git_ok(
        &shared,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    write_tech_entry(
        &shared,
        "TK-PUSH-BASE",
        "A safe initial shared entry establishes the current branch upstream for this test.",
    );
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "safe base"]);
    git_ok(&shared, &["push", "-u", "origin", "HEAD"]);
    let current_branch =
        String::from_utf8_lossy(&git(&shared, &["branch", "--show-current"]).stdout)
            .trim()
            .to_string();
    git_ok(
        &shared,
        &["tag", "-a", "local-only-tag", "-m", "must not follow"],
    );

    git_ok(&shared, &["switch", "-c", "other"]);
    let other = write_tech_entry(
        &shared,
        "TK-OTHER-BRANCH",
        "The remote baseline on another branch is safe and must remain at this exact commit.",
    );
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "safe other baseline"]);
    git_ok(&shared, &["push", "-u", "origin", "other"]);
    let remote_other_before =
        String::from_utf8_lossy(&git(&remote, &["rev-parse", "refs/heads/other"]).stdout)
            .trim()
            .to_string();
    let token = "ghp_abcdefghijklmnopqrstuvwxyz999999";
    let unsafe_other = std::fs::read_to_string(&other).unwrap().replace(
        "The remote baseline on another branch is safe and must remain at this exact commit.",
        &format!("This unselected branch has an unpublishable credential: {token}"),
    );
    std::fs::write(&other, unsafe_other).unwrap();
    git_ok(&shared, &["add", "-A"]);
    git_ok(&shared, &["commit", "-m", "unsafe other branch commit"]);
    git_ok(&shared, &["switch", &current_branch]);
    git_ok(&shared, &["config", "push.default", "matching"]);
    git_ok(&shared, &["config", "push.followTags", "true"]);
    write_tech_entry(
        &shared,
        "TK-CURRENT-BRANCH",
        "Only this validated current-branch entry may be published by the explicit refspec.",
    );

    let result = run(
        &project,
        &["kbrepo", "push", "--message", "safe exact push"],
    );

    assert_eq!(result.code, 0, "{}", result.stderr);
    assert_eq!(json(&result.stdout)["pushed"], true);
    let remote_other_after =
        String::from_utf8_lossy(&git(&remote, &["rev-parse", "refs/heads/other"]).stdout)
            .trim()
            .to_string();
    assert_eq!(remote_other_after, remote_other_before);
    assert!(!git(
        &remote,
        &["rev-parse", "--verify", "refs/tags/local-only-tag"]
    )
    .status
    .success());
    let published = git(
        &remote,
        &[
            "show",
            &format!("refs/heads/{current_branch}:tech-wiki/TK-CURRENT-BRANCH.md"),
        ],
    );
    assert!(published.status.success());
    assert!(!String::from_utf8_lossy(&published.stdout).contains(token));
}

#[test]
fn shared_sync_roundtrip_preserves_a_lifecycle_decay() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let shared_entry = write_tech_entry(
        &shared,
        "TK-DECAY",
        "An old proven entry must be allowed to decay through the project lifecycle.",
    );
    let proven = std::fs::read_to_string(&shared_entry)
        .unwrap()
        .replace("maturity: draft", "maturity: proven")
        .replace("last_referenced: null", "last_referenced: 2020-01-01");
    std::fs::write(&shared_entry, proven).unwrap();

    assert_eq!(run(&project, &["kbrepo", "sync-in"]).code, 0);
    let decay = run(&project, &["lifecycle", "decay"]);
    assert_eq!(decay.code, 0, "{}", decay.stderr);
    let local_entry = project.join("kb/tech-wiki/TK-DECAY.md");
    assert!(std::fs::read_to_string(&local_entry)
        .unwrap()
        .contains("maturity: verified"));

    let outbound = run(&project, &["kbrepo", "sync-out"]);
    assert_eq!(outbound.code, 0, "{}", outbound.stderr);
    let contributed = std::fs::read_to_string(&shared_entry).unwrap();
    assert!(contributed.contains("maturity: verified"));
    assert!(contributed.contains("update_type: decay"));

    std::fs::remove_file(&local_entry).unwrap();
    let inbound = run(&project, &["kbrepo", "sync-in"]);
    assert_eq!(inbound.code, 0, "{}", inbound.stderr);
    assert!(std::fs::read_to_string(local_entry)
        .unwrap()
        .contains("maturity: verified"));
}

#[test]
fn shared_sync_revalidates_decay_against_later_reference_evidence() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let shared_entry = write_tech_entry(
        &shared,
        "TK-DECAY-THEN-TOUCH",
        "A fresh reference after local decay must prevent stale evidence from demoting shared knowledge.",
    );
    let proven = std::fs::read_to_string(&shared_entry)
        .unwrap()
        .replace("maturity: draft", "maturity: proven")
        .replace("last_referenced: null", "last_referenced: 2020-01-01");
    std::fs::write(&shared_entry, proven).unwrap();
    assert_eq!(run(&project, &["kbrepo", "sync-in"]).code, 0);
    assert_eq!(run(&project, &["lifecycle", "decay"]).code, 0);
    let run_dir = project.join("docs/workflows/decay-touch");
    std::fs::create_dir_all(&run_dir).unwrap();
    std::fs::write(
        run_dir.join("05-implement.md"),
        "knowledgeReferences:\n- id: TK-DECAY-THEN-TOUCH\n",
    )
    .unwrap();
    assert_eq!(
        run(
            &project,
            &["kb", "touch", "--from", run_dir.to_str().unwrap()]
        )
        .code,
        0
    );

    let outbound = run(&project, &["kbrepo", "sync-out"]);
    assert_eq!(outbound.code, 0, "{}", outbound.stderr);
    assert!(json(&outbound.stdout)["conflicts"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("TK-DECAY-THEN-TOUCH")));
    assert!(std::fs::read_to_string(shared_entry)
        .unwrap()
        .contains("maturity: proven"));
}

#[test]
fn shared_sync_roundtrip_propagates_an_explicit_layer_promotion() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let shared_entry = write_tech_entry(
        &shared,
        "TK-LAYER-PROMOTE",
        "A reviewed project entry should propagate its explicit shared layer promotion.",
    );
    let l3 = std::fs::read_to_string(&shared_entry)
        .unwrap()
        .replace("layer: L1", "layer: L3");
    std::fs::write(&shared_entry, l3).unwrap();
    assert_eq!(run(&project, &["kbrepo", "sync-in"]).code, 0);

    let promoted = run(
        &project,
        &[
            "kbrepo",
            "promote",
            "--id",
            "TK-LAYER-PROMOTE",
            "--to",
            "L1",
        ],
    );
    assert_eq!(promoted.code, 0, "{}", promoted.stderr);
    let inbound = run(&project, &["kbrepo", "sync-in"]);

    assert_eq!(inbound.code, 0, "{}", inbound.stderr);
    let local = std::fs::read_to_string(project.join("kb/tech-wiki/TK-LAYER-PROMOTE.md")).unwrap();
    assert!(local.contains("layer: L1"));
    assert!(local.contains("update_type: layer_promote"));
    assert!(local.contains("to_layer: L1"));
}

#[test]
fn shared_sync_rejects_a_history_backed_reviewed_layer_downgrade() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);
    let shared_entry = write_tech_entry(
        &shared,
        "TK-NO-DOWNGRADE",
        "A reviewed shared layer must never be downgraded by a project with a longer local history.",
    );
    assert_eq!(run(&project, &["kbrepo", "sync-in"]).code, 0);
    let local_entry = project.join("kb/tech-wiki/TK-NO-DOWNGRADE.md");
    let downgraded = std::fs::read_to_string(&local_entry)
        .unwrap()
        .replace("layer: L1", "layer: L3")
        .replace(
            "history: []",
            "history:\n- date: 2026-07-28\n  update_type: local_edit\n  by: test",
        );
    std::fs::write(&local_entry, downgraded).unwrap();

    let result = run(&project, &["kbrepo", "sync-out"]);

    assert_eq!(result.code, 0, "{}", result.stderr);
    assert!(json(&result.stdout)["conflicts"]
        .as_array()
        .unwrap()
        .contains(&serde_json::json!("TK-NO-DOWNGRADE")));
    assert!(std::fs::read_to_string(shared_entry)
        .unwrap()
        .contains("layer: L1"));
}

#[test]
fn shared_layer_promotion_rejects_wrong_category_and_invalid_promoted_schema() {
    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);

    let wrong_target = write_tech_entry(
        &shared,
        "TK-WRONG-TARGET",
        "A technical entry can only promote from project-local L3 to shared technical L1.",
    );
    let l3 = std::fs::read_to_string(&wrong_target)
        .unwrap()
        .replace("layer: L1", "layer: L3");
    std::fs::write(&wrong_target, l3).unwrap();
    let rejected = run(
        &project,
        &["kbrepo", "promote", "--id", "TK-WRONG-TARGET", "--to", "L2"],
    );
    assert_eq!(rejected.code, 2);
    assert!(rejected.stderr.contains("tech"));
    assert!(wrong_target.exists());
    assert!(std::fs::read_to_string(&wrong_target)
        .unwrap()
        .contains("layer: L3"));

    let invalid_id = write_tech_entry(
        &shared,
        "project-note",
        "An L3 project identifier must not become an invalid shared L1 identifier.",
    );
    let l3 = std::fs::read_to_string(&invalid_id)
        .unwrap()
        .replace("layer: L1", "layer: L3");
    std::fs::write(&invalid_id, l3).unwrap();
    let rejected = run(
        &project,
        &["kbrepo", "promote", "--id", "project-note", "--to", "L1"],
    );
    assert_eq!(rejected.code, 2);
    assert!(rejected.stderr.contains("TK-"));
    assert!(invalid_id.exists());
    assert!(std::fs::read_to_string(&invalid_id)
        .unwrap()
        .contains("layer: L3"));
}

#[cfg(unix)]
#[test]
fn shared_sync_out_rejects_top_level_output_symlinks_before_any_external_write() {
    use std::os::unix::fs::symlink;

    let outer = tempfile::tempdir().unwrap();
    let project = outer.path().join("project");
    let shared = outer.path().join("shared");
    write_shared_project_config(&project, &shared);
    assert_eq!(run(&project, &["kbrepo", "init"]).code, 0);

    let outside_log = outer.path().join("outside-log.md");
    std::fs::write(&outside_log, "UNCHANGED LOG\n").unwrap();
    std::fs::remove_file(shared.join("log.md")).unwrap();
    symlink(&outside_log, shared.join("log.md")).unwrap();
    write_tech_entry(
        &shared,
        "TK-CONFLICT",
        "The existing shared body makes the local entry a staged conflict candidate.",
    );
    write_tech_entry(
        &project.join("kb"),
        "TK-CONFLICT",
        "The divergent local body would append the shared conflict log without the guard.",
    );

    let log_attempt = run(&project, &["kbrepo", "sync-out"]);

    assert_eq!(log_attempt.code, 2);
    assert!(log_attempt.stderr.contains("symlink"));
    assert_eq!(
        std::fs::read_to_string(&outside_log).unwrap(),
        "UNCHANGED LOG\n"
    );

    std::fs::remove_file(shared.join("log.md")).unwrap();
    std::fs::write(shared.join("log.md"), "# log\n").unwrap();
    let outside_catalog = outer.path().join("outside-catalog.md");
    std::fs::write(&outside_catalog, "UNCHANGED CATALOG\n").unwrap();
    symlink(&outside_catalog, shared.join("knowledge-catalog.md")).unwrap();
    let local_entry = write_tech_entry(
        &project.join("kb"),
        "TK-NEW-SYMLINK",
        "A new local entry would rebuild the shared panorama through the malicious symlink.",
    );
    set_entry_layer(&local_entry, "L1", "L3");

    let catalog_attempt = run(&project, &["kbrepo", "sync-out"]);

    assert_eq!(catalog_attempt.code, 2);
    assert!(catalog_attempt.stderr.contains("symlink"));
    assert_eq!(
        std::fs::read_to_string(&outside_catalog).unwrap(),
        "UNCHANGED CATALOG\n"
    );
    assert!(!shared.join("tech-wiki/TK-NEW-SYMLINK.md").exists());
}

// ---- knowledge loop: end-to-end proof ----
//
// These three tests prove the knowledge loop closes using ONLY the real `cairn`
// binary (`run()` -> subprocess) + `tempfile::TempDir` + `std::fs`. No Claude Code,
// no network, no Git remote, no agent invocation (acceptance checkbox 10, by construction).

/// Write a valid tech seed entry on `applicable_phases: [ARCHITECT_BACKEND]`.
/// `class` ∈ {"point","causal","spatiotemporal"} drives query sort rank
/// (causal > point), so callers control which id surfaces first. Parameterized
/// variant of `kb_entry` (which hardcodes TK-001); `kb_entry` stays untouched.
fn seed_entry(root: &Path, id: &str, class: &str) -> PathBuf {
    let p = root.join(format!("kb/tech-wiki/{id}.md"));
    std::fs::create_dir_all(p.parent().unwrap()).unwrap();
    std::fs::write(
        &p,
        format!(
            "---\nid: {id}\ntitle: Pagination\ncategory: tech\ndomain: null\ntype: decision\nguideline_polarity: null\nmaturity: draft\nknowledge_class: {class}\nlayer: L1\ntags: [mysql]\napplicable_phases: [ARCHITECT_BACKEND]\nevidence: {{contributors: [you], sources: [], projects: [], last_referenced: null, ref_count: 0}}\nhistory: []\n---\nKeyset beats OFFSET under deep paging because it avoids scanning and discarding rows here.\n"
        ),
    )
    .unwrap();
    p
}

/// Write `knowledge-candidates.json` (exact filename from
/// `extract_gate.rs::CANDIDATES_FILE`) into `run_dir` as a JSON array.
/// Creates `run_dir` if absent.
fn write_candidates(run_dir: &Path, candidates: serde_json::Value) {
    std::fs::create_dir_all(run_dir).unwrap();
    std::fs::write(
        run_dir.join("knowledge-candidates.json"),
        serde_json::to_string(&candidates).unwrap(),
    )
    .unwrap();
}

/// One gate-passing candidate: id TK-100, type pitfall, knowledge_class causal,
/// applicable_phases [IMPLEMENT] (a phase the first query returns empty for),
/// body >= 80 chars after trim.
fn candidate_pass() -> serde_json::Value {
    serde_json::json!({
        "id": "TK-100",
        "title": "Cache stampede guard",
        "category": "tech",
        "type": "pitfall",
        "knowledge_class": "causal",
        "layer": "L3",
        "applicable_phases": ["IMPLEMENT"],
        "tags": ["cache"],
        "body": "Use a single-flight lock or request coalescing so a cache miss does not let every concurrent caller hit the database at once."
    })
}

/// Two gate-failing candidates covering >= 2 distinct reasons:
///  - title "Too shallow": body too short -> "insufficient depth (body too short)".
///  - title "Bad type": invalid type + empty applicable_phases ->
///    "missing/invalid type" AND "not transferable (no applicable_phases)".
fn candidates_fail() -> Vec<serde_json::Value> {
    vec![
        serde_json::json!({
            "id": "TK-101",
            "title": "Too shallow",
            "category": "tech",
            "type": "pitfall",
            "knowledge_class": "causal",
            "layer": "L3",
            "applicable_phases": ["IMPLEMENT"],
            "tags": [],
            "body": "too short"
        }),
        serde_json::json!({
            "id": "TK-102",
            "title": "Bad type",
            "category": "tech",
            "type": "not-a-real-type",
            "knowledge_class": "causal",
            "layer": "L3",
            "applicable_phases": [],
            "tags": [],
            "body": "This body is comfortably longer than the eighty character minimum so only the type and phases fail."
        }),
    ]
}

#[test]
fn knowledge_loop_closes() {
    let d = project();
    let root = d.path();

    // [R1] seed indexed: validate (exit 0) + build-index (total == 1).
    let seed = seed_entry(root, "TK-001", "causal");
    assert_eq!(
        run(root, &["kb", "validate", seed.to_str().unwrap()]).code,
        0
    );
    assert_eq!(json(&run(root, &["kb", "build-index"]).stdout)["total"], 1);

    // [R2 baseline] IMPLEMENT phase returns nothing yet — capture for the R6 delta.
    let first = json(
        &run(
            root,
            &["kb", "query", "--stage", "IMPLEMENT", "--budget", "300"],
        )
        .stdout,
    );
    let first_ids: Vec<String> = first["injected_ids"]
        .as_array()
        .unwrap()
        .iter()
        .map(|x| x.as_str().unwrap().to_string())
        .collect();
    assert!(
        !first_ids.iter().any(|x| x == "TK-100"),
        "TK-100 must not pre-exist for the loop-closure delta"
    );

    // [R2] seed retrievable on its own phase.
    let q_arch = json(
        &run(
            root,
            &[
                "kb",
                "query",
                "--stage",
                "ARCHITECT_BACKEND",
                "--budget",
                "300",
            ],
        )
        .stdout,
    );
    assert!(q_arch["injected_ids"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x == "TK-001"));

    // [R4] extract: good candidate written, bad candidates rejected with reasons.
    let run_dir = root.join("docs/workflows/r1");
    let mut candidates = vec![candidate_pass()];
    candidates.extend(candidates_fail());
    write_candidates(&run_dir, serde_json::Value::Array(candidates));
    let ex = json(
        &run(
            root,
            &["kb", "extract", "--from", run_dir.to_str().unwrap()],
        )
        .stdout,
    );
    assert!(ex["written"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x == "TK-100"));

    // [R4 draft] extracted entry lands on disk as a draft.
    let extracted = std::fs::read_to_string(root.join("kb/tech-wiki/TK-100.md")).unwrap();
    assert!(extracted.contains("maturity: draft"));

    // [D4] extract does NOT auto-index — re-build before the loop-closing query.
    assert_eq!(json(&run(root, &["kb", "build-index"]).stdout)["total"], 2);

    // [R6] loop closes: TK-100 now visible on IMPLEMENT, and was NOT in first_ids.
    let second = json(
        &run(
            root,
            &["kb", "query", "--stage", "IMPLEMENT", "--budget", "300"],
        )
        .stdout,
    );
    let second_ids = second["injected_ids"].as_array().unwrap();
    assert!(
        second_ids.iter().any(|x| x == "TK-100"),
        "extracted id must surface on its phase after re-index"
    );
    assert!(
        !first_ids.iter().any(|x| x == "TK-100"),
        "loop closes only if TK-100 was newly visible (delta), not pre-existing"
    );

    // [R5] refs drive promotion: touch advances the seed, then promote.
    std::fs::write(
        run_dir.join("03-arch.md"),
        r#"{"knowledgeReferences":[{"id":"TK-001"}]}"#,
    )
    .unwrap();
    let touch = json(&run(root, &["kb", "touch", "--from", run_dir.to_str().unwrap()]).stdout);
    assert!(touch["updated"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x == "TK-001"));
    let promote = json(&run(root, &["lifecycle", "promote"]).stdout);
    assert!(promote["promoted"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x == "TK-001"));
}

#[test]
fn budget_never_truncates_silently() {
    let d = project();
    let root = d.path();

    // Two same-phase entries; causal sorts before point, so TK-002 is the one cut.
    seed_entry(root, "TK-001", "causal");
    seed_entry(root, "TK-002", "point");
    assert_eq!(json(&run(root, &["kb", "build-index"]).stdout)["total"], 2);

    // Under-budget: something was cut -> `dropped` non-empty and names what was dropped.
    let tight = json(
        &run(
            root,
            &[
                "kb",
                "query",
                "--stage",
                "ARCHITECT_BACKEND",
                "--budget",
                "2",
            ],
        )
        .stdout,
    );
    let dropped = tight["dropped"].as_array().unwrap();
    assert!(!dropped.is_empty(), "truncation must never be silent");
    assert!(
        dropped.iter().any(|x| x["id"] == "TK-002"),
        "dropped must name the cut entry"
    );
    assert_eq!(tight["injected_ids"].as_array().unwrap().len(), 1);

    // Sufficient budget: nothing dropped, not over budget, both surface (negative control).
    let wide = json(
        &run(
            root,
            &[
                "kb",
                "query",
                "--stage",
                "ARCHITECT_BACKEND",
                "--budget",
                "100",
            ],
        )
        .stdout,
    );
    assert_eq!(wide["over_budget"], false);
    assert!(wide["dropped"].as_array().unwrap().is_empty());
    assert_eq!(wide["injected_ids"].as_array().unwrap().len(), 2);
}

#[test]
fn over_budget_flags_oversized_top_entry() {
    let d = project();
    let root = d.path();

    // Single entry whose serialized block is many lines, queried with a budget
    // (1 line) guaranteed smaller than that one block.
    seed_entry(root, "TK-001", "causal");
    assert_eq!(json(&run(root, &["kb", "build-index"]).stdout)["total"], 1);

    let res = json(
        &run(
            root,
            &[
                "kb",
                "query",
                "--stage",
                "ARCHITECT_BACKEND",
                "--budget",
                "1",
            ],
        )
        .stdout,
    );

    // The single top-ranked entry alone exceeds budget: flagged, never silently omitted.
    assert_eq!(
        res["over_budget"], true,
        "an oversized sole entry must be flagged over_budget"
    );
    assert!(
        res["injected_ids"]
            .as_array()
            .unwrap()
            .iter()
            .any(|x| x == "TK-001"),
        "the oversized entry is still included, not silently dropped"
    );
    assert!(
        res["dropped"].as_array().unwrap().is_empty(),
        "no second entry exists, so nothing is dropped"
    );
}

#[test]
fn extract_gate_rejects_with_reasons() {
    let d = project();
    let root = d.path();
    let run_dir = root.join("docs/workflows/r1");

    let mut candidates = vec![candidate_pass()];
    candidates.extend(candidates_fail());
    write_candidates(&run_dir, serde_json::Value::Array(candidates));

    let ex = json(
        &run(
            root,
            &["kb", "extract", "--from", run_dir.to_str().unwrap()],
        )
        .stdout,
    );

    // Good candidate written.
    assert!(ex["written"]
        .as_array()
        .unwrap()
        .iter()
        .any(|x| x == "TK-100"));

    // Bad candidates rejected, keyed by title, with non-empty reasons (substring-matched).
    let rejected = ex["rejected"].as_array().unwrap();
    let shallow = rejected
        .iter()
        .find(|x| x["title"] == "Too shallow")
        .expect("'Too shallow' must be rejected");
    let shallow_reasons = shallow["reasons"].as_array().unwrap();
    assert!(!shallow_reasons.is_empty());
    assert!(shallow_reasons
        .iter()
        .any(|r| r.as_str().unwrap().contains("insufficient depth")));

    let bad_type = rejected
        .iter()
        .find(|x| x["title"] == "Bad type")
        .expect("'Bad type' must be rejected");
    let bad_type_reasons: Vec<&str> = bad_type["reasons"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r.as_str().unwrap())
        .collect();
    assert!(bad_type_reasons
        .iter()
        .any(|r| r.contains("missing/invalid type")));
    assert!(bad_type_reasons
        .iter()
        .any(|r| r.contains("no applicable_phases")));

    // Bad candidates were never written to disk.
    assert!(!root.join("kb/tech-wiki/TK-101.md").exists());
    assert!(!root.join("kb/tech-wiki/TK-102.md").exists());
}

/// AC#2 / Bug 1: `kb touch` against the real moat-hardening artifacts — WITH the JSON
/// workaround file removed — collects TK-DOG-003..006 from the YAML/bullet reference
/// blocks, and never scrapes TK-DOG-007..010 (which live only in prose / `created:` /
/// `wroteBack:` / tables, not in a reference `- id:` line or TK- bullet).
#[test]
fn kb_touch_parses_yaml_reference_blocks() {
    let d = project();
    let root = d.path();

    // Seed only the entries this run actually applied.
    for id in ["TK-DOG-003", "TK-DOG-004", "TK-DOG-005", "TK-DOG-006"] {
        seed_entry(root, id, "causal");
    }

    // Hermetic fixtures: write artifacts carrying the real knowledgeReferences shapes
    // directly. Do NOT read docs/workflows/ — it is git-ignored, so it exists locally but
    // is absent on a fresh CI clone (this is what broke CI). Shape A: a fenced-yaml `- id:`
    // list, with `created:`/`wroteBack:` flow lists as over-match traps that must be ignored.
    // Shape B: bare `- TK-...` bullets under a heading.
    let run_dir = root.join("docs/workflows/moat");
    std::fs::create_dir_all(&run_dir).unwrap();
    std::fs::write(
        run_dir.join("01-product.md"),
        "## knowledgeReferences\n\n```yaml\nknowledgeReferences:\n  - id: TK-DOG-003\n  - id: TK-DOG-005\n  created: [TK-DOG-007, TK-DOG-008]\n  wroteBack: [TK-DOG-009, TK-DOG-010]\n```\n",
    )
    .unwrap();
    std::fs::write(
        run_dir.join("08-e2e.md"),
        "## knowledgeReferences\n\n- TK-DOG-004 applied this run\n- TK-DOG-006 applied this run\n",
    )
    .unwrap();

    let res = json(&run(root, &["kb", "touch", "--from", run_dir.to_str().unwrap()]).stdout);
    let updated: Vec<&str> = res["updated"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    for id in ["TK-DOG-003", "TK-DOG-004", "TK-DOG-005", "TK-DOG-006"] {
        assert!(
            updated.contains(&id),
            "{id} must be collected from YAML blocks"
        );
    }

    let referenced: Vec<&str> = res["referenced"]
        .as_array()
        .unwrap()
        .iter()
        .map(|v| v.as_str().unwrap())
        .collect();
    for id in ["TK-DOG-007", "TK-DOG-008", "TK-DOG-009", "TK-DOG-010"] {
        assert!(
            !referenced.contains(&id),
            "{id} must NOT be scraped (it is prose/created/wroteBack, not a reference)"
        );
    }
}

// ---- evolve safety ----

#[test]
fn evolve_lifecycle_and_never_touches_harness() {
    let d = project();
    std::fs::create_dir_all(d.path().join("agents")).unwrap();
    std::fs::write(d.path().join("agents/dev.md"), "ORIGINAL").unwrap();
    assert_eq!(
        run(
            d.path(),
            &["evolve", "propose", "--id", "fix-1", "--content", "x"]
        )
        .code,
        0
    );
    assert!(
        json(&run(d.path(), &["evolve", "list", "--state", "pending"]).stdout)["proposals"]
            .as_array()
            .unwrap()
            .contains(&serde_json::json!("fix-1"))
    );
    assert_eq!(run(d.path(), &["evolve", "apply", "--id", "fix-1"]).code, 0);
    // the harness file is untouched
    assert_eq!(
        std::fs::read_to_string(d.path().join("agents/dev.md")).unwrap(),
        "ORIGINAL"
    );
    assert_eq!(run(d.path(), &["evolve", "apply", "--id", "nope"]).code, 2);
}

#[test]
fn evolve_rejects_traversal_id() {
    let d = project();
    assert_eq!(
        run(
            d.path(),
            &["evolve", "propose", "--id", "../../evil", "--content", "x"]
        )
        .code,
        2
    );
}
