#!/bin/sh
# Compiles native/glassdeck-shaderc/shaders for the keyboard's GPU into compiled/ beside it: Slang to
# SPIR-V here, with silo's slangc, then SPIR-V to Mali code in Docker.
# Run from the repo root (Git Bash or WSL): sh native/glassdeck-shaderc/run.sh [--check]
# --check compiles into the container instead, and fails if that differs from compiled/.
set -eu
image=glassdeck-shaderc
tool=native/glassdeck-shaderc
spirv=target/shaderc-spirv
native=${GLASSDECK_NATIVE:-target/native}
export MSYS_NO_PATHCONV=1

mode=${1:-}
case "$mode" in
  "" | --check) ;;
  *)
    echo "usage: run.sh [--check]" >&2
    exit 1
    ;;
esac

slangc=$native/slangc
[ -f "$slangc" ] || slangc=$native/slangc.exe
[ -f "$slangc" ] || { echo "no slangc in $native; run: cd native && uv run python build.py" >&2; exit 1; }

# Warning 41012 is Slang widening its profile. glassdeck-shaderc checks the capabilities itself.
rm -rf "$spirv"
mkdir -p "$spirv"
for source in "$tool"/shaders/*.slang; do
  name=$(basename "$source" .slang)
  for entry in vertexMain:vertex fragmentMain:fragment; do
    "$slangc" "$source" -entry "${entry%:*}" -stage "${entry#*:}" \
      -target spirv -profile spirv_1_5 -fvk-use-entrypoint-name -fvk-use-scalar-layout \
      -warnings-as-errors all -warnings-disable 41012 -o "$spirv/$name.${entry#*:}.spv"
  done
done

repo=$(pwd -W 2>/dev/null || pwd)
docker build -q -t "$image" "$tool" >/dev/null
if [ "$mode" = --check ]; then
  docker run --rm --network none --cpus 10 \
    -v "$repo/$spirv:/spirv:ro" -v "$repo/$tool/compiled:/compiled:ro" \
    "$image" sh -c 'mkdir /fresh && sh /usr/local/bin/build-shaders /spirv /fresh && diff -r /fresh /compiled'
  echo "compiled/ is up to date"
else
  mkdir -p "$tool/compiled"
  docker run --rm --network none --cpus 10 \
    -v "$repo/$spirv:/spirv:ro" -v "$repo/$tool/compiled:/compiled" \
    "$image" sh /usr/local/bin/build-shaders /spirv /compiled
fi
