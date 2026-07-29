# cairnkit for Codex — project-profile supplement

The installed `cairnkit` plugin is skills-only. Its bundled `cairnkit` and
`workflow-orchestrator` skills are the default runtime path; custom Codex profiles are neither
plugin components nor runtime dependencies.

The `.codex/agents/*.toml` files in this repository are optional development profiles, usable
only while developing cairnkit itself. Each reads its complete mandate from this repository's
`agents/<role>.md`; if that source is missing, it must stop rather than use a copied or global
mandate.

For a workflow role, use a named role only when the host explicitly exposes that named role as a
cairnkit-bundled capability. Otherwise dispatch a fresh generic `worker` with the full bundled
mandate and stage context. The worker inherits the parent sandbox; if it cannot write the required
artifact, stop and report the blocker. Artifacts must be regular, non-symlink, non-empty files; the
engine revalidates their fixed directory chain before advancing. The `cairn` CLI is the only writer
of workflow state.

Knowledge source reads reject symlinked directory chains and leaves. Shared contributions enter as
draft L3; maturity is re-derived from the shared baseline and current-project evidence. Explicit
publication audits the live push destination and pinned local object graph, never an untrusted Git
replacement view.

Before a workflow run, follow `commands/flow-run.md`: inspect `state show` whenever `has_run` is
true. A prior `DONE` run starts the next unique run with `state new`; an active non-DONE run resumes
only its original intent. If the invocation is a distinct new task, stop for an explicit choice
before `state new --force`, and never substitute the new request into the active run. Include the
current path mode in every isolated worker dispatch.
