#!/usr/bin/env bash
# Runs one test by its file and whole name, and fails when no test matched: story.sh <file> <name>
set -euo pipefail
cd "$(dirname "$0")/.."

file="${1:?which test file}"
name="${2:?which test}"
name_pattern="$(sed 's/[][\.*^$()+?{}|/]/\\&/g' <<<"$name")"

# Test runners match parts of names, so the output has to show a pass under the whole one.
passes_as() {
  local shown_as="$1" output code=0
  shift
  output="$("$@" 2>&1)" || code=$?
  echo "$output"
  grep -qE "$shown_as" <<<"$output" || { echo "no test called $name passed in $file" >&2; exit 1; }
  return "$code"
}

run_rust() { passes_as "^test (.*::)?$name_pattern( - .*)? \.\.\. ok" cargo test --locked "$@" -- "$name"; }
run_app() { cd apps/desktop && passes_as "^ *(ok|✓) .* › $name_pattern \(" pnpm exec playwright test --reporter=list "$1" -g "$name_pattern\$"; }
run_python() { cd "$(dirname "$file")" && passes_as "^Ran [1-9]" "$(command -v python || command -v python3)" -m unittest -k "*.$name" "$(basename "$file" .py)"; }

case "$file" in
  crates/*/tests/*.rs) run_rust -p "$(cut -d/ -f2 <<<"$file")" --test "$(cut -d/ -f4 <<<"$file" | sed 's/\.rs$//')" ;;
  crates/*.rs) run_rust -p "$(cut -d/ -f2 <<<"$file")" ;;
  apps/desktop/src-tauri/*.rs) run_rust -p glassdeck-desktop ;;
  apps/desktop/e2e/*.spec.ts) run_app "${file#apps/desktop/}" ;;
  *.py) run_python ;;
  *) echo "no way to run a test in $file" >&2; exit 2 ;;
esac
