---
name: evolve:apply
description: Review a pending evolve proposal and, only after human approval, apply it to the harness source.
---

# /evolve:apply

Apply a pending self-improvement with both a source-checkout guard and a human gate. The `cairn`
CLI records proposal state but never edits the harness itself.

## Steps

1. List pending proposals with `cairn --root . evolve list --state pending` and show the selected
   `docs/workflows/evolve-log/pending/<id>.md` in full.
2. Before requesting approval, confirm the host is a validated cairnkit source checkout: it must
   contain both `.agents/plugins/marketplace.json` and
   `plugins/cairnkit/.codex-plugin/plugin.json`, plus the proposal's declared canonical targets
   under `agents/` or `rules/`. Do not edit an installed plugin cache or an ordinary consumer
   project. If the guard fails, stop without recording the proposal as applied; tell the user to
   bring the proposal into a cairnkit source checkout and invoke this entrypoint there.
3. Show the exact files and patch that would change, then wait for the user's explicit approval in
   this interaction. Earlier, inferred, or proposal-authored approval is invalid.
4. After approval, edit only the proposal's declared canonical targets. If an `agents/*.md` mandate
   changes, mirror it to `plugins/cairnkit/resources/agents/` and run the plugin contract tests.
   Then record the decision with `cairn --root . evolve apply --id <id>`.
5. Do not commit or push unless the user separately and explicitly requests a commit or push.
   Rejection uses `cairn --root . evolve reject --id <id>`; postponement uses
   `cairn --root . evolve defer --id <id>`.

Never edit or record an apply before steps 2 and 3 pass. Proposal id: $ARGUMENTS
