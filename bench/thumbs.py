#!/usr/bin/env python3
"""Thumbnail pixel agreement: how close is each tool's 1024 px thumbnail to a reference?
Reference: Pillow full-size decode + Image.resize(LANCZOS) with no JPEG draft mode and no reducing gap (the textbook Lanczos-3 result).
Each tool writes PNG (so JPEG encoding loss is out of the picture). Prints mean / min PSNR over the photos.
usage: thumbs.py BIN PHOTO_DIR [N=20] [OUT_DIR]      env: MAGICK=<path to magick>, VIPS_PATH=<dir with pyvips>"""
import glob, os, subprocess, sys, tempfile
sys.path.insert(0, os.environ.get('PILLOW_PATH', os.path.expanduser('~/safeimg-pylib')))
if os.environ.get('VIPS_PATH'): sys.path.insert(0, os.environ['VIPS_PATH'])
from PIL import Image
import numpy as np
binp, pdir = os.path.abspath(sys.argv[1]), sys.argv[2]
n = int(sys.argv[3]) if len(sys.argv) > 3 else 20
outd = sys.argv[4] if len(sys.argv) > 4 else os.path.join(os.path.dirname(os.path.abspath(__file__)), 'results')
files = sorted(glob.glob(os.path.join(pdir, '*.jpg')))[:n]
magick = os.environ.get('MAGICK')
try: import pyvips
except Exception: pyvips = None
def psnr(a, b):
    mse = ((a.astype(float) - b.astype(float)) ** 2).mean()
    return 99.0 if mse == 0 else 10 * np.log10(255 * 255 / mse)
res = {}
with tempfile.TemporaryDirectory() as td:
    o = os.path.join(td, 'o.png')
    for f in files:
        full = Image.open(f).convert('RGB'); w, h = full.size; s = 1024 / max(w, h)
        size = (max(1, round(w * s)), max(1, round(h * s))) if s < 1 else (w, h)
        ref = np.asarray(full.resize(size, Image.LANCZOS))
        outs = {}
        subprocess.run([binp, f, '-o', o, '--max-side', '1024'], capture_output=True); outs['safeimg (default)'] = np.asarray(Image.open(o).convert('RGB'))
        subprocess.run([binp, f, '-o', o, '--max-side', '1024', '--exact'], capture_output=True); outs['safeimg --exact (lanczos)'] = np.asarray(Image.open(o).convert('RGB'))
        subprocess.run([binp, f, '-o', o, '--max-side', '1024', '--filter', 'area'], capture_output=True); outs['safeimg (area)'] = np.asarray(Image.open(o).convert('RGB'))
        im = Image.open(f); im.draft('RGB', (1024, 1024)); im = im.convert('RGB'); im.thumbnail((1024, 1024), Image.LANCZOS); outs['Pillow thumbnail (draft + LANCZOS)'] = np.asarray(im)
        if magick:
            subprocess.run([magick, f, '-thumbnail', '1024x1024', o], capture_output=True); outs['ImageMagick -thumbnail'] = np.asarray(Image.open(o).convert('RGB'))
        if pyvips:
            pyvips.Image.thumbnail(f, 1024).write_to_file(o); outs['libvips thumbnail'] = np.asarray(Image.open(o).convert('RGB'))
        for k, v in outs.items():
            if v.shape != ref.shape: res.setdefault(k, []).append(float('nan')); continue
            res.setdefault(k, []).append(psnr(v, ref))
lines = [f'| tool ({len(files)} photos) | mean PSNR vs reference (dB) | min PSNR (dB) |', '|---|---:|---:|']
for k, v in res.items(): lines.append(f'| {k} | {np.nanmean(v):.1f} | {np.nanmin(v):.1f} |')
open(os.path.join(outd, 'thumbs.md'), 'w').write('\n'.join(lines) + '\n'); print('\n'.join(lines))
