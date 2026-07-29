# Setup — use cairnkit in any project

cairnkit's deterministic core is a **single self-contained `cairn` binary** (Rust; no Python, Node,
or other language runtime). Install the binary once, install the plugin once, then it's a one-liner
per project. System `git` is only needed when you use the optional shared knowledge repository.

## 1. The `cairn` binary (one-time, machine-wide)

The plugin's commands call `cairn`, so it must be on your PATH. Two ways to get it:

**a) Download a prebuilt binary** (when releases are published): grab the `cairn` for your
platform from the GitHub releases page and drop it somewhere on PATH (e.g. `~/.local/bin/`),
then `chmod +x`.

**b) Build from source** (needs the Rust toolchain — [rustup.rs](https://rustup.rs)):

```bash
git clone https://github.com/shenchangmin/cairnkit && cd cairnkit
cargo install --path .          # builds + installs `cairn` to ~/.cargo/bin (on PATH)
cairn --version                 # smoke test from any directory
```

For project-local workflows, that's the whole runtime requirement — a single ~1.6 MB executable.
No `pip`, no `python3`, no environment to manage. Other machines just need the binary on PATH (or
`cargo install`); shared-repository operations additionally require `git` on PATH.

## 2. Choose an adapter (one-time)

### Claude Code

Loads the namespaced slash commands (`/cairnkit:flow-run`, `/cairnkit:team-init`, …), role agents,
and orchestrator skill.
In a Claude Code session:

```
/plugin marketplace add /path/to/cairnkit
/plugin install cairnkit@cairnkit
```

(or the interactive `/plugin` menu → *Add marketplace* → point at the cairnkit repo → *Install*.)
Reload if asked; type `/` and confirm `cairnkit:flow-run`, `cairnkit:team-init`, etc. appear.

### Codex

From a shell, add this checkout as a marketplace using its absolute path, then install the plugin:

```bash
codex plugin marketplace add /absolute/path/to/cairnkit
codex plugin add cairnkit@cairnkit
```

Start a **new Codex session** to pick up the installed skills. In a project, use the qualified
`$cairnkit:cairnkit` skill to initialize a project, run a request, or show workflow status. The
compatibility helper performs the same two commands:

```bash
./scripts/sync-to-codex.sh --dry-run
./scripts/sync-to-codex.sh
```

The installed Codex plugin dispatches a fresh generic worker supplied with the bundled role
mandate. It inherits the parent sandbox and must be writable for an artifact-producing stage; if
it is not, the workflow stops instead of attempting to elevate permissions. `.codex/agents/`
profiles are optional local development profiles for cairnkit itself, not plugin components.

## 3. Per project (each repo you use it on)

**Claude Code:**

```text
/cairnkit:team-init                       # generates cairnkit.yaml (single-repo default)
/cairnkit:flow-run <your feature request>
```

**Codex:**

```text
$cairnkit:cairnkit initialize this project
$cairnkit:cairnkit run <your feature request>
```

The orchestrator reads STATE, dispatches the right role agent per stage, writes each artifact,
and advances — pausing at CLARIFY for your approval. Claude Code exposes
`/cairnkit:flow-status`, `/cairnkit:flow-import`, `/cairnkit:knowledge`, `/cairnkit:evolve`, and
`/cairnkit:evolve-apply`; Codex routes those requests through `$cairnkit:cairnkit`.

### Optional: share knowledge across projects (the moat)

Point each project's `cairnkit.yaml` at a shared knowledge Git repo so knowledge precipitates
across all your projects. This optional feature requires `git` on PATH:

```yaml
knowledge_repo:
  local: ~/.cairnkit/team-knowledge   # a local clone of an independent git repo
```

For an installed Codex plugin, that checkout must already be inside the current session's writable
scope (for example, under a shared writable workspace root). The plugin inherits the parent
sandbox and cannot elevate access. If the checkout is outside the writable scope, keep knowledge
project-local or start the session with an appropriate workspace boundary; the workflow will stop
rather than bypass the sandbox.

Then initialize the shared repository from that project:

```bash
cairn --root . kbrepo init
```

After that, every workflow INIT runs `kbrepo sync-in`: it pulls with `--ff-only` only from the
current branch's checkout-local upstream and checkout-local fetch URL, rejects matching URL
rewrites or remote/alias reinterpretation, and returns no remote path details. It then hydrates
reviewed L1/L2 (and L0-T) knowledge into `knowledge_root`. ARCHIVE
extracts new candidates at L3 and runs `kbrepo sync-out`: it stages those entries in the shared
checkout for review, sanitizes project attribution, re-derives compatible maturity requests from
the shared baseline plus reference evidence explicitly attributed to the current project, and
stages divergent content
under `contributions/conflicts/` without overwriting. Other projects cannot hydrate an L3 entry
until a maintainer explicitly promotes technical knowledge to L1 or business knowledge to L2.
The engine rejects any new project-side L1/L2/L0-T contribution, keeps layer authority in the
shared checkout, preserves authoritative history order and multiplicity, and never trusts editable
project `by: system` events as proof. Reference dates must be canonical valid `YYYY-MM-DD` values.
Independent valid maturity and layer changes still merge.
Knowledge IDs/domains and shared paths use portable ASCII filename components. Multi-file bridge
operations are atomic, reject case-aliased path prefixes, and roll back earlier file changes when a
later write fails. Credential guards scan paths plus raw content, decoded JSON/YAML values, and
JSON/YAML string escapes (including
unknown frontmatter fields) without echoing a match. With no remote, the same
bridge works against the local checkout. Neither operation commits
or pushes; publish remotely only through a separate, explicit knowledge-sync request after
reviewing the contribution and its credential scan.
The explicit push rejects unmerged, shallow, grafted, or replace-ref history; preflights commit
identity; audits current changes plus every complete outgoing tree relative to the live tip at exactly one push
URL resolved only from checkout-local Git config; clears inherited repository-binding Git
variables; converts local repository paths to literal absolute operands; rejects matching URL
rewrites and remote/alias reinterpretation; pins the audited local object ID; and
binds the update with a remote-tip lease.
A failed remote push can be retried with a clean worktree after repairing the remote.

Without it, knowledge stays project-local under `docs/knowledge/`.

If you override `knowledge_root`, use a normalized relative path inside the project (for example
`docs/team-knowledge`). Absolute paths, `.`/`..`, repeated or trailing separators, and symlinked
paths are rejected. Use `knowledge_repo.local`—not `knowledge_root`—for an explicitly configured
external/shared checkout.
Artifact-reading commands also require their `--from` directory and every source file to remain
inside a non-symlink project directory chain.

### Notifications (optional)

```yaml
notify:
  feishu_webhook_env: CAIRNKIT_FEISHU_WEBHOOK   # env var holding the webhook URL (never hardcode)
```

Unset → key-moment notifications degrade to a local `.cairnkit/notifications.log`.

---

For trying the engine directly via the CLI (no agent harness), see [USAGE.md](USAGE.md).
