# CLAUDE.md

Guidance for AI coding agents and humans working in the **cairnkit** repository. This is the
repository operating contract for the Claude Code harness; [AGENTS.md](AGENTS.md) is the equivalent
Codex-facing entry. Both describe the same engine and shared role content.

> cairnkit is a knowledge-precipitation delivery harness for Claude Code and Codex.
> **The workflow is the pipe; knowledge is the moat.**

## First principle

The durable product is the knowledge loop: inject reviewed knowledge before work, record its use,
extract transferable learning after work, and move it across projects only through explicit review
and publication boundaries. The staged delivery workflow exists to make that loop reliable.

When workflow convenience conflicts with knowledge quality or admission safety, knowledge quality
wins. Do not turn cairnkit into a prompt-only workflow whose state or gates live in model context.

## Architecture and sources of truth

```
Claude Code commands/agents ─┐
                             ├─ shared commands/ + agents/ + skills/
Codex native skills plugin ──┘                    │
                                                  ▼
                                  cairn Rust engine (deterministic)
                                                  │
                                                  ▼
                             STATE.yaml + workflow/knowledge files
```

- `cairn` is the only writer of `.cairnkit/STATE.yaml`; never edit it by hand.
- Stage gates, path validation, lifecycle rules, shared-KB admission, and Git publication checks
  belong in Rust. Analysis, design, and role mandates belong in Markdown.
- Files are the inter-role protocol. Each role worker reads files and the engine state, writes only
  its declared artifact, and never relies on another role's conversation history.
- Claude Code and Codex are adapters, not separate products. Changes to shared roles or commands
  must remain behaviorally identical in both forms.
- `/cairnkit:evolve` records proposals only. Applying a proposal still requires human review and
  never implies a commit, push, notification, or deployment.

## Harness entrypoints

Claude Code users invoke namespaced commands:

```
/cairnkit:team-init
/cairnkit:flow-run <request>
/cairnkit:flow-status
/cairnkit:flow-import
/cairnkit:knowledge
/cairnkit:evolve
/cairnkit:evolve-apply
```

Codex users install the native marketplace package, start a new session, and invoke:

```
$cairnkit:cairnkit initialize this project
$cairnkit:cairnkit run <request>
$cairnkit:cairnkit show the current workflow status
```

The installed Codex package is skills-only. It dispatches fresh generic workers with bundled role
mandates and inherits the parent sandbox. Project `.codex/agents/` files are development profiles,
not an installed runtime dependency.

## Repository structure

```
cairnkit/
├── .claude-plugin/          # Claude Code marketplace/package metadata
├── .agents/plugins/         # native Codex marketplace
├── plugins/cairnkit/        # isolated Codex package: manifest, two skills, read-only resources
├── commands/                # shared command contracts
├── agents/                  # shared role mandates
├── skills/
│   ├── cairnkit/            # native Codex router skill
│   └── workflow-orchestrator/
├── .codex/                  # optional development config/profiles for this checkout
├── src/                     # deterministic Rust engine
├── tests/cli.rs             # real-binary integration tests
└── tests/test_codex_plugin.py
```

When changing `commands/`, `agents/`, or either source skill, update the corresponding real files
under `plugins/cairnkit/` and verify byte-for-byte parity. Do not use symlinks in the published
package and do not create a repository-root Codex manifest, which would package unrelated source
and Claude compatibility files.

## Engine invariants

- Exit codes are stable: `0` success, `2` usage/safety failure, `3` gate refusal, `4` corrupt state.
- `state advance` is the gate authority. Early shell checks are user feedback, not substitutes.
- Workflow/import artifacts must be non-empty regular files under non-symlink project directory
  chains. `kb extract` and `kb touch` enforce the same source boundary before reading.
- New runs reserve a unique run directory and archive prior state without overwriting any existing
  path. Invalid or persisted unsafe run IDs fail before path construction.
- Knowledge writes use atomic replacement and command-level rollback where multiple files form one
  operation. A failure must not leave a partially updated knowledge set.
- New shared contributions enter as draft L3. Shared layer authority cannot be overridden by a
  project. Maturity requests are re-derived by the engine from the shared baseline and reference
  evidence explicitly attributed to the current project; project-authored `by: system` history is
  not authority, and lifecycle dates must be canonical valid `YYYY-MM-DD` values.
- Explicit `kbrepo push` is the only remote publication path. It refuses unresolved, shallow,
  grafted, or replace-ref history; scans dirty files and every complete outgoing Git tree; pins the
  audited local OID; binds the live remote tip with a lease; resolves the target only from
  checkout-local Git config; clears inherited repository-binding Git variables; rejects URL rewrite
  rules that match the target; refuses remote/legacy-alias reinterpretation; and targets one resolved push URL and
  one branch ref without hooks or automatic tags.
- `kbrepo pull` and workflow `sync-in` resolve the tracked branch, upstream, and fetch URL only
  from checkout-local Git config. Local paths become literal absolute operands; matching URL
  rewrites and remote/legacy-alias reinterpretation are rejected; successful output is path-free.
- Knowledge storage components are portable ASCII. Atomic transactions and full Git-tree audits
  reject case-aliased path prefixes. Secret guards scan paths plus raw content, decoded JSON/YAML
  values, and JSON/YAML string escapes,
  including unknown fields, before printing candidate-derived fields or publishing.
- Never print, hardcode, precipitate, or publish credentials. Secret scanning is a conservative
  guardrail, not proof that arbitrary content is safe.

## Development workflow

For non-trivial changes, discover current behavior, write a focused failing regression, implement
the smallest coherent fix, run narrow checks, then run the full relevant suite and review the
complete diff. Work autonomously once the requested outcome is clear; pause only for a material
product choice or an irreversible/external action.

Required local checks for adapter or engine changes:

```bash
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
python3 -m unittest tests.test_codex_plugin -v
bash -n scripts/sync-to-codex.sh
git diff --check
```

Also run the official plugin validator and both skill validators when packaging changes. Never
commit, push, publish, install into a real user profile, or touch a real shared knowledge remote
unless the user explicitly requests that external action.

## Open-source discipline

This repository is the public engine; a team's populated knowledge repository is private and never
belongs here. Examples use neutral placeholders. Do not add real business knowledge, project
identifiers, credentials, cookies, local history, or private documents. Keep private research and
development material out of tracked files.
