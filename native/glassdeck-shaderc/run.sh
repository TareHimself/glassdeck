#!/bin/sh
# Compiles native/glassdeck-shaderc/shaders for the keyboard's GPU, in Docker, into compiled/ beside it.
# Run from the repo root (Git Bash or WSL): sh native/glassdeck-shaderc/run.sh [--check]
# --check compiles into the container instead, and fails if that differs from compiled/.
set -eu
image=glassdeck-shaderc
tool=native/glassdeck-shaderc
export MSYS_NO_PATHCONV=1

repo=$(pwd -W 2>/dev/null || pwd)
docker build -q -t "$image" "$tool" >/dev/null

case "${1:-}" in
  "")
    mkdir -p "$tool/compiled"
    docker run --rm --network none --cpus 10 \
      -v "$repo/$tool/shaders:/shaders:ro" -v "$repo/$tool/compiled:/compiled" \
      "$image" sh /usr/local/bin/build-shaders /shaders /compiled
    ;;
  --check)
    docker run --rm --network none --cpus 10 \
      -v "$repo/$tool/shaders:/shaders:ro" -v "$repo/$tool/compiled:/compiled:ro" \
      "$image" sh -c 'mkdir /fresh && sh /usr/local/bin/build-shaders /shaders /fresh && diff -r /fresh /compiled'
    echo "compiled/ is up to date"
    ;;
  *)
    echo "usage: run.sh [--check]" >&2
    exit 1
    ;;
esac
