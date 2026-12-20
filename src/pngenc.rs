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

fn put_lit(b: &mut Bits, v: u32) {
    if v < 144 { b.put_rev(0x30 + v, 8); }
    else if v < 256 { b.put_rev(0x190 + (v - 144), 9); }
    else if v < 280 { b.put_rev(v - 256, 7); }
    else { b.put_rev(0xc0 + (v - 280), 8); }
}

const LBASE: [u32; 29] = [3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258];
const LEXT: [u32; 29] = [0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0];
const DBASE: [u32; 30] = [1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,1025,1537,2049,3073,4097,6145,8193,12289,16385,24577];
const DEXT: [u32; 30] = [0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13];

pub fn deflate(data: &[u8]) -> Vec<u8> {
    let mut b = Bits { out: Vec::with_capacity(data.len() / 4 + 64), acc: 0, n: 0 };
    b.put(1, 1); b.put(1, 2); // final block, fixed Huffman
    let n = data.len();
    const HB: usize = 15;
    let mut head = vec![-1i32; 1 << HB];
    let mut prev = vec![-1i32; 32768];
    let mut i = 0usize;
    let hash = |d: &[u8], p: usize| -> usize {
        (((d[p] as u32) << 10 ^ (d[p + 1] as u32) << 5 ^ (d[p + 2] as u32)).wrapping_mul(2654435761) >> (32 - HB as u32)) as usize
    };
    while i < n {
        let mut best_len = 0usize; let mut best_dist = 0usize;
        if i + 3 <= n {
            let h = hash(data, i);
            let mut cand = head[h];
            let mut chain = 16;
            let maxl = (n - i).min(258);
            while cand >= 0 && chain > 0 {
                let c = cand as usize;
                if i - c > 32768 { break; }
                let mut l = 0;
                while l + 8 <= maxl {
                    let a = u64::from_le_bytes([data[c + l], data[c + l + 1], data[c + l + 2], data[c + l + 3], data[c + l + 4], data[c + l + 5], data[c + l + 6], data[c + l + 7]]);
                    let b2 = u64::from_le_bytes([data[i + l], data[i + l + 1], data[i + l + 2], data[i + l + 3], data[i + l + 4], data[i + l + 5], data[i + l + 6], data[i + l + 7]]);
                    let x = a ^ b2;
                    if x != 0 { l += (x.trailing_zeros() / 8) as usize; break; }
                    l += 8;
                }
                if l + 8 > maxl { while l < maxl && data[c + l] == data[i + l] { l += 1; } }
                if l > best_len { best_len = l; best_dist = i - c; if l >= 64 || l == maxl { break; } }
                let nx = prev[c & 32767];
                if nx >= cand { break; }
                cand = nx; chain -= 1;
            }
        }
        let step;
        if best_len >= 3 {
            let mut lc = 28; while LBASE[lc] > best_len as u32 { lc -= 1; }
            put_lit(&mut b, 257 + lc as u32);
            if LEXT[lc] > 0 { b.put(best_len as u32 - LBASE[lc], LEXT[lc]); }
            let mut dc = 29; while DBASE[dc] > best_dist as u32 { dc -= 1; }
            b.put_rev(dc as u32, 5);
            if DEXT[dc] > 0 { b.put(best_dist as u32 - DBASE[dc], DEXT[dc]); }
            step = best_len;
        } else {
            put_lit(&mut b, data[i] as u32);
            step = 1;
        }
        let ins = if step > 32 { 4 } else { step };
        for k in 0..ins {
            let p = i + k;
            if p + 3 <= n {
                let h = hash(data, p);
                prev[p & 32767] = head[h];
                head[h] = p as i32;
            }
        }
        i += step;
    }
    put_lit(&mut b, 256);
    b.flush();
    b.out
}

#[allow(dead_code)]
fn paeth(a: i32, b: i32, c: i32) -> i32 {
    let p = a + b - c;
    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
    if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c }
}

/// Encode an RGB8 image as PNG.
pub fn encode_rgb(w: usize, h: usize, rgb: &[u8]) -> Vec<u8> { encode(w, h, 3, rgb) }

/// Encode 1 (gray), 3 (RGB) or 4 (RGBA) 8-bit channels as PNG.
pub fn encode(w: usize, h: usize, ch: usize, rgb: &[u8]) -> Vec<u8> {
    let stride = w * ch;
    let mut raw: Vec<u8> = Vec::with_capacity((stride + 1) * h);
    let zero = vec![0u8; stride];
    for y in 0..h {
        let row = &rgb[y * stride..(y + 1) * stride];
        let up: &[u8] = if y == 0 { &zero } else { &rgb[(y - 1) * stride..y * stride] };
        if row == up {
            // identical to the row above: filter "Up" is all zeros
            raw.push(2);
            raw.extend_from_slice(&zero);
            continue;
        }
        if stride > ch && row[ch..] == row[..stride - ch] {
            // one repeated pixel: filter "Sub" is its first pixel then zeros
            raw.push(1);
            raw.extend_from_slice(&row[..ch]);
            raw.extend_from_slice(&zero[..stride - ch]);
            continue;
        }
        let mut s_sub: u32 = 0;
        for k in 0..ch { s_sub += (row[k] as i8).unsigned_abs() as u32; }
        for (a, b) in row[ch..].iter().zip(row[..stride - ch].iter()) { s_sub += (a.wrapping_sub(*b) as i8).unsigned_abs() as u32; }
        let mut s_up: u32 = 0;
        for (a, b) in row.iter().zip(up.iter()) { s_up += (a.wrapping_sub(*b) as i8).unsigned_abs() as u32; }
        if s_sub < s_up {
            raw.push(1);
            raw.extend_from_slice(&row[..ch]);
            raw.extend(row[ch..].iter().zip(row[..stride - ch].iter()).map(|(a, b)| a.wrapping_sub(*b)));
        } else {
            raw.push(2);
            raw.extend(row.iter().zip(up.iter()).map(|(a, b)| a.wrapping_sub(*b)));
        }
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
