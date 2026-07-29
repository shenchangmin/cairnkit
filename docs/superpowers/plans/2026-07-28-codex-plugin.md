# cairnkit Codex Plugin Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Make the repository an installable skills-only Codex plugin and fix every currently
reproduced Codex adapter failure.

**Architecture:** The repository root exposes a native marketplace whose source is the isolated
`plugins/cairnkit/` package. A broad `cairnkit` skill routes entry requests, while
`workflow-orchestrator` drives `cairn` and delegates each role to a fresh native subagent.
Project-local custom agents remain optional development profiles, not a plugin runtime dependency.

**Tech Stack:** Codex plugin manifest JSON, Agent Skills Markdown, Bash, Python 3.9+ `unittest`,
Rust `cairn` CLI.

## Global Constraints

- Preserve the Claude Code plugin and shared `commands/` plus `agents/` source content.
- Do not add MCP, UI, hooks, runtime dependencies, secrets, commits, pushes, or real-profile plugin
  installation.
- Do not write global Codex `AGENTS.md`, prompts, agents, or `config.toml`.
- Keep `cairn` as the only writer of `.cairnkit/STATE.yaml`.

---

### Task 1: Codex plugin contract tests

**Files:**
- Create: `tests/test_codex_plugin.py`
- Modify: `.github/workflows/ci.yml`

**Interfaces:**
- Consumes: repository files and Python 3.9+ standard library.
- Produces: `python3 -m unittest tests.test_codex_plugin -v`, a dependency-free adapter gate.

- [x] Add tests that require the native marketplace, isolated package manifest, bundled `cairnkit` and
  `workflow-orchestrator` skills, valid agent metadata, writable artifact-producing profiles,
  canonical Codex config, safe installer behavior, and aligned package identities/versions.
- [x] Run the suite and confirm it fails for the missing manifest/skill and malformed agents.
- [x] Add the unittest command to CI without changing the existing Rust checks.

### Task 2: Plugin manifest and entry skill

**Files:**
- Create: `.agents/plugins/marketplace.json`
- Create: `plugins/cairnkit/.codex-plugin/plugin.json`
- Create: `plugins/cairnkit/{skills,resources}/`
- Create: `skills/cairnkit/SKILL.md`

**Interfaces:**
- Consumes: synchronized `commands/*.md`, `agents/*.md`, `skills/workflow-orchestrator/SKILL.md`,
  and the external `cairn` CLI.
- Produces: plugin identity `cairnkit` and skill identity `cairnkit`.

- [x] Generate a canonical temporary scaffold with the bundled plugin-creator script.
- [x] Add a native marketplace selecting the isolated package, then add a repository-specific
  manifest with version `0.1.0`, skills path, publisher metadata,
  developer-tools presentation fields, and no MCP/apps/hooks declarations.
- [x] Add the router skill with a trigger-only description and an exact entrypoint-to-command map.
- [x] Validate the plugin and run the contract suite until the manifest/router assertions pass.

### Task 3: Cross-harness role orchestration

**Files:**
- Modify: `skills/workflow-orchestrator/SKILL.md`
- Modify: `commands/flow-run.md`

**Interfaces:**
- Consumes: `cairn state show/resume/advance`, `agents/<role>.md`, request text, and run state.
- Produces: one fresh subagent dispatch per role stage and the declared artifact before advancing.

- [x] Preserve the existing stage map and gate semantics while replacing Claude-only Task wording
  with a cross-harness dispatch contract.
- [x] Require named plugin roles when the host exposes them; otherwise require a fresh generic
  Codex worker with the full role mandate and explicit stage context, and verify inherited write
  access without claiming elevation.
- [x] Forbid silent single-agent persona fallback and verify the expected artifact before advance.
- [x] Run skill validation and plugin contract tests.
- [x] Apply the same fresh-worker, no-history, mandate, write-scope, and artifact-gate contract to
  the three cold-start import roles.

### Task 4: Repair project-scoped Codex profiles and config

**Files:**
- Modify: `.codex/agents/*.toml`
- Modify: `.codex/config.toml`
- Modify: `.codex/AGENTS.md`
- Modify: `AGENTS.md`

**Interfaces:**
- Consumes: current Codex custom-agent and config schemas.
- Produces: zero malformed-role warnings and strict-config acceptance in this repository.

- [x] Add matching `name` and concise `description` to all 11 profiles.
- [x] Give every artifact-producing role a `workspace-write` default and retain focused role
  instructions.
- [x] Replace invalid top-level/custom config fields with `[features].multi_agent` and
  `[agents].enabled` only.
- [x] Remove root instructions that make installed plugin behavior depend on globally copied
  profiles; document the bundled worker fallback and the `tooling` route.
- [x] Run contract tests, `codex doctor`, and strict config loading.

### Task 5: Safe plugin installation compatibility path

**Files:**
- Modify: `scripts/sync-to-codex.sh`
- Modify: `.claude-plugin/marketplace.json`

**Interfaces:**
- Consumes: a local repository path and `codex plugin marketplace/add` CLI commands.
- Produces: dry-run output or an installed `cairnkit@cairnkit` plugin without direct global-file edits.

- [x] Replace `eval` and copy-based projection with argument-safe Codex plugin CLI calls.
- [x] Preserve `--dry-run`, add prerequisite errors, and make repeated installation safe.
- [x] Align marketplace identity/metadata with the Codex manifest while retaining Claude fields;
  local marketplace entries intentionally have no independent package version.
- [x] Exercise dry-run and isolated `CODEX_HOME` install twice; inspect plugin list and cached skills.

### Task 6: Documentation and final verification

**Files:**
- Modify: `README.md`
- Modify: `SETUP.md`
- Modify: `USAGE.md`
- Modify: `docs/ADAPTERS.md`
- Modify: `CHANGELOG.md`

**Interfaces:**
- Consumes: the final install and invocation behavior.
- Produces: separate, accurate Claude Code and Codex instructions.

- [x] Document `codex plugin marketplace add`, `codex plugin add`, new-session pickup, `$cairnkit:cairnkit`
  invocation, binary prerequisite, and the optional project profiles.
- [x] Remove claims that Codex depends on copied prompts/global instructions or enforces a separate
  sandbox per installed role.
- [x] Run plugin validator, skill validation, contract tests, shell syntax/dry-run, Codex strict
  config/doctor, isolated install/discovery, repository diff review, and available Rust checks.
- [x] Request independent correctness and security review, address valid findings, and rerun the
  affected checks.
- [x] Reject request interpolation, path-traversing run IDs, secret precipitation, implicit
  evolution notifications, consumer-project evolution apply, out-of-project/symlinked knowledge
  roots, unsafe entry-derived paths, CLARIFY approval dead-loops, and the disconnected shared-KB
  lifecycle; add focused regressions for pull/hydrate/contribute/conflict/secret behavior.
