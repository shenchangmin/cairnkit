# cairnkit Codex Plugin Design

## Goal

Turn cairnkit into an installable, skills-only Codex plugin while preserving the existing Claude
Code plugin and the harness-independent `cairn` engine. The Codex form must use native subagent
threads for role isolation without mutating global Codex instructions or configuration during
plugin installation.

## Chosen architecture

The repository root is a native marketplace, while `plugins/cairnkit/` is the isolated plugin
root. Its `.codex-plugin/plugin.json` packages exactly two skills plus synchronized command/role
resources. This boundary is required because installing the dual-harness repository root makes
Codex's Claude-compatibility discovery migrate `commands/` into bypass skills and cache unrelated
source/development files. The plugin contains no MCP server, UI, or lifecycle hooks: the
deterministic runtime remains the separately installed `cairn` binary, and the skills use Codex's
normal shell and subagent tools.

Two bundled skills form the Codex entry surface:

- `cairnkit` routes initialize, run/resume, status, import, knowledge, and evolution requests to
  the corresponding checked-in command contract.
- `workflow-orchestrator` owns the state-machine loop. On Codex it dispatches a fresh generic
  worker subagent, verifies inherited write access, and supplies the exact role mandate, stage,
  run id, request, and output contract. On
  Claude Code it may continue to dispatch the named plugin agent. Either path keeps role work out
  of the parent context and leaves state transitions to `cairn`.

Codex plugins do not distribute standalone custom-agent profiles as a plugin component. The
project-scoped `.codex/agents/*.toml` files therefore remain useful when developing cairnkit itself,
but installed plugin behavior must not depend on them. They will still be repaired to the current
schema so this repository has no startup warnings.

## Compatibility and migration

- Keep `.claude-plugin/`, `commands/`, `agents/`, and their current Claude Code behavior.
- Keep the legacy `.claude-plugin/marketplace.json` for Claude Code, and add the native
  `.agents/plugins/marketplace.json` whose source is `./plugins/cairnkit`. The native entry must
  win for Codex so the repository root is never the installed package.
- Replace `scripts/sync-to-codex.sh` with a compatibility installer that uses `codex plugin
  marketplace add` and `codex plugin add`. It must never use `eval` or copy content into global
  `AGENTS.md`, prompts, or agent directories.
- Retain the script name so existing documentation and users receive a safe upgrade path.

## Workflow and data flow

1. The user installs `cairn` and the cairnkit plugin.
2. A request explicitly or implicitly activates the `cairnkit` skill.
3. The router reads the relevant command contract and checks the `cairn` prerequisite.
4. Delivery requests activate `workflow-orchestrator`.
5. INIT runs the safe shared-checkout `sync-in` bridge before building the local index. The parent
   reads state from `cairn`, dispatches one fresh role subagent, verifies the expected
   artifact exists, and asks `cairn` to advance.
6. CLARIFY stages stop for user approval, then execute the separate gate-checked advance; an
   interrupted approved CLARIFY resumes that transition without asking again. Verify failures use
   the engine retry/block contract.
7. ARCHIVE extracts and writes back durable local knowledge, then `sync-out` contributes it to the
   configured shared checkout without an implicit Git commit or push, before DONE.

## Safety and error handling

- `cairn` remains the only writer of `.cairnkit/STATE.yaml`.
- Plugin installation is explicit and idempotent; dry-run performs no writes.
- Plugin skills do not edit global Codex configuration.
- Role prompts restrict writes to the declared artifact or implementation scope.
- Codex workers use no-history forks; import roles follow the same bundled-mandate boundary as
  delivery roles, and required outputs are checked before the parent advances import state.
- User request text is never interpolated into a shell command. Run IDs are engine-validated safe
  path components before STATE or artifact paths are written.
- Local `knowledge_root` values are normalized project-relative paths. Absolute/traversal paths,
  symlinks, and unsafe entry ID/domain components fail before KB writes; external shared knowledge
  remains an explicit `knowledge_repo.local` concern.
- Shared bridging rejects symlinks and common private-key/assigned-credential patterns, never overwrites divergent content,
  and does not commit or push. Pull failure or an inbound conflict stops INIT instead of silently
  using an ambiguous/stale project cache.
- New project contributions enter the shared checkout only at L3. Layer authority stays in that
  checkout; maturity requests are re-derived from the shared baseline and reference evidence
  explicitly attributed to the current project instead of trusting editable history; reference
  dates must be canonical valid `YYYY-MM-DD` values, while compatible independent layer and
  maturity changes merge.
- Cold-start collection/building and knowledge push exclude or block common credential patterns without
  printing values. Push audits the live-destination outgoing range and commit metadata, rejects
  alternate history views, resolves the target only from checkout-local Git config, clears
  inherited repository-binding Git variables, rejects URL rewrite rules that match the publication
  target, pins the audited OID under a remote-tip lease, disables hooks and tag following, and
  targets one explicit current-branch ref. Evolution proposals have no implicit external
  notification.
- Workflow and import state/artifact paths revalidate fixed directory chains and require regular,
  non-symlink files; state writes use platform-aware atomic replacement.
- Evolution apply mutates only a validated cairnkit source checkout after current-interaction
  approval; it never edits a consumer project/plugin cache or commits automatically.
- Missing `cairn`, corrupt state, gate refusal, and unavailable subagent support are surfaced with
  concrete recovery guidance; the workflow never fabricates state or silently falls back to a
  single blended persona.
- The logical `evolve` entrypoint continues to produce proposals only; applying one remains an
  explicit human action. Hosts render it as `/cairnkit:evolve` for Claude Code or a qualified
  `$cairnkit:cairnkit evolve ...` request for Codex.

## Verification contract

- The official plugin validator accepts `plugins/cairnkit/`, and its checked-in resources match
  their canonical source files byte-for-byte.
- All bundled skills pass skill validation and are discoverable after an isolated local install.
- The installed cache has only `.codex-plugin/`, `skills/`, and `resources/`, with no migrated
  command skills; the explicit entry identity is `$cairnkit:cairnkit`.
- All 11 project agent profiles contain `name`, `description`, and `developer_instructions`.
- Every role that must produce a file has a writable default sandbox.
- `.codex/config.toml` passes current Codex strict configuration loading.
- The compatibility installer is syntax-valid, dry-run safe, and idempotent in an isolated
  `CODEX_HOME`.
- CI runs the Codex plugin contract tests in addition to Rust format, lint, and tests.
- Engine changes are limited to focused state/artifact containment, transactional knowledge I/O,
  shared-layer/lifecycle authority, L3 admission, and explicit outgoing-publication validation.
  Claude Code packaging keeps its behavior while shared contracts and documentation describe both
  invocation surfaces.

## Non-goals

- Embedding or downloading the `cairn` binary inside the plugin.
- Adding an MCP server, custom UI, authentication, or hooks.
- Publishing to the universal public plugin directory.
- Committing, pushing, or installing the plugin into the user's real Codex profile as part of this
  repository change.
