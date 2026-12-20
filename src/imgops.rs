// Image operations: orientation, resize (Lanczos / area / bilinear / nearest), compositing.
use crate::image::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Filter { Lanczos, Area, Bilinear, Nearest }

pub fn parse_filter(s: &str) -> Option<Filter> {
    match s { "lanczos" => Some(Filter::Lanczos), "area" | "box" => Some(Filter::Area), "bilinear" => Some(Filter::Bilinear), "nearest" => Some(Filter::Nearest), _ => None }
}

/// Apply an EXIF orientation (1..8) so that the pixels are upright.
pub fn orient(src: &Img, o: u32) -> Img {
    if o <= 1 || o > 8 { return src.clone(); }
    let (w, h) = (src.w, src.h);
    let (nw, nh) = if o >= 5 { (h, w) } else { (w, h) };
    let mut out = Img::new(nw, nh);
    out.has_alpha = src.has_alpha;
    for y in 0..nh { for x in 0..nw {
        let (sx, sy) = match o {
            2 => (w - 1 - x, y), 3 => (w - 1 - x, h - 1 - y), 4 => (x, h - 1 - y),
            5 => (y, x), 6 => (y, h - 1 - x), 7 => (w - 1 - y, h - 1 - x), _ => (w - 1 - y, x),
        };
        let (so, d) = ((sy * w + sx) * 4, (y * nw + x) * 4);
        out.px[d..d + 4].copy_from_slice(&src.px[so..so + 4]);
    } }
    out
}

fn premul(img: &mut Img) {
    for p in img.px.chunks_mut(4) {
        let a = p[3] as u32;
        if a != 255 { p[0] = ((p[0] as u32 * a + 127) / 255) as u8; p[1] = ((p[1] as u32 * a + 127) / 255) as u8; p[2] = ((p[2] as u32 * a + 127) / 255) as u8; }
    }
}
fn unpremul(img: &mut Img) {
    for p in img.px.chunks_mut(4) {
        let a = p[3] as u32;
        if a != 255 && a != 0 {
            p[0] = ((p[0] as u32 * 255 + a / 2) / a).min(255) as u8; p[1] = ((p[1] as u32 * 255 + a / 2) / a).min(255) as u8; p[2] = ((p[2] as u32 * 255 + a / 2) / a).min(255) as u8;
        }
    }
}

/// Flatten transparency onto a solid background (for formats without alpha).
pub fn flatten(img: &Img, bg: [u8; 3]) -> Img {
    let mut o = img.clone();
    o.has_alpha = false;
    for p in o.px.chunks_mut(4) {
        let a = p[3] as u32;
        if a != 255 { for k in 0..3 { p[k] = ((p[k] as u32 * a + bg[k] as u32 * (255 - a) + 127) / 255) as u8; } p[3] = 255; }
    }
    o
}

/// Integer box reduction by (fx, fy); partial blocks at the right/bottom edge are averaged over their real size.
fn reduce(src: &Img, fx: usize, fy: usize) -> Img {
    let (nw, nh) = ((src.w + fx - 1) / fx, (src.h + fy - 1) / fy);
    let mut out = Img::new(nw, nh);
    out.has_alpha = src.has_alpha;
    let mut acc = vec![0u32; nw * 4];
    for oy in 0..nh {
        for a in acc.iter_mut() { *a = 0; }
        let y0 = oy * fy; let y1 = (y0 + fy).min(src.h);
        for y in y0..y1 {
            let row = &src.px[y * src.w * 4..(y + 1) * src.w * 4];
            for ox in 0..nw {
                let x0 = ox * fx; let x1 = (x0 + fx).min(src.w);
                let mut s = [0u32; 4];
                for x in x0..x1 { let p = &row[x * 4..x * 4 + 4]; s[0] += p[0] as u32; s[1] += p[1] as u32; s[2] += p[2] as u32; s[3] += p[3] as u32; }
                for k in 0..4 { acc[ox * 4 + k] += s[k]; }
            }
        }
        for ox in 0..nw {
            let cnt = ((y1 - y0) * ((ox * fx + fx).min(src.w) - ox * fx)) as u32;
            for k in 0..4 { out.px[(oy * nw + ox) * 4 + k] = ((acc[ox * 4 + k] + cnt / 2) / cnt) as u8; }
        }
    }
    out
}

fn sinc(x: f64) -> f64 { if x == 0.0 { 1.0 } else { let p = std::f64::consts::PI * x; p.sin() / p } }

fn weight(f: Filter, x: f64) -> f64 {
    let x = x.abs();
    match f {
        Filter::Lanczos => if x < 3.0 { sinc(x) * sinc(x / 3.0) } else { 0.0 },
        Filter::Bilinear => if x < 1.0 { 1.0 - x } else { 0.0 },
        _ => if x < 0.5 { 1.0 } else { 0.0 },
    }
}

struct Coef { start: usize, w: Vec<f32> }

fn coefs(insz: usize, outsz: usize, f: Filter) -> Vec<Coef> {
    let scale = insz as f64 / outsz as f64;
    let mut v: Vec<Coef> = Vec::with_capacity(outsz);
    for i in 0..outsz {
        if f == Filter::Area {
            let (a, b) = (i as f64 * scale, (i as f64 + 1.0) * scale);
            let x0 = a.floor() as usize; let x1 = (b.ceil() as usize).min(insz);
            let mut w: Vec<f32> = Vec::new(); let mut sum = 0.0f64;
            for x in x0..x1 { let ov = (b.min(x as f64 + 1.0) - a.max(x as f64)).max(0.0); w.push(ov as f32); sum += ov; }
            if sum > 0.0 { for k in w.iter_mut() { *k = (*k as f64 / sum) as f32; } }
            v.push(Coef { start: x0.min(insz.saturating_sub(1)), w });
            continue;
        }
        if f == Filter::Nearest {
            let c = (((i as f64 + 0.5) * scale).floor() as usize).min(insz - 1);
            v.push(Coef { start: c, w: vec![1.0] }); continue;
        }
        let fs = if scale > 1.0 { scale } else { 1.0 };
        let support = (if f == Filter::Lanczos { 3.0 } else { 1.0 }) * fs;
        let center = (i as f64 + 0.5) * scale;
        let lo = (center - support + 0.5).floor().max(0.0) as usize;
        let hi = ((center + support + 0.5).floor().max(0.0) as usize).min(insz);
        let mut w: Vec<f32> = Vec::new(); let mut sum = 0.0f64;
        for x in lo..hi { let k = weight(f, (x as f64 - center + 0.5) / fs); w.push(k as f32); sum += k; }
        if sum != 0.0 { for k in w.iter_mut() { *k = (*k as f64 / sum) as f32; } }
        v.push(Coef { start: lo.min(insz.saturating_sub(1)), w });
    }
    v
}

fn q8(v: f32) -> u8 { let r = v + 0.5; if r <= 0.0 { 0 } else if r >= 255.0 { 255 } else { r as u8 } }

/// Resize to (nw, nh). Downscaling by 4x or more first box-reduces by an integer factor (like Pillow's reducing_gap).
pub fn resize(src: &Img, nw: usize, nh: usize, f: Filter) -> Img {
    if nw == src.w && nh == src.h { return src.clone(); }
    let nw = nw.max(1); let nh = nh.max(1);
    let mut work: Img;
    let mut base: &Img = src;
    let mut pm: Img;
    if src.has_alpha { pm = src.clone(); premul(&mut pm); base = &pm; }
    let mut reduced: Option<Img> = None;
    if f == Filter::Lanczos || f == Filter::Bilinear {
        let fx = (src.w / nw / 2).max(1); let fy = (src.h / nh / 2).max(1);
        if fx > 1 || fy > 1 { reduced = Some(reduce(base, fx, fy)); }
    }
    if let Some(r) = reduced { work = r; base = &work; }
    let (cw, ch) = (base.w, base.h);
    let hc = coefs(cw, nw, f); let vc = coefs(ch, nh, f);
    // horizontal pass
    let mut tmp = vec![0u8; nw * ch * 4];
    for y in 0..ch {
        let row = &base.px[y * cw * 4..(y + 1) * cw * 4];
        let trow = &mut tmp[y * nw * 4..(y + 1) * nw * 4];
        for x in 0..nw {
            let c = &hc[x];
            let (mut a0, mut a1, mut a2, mut a3) = (0f32, 0f32, 0f32, 0f32);
            let mut p = c.start * 4;
            for &k in c.w.iter() {
                if p + 4 > row.len() { break; }
                a0 += k * row[p] as f32; a1 += k * row[p + 1] as f32; a2 += k * row[p + 2] as f32; a3 += k * row[p + 3] as f32;
                p += 4;
            }
            trow[x * 4] = q8(a0); trow[x * 4 + 1] = q8(a1); trow[x * 4 + 2] = q8(a2); trow[x * 4 + 3] = q8(a3);
        }
    }
    let mut out = Img::new(nw, nh);
    out.has_alpha = src.has_alpha;
    let mut acc = vec![0f32; nw * 4];
    for y in 0..nh {
        let c = &vc[y];
        for a in acc.iter_mut() { *a = 0.0; }
        for (j, &k) in c.w.iter().enumerate() {
            let sy = c.start + j;
            if sy >= ch { break; }
            let trow = &tmp[sy * nw * 4..(sy + 1) * nw * 4];
            for i in 0..nw * 4 { acc[i] += k * trow[i] as f32; }
        }
        let orow = &mut out.px[y * nw * 4..(y + 1) * nw * 4];
        for i in 0..nw * 4 { orow[i] = q8(acc[i]); }
    }
    if src.has_alpha { unpremul(&mut out); }
    out
}

/// Size that fits inside max_side x max_side, keeping the aspect ratio. Never enlarges.
pub fn fit(w: usize, h: usize, max_side: usize) -> (usize, usize) {
    if max_side == 0 || (w <= max_side && h <= max_side) { return (w, h); }
    if w >= h { (max_side, ((h as u64 * max_side as u64 + w as u64 / 2) / w as u64).max(1) as usize) }
    else { (((w as u64 * max_side as u64 + h as u64 / 2) / h as u64).max(1) as usize, max_side) }
}
