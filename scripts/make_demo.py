#!/usr/bin/env python3
"""Render docs/demo/demo.gif (a terminal recording from the REAL safeimg output) and docs/hero.png.
Usage: PILLOW_PATH=<dir with pillow> scripts/make_demo.py [path/to/safeimg]      (pip install --target DIR pillow)
Inputs are the synthetic fixtures in tests/fixtures; no photos, no network."""
import os, subprocess, sys, tempfile, textwrap
sys.path.insert(0, os.environ.get('PILLOW_PATH', os.path.expanduser('~/safeimg-pylib')))
from PIL import Image, ImageDraw, ImageFont

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
exe = os.path.abspath(sys.argv[1]) if len(sys.argv) > 1 else os.path.join(root, 'bin', 'safeimg')
fx = os.path.join(root, 'tests', 'fixtures')
W, H, COLS, FS = 900, 520, 96, 14
FONT = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf', FS)
BOLD = ImageFont.truetype('/usr/share/fonts/truetype/dejavu/DejaVuSansMono-Bold.ttf', FS)
CW = int(FONT.getlength('M')); LH = FS + 6
BG, FG, DIM, GRN, YEL, BLU, RED = '#1b1d23', '#d8dce5', '#7d8590', '#7fd88f', '#f2c35b', '#7ab7ff', '#ff7b72'
tmp = tempfile.mkdtemp()
for f in ('photo_gps.jpg', 'jpeg_plus_php.jpg', 'bomb_30kx30k.png'):
    open(os.path.join(tmp, f.replace('photo_gps', 'IMG_2041').replace('jpeg_plus_php', 'avatar').replace('bomb_30kx30k', 'scan')), 'wb').write(open(os.path.join(fx, f), 'rb').read())
def run(args):
    p = subprocess.run([exe] + args, cwd=tmp, capture_output=True, text=True)
    return (p.stdout + p.stderr).rstrip('\n').splitlines()
def colorize(l):
    if l.startswith('rejected'): return [(l, RED)]
    if l.startswith('clean'): return [(l, GRN)]
    if 'gps' in l or 'serial' in l or 'trailing' in l or 'polyglot' in l: return [(l, YEL)]
    return [(l, FG)]
def wrap(lines):
    res = []
    for l in lines:
        for ch in textwrap.wrap(l, COLS - 2, subsequent_indent='    ', replace_whitespace=False) or ['']: res.append(colorize(ch) if not res or not ch.startswith('    ') else colorize(ch))
    return res
def render(screen, cursor=True):
    im = Image.new('RGB', (W, H), BG); d = ImageDraw.Draw(im)
    d.rectangle([0, 0, W, 30], fill='#2a2d36')
    for i, c in enumerate(('#ff5f57', '#febc2e', '#28c840')): d.ellipse([14 + i * 22, 9, 26 + i * 22, 21], fill=c)
    d.text((W // 2 - 90, 8), 'agent: downloads/ (untrusted)', font=FONT, fill=DIM)
    y = 44
    for ln in screen[-((H - 50) // LH):]:
        x = 18
        for t, c in ln:
            d.text((x, y), t, font=BOLD if c == BLU else FONT, fill=c); x += CW * len(t)
        y += LH
    if cursor:
        x = 18 + CW * sum(len(t) for t, _ in screen[-1]); d.rectangle([x, y - LH + 2, x + CW - 1, y - 3], fill=FG)
    return im
frames = []
def hold(screen, s, **k): frames.append((render(screen, **k), s))
def prompt(): return [('$ ', BLU)]
def typed(screen, cmd, per=3, dt=0.05):
    base = screen[:-1]
    for i in range(per, len(cmd) + per, per): hold(base + [prompt() + [(cmd[:i], FG)]], dt)
    return base + [prompt() + [(cmd, FG)]]
scr = [prompt()]; hold(scr, 0.5)
steps = [(['check', 'IMG_2041.jpg'], 3.4), (['IMG_2041.jpg', '-o', 'clean.png', '--max-side', '1024'], 1.6), (['check', 'clean.png'], 1.8),
         (['avatar.jpg', '-o', 'a.png'], 2.6), (['scan.png', '-o', 's.png'], 3.0)]
for args, pause in steps:
    cmd = 'safeimg ' + ' '.join(args)
    scr = typed(scr, cmd)
    out = run(args)
    scr = scr + wrap(out) + [prompt()]
    hold(scr, pause)
os.makedirs(os.path.join(root, 'docs', 'demo'), exist_ok=True)
outp = os.path.join(root, 'docs', 'demo', 'demo.gif')
pal = [f.convert('P', palette=Image.ADAPTIVE, colors=64) for f, _ in frames]
pal[0].save(outp, save_all=True, append_images=pal[1:], duration=[int(s * 1000) for _, s in frames], loop=0, optimize=True, disposal=1)
print(outp, os.path.getsize(outp) // 1024, 'KB', len(frames), 'frames')
frames[-1][0].save(os.path.join(root, 'docs', 'demo', 'last-frame.png'))
