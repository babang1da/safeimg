#!/usr/bin/env python3
"""Compare safeimg's ICC -> sRGB conversion with LittleCMS (through Pillow's ImageCms) on a hand-built Display P3 matrix profile.
usage: icc_check.py BIN      (needs Pillow with littlecms; PILLOW_PATH overrides the default location)"""
import io, os, struct, subprocess, sys, tempfile
sys.path.insert(0, os.environ.get('PILLOW_PATH', os.path.expanduser('~/safeimg-pylib')))
from PIL import Image, ImageCms
import numpy as np
def s15(v): return struct.pack('>i', int(round(v * 65536)))
def xyz(v): return b'XYZ \0\0\0\0' + b''.join(s15(x) for x in v)
def para_srgb(): return b'para\0\0\0\0' + struct.pack('>HH', 3, 0) + b''.join(s15(x) for x in (2.4, 1 / 1.055, 0.055 / 1.055, 1 / 12.92, 0.04045))
def desc(t): b = t.encode() + b'\0'; return b'desc\0\0\0\0' + struct.pack('>I', len(b)) + b + b'\0' * 12 + b'\0' * 67
def build(prim):
    tags = {b'desc': desc('Display P3 test'), b'rXYZ': xyz(prim[0]), b'gXYZ': xyz(prim[1]), b'bXYZ': xyz(prim[2]),
            b'rTRC': para_srgb(), b'gTRC': para_srgb(), b'bTRC': para_srgb(), b'wtpt': xyz((0.9642, 1.0, 0.8249))}
    off = 128 + 4 + 12 * len(tags); table = b''; body = b''
    for sig, d in tags.items():
        pad = (-len(d)) % 4; table += sig + struct.pack('>II', off + len(body), len(d)); body += d + b'\0' * pad
    size = off + len(body)
    hdr = struct.pack('>I4sI4s4s4s', size, b'lcms', 0x02400000, b'mntr', b'RGB ', b'XYZ ') + b'\0' * 12 + b'acsp' + b'\0' * 28
    hdr += s15(0.9642) + s15(1.0) + s15(0.8249)
    hdr = hdr.ljust(128, b'\0')
    return hdr + struct.pack('>I', len(tags)) + table + body
p3 = build([(0.51512, 0.24120, -0.00105), (0.29198, 0.69225, 0.04189), (0.15710, 0.06657, 0.78407)])
rng = np.random.default_rng(1)
arr = rng.integers(0, 256, (48, 64, 3), dtype=np.uint8)
arr[:8] = np.linspace(0, 255, 64, dtype=np.uint8)[None, :, None]
im = Image.fromarray(arr)
binp = sys.argv[1]
worst = 0
with tempfile.TemporaryDirectory() as td:
    for kind in ('jpg', 'png'):
        f = os.path.join(td, 'in.' + kind)
        if kind == 'jpg': im.save(f, quality=100, subsampling=0, icc_profile=p3)
        else: im.save(f, icc_profile=p3)
        o = os.path.join(td, 'out.png')
        r = subprocess.run([binp, f, '-o', o, '--json'], capture_output=True, text=True); assert r.returncode == 0, r.stderr
        assert 'converted to sRGB' in r.stdout, r.stdout[:400]
        ref_in = Image.open(f).convert('RGB')
        cms = ImageCms.buildTransform(ImageCms.ImageCmsProfile(io.BytesIO(p3)), ImageCms.createProfile('sRGB'), 'RGB', 'RGB', ImageCms.Intent.RELATIVE_COLORIMETRIC)
        ref = np.asarray(ImageCms.applyTransform(ref_in, cms)).astype(int)
        got = np.asarray(Image.open(o).convert('RGB')).astype(int)
        d = np.abs(ref - got); worst = max(worst, d.max())
        print(kind, 'max abs diff vs LittleCMS:', d.max(), 'mean:', round(float(d.mean()), 3))
sys.exit(0 if worst <= 2 else 1)
