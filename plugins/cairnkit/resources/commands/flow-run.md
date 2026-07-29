---
name: flow-run
description: Start or resume a cairnkit delivery run (the file-as-state-machine workflow).
---

# /flow-run

Start or resume the delivery workflow for this project.

## Steps

1. **Verify the project is initialised.** Run `cairn --root . config show`.
   - Exit `2` means there is no valid `cairnkit.yaml`: tell the user to use the `team-init`
     entrypoint first and stop.
   - Exit `0`: read `has_run` from the JSON.

2. **Inspect before deciding start vs resume.** If `has_run` is true, first run
   `cairn --root . state show`. Exit `4` means corrupt STATE: surface the engine repair guidance
   and stop. Never decide from `has_run` alone.

3. **Start a genuinely new run.** If `has_run` is false, or the existing state's stage is `DONE`,
   derive `<run-id>` as
   `<YYYY-MM-DD>-<short-slug>` from today's date and the original user request. It must be 1–128
   characters, start with an ASCII letter or digit, and then contain only ASCII letters, digits,
   `_`, or `-`; never use a path separator, `.`, `..`, whitespace, a control character, or raw
   request text. Then run:

   For the first run use `cairn --root . state init --run-id <run-id>`. When the prior stage is
   `DONE`, use `cairn --root . state new --run-id <run-id>` so the engine archives the completed
   STATE safely. The engine rejects an existing workflow directory; on that collision, add a
   numeric suffix (`-2`, `-3`, ...) while staying within 128 characters and retry with a new ID.
   Never reuse or delete the old directory.

4. **Resume only the same active intent.** When `state show` reports a non-`DONE` stage, resume only
   if this invocation explicitly asks to resume that run and its original request is known or the
   user supplies it. If the invocation contains a distinct new task, stop, show the active run ID
   and stage, and ask the user to choose between resuming it or abandoning it for a new run; never
   substitute the new request into the active run. Run `state new --force` only after the user
   explicitly chooses to abandon/reset the active run; derive a unique new run ID as above. Do not
   force or reset implicitly.

5. **Preserve the exact request context.** Pass the original request for the selected run verbatim
   and its run ID to the orchestrator. On a resume where the original request is unavailable, ask
   the user to provide it before any role dispatch; do not reconstruct it from artifacts,
   conversation summaries, or a different current invocation.

6. **REQUIRED SUB-SKILL: workflow-orchestrator.** Invoke it with the selected run's original request and run ID,
   then follow its loop. It selects `full`, `lite`, `single`, or `tooling`; dispatches the host's
   named role only when the host exposes a named cairnkit plugin role. Installed Codex ignores a
   same-named project/global profile and uses an isolated generic `worker`; it verifies inherited
   write access and each declared artifact before advancing, and honours CLARIFY pauses plus verify
   retry/block gates. If role dispatch or required sandbox access is unavailable, stop and report
   that limitation; do not perform the role work in the parent.

Current invocation arguments: $ARGUMENTS

Treat these arguments as the original request only when starting a new run. For an active run, apply
the same-intent gate above before passing any request to the orchestrator.
