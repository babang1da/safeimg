# Contributing

Small, focused pull requests are welcome. safeimg is a security tool, so every change keeps four things true: the program still
builds with `--proved`, no decoder panics on any input, a refusal always says why and what to do (`...; fix: ...`), and nothing
needs a dependency beyond Rattle's standard library.

## Build and test

```sh
scripts/fetch-toolchain.sh          # once: about 1.3 GB, verifies two independent builds of the Rattle compiler
scripts/build.sh                    # bin/safeimg with the proof check (a few minutes); SAFEIMG_UNPROVED=1 skips it
tests/run.sh                        # must print "failed 0"
bench/fetch_samples.sh ~/safeimg-samples && python3 bench/safety.py bin/safeimg ~/safeimg-samples/corpus   # crashes must be 0
```

See [docs/TOOLCHAIN.md](docs/TOOLCHAIN.md) for why the compiler is an unofficial prebuilt one, and [docs/FUZZING.md](docs/FUZZING.md)
for the fuzzer.

## Guidelines

- Arithmetic on untrusted values: an overflow aborts the process in Rattle, exactly like an out-of-bounds index. Use `wrapping_*`,
  `saturating_*`, `checked_*`, a wider type, or an explicit bound check. Bug reports about panics are the most valuable kind.
- Check sizes before allocating (`Limits::check_dims`), never after.
- Add a case to `tests/run.sh` for every new message or option and, for a decoder fix, a reproducer in `tests/fixtures/` (small, synthetic, inert).
- Samples from the outside world go to a directory outside the repository and are never executed.
- English only for code, messages and docs. MIT license; keep third-party notices in `NOTICE.md`.

Bugs and feature requests: use the issue templates. Security problems: report privately through GitHub security advisories.
