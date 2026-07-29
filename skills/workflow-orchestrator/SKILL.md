---
name: workflow-orchestrator
description: >-
  Use when starting or resuming a cairnkit delivery workflow.
---

# workflow-orchestrator

You are a **thin driver**. Do not retain workflow state in your head or decide transitions:
the `cairn` binary is the only writer of `.cairnkit/STATE.yaml`. On every iteration, read the
state, do exactly the current stage's work, then ask `cairn` to advance.

## The CLI you drive (from the host project root)

```bash
cairn --root . state show                         # current state (JSON)
cairn --root . state resume                       # {stage, paused}
cairn --root . state advance                      # next stage, gate-checked
cairn --root . state set-path-mode <full|lite|single|tooling>
cairn --root . state approve-clarify              # clear a CLARIFY pause
cairn --root . state fail --stage <BUILD_VERIFY|E2E_VERIFY>
cairn --root . state unblock                      # after a human resolves a blocked run
cairn --root . kb build-index
cairn --root . kb query --stage <S> --budget 300 [--domain <d>]
cairn --root . kbrepo sync-in | sync-out
```

Exit codes: `0` success; `2` usage/configuration error; `3` gate refused; `4` corrupt state.
Never edit `.cairnkit/STATE.yaml` by hand.

## Stage map

| stage | role | expected artifact |
|---|---|---|
| ANALYSE_PRODUCT | `product` | `01-product.md` |
| ANALYSE_TECH | `tech` | `02-tech.md` |
| ARCHITECT_BACKEND | `architect-be` | `03-arch.md` |
| ARCHITECT_FRONTEND | `architect-fe` | `04-arch-fe.md` |
| IMPLEMENT | `dev` | `05-implement.md` |
| BUILD_VERIFY | `verify` | `06-build.md` |
| VISUAL_REVIEW | `visual` | `07-visual.md` |
| E2E_VERIFY | `verify` | `08-e2e.md` |
| TEST | `verify` | `09-test.md` |
| ARCHIVE | `archiver` | `10-archive.md` |
| INIT, INTENT_GATE, CLARIFY_*, DONE | — | — |

The expected path for a role stage is
`docs/workflows/<run-id>/<expected artifact>`.

## Route at INTENT_GATE

Classify the original user request yourself. Do not interpolate request text into a shell command;
the model classification is the routing decision.

- `single` — a single-point/configuration/governance/docs change with no analysis or design.
- `lite` — a backend or non-UI product change. It skips frontend architecture and visual review,
  but still includes E2E verification.
- `tooling` — a non-UI tooling or governance deliverable. It follows the lite analysis/design path
  but also skips E2E verification; this is an engine-enforced route, never a stub E2E artifact.
- `full` — a feature with frontend/UI work, including frontend architecture and visual review.

When uncertain, use `full`; do not silently choose an unknown mode.

## Cross-harness role dispatch contract

For **every** role-stage dispatch, including a repair dispatch, do the following immediately
before creating the subagent:

1. Locate the bundled plugin root (this skill's directory, two levels up). If it contains
   `resources/agents/`, read the entire canonical mandate there; otherwise read
   `agents/<role>.md` at the plugin root. Never use `.codex/agents`, `~/.codex/agents`, or a copied
   global mandate as the runtime role source.
2. Choose the host capability:
   - Only use a named role when the host explicitly exposes it as a named role bundled with this
     cairnkit plugin. Claude Code may expose its named plugin roles this way.
   - Installed Codex always dispatches a fresh generic `worker`, even if it finds a same-named
     project or global profile. It must receive the entire mandate you just read.
3. Start a new isolated subagent each time. In Codex, set `fork_turns="none"`; on another host use
   its equivalent no-history option. The worker must not inherit the parent conversation or
   another role's history. Supply only the dispatch prompt below, rather than a transcript.
4. Confirm that the parent environment and selected subagent inherit access to write the allowed
   paths. If the parent sandbox or host cannot provide that access, stop and report the limitation.
   Do not claim that you can elevate permissions, do not write the artifact yourself, and do not
   advance the state.

The dispatch prompt must contain all of these items verbatim or as exact values:

```text
You are the fresh <role> worker for one cairnkit stage.

Full role mandate:
<entire contents of the bundled role mandate resolved above>

Original user request (verbatim):
<original request>

Stage: <stage>
Run ID: <run-id>
Path mode: <path-mode>
Allowed write scope: <the mandate's declared artifact or implementation scope>; do not edit
.cairnkit/STATE.yaml or write outside that scope.
Expected artifact: docs/workflows/<run-id>/<artifact>.

Return only PASS/FAIL where applicable and a one-line summary after the artifact is written. The
parent, not you, advances workflow state.
```

The full mandate inside the prompt is the knowledge contract. Copy and follow its exact knowledge
instructions without adding a generic query, budget, or `knowledgeReferences` requirement. When a
mandate requires a KB query, include its exact stage and budget and require the stated
`knowledgeReferences` output; when it does not, do not invent either requirement.

### ARCHIVE exception

The `archiver` mandate is different: do not add a pre-dispatch KB query, query budget, or
`knowledgeReferences` requirement. Direct the worker to follow its exact archive work —
candidate distillation, `kb extract`, `kb touch`, `kb build-index`, `kbrepo sync-out`, and the
archive summary. Allow direct writes only to
`docs/workflows/<run-id>/knowledge-candidates.json` and
`docs/workflows/<run-id>/10-archive.md`; the engine commands mediate writes to the project KB and
configured shared checkout. Both files are required before advancing.

For a `dev` repair dispatch, retain the same contract but identify the failed verification stage
and its evidence in the minimal stage context. The worker may make only the implementation changes
the `dev` mandate allows, then refresh `05-implement.md`; it does not alter workflow state.

If the host cannot dispatch the named role or a fresh worker with the required inherited write
access, stop and tell the user that role isolation is unavailable. Never substitute the parent as
that role, never blend personas, and never advance on a missing dispatch.

After the worker returns, verify the expected artifact before any `state advance`:

```bash
test -f "docs/workflows/<run-id>/<expected artifact>" && \
  test ! -L "docs/workflows/<run-id>/<expected artifact>" && \
  test -s "docs/workflows/<run-id>/<expected artifact>"
```

If it is missing, empty, or not a regular file, stop and report the failed contract; do not advance
or manufacture it. This is early feedback only: the following `state advance` revalidates the full
fixed run-directory chain and artifact type in the engine and remains the admission boundary.

## The loop

1. Run `state show`; use its `stage`, `path_mode`, `run_id`, `pending_clarify`, and
   `blocked_reason` as the source of truth.
2. If `blocked_reason` is set, stop and surface it. Only after the user resolves the cause may
   you run `state unblock` and continue.
3. If `pending_clarify` is set, stop, present the preceding artifact, and wait for explicit user
   approval. On approval run `state approve-clarify`, then immediately run the gate-checked
   `state advance` once and restart from `state show`; if either command fails, stop and surface
   the failure. Never force a CLARIFY gate.
4. If the current stage is `CLARIFY_*` while `pending_clarify` is null, approval was already
   recorded but its transition was interrupted. Run the gate-checked `state advance` once and
   restart from `state show`; do not request the same approval again.
5. At `INIT`, run `kbrepo sync-in` first. It is a no-op when no shared repository is configured;
   otherwise it pulls the configured checkout and hydrates project-local knowledge. Stop on any
   conflict, secret, or pull failure. Then run `kb build-index` and `state advance`.
6. At `INTENT_GATE`, choose and set one of the four path modes above, then `state advance`.
7. At a mapped role stage, execute the cross-harness dispatch contract. Once the expected artifact
   is non-empty, handle a verification result before advancing:
   - For a PASS, run `state advance`.
   - For a FAIL at `BUILD_VERIFY` or `E2E_VERIFY`, run `state fail --stage <stage>`. If the retry
     cap blocks the run, stop at step 2. Otherwise dispatch a fresh `dev` repair worker, then a
     fresh `verify` worker for the same stage. Do not advance until a later PASS has a non-empty
     artifact.
   - A FAIL at `TEST` is not retryable by this state machine: preserve its truthful artifact, stop
     and surface the failure for human direction. Do not invoke `state fail` for TEST, invent a
     retry, bypass it, or advance. After a human-directed repair, dispatch a fresh `verify` worker
     for `TEST`, recheck `09-test.md`, and advance only on that later PASS.
8. Repeat from `state show` until `DONE`.

## Hard rules

- Files are the source of truth; `cairn` is the only state writer.
- One stage at a time. Exit `3` from `advance` means an artifact is missing/empty or a CLARIFY is
  unapproved: fix the stated cause, never force it.
- Exit `4` means state is corrupt: show the engine's repair guidance and stop; do not reconstruct
  state.
- An unavailable or failed subagent is a stop condition, not permission for a parent-persona
  fallback.
