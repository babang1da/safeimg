// JPEG decoder: baseline, extended-sequential and progressive Huffman, 8-bit, 1/3/4 components,
// any integer sampling factors, restart markers, Adobe/JFIF color handling, libjpeg-style fancy upsampling.
// Output RGBA8. Arithmetic on untrusted values is done in i64 or with explicit clamps: an overflow aborts the process.
use crate::image::*;
use crate::exif;

const ZZ: [usize; 64] = [0,1,8,16,9,2,3,10,17,24,32,25,18,11,4,5,12,19,26,33,40,48,41,34,27,20,13,6,7,14,21,28,35,42,49,56,57,50,43,36,29,22,15,23,30,37,44,51,58,59,52,45,38,31,39,46,53,60,61,54,47,55,62,63];

struct Huff { ok: bool, fast: Vec<u16>, maxcode: [i32; 18], valptr: [i32; 17], mincode: [i32; 17], vals: Vec<u8> }

const FASTB: u32 = 9;

fn build_huff(bits: &[u8; 17], vals: &[u8]) -> R<Huff> {
    let mut h = Huff { ok: true, fast: vec![0u16; 1 << FASTB], maxcode: [-1; 18], valptr: [0; 17], mincode: [0; 17], vals: vals.to_vec() };
    let mut code: i32 = 0; let mut k: i32 = 0;
    for l in 1..17usize {
        let n = bits[l] as i32;
        h.valptr[l] = k;
        h.mincode[l] = code;
        if n > 0 {
            if code + n > (1 << l) { return err("bad_jpeg", "over-subscribed Huffman table"); }
            if (l as u32) <= FASTB {
                for i in 0..n {
                    let c = (code + i) as usize;
                    let sym = vals[(k + i) as usize];
                    let lo = c << (FASTB as usize - l);
                    let hi = (c + 1) << (FASTB as usize - l);
                    for j in lo..hi { h.fast[j] = ((l as u16) << 8) | sym as u16; }
                }
            }
            code += n; k += n;
            h.maxcode[l] = code - 1;
        } else { h.maxcode[l] = -1; }
        code <<= 1;
    }
    h.maxcode[17] = i32::MAX;
    Ok(h)
}

struct Br<'a> { d: &'a [u8], pos: usize, acc: u64, n: u32, pad: u32, marker: u8, mpos: usize }

impl<'a> Br<'a> {
    fn fill(&mut self) {
        while self.n <= 56 {
            if self.marker != 0 || self.pos >= self.d.len() { self.acc <<= 8; self.n += 8; self.pad += 8; continue; }
            let b = self.d[self.pos];
            let byte: u8;
            if b == 0xFF {
                let mut p = self.pos + 1;
                while p < self.d.len() && self.d[p] == 0xFF { p += 1; }
                if p >= self.d.len() { self.pos = self.d.len(); continue; }
                let m = self.d[p];
                if m == 0 { byte = 0xFF; self.pos = p + 1; }
                else { self.marker = m; self.mpos = p; continue; }
            } else { byte = b; self.pos += 1; }
            self.acc = (self.acc << 8) | byte as u64; self.n += 8;
        }
    }
    fn overrun(&self) -> bool { self.n < self.pad }
    fn get(&mut self, k: u32) -> R<u32> {
        if k == 0 { return Ok(0); }
        if self.n < k { self.fill(); }
        let v = ((self.acc >> (self.n - k)) & ((1u64 << k) - 1)) as u32;
        self.n -= k;
        if self.overrun() { return err("truncated", "entropy-coded data ends early"); }
        Ok(v)
    }
    fn decode(&mut self, h: &Huff) -> R<u32> {
        if !h.ok { return err("bad_jpeg", "scan uses a Huffman table that was never defined"); }
        if self.n < 16 { self.fill(); }
        let pk = ((self.acc >> (self.n - FASTB)) & ((1u64 << FASTB) - 1)) as usize;
        let e = h.fast[pk];
        if e != 0 {
            self.n -= (e >> 8) as u32;
            if self.overrun() { return err("truncated", "entropy-coded data ends early"); }
            return Ok((e & 255) as u32);
        }
        for l in 1..17usize {
            let code = ((self.acc >> (self.n - l as u32)) & ((1u64 << l) - 1)) as i32;
            if h.maxcode[l] >= 0 && code <= h.maxcode[l] && code >= h.mincode[l] {
                let idx = (h.valptr[l] + code - h.mincode[l]) as usize;
                if idx >= h.vals.len() { return err("bad_jpeg", "bad Huffman code"); }
                self.n -= l as u32;
                if self.overrun() { return err("truncated", "entropy-coded data ends early"); }
                return Ok(h.vals[idx] as u32);
            }
        }
        err("corrupt", "invalid Huffman code in scan data")
    }
    /// Find the next marker at or after pos (skipping stray bytes).
    fn find_marker(&mut self) {
        if self.marker != 0 { return; }
        let mut p = self.pos;
        while p + 1 < self.d.len() {
            if self.d[p] == 0xFF {
                let m = self.d[p + 1];
                if m != 0 && m != 0xFF { self.marker = m; self.mpos = p + 1; self.pos = p; return; }
                if m == 0xFF { p += 1; continue; }
                p += 2; continue;
            }
            p += 1;
        }
        self.pos = self.d.len();
    }
    /// Called between restart intervals. Returns false when the scan data ends (any marker other than RSTn).
    fn restart(&mut self) -> bool {
        self.acc = 0; self.n = 0; self.pad = 0;
        self.find_marker();
        if self.marker >= 0xD0 && self.marker <= 0xD7 { self.pos = self.mpos + 1; self.marker = 0; return true; }
        false
    }
}

fn extend(v: u32, s: u32) -> i32 { if s == 0 { 0 } else if v < (1u32 << (s - 1)) { v as i32 - (1i32 << s) + 1 } else { v as i32 } }

struct Comp { id: u8, h: usize, v: usize, tq: usize, bw: usize, bh: usize, wc: usize, hc: usize }

struct Scan { ci: Vec<usize>, dct: Vec<usize>, act: Vec<usize>, ss: usize, se: usize, ah: u32, al: u32 }

fn clamp_i(v: i64, lo: i64, hi: i64) -> i64 { if v < lo { lo } else if v > hi { hi } else { v } }

fn decode_block(br: &mut Br, dc: &Huff, ac: &Huff, blk: &mut [i16], pred: &mut i32, eobrun: &mut u32, dmg: &mut u32, prog: bool, sc: &Scan) -> R<()> {
    if !prog {
        let s = br.decode(dc)?;
        if s > 16 { return err("corrupt", "bad DC magnitude"); }
        let diff = if s == 0 { 0 } else { extend(br.get(s)?, s) };
        *pred = pred.wrapping_add(diff);
        blk[0] = *pred as i16;
        let mut k = 1usize;
        while k < 64 {
            let rs = br.decode(ac)?;
            let (r, s) = ((rs >> 4) as usize, rs & 15);
            if s == 0 { if r == 15 { k += 16; continue; } break; }
            k += r;
            if k > 63 { *dmg += 1; k = 63; }
            blk[ZZ[k]] = extend(br.get(s)?, s) as i16;
            k += 1;
        }
        return Ok(());
    }
    if sc.ss == 0 {
        if sc.ah == 0 {
            let s = br.decode(dc)?;
            if s > 16 { return err("corrupt", "bad DC magnitude"); }
            let diff = if s == 0 { 0 } else { extend(br.get(s)?, s) };
            *pred = pred.wrapping_add(diff);
            blk[0] = ((*pred).wrapping_shl(sc.al)) as i16;
        } else {
            if br.get(1)? == 1 { blk[0] |= (1i32 << sc.al) as i16; }
        }
        return Ok(());
    }
    let (ss, se, al) = (sc.ss, sc.se, sc.al);
    if sc.ah == 0 {
        if *eobrun > 0 { *eobrun -= 1; return Ok(()); }
        let mut k = ss;
        while k <= se {
            let rs = br.decode(ac)?;
            let (r, s) = ((rs >> 4) as usize, rs & 15);
            if s == 0 {
                if r < 15 {
                    *eobrun = (1u32 << r) - 1;
                    if r > 0 { *eobrun += br.get(r as u32)?; }
                    break;
                }
                k += 16; continue;
            }
            k += r;
            if k > 63 { *dmg += 1; k = 63; }
            blk[ZZ[k]] = (extend(br.get(s)?, s) << al) as i16;
            k += 1;
        }
        return Ok(());
    }
    // AC refinement
    let p1: i32 = 1i32 << al; let m1: i32 = -(1i32 << al);
    let mut k = ss;
    if *eobrun == 0 {
        while k <= se {
            let rs = br.decode(ac)?;
            let mut r = (rs >> 4) as i32; let s = rs & 15;
            let mut val: i32 = 0;
            if s != 0 {
                if s != 1 { return err("corrupt", "bad refinement magnitude"); }
                val = if br.get(1)? == 1 { p1 } else { m1 };
            } else if r != 15 {
                *eobrun = 1u32 << r;
                if r > 0 { *eobrun += br.get(r as u32)?; }
                break;
            }
            while k <= se {
                let zi = ZZ[k];
                let c = blk[zi] as i32;
                if c != 0 {
                    if br.get(1)? == 1 && (c & p1) == 0 { blk[zi] = (if c >= 0 { c + p1 } else { c + m1 }) as i16; }
                } else { r -= 1; if r < 0 { break; } }
                k += 1;
            }
            if val != 0 && k <= 63 { blk[ZZ[k]] = val as i16; }
            k += 1;
        }
    }
    if *eobrun > 0 {
        while k <= se {
            let zi = ZZ[k];
            let c = blk[zi] as i32;
            if c != 0 && br.get(1)? == 1 && (c & p1) == 0 { blk[zi] = (if c >= 0 { c + p1 } else { c + m1 }) as i16; }
            k += 1;
        }
        *eobrun -= 1;
    }
    Ok(())
}

// ---- IDCT: libjpeg's jidctint (accurate integer, bit-exact with libjpeg-turbo on valid data) ----
// Dequantized coefficients are clamped to +-8191 (valid 8-bit data stays within about +-2048) and the intermediate rows to +-16383,
// so every product fits an i32 and hostile coefficients cannot overflow (an overflow would abort the process).
fn idct(blk: &[i16], q: &[u16; 64], out: &mut [u8], stride: usize) {
    let mut ws = [0i32; 64];
    let mut cf = [0i32; 64];
    for i in 0..64 { cf[i] = (blk[i] as i32 * q[i] as i32).clamp(-8191, 8191); }
    for c in 0..8 {
        if cf[8 + c] == 0 && cf[16 + c] == 0 && cf[24 + c] == 0 && cf[32 + c] == 0 && cf[40 + c] == 0 && cf[48 + c] == 0 && cf[56 + c] == 0 {
            let dc = cf[c] << 2;
            for r in 0..8 { ws[r * 8 + c] = dc; }
            continue;
        }
        let (z2, z3) = (cf[16 + c], cf[48 + c]);
        let z1 = (z2 + z3) * 4433;
        let tmp2 = z1 + z3 * -15137; let tmp3 = z1 + z2 * 6270;
        let (a, b) = (cf[c], cf[32 + c]);
        let tmp0 = (a + b) << 13; let tmp1 = (a - b) << 13;
        let (t10, t13, t11, t12) = (tmp0 + tmp3, tmp0 - tmp3, tmp1 + tmp2, tmp1 - tmp2);
        let (mut o0, mut o1, mut o2, mut o3) = (cf[56 + c], cf[40 + c], cf[24 + c], cf[8 + c]);
        let (z1, z2, mut z3, mut z4) = (o0 + o3, o1 + o2, o0 + o2, o1 + o3);
        let z5 = (z3 + z4) * 9633;
        o0 *= 2446; o1 *= 16819; o2 *= 25172; o3 *= 12299;
        let z1 = z1 * -7373; let z2 = z2 * -20995; z3 *= -16069; z4 *= -3196;
        z3 += z5; z4 += z5;
        o0 += z1 + z3; o1 += z2 + z4; o2 += z2 + z3; o3 += z1 + z4;
        let d = |x: i32| -> i32 { ((x + (1 << 10)) >> 11).clamp(-16383, 16383) };
        ws[c] = d(t10 + o3); ws[56 + c] = d(t10 - o3);
        ws[8 + c] = d(t11 + o2); ws[48 + c] = d(t11 - o2);
        ws[16 + c] = d(t12 + o1); ws[40 + c] = d(t12 - o1);
        ws[24 + c] = d(t13 + o0); ws[32 + c] = d(t13 - o0);
    }
    for r in 0..8 {
        let w = &ws[r * 8..r * 8 + 8];
        let (z2, z3) = (w[2], w[6]);
        let z1 = (z2 + z3) * 4433;
        let tmp2 = z1 + z3 * -15137; let tmp3 = z1 + z2 * 6270;
        let tmp0 = (w[0] + w[4]) << 13; let tmp1 = (w[0] - w[4]) << 13;
        let (t10, t13, t11, t12) = (tmp0 + tmp3, tmp0 - tmp3, tmp1 + tmp2, tmp1 - tmp2);
        let (mut o0, mut o1, mut o2, mut o3) = (w[7], w[5], w[3], w[1]);
        let (z1, z2, mut z3, mut z4) = (o0 + o3, o1 + o2, o0 + o2, o1 + o3);
        let z5 = (z3 + z4) * 9633;
        o0 *= 2446; o1 *= 16819; o2 *= 25172; o3 *= 12299;
        let z1 = z1 * -7373; let z2 = z2 * -20995; z3 *= -16069; z4 *= -3196;
        z3 += z5; z4 += z5;
        o0 += z1 + z3; o1 += z2 + z4; o2 += z2 + z3; o3 += z1 + z4;
        let d = |x: i32| -> u8 { (((x + (1 << 17)) >> 18) + 128).clamp(0, 255) as u8 };
        let o = &mut out[r * stride..r * stride + 8];
        o[0] = d(t10 + o3); o[7] = d(t10 - o3);
        o[1] = d(t11 + o2); o[6] = d(t11 - o2);
        o[2] = d(t12 + o1); o[5] = d(t12 - o1);
        o[3] = d(t13 + o0); o[4] = d(t13 - o0);
    }
}

/// 1/2 scale: 4x4 output from the low 4x4 coefficients (orthonormal 4-point IDCT, scaled by 4/8).
fn idct4(blk: &[i16], q: &[u16; 64], out: &mut [u8], stride: usize) {
    let mut f = [0f32; 16];
    for v in 0..4 { for u in 0..4 { f[v * 4 + u] = ((blk[v * 8 + u] as i32 * q[v * 8 + u] as i32).clamp(-8191, 8191)) as f32; } }
    const A: f32 = 0.653281482; const B: f32 = 0.270598050;
    let mut t = [0f32; 16];
    for v in 0..4 {
        let (f0, f1, f2, f3) = (f[v * 4], f[v * 4 + 1], f[v * 4 + 2], f[v * 4 + 3]);
        let (e0, e1) = (0.5 * (f0 + f2), 0.5 * (f0 - f2));
        let (o0, o1) = (A * f1 + B * f3, B * f1 - A * f3);
        t[v * 4] = e0 + o0; t[v * 4 + 3] = e0 - o0; t[v * 4 + 1] = e1 + o1; t[v * 4 + 2] = e1 - o1;
    }
    for x in 0..4 {
        let (f0, f1, f2, f3) = (t[x], t[4 + x], t[8 + x], t[12 + x]);
        let (e0, e1) = (0.5 * (f0 + f2), 0.5 * (f0 - f2));
        let (o0, o1) = (A * f1 + B * f3, B * f1 - A * f3);
        let r = [e0 + o0, e1 + o1, e1 - o1, e0 - o0];
        for y in 0..4 { let v = r[y] * 0.5 + 128.5; out[y * stride + x] = if v <= 0.0 { 0 } else if v >= 255.0 { 255 } else { v as u8 }; }
    }
}

/// 1/4 scale: 2x2 output from the low 2x2 coefficients.
fn idct2(blk: &[i16], q: &[u16; 64], out: &mut [u8], stride: usize) {
    let g = |i: usize| -> f32 { ((blk[i] as i32 * q[i] as i32).clamp(-8191, 8191)) as f32 };
    let (f00, f01, f10, f11) = (g(0), g(1), g(8), g(9));
    let s = 0.5f32 * 0.25;
    let p = |v: f32| -> u8 { let r = v * s + 128.5; if r <= 0.0 { 0 } else if r >= 255.0 { 255 } else { r as u8 } };
    // 2-point orthonormal IDCT: (a + b)/sqrt2, (a - b)/sqrt2 in each direction => overall 1/2 per coefficient pair, times the 2/8 scale
    out[0] = p(f00 + f01 + f10 + f11); out[1] = p(f00 - f01 + f10 - f11);
    out[stride] = p(f00 + f01 - f10 - f11); out[stride + 1] = p(f00 - f01 - f10 + f11);
}

fn app_text(d: &[u8]) -> String {
    let mut s = String::new();
    for &c in d.iter().take(60) { if c == 0 { break; } if c >= 32 && c < 127 { s.push(c as char); } else { s.push('?'); } }
    s
}

fn be16(d: &[u8], o: usize) -> usize { if o + 2 > d.len() { 0 } else { (d[o] as usize) << 8 | d[o + 1] as usize } }

pub struct Plane { pub data: Vec<u8>, pub stride: usize }

/// Upsample one row of a component plane to full width, libjpeg style.
fn up_row(p: &Plane, wc: usize, hc: usize, hs: usize, vs: usize, y: usize, out: &mut [u8]) {
    let row = |r: usize| -> &[u8] { let r = if r >= hc { hc - 1 } else { r }; &p.data[r * p.stride..r * p.stride + wc] };
    let w = out.len();
    if hs == 1 && vs == 1 { out.copy_from_slice(&row(y)[..w]); return; }
    if hs == 2 && vs == 1 && wc > 2 {
        let i = row(y);
        let mut o = vec![0u8; wc * 2];
        o[0] = i[0]; o[1] = ((i[0] as u32 * 3 + i[1] as u32 + 2) >> 2) as u8;
        for x in 1..wc - 1 {
            let v = i[x] as u32 * 3;
            o[2 * x] = ((v + i[x - 1] as u32 + 1) >> 2) as u8; o[2 * x + 1] = ((v + i[x + 1] as u32 + 2) >> 2) as u8;
        }
        o[2 * wc - 2] = ((i[wc - 1] as u32 * 3 + i[wc - 2] as u32 + 1) >> 2) as u8; o[2 * wc - 1] = i[wc - 1];
        out.copy_from_slice(&o[..w]); return;
    }
    if hs == 2 && vs == 2 && wc > 2 {
        let inr = y / 2;
        let r0 = row(inr);
        let r1 = if y % 2 == 0 { row(if inr == 0 { 0 } else { inr - 1 }) } else { row(inr + 1) };
        let cs = |x: usize| -> u32 { r0[x] as u32 * 3 + r1[x] as u32 };
        let mut o = vec![0u8; wc * 2];
        let (mut last, mut this) = (0u32, cs(0));
        let mut next = cs(1);
        o[0] = ((this * 4 + 8) >> 4) as u8; o[1] = ((this * 3 + next + 7) >> 4) as u8;
        last = this; this = next;
        for x in 1..wc - 1 {
            next = cs(x + 1);
            o[2 * x] = ((this * 3 + last + 8) >> 4) as u8; o[2 * x + 1] = ((this * 3 + next + 7) >> 4) as u8;
            last = this; this = next;
        }
        o[2 * wc - 2] = ((this * 3 + last + 8) >> 4) as u8; o[2 * wc - 1] = ((this * 4 + 7) >> 4) as u8;
        out.copy_from_slice(&o[..w]); return;
    }
    if hs == 1 && vs == 2 {
        let inr = y / 2;
        let r0 = row(inr);
        let (r1, bias) = if y % 2 == 0 { (row(if inr == 0 { 0 } else { inr - 1 }), 1u32) } else { (row(inr + 1), 2u32) };
        for x in 0..w { out[x] = ((r0[x] as u32 * 3 + r1[x] as u32 + bias) >> 2) as u8; }
        return;
    }
    let r = row(y / vs);
    for x in 0..w { out[x] = r[x / hs]; }
}

fn flt(v: u32) -> u8 { if v > 255 { 255 } else { v as u8 } }

pub fn decode(d: &[u8], lim: &Limits) -> R<Decoded> {
    if d.len() < 4 || d[0] != 0xFF || d[1] != 0xD8 { return err("bad_signature", "not a JPEG file"); }
    let mut info = Info::new("jpeg");
    let mut qt: Vec<[u16; 64]> = vec![[0u16; 64]; 4];
    let mut qt_ok = [false; 4];
    let mut huff: Vec<Huff> = Vec::new();
    for _ in 0..8 { huff.push(Huff { ok: false, fast: Vec::new(), maxcode: [-1; 18], valptr: [0; 17], mincode: [0; 17], vals: Vec::new() }); }
    let mut comps: Vec<Comp> = Vec::new();
    let mut coefs: Vec<Vec<i16>> = Vec::new();
    let (mut w, mut h) = (0usize, 0usize);
    let (mut hmax, mut vmax) = (1usize, 1usize);
    let (mut mcux, mut mcuy) = (0usize, 0usize);
    let mut prog = false; let mut got_sof = false;
    let mut ri = 0usize;
    let mut adobe: i32 = -1; let mut jfif = false;
    let mut pos = 2usize; let mut scans = 0usize;
    let mut eoi = false;
    let mut icc_parts: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut nseg = 0usize;
    while pos < d.len() {
        // find marker
        if d[pos] != 0xFF {
            let mut q = pos; while q < d.len() && d[q] != 0xFF { q += 1; }
            if nseg < 1000 { info.warnings.push(format!("{} bytes of garbage between markers at offset {}", q - pos, pos)); nseg += 1; }
            if info.regions.len() < 4096 { info.regions.push((pos, q)); }
            pos = q; continue;
        }
        if pos + 1 >= d.len() { break; }
        let m = d[pos + 1];
        if m == 0xFF { pos += 1; continue; }
        if m == 0 || (m >= 0xD0 && m <= 0xD7) || m == 0x01 { pos += 2; continue; }
        if m == 0xD8 { pos += 2; continue; }
        if m == 0xD9 { eoi = true; pos += 2; break; }
        nseg += 1;
        if nseg > 20000 { return err("bad_jpeg", "too many marker segments"); }
        if pos + 4 > d.len() { return err("truncated", "marker segment is cut off"); }
        let len = be16(d, pos + 2);
        if len < 2 || pos + 2 + len > d.len() { return err("truncated", &format!("segment 0xFF{:02X} is cut off or has a bad length", m)); }
        let seg = &d[pos + 4..pos + 2 + len];
        if (m >= 0xE0 || (m != 0xC0 && m != 0xC1 && m != 0xC2 && m != 0xC4 && m != 0xDB && m != 0xDD && m != 0xDA)) && info.regions.len() < 4096 { info.regions.push((pos, pos + 2 + len)); }
        match m {
            0xC0 | 0xC1 | 0xC2 => {
                if got_sof { return err("bad_jpeg", "second frame header"); }
                if seg.len() < 6 { return err("bad_jpeg", "short SOF"); }
                if seg[0] != 8 { return err("unsupported", &format!("{}-bit JPEG precision is not supported", seg[0])); }
                h = be16(seg, 1); w = be16(seg, 3);
                let nc = seg[5] as usize;
                if h == 0 { return err("bad_dimensions", "JPEG height 0 (DNL) is not supported"); }
                lim.check_dims(w as u64, h as u64)?;
                if nc != 1 && nc != 3 && nc != 4 { return err("unsupported", &format!("{} components", nc)); }
                if seg.len() < 6 + nc * 3 { return err("bad_jpeg", "short SOF"); }
                prog = m == 0xC2;
                for i in 0..nc {
                    let id = seg[6 + i * 3]; let hv = seg[7 + i * 3]; let tq = seg[8 + i * 3] as usize;
                    let (ch, cv) = ((hv >> 4) as usize, (hv & 15) as usize);
                    if ch < 1 || ch > 4 || cv < 1 || cv > 4 { return err("bad_jpeg", "bad sampling factors"); }
                    if tq > 3 { return err("bad_jpeg", "bad quantization table id"); }
                    comps.push(Comp { id, h: ch, v: cv, tq, bw: 0, bh: 0, wc: 0, hc: 0 });
                    if ch > hmax { hmax = ch; } if cv > vmax { vmax = cv; }
                }
                for c in comps.iter() { if hmax % c.h != 0 || vmax % c.v != 0 { return err("unsupported", "non-integral chroma subsampling ratio"); } }
                mcux = (w + 8 * hmax - 1) / (8 * hmax); mcuy = (h + 8 * vmax - 1) / (8 * vmax);
                let mut total: u64 = 0;
                for c in comps.iter_mut() {
                    c.bw = mcux * c.h; c.bh = mcuy * c.v;
                    c.wc = (w * c.h + hmax - 1) / hmax; c.hc = (h * c.v + vmax - 1) / vmax;
                    total += (c.bw * c.bh * 64) as u64;
                }
                if total > lim.max_pixels * 4 + 4096 { return err("too_many_pixels", "coefficient memory would exceed the limit"); }
                for c in comps.iter() { coefs.push(vec![0i16; c.bw * c.bh * 64]); }
                got_sof = true;
                info.width = w as u64; info.height = h as u64;
                info.color = format!("{}{}", match nc { 1 => "gray", 3 => "ycbcr", _ => "cmyk" }, if prog { ", progressive" } else { "" });
            }
            0xC3 | 0xC5 | 0xC6 | 0xC7 | 0xC9 | 0xCA | 0xCB | 0xCD | 0xCE | 0xCF => {
                return err("unsupported", &format!("JPEG process SOF{} (lossless, hierarchical or arithmetic coding) is not supported", m - 0xC0));
            }
            0xC4 => {
                let mut p = 0usize;
                while p < seg.len() {
                    if p + 17 > seg.len() { return err("bad_jpeg", "short DHT"); }
                    let tc = (seg[p] >> 4) as usize; let th = (seg[p] & 15) as usize;
                    if tc > 1 || th > 3 { return err("bad_jpeg", "bad Huffman table id"); }
                    let mut bits = [0u8; 17]; let mut n = 0usize;
                    for i in 1..17 { bits[i] = seg[p + i]; n += bits[i] as usize; }
                    if n > 256 || p + 17 + n > seg.len() { return err("bad_jpeg", "bad DHT counts"); }
                    huff[tc * 4 + th] = build_huff(&bits, &seg[p + 17..p + 17 + n])?;
                    p += 17 + n;
                }
            }
            0xDB => {
                let mut p = 0usize;
                while p < seg.len() {
                    let pq = (seg[p] >> 4) as usize; let tq = (seg[p] & 15) as usize;
                    if tq > 3 || pq > 1 { return err("bad_jpeg", "bad DQT"); }
                    let need = 1 + 64 * (pq + 1);
                    if p + need > seg.len() { return err("bad_jpeg", "short DQT"); }
                    for i in 0..64 {
                        let v = if pq == 0 { seg[p + 1 + i] as usize } else { be16(seg, p + 1 + 2 * i) };
                        qt[tq][ZZ[i]] = v as u16;
                    }
                    qt_ok[tq] = true;
                    p += need;
                }
            }
            0xDD => { if seg.len() < 2 { return err("bad_jpeg", "short DRI"); } ri = be16(seg, 0); }
            0xE0 => { if seg.len() >= 5 && &seg[..5] == b"JFIF\0" { jfif = true; } }
            0xE1 => {
                if seg.len() >= 6 && &seg[..6] == b"Exif\0\0" { info.meta.push(("exif".to_string(), format!("{} bytes", seg.len() - 6))); exif::scan(&seg[6..], &mut info); }
                else if seg.len() >= 28 && &seg[..28] == b"http://ns.adobe.com/xap/1.0/" { info.meta.push(("xmp".to_string(), format!("{} bytes", seg.len()))); }
                else { info.meta.push(("jpeg.app1".to_string(), format!("unknown APP1 \"{}\", {} bytes", app_text(seg), seg.len()))); }
            }
            0xE2 => {
                if seg.len() >= 14 && &seg[..12] == b"ICC_PROFILE\0" { info.icc = true; info.meta.push(("icc".to_string(), format!("profile segment {} of {}, {} bytes", seg[12], seg[13], seg.len() - 14))); if icc_parts.len() < 64 { icc_parts.push((seg[12] as usize, seg[14..].to_vec())); } }
                else if seg.len() >= 4 && &seg[..4] == b"MPF\0" { info.meta.push(("jpeg.mpf".to_string(), "multi-picture (MPF) data, other embedded images may exist".to_string())); }
                else { info.meta.push(("jpeg.app2".to_string(), format!("APP2 \"{}\", {} bytes", app_text(seg), seg.len()))); }
            }
            0xED => { info.meta.push(("iptc".to_string(), format!("Photoshop/IPTC segment \"{}\", {} bytes", app_text(seg), seg.len()))); }
            0xEE => {
                if seg.len() >= 12 && &seg[..5] == b"Adobe" { adobe = seg[11] as i32; }
            }
            0xFE => { info.meta.push(("comment".to_string(), format!("JPEG comment: \"{}\" ({} bytes)", app_text(seg), seg.len()))); }
            0xDA => {
                if !got_sof { return err("bad_jpeg", "scan before frame header"); }
                if seg.len() < 1 { return err("bad_jpeg", "short SOS"); }
                let ns = seg[0] as usize;
                if ns < 1 || ns > 4 || seg.len() < 1 + ns * 2 + 3 { return err("bad_jpeg", "bad SOS"); }
                let mut sc = Scan { ci: Vec::new(), dct: Vec::new(), act: Vec::new(), ss: seg[1 + ns * 2] as usize, se: seg[2 + ns * 2] as usize, ah: (seg[3 + ns * 2] >> 4) as u32, al: (seg[3 + ns * 2] & 15) as u32 };
                for i in 0..ns {
                    let cid = seg[1 + i * 2]; let t = seg[2 + i * 2];
                    let mut found = usize::MAX;
                    for (j, c) in comps.iter().enumerate() { if c.id == cid { found = j; } }
                    if found == usize::MAX { return err("bad_jpeg", "scan refers to an unknown component"); }
                    if sc.ci.contains(&found) { return err("bad_jpeg", "component repeated in scan"); }
                    sc.ci.push(found); sc.dct.push((t >> 4) as usize & 3); sc.act.push(4 + (t & 15) as usize % 4);
                    if (t >> 4) > 3 || (t & 15) > 3 { return err("bad_jpeg", "bad Huffman table selector"); }
                }
                if prog {
                    if sc.ss > sc.se || sc.se > 63 || sc.al > 13 { return err("bad_jpeg", "bad progressive scan parameters"); }
                    if sc.ss == 0 && sc.se != 0 { return err("bad_jpeg", "DC scan with AC coefficients"); }
                    if sc.ss > 0 && sc.ci.len() != 1 { return err("bad_jpeg", "AC scan with several components"); }
                } else { sc.ss = 0; sc.se = 63; sc.ah = 0; sc.al = 0; }
                if ns > 1 {
                    let mut blocks = 0usize; for &i in sc.ci.iter() { blocks += comps[i].h * comps[i].v; }
                    if blocks > 10 { return err("bad_jpeg", "too many blocks per MCU"); }
                }
                if scans >= 256 { return err("bad_jpeg", "more than 256 scans"); }
                let mut br = Br { d, pos: pos + 2 + len, acc: 0, n: 0, pad: 0, marker: 0, mpos: 0 };
                let mut preds = [0i32; 4];
                let mut eobrun = 0u32; let mut dmg = 0u32;
                let (total_mcu, bwn) = if sc.ci.len() == 1 {
                    let c = &comps[sc.ci[0]];
                    let bwn = (c.wc + 7) / 8; let bhn = (c.hc + 7) / 8;
                    (bwn * bhn, bwn)
                } else { (mcux * mcuy, mcux) };
                let mut scan_err: Option<String> = None;
                let mut mcu = 0usize;
                while mcu < total_mcu {
                    if ri > 0 && mcu > 0 && mcu % ri == 0 {
                        if !br.restart() { scan_err = Some("truncated: scan ends before all MCUs were decoded".to_string()); break; }
                        preds = [0i32; 4]; eobrun = 0;
                    }
                    let res: R<()> = (|| {
                        if sc.ci.len() == 1 {
                            let ci = sc.ci[0]; let c = &comps[ci];
                            let (bx, by) = (mcu % bwn, mcu / bwn);
                            let off = (by * c.bw + bx) * 64;
                            decode_block(&mut br, &huff[sc.dct[0]], &huff[sc.act[0]], &mut coefs[ci][off..off + 64], &mut preds[0], &mut eobrun, &mut dmg, prog, &sc)?;
                        } else {
                            let (mx, my) = (mcu % bwn, mcu / bwn);
                            for (k, &ci) in sc.ci.iter().enumerate() {
                                let c = &comps[ci];
                                for vy in 0..c.v { for hx in 0..c.h {
                                    let off = ((my * c.v + vy) * c.bw + mx * c.h + hx) * 64;
                                    decode_block(&mut br, &huff[sc.dct[k]], &huff[sc.act[k]], &mut coefs[ci][off..off + 64], &mut preds[k], &mut eobrun, &mut dmg, prog, &sc)?;
                                } }
                            }
                        }
                        Ok(())
                    })();
                    if let Err(e) = res { scan_err = Some(format!("{} (MCU {} of {})", e, mcu, total_mcu)); break; }
                    mcu += 1;
                }
                if let Some(e) = scan_err {
                    if !lim.lenient { return Err(e); }
                    info.warnings.push(format!("scan {} damaged: {}", scans + 1, e));
                }
                if dmg > 0 { info.warnings.push(format!("scan {}: {} coefficient index overflows (corrupt data)", scans + 1, dmg)); }
                scans += 1;
                br.find_marker();
                if br.marker == 0 { pos = d.len(); } else { pos = br.mpos - 1; }
                continue;
            }
            _ => {
                if m >= 0xE0 && m <= 0xEF { info.meta.push(("jpeg.app".to_string(), format!("APP{} segment \"{}\", {} bytes", m - 0xE0, app_text(seg), seg.len()))); }
            }
        }
        pos += 2 + len;
    }
    icc_parts.sort_by_key(|p| p.0);
    for (_, part) in icc_parts.iter() { if info.icc_data.len() + part.len() <= 16 << 20 { info.icc_data.extend_from_slice(part); } }
    if !got_sof { return err("bad_jpeg", "no frame header"); }
    if scans == 0 { return err("bad_jpeg", "no scan data"); }
    if !eoi { info.warnings.push("missing EOI marker".to_string()); info.end = d.len(); } else { info.end = pos; }
    let nc = comps.len();
    for i in 0..nc { if !qt_ok[comps[i].tq] { return err("bad_jpeg", "component uses a quantization table that was never defined"); } }
    // IDCT per component into planes (full size, or 1/2, 1/4, 1/8 by keeping only the low frequencies)
    let denom = match lim.denom { 2 => 2usize, 4 => 4, 8 => 8, _ => 1 };
    let nn = 8 / denom;
    let mut planes: Vec<Plane> = Vec::new();
    for ci in 0..nc {
        let c = &comps[ci];
        let stride = c.bw * nn;
        let mut data = vec![0u8; stride * c.bh * nn];
        let q = qt[c.tq];
        for by in 0..c.bh { for bx in 0..c.bw {
            let off = (by * c.bw + bx) * 64;
            let o = by * nn * stride + bx * nn;
            if nn == 8 { idct(&coefs[ci][off..off + 64], &q, &mut data[o..], stride); }
            else if nn == 1 {
                let dc = (coefs[ci][off] as i32 * q[0] as i32).clamp(-8191, 8191);
                data[o] = (((dc + 4) >> 3) + 128).clamp(0, 255) as u8;
            }
            else if nn == 4 { idct4(&coefs[ci][off..off + 64], &q, &mut data[o..], stride); }
            else { idct2(&coefs[ci][off..off + 64], &q, &mut data[o..], stride); }
        } }
        planes.push(Plane { data, stride });
        coefs[ci] = Vec::new();
    }
    // color conversion
    let transform: i32 = if nc == 3 {
        if jfif { 1 } else if adobe >= 0 { if adobe == 0 { 0 } else { 1 } } else if comps[0].id == b'R' && comps[1].id == b'G' && comps[2].id == b'B' { 0 } else { 1 }
    } else if nc == 4 { if adobe == 2 { 2 } else { 0 } } else { 0 };
    let (ow, oh) = ((w + denom - 1) / denom, (h + denom - 1) / denom);
    let mut img = Img::new(ow, oh);
    let mut rows: Vec<Vec<u8>> = Vec::new();
    for _ in 0..nc { rows.push(vec![0u8; ow]); }
    for y in 0..oh {
        for ci in 0..nc {
            let c = &comps[ci];
            let (swc, shc) = ((w * c.h + hmax * denom - 1) / (hmax * denom), (h * c.v + vmax * denom - 1) / (vmax * denom));
            up_row(&planes[ci], swc, shc, hmax / c.h, vmax / c.v, y, &mut rows[ci]);
        }
        let o = y * ow * 4;
        for x in 0..ow {
            let px = &mut img.px[o + x * 4..o + x * 4 + 4];
            px[3] = 255;
            if nc == 1 { let v = rows[0][x]; px[0] = v; px[1] = v; px[2] = v; continue; }
            if nc == 3 {
                let (yy, cb, cr) = (rows[0][x] as i32, rows[1][x] as i32 - 128, rows[2][x] as i32 - 128);
                if transform == 0 { px[0] = rows[0][x]; px[1] = rows[1][x]; px[2] = rows[2][x]; }
                else {
                    let r = yy + ((91881 * cr + 32768) >> 16);
                    let g = yy + ((-22554 * cb - 46802 * cr + 32768) >> 16);
                    let b = yy + ((116130 * cb + 32768) >> 16);
                    px[0] = clamp_i(r as i64, 0, 255) as u8; px[1] = clamp_i(g as i64, 0, 255) as u8; px[2] = clamp_i(b as i64, 0, 255) as u8;
                }
                continue;
            }
            // CMYK / YCCK
            let (mut c0, mut m0, mut y0) = (rows[0][x] as i32, rows[1][x] as i32, rows[2][x] as i32);
            let k0 = rows[3][x] as i32;
            if transform == 2 {
                let (cb, cr) = (m0 - 128, y0 - 128);
                let r = clamp_i((c0 + ((91881 * cr + 32768) >> 16)) as i64, 0, 255) as i32;
                let g = clamp_i((c0 + ((-22554 * cb - 46802 * cr + 32768) >> 16)) as i64, 0, 255) as i32;
                let b = clamp_i((c0 + ((116130 * cb + 32768) >> 16)) as i64, 0, 255) as i32;
                c0 = 255 - r; m0 = 255 - g; y0 = 255 - b;
            }
            if adobe >= 0 {
                px[0] = ((c0 * k0 + 127) / 255) as u8; px[1] = ((m0 * k0 + 127) / 255) as u8; px[2] = ((y0 * k0 + 127) / 255) as u8;
            } else {
                px[0] = (((255 - c0) * (255 - k0) + 127) / 255) as u8; px[1] = (((255 - m0) * (255 - k0) + 127) / 255) as u8; px[2] = (((255 - y0) * (255 - k0) + 127) / 255) as u8;
            }
        }
    }
    let _ = flt(0);
    if nc == 4 { info.color = format!("{}{}", if adobe >= 0 { "cmyk (Adobe)" } else { "cmyk" }, if prog { ", progressive" } else { "" }); }
    Ok(Decoded { frames: vec![img], info, scale: denom as u32 })
}

/// Image size from the frame header, without decoding anything.
pub fn peek(d: &[u8]) -> Option<(usize, usize)> {
    if d.len() < 4 || d[0] != 0xFF || d[1] != 0xD8 { return None; }
    let mut pos = 2usize;
    let mut n = 0;
    while pos + 4 <= d.len() && n < 1000 {
        n += 1;
        if d[pos] != 0xFF { pos += 1; continue; }
        let m = d[pos + 1];
        if m == 0xFF { pos += 1; continue; }
        if m == 0 || m == 0x01 || (m >= 0xD0 && m <= 0xD8) { pos += 2; continue; }
        if m == 0xD9 || m == 0xDA { return None; }
        let len = be16(d, pos + 2);
        if len < 2 { return None; }
        if m == 0xC0 || m == 0xC1 || m == 0xC2 {
            if pos + 9 > d.len() { return None; }
            return Some((be16(d, pos + 7), be16(d, pos + 5)));
        }
        pos += 2 + len;
    }
    None
}
