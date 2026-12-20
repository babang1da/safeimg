// PNG decoder: all color types, bit depths 1-16, Adam7 interlace, tRNS. Output RGBA8.
use crate::image::*;
use crate::inflate;
use crate::exif;
use crate::pngenc;

fn be32(d: &[u8], o: usize) -> u32 {
    if o + 4 > d.len() { return 0; }
    (d[o] as u32) << 24 | (d[o + 1] as u32) << 16 | (d[o + 2] as u32) << 8 | d[o + 3] as u32
}

fn sample(cur: &[u8], i: usize, depth: usize) -> u32 {
    if depth == 8 { cur[i] as u32 }
    else if depth == 16 { (cur[2 * i] as u32) << 8 | cur[2 * i + 1] as u32 }
    else {
        let bit = i * depth;
        let shift = 8 - depth - (bit & 7);
        ((cur[bit >> 3] >> shift as u32) as u32) & ((1u32 << depth) - 1)
    }
}

fn scale(v: u32, depth: usize) -> u8 {
    if depth == 8 { v as u8 }
    else if depth == 16 { ((v * 255 + 32767) / 65535) as u8 }
    else { (v * 255 / ((1u32 << depth) - 1)) as u8 }
}

fn paeth(a: i32, b: i32, c: i32) -> i32 {
    let p = a + b - c;
    let (pa, pb, pc) = ((p - a).abs(), (p - b).abs(), (p - c).abs());
    if pa <= pb && pa <= pc { a } else if pb <= pc { b } else { c }
}

fn text_key(d: &[u8]) -> String {
    let mut s = String::new();
    for &c in d.iter().take(80) { if c == 0 { break; } if c >= 32 && c < 127 { s.push(c as char); } else { s.push('?'); } }
    s
}

pub fn decode(d: &[u8], lim: &Limits) -> R<Decoded> {
    if d.len() < 8 || d[0] != 0x89 || &d[1..8] != b"PNG\r\n\x1a\n" { return err("bad_signature", "not a PNG file"); }
    let t = pngenc::crc_table();
    let mut info = Info::new("png");
    let mut pos = 8usize;
    let (mut w, mut h) = (0u64, 0u64);
    let (mut depth, mut ct, mut interlace) = (0usize, 0usize, 0usize);
    let mut seen_ihdr = false; let mut seen_iend = false;
    let mut plte: Vec<u8> = Vec::new();
    let mut trns: Vec<u8> = Vec::new();
    let mut idat: Vec<u8> = Vec::new();
    let mut seen_idat = false; let mut idat_closed = false;
    let mut nchunks = 0usize;
    while pos + 8 <= d.len() {
        nchunks += 1;
        if nchunks > 100000 { return err("too_many_chunks", "more than 100000 chunks"); }
        let len = be32(d, pos) as usize;
        let ty = &d[pos + 4..pos + 8];
        let name = text_key(ty);
        if len > 0x7fffffff { return err("bad_chunk", &format!("chunk {} has length {} (over 2^31-1)", name, len)); }
        if pos + 12 + len > d.len() {
            if seen_idat { info.warnings.push(format!("chunk {} is truncated (declares {} bytes)", name, len)); break; }
            return err("truncated", &format!("chunk {} is cut off", name));
        }
        let body = &d[pos + 8..pos + 8 + len];
        let crc_ok = be32(d, pos + 8 + len) == pngenc::crc32(&t, &d[pos + 4..pos + 8 + len]);
        let critical = ty[0] & 0x20 == 0;
        if !crc_ok {
            if critical { return err("bad_crc", &format!("CRC mismatch in critical chunk {}", name)); }
            info.warnings.push(format!("CRC mismatch in chunk {}", name));
        }
        if !seen_ihdr && ty != b"IHDR" { return err("bad_chunk_order", "first chunk is not IHDR"); }
        if seen_idat && ty != b"IDAT" { idat_closed = true; }
        if ty != b"IDAT" && ty != b"IHDR" && ty != b"PLTE" && ty != b"IEND" && info.regions.len() < 4096 { info.regions.push((pos, pos + 12 + len)); }
        match ty {
            b"IHDR" => {
                if seen_ihdr { return err("bad_chunk_order", "second IHDR"); }
                if len != 13 { return err("bad_chunk", "IHDR length is not 13"); }
                w = be32(body, 0) as u64; h = be32(body, 4) as u64;
                depth = body[8] as usize; ct = body[9] as usize; interlace = body[12] as usize;
                if body[10] != 0 || body[11] != 0 { return err("bad_chunk", "unknown compression or filter method"); }
                if interlace > 1 { return err("bad_chunk", "unknown interlace method"); }
                let ok = match ct { 0 => depth == 1 || depth == 2 || depth == 4 || depth == 8 || depth == 16,
                                    3 => depth == 1 || depth == 2 || depth == 4 || depth == 8,
                                    2 | 4 | 6 => depth == 8 || depth == 16, _ => false };
                if !ok { return err("bad_chunk", &format!("invalid color type {} / bit depth {}", ct, depth)); }
                lim.check_dims(w, h)?;
                info.width = w; info.height = h; info.bit_depth = depth as u32;
                info.color = match ct { 0 => "gray", 2 => "rgb", 3 => "palette", 4 => "gray+alpha", _ => "rgba" }.to_string();
                seen_ihdr = true;
            }
            b"PLTE" => {
                if len % 3 != 0 || len == 0 || len > 768 { return err("bad_chunk", "bad PLTE length"); }
                plte = body.to_vec();
            }
            b"tRNS" => { trns = body.to_vec(); }
            b"IDAT" => {
                if idat_closed { return err("bad_chunk_order", "IDAT chunks are not contiguous"); }
                seen_idat = true;
                if (idat.len() as u64) + (len as u64) > lim.max_bytes { return err("too_large", "compressed image data too large"); }
                idat.extend_from_slice(body);
            }
            b"IEND" => { seen_iend = true; pos += 12 + len; break; }
            b"eXIf" => { exif::scan(body, &mut info); info.meta.push(("png.exif".to_string(), format!("{} bytes", len))); }
            b"tEXt" => { info.meta.push(("png.text".to_string(), format!("keyword \"{}\", {} bytes", text_key(body), len))); }
            b"zTXt" => { info.meta.push(("png.text".to_string(), format!("compressed keyword \"{}\", {} bytes", text_key(body), len))); }
            b"iTXt" => {
                let k = text_key(body);
                if k.starts_with("XML:com.adobe.xmp") { info.meta.push(("xmp".to_string(), format!("{} bytes", len))); }
                else { info.meta.push(("png.text".to_string(), format!("international keyword \"{}\", {} bytes", k, len))); }
            }
            b"iCCP" => {
                info.icc = true; info.meta.push(("icc".to_string(), format!("profile \"{}\", {} bytes", text_key(body), len)));
                if let Some(z) = body.iter().position(|&c| c == 0) { if z + 2 < body.len() && body[z + 1] == 0 { let mut o: Vec<u8> = Vec::new(); if inflate::inflate_zlib(&body[z + 2..], 16 << 20, &mut o).is_ok() { info.icc_data = o; } } }
            }
            b"tIME" => { info.meta.push(("png.time".to_string(), "modification time".to_string())); }
            b"acTL" => { info.warnings.push("APNG animation: only the default image is used".to_string()); }
            b"fcTL" | b"fdAT" | b"pHYs" | b"gAMA" | b"cHRM" | b"sRGB" | b"sBIT" | b"bKGD" | b"hIST" | b"sPLT" | b"cICP" | b"mDCV" | b"cLLI" | b"oFFs" | b"sCAL" | b"pCAL" | b"sTER" | b"iDOT" => {}
            _ => {
                if critical { return err("unknown_critical_chunk", &format!("unknown critical chunk {}", name)); }
                info.meta.push(("png.chunk".to_string(), format!("private chunk {} ({} bytes)", name, len)));
            }
        }
        pos += 12 + len;
    }
    if !seen_ihdr { return err("truncated", "no IHDR"); }
    if !seen_idat { return err("truncated", "no IDAT"); }
    if !seen_iend { info.warnings.push("missing IEND".to_string()); }
    info.end = pos;
    let ch = match ct { 0 => 1usize, 2 => 3, 3 => 1, 4 => 2, _ => 4 };
    if ct == 3 && plte.is_empty() { return err("bad_chunk", "palette image without PLTE"); }
    let bpp_bits = ch * depth;
    let bpp = if bpp_bits >= 8 { bpp_bits / 8 } else { 1 };
    let (wu, hu) = (w as usize, h as usize);
    let passes: Vec<(usize, usize, usize, usize)> = if interlace == 0 { vec![(0, 0, 1, 1)] }
        else { vec![(0, 0, 8, 8), (4, 0, 8, 8), (0, 4, 4, 8), (2, 0, 4, 4), (0, 2, 2, 4), (1, 0, 2, 2), (0, 1, 1, 2)] };
    let mut total: u64 = 0;
    for &(x0, y0, dx, dy) in &passes {
        let pw = if wu > x0 { (wu - x0 + dx - 1) / dx } else { 0 };
        let ph = if hu > y0 { (hu - y0 + dy - 1) / dy } else { 0 };
        if pw == 0 || ph == 0 { continue; }
        total += (ph as u64) * (((pw * bpp_bits + 7) / 8) as u64 + 1);
    }
    let mut raw: Vec<u8> = Vec::with_capacity(if total < 1_000_000 { total as usize } else { 1_000_000 });
    inflate::inflate_zlib(&idat, total as usize, &mut raw)?;
    if (raw.len() as u64) < total { return err("truncated", "image data is shorter than the header says"); }
    drop(idat);
    let mut img = Img::new(wu, hu);
    // tRNS
    let mut tg: i64 = -1; let mut trgb: [i64; 3] = [-1, -1, -1];
    if ct == 0 && trns.len() >= 2 { tg = ((trns[0] as i64) << 8 | trns[1] as i64) & ((1i64 << depth) - 1); }
    if ct == 2 && trns.len() >= 6 { for k in 0..3 { trgb[k] = ((trns[2 * k] as i64) << 8) | trns[2 * k + 1] as i64; } }
    let has_alpha = ct == 4 || ct == 6 || (ct == 3 && !trns.is_empty()) || tg >= 0 || trgb[0] >= 0;
    img.has_alpha = has_alpha;
    let mut rp = 0usize;
    for &(x0, y0, dx, dy) in &passes {
        let pw = if wu > x0 { (wu - x0 + dx - 1) / dx } else { 0 };
        let ph = if hu > y0 { (hu - y0 + dy - 1) / dy } else { 0 };
        if pw == 0 || ph == 0 { continue; }
        let rb = (pw * bpp_bits + 7) / 8;
        let mut prev = vec![0u8; rb];
        let mut cur = vec![0u8; rb];
        for py in 0..ph {
            let f = raw[rp];
            cur.copy_from_slice(&raw[rp + 1..rp + 1 + rb]);
            rp += 1 + rb;
            match f {
                0 => {}
                1 => { for i in bpp..rb { cur[i] = cur[i].wrapping_add(cur[i - bpp]); } }
                2 => { for i in 0..rb { cur[i] = cur[i].wrapping_add(prev[i]); } }
                3 => { for i in 0..rb {
                    let a = if i >= bpp { cur[i - bpp] as u32 } else { 0 };
                    cur[i] = cur[i].wrapping_add(((a + prev[i] as u32) / 2) as u8); } }
                4 => { for i in 0..rb {
                    let a = if i >= bpp { cur[i - bpp] as i32 } else { 0 };
                    let c = if i >= bpp { prev[i - bpp] as i32 } else { 0 };
                    cur[i] = cur[i].wrapping_add(paeth(a, prev[i] as i32, c) as u8); } }
                _ => { return err("bad_filter", &format!("unknown row filter {}", f)); }
            }
            let y = y0 + py * dy;
            for px in 0..pw {
                let x = x0 + px * dx;
                let o = (y * wu + x) * 4;
                let (r, g, b, a);
                match ct {
                    0 => { let s = sample(&cur, px, depth); let v = scale(s, depth); r = v; g = v; b = v; a = if tg >= 0 && s as i64 == tg { 0 } else { 255 }; }
                    2 => {
                        let (s0, s1, s2) = (sample(&cur, px * 3, depth), sample(&cur, px * 3 + 1, depth), sample(&cur, px * 3 + 2, depth));
                        r = scale(s0, depth); g = scale(s1, depth); b = scale(s2, depth);
                        a = if trgb[0] >= 0 && s0 as i64 == trgb[0] && s1 as i64 == trgb[1] && s2 as i64 == trgb[2] { 0 } else { 255 };
                    }
                    3 => {
                        let i = sample(&cur, px, depth) as usize;
                        if i * 3 + 2 < plte.len() { r = plte[i * 3]; g = plte[i * 3 + 1]; b = plte[i * 3 + 2]; } else { r = 0; g = 0; b = 0; }
                        a = if i < trns.len() { trns[i] } else { 255 };
                    }
                    4 => { let v = scale(sample(&cur, px * 2, depth), depth); r = v; g = v; b = v; a = scale(sample(&cur, px * 2 + 1, depth), depth); }
                    _ => {
                        r = scale(sample(&cur, px * 4, depth), depth); g = scale(sample(&cur, px * 4 + 1, depth), depth);
                        b = scale(sample(&cur, px * 4 + 2, depth), depth); a = scale(sample(&cur, px * 4 + 3, depth), depth);
                    }
                }
                img.px[o] = r; img.px[o + 1] = g; img.px[o + 2] = b; img.px[o + 3] = a;
            }
            std::mem::swap(&mut prev, &mut cur);
        }
    }
    if rp < raw.len() { info.warnings.push(format!("{} extra bytes of image data after the last row", raw.len() - rp)); }
    Ok(Decoded { frames: vec![img], info, scale: 1 })
}
