#!/usr/bin/env bash
# Manage read-only reference repos in ref/ (see docs/refs.md).
#   scripts/refs.sh link   symlink ref/ into the current worktree from the main checkout
#   scripts/refs.sh pull   fast-forward every git checkout in ref/
set -euo pipefail
shopt -s nullglob

main_root="$(dirname "$(git rev-parse --path-format=absolute --git-common-dir)")"
here="$(git rev-parse --show-toplevel)"

case "${1:-}" in
  link)
    if [ "$here" = "$main_root" ]; then
      echo "main checkout: nothing to link"
    elif [ -e "$here/ref" ]; then
      echo "ref already present: $here/ref"
    else
      ln -s "$main_root/ref" "$here/ref"
      echo "linked $here/ref -> $main_root/ref"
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
