# Fuzzing and robustness

A proved build rules out memory-safety bugs (relative to Rattle's model). It does not rule out **panics**: in Rattle an out-of-bounds
index, an arithmetic overflow, a failed `unwrap` or a division by zero aborts the process (SIGILL, "Illegal instruction"). For a tool
that is meant to sit in front of untrusted files, an abort on a hostile file is still a denial of service, so every panic is treated as a bug.

## What is tested

- `tests/fuzz.py BIN SECONDS WORKERS [SEED]`: a mutation fuzzer with no dependencies beyond Python. It starts from a corpus
  (`tests/fixtures` plus any directories in `$FUZZ_CORPUS`) and runs the real binary on mutated copies:
  - random bit flips, byte replacement, truncation, deletion, insertion, duplication of ranges, extreme 32-bit values,
    splicing ranges from other files, fake JPEG markers;
  - **format-aware mutations**, because blind mutations of a PNG almost always die on a CRC check and never reach the decoder:
    PNG chunks are re-parsed, IHDR fields and decompressed scanlines (filter bytes included) are mutated, the zlib stream is rebuilt and every
    CRC is recomputed; JPEG segment headers (frame size, sampling factors, Huffman and quantization tables, scan parameters) are mutated in place.
  - three command lines per input: `check --json`, a normal conversion with `--max-side 64`, and a `--lenient --all-frames` conversion
    with random filters and tiny sizes.
- Pass/fail: exit status 0 (cleaned), 1 (rejected) or 2 (usage) is fine. A signal, a timeout (30 s) or any other status is a **crash**.
  The process runs with a 3 GB address-space limit, so an unbounded allocation shows up as a crash too.
  Crashing inputs are saved to `./fuzz-crashes/` with the command line.
- `bench/safety.py` runs about 1,700 public regression and oss-fuzz files (see the README) through `check`, a conversion and a lenient conversion.
- `tests/run.sh` has fixed cases for decompression bombs, zlib bombs, truncated files and bad CRCs.

## Results

Last run: 2 h, 4 workers, v0.1.0 release binary, seed 31: 2,008,944 runs, 0 crashes (`FUZZ_CORPUS=... nice -n 10 python3 tests/fuzz.py safeimg 7200 4 31`). Bugs found by the fuzzer so far are listed below; each one has a fix and
the mutated input that triggered it was kept as a regression check.

| Found by | Bug | Fix |
|---|---|---|
| fuzzing, first 10 minutes | BMP: a bit mask with a gap (for example `0x00ff00ff`) made the channel extraction multiply `x * 255` past `u32::MAX` | extract only the contiguous run of mask bits, in `u64`; the function now carries a proved `#[never_panics]` |
| `tests/run.sh`, while adding the scaled JPEG decode | an index into a 16-entry table used in the full-size path | the table is only built for 1/2, 1/4 and 1/8 scale (and later replaced by exact box-average matrices) |
| the prover, while adding `#[never_panics]` contracts | `Limits::check_dims` multiplied `w * h` in `u64` and `u32`/`usize` offset checks computed `o + 4`; with absurd user limits or offsets near `usize::MAX` these could overflow | saturating multiplication, `o > len - 4` comparisons; all of these functions are now proved panic-free |

## Running it yourself

```sh
bench/fetch_samples.sh ~/safeimg-samples                       # public suites, pinned commits, data only
FUZZ_CORPUS=~/safeimg-samples/corpus/PngSuite python3 tests/fuzz.py bin/safeimg 600 4
```

Never run samples with anything but safeimg. The files are data; they are not executed, opened by a viewer, or unpacked.
