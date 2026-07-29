# Harness adapters

cairnkit is organized as **one shared engine + shared content, projected into each AI-coding
harness via a thin adapter** (the pattern everything-claude-code uses). No harness is the
privileged "source" form — Claude Code and Codex are both adapters over the same content.

```
cairnkit/
├── src/                      # the `cairn` engine — Rust, harness-agnostic, the only writer of state
│
├── agents/                   # SHARED role mandates (product, tech, architect, dev, verify, …)
├── commands/                 # SHARED command logic (flow-run, team-init, flow-status, …)
├── rules/                    # SHARED engineering mechanics
│   #   ↑ written once; both harnesses use these same files
│
├── .claude-plugin/           # Claude Code adapter — packaging (plugin.json, marketplace.json)
│   #   CC reads agents/ as Task sub-agents, commands/ as slash commands, skills/ as the orchestrator
│
├── .agents/plugins/          # native Codex marketplace; selects the isolated package below
├── plugins/cairnkit/         # Codex package — manifest, skills, and synced read-only resources
├── skills/                   # SHARED source skills, including cairnkit + workflow-orchestrator
├── .codex/                   # optional local profiles for developing cairnkit, not plugin runtime
└── scripts/sync-to-codex.sh  # compatibility helper for native marketplace installation
```

## The two adapters

| | Claude Code | Codex |
|---|---|---|
| Entry | slash commands (`/cairnkit:flow-run`) + `workflow-orchestrator` skill | installed `$cairnkit:cairnkit` skill |
| Role dispatch | each role is an isolated **Task sub-agent** | a fresh generic worker receives the bundled `agents/<role>.md` mandate and inherits the parent sandbox; stages that cannot write stop |
| Install | `/plugin marketplace add . && /plugin install cairnkit@cairnkit` | `codex plugin marketplace add /absolute/path/to/cairnkit && codex plugin add cairnkit@cairnkit` |
| Packaging | `.claude-plugin/plugin.json` | `plugins/cairnkit/.codex-plugin/plugin.json` |
| Engine | `cairn` (identical) | `cairn` (identical) |

## The load-bearing idea

The **`cairn` engine** (state machine, gates, knowledge layer) is harness-agnostic — it is just a
CLI. The **role/orchestrator content** lives once in `agents/` + `commands/`. An adapter only has
to map "how this harness exposes commands and dispatches roles" — everything else is shared. Adding
a third harness (Cursor, OpenCode, …) is a new adapter, not a fork.

> Claude Code exposes its role agents through Task sub-agents. The installed Codex plugin always
> creates a fresh generic worker and supplies the canonical bundled `agents/<role>.md` mandate.
> It inherits the parent sandbox and stops when the stage requires unavailable writes; cairnkit
> neither copies global prompts nor defines a per-role installed sandbox. `.codex/agents/` remains
> optional development configuration for this repository only.

## Adding / updating the Codex form

```bash
cargo install --path .  # ensure `cairn` is on PATH
codex plugin marketplace add /absolute/path/to/cairnkit
codex plugin add cairnkit@cairnkit
```

Start a new Codex session, then invoke `$cairnkit:cairnkit`. `scripts/sync-to-codex.sh` is a
compatibility helper that executes those same native plugin commands (use `--dry-run` to print
them). The native marketplace selects only `plugins/cairnkit/`; this prevents Claude compatibility
commands, project profiles, source, and local development artifacts from entering the Codex cache.
