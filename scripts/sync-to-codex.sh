#!/usr/bin/env bash
# Install cairnkit through Codex's plugin marketplace interface.
# Usage: ./scripts/sync-to-codex.sh [--dry-run]
set -euo pipefail

usage() {
  printf 'Usage: %s [--dry-run]\n' "${0##*/}" >&2
}

if (( $# > 1 )) || { (( $# == 1 )) && [[ "$1" != "--dry-run" ]]; }; then
  usage
  exit 2
fi

dry_run=false
if (( $# == 1 )); then
  dry_run=true
fi

script_dir="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd -P)"
repo_root="$(cd "$script_dir/.." && pwd -P)"

if ! command -v codex >/dev/null 2>&1; then
  printf "[cairnkit-codex] ERROR: 'codex' is required; install Codex CLI and retry.\n" >&2
  exit 1
fi

if ! command -v cairn >/dev/null 2>&1; then
  printf "[cairnkit-codex] WARN: 'cairn' is not on PATH; install it before running cairnkit workflows: cargo install --path .\n" >&2
fi

if "$dry_run"; then
  printf '[dry-run] codex plugin marketplace add %q\n' "$repo_root"
  printf '[dry-run] codex plugin add %q\n' 'cairnkit@cairnkit'
  exit 0
fi

codex plugin marketplace add "$repo_root"
codex plugin add cairnkit@cairnkit

printf '[cairnkit-codex] Installed cairnkit. Start a new Codex session, then invoke $cairnkit:cairnkit.\n'
