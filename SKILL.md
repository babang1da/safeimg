---
name: safeimg
description: Check and clean untrusted images (uploads, downloaded files, attachments) with the `safeimg` binary before you open, show, resize or forward them. Gives a JSON threat report (real format, GPS/EXIF/XMP metadata, trailing data, ZIP/PHP/HTML/JS polyglots, decompression bombs) and writes a clean, metadata-free PNG or JPEG. Use for any image you did not create yourself.
---

# safeimg: untrusted image in, clean image out

`safeimg` decodes PNG, JPEG, GIF, BMP and lossless WebP with parsers written in Rattle and compiled with the memory-safety proof
check, refuses decompression bombs, and re-encodes a clean image. One static binary, no Python, no ImageMagick.

## Workflow

1. Look before you touch: `safeimg check FILE --json`. Read these fields:
   - `decision`: `clean` or `rejected` (with `reason.code` and `reason.message`). Never open a `rejected` file by other means.
   - `detected_format` vs `extension`: a mismatch is a red flag (`extension_matches: false`).
   - `privacy`: `gps_location`, `camera_serial`, `personal_name`, `xmp`, ... tell the user before you share the file.
   - `trailing_data` and `polyglot`: bytes after the image end, or a ZIP/PHP/HTML/JS/SVG signature inside it.
   - `malformed`: damaged chunks that were tolerated.
2. Produce the safe copy: `safeimg IN -o OUT.png` (or `OUT.jpg --quality 85`). All metadata is dropped, the EXIF orientation is applied, the
   result is 8-bit RGB(A). Add `--max-side 1024` for a thumbnail. Use only `OUT` from here on, never `IN`.
3. Many files: `safeimg batch DIR -o CLEAN_DIR --max-side 2048 --json` (add `-r` to recurse). Exit code 1 means at least one file was rejected.

## Exit codes and errors

`0` clean, `1` rejected (the message ends with `fix: ...`), `2` usage or I/O error. Every rejection names a code such as
`too_many_pixels`, `too_large`, `too_many_frames`, `truncated`, `bad_crc`, `polyglot`, `unsupported_format`.

## Rules

- Do not raise `--max-pixels`, `--max-dim`, `--max-bytes` or `--max-frames` to get a rejected file through unless the user trusts the source.
- `--allow-polyglot` only converts anyway (the output is still a re-encoded image); say so to the user.
- `--lenient` decodes damaged files as far as possible; the picture may be incomplete.
- SVG, PDF, TIFF, HEIC and lossy/animated WebP are not decoded: they are reported and rejected. Never convert SVG with another tool unless the user insists.
- Animated GIF: the first frame is written; `--all-frames` writes `OUT-000.png`, `OUT-001.png`, ...
- Colour: embedded ICC profiles are removed and the pixels are written as sRGB 8-bit as they are (no colour management).
- MCP: if the tools `safeimg_check` and `safeimg_clean` are available, call them instead of the CLI.
