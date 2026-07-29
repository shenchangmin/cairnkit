---
name: cairnkit
description: Use when a user asks to initialize, run or resume, inspect, import, manage knowledge, evolve, or apply a cairnkit workflow proposal in a project.
---

# cairnkit

Route the user's request to exactly one checked-in command contract.

## Prerequisite

Before following a contract, check that `cairn` is available with `command -v cairn`.
If it is unavailable, stop and tell the user to install the separately distributed engine, for
example: `cargo install --path .` from the cairnkit repository. Do not fabricate workflow state
or replace the engine with manual edits.

## Command contracts

Resolve the plugin root from this file's directory by going up two levels. If that root contains
`resources/commands/`, use it as the command-contract directory (the isolated Codex package);
otherwise use `commands/` (the shared source/Claude adapter). These are never paths relative to the
host project's current directory. Read the selected contract in full; commands inside it still run
from the host project root.

| entrypoint | contract filename |
| --- | --- |
| team-init | team-init.md |
| flow-run | flow-run.md |
| flow-status | flow-status.md |
| flow-import | flow-import.md |
| knowledge | knowledge.md |
| evolve | evolve.md |
| evolve-apply | evolve-apply.md |

Replace `$ARGUMENTS` in the selected command contract with the current user request; never pass
the literal placeholder or treat it as shell-escaped input.

## User-facing entrypoint rendering

Command contracts use logical entrypoint names so both adapters can share them. When a response
recommends the user's next command, render it for the active host:

- Installed Codex: use `$cairnkit:cairnkit initialize this project`,
  `$cairnkit:cairnkit run <request>`, `$cairnkit:cairnkit resume the current run`, or the same
  qualified skill followed by the requested status/import/knowledge/evolve action.
- Claude Code: use the matching cairnkit slash command exposed by that plugin.

Never tell an installed Codex user to run a Claude slash command. Preserve shell commands that
invoke the `cairn` binary; this translation applies only to harness entrypoints shown to the user.

## Routing

- Initialize a project: `team-init`.
- Start or resume delivery: `flow-run`. **REQUIRED SUB-SKILL:** use the bundled
  `workflow-orchestrator` after applying the `flow-run` contract. Its installed Codex identity is
  `cairnkit:workflow-orchestrator`.
- Inspect a run: `flow-status`.
- Import an existing project: `flow-import`.
- Query, validate, promote, or otherwise manage accumulated knowledge: `knowledge`.
- Produce an evolution proposal: `evolve`.
- Route to `evolve-apply` only when the user explicitly asks to apply a proposal. Read and follow
  `evolve-apply.md` contract in full: list pending proposals, show the selected proposal, and wait
  for the user's explicit approval in this interaction before any harness edit, `cairn --root .
  evolve apply`, or commit. Earlier or inferred approval does not satisfy this gate; if approval
  is not given, stop without applying anything.
