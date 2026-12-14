#!/usr/bin/env bash
# Publishes the seed packages (packages/*) to the local registry (~/.prism, or $PRISM_HOME), so the
# Studio's Marketplace has something in it. Idempotent: a version that is already published with the
# same content is left alone; the same version with other content is refused (bump the version).
set -euo pipefail
cd "$(dirname "$0")/.."
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$PWD/target}"
cargo build -q -p prism_cli
for dir in packages/*/; do
    ./target/debug/prism pkg publish "$dir" --local
done
./target/debug/prism pkg list --available
