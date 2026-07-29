# Using & verifying cairnkit

There are **three tiers** you can exercise:

- **Tier A — the deterministic engine (no agent harness needed).** The `cairn` binary — the
  16-stage state machine, knowledge model/index/query, lifecycle, the cross-project Git
  knowledge repo, notifications, import, and self-evolution — runs from the CLI and is fully testable on
  its own. This is most of the value and you can verify it right now.
- **Tier B — the full plugin inside Claude Code.** Installs the commands/agents/skill so the
  orchestrator dispatches role sub-agents end-to-end (`/cairnkit:flow-run`,
  `/cairnkit:flow-import`, `/cairnkit:evolve`).
  This validates the one thing the CLI can't: the model driving the loop.
- **Tier C — the native Codex plugin.** Installs the same skills through Codex's plugin
  marketplace; in a new session, `$cairnkit:cairnkit` routes initialization, runs, and status
  requests.

One-time build (needs the Rust toolchain — [rustup.rs](https://rustup.rs)):

```bash
git clone https://github.com/shenchangmin/cairnkit && cd cairnkit
cargo install --path .        # builds the `cairn` binary onto PATH
```

---

## 0. Fastest confidence: run the test suite

```bash
cargo test                    # unit + integration tests driving the real binary
```

Green = the whole deterministic engine behaves to spec (state machine, gates, knowledge,
lifecycle, Git repo, evolve safety invariant, etc.).

---

## 1. See a full workflow run (state machine)

The orchestrator normally drives this through the Claude Code or Codex plugin; here you drive it
by hand to see the mechanics. A one-shot demo script walks INIT → DONE:

```bash
./scripts/demo-run.sh lite                  # try also: full, single, tooling
```

You'll see the run move through the stages, auto-pause at each `CLARIFY_*` (and the script
approves it), and the `lite` path skip the frontend stages. Do it manually to feel each lever:

```bash
mkdir /tmp/ck-demo && cd /tmp/ck-demo
cat > cairnkit.yaml <<'YAML'
project: demo
domain: ads
repos:
  - name: demo
    path: .
YAML

cairn --root . config show                         # is the project initialised?
cairn --root . state init --run-id 2026-06-25-x    # start a run
cairn --root . state show                          # stage=INIT
cairn --root . state advance                       # INIT -> INTENT_GATE
cairn --root . state set-path-mode lite            # choose the route
cairn --root . state advance                       # -> ANALYSE_PRODUCT
# a producing stage won't advance until its artifact exists (the hard gate):
cairn --root . state advance ; echo "exit=$?"      # exit=3 (gate refused)
mkdir -p docs/workflows/2026-06-25-x
echo "# product analysis" > docs/workflows/2026-06-25-x/01-product.md
cairn --root . state advance                       # -> CLARIFY_PRODUCT (paused)
cairn --root . state resume                        # {"stage":"CLARIFY_PRODUCT","paused":true}
cairn --root . state advance ; echo "exit=$?"      # exit=3 (needs approval)
cairn --root . state approve-clarify
cairn --root . state advance                       # proceeds
```

The two commands are deliberately separate engine operations. The plugin runs the second one
immediately after approval; if a session stops between them, it sees the recorded approval and
advances once on resume rather than asking again.

What you're verifying: **files are the only state** (kill your shell, `state show` resumes
exactly where you were), **gates are hard** (missing artifact → exit 3, no skipping),
**CLARIFY is an async pause**, and **IntentGate routes** small work onto a shorter path.

**Retry / block** (verify stages):

```bash
cairn --root . state fail --stage BUILD_VERIFY      # bump retry counter
# after 5 failures the run is blocked:
for i in 1 2 3 4 5; do cairn --root . state fail --stage BUILD_VERIFY >/dev/null; done
cairn --root . state show | grep blocked            # blocked_reason set
cairn --root . state unblock                        # human clears it, retries reset
```

---

## 2. The knowledge moat (model · index · query)

```bash
cd /tmp/ck-demo
mkdir -p docs/knowledge/tech-wiki
cat > docs/knowledge/tech-wiki/TK-001.md <<'MD'
---
id: TK-001
title: Keyset pagination beats OFFSET
category: tech
domain: null
type: decision
guideline_polarity: null
maturity: draft
knowledge_class: causal
layer: L3
tags: [pagination, mysql, performance]
applicable_phases: [ARCHITECT_BACKEND]
evidence:
  contributors: [you]
  sources: []
  projects: []
  last_referenced: null
  ref_count: 0
history: []
---
Under deep OFFSET, MySQL scans and discards N rows; keyset (WHERE id > :last) stays O(limit).
MD

cairn --root . kb validate docs/knowledge/tech-wiki/TK-001.md   # schema check
cairn --root . kb build-index                                   # generate the 3-level index
cairn --root . kb query --stage ARCHITECT_BACKEND --budget 300  # budget-bounded injection
```

The query output includes `injected_ids`, `dropped` (what didn't fit), and `over_budget`
(true when the single top-ranked entry alone exceeds the budget) — **truncation is never
silent**. Try `--budget 3` to see an entry get reported as over-budget rather than dropped,
and add a second entry with a different `applicable_phases` to see stage filtering.

---

## 3. Knowledge lifecycle (maturity · references · lint)

```bash
# reference an entry from a run artifact, then promotion follows usage:
mkdir -p docs/workflows/r1
echo '{"knowledgeReferences": [{"id": "TK-001", "title": "...", "usedIn": "design step 2"}]}' \
  > docs/workflows/r1/05-implement.md
cairn --root . kb touch --from docs/workflows/r1     # writeback: ref_count++/last_referenced
cairn --root . lifecycle promote                    # draft -> verified (1 reference)
cairn --root . lifecycle decay                      # demote entries past their half-life
cairn --root . lint                                 # orphans/duplicates/conflicts/stale
cairn --root . lint --fix                           # mechanical fixes only (rebuild index)
```

Lint never auto-resolves a content contradiction — it surfaces it for a maintainer.

---

## 4. Cross-project Git knowledge repo (the moat itself)

```bash
# Point the project at an independent shared knowledge repo, then initialize it via the CLI:
cd /tmp/ck-demo
cat >> cairnkit.yaml <<'YAML'
knowledge_repo:
  local: /tmp/team-kb
YAML
cairn --root . kbrepo init
git -C /tmp/team-kb config user.email t@t.t
git -C /tmp/team-kb config user.name t

# Bridge workflow knowledge, explicitly promote it after review, then publish:
cairn --root . kbrepo sync-in                          # local-config-only ff pull + hydrate local KB
cairn --root . kbrepo sync-out                         # contribute safely; no commit or push
cairn --root . kbrepo promote --id TK-001 --to L1      # L3 -> L1 (only L3 promotable; never overwrites)
cairn --root . kbrepo push --message "promote TK-001"  # explicit commit/push after credential review
cairn --root . knowledge stats                         # health report, zero DB
```

New extraction always lands at project layer L3. `sync-out` may stage that L3 entry in the shared
checkout for review, but `sync-in` exposes only reviewed L1/L2 (or team-convention L0-T) entries to
other projects. A project cannot inject a new reviewed layer or override the shared checkout's
layer. The engine sanitizes new contribution attribution and re-derives requested maturity changes
from the shared baseline plus reference evidence explicitly attributed to the current project;
project-authored `by: system` events are not authority, authoritative duplicate history events are
preserved, and reference dates must be canonical valid `YYYY-MM-DD` values. `sync-in`, `sync-out`,
index generation, extraction, conflict staging, and promotion use atomic file replacement, reject
case-aliased path prefixes, and roll back earlier file changes if a later write fails. IDs, domains,
and shared knowledge paths use portable ASCII filename components.
`sync-out` never overwrites a divergent entry; it stages the local candidate under
`contributions/conflicts/`. Both directions inspect paths plus raw content, decoded JSON/YAML
values, and JSON/YAML string escapes,
including unknown frontmatter fields, and block common credential patterns without printing their
values; this is a guardrail, not a
general-purpose secret scanner. A repository without a remote remains a fully usable local shared
checkout. `sync-in` fast-forwards only the current branch's upstream and fetch URL resolved from
checkout-local Git config. Local paths become literal absolute operands; matching URL rewrites and
remote/alias reinterpretation are rejected, and no remote file names are returned.
An explicit `kbrepo push` rejects unresolved, shallow, grafted, or replace-ref history; audits
every actual outgoing commit, full tree, and metadata from the live tip of one push URL resolved
only from checkout-local Git config; clears inherited repository-binding Git variables; rejects
matching URL rewrites and remote/alias reinterpretation; disables hooks and automatic tag
following; pins the audited local object ID; and updates only the current
branch under a remote-tip lease. After a remote failure, rerun it to publish the already validated
local commit; no extra dirty change is required.

---

## 5. `/cairnkit:evolve` / CLI self-improvement (never auto-applied)

```bash
cd /tmp/ck-demo
cairn --root . evolve propose --id slow-build --content "root cause + suggested rule change"
cairn --root . evolve list --state pending
cairn --root . evolve apply  --id slow-build      # records the decision (you edit the harness yourself)
cairn --root . evolve list --state applied
```

The CLI **cannot** edit `agents/` or `rules/` — applying a change is a human edit you make
before recording the decision. That guarantee is structural (see `src/evolve.rs`).

---

## 6. Cold-start import (`import`)

```bash
cd /tmp/ck-demo
cairn --root . import init       # start the resumable 3-step pipeline
cairn --root . import advance    # doc-collect -> codebase-profile -> knowledge-build -> done
cairn --root . import show       # progress survives a crash (docs/knowledge-import/import-state.json)
```

---

## 7. Tier B — run it as a Claude Code plugin

This is the real end-to-end where the model drives the loop and dispatches role agents.

1. Add this repo as a plugin marketplace and install it (the plugin manifest is in
   `.claude-plugin/`). In Claude Code: add the local marketplace, then install `cairnkit`.
2. In a test project: `/cairnkit:team-init`, then
   `/cairnkit:flow-run add a small feature`.
3. Watch the orchestrator (skill `workflow-orchestrator`) read STATE, dispatch the per-stage
   agent (`product`, `tech`, `architect-be`, …), write each artifact, and advance — pausing at
   CLARIFY for your approval. Other commands: `/cairnkit:flow-status`,
   `/cairnkit:flow-import`, `/cairnkit:knowledge`, `/cairnkit:evolve`,
   `/cairnkit:evolve-apply`.

Model-driven sub-agent dispatch is the part not covered by the deterministic engine tests;
running one `/cairnkit:flow-run` confirms the Claude Code adapter end to end.

---

## 8. Tier C — run it as a native Codex plugin

The `cairn` binary must already be on PATH. Add this checkout as a marketplace using its absolute
path, install the plugin, then start a new Codex session:

```bash
codex plugin marketplace add /absolute/path/to/cairnkit
codex plugin add cairnkit@cairnkit
```

In a project, invoke `$cairnkit:cairnkit` with an initialization, workflow, or status request. The
skill checks for `cairn` before it drives the engine. Installed Codex dispatches each role as a
fresh generic worker with the complete bundled mandate; that worker inherits its parent sandbox
and the run stops if the stage requires writes it cannot make. Optional `.codex/agents/` profiles
only support development of this repository.

---

## Command reference

```
config show
state init --run-id <id> | new --run-id <id> | show | resume | advance | set-stage <S> | set-path-mode <full|lite|single|tooling>
state approve-clarify | fail --stage <BUILD_VERIFY|E2E_VERIFY> | unblock
gate check --stage <S>
intent classify --input <file>                     # diagnostic hint; plugin routing uses the model
kb build-index | query --stage <S> --budget <N> [--domain <d>] | validate <file>
kb extract --from <run-dir> | touch --from <run-dir>
lifecycle promote | decay
lint [--fix]
kbrepo init | sync-in | sync-out | pull | push --message <m> | promote --id <id> --to <L1|L2> | stage-conflict --id <id> --file <f>
knowledge stats
notify --event <e> [--detail <d>] [--channel feishu]
import init | show | advance
evolve propose --id <id> (--file <f> | --content <c>) | list --state <s> | apply|reject|defer --id <id>
```

Return codes: `0` ok · `2` usage/precondition · `3` admission-gate refused · `4` STATE corrupt.
