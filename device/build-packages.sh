#!/bin/sh
# Builds the keyboard's .ipk packages into target/packages/. Run from the repo root:
# sh device/build-packages.sh
# The bootstrap also needs target/keyboard/ (sh device/keyboard-build.sh glassdeck-receiver
# glassdeck-gpu), and glassdeck-mali-test is only built if it's there too.
set -eu
python=${PYTHON:-python3}
out=target/packages
mkdir -p "$out"

for pkg in glassdeck-probe glassdeck-backup glassdeck-restore-stock glassdeck-retry-mali glassdeck-screenshot; do
  "$python" device/build-ipk.py "device/packages/$pkg" -o "$out/$pkg.ipk"
done

if [ -f target/keyboard/glassdeck-mali-test ]; then
  stage=$out/stage/glassdeck-mali-test
  rm -rf "$stage"
  mkdir -p "$stage/data/usr/lib/glassdeck-mali-test"
  cp -r device/packages/glassdeck-mali-test/. "$stage/"
  cp target/keyboard/glassdeck-mali-test "$stage/data/usr/lib/glassdeck-mali-test/"
  # From native/glassdeck-shaderc/canvases.sh --test-data
  if ls target/canvas-mali/*.canvas.json >/dev/null 2>&1; then
    mkdir "$stage/data/usr/lib/glassdeck-mali-test/canvases"
    cp target/canvas-mali/*.canvas.json target/canvas-mali/*.rgb target/canvas-mali/*.luau target/canvas-decks/*.deck target/canvas-decks/gradient.shared "$stage/data/usr/lib/glassdeck-mali-test/canvases/"
  fi
  "$python" device/build-ipk.py "$stage" -o "$out/glassdeck-mali-test.ipk"
else
  echo "Skipped glassdeck-mali-test.ipk; run sh device/keyboard-build.sh glassdeck-mali-test to include it"
fi

for bin in glassdeck-receiver glassdeck-gpu; do
  [ -f "target/keyboard/$bin" ] || { echo "target/keyboard/$bin is missing; run sh device/keyboard-build.sh glassdeck-receiver glassdeck-gpu" >&2; exit 1; }
done
stage=$out/stage/glassdeck-bootstrap
rm -rf "$stage"
mkdir -p "$stage"
cp -r device/packages/glassdeck-bootstrap/. "$stage/"
cp target/keyboard/glassdeck-receiver target/keyboard/glassdeck-gpu "$stage/data/usr/lib/glassdeck/"
"$python" device/build-ipk.py "$stage" -o "$out/glassdeck-bootstrap.ipk"
