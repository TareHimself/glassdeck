#!/bin/sh
# Builds keyboard programs for the stock keyboard's glibc 2.36, in Docker. Run from the repo root (Git
# Bash or WSL): sh device/keyboard-build.sh [crate ...]. Binaries land in target/keyboard/.
#
# The image builds Rockchip MPP to link against. libstdc++ is linked statically, because the keyboard
# doesn't ship it. Symbol tables are stripped: nothing on the keyboard prints backtraces, and a panic's
# file and line don't need them.
set -eu
image=glassdeck-keyboard-build
export MSYS_NO_PATHCONV=1

[ $# -gt 0 ] || set -- glassdeck-receiver glassdeck-gpu

docker build -q -t "$image" -f device/keyboard.Dockerfile device >/dev/null
repo=$(pwd -W 2>/dev/null || pwd)
packages=""
copies=""
for crate in "$@"; do
  packages="$packages -p $crate"
  copies="$copies /target/aarch64-unknown-linux-gnu/release/$crate"
done
mkdir -p target/keyboard
for crate in "$@"; do rm -f "target/keyboard/$crate.commit"; done
commit=$(sh device/commit.sh)
docker run --rm \
  -v "$repo:/src" \
  -v glassdeck-keyboard-cargo:/usr/local/cargo/registry -v glassdeck-keyboard-target:/target \
  -e CARGO_PROFILE_RELEASE_STRIP=symbols \
  -w /src "$image" \
  sh -c "cargo build --release --target aarch64-unknown-linux-gnu $packages && cp $copies /src/target/keyboard/"
for crate in "$@"; do
  echo "$commit" > "target/keyboard/$crate.commit"
  echo "target/keyboard/$crate"
done
