#!/usr/bin/env bash
# Installs the `prism` command line (new, check, pkg, export, ...) into Cargo's bin folder.
# Run it from anywhere; it does not touch your shell profile, it only tells you what to add.
set -euo pipefail
root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cargo install --path "$root/crates/prism_cli" --locked --force
bin="${CARGO_HOME:-$HOME/.cargo}/bin"
case ":$PATH:" in
  *":$bin:"*) echo "prism is installed: $(command -v prism)" ;;
  *) echo "prism is installed in $bin, which is not on your PATH."
     echo "Add it (for zsh: echo 'export PATH=\"$bin:\$PATH\"' >> ~/.zshrc) or call $bin/prism." ;;
esac
