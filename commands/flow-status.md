---
name: flow-status
description: Show the current cairnkit run — stage, history, pending approvals, artifacts.
---

# /flow-status

Report where the current run stands. This is read-only.

## Steps

1. Run `cairn --root . config show`.
   - Exit `2` → no `cairnkit.yaml`; suggest the `team-init` entrypoint and stop.
   - Exit `0` → if `has_run` is false, report "no run yet" and suggest the `flow-run` entrypoint.
2. Run `cairn --root . state show`.
   - Exit `4` → STATE corrupt; show the repair guidance from stderr verbatim and stop.
   - Exit `0` → parse the JSON, then run `cairn --root . state resume` for the `paused` flag.
3. Present a concise human summary:
   - **Stage** and whether the run is **paused** (awaiting a CLARIFY approval — name what).
   - **History** (stages completed so far).
   - **Artifacts** produced (paths under `docs/workflows/<run-id>/`).
   - Next action: if paused → resume through the `flow-run` entrypoint after review. If the stage is
     `DONE`, say the run is complete and suggest using that entrypoint to start a new run. Otherwise
     use it to continue the active run.
