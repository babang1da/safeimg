// Baseline JPEG encoder (JFIF, standard Huffman tables, 4:2:0 or 4:4:4). Writes no metadata at all.
use crate::image::*;
use crate::jpegtab::*;

const ZZ: [usize; 64] = [0,1,8,16,9,2,3,10,17,24,32,25,18,11,4,5,12,19,26,33,40,48,41,34,27,20,13,6,7,14,21,28,35,42,49,56,57,50,43,36,29,22,15,23,30,37,44,51,58,59,52,45,38,31,39,46,53,60,61,54,47,55,62,63];

struct Out { b: Vec<u8>, acc: u32, n: u32 }
impl Out {
    fn bits(&mut self, v: u32, n: u32) {
        if n == 0 { return; }
        self.acc = (self.acc << n) | (v & ((1u32 << n) - 1)); self.n += n;
        while self.n >= 8 {
            let byte = ((self.acc >> (self.n - 8)) & 0xff) as u8;
            self.b.push(byte); if byte == 0xff { self.b.push(0); }
            self.n -= 8;
        }
        self.acc &= (1u32 << self.n) - 1;
    }
    fn flush(&mut self) { if self.n > 0 { let pad = 8 - self.n; self.bits((1u32 << pad) - 1, pad); } }
}

struct Code { code: [u32; 256], len: [u32; 256] }
fn mk(bits: &[u8; 16], vals: &[u8]) -> Code {
    let mut c = Code { code: [0; 256], len: [0; 256] };
    let (mut code, mut k) = (0u32, 0usize);
    for l in 1..17usize {
        for _ in 0..bits[l - 1] { if k < vals.len() { c.code[vals[k] as usize] = code; c.len[vals[k] as usize] = l as u32; } code += 1; k += 1; }
        code <<= 1;
    }
    c
}

fn nbits(v: i32) -> u32 { let a = v.unsigned_abs(); 32 - a.leading_zeros() }

fn block(o: &mut Out, blk: &[i32; 64], pred: &mut i32, dc: &Code, ac: &Code) {
    let diff = blk[0] - *pred; *pred = blk[0];
    let s = nbits(diff);
    o.bits(dc.code[s as usize], dc.len[s as usize]);
    if s > 0 { o.bits(if diff < 0 { (diff - 1) as u32 } else { diff as u32 }, s); }
    let mut run = 0u32;
    for k in 1..64 {
        let v = blk[ZZ[k]];
        if v == 0 { run += 1; continue; }
        while run > 15 { o.bits(ac.code[0xf0], ac.len[0xf0]); run -= 16; }
        let s = nbits(v);
        let sym = (run << 4 | s) as usize;
        o.bits(ac.code[sym], ac.len[sym]);
        o.bits(if v < 0 { (v - 1) as u32 } else { v as u32 }, s);
        run = 0;
    }
    if run > 0 { o.bits(ac.code[0], ac.len[0]); }
}

fn fdct(inp: &[f32; 64], cosm: &[f32; 64]) -> [f32; 64] {
    let mut t = [0f32; 64]; let mut r = [0f32; 64];
    for y in 0..8 { for u in 0..8 {
        let mut s = 0f32;
        for x in 0..8 { s += inp[y * 8 + x] * cosm[u * 8 + x]; }
        t[y * 8 + u] = s;
    } }
    for u in 0..8 { for v in 0..8 {
        let mut s = 0f32;
        for y in 0..8 { s += t[y * 8 + u] * cosm[v * 8 + y]; }
        r[v * 8 + u] = s;
    } }
    r
}

fn put16(b: &mut Vec<u8>, v: usize) { b.push((v >> 8) as u8); b.push(v as u8); }

/// Encode an image (alpha is ignored: flatten before). `quality` 1..100, `sub420` selects chroma subsampling.
pub fn encode(img: &Img, quality: u32, sub420: bool) -> Vec<u8> {
    let q = quality.clamp(1, 100);
    let scale = if q < 50 { 5000 / q } else { 200 - 2 * q };
    let mut ql = [0u16; 64]; let mut qc = [0u16; 64];
    for i in 0..64 {
        ql[i] = ((Q_LUM[i] as u32 * scale + 50) / 100).clamp(1, 255) as u16;
        qc[i] = ((Q_CHR[i] as u32 * scale + 50) / 100).clamp(1, 255) as u16;
    }
    let (w, h) = (img.w, img.h);
    let mut cosm = [0f32; 64];
    for u in 0..8 { for x in 0..8 {
        let cu = if u == 0 { (0.125f64).sqrt() } else { 0.5 };
        cosm[u * 8 + x] = (cu * ((2 * x + 1) as f64 * u as f64 * std::f64::consts::PI / 16.0).cos()) as f32;
    } }
    let (hs, vs) = if sub420 { (2usize, 2usize) } else { (1, 1) };
    let (mw, mh) = (8 * hs, 8 * vs);
    let (mcux, mcuy) = ((w + mw - 1) / mw, (h + mh - 1) / mh);
    let (pw, ph) = (mcux * mw, mcuy * mh);
    // planes with edge replication
    let mut yp = vec![0f32; pw * ph]; let mut cbp = vec![0f32; pw * ph]; let mut crp = vec![0f32; pw * ph];
    for y in 0..ph { for x in 0..pw {
        let (sx, sy) = (x.min(w - 1), y.min(h - 1));
        let p = &img.px[(sy * w + sx) * 4..(sy * w + sx) * 4 + 4];
        let (r, g, b) = (p[0] as f32, p[1] as f32, p[2] as f32);
        yp[y * pw + x] = 0.299 * r + 0.587 * g + 0.114 * b - 128.0;
        cbp[y * pw + x] = -0.168736 * r - 0.331264 * g + 0.5 * b;
        crp[y * pw + x] = 0.5 * r - 0.418688 * g - 0.081312 * b;
    } }
    let (cw, chh) = (pw / hs, ph / vs);
    let sub = |p: &Vec<f32>| -> Vec<f32> {
        if hs == 1 { return p.clone(); }
        let mut o = vec![0f32; cw * chh];
        for y in 0..chh { for x in 0..cw {
            o[y * cw + x] = (p[2 * y * pw + 2 * x] + p[2 * y * pw + 2 * x + 1] + p[(2 * y + 1) * pw + 2 * x] + p[(2 * y + 1) * pw + 2 * x + 1]) * 0.25;
        } }
        o
    };
    let cb = sub(&cbp); let cr = sub(&crp);
    let mut b: Vec<u8> = vec![0xff, 0xd8];
    // JFIF APP0 (no thumbnail, 1:1 aspect)
    b.extend_from_slice(&[0xff, 0xe0, 0, 16, b'J', b'F', b'I', b'F', 0, 1, 1, 0, 0, 1, 0, 1, 0, 0]);
    for (id, t) in [(0u8, &ql), (1u8, &qc)] {
        b.extend_from_slice(&[0xff, 0xdb, 0, 67, id]);
        for i in 0..64 { b.push(t[ZZ[i]] as u8); }
    }
    b.extend_from_slice(&[0xff, 0xc0]); put16(&mut b, 17);
    b.push(8); put16(&mut b, h); put16(&mut b, w); b.push(3);
    b.extend_from_slice(&[1, ((hs << 4) | vs) as u8, 0, 2, 0x11, 1, 3, 0x11, 1]);
    for (tc, bits, vals) in [(0x00u8, &DC_LUM_BITS[..], &DC_LUM_VALS[..]), (0x10, &AC_LUM_BITS[..], &AC_LUM_VALS[..]), (0x01, &DC_CHR_BITS[..], &DC_CHR_VALS[..]), (0x11, &AC_CHR_BITS[..], &AC_CHR_VALS[..])] {
        b.extend_from_slice(&[0xff, 0xc4]); put16(&mut b, 19 + vals.len()); b.push(tc);
        b.extend_from_slice(bits); b.extend_from_slice(vals);
    }
    b.extend_from_slice(&[0xff, 0xda, 0, 12, 3, 1, 0x00, 2, 0x11, 3, 0x11, 0, 63, 0]);
    let mut o = Out { b, acc: 0, n: 0 };
    let dcl = mk(&DC_LUM_BITS, &DC_LUM_VALS); let acl = mk(&AC_LUM_BITS, &AC_LUM_VALS);
    let dcc = mk(&DC_CHR_BITS, &DC_CHR_VALS); let acc = mk(&AC_CHR_BITS, &AC_CHR_VALS);
    let quant = |plane: &[f32], stride: usize, bx: usize, by: usize, qt: &[u16; 64]| -> [i32; 64] {
        let mut inp = [0f32; 64];
        for y in 0..8 { for x in 0..8 { inp[y * 8 + x] = plane[(by * 8 + y) * stride + bx * 8 + x]; } }
        let d = fdct(&inp, &cosm);
        let mut r = [0i32; 64];
        for i in 0..64 { let v = d[i] / qt[i] as f32; r[i] = if v >= 0.0 { (v + 0.5) as i32 } else { -((-v + 0.5) as i32) }; }
        r
    };
    let mut preds = [0i32; 3];
    for my in 0..mcuy { for mx in 0..mcux {
        for vy in 0..vs { for hx in 0..hs {
            let blk = quant(&yp, pw, mx * hs + hx, my * vs + vy, &ql);
            block(&mut o, &blk, &mut preds[0], &dcl, &acl);
        } }
        let blk = quant(&cb, cw, mx, my, &qc); block(&mut o, &blk, &mut preds[1], &dcc, &acc);
        let blk = quant(&cr, cw, mx, my, &qc); block(&mut o, &blk, &mut preds[2], &dcc, &acc);
    } }
    o.flush();
    o.b.extend_from_slice(&[0xff, 0xd9]);
    o.b
}
