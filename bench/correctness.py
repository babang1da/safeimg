#!/usr/bin/env python3
"""Decoder correctness: safeimg vs Pillow (libjpeg-turbo / libpng / giflib-style GIF / libwebp) on a test set.
usage: correctness.py BIN TESTSET_DIR [OUT_DIR]        (Pillow from $PILLOW_PATH or ~/safeimg-pylib)
For every file: decode with safeimg (no resize) and with Pillow, compare RGBA pixels where both are not fully transparent.
Reports per class: files, bit-identical, minimum PSNR (dB), maximum absolute difference of any channel."""
import glob, json, os, subprocess, sys, tempfile
sys.path.insert(0, os.environ.get('PILLOW_PATH', os.path.expanduser('~/safeimg-pylib')))
from PIL import Image
import numpy as np
binp, tdir = os.path.abspath(sys.argv[1]), sys.argv[2]
outd = sys.argv[3] if len(sys.argv) > 3 else os.path.join(os.path.dirname(os.path.abspath(__file__)), 'results')
os.makedirs(outd, exist_ok=True)

def jpeg_class(d):
    i = 2; sof = None; dri = False; sub = ''; comps = 0
    while i + 4 <= len(d) and d[i] == 0xFF:
        m = d[i + 1]; L = d[i + 2] << 8 | d[i + 3]
        if m == 0xDD: dri = True
        if m in (0xC0, 0xC1, 0xC2):
            sof = 'progressive' if m == 0xC2 else 'baseline'; comps = d[i + 9]
            if comps == 3:
                s = [d[i + 11 + 3 * k] for k in range(3)]; sub = {0x11: '4:4:4', 0x21: '4:2:2', 0x12: '4:4:0', 0x22: '4:2:0'}.get(s[0], 'other')
            break
        if m == 0xDA: break
        i += 2 + L
    c = {1: 'gray', 3: sub, 4: 'CMYK'}.get(comps, '?')
    return f'jpeg {sof} {c}' + (' +restart' if dri else '')

rows = []
for f in sorted(glob.glob(os.path.join(tdir, '*'))):
    ext = f.rsplit('.', 1)[-1].lower()
    d = open(f, 'rb').read()
    cls = jpeg_class(d) if ext in ('jpg', 'jpeg') else ext
    with tempfile.TemporaryDirectory() as td:
        o = os.path.join(td, 'o.png')
        r = subprocess.run([binp, f, '-o', o, '--keep-orientation'], capture_output=True, text=True)
        row = dict(file=os.path.basename(f), cls=cls, rc=r.returncode)
        try:
            im = Image.open(f); im.load()
            if im.mode.startswith('I;16') or im.mode == 'I':
                g = np.asarray(im).astype(np.int64); g = (g * 255 + 32767) // 65535; a = np.stack([g, g, g, np.full_like(g, 255)], -1)
            else: a = np.asarray(im.convert('RGBA')).astype(np.int64)
        except Exception as e:
            row['note'] = 'pillow failed'; rows.append(row); continue
        if r.returncode != 0:
            row['note'] = 'rejected'; rows.append(row); continue
        b = np.asarray(Image.open(o).convert('RGBA')).astype(np.int64)
        if a.shape != b.shape: row['note'] = 'shape'; rows.append(row); continue
        m = (a[..., 3] > 0) & (b[..., 3] > 0)
        dd = a[m][:, :3] - b[m][:, :3]
        mse = float((dd ** 2).mean()) if dd.size else 0.0
        row.update(psnr=99.0 if mse == 0 else float(10 * np.log10(255 * 255 / mse)), maxdiff=int(np.abs(dd).max()) if dd.size else 0,
                   alphadiff=int(np.abs(a[..., 3] - b[..., 3]).max()), identical=bool(mse == 0 and (a[..., 3] == b[..., 3]).all()))
        rows.append(row)
json.dump(rows, open(os.path.join(outd, 'correctness.json'), 'w'), indent=1)
classes = {}
for r in rows: classes.setdefault(r['cls'], []).append(r)
lines = ['| class | files | bit-identical | min PSNR (dB) | max abs diff | not compared |', '|---|---:|---:|---:|---:|---:|']
tot = [0, 0]
for c in sorted(classes):
    rs = classes[c]; cmp_ = [r for r in rs if 'psnr' in r]
    ident = sum(r['identical'] for r in cmp_); tot[0] += len(cmp_); tot[1] += ident
    lines.append(f"| {c} | {len(rs)} | {ident} | {min((r['psnr'] for r in cmp_), default=float('nan')):.1f} | {max((r['maxdiff'] for r in cmp_), default=0)} | {len(rs) - len(cmp_)} |")
lines.append(f'| **all** | {len(rows)} | {tot[1]} | {min((r["psnr"] for r in rows if "psnr" in r), default=float("nan")):.1f} | {max((r["maxdiff"] for r in rows if "maxdiff" in r), default=0)} | {len(rows) - tot[0]} |')
open(os.path.join(outd, 'correctness.md'), 'w').write('\n'.join(lines) + '\n')
print('\n'.join(lines))
bad = [r for r in rows if r.get('rc') not in (0, 1)]
print('\ncrashes:', len(bad))
sys.exit(1 if bad else 0)
