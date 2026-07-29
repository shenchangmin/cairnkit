# cairnkit

> A knowledge-precipitation harness for Claude Code and Codex.
> **The workflow is the pipe; knowledge is the moat.**

A *cairn* is a pile of stones that travelers add to, one by one, to mark the trail
for those who come after. **cairnkit** does the same for software teams using AI
coding agents: every delivery evaluates what is worth keeping and can add a stone — a durable
knowledge candidate that matures through real reuse — to a shared store, so each new task starts
by *standing on the shoulders* of earlier work.

Models iterate, tool-chains change, workflows get rewritten. But the architectural
decisions, the pitfalls, the domain models your team accumulates are **permanent** —
they don't expire when the model changes. cairnkit treats that accumulated knowledge
as the real, compounding asset, and makes a disciplined delivery workflow the vehicle that
*forces durable learning to be considered and captured when it exists*.

## Why this exists

Most AI-coding workflows are stateless across sessions and projects: every task starts
from zero, last week's pitfall gets stepped on again, last month's architecture decision
gets re-derived. The workflow is commodity; **the knowledge is the moat** — and almost no
tool treats knowledge precipitation as a first-class, lifecycle-managed, cross-project asset.

cairnkit does. The 16-stage delivery workflow exists primarily to **inject**, **consume**,
and **extract** knowledge — not the other way around.

## How it works (one screen)

```
INIT (pull + hydrate)  →  multi-stage delivery  →  ARCHIVE (extract + contribute)
       ↑ stand on past work        ↑ query per stage           ↓ next run benefits
       └────────────── configured shared Git checkout ───────────────┘
```

With `knowledge_repo.local` configured, INIT fast-forwards only the checkout-local tracked branch
from its checkout-local fetch URL. Local paths become literal absolute operands; matching Git URL
rewrites and remote/alias reinterpretation are refused, and pull output never includes remote file
names. It then hydrates the project's safe local knowledge root with reviewed shared layers.
ARCHIVE extracts new knowledge at L3 and contributes it for review without overwriting divergent
content; other projects do not hydrate it until explicit L3→L1/L2 promotion. Knowledge ID/domain
components use a portable ASCII filename policy, and multi-file operations reject case-aliased
path prefixes and roll back on failure. Credential guards inspect paths plus raw content, decoded
JSON/YAML values, and JSON/YAML string escapes, including unknown frontmatter fields, without
echoing matches. The
workflow does **not** commit or push automatically; remote
publication remains a separate, explicit, credential-reviewed knowledge-sync action. That action
audits the dirty tree and every complete outgoing Git tree relative to the live tip of the one push URL resolved only
from checkout-local Git config, clears inherited repository-binding Git variables, rejects URL
rewrite rules that match that target, pins the audited local object ID, and updates one explicit
current-branch ref under a remote-tip lease. Unmerged, shallow, grafted, or replace-ref history is
refused.

- **Delivery harness** — a Claude Code plugin **or** a native Codex plugin over one shared
  engine + content: a 16-stage orchestrator + role agents (Product / Tech / Architect / Dev /
  Verify / Visual / Archiver). State lives entirely in files — *the file system is the state
  machine* — so any run is resumable from any device, with no database and no server.
- **Knowledge model** — every entry is classified on three orthogonal axes
  (**storage layer** `L0-P personal / L0-T team / L1 tech / L2 business / L3 project` ×
  **type** `model/decision/guideline/pitfall/process`
  × **maturity** `draft→verified→proven`) plus a knowledge-class (`point/causal/spatiotemporal`).
  **Tech vs business** is the primary axis: tech knowledge is cross-project and globally
  shareable; business knowledge is domain-bounded.
- **Progressive index + query budget** — agents navigate a 3-level index
  (catalog → category list → full entry) under a token budget, so knowledge consumption
  never bloats context.
- **Lifecycle** — maturity promotion driven by real usage, explicit/event-triggered decay of stale
  knowledge, Lint for contradictions/orphans/duplicates, and a reference-tracking closed loop.
- **Cross-project moat** — the workflow bridges project-local knowledge with an **independent Git
  checkout** shared across projects. No DB or central service; Git is the explicit remote sync
  protocol. New candidates start at L3 and become cross-project-visible only after explicit
  category-correct promotion to L1 (technical) or L2 (business). Project maturity requests are
  re-derived from the shared baseline and evidence attributed to the current project; editable
  project history is never treated as authority. Reference dates must be real, canonical
  `YYYY-MM-DD` values before lifecycle decisions run.

## Public engine, private moat

cairnkit (this repo) is the **engine** — generic, MIT-licensed, give-it-away commodity.
Your team's actual competitive asset is the **private knowledge repo** it feeds, which
**never** lives here:

```
cairnkit/              ← this repo · the engine · open source
team-knowledge.git     ← your team's knowledge · PRIVATE, never published
<your project>/.cairnkit/   ← per-project state & local knowledge · private
```

Open-sourcing the engine costs you nothing strategically — by design, the moat is the
knowledge, not the harness.

## Install

cairnkit is a single `cairn` binary (Rust, no language-runtime dependencies) plus a harness adapter
— a Claude Code plugin and/or a native Codex plugin (both over the same engine + content; see
[docs/ADAPTERS.md](docs/ADAPTERS.md)).

**1. The `cairn` binary** (needs the [Rust toolchain](https://rustup.rs)):

```bash
git clone https://github.com/shenchangmin/cairnkit && cd cairnkit
cargo install --path .          # builds `cairn` onto your PATH
```

**2a. Claude Code** — in a Claude Code session:

```
/plugin marketplace add /path/to/cairnkit
/plugin install cairnkit@cairnkit
```

**2b. Codex** — from a shell, add the local marketplace using its absolute path:

```bash
codex plugin marketplace add /absolute/path/to/cairnkit
codex plugin add cairnkit@cairnkit
```

Start a **new Codex session** after installing so it discovers the plugin skills.
`./scripts/sync-to-codex.sh` is a compatibility helper that executes the same two plugin commands;
it no longer copies global instructions, prompts, or agent profiles.

cairnkit ships **both** a Claude Code and a Codex form over one shared engine + content — see
[docs/ADAPTERS.md](docs/ADAPTERS.md). Full setup (optional shared knowledge repo + notifications)
is in [SETUP.md](SETUP.md).

## Quick start

### Claude Code

```
/cairnkit:team-init                          # once per project — generates cairnkit.yaml
/cairnkit:flow-run <your feature request>    # runs the pipeline, pausing at each CLARIFY for you
```

### Codex

Start a new session in the project, then invoke the installed skill:

```
$cairnkit:cairnkit initialize this project
$cairnkit:cairnkit run <your feature request>
$cairnkit:cairnkit show the current workflow status
```

The orchestrator dispatches an isolated role worker per stage, writes each artifact, advances only
when the gate passes, and archives what it learned. You can also drive the engine directly via the
CLI without either agent harness — see [USAGE.md](USAGE.md).

**See the moat compound in ~30s** (no Claude Code needed):

```bash
cargo build && ./scripts/demo-knowledge-loop.sh
```

It seeds knowledge in "run 1", then shows "run 2" querying it back — the loop closing, live against
the real binary. Exits non-zero if the knowledge isn't retrievable.

## Status

🟢 **v1 released — open source.** All staged modules are complete:

- **Orchestration** — 16-stage file-as-state-machine with IntentGate routing
  (full/lite/single/tooling), CLARIFY async pauses, verify-stage retry/block, and 11 role agents.
- **Knowledge moat** — entry model + schema, 3-level progressive index + budget query,
  maturity lifecycle (promote/decay/lint + reference closed loop), and a cross-project Git
  knowledge repo (workflow sync-in/sync-out, explicit pull/push, L3→L1/L2 promotion, compatible
  authority-aware metadata merge, atomic rollback, conflict staging, outgoing-history audit, and
  credential-pattern/path guards).
- **Feeding & reach** — cold-start `/cairnkit:flow-import` pipeline and pluggable notifications.
- **Self-evolution** — `/cairnkit:evolve` with a *structural* never-auto-apply guarantee.
- **Harness adapters** — Claude Code and native Codex plugins over one shared engine + content
  ([docs/ADAPTERS.md](docs/ADAPTERS.md)). Claude Code uses its Task sub-agents; installed Codex
  dispatches a fresh generic worker with the bundled role mandate. It inherits the parent sandbox,
  and the run stops if an artifact-producing stage cannot write. Project `.codex/agents/` profiles
  are optional development aids for this repo, not installed-plugin components.

The deterministic core is a **single `cairn` binary** (Rust; no Python/Node/interpreter), with unit
+ integration tests, running independently of Claude Code. System `git` is only required for the
optional shared-repository commands.
The **knowledge loop is proven end-to-end**: an integration test drives the real binary through
seed → extract → re-query and asserts the just-precipitated knowledge is retrievable, and the six
core knowledge modules (query / index / extract-gate / lint / refs / schema) carry focused unit
tests — so the "knowledge compounds across runs" claim is guarded by CI, not just asserted.
A runnable demo, [`scripts/demo-knowledge-loop.sh`](scripts/demo-knowledge-loop.sh), shows it live.

> Heads-up: model-driven orchestration is best validated with a real Claude Code
> `/cairnkit:flow-run` or
> Codex `$cairnkit:cairnkit` run; the deterministic CLI engine itself is fully tested.

## License & credits

MIT — see [LICENSE](LICENSE). Built on prior open-source work; see [NOTICE.md](NOTICE.md).

cairnkit draws on well-established ideas about knowledge bases and long-lived memory for
AI agents — notably the *LLM Wiki* pattern (Ingest / Query / Lint) — and builds on the
open-source projects credited in [NOTICE.md](NOTICE.md).
