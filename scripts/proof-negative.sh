#!/usr/bin/env bash
# Shows that `--proved` is a real check and not a rubber stamp: a program that reads out of bounds through a raw pointer
# must be REFUSED by the compiler. Exit 0 means "refused, as it should be". Usage: scripts/proof-negative.sh [TOOLCHAIN_DIR]
set -uo pipefail
tc=${1:-${RATTLE_HOME:-$HOME/.local/share/safeimg-toolchain/rattle}}
d=$(mktemp -d); trap 'rm -rf "$d"' EXIT
cat > "$d/main.rs" <<'RS'
fn main() {
    let v = vec![1u8, 2, 3];
    let p = v.as_ptr();
    let x = unsafe { *p.add(10) };   // out of bounds read
    println!("{}", x);
}
RS
out=$(env -i PATH=/usr/bin:/bin HOME=/tmp/safeimg-build-home RATTLE_HOME="$tc" "$tc/bin/rattle-run" --proved --release --build-only -o "$d/neg.bin" "$d/main.rs" 2>&1)
if printf '%s' "$out" | grep -q 'found [0-9]* error' && [ ! -x "$d/neg.bin" ]; then echo "ok: the proof check refused the out-of-bounds read"; exit 0; fi
echo "UNEXPECTED: the unsafe program was accepted"; printf '%s\n' "$out" | tail -5; exit 1
