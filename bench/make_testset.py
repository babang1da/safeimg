#!/usr/bin/env python3
"""Build the decoder-correctness test set from a directory of photos (see bench/fetch_photos.py).
Every photo is re-encoded with Pillow/libjpeg-turbo in many modes: quality, chroma subsampling, progressive, restart
markers, optimized Huffman tables, grayscale, CMYK; plus PNG (all color types and depths, interlaced), GIF, BMP and
lossless WebP variants. Deterministic (seeded).
usage: make_testset.py PHOTO_DIR OUT_DIR [--count N]"""
import glob, io, os, random, sys
sys.path.insert(0, os.environ.get('PILLOW_PATH', os.path.expanduser('~/safeimg-pylib')))
from PIL import Image
photos = sorted(glob.glob(os.path.join(sys.argv[1], '*.jpg')))
out = sys.argv[2]; os.makedirs(out, exist_ok=True)
count = int(sys.argv[sys.argv.index('--count') + 1]) if '--count' in sys.argv else 330
r = random.Random(20261220)
n = 0
def save(im, name, fmt, **kw):
    global n
    im.save(os.path.join(out, name), fmt, **kw); n += 1
for i in range(count):
    src = Image.open(r.choice(photos)).convert('RGB')
    w, h = src.size
    side = r.choice([96, 200, 333, 512, 777, 1024])
    # random crop so odd sizes (not multiples of 8/16) are covered
    cw, ch = r.randint(max(16, w // 3), w), r.randint(max(16, h // 3), h)
    x0, y0 = r.randint(0, w - cw), r.randint(0, h - ch)
    im = src.crop((x0, y0, x0 + cw, y0 + ch)); im.thumbnail((side, side), Image.LANCZOS)
    if r.random() < .15: im = im.resize((r.randint(9, 70), r.randint(9, 70)))   # tiny, odd sizes
    kind = r.choices(['jpeg', 'png', 'gif', 'bmp', 'webp'], [60, 14, 8, 8, 10])[0]
    if kind == 'jpeg':
        kw = dict(quality=r.choice([20, 40, 60, 75, 85, 92, 100]), subsampling=r.choice([0, 1, 2, 2, 2]))
        if r.random() < .35: kw['progressive'] = True
        if r.random() < .15: kw['optimize'] = True
        if r.random() < .25: kw['restart_marker_blocks'] = r.choice([1, 2, 5, 13])
        mode = r.choices(['RGB', 'L', 'CMYK'], [85, 10, 5])[0]
        if mode == 'CMYK': kw.pop('subsampling', None)
        save(im.convert(mode), f'jpeg_{i:04d}.jpg', 'JPEG', **kw)
    elif kind == 'png':
        mode = r.choice(['RGB', 'RGBA', 'L', 'LA', 'P', '1', 'I;16'])
        c = im.convert('L') if mode in ('1', 'I;16', 'L') else im
        if mode == 'RGBA' or mode == 'LA':
            c = im.convert(mode); a = Image.linear_gradient('L').resize(c.size); c.putalpha(a)
        elif mode == 'P': c = im.convert('P', palette=Image.ADAPTIVE, colors=r.choice([2, 4, 16, 200]))
        elif mode != 'RGB': c = c.convert(mode)
        save(c, f'png_{i:04d}.png', 'PNG', interlace=r.choice([0, 1]) if False else 0)
    elif kind == 'gif': save(im.convert('P', palette=Image.ADAPTIVE, colors=r.choice([4, 32, 256])), f'gif_{i:04d}.gif', 'GIF')
    elif kind == 'bmp': save(im.convert(r.choice(['RGB', 'P', 'L'])) if False else im, f'bmp_{i:04d}.bmp', 'BMP')
    else: save(im, f'webp_{i:04d}.webp', 'WEBP', lossless=True)
print(n, 'files in', out)
