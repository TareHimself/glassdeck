#!/bin/sh
# Prints the commit that's checked out, with -changed on the end if any file is new or changed.
set -eu
commit=$(git rev-parse --short=12 HEAD)
changes=$(git status --porcelain -- . ':!.claude')
[ -z "$changes" ] || commit=$commit-changed
echo "$commit"
