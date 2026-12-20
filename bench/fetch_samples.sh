#!/usr/bin/env bash
# Download the public image test suites used by bench/safety.py and bench/correctness.py, at pinned commits.
# Everything is DATA: it is extracted with Python's tarfile "data" filter (no absolute paths, no links), never executed,
# and kept in a directory outside the repository. Usage: bench/fetch_samples.sh DEST_DIR
set -euo pipefail
dest=${1:?usage: fetch_samples.sh DEST_DIR}
mkdir -p "$dest/dl" "$dest/src"
fetch() { # name repo sha
  local n=$1 r=$2 sha=$3
  [ -d "$dest/src/$n" ] && return 0
  mkdir -p "$dest/dl/$n" "$dest/src/$n"
  curl -fsSL --retry 3 -o "$dest/dl/$n/$n.tgz" "https://codeload.github.com/$r/tar.gz/$sha"
  python3 -I - "$dest/dl/$n/$n.tgz" "$dest/src/$n" <<'PY'
import sys, tarfile
with tarfile.open(sys.argv[1]) as t: t.extractall(sys.argv[2], filter='data')
PY
}
# name  github repo  pinned commit
fetch Pillow           python-pillow/Pillow            5c3205589bea62291698c760e7d12bbf12392897   # tests/images: regression files and oss-fuzz reproducers
fetch libjpeg-turbo    libjpeg-turbo/libjpeg-turbo     a09e1684e478f24a7d37b2413e4e4367b0157541   # testimages
fetch libpng           pnggroup/libpng                 ee7100989ae8d66b35ba400ee489d9cfb8d72dc2   # contrib and test PNGs
fetch libwebp-test-data webmproject/libwebp-test-data  06ddd96e276c2c638a72d39d3c0f340afd61978c   # official libwebp test vectors
fetch corkami          corkami/pocs                    6d277c83efdceb6916ee8c6efe6ff0639cc6193f   # odd and polyglot image files (research PoCs)
# PngSuite by Willem van Schaik (includes the intentionally corrupt x*.png files)
if [ ! -d "$dest/src/PngSuite" ]; then
  mkdir -p "$dest/dl/PngSuite" "$dest/src/PngSuite"
  curl -fsSL --retry 3 -o "$dest/dl/PngSuite/ps.tgz" http://www.schaik.com/pngsuite/PngSuite-2017jul19.tgz
  python3 -I - "$dest/dl/PngSuite/ps.tgz" "$dest/src/PngSuite" <<'PY'
import sys, tarfile
with tarfile.open(sys.argv[1]) as t: t.extractall(sys.argv[2], filter='data')
PY
fi
# Collect image-like files (by extension), de-duplicated by content, into dest/corpus/<source>/ and write a manifest.
python3 -I "$(dirname "$0")/collect_samples.py" "$dest"
