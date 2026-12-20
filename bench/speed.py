#!/usr/bin/env python3
"""Thumbnail speed: 1024 px longest side, JPEG quality 85 output, over a directory of photos, one thread each.
usage: speed.py BIN PHOTO_DIR [OUT_DIR]
Tools (whatever is installed is used, the rest is skipped and said so):
  safeimg          CLI, one process per image        (includes process start)
  ImageMagick      `magick IN -thumbnail 1024x1024`  (path in $MAGICK, needs OMP_NUM_THREADS=1), one process per image
  Pillow           in-process, Image.draft + thumbnail(LANCZOS)  (no process start counted)
  pyvips/libvips   in-process, Image.thumbnail (same code as vipsthumbnail)  (no process start counted)
Each image is run 3 times after one warm-up pass; the median per image is summed. CPU time (user+system) is the headline because the
benchmark host is shared; wall time is reported too. Peak RSS comes from wait4() for the CLIs."""
import glob, json, os, resource, statistics, subprocess, sys, tempfile, time
sys.path.insert(0, os.environ.get('PILLOW_PATH', os.path.expanduser('~/safeimg-pylib')))
if os.environ.get('VIPS_PATH'): sys.path.insert(0, os.environ['VIPS_PATH'])
binp, pdir = os.path.abspath(sys.argv[1]), sys.argv[2]
outd = sys.argv[3] if len(sys.argv) > 3 else os.path.join(os.path.dirname(os.path.abspath(__file__)), 'results')
os.makedirs(outd, exist_ok=True)
os.environ.update(OMP_NUM_THREADS='1', MAGICK_THREAD_LIMIT='1', VIPS_CONCURRENCY='1')
files = sorted(glob.glob(os.path.join(pdir, '*.jpg')))
tmp = tempfile.mkdtemp(); out = os.path.join(tmp, 'o.jpg')
def cli(args):
    t = time.perf_counter(); p = subprocess.Popen(args, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    _, st, ru = os.wait4(p.pid, 0); dt = time.perf_counter() - t
    return dt, ru.ru_maxrss / 1024, os.waitstatus_to_exitcode(st), ru.ru_utime + ru.ru_stime
tools = {}
tools['safeimg'] = lambda f: cli([binp, f, '-o', out, '--max-side', '1024', '--quality', '85'])
tools['safeimg --exact'] = lambda f: cli([binp, f, '-o', out, '--max-side', '1024', '--quality', '85', '--exact'])
magick = os.environ.get('MAGICK')
if magick and os.path.exists(magick):
    tools['ImageMagick'] = lambda f: cli([magick, f, '-thumbnail', '1024x1024', '-quality', '85', out])
else: print('ImageMagick: skipped ($MAGICK not set)')
from PIL import Image
import PIL
def pil(f):
    t = time.perf_counter(); c = time.process_time()
    im = Image.open(f); im.draft('RGB', (1024, 1024)); im = im.convert('RGB'); im.thumbnail((1024, 1024), Image.LANCZOS); im.save(out, 'JPEG', quality=85)
    return time.perf_counter() - t, None, 0, time.process_time() - c
tools['Pillow'] = pil
try:
    import pyvips
    def vips(f):
        t = time.perf_counter(); c = time.process_time(); pyvips.Image.thumbnail(f, 1024).write_to_file(out, Q=85); return time.perf_counter() - t, None, 0, time.process_time() - c
    tools['libvips'] = vips
except Exception as e: print('libvips: skipped', e)
res = {}
for name, fn in tools.items():
    for f in files: fn(f)                       # warm-up
    wall = []; cpu = []; rss = []; fails = 0
    for f in files:
        ws = []; cs = []
        for _ in range(3):
            dt, r, rc, ct = fn(f); ws.append(dt); cs.append(ct)
            if rc != 0: fails += 1
            if r: rss.append(r)
        wall.append(statistics.median(ws)); cpu.append(statistics.median(cs))
    res[name] = dict(wall_s=sum(wall), cpu_s=sum(cpu), wall_ms_per_image=1000 * sum(wall) / len(files), cpu_ms_per_image=1000 * sum(cpu) / len(files),
                     peak_rss_mb=max(rss) if rss else None, failures=fails)
    print(name, res[name], flush=True)
info = dict(images=len(files), pillow=PIL.__version__, results=res)
try: info['libvips'] = '.'.join(str(pyvips.version(i)) for i in range(3))
except Exception: pass
if magick:
    try: info['imagemagick'] = subprocess.run([magick, '-version'], capture_output=True, text=True).stdout.splitlines()[0]
    except Exception: pass
json.dump(info, open(os.path.join(outd, 'speed.json'), 'w'), indent=1)
base = res.get('safeimg', {}).get('cpu_s')
lines = ['| tool | CPU ms per image | wall ms per image | CPU vs safeimg | peak RSS (MB) |', '|---|---:|---:|---:|---:|']
for n, r in res.items():
    rss = f"{r['peak_rss_mb']:.0f}" if r['peak_rss_mb'] else 'n/a (in-process)'
    lines.append(f"| {n} | {r['cpu_ms_per_image']:.0f} | {r['wall_ms_per_image']:.0f} | {r['cpu_s'] / base:.2f}x | {rss} |")
open(os.path.join(outd, 'speed.md'), 'w').write('\n'.join(lines) + '\n')
print('\n'.join(lines))
