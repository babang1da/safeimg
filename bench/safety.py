#!/usr/bin/env python3
"""Safety table: run safeimg over malformed / hostile / regression samples and count outcomes. Never executes a sample.
usage: safety.py BIN CORPUS_DIR [OUT_DIR] [--extra DIR...]     (CORPUS_DIR is the output of bench/fetch_samples.sh)
Per file: `safeimg check --json` and `safeimg FILE -o out.png --max-side 256` and the same with --lenient, each with a 30 s timeout
and a 2 GB address-space limit. A crash is any exit status other than 0 (ok) or 1 (rejected), a timeout, or a signal."""
import collections, glob, json, os, resource, subprocess, sys, tempfile, time
binp, cdir = os.path.abspath(sys.argv[1]), sys.argv[2]
outd = os.path.join(os.path.dirname(os.path.abspath(__file__)), 'results')
extra = []
args = sys.argv[3:]
if args and args[0] != '--extra': outd = args.pop(0)
if args and args[0] == '--extra': extra = args[1:]
os.makedirs(outd, exist_ok=True)
def lim(): resource.setrlimit(resource.RLIMIT_AS, (2 << 30, 2 << 30))
sources = {}
for d in sorted(glob.glob(os.path.join(cdir, '*'))):
    if os.path.isdir(d): sources[os.path.basename(d)] = [os.path.join(r, f) for r, _, fs in os.walk(d) for f in sorted(fs)]
for i, d in enumerate(extra): sources[os.path.basename(d.rstrip('/'))] = [os.path.join(r, f) for r, _, fs in os.walk(d) for f in sorted(fs)]
stats = {}; crashes = []; maxrss = 0; maxt = 0
tmp = tempfile.mkdtemp(); o = os.path.join(tmp, 'o.png')
for src, files in sources.items():
    st = dict(files=0, clean=0, rejected=0, crashes=0, reasons=collections.Counter(), runs=0)
    for f in files:
        st['files'] += 1
        verdict = None
        for args_ in ([binp, 'check', f, '--json'], [binp, f, '-o', o, '--max-side', '256'], [binp, f, '-o', o, '--max-side', '256', '--lenient', '--all-frames']):
            st['runs'] += 1
            t = time.perf_counter()
            try:
                p = subprocess.Popen(args_, stdout=subprocess.PIPE, stderr=subprocess.PIPE, preexec_fn=lim)
                try: out, err = p.communicate(timeout=30)
                except subprocess.TimeoutExpired: p.kill(); p.communicate(); rc = 'timeout'; ru = None
                else: rc = p.returncode
                dt = time.perf_counter() - t; maxt = max(maxt, dt)
            except Exception as e: rc = f'spawn:{e}'
            if rc not in (0, 1):
                st['crashes'] += 1; crashes.append((src, os.path.basename(f), args_[1:2], rc))
            elif args_[1] == 'check' and rc is not None:
                try:
                    j = json.loads(out); verdict = j['decision']
                    if verdict == 'rejected': st['reasons'][j['reason']['code']] += 1
                except Exception: pass
        if verdict == 'clean': st['clean'] += 1
        elif verdict == 'rejected': st['rejected'] += 1
    stats[src] = st
lines = ['| source | files | cleaned | rejected | crashes / panics / timeouts | most common reasons for rejection |', '|---|---:|---:|---:|---:|---|']
tot = collections.Counter()
for src, st in stats.items():
    top = ', '.join(f'{k} {v}' for k, v in st['reasons'].most_common(4))
    lines.append(f"| {src} | {st['files']} | {st['clean']} | {st['rejected']} | {st['crashes']} | {top} |")
    for k in ('files', 'clean', 'rejected', 'crashes', 'runs'): tot[k] += st[k]
lines.append(f"| **total** | {tot['files']} | {tot['clean']} | {tot['rejected']} | {tot['crashes']} | {tot['runs']} runs |")
open(os.path.join(outd, 'safety.md'), 'w').write('\n'.join(lines) + '\n')
json.dump(dict(stats={k: {**v, 'reasons': dict(v['reasons'])} for k, v in stats.items()}, crashes=crashes, slowest_s=maxt), open(os.path.join(outd, 'safety.json'), 'w'), indent=1)
print('\n'.join(lines)); print('slowest single run: %.2f s' % maxt)
for c in crashes: print('CRASH', c)
sys.exit(1 if crashes else 0)
