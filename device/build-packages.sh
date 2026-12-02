#!/bin/sh
# Builds the keyboard's .ipk packages into target/packages/. Run from the repo root:
# sh device/build-packages.sh
# The bootstrap also needs target/keyboard/ (sh device/keyboard-build.sh glassdeck-receiver
# glassdeck-gpu), and murrine-test and display-test are only built if they're there too.
set -eu
python=${PYTHON:-python3}
out=target/packages
mkdir -p "$out"

for pkg in glassdeck-probe glassdeck-backup glassdeck-restore-stock glassdeck-retry-murrine glassdeck-screenshot; do
  "$python" device/build-ipk.py "device/packages/$pkg" -o "$out/$pkg.ipk"
done

if [ -f target/keyboard/murrine-test ]; then
  stage=$out/stage/murrine-test
  rm -rf "$stage"
  mkdir -p "$stage/data/usr/lib/murrine-test"
  cp -r device/packages/murrine-test/. "$stage/"
  cp target/keyboard/murrine-test "$stage/data/usr/lib/murrine-test/"
  # From native/glassdeck-shaderc/canvases.sh --test-data
  if ls target/canvas-murrine/*.canvas.json >/dev/null 2>&1; then
    mkdir "$stage/data/usr/lib/murrine-test/canvases"
    cp target/canvas-murrine/*.canvas.json target/canvas-murrine/*.rgb target/canvas-murrine/*.luau target/canvas-boards/*.board target/canvas-boards/gradient.arm "$stage/data/usr/lib/murrine-test/canvases/"
  fi
  "$python" device/build-ipk.py "$stage" -o "$out/murrine-test.ipk"
else
  echo "Skipped murrine-test.ipk; run sh device/keyboard-build.sh murrine-test to include it"
fi

if [ -f target/keyboard/display-test ]; then
  stage=$out/stage/display-test
  rm -rf "$stage"
  mkdir -p "$stage/data/usr/lib/display-test"
  cp -r device/packages/display-test/. "$stage/"
  cp target/keyboard/display-test "$stage/data/usr/lib/display-test/"
  "$python" device/build-ipk.py "$stage" -o "$out/display-test.ipk"
else
  echo "Skipped display-test.ipk; run sh device/keyboard-build.sh display-test to include it"
fi

stage=$out/stage/display-test-on-screen
rm -rf "$stage"
mkdir -p "$stage/data/usr/lib/display-test-on-screen"
cp -r device/packages/display-test-on-screen/. "$stage/"
cp crates/display-test/clips/quarters.avc crates/display-test/clips/quarters.hevc "$stage/data/usr/lib/display-test-on-screen/"
"$python" device/build-ipk.py "$stage" -o "$out/display-test-on-screen.ipk"

commit=$(sh device/commit.sh)
for bin in glassdeck-receiver glassdeck-gpu; do
  [ -f "target/keyboard/$bin" ] && [ "$(cat "target/keyboard/$bin.commit" 2>/dev/null)" = "$commit" ] || { echo "target/keyboard/$bin isn't there, or isn't from $commit; run sh device/keyboard-build.sh glassdeck-receiver glassdeck-gpu" >&2; exit 1; }
done
stage=$out/stage/glassdeck-bootstrap
rm -rf "$stage"
mkdir -p "$stage"
cp -r device/packages/glassdeck-bootstrap/. "$stage/"
cp target/keyboard/glassdeck-receiver target/keyboard/glassdeck-gpu "$stage/data/usr/lib/glassdeck/"
"$python" device/build-ipk.py "$stage" -o "$out/glassdeck-bootstrap.ipk" --commit "$commit"
