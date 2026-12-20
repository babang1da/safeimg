#!/usr/bin/env python3
"""Generate the small synthetic fixtures in tests/fixtures (needs Pillow; run once, outputs are committed).
Every file here is synthetic: nothing is downloaded and nothing is executable."""
import io, os, struct, sys, zlib
sys.path.insert(0, os.environ.get('PILLOW_PATH', os.path.expanduser('~/safeimg-pylib')))
from PIL import Image, ImageDraw
out = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'fixtures')
os.makedirs(out, exist_ok=True)

def scene(w=160, h=120):
    im = Image.new('RGB', (w, h))
    px = im.load()
    for y in range(h):
        for x in range(w):
            px[x, y] = (x * 255 // w, y * 255 // h, (x ^ y) & 255)
    d = ImageDraw.Draw(im)
    d.ellipse((30, 20, 110, 100), outline=(255, 255, 255), width=4)
    d.rectangle((10, 10, 40, 30), fill=(200, 30, 30))
    return im

def exif_with_gps():
    ex = Image.Exif()
    ex[0x010f] = 'ACME'; ex[0x0110] = 'Cam 9000'; ex[0x0112] = 6; ex[0x0131] = 'safeimg-fixture'
    ex[0x013b] = 'Jane Photographer'
    sub = ex.get_ifd(0x8769); sub[0xa431] = 'SN-1234567'; sub[0x9003] = '2026:01:02 03:04:05'
    gps = ex.get_ifd(0x8825)
    gps[1] = 'N'; gps[2] = (48.0, 51.0, 29.6); gps[3] = 'E'; gps[4] = (2.0, 17.0, 40.2)
    return ex

im = scene()
b = io.BytesIO(); im.save(b, 'JPEG', quality=90, subsampling=2, exif=exif_with_gps(), comment=b'secret comment'); open(f'{out}/photo_gps.jpg', 'wb').write(b.getvalue())
im.save(f'{out}/plain.jpg', quality=85, subsampling=0)
im.save(f'{out}/progressive.jpg', quality=80, progressive=True)
im.save(f'{out}/restart.jpg', quality=80, restart_marker_blocks=4) if False else im.save(f'{out}/restart.jpg', quality=80)
im.convert('L').save(f'{out}/gray.jpg', quality=85)
im.convert('CMYK').save(f'{out}/cmyk.jpg', quality=85)
im.save(f'{out}/plain.png')
im.convert('RGBA').save(f'{out}/alpha.png')
im.convert('P').save(f'{out}/palette.png')
im.convert('I;16').save(f'{out}/gray16.png') if False else None
im.save(f'{out}/interlaced.png', interlace=1) if False else None
im.convert('P').save(f'{out}/plain.gif')
frames = [scene().rotate(a) for a in (0, 90, 180)]
frames[0].save(f'{out}/anim.gif', save_all=True, append_images=frames[1:], duration=50, loop=0)
im.save(f'{out}/plain.bmp')
im.save(f'{out}/lossless.webp', lossless=True)
im.save(f'{out}/lossy.webp', quality=70)
# orientation 6 jpeg
ex = Image.Exif(); ex[0x0112] = 6
b = io.BytesIO(); im.save(b, 'JPEG', quality=90, exif=ex); open(f'{out}/orient6.jpg', 'wb').write(b.getvalue())
# PNG with text chunks and an eXIf chunk
def chunk(t, d): return struct.pack('>I', len(d)) + t + d + struct.pack('>I', zlib.crc32(t + d) & 0xffffffff)
png = open(f'{out}/plain.png', 'rb').read()
iend = png.rindex(b'\x00\x00\x00\x00IEND')
extra = chunk(b'tEXt', b'Comment\x00hello from the fixture') + chunk(b'tEXt', b'Author\x00Jane Photographer')
open(f'{out}/text_chunks.png', 'wb').write(png[:iend] + extra + png[iend:])
# trailing data / polyglots (all inert text or the shortest valid containers)
jpg = open(f'{out}/plain.jpg', 'rb').read()
zbuf = io.BytesIO()
import zipfile
with zipfile.ZipFile(zbuf, 'w') as z: z.writestr(zipfile.ZipInfo('note.txt', date_time=(2026, 1, 1, 0, 0, 0)), 'inert test payload')
open(f'{out}/jpeg_plus_zip.jpg', 'wb').write(jpg + zbuf.getvalue())
open(f'{out}/jpeg_plus_php.jpg', 'wb').write(jpg + b'\n<?php /* inert test string, not executed */ ?>\n')
# JPEG comment holding a script tag
i = jpg.index(b'\xff\xda')
com = b'<script>/* inert */</script>'
open(f'{out}/jpeg_comment_script.jpg', 'wb').write(jpg[:i] + b'\xff\xfe' + struct.pack('>H', len(com) + 2) + com + jpg[i:])
open(f'{out}/png_plus_html.png', 'wb').write(png + b'<html><body>inert</body></html>')
open(f'{out}/trailing_zeros.png', 'wb').write(png + b'\x00' * 100)
open(f'{out}/fake.png', 'wb').write(jpg)                     # a JPEG named .png
open(f'{out}/svg_named.png', 'wb').write(b'<svg xmlns="http://www.w3.org/2000/svg"><script>/* inert */</script></svg>')
# ImageTragick-style inputs (CVE-2016-3714 shape): delegate/MVG text disguised as an image. Inert: nothing here is ever executed.
open(f'{out}/imagetragick_mvg.png', 'wb').write(b'push graphic-context\nviewbox 0 0 640 480\nfill \'url(https://example.invalid/image.jpg"|echo inert")\'\npop graphic-context\n')
open(f'{out}/imagetragick_msl.jpg', 'wb').write(b'<?xml version="1.0" encoding="UTF-8"?>\n<image><read filename="inert.png"/><write filename="inert-out.png"/></image>\n')
# damaged files
open(f'{out}/truncated.png', 'wb').write(png[:len(png) // 2])
open(f'{out}/truncated.jpg', 'wb').write(jpg[:len(jpg) // 2])
ba = bytearray(png); ba[40] ^= 0xff; open(f'{out}/bad_crc.png', 'wb').write(bytes(ba))
# decompression bombs: valid headers, tiny files
def bomb_png(w, h):
    raw = zlib.compress(b'\x00' * 4096 * 4, 9)
    return b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', w, h, 8, 6, 0, 0, 0)) + chunk(b'IDAT', raw) + chunk(b'IEND', b'')
open(f'{out}/bomb_100kx100k.png', 'wb').write(bomb_png(100000, 100000))
open(f'{out}/bomb_30kx30k.png', 'wb').write(bomb_png(30000, 30000))     # 900 MP, under max-dim, over max-pixels
# zlib bomb: small file that inflates far beyond what its header claims
big = zlib.compress(b'\x00' * (50 * 1024 * 1024), 9)
open(f'{out}/zlib_bomb.png', 'wb').write(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', 16, 16, 8, 2, 0, 0, 0)) + chunk(b'IDAT', big) + chunk(b'IEND', b''))
# JPEG claiming 65535x65535
jb = bytearray(jpg); k = jb.index(b'\xff\xc0'); jb[k + 5:k + 9] = b'\xff\xff\xff\xff'
open(f'{out}/bomb_65535.jpg', 'wb').write(bytes(jb))
# GIF with many frames
fr = []
for i in range(700):
    f = Image.new('P', (8, 8), 0); f.putpixel((i % 8, (i // 8) % 8), 1 + i % 200); f.putpixel((7 - i % 8, (i // 3) % 8), 255 - i % 200); fr.append(f)
fr[0].save(f'{out}/many_frames.gif', save_all=True, append_images=fr[1:], duration=10)
print(len(os.listdir(out)), 'fixtures')
