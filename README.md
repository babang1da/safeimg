# safeimg: untrusted images in, clean images out. A memory-safe image sanitizer and thumbnailer in one 1 MB binary

![Demo: safeimg reports GPS location and a camera serial in a JPEG, writes a clean PNG, and refuses a JPEG with a PHP script appended and a 900-megapixel PNG bomb](docs/demo/demo.gif)

[![CI](https://github.com/babang1da/safeimg/actions/workflows/ci.yml/badge.svg)](https://github.com/babang1da/safeimg/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/license-MIT-blue.svg)](LICENSE)
[![Release](https://img.shields.io/github/v/release/babang1da/safeimg)](https://github.com/babang1da/safeimg/releases/latest)
[![Written in Rattle](https://img.shields.io/badge/written%20in-Rattle-orange)](https://github.com/anthropics/rattle)
[![Built with --proved](https://img.shields.io/badge/built%20with-%E2%80%94proved-brightgreen)](#what-proved-means-and-what-it-does-not)
[![MCP server](https://img.shields.io/badge/MCP-server-8a2be2)](#for-ai-agents)

**safeimg decodes untrusted images with parsers that were compiled under Rattle's memory-safety proof check, refuses decompression bombs,
and re-encodes a clean PNG or JPEG.** One static binary (0.93 MB, no Python, no libpng, no libjpeg, no ImageMagick, no libwebp), for upload
pipelines and for AI agents that download images. It reads PNG, JPEG (baseline and progressive, CMYK), GIF, BMP and lossless WebP; strips all metadata
(EXIF GPS location, camera serial, XMP, comments); applies the EXIF orientation; converts to 8-bit sRGB; resizes with Lanczos or area filtering; and writes
a `--json` **threat report** per file: real format by magic bytes versus extension, metadata found, trailing data after the image end, ZIP/PHP/HTML/JS/SVG
polyglot signs, malformed chunks, and the decision (`clean`, or `rejected` and why). It ships an **MCP server** and a Claude Code skill.

Why it exists: image upload endpoints and agents that fetch images usually hand untrusted bytes to ImageMagick, libvips, libwebp or Pillow, big C code bases with a long
history of memory-corruption bugs (ImageTragick, CVE-2016-3714, and libwebp's CVE-2023-4863 in the Huffman table builder, exploited in the wild, are two famous cases).
safeimg removes that class of bug from the decoder instead of patching it again: the whole program is written in a language whose compiler can prove memory safety, and the build fails
if that proof does not go through. Read [what "proved" means](#what-proved-means-and-what-it-does-not) before you rely on it. It is a research-preview toolchain, not an audit.

```console
$ safeimg check photo_gps.jpg
clean: photo_gps.jpg  jpeg 160x120
  metadata exif.make: ACME
  metadata exif.model: Cam 9000
  metadata exif.artist: Jane Photographer
  metadata exif.body_serial: SN-1234567
  metadata exif.gps: location 48.85822,2.29450
  metadata comment: JPEG comment: "secret comment" (14 bytes)
$ safeimg photo_gps.jpg -o clean.jpg --max-side 100 --quality 85
photo_gps.jpg -> clean.jpg  jpeg 160x120 -> 75x100, stripped 9 metadata item(s), re-encoded, 2.5 KB, 2 ms
$ safeimg jpeg_plus_php.jpg -o a.png
rejected: jpeg_plus_php.jpg: php signature at offset 5515 (trailing) (polyglot); fix: treat the file as hostile; --allow-polyglot re-encodes it anyway
$ safeimg bomb_30kx30k.png -o a.png
rejected: bomb_30kx30k.png: 30000x30000 = 900000000 pixels exceeds the limit 40000000 (too_many_pixels); fix: raise --max-pixels / --max-dim / --max-bytes only if you trust the source
```

(The files are the synthetic fixtures in [tests/fixtures](tests/fixtures); the 75x100 result is the 160x120 picture with its EXIF orientation applied.)

## Install: paste this to your agent

> Install safeimg with `curl -fsSL https://raw.githubusercontent.com/babang1da/safeimg/main/install.sh | sh`, then run `safeimg check` on every image I did not create myself before you open it, and use `safeimg IN -o OUT.png` to get a clean copy.

`install.sh` downloads the release binary, verifies its SHA-256, installs it to `~/.local/bin`, and adds the skill to `~/.claude/skills/safeimg`
(`SAFEIMG_MCP=1` also runs `claude mcp add safeimg -- safeimg mcp`). Native Linux x86-64 (a Rattle limit); Docker or WSL everywhere else.
Build from source: [docs/TOOLCHAIN.md](docs/TOOLCHAIN.md).

```sh
docker run --rm -v "$PWD":/work -w /work ghcr.io/babang1da/safeimg photo.jpg -o clean.png --max-side 1024
claude mcp add safeimg -- docker run -i --rm -v "$PWD":/work -w /work ghcr.io/babang1da/safeimg mcp
```

## Use

```text
safeimg IN -o OUT.png|OUT.jpg [options]     clean one file (IN or OUT may be - for stdin / stdout)
safeimg check IN... [--json]                threat report only, writes nothing
safeimg batch DIR -o OUTDIR [-r]            clean every image in a directory (JPEG in, JPEG out; everything else PNG)
safeimg mcp                                 MCP server on stdio
```

| Option | Meaning |
|---|---|
| `--max-side N`, `--size WxH` | shrink to fit (never enlarges) |
| `--filter lanczos\|area\|bilinear\|nearest` | resampling, default Lanczos-3 |
| `--quality Q`, `--444` | JPEG output quality (default 85) and no chroma subsampling |
| `--bg RRGGBB` | background for transparent pixels when the output is JPEG |
| `--keep-orientation` | do not apply the EXIF orientation |
| `--all-frames` | write every GIF frame as `OUT-000.png`, `OUT-001.png`, ... |
| `--exact` | JPEG: decode at full size before shrinking (slower; closest to a plain Lanczos resample) |
| `--lenient` | decode damaged or truncated files as far as possible instead of rejecting |
| `--allow-polyglot` | convert even when ZIP/PHP/HTML/JS/SVG signatures are found (the output is still a re-encoded image) |
| `--json` | machine-readable report on stdout |

Exit code: `0` clean, `1` rejected (the message ends with `fix: ...`), `2` usage or I/O error.

## What the threat report says

`safeimg check photo.jpg --json` (trimmed):

```json
{
  "file": "photo.jpg", "bytes": 5171, "detected_format": "jpeg", "extension": "jpg", "extension_matches": true,
  "width": 160, "height": 120, "frames": 1, "color": "ycbcr", "bit_depth": 8, "orientation": 6,
  "metadata": [
    {"kind": "exif.make", "detail": "ACME"},
    {"kind": "exif.body_serial", "detail": "SN-1234567"},
    {"kind": "exif.gps", "detail": "location 48.85822,2.29450"},
    {"kind": "comment", "detail": "JPEG comment: \"secret comment\" (14 bytes)"}
  ],
  "privacy": ["device_info", "personal_name", "timestamp", "camera_serial", "gps_location", "comment_text"],
  "icc_profile": {"description": "Display P3", "action": "converted to sRGB"},
  "malformed": [], "trailing_data": null, "polyglot": [],
  "decision": "clean", "actions": ["strip 9 metadata item(s)", "re-encode pixels"]
}
```

A rejected file has `"decision": "rejected"` and `"reason": {"code": ..., "message": ...}`. Codes: `too_many_pixels`, `too_large`, `too_many_frames`, `truncated`, `bad_crc`,
`corrupt`, `polyglot`, `unsupported_format`, `unsupported`, `bad_*`. A file with data after the image end shows `trailing_data` (offset, bytes, and what it looks like:
`zip`, `pdf`, `jpeg`, `html`, `text`, `padding`, `binary`). Polyglot signs are searched in metadata segments, comments and trailing data, not inside compressed pixels.

## Limits against decompression bombs

All limits are checked **before** anything big is allocated, from the header alone, and again while decoding (a zlib stream may never inflate past what the header promises).

| Limit | Default | Option |
|---|---|---|
| pixels per image (all GIF frames together) | 40,000,000 | `--max-pixels` |
| width or height | 32,768 | `--max-dim` |
| input size | 128 MiB | `--max-bytes` |
| GIF frames | 500 | `--max-frames` |

Measured peak memory at the default limits (40-megapixel inputs, `bench/memory.py`): at most about 0.7 GB for a full-size conversion, 0.15 to 0.36 GB when the result is shrunk; a refused bomb uses 29 MB. A refusal is an exit code and a message, never an out-of-memory kill.

<!--memory-->
<!--/memory-->

## For AI agents

`safeimg mcp` is an MCP server (stdio) with two tools: `safeimg_check` (the report) and `safeimg_clean` (write a clean copy). [SKILL.md](SKILL.md) teaches Claude Code the workflow:
check, read `decision`, `privacy` and `polyglot`, work only with the cleaned copy, never raise the limits to push a rejected file through.

## What "proved" means, and what it does not

`scripts/build.sh` runs `rattle-run --proved --release`. The Rattle compiler then checks the **whole program** (every decoder, the encoders, the CLI and the MCP server) and only produces a binary if it
gets a verdict: a machine-checked memory-safety result relative to Rattle's x86-64 Linux model. `scripts/proof-negative.sh` shows that the check is real: a program that reads out of bounds through a raw pointer is refused.
Nothing here uses FFI, `unsafe` or C code (those drop the proof).

On top of that, 29 small functions carry `#[never_panics]` contracts that the prover discharged: the bit readers of the DEFLATE, JPEG and WebP decoders (`refill`, `take`/`get`), every
fixed-offset integer reader, the JPEG sign-extension, the BMP bit-mask extraction (the function in which fuzzing found an arithmetic overflow), the PNG Paeth predictor and bit-depth scaling, the WebP
pixel arithmetic, `fit()` and the dimension check (`Limits::dims_verdict`). For those, "cannot panic for any input" is a theorem, not a test result.

What it does **not** mean:

- It does not prove the decoders correct. Correctness is established by the tests and benchmarks below (bit-identical output to libjpeg-turbo, libwebp and Pillow's PNG/GIF/BMP decoders on 330 files), not by proof.
- It does not prove the absence of **panics** outside those small functions. In Rattle an out-of-bounds index or an arithmetic overflow aborts the process (`Illegal instruction`). That is safe (no memory is corrupted) but it is a denial of service on a hostile file.
  The decoders are therefore fuzzed, and any panic is treated as a bug ([docs/FUZZING.md](docs/FUZZING.md)).
- Rattle is a research preview, "not security audited", and the compiler here is an unofficial prebuilt binary that was checked against a second independent build ([docs/TOOLCHAIN.md](docs/TOOLCHAIN.md)). The proof is only as good as the compiler and its x86-64 model.
- Re-encoding removes what the image *format* can carry. It does not detect a picture that is itself misleading, or steganography inside the pixels.

## Fuzzing

Mutation fuzzing with format-aware mutations (4 workers, 3 GB address-space limit per run, 30 s timeout; see [docs/FUZZING.md](docs/FUZZING.md)).
The last run was **2 hours on the published v0.1.0 release binary: 2,008,944 runs, 0 crashes, 0 panics, 0 timeouts** (corpus: the fixtures, the 330-file test set, PngSuite, libwebp test vectors and corkami files).
Earlier builds found exactly one panic (a BMP bit-mask overflow, fixed before v0.1.0; about 758,000 runs on those builds). There were also zero crashes, panics or timeouts on the ~1,700 public regression files.
Fuzzing cannot prove the absence of panics, only fail to find them.

## Benchmarks

Everything below is reproducible with the scripts in [bench/](bench/README.md). The host is a shared 8-core x86-64 server, so timing numbers carry noise; CPU time is the headline.

### Correctness: same pixels as libjpeg-turbo, libwebp and Pillow's PNG/GIF/BMP decoders

safeimg decodes 330 files (a fresh test set: Pillow/libjpeg-turbo re-encodes of 62 public photos in every JPEG mode, plus PNG, GIF, BMP and lossless WebP variants) and the result is compared with
Pillow 13.0.0 (libjpeg-turbo 3.2.0, libwebp 1.6.0, zlib-ng 2.3.3, and Pillow's own PNG, GIF and BMP decoders) pixel by pixel (`bench/correctness.py`).

<!--correctness-->
<!--/correctness-->

The decoders also match Pillow on the 176 files of PngSuite and on 44 lossless WebP files from the Pillow and libwebp test sets. Files that safeimg rejects on purpose (a PNG with a bad CRC, truncated files)
are the only differences. Decoding to the same pixels is exact only for decoding at full size; the DCT-scaled decode used for thumbnails is a different (and common) algorithm and is measured separately.

### Thumbnails: how close, and how fast

Task: 1024 px longest side over 62 Wikimedia Commons featured pictures (2400 to 3840 px wide, `bench/fetch_photos.py`), one thread each.
Reference for agreement: a plain full-size Lanczos-3 resample of the Pillow decode. All outputs are PNG for the agreement table, JPEG q85 for the speed table (`bench/thumbs.py`, `bench/speed.py`).

<!--thumbs-->
<!--/thumbs-->

<!--speed-->
<!--/speed-->

How to read this honestly: **safeimg is about 3x slower than Pillow and 3.6x slower than libvips on this job, and about 1.7x faster than ImageMagick** (single thread each).
It is a one-file, no-SIMD, memory-safe implementation; libjpeg-turbo and libvips use hand-written SIMD. The speed goal was "comparable", and this is the same order of magnitude, not parity:
a 12-megapixel photo takes roughly half a second. The default mode pre-scales JPEGs in the DCT domain (the idea behind libvips' shrink-on-load and Pillow's `draft`) and then runs Lanczos; its agreement
with a plain Lanczos resample (45.8 dB on average) is in the range of libvips (47.2) and ImageMagick (42.3). `--exact` skips the pre-scaling and reproduces the plain Lanczos result (87.6 dB) at 1.4x the time.
CLI rows include process start; the Pillow and libvips rows are in-process library calls. ImageMagick runs with `OMP_NUM_THREADS=1`. The benchmark ran with the fuzzer paused on a host that was otherwise shared. All timings are on O3 builds.

### Safety: malformed and hostile samples

About 1,700 public regression and fuzzer-found files: PngSuite (including the intentionally corrupt `x*.png`), the Pillow test images (many are oss-fuzz crash reproducers and bad-header files for many formats),
libjpeg-turbo and libpng test images, the libwebp test vectors, corkami's odd-image PoCs, plus this repository's synthetic fixtures (decompression bombs, polyglots, ImageTragick-shaped text). Each file runs through
`check`, a conversion, and a lenient conversion, with a 30 s timeout and a 2 GB address-space limit (`bench/safety.py`). The files are data: they are never executed.

<!--safety-->
<!--/safety-->

"Rejected" is the intended outcome for hostile or unsupported input. I make no claim about how other tools behave on these files: I did not run them.

## Limits, honestly

- Linux x86-64 binary (a Rattle limit); Docker on other platforms.
- Decodes PNG, JPEG (8-bit Huffman, baseline/extended/progressive, 1/3/4 components), GIF, BMP and **lossless** WebP. **Not decoded** (reported and rejected): lossy and animated WebP, TIFF, HEIC/AVIF, JPEG 2000, SVG, PDF, 12-bit and arithmetic-coded JPEG, lossless JPEG.
- Output is PNG or baseline JPEG, 8-bit. Animated formats give the first frame (or `--all-frames` as separate files), not an animation.
- Colour: matrix/TRC RGB ICC profiles (sRGB, Display P3, Adobe RGB, ...) are converted to sRGB and agree with LittleCMS within 1 level (`tests/icc_check.py`). LUT-based and CMYK profiles are ignored (and reported), pixels are written as they are.
- Strictness: a bad CRC in a critical PNG chunk, a truncated file, or a corrupt JPEG entropy stream is rejected unless you pass `--lenient`. Pillow, for example, decodes some of those files.
- No GPU, no SIMD, no threads: thumbnails of large photos take a few hundred milliseconds.
- Research-preview language and an unofficial prebuilt compiler: see "What proved means".

## Layout

`src/` (Rattle, Rust dialect): `inflate.rt` DEFLATE, `pngdec.rt`, `jpegdec.rt` (baseline, progressive, scaled IDCT), `gifdec.rt`, `bmpdec.rt`, `webp.rt` (VP8L), `exif.rt`, `icc.rs`,
`imgops.rt` (orientation, resize), `jpegenc.rs`, `pngenc.rs`, `report.rs` (threat report), `pipeline.rs`, `cli.rs`, `mcp.rs`, `json.rs`. Modules with `#[never_panics]` contracts are `.rt` files.
`bench/` benchmarks, `tests/` (`run.sh`, fixtures, `fuzz.py`), `docs/`, `scripts/`. Contributing: [CONTRIBUTING.md](CONTRIBUTING.md). MIT; third-party notices in [NOTICE.md](NOTICE.md).
