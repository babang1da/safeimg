#!/usr/bin/env python3
"""Peak memory of safeimg on inputs at the default limits, and on bombs. Generates the big files with Pillow in a temp dir.
usage: memory.py BIN [OUT_DIR]"""
import os, subprocess, sys, tempfile, time
sys.path.insert(0, os.environ.get('PILLOW_PATH', os.path.expanduser('~/safeimg-pylib')))
from PIL import Image, ImageFile
ImageFile.MAXBLOCK = 1 << 28
import numpy as np
SPECS = [('40 MP baseline JPEG 4:2:0', 'RGB', dict(quality=85, subsampling=2), 'jpg'), ('40 MP progressive JPEG 4:4:4', 'RGB', dict(quality=85, subsampling=0, progressive=True), 'jpg'),
         ('40 MP PNG RGB', 'RGB', {}, 'png'), ('40 MP PNG RGBA', 'RGBA', {}, 'png')]
if len(sys.argv) > 2 and sys.argv[1] == '--gen':     # child process: make the big files (keeps the parent's memory small, ru_maxrss is inherited)
    td, i = sys.argv[2], int(sys.argv[3]); name, mode, kw, ext = SPECS[i]
    rng = np.random.default_rng(7); base = rng.integers(0, 256, (1000, 1000, 3), dtype=np.uint8); w = 6324
    big = np.tile(base, (7, 7, 1))[:w, :w]
    big = (big // 4 * 4 + (np.arange(w)[None, :, None] % 4)).astype(np.uint8)
    Image.fromarray(big).convert(mode).save(os.path.join(td, 'big.' + ext), **kw); sys.exit(0)
binp = os.path.abspath(sys.argv[1])
outd = sys.argv[2] if len(sys.argv) > 2 else os.path.join(os.path.dirname(os.path.abspath(__file__)), 'results')
here = os.path.dirname(os.path.abspath(__file__))
fx = os.path.join(os.path.dirname(here), 'tests', 'fixtures')
def run(args):
    t = time.perf_counter(); p = subprocess.Popen([binp] + args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    _, st, ru = os.wait4(p.pid, 0)
    return time.perf_counter() - t, ru.ru_maxrss / 1024, os.waitstatus_to_exitcode(st)
rows = []
with tempfile.TemporaryDirectory() as td:
    o = os.path.join(td, 'o.png')
    for i, (name, mode, kw, ext) in enumerate(SPECS):
        subprocess.run([sys.executable, '-I', os.path.abspath(__file__), '--gen', td, str(i)], check=True)
        f = os.path.join(td, 'big.' + ext)
        for label, args in (('convert, no resize', [f, '-o', o]), ('convert, --max-side 1024', [f, '-o', o, '--max-side', '1024']), ('check', ['check', f])):
            dt, rss, rc = run(args); rows.append((name, label, rc, dt, rss))
    for name in ('bomb_30kx30k.png', 'bomb_100kx100k.png', 'bomb_65535.jpg', 'zlib_bomb.png'):
        dt, rss, rc = run([os.path.join(fx, name), '-o', o]); rows.append((name + ' (refused)', 'convert', rc, dt, rss))
lines = ['| input | command | exit | wall (s) | peak RSS (MB) |', '|---|---|---:|---:|---:|']
for n, l, rc, dt, rss in rows: lines.append(f'| {n} | {l} | {rc} | {dt:.2f} | {rss:.0f} |')
open(os.path.join(outd, 'memory.md'), 'w').write('\n'.join(lines) + '\n'); print('\n'.join(lines))
