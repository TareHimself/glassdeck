#!/usr/bin/env bash
# The checks Charter and GitHub run: check.sh build|types|lint|unused|test [rust|app|tools]. Without an area, all of them.
set -euo pipefail
cd "$(dirname "$0")/.."

SIZE_LIMITS=(-W clippy::too_many_lines -W clippy::cognitive_complexity)

in_app() { (cd apps/desktop && "$@"); }
python_tests() { (cd "$1" && "$(command -v python || command -v python3)" -m unittest "$2"); }

build_app() {
  in_app pnpm preview-wasm
  in_app pnpm exec vite build
}

types_rust() { cargo check --locked --workspace --all-targets; }
types_app() { in_app pnpm typecheck; }

lint_rust() { cargo clippy --locked --workspace --all-targets -- -D warnings "${SIZE_LIMITS[@]}"; }
lint_app() {
  in_app pnpm lint
  in_app pnpm check:ui
}

unused_rust() { cargo machete crates apps/desktop/src-tauri; }
unused_app() { in_app pnpm unused; }

test_rust() {
  if [ -z "${CI:-}" ]; then
    cargo test --locked --workspace --no-fail-fast
    return
  fi
  # GitHub's machines have no GPU, and these need OpenGL 4.3.
  cargo test --locked --workspace --exclude glassdeck-gpu --exclude glassdeck-desktop --no-fail-fast
  cargo test --locked -p glassdeck-gpu --no-fail-fast -- --skip image::tests:: --skip widgets::scenes:: --skip widgets::captures:: --skip widgets::tests::
  cargo test --locked -p glassdeck-desktop --no-fail-fast -- --skip effect_preview::tests::
}
test_app() {
  in_app pnpm preview-wasm
  if compgen -G "apps/desktop/e2e/design/*.png" >/dev/null; then
    in_app pnpm exec playwright test
  else
    echo "NOT CHECKED: how the app looks. The approved pictures (apps/desktop/e2e) are only on the PC that made them."
    in_app env CI=1 pnpm exec playwright test
  fi
}
test_tools() {
  python_tests device test_package_guard
  python_tests notices test_notices
  python_tests scripts test_checks
}

check="${1:?which check: build, types, lint, unused or test}"
found=
for area in rust app tools; do
  if [ "${2:-$area}" = "$area" ] && declare -F "${check}_$area" >/dev/null; then
    found=yes
    "${check}_$area"
  fi
done
[ -n "$found" ] || { echo "there is no check called $*" >&2; exit 2; }
