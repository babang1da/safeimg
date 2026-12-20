#!/usr/bin/env python3
"""Paste the tables in bench/results/*.md into README.md between <!--name--> and <!--/name--> markers.
usage: update_readme.py   (run from anywhere; edits README.md in place)"""
import os, re
root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
res = os.path.join(root, 'bench', 'results')
p = os.path.join(root, 'README.md'); s = open(p).read()
for name in ('correctness', 'speed', 'thumbs', 'safety', 'memory'):
    f = os.path.join(res, name + '.md')
    if not os.path.exists(f): continue
    s = re.sub(rf'(<!--{name}-->\n).*?(\n<!--/{name}-->)', lambda m: m.group(1) + open(f).read().rstrip('\n') + m.group(2), s, flags=re.S)
open(p, 'w').write(s); print('README.md updated')
