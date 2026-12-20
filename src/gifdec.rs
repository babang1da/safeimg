// GIF decoder (87a/89a): LZW, interlace, transparency, local palettes, disposal. First frame only, or all frames.
use crate::image::*;

fn le16(d: &[u8], o: usize) -> usize { if o + 2 > d.len() { 0 } else { d[o] as usize | (d[o + 1] as usize) << 8 } }

fn text(d: &[u8]) -> String {
    let mut s = String::new();
    for &c in d.iter().take(60) { if c >= 32 && c < 127 { s.push(c as char); } else { s.push('?'); } }
    s
}

/// Read sub-blocks starting at p; append to out (if given); returns position after the 0-length terminator.
fn sub_blocks(d: &[u8], mut p: usize, mut out: Option<&mut Vec<u8>>) -> R<usize> {
    loop {
        if p >= d.len() { return err("truncated", "GIF data block is cut off"); }
        let n = d[p] as usize; p += 1;
        if n == 0 { return Ok(p); }
        if p + n > d.len() { return err("truncated", "GIF data block is cut off"); }
        if let Some(o) = out.as_mut() { o.extend_from_slice(&d[p..p + n]); }
        p += n;
    }
}

fn lzw(data: &[u8], min: usize, npix: usize, out: &mut Vec<u8>) -> R<()> {
    if min < 2 || min > 8 { return err("bad_gif", "bad LZW minimum code size"); }
    let clear = 1usize << min; let eoi = clear + 1;
    let mut prefix = vec![0u16; 4096]; let mut suffix = vec![0u8; 4096];
    let mut next = eoi + 1; let mut size = min + 1;
    let mut prev: usize = usize::MAX;
    let (mut acc, mut nb, mut p) = (0u32, 0usize, 0usize);
    let mut tmp: Vec<u8> = Vec::new();
    while out.len() < npix {
        while nb < size { if p >= data.len() { return err("truncated", "GIF image data ends early"); } acc |= (data[p] as u32) << nb; p += 1; nb += 8; }
        let code = (acc & ((1u32 << size) - 1)) as usize; acc >>= size; nb -= size;
        if code == clear { next = eoi + 1; size = min + 1; prev = usize::MAX; continue; }
        if code == eoi { break; }
        if prev == usize::MAX {
            if code >= clear { return err("bad_gif", "bad first LZW code"); }
            out.push(code as u8); prev = code; continue;
        }
        let start = if code < next { code } else if code == next && next < 4096 { prev } else { return err("bad_gif", "LZW code out of range"); };
        tmp.clear();
        let mut c = start; let mut guard = 0;
        while c >= clear { tmp.push(suffix[c]); c = prefix[c] as usize; guard += 1; if guard > 4096 { return err("bad_gif", "LZW loop"); } }
        let fc = c as u8;
        tmp.push(fc);
        tmp.reverse();
        if code == next { tmp.push(fc); }
        let room = npix - out.len();
        if tmp.len() > room { tmp.truncate(room); }
        out.extend_from_slice(&tmp);
        if next < 4096 {
            prefix[next] = prev as u16; suffix[next] = fc; next += 1;
            if next == (1 << size) && size < 12 { size += 1; }
        }
        prev = code;
    }
    Ok(())
}

pub fn decode(d: &[u8], lim: &Limits, all_frames: bool) -> R<Decoded> {
    if d.len() < 13 || (&d[..6] != b"GIF87a" && &d[..6] != b"GIF89a") { return err("bad_signature", "not a GIF file"); }
    let mut info = Info::new("gif");
    let (mut w, mut h) = (le16(d, 6), le16(d, 8));
    let flags = d[10];
    let mut pos = 13usize;
    let mut gct: Vec<u8> = Vec::new();
    if flags & 0x80 != 0 {
        let n = 3usize << ((flags & 7) as usize + 1);
        if pos + n > d.len() { return err("truncated", "global color table is cut off"); }
        gct = d[pos..pos + n].to_vec(); pos += n;
    }
    let mut frames: Vec<Img> = Vec::new();
    let mut nframes = 0u64;
    let mut canvas: Option<Img> = None;
    let (mut trans, mut disposal): (i32, u32) = (-1, 0);
    let mut trailer = false; let mut stray = false;
    let mut total_px = 0u64;
    loop {
        if pos >= d.len() { break; }
        let b = d[pos]; pos += 1;
        if b == 0x3B { trailer = true; break; }
        if b == 0x21 {
            let ext_start = pos - 1;
            if pos >= d.len() { return err("truncated", "extension is cut off"); }
            let label = d[pos]; pos += 1;
            if label == 0xF9 {
                if pos + 6 <= d.len() && d[pos] >= 4 { disposal = ((d[pos + 1] >> 2) & 7) as u32; trans = if d[pos + 1] & 1 != 0 { d[pos + 4] as i32 } else { -1 }; }
                pos = sub_blocks(d, pos, None)?;
            } else if label == 0xFE {
                let mut c: Vec<u8> = Vec::new(); pos = sub_blocks(d, pos, Some(&mut c))?;
                info.meta.push(("comment".to_string(), format!("GIF comment: \"{}\" ({} bytes)", text(&c), c.len())));
            } else if label == 0xFF {
                let mut c: Vec<u8> = Vec::new(); pos = sub_blocks(d, pos, Some(&mut c))?;
                if c.len() >= 11 && &c[..11] == b"XMP DataXMP" { info.meta.push(("xmp".to_string(), format!("{} bytes", c.len()))); }
                else if c.len() >= 11 && &c[..11] != b"NETSCAPE2.0" && &c[..11] != b"ANIMEXTS1.0" { info.meta.push(("gif.application".to_string(), format!("application extension \"{}\", {} bytes", text(&c[..11]), c.len()))); }
            } else if label == 0x01 {
                pos = sub_blocks(d, pos, None)?;
                info.meta.push(("gif.plaintext".to_string(), "plain text extension".to_string()));
            } else { pos = sub_blocks(d, pos, None)?; }
            if label != 0xF9 && info.regions.len() < 4096 { info.regions.push((ext_start, pos)); }
            continue;
        }
        if b != 0x2C {
            if nframes == 0 { return err("bad_gif", &format!("unexpected block 0x{:02X} at byte {}", b, pos - 1)); }
            info.warnings.push(format!("unexpected byte 0x{:02X} at offset {} instead of a block or trailer", b, pos - 1));
            pos -= 1; stray = true; break;
        }
        if pos + 9 > d.len() { return err("truncated", "image descriptor is cut off"); }
        let (fx, fy, fw, fh) = (le16(d, pos), le16(d, pos + 2), le16(d, pos + 4), le16(d, pos + 6));
        let fl = d[pos + 8]; pos += 9;
        if w == 0 || h == 0 { w = fx + fw; h = fy + fh; }
        nframes += 1;
        if nframes > lim.max_frames { return err("too_many_frames", &format!("more than {} frames", lim.max_frames)); }
        let mut lct: Vec<u8> = Vec::new();
        if fl & 0x80 != 0 {
            let n = 3usize << ((fl & 7) as usize + 1);
            if pos + n > d.len() { return err("truncated", "local color table is cut off"); }
            lct = d[pos..pos + n].to_vec(); pos += n;
        }
        if pos >= d.len() { return err("truncated", "image data is cut off"); }
        let minc = d[pos] as usize; pos += 1;
        let need = frames.is_empty() || all_frames;
        if !need { pos = sub_blocks(d, pos, None)?; continue; }
        lim.check_dims(w as u64, h as u64)?;
        total_px += (w as u64) * (h as u64);
        if total_px > lim.max_pixels { return err("too_many_pixels", "total pixels over all GIF frames exceed the limit"); }
        info.width = w as u64; info.height = h as u64;
        let mut data: Vec<u8> = Vec::new();
        pos = sub_blocks(d, pos, Some(&mut data))?;
        if fw == 0 || fh == 0 { return err("bad_dimensions", "frame with zero size"); }
        lim.check_dims(fw as u64, fh as u64)?;
        let mut idx: Vec<u8> = Vec::with_capacity(if fw * fh < 4_000_000 { fw * fh } else { 4_000_000 });
        let res = lzw(&data, minc, fw * fh, &mut idx);
        if let Err(e) = res { if !lim.lenient || idx.is_empty() { return Err(e); } info.warnings.push(format!("frame {}: {}", nframes, e)); }
        if idx.len() < fw * fh {
            if !lim.lenient { return err("truncated", "GIF frame has fewer pixels than its size"); }
            idx.resize(fw * fh, 0);
        }
        let gray: Vec<u8> = if lct.is_empty() && gct.is_empty() { (0..768usize).map(|i| (i / 3) as u8).collect() } else { Vec::new() };
        let pal: &Vec<u8> = if !lct.is_empty() { &lct } else if !gct.is_empty() { &gct } else { &gray };
        let mut cv = match canvas.take() { Some(c) => c, None => Img::new(w, h) };
        let saved = if disposal == 3 { Some(cv.clone()) } else { None };
        for r in 0..fh {
            let yy = if fl & 0x40 != 0 {
                let p1 = (fh + 7) / 8; let p2 = (fh + 3) / 8; let p3 = (fh + 1) / 4;
                if r < p1 { r * 8 } else if r < p1 + p2 { (r - p1) * 8 + 4 } else if r < p1 + p2 + p3 { (r - p1 - p2) * 4 + 2 } else { (r - p1 - p2 - p3) * 2 + 1 }
            } else { r };
            let y = fy + yy;
            if y >= h { continue; }
            for c in 0..fw {
                let x = fx + c;
                if x >= w { continue; }
                let ix = idx[r * fw + c] as usize;
                let o = (y * w + x) * 4;
                if ix as i32 == trans {
                    if cv.px[o + 3] == 0 && ix * 3 + 2 < pal.len() { cv.px[o] = pal[ix * 3]; cv.px[o + 1] = pal[ix * 3 + 1]; cv.px[o + 2] = pal[ix * 3 + 2]; }
                    continue;
                }
                if ix * 3 + 2 < pal.len() { cv.px[o] = pal[ix * 3]; cv.px[o + 1] = pal[ix * 3 + 1]; cv.px[o + 2] = pal[ix * 3 + 2]; } else { cv.px[o] = 0; cv.px[o + 1] = 0; cv.px[o + 2] = 0; }
                cv.px[o + 3] = 255;
            }
        }
        cv.has_alpha = trans >= 0 || cv.px.chunks(4).any(|p| p[3] == 0);
        frames.push(cv.clone());
        // disposal
        if disposal == 2 {
            for y in fy..(fy + fh).min(h) { for x in fx..(fx + fw).min(w) { let o = (y * w + x) * 4; cv.px[o] = 0; cv.px[o + 1] = 0; cv.px[o + 2] = 0; cv.px[o + 3] = 0; } }
        } else if disposal == 3 { if let Some(s) = saved { cv = s; } }
        canvas = Some(cv);
        trans = -1; disposal = 0;
        if frames.len() == 1 && !all_frames { /* keep scanning to count the rest */ }
    }
    if nframes == 0 { return err("bad_gif", "no image in file"); }
    if frames.is_empty() { return err("bad_gif", "no decodable frame"); }
    info.frames = nframes;
    info.color = "palette".to_string();
    info.end = pos;
    if !trailer && !stray { info.warnings.push("missing GIF trailer".to_string()); info.end = d.len(); }
    if nframes > 1 { info.meta.push(("gif.animation".to_string(), format!("{} frames", nframes))); }
    Ok(Decoded { frames, info, scale: 1 })
}
