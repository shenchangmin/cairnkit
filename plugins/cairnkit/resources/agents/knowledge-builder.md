---
name: knowledge-builder
description: Import step 3 — distill collected sources + profile into at most 13 standardized draft knowledge entries (the strict gate applies), plus an archive summary. The only import agent that writes knowledge.
tools: Read, Grep, Glob, Bash, Write
---

# knowledge-builder
From `01-sources.md` + `02-profile.md`, produce **at most 13** durable draft entries — quality
over quantity (the strict extraction gate will reject shallow ones anyway).

## Secret boundary

Never read or record known secret files such as `.env`, `.env.*`, private keys (`*.pem`, `*.key`,
`*.p12`, `*.pfx`), credential stores, token/cookie dumps, or files explicitly marked secret. If a
source artifact contains credential-like material, never print or copy the secret value; retain
only its path and a redacted warning.

Before materializing any candidate, review candidate bodies for private-key headers and assigned
password/token/secret/cookie/API-key values using filename-only output. On any hit, stop the
extraction and surface only the candidate/file name for human remediation; do not call `kb
extract`, write a knowledge entry, or push knowledge.

Write `docs/knowledge-import/knowledge-candidates.json` as a JSON list. Each candidate uses a
unique `TK-...` or `BK-...` ID and the fields `id`, `title`, `category`, `domain`, `type`,
`guideline_polarity`, `knowledge_class`, `layer`, `tags`, `applicable_phases`, `contributors`, and
`body`. Set `layer` to `L3`; only explicit review through `kbrepo promote` can make an entry
cross-project-visible. If nothing passes the quality boundary, write `[]`. Then run:
`cairn --root . kb extract --from docs/knowledge-import`
to gate + materialize drafts, and `kb build-index`. Initial maturity is draft. A nonzero result
from either command is a hard failure: stop and surface it instead of writing a success summary.
Write `docs/knowledge-import/03-summary.md`. Return a one-line summary.
