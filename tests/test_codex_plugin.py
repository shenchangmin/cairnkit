"""Dependency-free public contract tests for the cairnkit Codex plugin."""

import json
import os
import re
import shutil
import stat
import subprocess
import tempfile
import unittest
from pathlib import Path


REPOSITORY = Path(__file__).resolve().parents[1]
PLUGIN_ROOT = REPOSITORY / "plugins" / "cairnkit"
ROLE_NAMES = (
    "architect-be",
    "architect-fe",
    "archiver",
    "codebase-profiler",
    "dev",
    "doc-collector",
    "knowledge-builder",
    "product",
    "tech",
    "verify",
    "visual",
)
ROUTED_ENTRYPOINTS = (
    ("team-init", "team-init.md"),
    ("flow-run", "flow-run.md"),
    ("flow-status", "flow-status.md"),
    ("flow-import", "flow-import.md"),
    ("knowledge", "knowledge.md"),
    ("evolve", "evolve.md"),
    ("evolve-apply", "evolve-apply.md"),
)


def read_front_matter(path):
    """Return a Skill's small YAML front matter without a YAML dependency."""
    content = path.read_text(encoding="utf-8")
    match = re.match(r"\A---\n(?P<front_matter>.*?)\n---\n", content, re.DOTALL)
    if not match:
        raise AssertionError("%s must start with YAML front matter" % path)
    return match.group("front_matter"), content


def quoted_toml_value(text, key):
    match = re.search(r"(?m)^%s\s*=\s*[\"']([^\"']+)[\"']\s*$" % re.escape(key), text)
    return match.group(1) if match else None


def non_comment_tokens(text):
    return [line.strip() for line in text.splitlines() if line.strip() and not line.lstrip().startswith("#")]


class CodexPluginContractTests(unittest.TestCase):
    def test_plugin_manifest_packages_the_skills_only_plugin(self):
        manifest_path = PLUGIN_ROOT / ".codex-plugin" / "plugin.json"
        self.assertTrue(manifest_path.is_file(), "the isolated package needs a Codex plugin manifest")
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))

        self.assertEqual("cairnkit", manifest.get("name"))
        self.assertRegex(manifest.get("version", ""), r"^\d+\.\d+\.\d+$")
        self.assertTrue(manifest.get("description", "").strip())
        self.assertEqual("./skills/", manifest.get("skills"))
        for forbidden_component in ("mcpServers", "apps", "hooks"):
            self.assertNotIn(forbidden_component, manifest)

    def test_native_marketplace_installs_an_isolated_plugin_package(self):
        marketplace_path = REPOSITORY / ".agents" / "plugins" / "marketplace.json"
        self.assertTrue(marketplace_path.is_file(), "Codex needs a native repo marketplace")
        marketplace = json.loads(marketplace_path.read_text(encoding="utf-8"))
        self.assertEqual("cairnkit", marketplace.get("name"))
        self.assertEqual("cairnkit", marketplace.get("interface", {}).get("displayName"))
        plugins = marketplace.get("plugins")
        self.assertIsInstance(plugins, list)
        self.assertEqual(1, len(plugins))
        plugin = plugins[0]
        self.assertEqual("cairnkit", plugin.get("name"))
        self.assertEqual(
            {"source": "local", "path": "./plugins/cairnkit"},
            plugin.get("source"),
        )
        self.assertEqual(
            {"installation": "AVAILABLE", "authentication": "ON_INSTALL"},
            plugin.get("policy"),
        )
        self.assertEqual("Developer Tools", plugin.get("category"))

        self.assertFalse(
            (REPOSITORY / ".codex-plugin" / "plugin.json").exists(),
            "the repository root would package Claude commands and the whole source checkout",
        )
        self.assertEqual(
            {".codex-plugin", "resources", "skills"},
            {path.name for path in PLUGIN_ROOT.iterdir()},
        )

        for skill_name in ("cairnkit", "workflow-orchestrator"):
            source = REPOSITORY / "skills" / skill_name / "SKILL.md"
            packaged = PLUGIN_ROOT / "skills" / skill_name / "SKILL.md"
            self.assertEqual(source.read_bytes(), packaged.read_bytes(), skill_name)
            self.assertFalse(packaged.is_symlink(), "published skills must be real files")

        expected_commands = {filename for _, filename in ROUTED_ENTRYPOINTS}
        packaged_commands = PLUGIN_ROOT / "resources" / "commands"
        self.assertEqual(expected_commands, {path.name for path in packaged_commands.glob("*.md")})
        for filename in expected_commands:
            self.assertEqual(
                (REPOSITORY / "commands" / filename).read_bytes(),
                (packaged_commands / filename).read_bytes(),
                filename,
            )

        packaged_agents = PLUGIN_ROOT / "resources" / "agents"
        self.assertEqual(
            {role_name + ".md" for role_name in ROLE_NAMES},
            {path.name for path in packaged_agents.glob("*.md")},
        )
        for role_name in ROLE_NAMES:
            filename = role_name + ".md"
            self.assertEqual(
                (REPOSITORY / "agents" / filename).read_bytes(),
                (packaged_agents / filename).read_bytes(),
                filename,
            )

    def test_bundled_skills_are_discoverable_and_router_maps_entrypoints(self):
        for skill_name in ("cairnkit", "workflow-orchestrator"):
            skill_path = REPOSITORY / "skills" / skill_name / "SKILL.md"
            self.assertTrue(skill_path.is_file(), "%s must be bundled" % skill_name)
            front_matter, _ = read_front_matter(skill_path)
            self.assertRegex(front_matter, r"(?m)^name:\s*%s\s*$" % re.escape(skill_name))
            self.assertRegex(front_matter, r"(?m)^description:\s*.+")

        _, router = read_front_matter(REPOSITORY / "skills" / "cairnkit" / "SKILL.md")
        for entrypoint, command in ROUTED_ENTRYPOINTS:
            self.assertRegex(
                router,
                r"(?m)^\|\s*%s\s*\|\s*%s\s*\|"
                % (re.escape(entrypoint), re.escape(command)),
            )
        self.assertIn("`resources/commands/`", router)
        self.assertIn("`commands/`", router)
        self.assertIn("`cairnkit:workflow-orchestrator`", router)

    def test_workflow_orchestrator_enforces_cross_harness_role_isolation(self):
        """Catch a worker fallback, archive query, or TEST-failure regression."""
        front_matter, skill = read_front_matter(REPOSITORY / "skills" / "workflow-orchestrator" / "SKILL.md")
        description_match = re.search(
            r"(?m)^description:\s*>-\n(?P<value>(?:[ \t]+[^\n]*\n?)*)",
            front_matter,
        )
        self.assertIsNotNone(description_match, "workflow-orchestrator needs folded description")
        if description_match is None:
            return
        description = " ".join(line.strip() for line in description_match.group("value").splitlines())
        self.assertTrue(description.startswith("Use when"), description)

        dispatch = skill.split("## Cross-harness role dispatch contract", 1)[1].split("## The loop", 1)[0]
        dispatch_words = re.sub(r"\s+", " ", dispatch)
        self.assertIn(
            "Only use a named role when the host explicitly exposes it as a named role bundled with this cairnkit plugin.",
            dispatch_words,
        )
        self.assertIn(
            "Installed Codex always dispatches a fresh generic `worker`, even if it finds a same-named project or global profile.",
            dispatch_words,
        )
        self.assertNotIn("writable worker", dispatch_words)
        self.assertIn("Never use `.codex/agents`", dispatch)
        self.assertIn("Never substitute the parent as that role", dispatch_words)
        self.assertIn('`fork_turns="none"`', dispatch)
        self.assertIn('test -s "docs/workflows/<run-id>/<expected artifact>"', dispatch)
        self.assertNotIn("<mandate budget>", dispatch)

        archive = re.sub(r"\s+", " ", dispatch.split("### ARCHIVE exception", 1)[1])
        self.assertIn("do not add a pre-dispatch KB query, query budget, or `knowledgeReferences` requirement", archive)
        self.assertIn("`kb extract`, `kb touch`, `kb build-index`", archive)
        self.assertIn("knowledge-candidates.json", archive)
        self.assertIn("Allow direct writes only to", archive)

        dispatch_prompt = dispatch.split("The dispatch prompt must contain", 1)[1].split(
            "The full mandate inside the prompt", 1
        )[0]
        self.assertIn("Path mode: <path-mode>", dispatch_prompt)

        test_failure = re.sub(r"\s+", " ", skill.split("A FAIL at `TEST`", 1)[1].split("7. Repeat", 1)[0])
        self.assertIn("stop", test_failure)
        self.assertIn("fresh `verify` worker", test_failure)
        self.assertNotIn("state fail --stage TEST", test_failure)

        route = skill.split("## Route at INTENT_GATE", 1)[1].split("## Cross-harness", 1)[0]
        self.assertIn("`tooling`", route)

        loop = skill.split("## The loop", 1)[1].split("## Hard rules", 1)[0]
        clarify = loop.split("If `pending_clarify` is set", 1)[1].split("At `INIT`", 1)[0]
        clarify_words = re.sub(r"\s+", " ", clarify)
        self.assertIn("`state approve-clarify`", clarify)
        self.assertIn("`state advance`", clarify)
        self.assertIn("restart from `state show`", clarify_words)
        self.assertIn("current stage is `CLARIFY_*` while `pending_clarify` is null", clarify_words)
        self.assertIn("already recorded", clarify_words)

        init = loop.split("At `INIT`", 1)[1].split("At `INTENT_GATE`", 1)[0]
        self.assertIn("`kbrepo sync-in`", init)
        self.assertLess(init.index("`kbrepo sync-in`"), init.index("`kb build-index`"))

        archiver_mandate = (REPOSITORY / "agents" / "archiver.md").read_text(encoding="utf-8")
        self.assertIn("cairn --root . kbrepo sync-out", archiver_mandate)
        self.assertIn("does not commit or push", re.sub(r"\s+", " ", archiver_mandate))
        self.assertNotIn("kbrepo push", archive)

        flow_run = re.sub(r"\s+", " ", (REPOSITORY / "commands" / "flow-run.md").read_text(encoding="utf-8"))
        self.assertIn("only when the host exposes a named cairnkit plugin role", flow_run)
        self.assertIn("same-named project/global profile", flow_run)

    def test_flow_import_uses_the_same_isolated_worker_boundary(self):
        flow_import = (REPOSITORY / "commands" / "flow-import.md").read_text(encoding="utf-8")
        words = re.sub(r"\s+", " ", flow_import)
        self.assertIn("`resources/agents/`", flow_import)
        self.assertIn("`fork_turns=\"none\"`", flow_import)
        self.assertIn("same-named project or global profile", words)
        self.assertIn("Never use `.codex/agents`", flow_import)
        self.assertIn("never substitute the parent", words)
        self.assertIn("do not elevate permissions", words)
        for artifact in (
            "docs/knowledge-import/01-sources.md",
            "docs/knowledge-import/02-profile.md",
            "docs/knowledge-import/knowledge-candidates.json",
            "docs/knowledge-import/03-summary.md",
        ):
            self.assertIn('test -s "%s"' % artifact, flow_import)
        self.assertIn(
            "Only after the current step's required outputs and required indexing pass",
            words,
        )

    def test_command_contracts_do_not_leak_claude_slash_commands_to_codex(self):
        router = (REPOSITORY / "skills" / "cairnkit" / "SKILL.md").read_text(encoding="utf-8")
        self.assertIn("## User-facing entrypoint rendering", router)
        self.assertIn("`$cairnkit:cairnkit", router)
        self.assertIn("Never tell an installed Codex user to run a Claude slash command", router)

        slash_entrypoint = re.compile(
            r"(?<![\w.])/(?:team-init|flow-run|flow-status|flow-import|knowledge|evolve(?::apply)?)\b"
        )
        for _, filename in ROUTED_ENTRYPOINTS:
            contract = (REPOSITORY / "commands" / filename).read_text(encoding="utf-8")
            body = re.sub(r"(?m)^# /[^\n]+\n", "", contract)
            self.assertNotRegex(body, slash_entrypoint, filename)

        for relative_path in ("src/config.rs", "src/gate.rs", "src/main.rs"):
            source = (REPOSITORY / relative_path).read_text(encoding="utf-8")
            self.assertNotRegex(
                source,
                r'"[^"\n]*/(?:team-init|flow-run)\b',
                relative_path,
            )

        claude = (REPOSITORY / "CLAUDE.md").read_text(encoding="utf-8")
        self.assertIn("/cairnkit:flow-run", claude)
        self.assertIn("$cairnkit:cairnkit", claude)
        for stale_contract in ("${CLAUDE_PLUGIN_ROOT}", "knowledge-*", "userConfig"):
            self.assertNotIn(stale_contract, claude)

        for relative_path in (
            "README.md",
            "SETUP.md",
            "USAGE.md",
            "CHANGELOG.md",
            "CLAUDE.md",
            "AGENTS.md",
            "docs/ADAPTERS.md",
            "docs/superpowers/specs/2026-07-28-codex-plugin-design.md",
        ):
            content = (REPOSITORY / relative_path).read_text(encoding="utf-8")
            self.assertNotRegex(content, slash_entrypoint, relative_path)

    def test_flow_run_separates_completed_new_runs_from_active_resumes(self):
        flow_run = (REPOSITORY / "commands" / "flow-run.md").read_text(encoding="utf-8")
        words = re.sub(r"\s+", " ", flow_run)
        self.assertIn("`cairn --root . state show`", flow_run)
        self.assertIn("stage is `DONE`", words)
        self.assertIn("`cairn --root . state new --run-id <run-id>`", flow_run)
        self.assertIn("numeric suffix", words)
        self.assertIn("distinct new task", words)
        self.assertIn("never substitute the new request into the active run", words)
        self.assertIn("`state new --force`", flow_run)
        self.assertIn("only after the user explicitly chooses", words)

        status = re.sub(
            r"\s+",
            " ",
            (REPOSITORY / "commands" / "flow-status.md").read_text(encoding="utf-8"),
        )
        self.assertIn("If the stage is `DONE`", status)
        self.assertIn("start a new run", status)

        for relative_path in ("AGENTS.md", ".codex/AGENTS.md"):
            contract = re.sub(
                r"\s+",
                " ",
                (REPOSITORY / relative_path).read_text(encoding="utf-8"),
            )
            self.assertIn("state new", contract, relative_path)
            self.assertIn("DONE", contract, relative_path)
            self.assertIn("distinct new task", contract, relative_path)

    def test_role_mandates_match_the_commands_and_single_path_contract(self):
        for role_path in (REPOSITORY / "agents").glob("*.md"):
            front_matter, mandate = read_front_matter(role_path)
            if "cairn --root" in mandate:
                tools_match = re.search(r"(?m)^tools:\s*(.+)$", front_matter)
                self.assertIsNotNone(tools_match, role_path.name)
                self.assertIn("Bash", tools_match.group(1), role_path.name)

        for role_name in ("product", "architect-be"):
            content = (REPOSITORY / "agents" / (role_name + ".md")).read_text(encoding="utf-8")
            self.assertNotRegex(content, r"\bB[13]\b", role_name)

        dev = re.sub(
            r"\s+",
            " ",
            (REPOSITORY / "agents" / "dev.md").read_text(encoding="utf-8"),
        )
        self.assertIn("path mode is `single`", dev)
        self.assertIn("do not require `03-arch.md`", dev)
        self.assertIn("original user request", dev)

        builder = re.sub(
            r"\s+",
            " ",
            (REPOSITORY / "agents" / "knowledge-builder.md").read_text(encoding="utf-8"),
        )
        self.assertIn("unique `TK-...` or `BK-...`", builder)
        self.assertIn("layer` to `L3`", builder)
        self.assertIn("A nonzero result from either command is a hard failure", builder)

    def test_archive_contract_distills_candidates_before_extraction(self):
        archiver = (REPOSITORY / "agents" / "archiver.md").read_text(encoding="utf-8")
        words = re.sub(r"\s+", " ", archiver)
        candidate_position = archiver.index("knowledge-candidates.json")
        extract_position = archiver.index("cairn --root . kb extract")
        self.assertLess(candidate_position, extract_position)
        self.assertIn("valid empty list `[]`", words)
        self.assertIn("A nonzero exit is a hard failure", words)
        self.assertIn("Any nonzero exit from steps 3–5 is also a hard failure", words)
        self.assertIn("set `layer` to `L3`", words)

    def test_evolve_apply_never_mutates_an_ordinary_consumer_or_auto_commits(self):
        contract = (REPOSITORY / "commands" / "evolve-apply.md").read_text(encoding="utf-8")
        words = re.sub(r"\s+", " ", contract)
        self.assertIn("validated cairnkit source checkout", words)
        self.assertIn("`.agents/plugins/marketplace.json`", contract)
        self.assertIn("`plugins/cairnkit/.codex-plugin/plugin.json`", contract)
        self.assertIn("Do not edit an installed plugin cache or an ordinary consumer project", words)
        self.assertIn("separately and explicitly requests a commit", words)
        self.assertNotIn("Commit the change", contract)
        self.assertNotIn("git commit", contract)

    def test_untrusted_request_is_not_interpolated_into_a_shell_command(self):
        orchestrator = (
            REPOSITORY / "skills" / "workflow-orchestrator" / "SKILL.md"
        ).read_text(encoding="utf-8")
        self.assertNotIn("intent classify --text", orchestrator)
        self.assertNotIn('"<request>"', orchestrator)
        self.assertIn("Classify the original user request yourself", orchestrator)

    def test_run_ids_are_constrained_before_engine_paths_are_joined(self):
        config_source = (REPOSITORY / "src" / "config.rs").read_text(encoding="utf-8")
        state_source = (REPOSITORY / "src" / "state.rs").read_text(encoding="utf-8")
        flow_run = (REPOSITORY / "commands" / "flow-run.md").read_text(encoding="utf-8")
        flow_run_words = re.sub(r"\s+", " ", flow_run)
        self.assertIn("pub fn is_valid_run_id", config_source)
        self.assertIn("ensure_valid_run_id(run_id)?", config_source)
        self.assertIn("STATE.yaml has an invalid run_id", config_source)
        self.assertIn("ensure_valid_run_id(run_id)?", state_source)
        self.assertIn("ASCII letters, digits, `_`, or `-`", flow_run_words)
        self.assertIn("1–128 characters", flow_run_words)

    def test_import_never_precipitates_or_pushes_secrets(self):
        collector = (REPOSITORY / "agents" / "doc-collector.md").read_text(encoding="utf-8")
        profiler = (REPOSITORY / "agents" / "codebase-profiler.md").read_text(encoding="utf-8")
        builder = (REPOSITORY / "agents" / "knowledge-builder.md").read_text(encoding="utf-8")
        knowledge = (REPOSITORY / "commands" / "knowledge.md").read_text(encoding="utf-8")
        for mandate in (collector, profiler, builder):
            words = re.sub(r"\s+", " ", mandate)
            self.assertIn("Never read or record known secret files", words)
            self.assertIn("`.env`, `.env.*`, private keys", mandate)
            self.assertIn("never print or copy the secret value", words)
        self.assertIn("Before materializing any candidate", builder)
        self.assertIn("stop the extraction", re.sub(r"\s+", " ", builder))
        self.assertIn("Before `kbrepo push`", knowledge)
        self.assertIn("filenames only", knowledge)
        self.assertIn("stop without pushing", knowledge)

    def test_evolve_proposal_has_no_implicit_external_notification(self):
        evolve = (REPOSITORY / "commands" / "evolve.md").read_text(encoding="utf-8")
        words = re.sub(r"\s+", " ", evolve)
        self.assertNotIn("cairn --root . notify", evolve)
        self.assertIn("Do not send a notification or any other external message", words)
        self.assertIn("separately identifies the target and explicitly requests it", words)

    def test_verify_mandate_matches_nonretryable_test_contract(self):
        """Keep verify's failure protocol aligned with the workflow orchestrator."""
        verify = (REPOSITORY / "agents" / "verify.md").read_text(encoding="utf-8")
        verify_words = re.sub(r"\s+", " ", verify)
        self.assertIn("## Failure handling", verify)
        failure_handling = verify.split("## Failure handling", 1)[1].split("`<run-id>`", 1)[0]
        retryable, test_only = failure_handling.split("### TEST", 1)
        test_words = re.sub(r"\s+", " ", test_only)

        self.assertIn("### BUILD_VERIFY and E2E_VERIFY", retryable)
        self.assertIn("`cairn --root . state fail --stage <stage>`", retryable)
        self.assertIn("retry", retryable)
        self.assertIn("`09-test.md`", test_words)
        self.assertIn("stop and surface", test_words)
        self.assertIn("must not run `cairn --root . state fail --stage TEST`", test_words)
        self.assertIn("human-directed repair", test_words)
        self.assertIn("fresh `verify` worker", test_words)
        self.assertNotIn("state fail --stage TEST", test_words.replace(
            "must not run `cairn --root . state fail --stage TEST`", ""
        ))
        self.assertIn("The verify worker writes the stage artifact itself.", verify_words)
        self.assertIn("The parent verifies it is non-empty before it advances.", verify_words)

        skill = (REPOSITORY / "skills" / "workflow-orchestrator" / "SKILL.md").read_text(encoding="utf-8")
        workflow_test_failure = re.sub(
            r"\s+", " ", skill.split("A FAIL at `TEST`", 1)[1].split("7. Repeat", 1)[0]
        )
        self.assertIn("preserve its truthful artifact", workflow_test_failure)
        self.assertIn("stop and surface the failure for human direction", workflow_test_failure)
        self.assertIn("Do not invoke `state fail` for TEST", workflow_test_failure)
        self.assertIn("fresh `verify` worker", workflow_test_failure)

    def test_project_role_profiles_have_metadata_and_can_write_artifacts(self):
        agents_dir = REPOSITORY / ".codex" / "agents"
        discovered = {path.stem for path in agents_dir.glob("*.toml")}
        self.assertEqual(set(ROLE_NAMES), discovered)

        for role_name in ROLE_NAMES:
            profile = (agents_dir / (role_name + ".toml")).read_text(encoding="utf-8")
            remainder = profile
            required_scalars = {
                "name": role_name,
                "description": None,
                "model_reasoning_effort": None,
                "sandbox_mode": "workspace-write",
            }
            for key, expected in required_scalars.items():
                pattern = re.compile(r"(?m)^%s\s*=\s*\"([^\"]+)\"\s*$" % re.escape(key))
                matches = list(pattern.finditer(profile))
                self.assertEqual(1, len(matches), "%s must define one real %s value" % (role_name, key))
                value = matches[0].group(1)
                self.assertTrue(value.strip(), "%s %s must not be blank" % (role_name, key))
                if expected is not None:
                    self.assertEqual(expected, value, role_name)
                remainder = pattern.sub("", remainder)
            instructions = re.compile(r"(?ms)^developer_instructions\s*=\s*\"\"\"\n(.*?)\n\"\"\"\s*$")
            matches = list(instructions.finditer(profile))
            self.assertEqual(1, len(matches), "%s needs one triple-quoted role mandate" % role_name)
            self.assertTrue(matches[0].group(1).strip(), "%s role mandate must not be blank" % role_name)
            remainder = instructions.sub("", remainder)
            self.assertEqual([], non_comment_tokens(remainder), "%s has unsupported profile syntax" % role_name)
            self.assertNotIn("~/.codex/cairnkit/roles/", profile)

    def test_project_config_uses_the_canonical_feature_and_agent_sections(self):
        config = (REPOSITORY / ".codex" / "config.toml").read_text(encoding="utf-8")
        self.assertEqual(
            ["[features]", "multi_agent = true", "[agents]", "enabled = true"],
            non_comment_tokens(config),
        )

    def test_versions_align_across_engine_and_plugin_metadata(self):
        cargo_toml = (REPOSITORY / "Cargo.toml").read_text(encoding="utf-8")
        cargo_version = quoted_toml_value(cargo_toml, "version")
        claude_manifest = json.loads((REPOSITORY / ".claude-plugin" / "plugin.json").read_text(encoding="utf-8"))
        codex_manifest_path = PLUGIN_ROOT / ".codex-plugin" / "plugin.json"
        self.assertTrue(codex_manifest_path.is_file(), "Codex metadata must exist before versions can align")
        if not codex_manifest_path.is_file():
            return
        codex_manifest = json.loads(codex_manifest_path.read_text(encoding="utf-8"))

        self.assertEqual(cargo_version, claude_manifest.get("version"))
        self.assertEqual(cargo_version, codex_manifest.get("version"))

    def test_legacy_marketplace_retains_a_compatible_plugin_identity(self):
        marketplace = json.loads((REPOSITORY / ".claude-plugin" / "marketplace.json").read_text(encoding="utf-8"))
        self.assertEqual("cairnkit", marketplace.get("name"))
        plugins = marketplace.get("plugins")
        self.assertIsInstance(plugins, list)
        self.assertEqual(1, len(plugins))
        plugin = plugins[0]
        self.assertEqual("cairnkit", plugin.get("name"))
        self.assertEqual("./", plugin.get("source"))
        self.assertTrue(plugin.get("description", "").strip())

    def test_user_docs_use_the_qualified_installed_skill_name(self):
        for relative_path in ("README.md", "SETUP.md", "USAGE.md", "docs/ADAPTERS.md"):
            content = (REPOSITORY / relative_path).read_text(encoding="utf-8")
            self.assertIn("$cairnkit:cairnkit", content, relative_path)
            self.assertNotRegex(content, r"\$cairnkit(?!:)", relative_path)

    def test_compatibility_installer_uses_plugin_cli_without_global_projection(self):
        installer = REPOSITORY / "scripts" / "sync-to-codex.sh"
        source = installer.read_text(encoding="utf-8")
        syntax = subprocess.run(["bash", "-n", str(installer)], capture_output=True, text=True)
        self.assertEqual(0, syntax.returncode, syntax.stderr)
        self.assertNotRegex(source, r"\beval\b")
        self.assertNotRegex(
            source,
            r"\$?\{?CODEX_HOME\}?/(?:AGENTS\.md|agents(?:/|\")|prompts(?:/|\")|config\.toml)",
        )

    def test_compatibility_installer_dry_run_is_inert_and_apply_uses_plugin_cli(self):
        installer = REPOSITORY / "scripts" / "sync-to-codex.sh"
        with tempfile.TemporaryDirectory() as temporary_directory:
            temporary_root = Path(temporary_directory)
            fake_bin = temporary_root / "bin"
            fake_bin.mkdir()
            cairn = fake_bin / "cairn"
            cairn.write_text("#!/usr/bin/env bash\nexit 0\n", encoding="utf-8")
            cairn.chmod(cairn.stat().st_mode | stat.S_IXUSR)
            codex = fake_bin / "codex"
            codex.write_text(
                "#!/usr/bin/env python3\n"
                "import json\n"
                "import os\n"
                "import sys\n"
                "with open(os.environ['CODEX_CALL_LOG'], 'a', encoding='utf-8') as stream:\n"
                "    stream.write(json.dumps(sys.argv[1:]) + '\\n')\n",
                encoding="utf-8",
            )
            codex.chmod(codex.stat().st_mode | stat.S_IXUSR)
            codex_home = temporary_root / "codex-home"
            codex_home.mkdir()
            call_log = temporary_root / "codex-calls.jsonl"
            environment = os.environ.copy()
            environment.update({
                "CODEX_HOME": str(codex_home),
                "CODEX_CALL_LOG": str(call_log),
                "HOME": str(temporary_root / "home"),
                "PATH": str(fake_bin) + os.pathsep + environment.get("PATH", ""),
            })
            result = subprocess.run(
                ["bash", str(installer), "--dry-run"],
                cwd=str(REPOSITORY),
                env=environment,
                capture_output=True,
                text=True,
            )
            self.assertEqual(0, result.returncode, result.stderr)
            self.assertEqual([], list(codex_home.iterdir()), result.stdout)
            self.assertFalse(call_log.exists(), result.stdout)

            for _ in range(2):
                result = subprocess.run(
                    ["bash", str(installer)],
                    cwd=str(REPOSITORY),
                    env=environment,
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(0, result.returncode, result.stderr)
                self.assertIn("$cairnkit:cairnkit", result.stdout)

            self.assertTrue(call_log.is_file(), "apply mode must invoke the Codex plugin CLI")
            if not call_log.is_file():
                return
            calls = [json.loads(line) for line in call_log.read_text(encoding="utf-8").splitlines()]
            expected_calls = [
                ["plugin", "marketplace", "add", str(REPOSITORY)],
                ["plugin", "add", "cairnkit@cairnkit"],
            ]
            self.assertEqual(expected_calls * 2, calls)

    @unittest.skipUnless(shutil.which("codex"), "Codex CLI is not installed")
    def test_real_codex_install_discovers_only_the_two_intended_skills(self):
        installer = REPOSITORY / "scripts" / "sync-to-codex.sh"
        with tempfile.TemporaryDirectory() as temporary_directory:
            environment = os.environ.copy()
            codex_home = Path(temporary_directory) / "codex-home"
            codex_home.mkdir()
            environment["CODEX_HOME"] = str(codex_home)

            for _ in range(2):
                result = subprocess.run(
                    ["bash", str(installer)],
                    cwd=str(REPOSITORY),
                    env=environment,
                    capture_output=True,
                    text=True,
                )
                self.assertEqual(0, result.returncode, result.stderr)

            manifest = json.loads(
                (PLUGIN_ROOT / ".codex-plugin" / "plugin.json").read_text(encoding="utf-8")
            )
            installed_root = (
                Path(environment["CODEX_HOME"])
                / "plugins"
                / "cache"
                / "cairnkit"
                / "cairnkit"
                / manifest["version"]
            )
            self.assertEqual(
                {".codex-plugin", "resources", "skills"},
                {path.name for path in installed_root.iterdir()},
            )
            self.assertFalse(
                (installed_root / ".codex-plugin" / "migrated-command-skills").exists(),
                "legacy Claude commands must not become bypass skills",
            )

            prompt = subprocess.run(
                ["codex", "debug", "prompt-input", "Use cairnkit."],
                cwd=str(REPOSITORY),
                env=environment,
                capture_output=True,
                text=True,
            )
            self.assertEqual(0, prompt.returncode, prompt.stderr)
            self.assertIn("cairnkit:cairnkit:", prompt.stdout)
            self.assertIn("cairnkit:workflow-orchestrator:", prompt.stdout)
            self.assertNotIn("source-command-", prompt.stdout)


if __name__ == "__main__":
    unittest.main()
