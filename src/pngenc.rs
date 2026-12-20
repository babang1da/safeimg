// PNG encoder: adaptive row filters + LZ77 + fixed-Huffman deflate (RFC 1951), zlib wrapper (RFC 1950).

pub fn crc_table() -> Vec<u32> {
    let mut t = vec![0u32; 256];
    for n in 0..256u32 {
        let mut c = n;
        for _ in 0..8 { c = if c & 1 != 0 { 0xedb88320 ^ (c >> 1) } else { c >> 1 }; }
        t[n as usize] = c;
    }
    t
}

pub fn crc32(t: &[u32], data: &[u8]) -> u32 {
    let mut c = 0xffffffffu32;
    for &b in data { c = t[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8); }
    c ^ 0xffffffff
}

fn adler32(data: &[u8]) -> u32 {
    let (mut a, mut b) = (1u32, 0u32);
    for chunk in data.chunks(5552) {
        for &x in chunk { a += x as u32; b += a; }
        a %= 65521; b %= 65521;
    }
    (b << 16) | a
}

struct Bits { out: Vec<u8>, acc: u64, n: u32 }
impl Bits {
    fn put(&mut self, v: u32, nb: u32) {
        self.acc |= (v as u64) << self.n;
        self.n += nb;
        while self.n >= 8 { self.out.push((self.acc & 0xff) as u8); self.acc >>= 8; self.n -= 8; }
    }
    fn put_rev(&mut self, code: u32, nb: u32) {
        let mut r = 0u32;
        for i in 0..nb { if code & (1 << i) != 0 { r |= 1 << (nb - 1 - i); } }
        self.put(r, nb);
    }
    fn flush(&mut self) { if self.n > 0 { self.out.push((self.acc & 0xff) as u8); self.acc = 0; self.n = 0; } }
}

const LBASE: [u32; 29] = [3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258];
const LEXT: [u32; 29] = [0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0];
const DBASE: [u32; 30] = [1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,1025,1537,2049,3073,4097,6145,8193,12289,16385,24577];
const DEXT: [u32; 30] = [0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13];

/// Huffman code lengths (limit `maxlen`) for the given frequencies. Unused symbols get length 0; a lone symbol gets length 1.
fn huff_lengths(freq: &[u32], maxlen: u32) -> Vec<u8> {
    let n = freq.len();
    let mut f: Vec<u64> = freq.iter().map(|&x| x as u64).collect();
    loop {
        let used: Vec<usize> = (0..n).filter(|&i| f[i] > 0).collect();
        let mut lens = vec![0u8; n];
        if used.is_empty() { return lens; }
        if used.len() == 1 { lens[used[0]] = 1; return lens; }
        // nodes: (weight, index); leaves 0..n, internal nodes appended
        let mut weight: Vec<u64> = f.clone();
        let mut parent: Vec<usize> = vec![usize::MAX; n];
        let mut alive: Vec<usize> = used.clone();
        while alive.len() > 1 {
            // find the two smallest (n <= 288, quadratic is fine)
            let (mut i1, mut i2) = (0usize, 1usize);
            if weight[alive[i2]] < weight[alive[i1]] { std::mem::swap(&mut i1, &mut i2); }
            for k in 2..alive.len() {
                let w = weight[alive[k]];
                if w < weight[alive[i1]] { i2 = i1; i1 = k; } else if w < weight[alive[i2]] { i2 = k; }
            }
            let (a, b) = (alive[i1], alive[i2]);
            let id = weight.len();
            weight.push(weight[a] + weight[b]); parent.push(usize::MAX);
            parent[a] = id; parent[b] = id;
            let (hi, lo) = if i1 > i2 { (i1, i2) } else { (i2, i1) };
            alive.remove(hi); alive.remove(lo);
            alive.push(id);
        }
        let mut maxl = 0u32;
        for &u in &used {
            let mut d = 0u32; let mut x = u;
            while parent[x] != usize::MAX { x = parent[x]; d += 1; }
            lens[u] = d as u8; if d > maxl { maxl = d; }
        }
        if maxl <= maxlen { return lens; }
        for i in 0..n { if f[i] > 0 { f[i] = (f[i] + 1) / 2; } }
    }
}

/// Canonical codes (already bit-reversed for LSB-first output).
fn huff_codes(lens: &[u8]) -> Vec<u32> {
    let mut count = [0u32; 16];
    for &l in lens { count[l as usize & 15] += 1; }
    count[0] = 0;
    let mut next = [0u32; 16]; let mut code = 0u32;
    for l in 1..16 { code = (code + count[l - 1]) << 1; next[l] = code; }
    let mut out = vec![0u32; lens.len()];
    for (i, &l) in lens.iter().enumerate() {
        if l == 0 { continue; }
        let c = next[l as usize]; next[l as usize] += 1;
        let mut r = 0u32;
        for k in 0..l as u32 { if c & (1 << k) != 0 { r |= 1 << (l as u32 - 1 - k); } }
        out[i] = r;
    }
    out
}

const CLORDER: [usize; 19] = [16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15];

fn write_block(b: &mut Bits, toks: &[u32], last: bool) {
    let mut lf = vec![0u32; 286]; let mut df = vec![0u32; 30];
    for &t in toks {
        if t & 0x8000_0000 == 0 { lf[t as usize] += 1; }
        else {
            let (len, dist) = (((t >> 16) & 0x1ff) as u32, (t & 0xffff) as u32);
            let mut lc = 28; while LBASE[lc] > len { lc -= 1; }
            let mut dc = 29; while DBASE[dc] > dist { dc -= 1; }
            lf[257 + lc] += 1; df[dc] += 1;
        }
    }
    lf[256] = 1;
    let ll = huff_lengths(&lf, 15);
    let mut dl = huff_lengths(&df, 15);
    if dl.iter().all(|&x| x == 0) { dl[0] = 1; }
    let (lc, dc) = (huff_codes(&ll), huff_codes(&dl));
    let mut hlit = 286; while hlit > 257 && ll[hlit - 1] == 0 { hlit -= 1; }
    let mut hdist = 30; while hdist > 1 && dl[hdist - 1] == 0 { hdist -= 1; }
    let mut seq: Vec<u8> = Vec::new();
    seq.extend_from_slice(&ll[..hlit]); seq.extend_from_slice(&dl[..hdist]);
    // run-length encode the code lengths: (symbol, extra bits value)
    let mut rle: Vec<(u32, u32)> = Vec::new();
    let mut i = 0;
    while i < seq.len() {
        let v = seq[i]; let mut run = 1; while i + run < seq.len() && seq[i + run] == v { run += 1; }
        if v == 0 && run >= 3 {
            let r = run.min(138);
            if r >= 11 { rle.push((18, (r - 11) as u32)); } else { rle.push((17, (r - 3) as u32)); }
            i += r;
        } else if v != 0 && run >= 4 {
            rle.push((v as u32, 0)); let r = (run - 1).min(6); rle.push((16, (r - 3) as u32)); i += 1 + r;
        } else { rle.push((v as u32, 0)); i += 1; }
    }
    let mut cf = vec![0u32; 19];
    for &(s, _) in &rle { cf[s as usize] += 1; }
    let cl = huff_lengths(&cf, 7);
    let cc = huff_codes(&cl);
    let mut hclen = 19; while hclen > 4 && cl[CLORDER[hclen - 1]] == 0 { hclen -= 1; }
    b.put(if last { 1 } else { 0 }, 1); b.put(2, 2);
    b.put((hlit - 257) as u32, 5); b.put((hdist - 1) as u32, 5); b.put((hclen - 4) as u32, 4);
    for k in 0..hclen { b.put(cl[CLORDER[k]] as u32, 3); }
    for &(s, e) in &rle {
        b.put(cc[s as usize], cl[s as usize] as u32);
        if s == 16 { b.put(e, 2); } else if s == 17 { b.put(e, 3); } else if s == 18 { b.put(e, 7); }
    }
    for &t in toks {
        if t & 0x8000_0000 == 0 { b.put(lc[t as usize], ll[t as usize] as u32); }
        else {
            let (len, dist) = (((t >> 16) & 0x1ff) as u32, (t & 0xffff) as u32);
            let mut lcx = 28; while LBASE[lcx] > len { lcx -= 1; }
            let mut dcx = 29; while DBASE[dcx] > dist { dcx -= 1; }
            b.put(lc[257 + lcx], ll[257 + lcx] as u32);
            if LEXT[lcx] > 0 { b.put(len - LBASE[lcx], LEXT[lcx]); }
            b.put(dc[dcx], dl[dcx] as u32);
            if DEXT[dcx] > 0 { b.put(dist - DBASE[dcx], DEXT[dcx]); }
        }
    }
    b.put(lc[256], ll[256] as u32);
}

/// DEFLATE with LZ77 (hash chains) and dynamic Huffman blocks.
pub fn deflate(data: &[u8]) -> Vec<u8> {
    let mut b = Bits { out: Vec::with_capacity(data.len() / 3 + 64), acc: 0, n: 0 };
    let n = data.len();
    const HB: usize = 15;
    let mut head = vec![-1i32; 1 << HB];
    let mut prev = vec![-1i32; 32768];
    let mut i = 0usize;
    let mut toks: Vec<u32> = Vec::with_capacity(70000);
    let hash = |d: &[u8], p: usize| -> usize {
        (((d[p] as u32) << 10 ^ (d[p + 1] as u32) << 5 ^ (d[p + 2] as u32)).wrapping_mul(2654435761) >> (32 - HB as u32)) as usize
    };
    while i < n {
        let mut best_len = 0usize; let mut best_dist = 0usize;
        if i + 3 <= n {
            let h = hash(data, i);
            let mut cand = head[h];
            let mut chain = 24;
            let maxl = (n - i).min(258);
            while cand >= 0 && chain > 0 {
                let c = cand as usize;
                if i - c > 32768 { break; }
                let mut l = 0;
                while l < maxl && data[c + l] == data[i + l] { l += 1; }
                if l > best_len { best_len = l; best_dist = i - c; if l >= 128 || l == maxl { break; } }
                let nx = prev[c & 32767];
                if nx >= cand { break; }
                cand = nx; chain -= 1;
            }
        }
        let step;
        if best_len >= 3 { toks.push(0x8000_0000 | ((best_len as u32) << 16) | best_dist as u32); step = best_len; }
        else { toks.push(data[i] as u32); step = 1; }
        let ins = if step > 32 { 4 } else { step };
        for k in 0..ins {
            let p = i + k;
            if p + 3 <= n { let h = hash(data, p); prev[p & 32767] = head[h]; head[h] = p as i32; }
        }
        i += step;
        if toks.len() >= 65536 { write_block(&mut b, &toks, false); toks.clear(); }
    }
    write_block(&mut b, &toks, true);
    b.flush();
    b.out
}

fn paeth(a: i32, b: i32, c: i32) -> i32 {
    let p = a + b - c;
    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
    if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c }
}

/// Encode an RGB8 image as PNG.
pub fn encode_rgb(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> { encode(w, h, 3, rgb) }

/// Encode 1 (gray), 3 (RGB) or 4 (RGBA) 8-bit channels as PNG. Each row uses the filter with the smallest sum of absolute residuals.
pub fn encode(w: usize, h: usize, ch: usize, rgb: &[u8]) -> Vec<u8> {
    let stride = w * ch;
    let mut raw: Vec<u8> = Vec::with_capacity((stride + 1) * h);
    let zero = vec![0u8; stride];
    let mut cand: Vec<Vec<u8>> = (0..5).map(|_| vec![0u8; stride]).collect();
    for y in 0..h {
        let row = &rgb[y * stride..(y + 1) * stride];
        let up: &[u8] = if y == 0 { &zero } else { &rgb[(y - 1) * stride..y * stride] };
        let mut best = 0usize; let mut best_s = u64::MAX;
        for f in 0..5usize {
            let c = &mut cand[f];
            for x in 0..stride {
                let a = if x >= ch { row[x - ch] as i32 } else { 0 };
                let b = up[x] as i32;
                let cc = if x >= ch { up[x - ch] as i32 } else { 0 };
                let pred = match f { 0 => 0, 1 => a, 2 => b, 3 => (a + b) / 2, _ => paeth(a, b, cc) };
                c[x] = row[x].wrapping_sub(pred as u8);
            }
            let s: u64 = c.iter().map(|&v| (v as i8).unsigned_abs() as u64).sum();
            if s < best_s { best_s = s; best = f; }
        }
        raw.push(best as u8);
        raw.extend_from_slice(&cand[best]);
    }
    let mut z: Vec<u8> = vec![0x78, 0x01];
    z.extend_from_slice(&deflate(&raw));
    let ad = adler32(&raw);
    z.extend_from_slice(&ad.to_be_bytes());
    let t = crc_table();
    let mut out: Vec<u8> = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    let mut ihdr: Vec<u8> = Vec::new();
    ihdr.extend_from_slice(&(w as u32).to_be_bytes());
    ihdr.extend_from_slice(&(h as u32).to_be_bytes());
    ihdr.extend_from_slice(&[8, if ch == 1 { 0 } else if ch == 3 { 2 } else { 6 }, 0, 0, 0]);
    chunk(&mut out, &t, b"IHDR", &ihdr);
    chunk(&mut out, &t, b"IDAT", &z);
    chunk(&mut out, &t, b"IEND", &[]);
    out
}

fn chunk(out: &mut Vec<u8>, t: &[u32], tag: &[u8; 4], data: &[u8]) {
    out.extend_from_slice(&(data.len() as u32).to_be_bytes());
    let mut body: Vec<u8> = tag.to_vec();
    body.extend_from_slice(data);
    out.extend_from_slice(&body);
    out.extend_from_slice(&crc32(t, &body).to_be_bytes());
}
