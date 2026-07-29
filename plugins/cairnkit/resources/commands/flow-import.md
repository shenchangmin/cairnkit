---
name: flow-import
description: Cold-start import — extract baseline knowledge from an existing project (resumable).
---

# /flow-import

Make an existing project's implicit knowledge explicit as baseline draft entries.

## Start or resume

Run `cairn --root . import show`. Resume when it succeeds. Run
`cairn --root . import init` only when exit `2` specifically reports that no import is in
progress; for any other error, surface it and stop.

The engine's current `step` is the source of truth:

| step | role mandate | required output |
| --- | --- | --- |
| `doc-collect` | `doc-collector` | `docs/knowledge-import/01-sources.md` |
| `codebase-profile` | `codebase-profiler` | `docs/knowledge-import/02-profile.md` |
| `knowledge-build` | `knowledge-builder` | `docs/knowledge-import/knowledge-candidates.json` and `docs/knowledge-import/03-summary.md` |

## Isolated dispatch for every step

Before each dispatch, resolve the plugin root exactly as the router did. Read the complete role
mandate from `resources/agents/<role>.md` when `resources/agents/` exists; otherwise read
`agents/<role>.md`. Never use `.codex/agents`, `~/.codex/agents`, a copied global mandate, or a
same-named project or global profile.

Use a named role only when the host explicitly exposes that role as part of this cairnkit plugin.
Installed Codex always uses a fresh generic `worker` with `fork_turns="none"`. Supply only the full
mandate, the original user request, current import step, exact allowed write scope from the
mandate, and required output paths. Tell the worker not to edit
`docs/knowledge-import/import-state.json`; the parent advances through `cairn`.

Confirm the worker inherits the required write access before dispatch. If not, stop; do not elevate
permissions, never substitute the parent for the role, and never advance a failed dispatch.

After the worker returns, run the check for the current step:

```bash
test -f "docs/knowledge-import/01-sources.md" && test ! -L "docs/knowledge-import/01-sources.md" && test -s "docs/knowledge-import/01-sources.md"
test -f "docs/knowledge-import/02-profile.md" && test ! -L "docs/knowledge-import/02-profile.md" && test -s "docs/knowledge-import/02-profile.md"
test -f "docs/knowledge-import/knowledge-candidates.json" && test ! -L "docs/knowledge-import/knowledge-candidates.json" && test -s "docs/knowledge-import/knowledge-candidates.json"
test -f "docs/knowledge-import/03-summary.md" && test ! -L "docs/knowledge-import/03-summary.md" && test -s "docs/knowledge-import/03-summary.md"
```

Run only the check or checks declared for that step. At `knowledge-build`, run
`cairn --root . kb build-index` after the checks. Only after the current step's required outputs
and required indexing pass may the parent run `cairn --root . import advance`. That engine command
revalidates the fixed project directory chain and requires regular, non-symlink, non-empty artifacts;
the shell check is only early feedback, not the admission boundary. Repeat from `import show` until
its step is `done`.

The resulting drafts are consumed by the next `flow-run` INIT. Progress remains in
`docs/knowledge-import/import-state.json`, so a crash resumes from the last engine-recorded step.
