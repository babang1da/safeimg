# Third-party material

- **`proofs/Lib.antt`** (one line of tactic configuration) is copied from the `width` example of `anthropics/rattle`
  (Copyright 2026 Anthropic PBC, Apache-2.0). The file keeps its copyright and SPDX header. The Apache-2.0 text is in
  `licenses/Apache-2.0-rattle.txt`.
- **Rattle toolchain** (not distributed here): Apache-2.0, `anthropics/rattle` at commit `3237c1496bb7566637d2bacf51c67d8c984d4e56`.
  The compiler used to build is an unofficial prebuilt binary; see `docs/TOOLCHAIN.md`.
- **Format specifications** implemented from their public texts: PNG (W3C/ISO 15948), zlib and DEFLATE (RFC 1950, 1951), JPEG (ITU-T T.81, including the
  standard Huffman and quantization tables of Annex K, which are constants of the standard), JFIF, GIF89a, BMP, EXIF/TIFF, ICC, and the WebP Lossless
  Bitstream Specification (Google, BSD-3-Clause licensed text; the 120-entry distance map in `src/webp.rt` is a table from that specification).
  The JPEG decoder's IDCT and upsampling follow the algorithms (not the code) of the Independent JPEG Group's libjpeg (`jidctint`, `jdsample`) so that
  results are bit-identical; no libjpeg code is included.
- **Earlier work by the same author** (MIT): the PNG encoder's LZ77 matcher and chunk writer, the JSON parser and the MCP loop come from `babang1da/rattle-plot`.
- **Benchmarks and tests only, not part of safeimg**: Pillow (HPND license), libvips through pyvips (LGPL-2.1+), ImageMagick (ImageMagick License), numpy (BSD), and the public
  test files fetched by `bench/fetch_samples.sh` from Pillow, libjpeg-turbo, libpng, libwebp-test-data, PngSuite (Willem van Schaik, free to use) and corkami/pocs. None of
  those files is stored in this repository; `bench/fetch_photos.py` downloads Wikimedia Commons featured pictures (each with its own free license) for the timing runs only.
- Everything else (decoders, encoders, resampler, report, CLI, MCP server) is original code under the MIT license.
