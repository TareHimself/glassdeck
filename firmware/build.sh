#!/bin/sh
# Builds firmware/target/thumbv6m-none-eabi/release/glassdeck-scanner.uf2 in Docker.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
export MSYS_NO_PATHCONV=1
mount=$(cd "$here/.." && (pwd -W 2>/dev/null || pwd))
# The build reports the commit it came from; "-changed" if the firmware's code had uncommitted edits.
commit=$(git -C "$mount" rev-parse --short=7 HEAD)
if [ -n "$(git -C "$mount" status --porcelain -- firmware crates/glassdeck-scanner-dsp crates/glassdeck-scanner-proto crates/glassdeck-scanner-usb)" ]; then
  commit="$commit-changed"
fi
docker build -q -t glassdeck-firmware-build "$mount/firmware" >/dev/null
docker run --rm -v "$mount:/work" -v glassdeck-firmware-cargo:/usr/local/cargo/registry \
  -e GLASSDECK_COMMIT="$commit" -w /work/firmware glassdeck-firmware-build sh -c '
    cargo build --release "$@" &&
    elf2uf2-rs target/thumbv6m-none-eabi/release/glassdeck-scanner target/thumbv6m-none-eabi/release/glassdeck-scanner.uf2 &&
    "$(rustc --print sysroot)"/lib/rustlib/x86_64-unknown-linux-gnu/bin/llvm-size target/thumbv6m-none-eabi/release/glassdeck-scanner' sh "$@"
