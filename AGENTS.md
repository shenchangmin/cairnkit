# cairnkit — Agent instructions (Codex / AGENTS.md harness)

cairnkit is a knowledge-precipitation delivery harness. **The workflow is the pipe; knowledge
is the moat.** This file is the entry point for harnesses that read `AGENTS.md` (OpenAI Codex
CLI and compatibles). The Claude Code form of the same harness lives in `.claude-plugin/` +
`commands/` + `skills/`; both forms drive the **same `cairn` engine** and the **same role
content in `agents/`** — see [docs/ADAPTERS.md](docs/ADAPTERS.md).

## The engine: `cairn`

The deterministic core is a single self-contained binary, `cairn` (Rust; no language-runtime
dependency). System Git is invoked only by optional shared-repository operations. The binary owns
the state machine, admission gates, and knowledge layer. You never hold workflow state in your
head — **`cairn` is the only writer of state** (`.cairnkit/STATE.yaml`). All commands run from the
host project root:

```bash
cairn --root . config show                       # is the project initialised? (has_run flag)
cairn --root . state init --run-id <id>          # start a run
cairn --root . state new --run-id <id>           # archive DONE and start the next run
cairn --root . state show | resume               # current state / {stage, paused}
cairn --root . state advance                      # -> next stage (gate-checked)
cairn --root . state set-path-mode <full|lite|single|tooling>
cairn --root . state approve-clarify | unblock
cairn --root . state fail --stage <BUILD_VERIFY|E2E_VERIFY>
cairn --root . kb build-index | query --stage <S> --budget 300 | extract --from <dir> | touch --from <dir>
cairn --root . lifecycle promote | decay   ·   lint [--fix]   ·   knowledge stats
cairn --root . kbrepo sync-in | sync-out | pull | push --message <m> | promote --id <id> --to <L1|L2> | init
```

Exit codes: `0` ok · `2` usage · `3` gate refused · `4` STATE corrupt. **Never** edit
`.cairnkit/STATE.yaml` by hand.

## How role dispatch works here

The installed cairnkit plugin is skills-only: its bundled `cairnkit` and
`workflow-orchestrator` skills drive the same `cairn` engine. Source role content is canonical in
`agents/` and is mirrored into the isolated native package under `plugins/cairnkit/resources/`.
It does not require, install, copy, or select custom Codex profiles.

At each role stage, dispatch a named role only when the host explicitly exposes it as a named
cairnkit-bundled capability. Otherwise dispatch a fresh generic `worker` with the full bundled
`agents/<role>.md` mandate and the stage context, then verify its inherited write access. Never
select a same-named project or global profile, and never substitute the parent as that role. The
worker inherits the parent sandbox; if it lacks permission to write the required artifact, stop
and report the blocker.

`.codex/agents/*.toml` are optional project-local development profiles for developing cairnkit
itself. They are not plugin components and not an installed-plugin runtime dependency.

| stage | role agent to dispatch | writes |
|---|---|---|
| ANALYSE_PRODUCT | `product` | docs/workflows/<run-id>/01-product.md |
| ANALYSE_TECH | `tech` | 02-tech.md |
| ARCHITECT_BACKEND | `architect-be` | 03-arch.md |
| ARCHITECT_FRONTEND | `architect-fe` | 04-arch-fe.md |
| IMPLEMENT | `dev` | 05-implement.md |
| BUILD_VERIFY / E2E_VERIFY / TEST | `verify` | 06-build.md / 08-e2e.md / 09-test.md |
| VISUAL_REVIEW | `visual` | 07-visual.md |
| ARCHIVE | `archiver` | knowledge-candidates.json + 10-archive.md |
| INIT, INTENT_GATE, CLARIFY_*, DONE | — (parent handles directly) | — |

(The cold-start import roles are `agents/doc-collector.md`, `codebase-profiler.md`, `knowledge-builder.md`.)

## The delivery loop (logical `flow-run` contract)

Claude Code renders this as `/cairnkit:flow-run <request>`; installed Codex renders it as
`$cairnkit:cairnkit run <request>`.

1. **Verify init.** `cairn --root . config show`. Exit 2 → no `cairnkit.yaml`; tell the user to
   run team-init first (see `commands/team-init.md`). Else read `has_run`.
2. **Start or resume.** If `has_run` is true, inspect `state show`; never decide from the flag
   alone. If there is no run, derive `run-id` = `<YYYY-MM-DD>-<slug>`, constrained to 1–128 ASCII
   letters/digits/`_`/`-` with an alphanumeric first character, and run `state init`. If the prior
   stage is `DONE`, derive a unique ID (add `-2`, `-3`, ... on an artifact-directory collision) and
   run `state new --run-id <run-id>`. Resume a non-DONE run only for its original intent. If the
   invocation contains a distinct new task, stop and ask whether to resume or explicitly abandon
   the active run; use `state new --force` only after that explicit choice, and never substitute
   the new request into the active run.
3. **INIT** → `cairn --root . kbrepo sync-in`, `kb build-index`, then `state advance`.
4. **INTENT_GATE** → classify the request yourself and `state set-path-mode <full|lite|single|tooling>`:
   - `single` — single-point / config / governance / docs (no analysis or design).
   - `lite` — backend feature, no UI.
   - `full` — feature with frontend/UI. *When unsure, route higher (full is safer). Language-independent.*
   - `tooling` — toolchain, harness, or delivery-tool work; route it with
     `cairn --root . state set-path-mode tooling`.
   Then `state advance`. Classify in the model; never interpolate untrusted request text into a
   shell command.
5. **A role stage** → dispatch by the bundled-role/fresh-worker rule above, with the complete
   current-repository `agents/<role>.md` mandate, original request, stage, run ID, and current path
   mode. The worker writes its declared artifact; verify it is a regular, non-symlink, non-empty
   file, then `state advance` lets the engine revalidate the full run-directory chain. Follow that
   mandate's exact knowledge contract; do not
   invent a universal query budget. ARCHIVE first writes a candidate JSON list, then runs `kb
   extract`, `kb touch`, `kb build-index`, and `kbrepo sync-out`, and has no pre-dispatch KB query
   requirement. `sync-out` updates only the
   configured local shared checkout; new entries must be L3, the shared checkout remains layer
   authority, maturity is re-derived from reference evidence explicitly attributed to the current
   project, and it never commits or pushes automatically. Explicit `kbrepo push` audits dirty files
   plus every full tree in the live-remote outgoing range, pins the audited OID, resolves the target only from
   checkout-local Git config, clears inherited repository-binding Git variables, rejects URL
   rewrite rules that match the target, and publishes one branch to one resolved push URL under a
   tip lease.
   `sync-in` resolves its tracked branch, upstream, and fetch URL only from checkout-local Git
   config. Local paths become literal absolute operands; matching URL rewrites and remote/alias
   reinterpretation are rejected; successful output is path-free. Knowledge storage components use
   portable ASCII names, transactions and Git-tree audits reject case aliases, and secret guards
   scan paths plus raw content, decoded JSON/YAML values, and JSON/YAML string escapes without
   echoing matches.
   - On BUILD_VERIFY or E2E_VERIFY failure, run `cairn --root . state fail --stage <stage>` and
     redo the fix; after the cap the run blocks → tell the user. On TEST failure, stop and do not
     run `state fail --stage TEST`.
6. **CLARIFY stages** pause the run (`state advance` into one sets `pending_clarify`). **Stop and
   present the artifact for the user's approval; never force a stage.** On approval,
   run `state approve-clarify` and then one gate-checked `state advance`. If a resumed CLARIFY has
   no pending approval, that approval was already recorded; advance once instead of asking again.
7. Repeat until `stage` is `DONE`. **ARCHIVE** runs `agents/archiver.md` to precipitate knowledge.

Other entry points mirror the `commands/` files: `team-init`, `flow-status`, `flow-import`,
`knowledge`, `evolve`, `evolve:apply`.

## Hard rules

- Files are the only source of truth; `cairn` is the only writer of state.
- One step at a time — the gate enforces it. Exit 3 from `advance` = the current stage's artifact
  is missing/empty/not a regular file, its directory chain is unsafe, or a CLARIFY is unapproved;
  fix the cause, never force the stage.
- Exit 4 (corrupt STATE) → surface the repair guidance; do not improvise a new STATE file.
- The logical `evolve` entrypoint never auto-applies: improvements are recorded as proposals for
  human approval. Render it as `/cairnkit:evolve` for Claude Code or a qualified
  `$cairnkit:cairnkit evolve ...` request for Codex.
