// WebP: RIFF container analysis and a VP8L (lossless) decoder. Lossy VP8 and animation are reported but not decoded.
use crate::image::*;
use crate::exif;

fn le32(d: &[u8], o: usize) -> usize { if o + 4 > d.len() { 0 } else { d[o] as usize | (d[o + 1] as usize) << 8 | (d[o + 2] as usize) << 16 | (d[o + 3] as usize) << 24 } }
fn le24(d: &[u8], o: usize) -> usize { if o + 3 > d.len() { 0 } else { d[o] as usize | (d[o + 1] as usize) << 8 | (d[o + 2] as usize) << 16 } }

struct Chunk { tag: [u8; 4], start: usize, len: usize }

fn chunks(d: &[u8], info: &mut Info) -> Vec<Chunk> {
    let mut v: Vec<Chunk> = Vec::new();
    let riff_end = (le32(d, 4) + 8).min(d.len());
    let mut p = 12usize;
    while p + 8 <= riff_end && v.len() < 10000 {
        let len = le32(d, p + 4);
        let tag = [d[p], d[p + 1], d[p + 2], d[p + 3]];
        let start = p + 8;
        if start + len > riff_end { info.warnings.push(format!("chunk {} is cut off", String::from_utf8_lossy(&tag))); v.push(Chunk { tag, start, len: riff_end.saturating_sub(start) }); break; }
        v.push(Chunk { tag, start, len });
        p = start + len + (len & 1);
    }
    info.end = if le32(d, 4) + 8 <= d.len() { le32(d, 4) + 8 } else { d.len() };
    v
}

/// Container-level facts for the report, also used when the pixel data cannot be decoded.
pub fn probe(d: &[u8]) -> Info {
    let mut info = Info::new("webp");
    if d.len() < 20 || &d[..4] != b"RIFF" || &d[8..12] != b"WEBP" { return info; }
    let cs = chunks(d, &mut info);
    for c in cs.iter() {
        let body = &d[c.start..(c.start + c.len).min(d.len())];
        match &c.tag {
            b"VP8X" => { if body.len() >= 10 { info.width = le24(body, 4) as u64 + 1; info.height = le24(body, 7) as u64 + 1; if body[0] & 2 != 0 { info.meta.push(("webp.animation".to_string(), "animated WebP".to_string())); } } }
            b"VP8L" => { if body.len() >= 5 && body[0] == 0x2f && info.width == 0 { let b = (body[1] as u32) | (body[2] as u32) << 8 | (body[3] as u32) << 16 | (body[4] as u32) << 24; info.width = (b & 0x3fff) as u64 + 1; info.height = ((b >> 14) & 0x3fff) as u64 + 1; } info.color = "lossless".to_string(); }
            b"VP8 " => { if body.len() >= 10 && info.width == 0 { info.width = (body[6] as u64 | (body[7] as u64) << 8) & 0x3fff; info.height = (body[8] as u64 | (body[9] as u64) << 8) & 0x3fff; } info.color = "lossy".to_string(); }
            b"EXIF" => { let b = if body.len() >= 6 && &body[..6] == b"Exif\0\0" { &body[6..] } else { body }; info.meta.push(("exif".to_string(), format!("{} bytes", c.len))); exif::scan(b, &mut info); info.regions.push((c.start, c.start + c.len)); }
            b"XMP " => { info.meta.push(("xmp".to_string(), format!("{} bytes", c.len))); info.regions.push((c.start, c.start + c.len)); }
            b"ICCP" => { info.icc = true; info.meta.push(("icc".to_string(), format!("profile, {} bytes", c.len))); if c.len <= 16 << 20 { info.icc_data = body.to_vec(); } }
            b"ANIM" | b"ANMF" | b"ALPH" | b"VP8X" => {}
            _ => { info.meta.push(("webp.chunk".to_string(), format!("unknown chunk \"{}\", {} bytes", String::from_utf8_lossy(&c.tag), c.len))); info.regions.push((c.start, c.start + c.len)); }
        }
    }
    info
}

// ---------------- VP8L ----------------

struct Br<'a> { d: &'a [u8], pos: usize, acc: u64, n: u32, over: u32 }
impl<'a> Br<'a> {
    fn refill(&mut self) {
        while self.n <= 56 {
            if self.pos < self.d.len() { self.acc |= (self.d[self.pos] as u64) << self.n; self.pos += 1; } else { self.over += 8; }
            self.n += 8;
        }
    }
    fn bad(&self) -> bool { self.n < self.over }
    fn get(&mut self, k: u32) -> R<u32> {
        if k == 0 { return Ok(0); }
        if self.n < k { self.refill(); }
        let v = (self.acc & ((1u64 << k) - 1)) as u32;
        self.acc >>= k; self.n -= k;
        if self.bad() { return err("truncated", "WebP lossless data ends early"); }
        Ok(v)
    }
}

struct Huff { fast: Vec<u16>, count: [u16; 16], symbol: Vec<u16>, single: i32 }
const FB: u32 = 8;

fn build(lengths: &[u8]) -> R<Huff> {
    let mut count = [0u16; 16];
    let mut nz = 0usize; let mut last = 0usize;
    for (i, &l) in lengths.iter().enumerate() { if l > 15 { return err("bad_webp", "code length over 15"); } count[l as usize] += 1; if l != 0 { nz += 1; last = i; } }
    if nz == 0 { return err("bad_webp", "empty Huffman code"); }
    if nz == 1 { return Ok(Huff { fast: Vec::new(), count, symbol: Vec::new(), single: last as i32 }); }
    count[0] = 0;
    let mut left: i32 = 1;
    for l in 1..16 { left <<= 1; left -= count[l] as i32; if left < 0 { return err("bad_webp", "over-subscribed Huffman code"); } }
    if left != 0 { return err("bad_webp", "incomplete Huffman code"); }
    let mut offs = [0u16; 17];
    for l in 1..16 { offs[l + 1] = offs[l] + count[l]; }
    let mut symbol = vec![0u16; nz];
    let mut first = [0u32; 16]; let mut c = 0u32;
    for l in 1..16 { c = (c + if l == 1 { 0 } else { count[l - 1] as u32 }) << 1; first[l] = c; }
    let mut fast = vec![0u16; 1 << FB];
    for s in 0..lengths.len() {
        let l = lengths[s] as usize;
        if l == 0 { continue; }
        symbol[offs[l] as usize] = s as u16; offs[l] += 1;
        let cd = first[l]; first[l] += 1;
        if (l as u32) <= FB {
            let mut r = 0u32;
            for i in 0..l { if cd & (1 << i) != 0 { r |= 1 << (l - 1 - i); } }
            let ent = ((l as u16) << 12) | (s as u16);
            let mut k = r as usize;
            while k < (1usize << FB) { fast[k] = ent; k += 1usize << l; }
        }
    }
    Ok(Huff { fast, count, symbol, single: -1 })
}

fn dec(b: &mut Br, h: &Huff) -> R<u32> {
    if h.single >= 0 { return Ok(h.single as u32); }
    if b.n < 16 { b.refill(); }
    let e = h.fast[(b.acc & ((1u64 << FB) - 1)) as usize];
    if e != 0 {
        let l = (e >> 12) as u32; b.acc >>= l; b.n -= l;
        if b.bad() { return err("truncated", "WebP lossless data ends early"); }
        return Ok((e & 0xfff) as u32);
    }
    let (mut code, mut first, mut index) = (0i32, 0i32, 0i32);
    let mut a = b.acc;
    for len in 1..16usize {
        code |= (a & 1) as i32; a >>= 1;
        let cnt = h.count[len] as i32;
        if code - cnt < first {
            let idx = (index + (code - first)) as usize;
            if idx >= h.symbol.len() { return err("bad_webp", "bad Huffman code"); }
            b.acc >>= len as u32; b.n -= len as u32;
            if b.bad() { return err("truncated", "WebP lossless data ends early"); }
            return Ok(h.symbol[idx] as u32);
        }
        index += cnt; first += cnt; first <<= 1; code <<= 1;
    }
    err("bad_webp", "invalid Huffman code")
}

struct Group { h: [Huff; 5] }

const CLORDER: [usize; 19] = [17, 18, 0, 1, 2, 3, 4, 5, 16, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15];

fn read_code(b: &mut Br, alpha: usize) -> R<Huff> {
    let mut lens = vec![0u8; alpha];
    if b.get(1)? == 1 {
        let ns = b.get(1)? + 1;
        let first8 = b.get(1)? == 1;
        let s0 = b.get(if first8 { 8 } else { 1 })? as usize;
        if s0 >= alpha { return err("bad_webp", "symbol out of range"); }
        lens[s0] = 1;
        if ns == 2 { let s1 = b.get(8)? as usize; if s1 >= alpha { return err("bad_webp", "symbol out of range"); } lens[s1] = 1; }
        if ns == 2 && lens.iter().filter(|&&x| x != 0).count() == 1 { return build(&lens); }
        return build(&lens);
    }
    let nc = 4 + b.get(4)? as usize;
    let mut cl = [0u8; 19];
    for i in 0..nc { cl[CLORDER[i]] = b.get(3)? as u8; }
    let ch = build(&cl)?;
    let mut max_sym = alpha;
    if b.get(1)? == 1 {
        let nb = 2 + 2 * b.get(3)?;
        max_sym = 2 + b.get(nb)? as usize;
        if max_sym > alpha { return err("bad_webp", "max_symbol over alphabet size"); }
    }
    let (mut sym, mut prev) = (0usize, 8u8);
    while sym < alpha && max_sym > 0 {
        max_sym -= 1;
        let c = dec(b, &ch)?;
        if c < 16 { lens[sym] = c as u8; sym += 1; if c != 0 { prev = c as u8; } }
        else {
            let (rep, val): (usize, u8) = match c { 16 => (3 + b.get(2)? as usize, prev), 17 => (3 + b.get(3)? as usize, 0), _ => (11 + b.get(7)? as usize, 0) };
            if sym + rep > alpha { return err("bad_webp", "code length repeat overflows"); }
            for _ in 0..rep { lens[sym] = val; sym += 1; }
        }
    }
    build(&lens)
}

const DMAP: [(i32, i32); 120] = [(0,1),(1,0),(1,1),(-1,1),(0,2),(2,0),(1,2),(-1,2),(2,1),(-2,1),(2,2),(-2,2),(0,3),(3,0),(1,3),(-1,3),(3,1),(-3,1),(2,3),(-2,3),(3,2),(-3,2),(0,4),(4,0),(1,4),(-1,4),(4,1),(-4,1),(3,3),(-3,3),(2,4),(-2,4),(4,2),(-4,2),(0,5),(3,4),(-3,4),(4,3),(-4,3),(5,0),(1,5),(-1,5),(5,1),(-5,1),(2,5),(-2,5),(5,2),(-5,2),(4,4),(-4,4),(3,5),(-3,5),(5,3),(-5,3),(0,6),(6,0),(1,6),(-1,6),(6,1),(-6,1),(2,6),(-2,6),(6,2),(-6,2),(4,5),(-4,5),(5,4),(-5,4),(3,6),(-3,6),(6,3),(-6,3),(0,7),(7,0),(1,7),(-1,7),(5,5),(-5,5),(7,1),(-7,1),(4,6),(-4,6),(6,4),(-6,4),(2,7),(-2,7),(7,2),(-7,2),(3,7),(-3,7),(7,3),(-7,3),(5,6),(-5,6),(6,5),(-6,5),(8,0),(4,7),(-4,7),(7,4),(-7,4),(8,1),(8,2),(6,6),(-6,6),(8,3),(5,7),(-5,7),(7,5),(-7,5),(8,4),(6,7),(-6,7),(7,6),(-7,6),(8,5),(7,7),(-7,7),(8,6),(8,7)];

fn prefix_val(b: &mut Br, p: u32) -> R<u32> {
    if p < 4 { return Ok(p + 1); }
    let eb = (p - 2) >> 1;
    if eb > 24 { return err("bad_webp", "prefix code too large"); }
    let off = (2 + (p & 1)) << eb;
    Ok(off + b.get(eb)? + 1)
}

/// Decode an entropy-coded image of xs*ys ARGB pixels. `top` allows the meta prefix image.
fn read_image(b: &mut Br, xs: usize, ys: usize, top: bool) -> R<Vec<u32>> {
    let mut cache_bits = 0u32;
    if b.get(1)? == 1 { cache_bits = b.get(4)?; if cache_bits < 1 || cache_bits > 11 { return err("bad_webp", "bad color cache size"); } }
    let mut meta: Vec<u32> = Vec::new(); let mut mbits = 0u32; let mut mxs = 0usize;
    let mut ngroups = 1usize;
    if top && b.get(1)? == 1 {
        mbits = b.get(3)? + 2;
        mxs = (xs + (1 << mbits) - 1) >> mbits; let mys = (ys + (1 << mbits) - 1) >> mbits;
        meta = read_image(b, mxs, mys, false)?;
        let mut mx = 0u32;
        for p in meta.iter_mut() { *p = (*p >> 8) & 0xffff; if *p > mx { mx = *p; } }
        ngroups = mx as usize + 1;
        if ngroups > 8192 { return err("unsupported", "WebP image uses more than 8192 prefix-code groups"); }
    }
    let csize = if cache_bits > 0 { 1usize << cache_bits } else { 0 };
    let mut groups: Vec<Group> = Vec::new();
    for _ in 0..ngroups {
        let g = Group { h: [read_code(b, 256 + 24 + csize)?, read_code(b, 256)?, read_code(b, 256)?, read_code(b, 256)?, read_code(b, 40)?] };
        groups.push(g);
    }
    let total = xs * ys;
    let mut out: Vec<u32> = Vec::with_capacity(if total < 1_000_000 { total } else { 1_000_000 });
    let mut cache = vec![0u32; csize];
    let mut cur_group = 0usize;
    let mask = if mbits > 0 { (1usize << mbits) - 1 } else { 0 };
    let mut x = 0usize; let mut y = 0usize;
    while out.len() < total {
        if mbits > 0 && (x & mask) == 0 || out.len() == 0 {
            cur_group = if mbits > 0 { meta[(y >> mbits) * mxs + (x >> mbits)] as usize } else { 0 };
        }
        let g = &groups[cur_group];
        let s = dec(b, &g.h[0])?;
        if s < 256 {
            let r = dec(b, &g.h[1])?; let bl = dec(b, &g.h[2])?; let a = dec(b, &g.h[3])?;
            let px = (a << 24) | (r << 16) | (s << 8) | bl;
            out.push(px);
            if csize > 0 { cache[(px.wrapping_mul(0x1e35a7bd) >> (32 - cache_bits)) as usize] = px; }
            x += 1; if x == xs { x = 0; y += 1; }
        } else if s < 280 {
            let len = prefix_val(b, s - 256)? as usize;
            let dsym = dec(b, &g.h[4])?;
            let dc = prefix_val(b, dsym)? as usize;
            let dist = if dc > 120 { dc - 120 } else {
                let (xi, yi) = DMAP[dc - 1];
                let v = xi as i64 + yi as i64 * xs as i64;
                if v < 1 { 1 } else { v as usize }
            };
            if dist > out.len() { return err("bad_webp", "backward reference before the start"); }
            let n = len.min(total - out.len());
            let start = out.len() - dist;
            for k in 0..n {
                let px = out[start + k];
                out.push(px);
                if csize > 0 { cache[(px.wrapping_mul(0x1e35a7bd) >> (32 - cache_bits)) as usize] = px; }
            }
            let adv = x + n; y += adv / xs; x = adv % xs;
            if mbits > 0 && out.len() < total && (x & mask) != 0 { cur_group = meta[(y >> mbits) * mxs + (x >> mbits)] as usize; }
        } else {
            let ci = (s - 280) as usize;
            if ci >= csize { return err("bad_webp", "color cache index out of range"); }
            let px = cache[ci];
            out.push(px);
            cache[(px.wrapping_mul(0x1e35a7bd) >> (32 - cache_bits)) as usize] = px;
            x += 1; if x == xs { x = 0; y += 1; }
        }
    }
    Ok(out)
}

fn avg2(a: u32, b: u32) -> u32 {
    let mut r = 0u32;
    for s in [0u32, 8, 16, 24] { r |= ((((a >> s) & 255) + ((b >> s) & 255)) / 2) << s; }
    r
}
fn clamp8(v: i32) -> u32 { if v < 0 { 0 } else if v > 255 { 255 } else { v as u32 } }
fn add_px(a: u32, b: u32) -> u32 {
    let mut r = 0u32;
    for s in [0u32, 8, 16, 24] { r |= ((((a >> s) & 255) + ((b >> s) & 255)) & 255) << s; }
    r
}
fn predict(mode: u32, l: u32, t: u32, tr: u32, tl: u32) -> u32 {
    match mode {
        1 => l, 2 => t, 3 => tr, 4 => tl,
        5 => avg2(avg2(l, tr), t), 6 => avg2(l, tl), 7 => avg2(l, t), 8 => avg2(tl, t), 9 => avg2(t, tr),
        10 => avg2(avg2(l, tl), avg2(t, tr)),
        11 => {
            let (mut pl, mut pt) = (0i32, 0i32);
            for s in [0u32, 8, 16, 24] {
                let (cl, ct, ctl) = (((l >> s) & 255) as i32, ((t >> s) & 255) as i32, ((tl >> s) & 255) as i32);
                let p = cl + ct - ctl;
                pl += (p - cl).abs(); pt += (p - ct).abs();
            }
            if pl < pt { l } else { t }
        }
        12 => { let mut r = 0u32; for s in [0u32, 8, 16, 24] { r |= clamp8(((l >> s) & 255) as i32 + ((t >> s) & 255) as i32 - ((tl >> s) & 255) as i32) << s; } r }
        13 => { let a = avg2(l, t); let mut r = 0u32; for s in [0u32, 8, 16, 24] { let ca = ((a >> s) & 255) as i32; let cb = ((tl >> s) & 255) as i32; r |= clamp8(ca + (ca - cb) / 2) << s; } r }
        _ => 0xff000000,
    }
}

enum Tr { Pred(u32, Vec<u32>), Cross(u32, Vec<u32>), SubGreen, Index(Vec<u32>, u32) }

pub fn decode(d: &[u8], lim: &Limits) -> R<Decoded> {
    if d.len() < 20 || &d[..4] != b"RIFF" || &d[8..12] != b"WEBP" { return err("bad_signature", "not a WebP file"); }
    let mut info = probe(d);
    let mut tmp = Info::new("webp");
    let cs = chunks(d, &mut tmp);
    let mut vp8l: Option<&Chunk> = None; let mut other_pixel = false;
    for c in cs.iter() {
        if &c.tag == b"VP8L" && vp8l.is_none() { vp8l = Some(c); }
        if &c.tag == b"VP8 " || &c.tag == b"ANMF" { other_pixel = true; }
    }
    let c = match vp8l { Some(c) => c, None => {
        if other_pixel { return err("unsupported_format", "lossy (VP8) and animated WebP are not decoded in this version; only lossless WebP is"); }
        return err("bad_webp", "no image data chunk");
    } };
    let body = &d[c.start..(c.start + c.len).min(d.len())];
    if body.len() < 5 || body[0] != 0x2f { return err("bad_webp", "bad VP8L signature"); }
    let hdr = (body[1] as u32) | (body[2] as u32) << 8 | (body[3] as u32) << 16 | (body[4] as u32) << 24;
    let w = (hdr & 0x3fff) as usize + 1; let h = ((hdr >> 14) & 0x3fff) as usize + 1;
    let alpha_used = (hdr >> 28) & 1 == 1;
    if hdr >> 29 != 0 { return err("bad_webp", "unknown VP8L version"); }
    lim.check_dims(w as u64, h as u64)?;
    info.width = w as u64; info.height = h as u64; info.color = if alpha_used { "lossless rgba".to_string() } else { "lossless rgb".to_string() };
    let mut b = Br { d: &body[5..], pos: 0, acc: 0, n: 0, over: 0 };
    let mut trs: Vec<Tr> = Vec::new();
    let mut xs = w;
    let mut seen = [false; 4];
    while b.get(1)? == 1 {
        let t = b.get(2)? as usize;
        if seen[t] { return err("bad_webp", "transform used twice"); }
        seen[t] = true;
        match t {
            0 | 1 => {
                let bits = b.get(3)? + 2;
                let (bx, by) = ((xs + (1 << bits) - 1) >> bits, (h + (1 << bits) - 1) >> bits);
                let img = read_image(&mut b, bx, by, false)?;
                trs.push(if t == 0 { Tr::Pred(bits, img) } else { Tr::Cross(bits, img) });
            }
            2 => trs.push(Tr::SubGreen),
            _ => {
                let n = b.get(8)? as usize + 1;
                let mut tab = read_image(&mut b, n, 1, false)?;
                for i in 1..tab.len() { tab[i] = add_px(tab[i], tab[i - 1]); }
                let wb = if n <= 2 { 3 } else if n <= 4 { 2 } else if n <= 16 { 1 } else { 0 };
                trs.push(Tr::Index(tab, wb));
                xs = (xs + (1 << wb) - 1) >> wb;
            }
        }
    }
    let mut px = read_image(&mut b, xs, h, true)?;
    // inverse transforms, last read first
    let mut cur_w = xs;
    for t in trs.iter().rev() {
        match t {
            Tr::SubGreen => { for p in px.iter_mut() { let g = (*p >> 8) & 255; let r = (((*p >> 16) & 255) + g) & 255; let bl = ((*p & 255) + g) & 255; *p = (*p & 0xff00ff00) | (r << 16) | bl; } }
            Tr::Index(tab, wb) => {
                let fw = if *wb == 0 { cur_w } else { w };
                let mut o = vec![0u32; fw * h];
                let bpp = 8 >> *wb; let m = (1u32 << bpp) - 1;
                for y in 0..h { for x in 0..fw {
                    let src = px[y * cur_w + (x >> *wb)];
                    let idx = if *wb == 0 { (src >> 8) & 255 } else { ((src >> 8) >> (bpp * (x as u32 & ((1 << *wb) - 1)))) & m };
                    o[y * fw + x] = if (idx as usize) < tab.len() { tab[idx as usize] } else { 0 };
                } }
                px = o; cur_w = fw;
            }
            Tr::Cross(bits, tim) => {
                let bx = (cur_w + (1 << *bits) - 1) >> *bits;
                for y in 0..h { for x in 0..cur_w {
                    let t = tim[(y >> *bits) * bx + (x >> *bits)];
                    let (g2r, g2b, r2b) = ((t & 255) as u8 as i8 as i32, ((t >> 8) & 255) as u8 as i8 as i32, ((t >> 16) & 255) as u8 as i8 as i32);
                    let p = px[y * cur_w + x];
                    let g = ((p >> 8) & 255) as u8 as i8 as i32;
                    let mut r = ((p >> 16) & 255) as i32; let mut bl = (p & 255) as i32;
                    r = (r + ((g2r * g) >> 5)) & 255;
                    bl = (bl + ((g2b * g) >> 5) + ((r2b * (r as u8 as i8 as i32)) >> 5)) & 255;
                    px[y * cur_w + x] = (p & 0xff00ff00) | ((r as u32) << 16) | bl as u32;
                } }
            }
            Tr::Pred(bits, tim) => {
                let bx = (cur_w + (1 << *bits) - 1) >> *bits;
                for y in 0..h { for x in 0..cur_w {
                    let i = y * cur_w + x;
                    let pr = if y == 0 && x == 0 { 0xff000000 } else if y == 0 { px[i - 1] } else if x == 0 { px[i - cur_w] }
                        else {
                            let mode = (tim[(y >> *bits) * bx + (x >> *bits)] >> 8) & 15;
                            predict(mode, px[i - 1], px[i - cur_w], px[i - cur_w + 1], px[i - cur_w - 1])
                        };
                    px[i] = add_px(px[i], pr);
                } }
            }
        }
    }
    if cur_w != w { return err("bad_webp", "transform chain produced a wrong width"); }
    let mut img = Img::new(w, h);
    img.has_alpha = alpha_used;
    for (i, p) in px.iter().enumerate() {
        img.px[i * 4] = (p >> 16) as u8; img.px[i * 4 + 1] = (p >> 8) as u8; img.px[i * 4 + 2] = *p as u8;
        img.px[i * 4 + 3] = if alpha_used { (p >> 24) as u8 } else { 255 };
    }
    Ok(Decoded { frames: vec![img], info, scale: 1 })
}
