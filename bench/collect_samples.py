#!/usr/bin/env python3
"""Copy image-like files from DEST/src/* into DEST/corpus/<source>/, de-duplicated by SHA-256; write DEST/corpus/MANIFEST.sha256."""
import hashlib, os, shutil, sys
dest = sys.argv[1]
exts = {'.jpg', '.jpeg', '.jpe', '.jfif', '.png', '.gif', '.bmp', '.webp', '.tif', '.tiff', '.j2k', '.jp2', '.jpx', '.psd', '.ico', '.icns', '.svg',
        '.sgi', '.pcx', '.fli', '.flc', '.dds', '.tga', '.msp', '.spider', '.ppm', '.pgm', '.pbm', '.xbm', '.xpm', '.bin', '.mpo', '.heic', '.avif', '.apng', '.mng', '.cur'}
seen = set(); rows = []
for src in sorted(os.listdir(os.path.join(dest, 'src'))):
    for root, _, files in os.walk(os.path.join(dest, 'src', src)):
        for f in sorted(files):
            p = os.path.join(root, f)
            if os.path.splitext(f)[1].lower() not in exts or os.path.islink(p) or os.path.getsize(p) > 64 << 20: continue
            h = hashlib.sha256(open(p, 'rb').read()).hexdigest()
            if h in seen: continue
            seen.add(h)
            out = os.path.join(dest, 'corpus', src); os.makedirs(out, exist_ok=True)
            name = f.replace(' ', '_'); q = os.path.join(out, name); k = 1
            while os.path.exists(q): q = os.path.join(out, f'{k}_{name}'); k += 1
            shutil.copy(p, q); rows.append(f'{h}  {src}/{os.path.basename(q)}')
open(os.path.join(dest, 'corpus', 'MANIFEST.sha256'), 'w').write('\n'.join(sorted(rows, key=lambda r: r.split('  ')[1])) + '\n')
print(len(rows), 'unique files in', os.path.join(dest, 'corpus'))
