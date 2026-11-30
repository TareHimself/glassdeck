#!/bin/sh
# Builds everything for the keyboard and updates it. Run from the repo root (Git Bash or WSL):
# sh device/update-keyboard.sh [options for glassdeck keyboard update]
set -eu
sh device/keyboard-build.sh glassdeck-receiver glassdeck-gpu
sh device/build-packages.sh
cargo run -p glassdeck -- keyboard update "$@"
