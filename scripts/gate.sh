#!/usr/bin/env bash
# Prism Studio gate: the whole quality gate in one command.
#
#   1. cargo fmt --check, on the real crates only (the spikes are throwaway and unformatted on
#      purpose): prism_doc, prism_studio_core, prism_cli and prism_studio;
#   2. cargo clippy --all-targets -D warnings, for the whole workspace;
#   3. cargo test, for the whole workspace (unit, integration and doc tests).
#
# Everything uses this repo's private target dir (./target), never a shared one, so other sessions
# and other checkouts cannot lock or pollute it. Regenerable output goes with `cargo clean`.
#
# Usage: scripts/gate.sh [--core]
#   --core   only prism_studio_core and prism_cli (seconds, no bevy): for the edit loop
#
# Exit code: 0 if every step passed, 1 otherwise (the failing step is named at the end).

set -uo pipefail
cd "$(dirname "$0")/.." || exit 2

export CARGO_TARGET_DIR="$PWD/target"
export CARGO_INCREMENTAL=0
export CARGO_TERM_COLOR=never

REAL_CRATES=(-p prism_doc -p prism_studio_core -p prism_cli -p prism_studio)
scope=(--workspace)
if [[ "${1:-}" == "--core" ]]; then
  scope=("${REAL_CRATES[@]}")
elif [[ $# -gt 0 ]]; then
  echo "usage: scripts/gate.sh [--core]" >&2
  exit 2
fi

failed=()
summary=()

step() {
  local name=$1
  shift
  local start=$SECONDS
  echo
  echo "=== $name: $*"
  if "$@"; then
    summary+=("PASS  $name ($((SECONDS - start)) s)")
  else
    summary+=("FAIL  $name ($((SECONDS - start)) s)")
    failed+=("$name")
  fi
}

step "fmt" cargo fmt --check "${REAL_CRATES[@]}"
step "clippy" cargo clippy "${scope[@]}" --all-targets -- -D warnings
step "test" cargo test "${scope[@]}"

echo
echo "=== gate summary (target dir: $CARGO_TARGET_DIR)"
printf '%s\n' "${summary[@]}"
if ((${#failed[@]})); then
  echo "GATE FAILED: ${failed[*]}"
  exit 1
fi
echo "GATE PASSED"
