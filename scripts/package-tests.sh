#!/usr/bin/env bash
# The tests of every package crate (packages/*/crate).
#
# The package crates are outside this workspace: a game links them, and they name bevy_gobo, gobo and
# bevy_prism by version. This script makes a throwaway project in target/package-tests that depends on
# all of them, with the patch a game has, and runs their tests in one build. It starts from this
# repo's Cargo.lock, so both build the same dependency versions.
#
# Usage: scripts/package-tests.sh [cargo test arguments]
#   PACKAGE_TESTS_ONLY     crate names to test, space separated (default: all)
#   PACKAGE_TESTS_TARGET   the target dir (default: target/package-tests/target)

set -euo pipefail
cd "$(dirname "$0")/.."
root=$PWD
siblings=$(dirname "$root")
dir=$root/target/package-tests
mkdir -p "$dir/src"
: > "$dir/src/lib.rs"

crates=()
{
  printf '[package]\nname = "package_tests"\nversion = "0.0.0"\nedition = "2024"\npublish = false\n\n[workspace]\n\n[dependencies]\n'
  for manifest in packages/*/crate/Cargo.toml; do
    name=$(sed -n 's/^name *= *"\(.*\)".*/\1/p' "$manifest" | head -1)
    crates+=(-p "$name")
    printf '%s = { path = "%s" }\n' "$name" "$root/$(dirname "$manifest")"
  done
  printf '\n[patch.crates-io]\n'
  printf 'bevy_prism = { path = "%s/prism/crates/bevy_prism" }\n' "$siblings"
  printf 'bevy_gobo = { path = "%s/gobo/bevy/bevy_gobo" }\n' "$siblings"
  printf 'gobo = { path = "%s/gobo/crates/gobo" }\n' "$siblings"
  printf '\n[profile.dev]\ndebug = 0\n\n[profile.dev.package."*"]\nopt-level = 1\n'
} > "$dir/Cargo.toml"
cp Cargo.lock "$dir/Cargo.lock"

if [ -n "${PACKAGE_TESTS_ONLY:-}" ]; then
  crates=()
  for name in $PACKAGE_TESTS_ONLY; do crates+=(-p "$name"); done
fi

echo "package tests: $((${#crates[@]} / 2)) crates"
export CARGO_TARGET_DIR="${PACKAGE_TESTS_TARGET:-$dir/target}"
export CARGO_INCREMENTAL=0
cargo test --manifest-path "$dir/Cargo.toml" --no-fail-fast "${crates[@]}" "$@"
