#!/usr/bin/env bash
# What a new project downloads (crates/prism_studio_core/src/engine.rs) against what this repo builds
# with: prism and gobo at the commits of ci/siblings.txt, and the crates a game links from this repo
# (prism_studio_link, prism_scene and what they use) as they are in HEAD.
set -euo pipefail
cd "$(dirname "$0")/.."
engine=crates/prism_studio_core/src/engine.rs
rev() { awk -v c="pub const $1: Repo" 'index($0, c) {on = 1} on && /rev:/ {gsub(/[",]/, ""); print $2; exit}' "$engine"; }

bad=0
while read -r name _ sha; do
  case $name in '' | '#'*) continue ;; esac
  pin=$(rev "$(tr '[:lower:]' '[:upper:]' <<<"$name")")
  if [[ "$pin" != "$sha" ]]; then
    echo "pins: $name is $pin in $engine and $sha in ci/siblings.txt" >&2
    bad=1
  fi
done < ci/siblings.txt

pin=$(rev STUDIO)
git cat-file -e "$pin^{commit}" 2>/dev/null || git fetch -q --depth 1 origin "$pin"
linked=(crates/prism_studio_link crates/prism_scene crates/prism_doc crates/prism_slp crates/prism_profiler)
if ! git diff --quiet "$pin" HEAD -- "${linked[@]}"; then
  echo "pins: a crate that games link changed since $pin: push the change, then move engine::STUDIO to its commit" >&2
  git diff --stat "$pin" HEAD -- "${linked[@]}" >&2
  bad=1
fi
((bad == 0)) && echo "pins: a new project gets what this repo builds with"
exit $bad
