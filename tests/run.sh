#!/usr/bin/env bash
# Regression tests for the CLI: decisions, exit codes, limits, metadata stripping. Usage: tests/run.sh [path/to/safeimg]
set -u
here=$(cd "$(dirname "$0")" && pwd); P=${1:-$here/../bin/safeimg}; F=$here/fixtures
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT; cd "$tmp"
pass=0; fail=0
# t NAME EXPECTED_EXIT "needle" ARGS...   (stdout+stderr must contain needle)
t() {
  local name=$1 want=$2 needle=$3; shift 3
  out=$("$P" "$@" 2>&1); rc=$?
  if [ "$rc" = "$want" ] && { [ -z "$needle" ] || printf '%s' "$out" | grep -qF -- "$needle"; }; then pass=$((pass+1)); else fail=$((fail+1)); echo "FAIL $name (exit $rc, wanted $want, needle: $needle)"; echo "$out" | head -5; fi
}
# n NAME "needle" ARGS...   (output must NOT contain needle)
n() {
  local name=$1 needle=$2; shift 2
  out=$("$P" "$@" 2>&1)
  if printf '%s' "$out" | grep -qF -- "$needle"; then fail=$((fail+1)); echo "FAIL $name (found: $needle)"; else pass=$((pass+1)); fi
}
t "version"            0 "safeimg 0."            version
t "help"               0 "untrusted images in"   --help
t "no args"            2 "usage:"
t "no output"          2 "no output"             $F/plain.png
t "unknown option"     2 "unknown option"        $F/plain.png -o o.png --nope
# formats decode and re-encode
for f in plain.png alpha.png palette.png plain.jpg progressive.jpg gray.jpg cmyk.jpg plain.gif anim.gif plain.bmp lossless.webp orient6.jpg; do
  t "convert $f"       0 "re-encoded"            $F/$f -o out_$f.png
  t "to jpeg $f"       0 "re-encoded"            $F/$f -o out_$f.jpg --quality 80
  t "recheck $f"       0 "clean:"                check out_$f.png
done
# check reports
t "gps found"          0 "exif.gps: location 48.858"      check $F/photo_gps.jpg
t "serial found"       0 "exif.body_serial: SN-1234567"   check $F/photo_gps.jpg
t "comment found"      0 "secret comment"                 check $F/photo_gps.jpg
t "json fields"        0 '"privacy":["device_info","personal_name","timestamp","camera_serial","gps_location","comment_text"]' check $F/photo_gps.jpg --json
t "png text found"     0 'png.text: keyword "Comment"'    check $F/text_chunks.png
t "ext mismatch"       0 "extension mismatch"             check $F/fake.png
t "mismatch json"      0 '"detected_format":"jpeg","extension":"png","extension_matches":false' check $F/fake.png --json
t "trailing zeros"     0 "trailing data: 100 bytes"       check $F/trailing_zeros.png
t "clean file"         0 "clean:"                         check $F/plain.jpg
# stripping: nothing survives in the output
t "strip gps"          0 "re-encoded"                     $F/photo_gps.jpg -o stripped.jpg
n "no gps left"        "metadata"                         check stripped.jpg
n "no exif left png"   "metadata"                         check out_photo_gps.jpg.png
t "strip png text"     0 "stripped 2 metadata"            $F/text_chunks.png -o s.png
n "no text left"       "metadata"                         check s.png
t "drop trailing"      0 "dropped 100 trailing bytes"     $F/trailing_zeros.png -o tz.png
n "trailing gone"      "trailing"                         check tz.png
# orientation applied: 160x120 with orientation 6 becomes 120x160
t "orientation"        0 "160x120 -> 120x160"             $F/orient6.jpg -o o6.png
t "keep orientation"   0 "160x120 -> 160x120"             $F/orient6.jpg -o o6k.png --keep-orientation
# resize
t "max-side"           0 "160x120 -> 80x60"               $F/plain.png -o r.png --max-side 80
t "no enlarge"         0 "160x120 -> 160x120"             $F/plain.png -o r2.png --max-side 1000
t "size box"           0 "160x120 -> 50x38"               $F/plain.png -o r3.png --size 50x50
t "area filter"        0 "160x120 -> 40x30"               $F/plain.jpg -o r4.png --max-side 40 --filter area
# polyglots and format confusion are rejected
t "zip polyglot"       1 "polyglot"                       $F/jpeg_plus_zip.jpg -o p.png
t "php polyglot"       1 "php signature"                  $F/jpeg_plus_php.jpg -o p.png
t "html polyglot"      1 "html signature"                 $F/png_plus_html.png -o p.png
t "comment script"     1 "javascript signature"           $F/jpeg_comment_script.jpg -o p.png
t "allow polyglot"     0 "re-encoded"                     $F/jpeg_plus_php.jpg -o p2.png --allow-polyglot
t "svg refused"        1 "SVG"                            $F/svg_named.png -o p.png
t "polyglot json"      1 '"decision":"rejected"'          check $F/jpeg_plus_zip.jpg --json
[ -e p.png ] && { fail=$((fail+1)); echo "FAIL a rejected file produced an output"; } || pass=$((pass+1))
# bombs and limits: refused fast, no crash
t "bomb 100k"          1 "too_large"                      $F/bomb_100kx100k.png -o b.png
t "bomb 900MP"         1 "too_many_pixels"                $F/bomb_30kx30k.png -o b.png
t "bomb jpeg"          1 "too_large"                      $F/bomb_65535.jpg -o b.png
t "zlib bomb"          1 "exceeds the expected size"      $F/zlib_bomb.png -o b.png
t "frames limit"       1 "too_many_frames"                $F/many_frames.gif -o b.png
t "max-pixels"         1 "too_many_pixels"                $F/plain.png -o b.png --max-pixels 1000
t "max-bytes"          1 "too_large"                      $F/plain.png -o b.png --max-bytes 100
t "max-dim"            1 "too_large"                      $F/plain.png -o b.png --max-dim 100
# damaged files
t "truncated png"      1 "truncated"                      $F/truncated.png -o b.png
t "truncated jpeg"     1 "truncated"                      $F/truncated.jpg -o b.png
t "bad crc"            1 "bad_crc"                        $F/bad_crc.png -o b.png
t "lenient jpeg"       0 "re-encoded"                     $F/truncated.jpg -o len.png --lenient
t "lossy webp"         1 "unsupported_format"             $F/lossy.webp -o b.png
t "not an image"       1 "unsupported_format"             $here/run.sh -o b.png
t "missing file"       1 "cannot read"                    $F/nope.png -o b.png
t "device file"        1 "not a regular file"             /dev/zero -o b.png
t "stdin"              0 "re-encoded"                     - -o stdin.png --max-side 32 < $F/plain.jpg
# animated GIF: first frame by default, all frames on request
t "gif first frame"    0 "re-encoded"                     $F/anim.gif -o g.png
[ -e g.png ] && [ ! -e g-000.png ] && pass=$((pass+1)) || { fail=$((fail+1)); echo "FAIL gif first frame only"; }
t "gif all frames"     0 "g2-002.png"                     $F/anim.gif -o g2.png --all-frames
# batch
mkdir -p in sub; cp $F/plain.png $F/plain.jpg $F/jpeg_plus_php.jpg $F/photo_gps.jpg in/
t "batch"              1 "3 cleaned, 1 rejected"          batch in -o outdir --max-side 64
[ -e outdir/plain.png ] && [ -e outdir/photo_gps.jpg ] && pass=$((pass+1)) || { fail=$((fail+1)); echo "FAIL batch outputs"; }
t "batch json"         1 '"decision":"rejected"'          batch in -o outdir2 --json
# json output of a conversion
t "convert json"       0 '"output":[{"path":"j.png","format":"png","width":80,"height":60' $F/plain.png -o j.png --max-side 80 --json
# mcp
printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' '{"jsonrpc":"2.0","id":2,"method":"tools/list"}' \
  "{\"jsonrpc\":\"2.0\",\"id\":3,\"method\":\"tools/call\",\"params\":{\"name\":\"safeimg_check\",\"arguments\":{\"path\":\"$F/photo_gps.jpg\"}}}" \
  "{\"jsonrpc\":\"2.0\",\"id\":4,\"method\":\"tools/call\",\"params\":{\"name\":\"safeimg_clean\",\"arguments\":{\"path\":\"$F/photo_gps.jpg\",\"output\":\"m.png\",\"max_side\":50}}}" \
  "{\"jsonrpc\":\"2.0\",\"id\":5,\"method\":\"tools/call\",\"params\":{\"name\":\"safeimg_clean\",\"arguments\":{\"path\":\"$F/jpeg_plus_zip.jpg\",\"output\":\"m2.png\"}}}" | "$P" mcp > mcp.out
for needle in '"name":"safeimg"' 'safeimg_clean' 'gps_location' '\"width\":' '"isError":false' 'rejected: polyglot'; do
  grep -qF -- "$needle" mcp.out && pass=$((pass+1)) || { fail=$((fail+1)); echo "FAIL mcp: $needle"; }
done
[ -e m.png ] && [ ! -e m2.png ] && pass=$((pass+1)) || { fail=$((fail+1)); echo "FAIL mcp outputs"; }
echo "passed $pass, failed $fail"
[ "$fail" = 0 ]
