#!/usr/bin/env bash
# Manage the read-only references: repos in ref/, standards in docs/local/ (see docs/refs.md).
#   scripts/refs.sh link   symlink ref/ and docs/local/ into the current worktree from the main checkout
#   scripts/refs.sh pull   fast-forward every git checkout in ref/
set -euo pipefail
shopt -s nullglob

main_root="$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")"
here="$(git rev-parse --show-toplevel)"

case "${1:-}" in
  link)
    if [ "$here" = "$main_root" ]; then
      echo "main checkout: nothing to link"
    else
      for path in ref docs/local; do
        if [ -e "$here/$path" ]; then
          echo "$path already present: $here/$path"
        elif [ ! -e "$main_root/$path" ]; then
          echo "$path: not in the main checkout, skipped"
        else
          ln -s "$main_root/$path" "$here/$path"
          echo "linked $here/$path -> $main_root/$path"
        fi
      done
    fi
    ;;
  pull)
    status=0
    for dir in "$main_root"/ref/*/; do
      name="$(basename "$dir")"
      if [ ! -e "$dir/.git" ]; then
        echo "$name: copy, skipped"
        continue
      fi
      if out="$(git -C "$dir" pull --ff-only 2>&1)"; then
        echo "$name: $(echo "$out" | tail -n 1)"
      else
        echo "$name: pull FAILED"
        echo "$out" | sed 's/^/  /'
        status=1
      fi
    done
    exit "$status"
    ;;
  *)
    echo "usage: $0 link|pull" >&2
    exit 2
    ;;
esac
