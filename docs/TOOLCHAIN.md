# Toolchain: how `safeimg` is built, and why you can trust the compiler

Anthropic publishes Rattle as source only (`anthropics/rattle`). Bootstrapping the compiler needs about 32 GiB of RAM and
4 to 6 hours, so `safeimg` is built with an unofficial prebuilt compiler. Two independent people published one for the same
upstream commit. We downloaded both and compared them. They match, so we use them. If they ever stop matching, stop.

## What was verified (2026-12-20)

| | Build A | Build B |
|---|---|---|
| Publisher | `mikamika06/rattleup`, release `rattle-3237c1496` | `Decryptu/rattle-prebuilt`, release `build-3237c1496` |
| Asset | `rattle-x86_64-linux.tar.zst` (924,747,905 bytes) | `rattle-bootstrapped.tar.zst` (285,713,225 bytes) |
| Asset SHA-256 | `71fce15c5c67b74e81a5236d9e5d1a3018adb6ad7244cd82bafa6cd810b3d78f` | `90d6f508b55c08c34d7ed2f948891975eb593b5cfc6d047a7a9200d4191fb03c` |
| Matches publisher's checksum file | yes | yes |
| Upstream commit | `3237c1496bb7566637d2bacf51c67d8c984d4e56` | same |
| Bootstrapped on | Ubuntu 24.04, 2026-12-18 | Ubuntu 26.04, 2026-12-18 |
| **Compiler `rattle` SHA-256** | `f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0` | `f33002fbf311d44a0c1d4df229dbcbed5bdb06e401a992fb12f615fdc35747e0` |

- **The 112 MB compiler binary is bit-identical in both builds**, made on different machines and OS releases. That is
  strong evidence that the bootstrap is deterministic and neither publisher altered it.
- 424 source files that both packages contain (`antt/`, `logic/`) are byte-identical, 0 differ. `LICENSE` is identical.
  The rest of build A is build output (the compiled standard library, `.rtb/.rto/...`) that build B does not ship.
- Build B ships a git checkout. `git rev-parse HEAD` is the upstream commit, and `git status` shows only the untracked
  `BOOTSTRAPPED.txt`. GitHub's API confirms that this commit exists in `anthropics/rattle` ("Initial release",
  2026-12-17). So the source tree equals upstream at that commit.
- Not verified: that the compiler's source has no backdoor (it is Anthropic's research preview, "not security audited"),
  and the compiled standard library artifacts of build A (only build B's sources could be compared). Two matching builds
  prove "built from this source by a deterministic process", not "the source is harmless".

Reproduce with `scripts/fetch-toolchain.sh`. It pins all hashes above, downloads both builds, compares them and exits
non-zero on any difference.

## Isolation

No docker or podman exists on the build host, and unprivileged network namespaces are blocked, so no container was used.
Instead:

- The toolchain lives in its own directory (a dedicated directory (`$HOME/.local/share/safeimg-toolchain/` by default)), outside every agent or bot home (nothing under
  `~/.hermes`, no `.env`, no dotfiles). It was downloaded into new empty directories and extracted with a Python
  `tarfile` filter (`filter='data'`), which refuses absolute paths and links that leave the target.
- Every compile runs as `env -i PATH=/usr/bin:/bin HOME=/tmp/safeimg-build-home RATTLE_HOME=<toolchain> rattle-run ...`:
  an empty environment, so no tokens, no `SSH_AUTH_SOCK`, no `GH_TOKEN`, nothing from the caller. See `scripts/build.sh`.
- The compiler itself needs no network. If you have docker or podman, prefer running `scripts/build.sh` inside a
  container with `--network none` and only the repository mounted.

## Versions

- Rattle upstream: `anthropics/rattle` @ `3237c1496bb7566637d2bacf51c67d8c984d4e56` (2026-12-17), Apache-2.0.
- Compiler: `rattle`, SHA-256 above. Build flags: `rattle-run --release` (the O3 backend).
- Build A's build host: rustc 1.99.0-nightly (d453bdd8f 2026-08-14), bazel 9.3.1, AMD EPYC 7B13.
- Language mode: the Rust dialect (`.rs` files). `safeimg` is built with **`--proved`**: the compiler refuses to produce a binary unless
  the whole program gets a memory-safety verdict. `scripts/proof-negative.sh` shows the check refusing an out-of-bounds read.

## Build

```sh
scripts/fetch-toolchain.sh            # once: 1.3 GB download, verifies both builds
scripts/build.sh                      # -> bin/safeimg (under 1 MB, static, proof-checked; about 1 to 4 minutes)
```

`scripts/build.sh` takes the toolchain directory as its first argument (default `$RATTLE_HOME`, then
`$HOME/.local/share/safeimg-toolchain/rattle`).
