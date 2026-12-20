# Launch kit (drafts for the owner; nothing here has been posted)

## GitHub repository

**Name:** `safeimg`   **Owner:** `babang1da`   **License:** MIT

**Description (≤ 350 characters):**

> Untrusted images in, clean images out. A memory-safe image sanitizer and thumbnailer in one 1 MB static binary: PNG/JPEG/GIF/BMP/WebP decoders built with Rattle's proof check, decompression-bomb limits, EXIF/GPS stripping, polyglot detection, JSON threat report, MCP server for AI agents.

(Count: 288 characters.)

**Website:** none. **Social preview:** `docs/demo/last-frame.png` (900x520) or a screenshot of the README hero.

**Topics (20):**
`image-sanitizer`, `image-security`, `memory-safety`, `rattle`, `imagemagick-alternative`, `libvips-alternative`, `exif`, `strip-metadata`, `image-processing`, `thumbnails`,
`png`, `jpeg`, `webp`, `gif`, `polyglot`, `decompression-bomb`, `mcp-server`, `ai-agents`, `claude-code`, `cli`

## Release checklist (not done)

1. Create the repo, push `main`, let CI go green (CI builds with `--proved`, runs `tests/run.sh`, the negative proof check and a 3-minute fuzz).
2. Tag `v0.1.0`: the `release` workflow builds the proved binary and attaches `safeimg-linux-x86_64` and its `.sha256`; `docker` publishes `ghcr.io/babang1da/safeimg`.
3. Run `publish-mcp` once the image is public (see `server.json`).
4. Re-run `bench/` on a quiet machine if you want fresh numbers (`bench/README.md`) and `python3 bench/update_readme.py`.

## X (thread)

1/ Every site with image uploads, and every AI agent that downloads images, runs untrusted files through ImageMagick, libvips or libwebp. That is a classic attack surface (ImageTragick, libwebp CVE-2023-4863).
I built safeimg: untrusted images in, clean images out, one 0.93 MB static binary.

2/ The parsers (PNG, JPEG baseline+progressive, GIF, BMP, lossless WebP) are written in Anthropic's Rattle and the whole program is built with `--proved`: the compiler refuses to emit a binary unless it proves memory safety. No C, no FFI, no libjpeg.

3/ It re-encodes a clean PNG/JPEG: metadata stripped (EXIF GPS, camera serial, XMP), orientation applied, 8-bit sRGB, Lanczos resize. And `safeimg check x.jpg --json` tells you what was inside: real format vs extension, trailing data, ZIP/PHP/HTML/JS polyglot signs, decision.

4/ Decompression bombs are refused from the header, before any allocation: a 30000x30000 PNG or a 50 MB zlib bomb exits with a clear error, never an OOM.

5/ Honesty section: "proved" = memory safety in Rattle's model, not correct decoders and not "cannot panic" (a bad index still aborts, so I fuzzed it: FUZZ_RUNS runs, 0 crashes). It decodes the same pixels as libjpeg-turbo/libwebp/Pillow on 330 test files (bit-identical).
Speed: between ImageMagick and Pillow/libvips, numbers and scripts in the repo.

6/ It ships an MCP server and a Claude Code skill: your agent runs `safeimg check` before it opens a file it did not make. MIT. github.com/babang1da/safeimg

## Show HN

**Title:** Show HN: safeimg – memory-safe image sanitizer in a 1 MB binary (parsers built with a proof check)

**Text:**

I got tired of the fact that "resize the user's avatar" means feeding hostile bytes to a huge C code base. safeimg is a small CLI (and MCP server) that decodes PNG, JPEG (baseline and progressive), GIF, BMP and lossless WebP with parsers
written in Anthropic's Rattle language, built with `rattle-run --proved`, so the compiler only emits the binary if it proves memory safety for the whole program (no unsafe, no FFI). It then re-encodes a clean image: all metadata
dropped, EXIF orientation applied, sRGB 8-bit, optional Lanczos resize.

`safeimg check file --json` is the part security people may like: real format by magic bytes vs extension, EXIF GPS/serial/XMP found, trailing data after the image end, ZIP/PHP/HTML/JS polyglot signs, decompression-bomb limits
(checked before allocating), and a clean/rejected decision with a reason.

What "proved" does and does not mean: memory safety relative to Rattle's x86-64 model, with 29 small functions (bit readers, offset readers, the bit-mask extraction in which fuzzing found an overflow) also proved panic-free. It does not prove the decoders correct and
it does not rule out panics elsewhere (Rattle aborts on an out-of-bounds index or overflow), so I fuzzed it: FUZZ_RUNS runs with format-aware mutations, 0 crashes after fixes (the fuzzer found one overflow in the BMP bit-mask code in its first ten minutes).
Correctness: bit-identical to libjpeg-turbo/libwebp and Pillow's PNG/GIF/BMP decoders on 330 files. Speed: between ImageMagick and Pillow/libvips on a 1024 px thumbnail job; I report the numbers and the scripts, including where libvips is faster.
Limits: Linux x86-64 only, no lossy WebP yet, the toolchain is a research preview and the compiler binary is an unofficial prebuilt one (I checked it against a second independent build).

Repo: https://github.com/babang1da/safeimg  (benchmarks and fuzzer are in the repo; the test photos are fetched by a script, not stored)

## Reddit

**r/netsec / r/rust / r/selfhosted (adapt the title):** "I wrote an image sanitizer whose parsers are compiled under a memory-safety proof (Rattle): PNG/JPEG/GIF/BMP/WebP-lossless in one 1 MB binary"

Body: the same as the Show HN text, plus one paragraph for the subreddit:

- r/netsec: lead with the threat report (polyglot and trailing-data detection) and the limits of "proved"; ask for malformed samples that make it panic.
- r/rust: lead with Rattle (Rust dialect, `--proved`, `#[never_panics]` contracts on the bit readers) and what the prover could and could not discharge (integer arithmetic in the IDCT is out of reach without loop invariants).
- r/selfhosted: lead with `safeimg batch photos/ -o clean/ --max-side 2048` and the Docker one-liner for stripping GPS from a photo folder before sharing.

## Things to say if asked

- *"Why not just use libvips with a sandbox?"* You should, if you can; this is for places where a sandbox is not an option or as a second layer. libvips is faster.
- *"Is Rattle production ready?"* No. It is a research preview that says it is not security audited. Treat the proof as a strong reduction of risk, not as a guarantee.
- *"Does it handle lossy WebP / HEIC / AVIF?"* No: it reports and rejects them. Lossy WebP is the first item on the roadmap.
- *"Did you test other tools on the CVE samples?"* No. The safety table only reports safeimg's own behavior.
