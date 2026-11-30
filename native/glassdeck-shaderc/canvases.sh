#!/bin/sh
# Compiles every canvas in canvases/ for the keyboard's GPU into target/canvas-murrine, to check that they
# all do. Keeps going after one fails, then exits with 1. Run from the repo root (Git Bash or WSL), after
# run.sh has built the glassdeck-shaderc image: sh native/glassdeck-shaderc/canvases.sh [--test-data]
# --test-data also makes each one's board and draws it with GL, for murrine-test to run and
# compare with. It's Windows only, and uses the native glassdeck-shaderc.
set -eu
spirv=target/canvas-spirv
out=target/canvas-murrine
native=${GLASSDECK_NATIVE:-target/native}
export MSYS_NO_PATHCONV=1

mode=${1:-}
case "$mode" in
  "" | --test-data) ;;
  *)
    echo "usage: canvases.sh [--test-data]" >&2
    exit 1
    ;;
esac

rm -rf "$spirv" "$out"
mkdir -p "$spirv" "$out"
for source in canvases/*/canvas.slang; do
  cargo run -q --locked -p glassdeck-slang --example canvas_spirv -- "$native" "$(dirname "$source")" "$spirv"
done

repo=$(pwd -W 2>/dev/null || pwd)
docker run --rm --network none --cpus 4 -v "$repo/$spirv:/spirv:ro" -v "$repo/$out:/out" glassdeck-shaderc sh -c '
  failed=0
  for vertex in /spirv/*.vertex.spv; do
    name=$(basename "$vertex" .vertex.spv)
    if glassdeck-shaderc --vertex "$vertex:main" --fragment "/spirv/$name.fragment.spv:main" --out "/out/$name"; then
      echo "$name: $(wc -c <"/out/$name.frag.bin") bytes, $(sed -n "/\"fragment\"/,\$s/.*\"tls_bytes\": \([0-9]*\).*/\1/p" "/out/$name.json") of stack"
    else
      echo "$name: FAILED"
      failed=1
    fi
  done
  exit $failed'

if [ "$mode" = --test-data ]; then
  boards=target/canvas-boards
  rm -rf "$boards"
  mkdir -p "$boards"
  for source in canvases/*/canvas.slang; do
    name=$(basename "$(dirname "$source")")
    # Packing writes its types beside the sources, so it packs a copy.
    cp -r "canvases/$name" "$boards/$name"
    GLASSDECK_NATIVE=$native cargo run -q --locked -p glassdeck -- board "$boards/$name" --out "$boards/$name.board" >/dev/null
    cargo run -q --locked -p glassdeck-gpu --example canvas_frames -- "$boards/$name.board" "$out/$name"
  done
  # With no GPU code, so ARM's driver must draw it
  GLASSDECK_NATIVE=$native cargo run -q --locked -p glassdeck -- board "$boards/gradient" --arm-only --out "$boards/gradient.arm" >/dev/null
fi
