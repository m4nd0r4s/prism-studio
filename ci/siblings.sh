#!/usr/bin/env bash
# Clones the repos the Studio builds against (../prism, ../gobo) at the commits of ci/siblings.txt.
# A folder that is already there is left alone.
set -euo pipefail
cd "$(dirname "$0")/.."
parent=$(dirname "$PWD")
while read -r name repo sha; do
  case $name in '' | '#'*) continue ;; esac
  if [ -d "$parent/$name" ]; then
    echo "siblings: $name is already there"
    continue
  fi
  echo "siblings: $repo at $sha"
  git init -q "$parent/$name"
  git -C "$parent/$name" fetch -q --depth 1 "https://github.com/$repo.git" "$sha"
  git -C "$parent/$name" checkout -q FETCH_HEAD
done < ci/siblings.txt
