#!/usr/bin/env python3
"""Mutation fuzzer for safeimg: runs the binary on mutated copies of a corpus (random bit flips, byte replacement, truncation,
splicing between files, plus format-aware mutations: PNG chunks with recomputed CRCs and re-compressed scanlines, JPEG segment
headers). Any signal (a Rattle panic is SIGILL), timeout or exit status other than 0/1/2 is a bug; the input is saved to ./fuzz-crashes.
usage: fuzz.py BIN SECONDS WORKERS [SEED]      corpus: tests/fixtures plus every directory in $FUZZ_CORPUS (colon separated)
Samples are only ever read and passed to safeimg as data. A 3 GB address-space limit makes memory bombs visible as crashes."""
import os,sys,random,subprocess,time,glob,resource,hashlib,multiprocessing as mp
BIN=sys.argv[1]; SECS=float(sys.argv[2]); W=int(sys.argv[3]); SEED=int(sys.argv[4]) if len(sys.argv)>4 else int(time.time())
HERE=os.path.dirname(os.path.abspath(__file__))
CORP=glob.glob(os.path.join(HERE,'fixtures','*'))
for d in filter(None,os.environ.get('FUZZ_CORPUS','').split(':')): CORP+=glob.glob(os.path.join(d,'**','*'),recursive=True)
CORP=[f for f in CORP if os.path.isfile(f) and 0<os.path.getsize(f)<150_000]
CR=os.path.abspath('fuzz-crashes'); os.makedirs(CR,exist_ok=True)
def mutate(d,r,other):
    d=bytearray(d); n=len(d)
    if n==0: return bytes(d)
    for _ in range(r.choice([1,1,1,2,3,5,10])):
        k=r.randrange(14)
        if k==0: i=r.randrange(n); d[i]^=1<<r.randrange(8)
        elif k==1: i=r.randrange(n); d[i]=r.randrange(256)
        elif k==2: d=d[:r.randrange(1,n+1)]
        elif k==3: i=r.randrange(len(d)); d[i]=r.choice([0,255,127,128,1,254])
        elif k==4:
            i=r.randrange(len(d)); j=min(len(d),i+r.randrange(1,64)); d[i:j]=bytes(r.randrange(256) for _ in range(j-i))
        elif k==5: i=r.randrange(len(d)); del d[i:i+r.randrange(1,32)]
        elif k==6: i=r.randrange(len(d)); d[i:i]=bytes(r.randrange(256) for _ in range(r.randrange(1,32)))
        elif k==7: i=r.randrange(len(d)); j=r.randrange(len(d)); d[i:i]=d[min(i,j):min(i,j)+r.randrange(1,200)]
        elif k==8 and other: o=other; i=r.randrange(len(d)); j=r.randrange(len(o)); d[i:i+r.randrange(1,300)]=o[j:j+r.randrange(1,300)]
        elif k==9: d+=bytes(r.randrange(256) for _ in range(r.randrange(1,100)))
        elif k==10: # header ints near start: set to extreme
            i=r.randrange(min(len(d),64)); d[i]=r.choice([0,255]); 
        elif k==11: i=r.randrange(len(d)); d[i:i+4]=r.choice([b'\xff\xff\xff\xff',b'\x00\x00\x00\x00',b'\x7f\xff\xff\xff',b'\x80\x00\x00\x00',b'\x00\x00\xff\xff'])
        elif k==12: i=r.randrange(len(d)); d[i:i+2]=b'\xff'+bytes([r.choice([0xc0,0xc2,0xc4,0xda,0xdb,0xdd,0xe1,0xd0,0xd9,0xfe])])
        else: i=r.randrange(len(d)); d[i]=(d[i]+r.choice([-1,1]))&255
        n=len(d)
        if n==0: break
    return bytes(d)
import zlib,struct
def png_fix(d,r):
    # chunk-aware: re-zlib IDAT after mutating the raw scanlines / IHDR, then recompute every CRC
    if d[:8]!=b'\x89PNG\r\n\x1a\n': return d
    ch=[];p=8
    while p+8<=len(d):
        L=struct.unpack('>I',d[p:p+4])[0]
        if p+12+L>len(d): break
        ch.append([d[p+4:p+8],bytearray(d[p+8:p+8+L])]); p+=12+L
    if not ch: return d
    idat=b''.join(bytes(c[1]) for c in ch if c[0]==b'IDAT')
    try: raw=bytearray(zlib.decompress(idat))
    except Exception: raw=None
    if r.random()<.5:
        for c in ch:
            if c[0]==b'IHDR' and len(c[1])==13:
                k=r.randrange(13); c[1][k]=r.choice([0,1,2,3,4,6,8,16,255,r.randrange(256)])
    if raw is not None and len(raw)>0 and r.random()<.7:
        for _ in range(r.randrange(1,6)):
            i=r.randrange(len(raw)); raw[i]=r.randrange(256)
        if r.random()<.3: raw=raw[:r.randrange(len(raw))]
        z=zlib.compress(bytes(raw))
        first=True;nch=[]
        for c in ch:
            if c[0]==b'IDAT':
                if first: nch.append([b'IDAT',bytearray(z)]); first=False
            else: nch.append(c)
        ch=nch
    out=bytearray(d[:8])
    for t,b in ch:
        out+=struct.pack('>I',len(b))+t+b+struct.pack('>I',zlib.crc32(t+bytes(b))&0xffffffff)
    return bytes(out)
def jpeg_hdr(d,r):
    # mutate bytes inside a random marker segment header
    segs=[];p=2
    while p+4<=len(d) and d[p]==0xff:
        m=d[p+1]
        if m==0xd9 or m==0xda: segs.append(p);break
        L=(d[p+2]<<8)|d[p+3]; segs.append(p); p+=2+L
    if not segs: return d
    d=bytearray(d)
    for _ in range(r.randrange(1,4)):
        s=r.choice(segs); i=s+4+r.randrange(0,24)
        if i<len(d): d[i]=r.choice([0,1,2,3,4,8,15,16,17,0x11,0x22,0x21,0x12,0x41,0xff,r.randrange(256)])
    return bytes(d)
def lim():
    resource.setrlimit(resource.RLIMIT_AS,(3<<30,3<<30))
def worker(wid):
    r=random.Random(SEED*1000+wid); t_end=time.time()+SECS; runs=0; bad=0
    import tempfile
    td=tempfile.mkdtemp(); tmp=os.path.join(td,'in.bin'); out=os.path.join(td,'out.png')
    while time.time()<t_end:
        f=r.choice(CORP); d=open(f,'rb').read()
        o=open(r.choice(CORP),'rb').read() if r.random()<.3 else None
        m=mutate(d,r,o)
        x=r.random()
        if x<.25 and d[:4]==b'\x89PNG': m=png_fix(mutate(d,r,o) if r.random()<.3 else d,r)
        elif x<.45 and d[:2]==b'\xff\xd8': m=jpeg_hdr(d,r)
        elif x<.6 and len(d)>64:
            b=bytearray(d)
            for _ in range(r.randrange(1,4)): b[r.randrange(min(len(b),96))]=r.choice([0,1,2,7,8,0x7f,0x80,0xff,r.randrange(256)])
            m=bytes(b)
        open(tmp,'wb').write(m)
        mode=r.random()
        if mode<0.5: args=[BIN,'check',tmp,'--json']
        elif mode<0.8: args=[BIN,tmp,'-o',out,'--max-side','64']
        else: args=[BIN,tmp,'-o',out,'--lenient','--all-frames','--filter',r.choice(['area','lanczos','bilinear']),'--max-side',str(r.choice([1,7,100,333]))]
        try:
            p=subprocess.run(args,capture_output=True,timeout=30,preexec_fn=lim)
            rc=p.returncode
        except subprocess.TimeoutExpired: rc='timeout'
        runs+=1
        if rc not in (0,1,2):
            bad+=1; h=hashlib.sha1(m).hexdigest()[:12]
            open(f'{CR}/{h}.bin','wb').write(m); open(f'{CR}/{h}.txt','w').write(f'rc={rc} args={args[1:]} base={os.path.basename(f)}\n'+(p.stderr.decode(errors="replace")[:500] if rc!='timeout' else ''))
            print('CRASH',rc,h,os.path.basename(f),args[1:],flush=True)
    return runs,bad
if __name__=='__main__':
    with mp.Pool(W) as p: res=p.map(worker,range(W))
    print('runs',sum(r[0] for r in res),'crashes',sum(r[1] for r in res),'seed',SEED)
    sys.exit(1 if sum(r[1] for r in res) else 0)
