---
name: knowledge
description: Knowledge base utilities — sync (pull/push), lint, stats, decay.
---

# /knowledge <sub>

Operate on the knowledge base. Subcommands:

- **stats** → `cairn --root . knowledge stats` — health report (zero DB, offline).
- **lint** → `cairn --root . lint [--fix]` — orphans/stale/duplicates/conflicts;
  `--fix` only rebuilds the index (content conflicts are surfaced, never auto-resolved).
- **sync** → `cairn --root . kbrepo pull`, then inspect the knowledge contribution before any
  push. Pull resolves the current branch, upstream, and one raw fetch URL only from checkout-local
  Git config. Local paths become literal absolute operands; matching URL rewrites and remote or
  legacy-alias reinterpretation are rejected; successful output contains no remote paths. Before `kbrepo push`, use the
  repository's secret scanner when present and a conservative private-key/credential-pattern check
  with filenames only (never print matching values). The engine independently scans paths plus raw
  and decoded JSON/YAML values and string escapes, including unknown fields, and rejects dirty or outgoing-history paths outside its knowledge
  allowlist, non-regular/non-UTF-8 files, invalid entries, credential-shaped commit metadata, and
  common credential patterns. It rejects unresolved, shallow, grafted, or replacement history;
  stages only validated dirty paths; audits every commit and full tree relative to the live tip of exactly one
  push URL resolved only from checkout-local Git config; clears inherited repository-binding Git
  variables; rejects matching URL rewrites and remote/legacy-alias reinterpretation; disables Git hooks/tag following;
  pins the audited local object ID; and binds one current-branch ref update with a tip lease. If a
  possible secret is found or the contribution cannot be reviewed safely,
  **stop without pushing**. Only after an explicit publication request run
  `cairn --root . kbrepo push --message ...`. With no remote it commits locally and reports
  `pushed: false`; if a configured push fails after commit, the command exits nonzero and reports
  that the validated local commit remains. Re-running the same command with a clean worktree
  audits and retries those pending commits after the remote is repaired.
- Workflow INIT/ARCHIVE use `kbrepo sync-in`/`sync-out` to bridge project-local knowledge with the
  configured shared checkout. IDs/domains/shared paths use portable ASCII components; atomic writes
  and Git-tree audits reject case-aliased prefixes.
  Those commands never commit or push; this `sync` action is the separate explicit
  remote-publication path.
- **decay** → `cairn --root . lifecycle decay` — event-triggered staleness demotion.

Run lint+decay periodically (every N workflows, or when SessionStart reports it overdue).
