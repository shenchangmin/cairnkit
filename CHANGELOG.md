# Changelog

All notable changes to cairnkit are documented here. The format is based on
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this project adheres to
[Semantic Versioning](https://semver.org/).

## [Unreleased]

### Added
- **Native Codex plugin** — cairnkit now installs through `codex plugin marketplace add
  /absolute/path/to/cairnkit` and `codex plugin add cairnkit@cairnkit`; a new Codex session
  discovers `$cairnkit:cairnkit` for initialization, workflow runs, and status. A native repo
  marketplace installs an isolated package rather than the repository root, so legacy Claude
  commands, project profiles, source, and local artifacts cannot become runtime components. The
  compatibility script invokes those same commands. Installed Codex roles are fresh generic
  workers supplied with canonical bundled mandates; they inherit the parent sandbox and stop when
  a stage cannot write. Optional `.codex/agents/` profiles are development-only.
- **`cairn state new --run-id <id>`** — start a fresh run without the manual STATE-file shuffle:
  it archives the existing `.cairnkit/STATE.yaml` to a timestamped sibling (never destroying the
  only copy), then initializes the new run. Refuses an in-progress run without `--force`.
- **`tooling` path mode** — `cairn state set-path-mode tooling` runs `lite` minus `E2E_VERIFY`, for
  test-only / library / tooling deliverables that have no runnable app surface to E2E. `full`,
  `lite`, and `single` are unchanged.
- **Unit tests for the knowledge modules** — `query`, `index`, `extract_gate`, `lint`, `refs`, and
  `schema` (the moat's core, previously without `#[cfg(test)]` coverage) each gain focused
  in-module unit tests (~19): the two never-silent budget signals asserted separately (`dropped`
  for follow-on entries cut for budget, `over_budget` for an oversized top entry), every
  extract-gate rejection reason, and every schema cross-field rule (tech-without-domain,
  biz-with-domain, enums). Each verified to have teeth via mutation.
- **`scripts/demo-knowledge-loop.sh`** — a runnable, watchable showcase that closes the knowledge
  loop against the real binary (seed in run 1 → `build-index` → run 2's query returns it), exiting
  non-zero if the loop fails to close. Resolves the in-checkout `target/` binary before PATH (and
  builds if absent), so it works on a fresh clone.
- **Knowledge-loop end-to-end proof tests** — `tests/cli.rs` now drives the real `cairn` binary
  through the full moat loop offline (seed → `build-index` → query → `extract` via the gate →
  re-index → a second query that returns the just-extracted entry), proving knowledge *compounds*
  across runs — the project's central claim, previously unverified by any automated test. Adds
  focused guards for the two never-silent budget signals (`dropped` for truncated follow-on
  entries, `over_budget` for an oversized top entry) and for extract-gate rejection-with-reasons.
- **Codex harness adapter groundwork** — cairnkit added Codex-oriented development materials
  alongside Claude Code.
  Reorganized as **one shared engine (`cairn`) + shared role/command content + per-harness
  adapters** (the everything-claude-code pattern): the same `agents/*.md` role files and the
  `cairn` engine drive both harnesses. Claude Code uses Task sub-agents; the current native Codex
  plugin uses fresh generic workers with bundled mandates and parent-sandbox inheritance. Adds
  development `.codex/` profiles, `scripts/sync-to-codex.sh`, and `docs/ADAPTERS.md`.

### Fixed
- **Knowledge writes are atomic across a command** — entry/catalog replacement uses same-directory
  temporary files, while extraction, index generation, shared sync, conflict staging, and layer
  promotion roll back earlier file changes if a later write fails. Candidate IDs/domains are
  checked across the existing store and within each extraction batch using portable path keys.
- **Archive now closes the intake loop deterministically** — ARCHIVE must write a valid
  `knowledge-candidates.json` list before DONE, extraction failures are nonzero, all new entries
  start at L3, and other projects hydrate them only after explicit L3→L1/L2 review promotion.
- **Explicit knowledge publication is constrained** — `kbrepo push` disables Git hooks, validates
  and scans every dirty allowed file plus every full tree, version, and metadata record in the outgoing commit
  range from the live tip of exactly one push URL resolved only from checkout-local Git config,
  clears inherited repository-binding Git variables, rejects URL rewrite rules that match that
  target, stages only exact knowledge paths,
  rejects unrelated files, unresolved/shallow/grafted/replaced history, and credential-shaped
  commit identities/messages, disables automatic tag following, pins the audited local object ID,
  and updates one explicit current-branch ref under a remote-tip lease. It reports a nonzero remote
  failure after a local commit and can audit/retry that commit from a clean worktree.
- **Shared Git intake is checkout-local** — `kbrepo pull` and `sync-in` resolve the current branch,
  upstream, and raw fetch URL only from checkout-local Git config and reject URL rewrites matching
  that fetch target. Local paths become literal absolute operands, remote/legacy-alias
  reinterpretation is refused, and successful pull output is path-free, so inherited/global Git
  configuration cannot redirect hydration or leak a sensitive filename.
- **Knowledge writes are portable and decoded-secret aware** — multi-file transactions reject
  case-aliased path prefixes; ID/domain/shared-path components use a portable ASCII policy; and
  extraction/sync/publication scan sensitive paths plus decoded JSON and generic YAML values,
  including unknown fields, before any candidate-derived diagnostic or remote update.
- **Shared knowledge authority is enforced** — new project contributions must enter at L3;
  project-side edits cannot promote the shared layer. New evidence attribution is sanitized and
  maturity requests are re-derived from the shared baseline plus reference evidence explicitly
  attributed to the current project rather than trusting editable `by: system` events; reference
  dates must be canonical valid `YYYY-MM-DD` values; duplicate authoritative lifecycle events
  retain their order and multiplicity, while independent valid layer and maturity changes still
  merge.
- **Workflow/import artifact gates reject filesystem indirection** — fixed project directory
  chains are revalidated and required artifacts/state must be non-empty regular non-symlink files;
  `kb extract`/`kb touch` enforce the same source boundary, and import-state writes use atomic
  replacement rather than following a pre-planted target. STATE archival is atomic no-clobber.
- **Codex adapter security boundaries** — installed packages no longer expose migrated Claude
  command skills; `flow-import` now uses fresh no-history workers with bundled mandates and
  artifact gates; plugin routing never shell-interpolates the user request; cold-start import and
  knowledge sync blocks common credential patterns; evolution proposals no longer send an implicit external
  notification; and applying an evolution is limited to a validated cairnkit source checkout with
  no automatic commit.
- **Run IDs are path-safe at the engine boundary** — `state init`, `state new`, and persisted STATE
  loading accept only a 1–128 character ASCII path component. Traversal, separators, control or
  Unicode input is rejected before any artifact path or STATE archive target is constructed; an
  invalid persisted ID is surfaced as corrupt state with a safe-new-run recovery path.
- **Knowledge writes stay inside the project** — `knowledge_root` now accepts only a normalized
  project-relative path, rejects absolute/traversal paths and symlink chains before mutation, and
  rechecks the knowledge tree at every local KB write entrypoint. Entry IDs/domains can no longer
  steer generated files outside the KB. External shared knowledge remains explicit through
  `knowledge_repo.local`.
- **CLARIFY approval resumes correctly** — after `state approve-clarify`, the orchestrator now
  performs the required gate-checked `state advance`; a crash-resumed CLARIFY whose approval is
  already recorded advances once instead of requesting the same approval forever.
- **Configured shared knowledge now closes the workflow loop** — `kbrepo sync-in` pulls the
  checkout-local tracked branch (when configured) and hydrates project-local knowledge at INIT;
  `kbrepo sync-out` contributes at
  ARCHIVE. Compatible evidence/maturity updates merge, divergent content is staged without
  overwrite, and both directions block common private-key and assigned-credential patterns. The bridge works local-only and never
  commits or pushes automatically; remote publication remains explicit.
- **`cairn kb touch` now reads the YAML/markdown `knowledgeReferences` blocks that role agents
  actually emit** — previously it only parsed a JSON form, so reference writeback silently missed
  real references. The extractor is block-scoped and structural (collects from `id:` lines and
  `TK-`/`BK-` bullets within the block; deliberately ignores `created:`/`wroteBack:`/prose to avoid
  over-matching), and the legacy JSON form still works.
- **`scripts/demo-run.sh` resolves the in-checkout `target/{release,debug}` binary before PATH**
  (and builds it if absent), so the demo works on a fresh clone instead of silently using a stale
  or missing PATH `cairn`. Mirrors the fix already in `scripts/demo-knowledge-loop.sh`.

### Changed
- **IntentGate classification moved to the model layer.** The Rust keyword heuristic mis-routed
  non-English / governance requests; classification is now the orchestrator's (model's) job, with
  the heuristic demoted to a safe fallback that defaults to `full` when unsure.
- **`main` is PR-protected** — all changes land via pull request, maintainers included.
- **Release CI**: the x86_64 macOS binary is built on an Apple Silicon runner (the macos-13
  Intel runner is being retired and was hanging).

## [0.1.0] — 2026-06-27

First public release. The deterministic core is a single `cairn` binary (Rust, no language-runtime
dependencies; system Git is used by shared-repository operations) packaged with a Claude Code plugin.

### Added

- **Orchestration** — 16-stage file-as-state-machine (`INIT → … → DONE`) with IntentGate
  routing (full / lite / single), CLARIFY async pauses, verify-stage retry + block, and
  automatic crash-resume (state lives entirely in `.cairnkit/STATE.yaml`).
- **Role agents (11)** — product, tech, architect-be/-fe, dev, verify, visual, archiver, plus
  the 3 cold-start import agents, and the `workflow-orchestrator` skill that drives them.
- **Knowledge model & store** — Markdown + YAML-frontmatter entries; tech/biz classification,
  five types, three maturities, and a knowledge-class axis; schema validation.
- **3-level progressive index + budget query** — panorama → category catalog → full entry,
  with a hard line budget whose truncation is never silent (`over_budget` flag + reported `dropped`).
- **Knowledge lifecycle** — usage-driven maturity promotion, event-triggered decay, Lint
  (orphans / duplicates / contradictions / stale), and the reference-tracking closed loop.
- **Cross-project Git knowledge repo** — pull/push with graceful no-remote degradation,
  L3 → L1/L2 promotion, hybrid contribution classification, conflict staging, append-only log,
  and zero-DB stats — with L3-only, no-overwrite, and path-traversal safety guards.
- **Cold-start import** (`/cairnkit:flow-import`) — resumable 3-step pipeline.
- **Notifications** — pluggable webhook (Feishu first), degrading to a local file when unset.
- **Self-evolution** (`/cairnkit:evolve`) — improvement proposals with a *structural* never-auto-apply
  guarantee (the engine has no code path that writes to `agents/` or `rules/`).
- **`cairn` CLI** — config/state/gate/intent/kb/lifecycle/lint/kbrepo/knowledge/notify/import/
  evolve, with a stable exit-code contract (`0` ok · `2` usage · `3` gate refusal · `4` corrupt state).
- **Distribution** — Claude Code plugin (commands, agents, skill, marketplace) and
  `cargo install` of the single binary.

### Notes

- The engine repository contains **no knowledge** — entries live in a separate private
  knowledge repo and inside host projects (public engine / private moat).
- Originally prototyped in Python, then rewritten in Rust to ship a single dependency-free
  binary (no Python / Node / interpreter required).

[0.1.0]: https://github.com/shenchangmin/cairnkit/releases/tag/v0.1.0
