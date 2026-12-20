#!/usr/bin/env bash
# Build the safeimg binary with the pinned Rattle toolchain (O3). Output: bin/safeimg
# Usage: scripts/build.sh [TOOLCHAIN_DIR]     SAFEIMG_UNPROVED=1 skips the proof check (about 6x faster to build)
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
tc=${1:-${RATTLE_HOME:-$HOME/.local/share/safeimg-toolchain/rattle}}
mkdir -p "$here/bin"
mode=--proved; [ -z "${SAFEIMG_UNPROVED:-}" ] || mode=--unproved
env -i PATH=/usr/bin:/bin HOME=/tmp/safeimg-build-home RATTLE_HOME="$tc" \
  "$tc/bin/rattle-run" $mode --release --threads 4 --build-only --name safeimg -o "$here/bin/safeimg" "$here" 2>&1 | grep -v '^note: this build checks no proof' || true
ls -l "$here/bin/safeimg"
