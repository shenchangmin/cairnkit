---
name: team-init
description: Initialise cairnkit in this project — generate cairnkit.yaml (single-repo default).
---

# /team-init

Set up cairnkit for the current project.

## Steps

1. **Check for an existing `cairnkit.yaml`.** If present, do not overwrite — report the
   current config and stop (re-init is an explicit, separate action).

2. **Gather minimal config:**
   - `project`: default to the directory name; confirm with the user.
   - `domain`: optional; when set, it scopes business-knowledge queries. Default `null`.

3. **Write `cairnkit.yaml`** at the project root (single-repo default):
   ```yaml
   project: <name>
   domain: null
   repos:
     - name: <name>
       path: .
   ```
   > This is the smallest valid configuration. Add multiple `repos` entries, a normalized
   > project-local `knowledge_root`, an independent `knowledge_repo.local` checkout, or optional
   > notification settings only when the project needs them.

4. **Git degradation:** the host project need not be a Git repo; cairnkit runs in project-local
   mode. System Git is required only when an independent shared `knowledge_repo.local` checkout is
   configured. Do not error merely because the host project itself has no `.git` directory.

5. **Verify:** run `cairn --root . config show`. Exit `0` with `has_run: false`
   is the expected, healthy result (config valid; no run started yet). Tell the user
   the `flow-run` entrypoint is ready.
