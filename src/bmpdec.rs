// BMP decoder: 1/4/8-bit palette (incl. RLE4/RLE8), 16/24/32-bit, BITFIELDS, top-down and bottom-up, OS/2 core header.
use crate::image::*;

fn le16(d: &[u8], o: usize) -> u32 { if o + 2 > d.len() { 0 } else { d[o] as u32 | (d[o + 1] as u32) << 8 } }
fn le32(d: &[u8], o: usize) -> u32 { if o + 4 > d.len() { 0 } else { d[o] as u32 | (d[o + 1] as u32) << 8 | (d[o + 2] as u32) << 16 | (d[o + 3] as u32) << 24 } }

fn mask_ext(v: u32, m: u32) -> u8 {
    if m == 0 { return 0; }
    let sh = m.trailing_zeros();
    let bits = (m >> sh).trailing_ones();
    let x = ((v & m) >> sh) as u64 & ((1u64 << bits) - 1);
    if bits >= 8 { (x >> (bits - 8)) as u8 } else { (x * 255 / ((1u64 << bits) - 1)) as u8 }
}

pub fn decode(d: &[u8], lim: &Limits) -> R<Decoded> {
    if d.len() < 26 || d[0] != b'B' || d[1] != b'M' { return err("bad_signature", "not a BMP file"); }
    let mut info = Info::new("bmp");
    let off = le32(d, 10) as usize;
    let hs = le32(d, 14) as usize;
    let (w, hraw, bpp, comp, mut ncol): (i64, i64, u32, u32, usize);
    let mut masks = [0u32; 4];
    let mut palsz = 4usize;
    if hs == 12 {
        w = le16(d, 18) as i64; hraw = le16(d, 20) as i16 as i64; bpp = le16(d, 24); comp = 0; ncol = 0; palsz = 3;
    } else if hs >= 40 && hs <= 124 {
        if 14 + hs > d.len() { return err("truncated", "BMP header is cut off"); }
        w = le32(d, 18) as i32 as i64; hraw = le32(d, 22) as i32 as i64; bpp = le16(d, 28); comp = le32(d, 30); ncol = le32(d, 46) as usize;
        if hs >= 52 { masks = [le32(d, 54), le32(d, 58), le32(d, 62), if hs >= 56 { le32(d, 66) } else { 0 }]; }
    } else { return err("unsupported", &format!("BMP header size {}", hs)); }
    if w <= 0 || hraw == 0 { return err("bad_dimensions", "BMP width or height is zero or negative"); }
    let topdown = hraw < 0;
    let h = if hraw < 0 { -hraw } else { hraw };
    lim.check_dims(w as u64, h as u64)?;
    let (wu, hu) = (w as usize, h as usize);
    info.width = w as u64; info.height = h as u64; info.bit_depth = bpp;
    if comp == 4 || comp == 5 { return err("unsupported", "BMP with embedded JPEG/PNG data"); }
    if comp > 3 && comp != 6 { return err("unsupported", &format!("BMP compression {}", comp)); }
    if !(bpp == 1 || bpp == 2 || bpp == 4 || bpp == 8 || bpp == 16 || bpp == 24 || bpp == 32) { return err("bad_bmp", &format!("bit depth {}", bpp)); }
    if (comp == 1 && bpp != 8) || (comp == 2 && bpp != 4) { return err("bad_bmp", "RLE compression with wrong bit depth"); }
    let mut pos = 14 + hs;
    if comp == 3 || comp == 6 {
        if hs == 40 { // masks follow the header
            let n = if comp == 6 { 4 } else { 3 };
            if pos + 4 * n > d.len() { return err("truncated", "BMP bit masks are cut off"); }
            for i in 0..n { masks[i] = le32(d, pos + 4 * i); }
            pos += 4 * n;
        }
    } else if bpp == 16 { masks = [0x7c00, 0x03e0, 0x001f, 0]; }
    else if bpp == 32 { masks = [0x00ff0000, 0x0000ff00, 0x000000ff, 0]; }
    let mut pal: Vec<u8> = Vec::new();
    if bpp <= 8 {
        if ncol == 0 || ncol > (1usize << bpp) { ncol = 1usize << bpp; }
        if pos + ncol * palsz > d.len() { return err("truncated", "BMP palette is cut off"); }
        for i in 0..ncol { let o = pos + i * palsz; pal.push(d[o + 2]); pal.push(d[o + 1]); pal.push(d[o]); }
    }
    if off < 14 || off > d.len() { return err("bad_bmp", "pixel data offset is outside the file"); }
    if off > pos && info.regions.len() < 4096 { info.regions.push((pos + if bpp <= 8 { ncol * palsz } else { 0 }, off)); }
    let data = &d[off..];
    let mut img = Img::new(wu, hu);
    let row = |y: usize| -> usize { if topdown { y } else { hu - 1 - y } };
    if comp == 1 || comp == 2 {
        // RLE: pixels not covered stay palette index 0
        let mut idx = vec![0u8; wu * hu];
        let (mut x, mut y, mut p) = (0usize, 0usize, 0usize);
        while p + 1 < data.len() && y < hu {
            let (n, v) = (data[p] as usize, data[p + 1]); p += 2;
            if n > 0 {
                for i in 0..n {
                    let val = if comp == 1 { v } else if i % 2 == 0 { v >> 4 } else { v & 15 };
                    if x < wu && y < hu { idx[y * wu + x] = val; }
                    x += 1;
                }
            } else if v == 0 { x = 0; y += 1; }
            else if v == 1 { break; }
            else if v == 2 { if p + 1 >= data.len() { break; } x += data[p] as usize; y += data[p + 1] as usize; p += 2; }
            else {
                let cnt = v as usize;
                let nbytes = if comp == 1 { cnt } else { (cnt + 1) / 2 };
                for i in 0..cnt {
                    let val = if comp == 1 { if p + i < data.len() { data[p + i] } else { 0 } }
                              else { let b = if p + i / 2 < data.len() { data[p + i / 2] } else { 0 }; if i % 2 == 0 { b >> 4 } else { b & 15 } };
                    if x < wu && y < hu { idx[y * wu + x] = val; }
                    x += 1;
                }
                p += nbytes + (nbytes & 1);
            }
        }
        for y in 0..hu { for x in 0..wu {
            let i = idx[y * wu + x] as usize;
            let o = (row(y) * wu + x) * 4;
            if i * 3 + 2 < pal.len() { img.px[o] = pal[i * 3]; img.px[o + 1] = pal[i * 3 + 1]; img.px[o + 2] = pal[i * 3 + 2]; }
            img.px[o + 3] = 255;
        } }
    } else {
        let rb = (((wu as u64) * (bpp as u64) + 31) / 32 * 4) as usize;
        if (rb as u64) * (hu as u64) > data.len() as u64 { return err("truncated", "BMP pixel data is shorter than the header says"); }
        let has_a = masks[3] != 0 && (bpp == 32 || bpp == 16);
        img.has_alpha = has_a;
        for y in 0..hu {
            let r = &data[y * rb..(y + 1) * rb];
            let ro = row(y) * wu * 4;
            for x in 0..wu {
                let o = ro + x * 4;
                let (cr, cg, cb, ca);
                if bpp <= 8 {
                    let bit = x * bpp as usize;
                    let v = ((r[bit >> 3] >> (8 - bpp as usize - (bit & 7)) as u32) & ((1u32 << bpp) - 1) as u8) as usize;
                    if v * 3 + 2 < pal.len() { cr = pal[v * 3]; cg = pal[v * 3 + 1]; cb = pal[v * 3 + 2]; } else { cr = 0; cg = 0; cb = 0; }
                    ca = 255;
                } else if bpp == 24 { cb = r[x * 3]; cg = r[x * 3 + 1]; cr = r[x * 3 + 2]; ca = 255; }
                else {
                    let v = if bpp == 16 { le16(r, x * 2) } else { le32(r, x * 4) };
                    cr = mask_ext(v, masks[0]); cg = mask_ext(v, masks[1]); cb = mask_ext(v, masks[2]);
                    ca = if has_a { mask_ext(v, masks[3]) } else { 255 };
                }
                img.px[o] = cr; img.px[o + 1] = cg; img.px[o + 2] = cb; img.px[o + 3] = ca;
            }
        }
    }
    info.color = if bpp <= 8 { "palette".to_string() } else { "rgb".to_string() };
    // BMP has no end marker: the file size field says where it should end
    let declared = le32(d, 2) as usize;
    info.end = if declared >= off && declared <= d.len() { declared } else { d.len() };
    Ok(Decoded { frames: vec![img], info, scale: 1 })
}
