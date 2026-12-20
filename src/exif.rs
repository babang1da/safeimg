// EXIF / TIFF reader: orientation and privacy-relevant tags. Every read is bounds-checked and returns None past the end.
use crate::image::*;

fn u16_at(d: &[u8], o: usize, le: bool) -> Option<u32> {
    let e = o.checked_add(2)?;
    if e > d.len() { return None; }
    Some(if le { d[o] as u32 | (d[o + 1] as u32) << 8 } else { (d[o] as u32) << 8 | d[o + 1] as u32 })
}
fn u32_at(d: &[u8], o: usize, le: bool) -> Option<u32> {
    let e = o.checked_add(4)?;
    if e > d.len() { return None; }
    Some(if le { d[o] as u32 | (d[o + 1] as u32) << 8 | (d[o + 2] as u32) << 16 | (d[o + 3] as u32) << 24 }
         else { (d[o] as u32) << 24 | (d[o + 1] as u32) << 16 | (d[o + 2] as u32) << 8 | d[o + 3] as u32 })
}

struct Entry { tag: u32, typ: u32, count: u32, off: usize }

fn entries(d: &[u8], ifd: usize, le: bool) -> Vec<Entry> {
    let mut v: Vec<Entry> = Vec::new();
    let n = match u16_at(d, ifd, le) { Some(n) => n as usize, None => return v };
    for i in 0..n.min(512) {
        let o = ifd + 2 + i * 12;
        let (tag, typ, count) = match (u16_at(d, o, le), u16_at(d, o + 2, le), u32_at(d, o + 4, le)) {
            (Some(a), Some(b), Some(c)) => (a, b, c), _ => break };
        let sz = match typ { 1 | 2 | 6 | 7 => 1u64, 3 | 8 => 2, 4 | 9 | 11 => 4, 5 | 10 | 12 => 8, _ => 1 };
        let total = sz * count as u64;
        let off = if total <= 4 { o + 8 } else { match u32_at(d, o + 8, le) { Some(x) => x as usize, None => break } };
        v.push(Entry { tag, typ, count, off });
    }
    v
}

fn ascii(d: &[u8], e: &Entry) -> String {
    let mut s = String::new();
    let n = (e.count as usize).min(128);
    for i in 0..n {
        if e.off + i >= d.len() { break; }
        let c = d[e.off + i];
        if c == 0 { break; }
        if c >= 32 && c < 127 { s.push(c as char); } else { s.push('?'); }
    }
    s
}

fn rational(d: &[u8], off: usize, le: bool) -> Option<f64> {
    let n = u32_at(d, off, le)? as f64; let m = u32_at(d, off + 4, le)? as f64;
    if m == 0.0 { None } else { Some(n / m) }
}

fn deg(d: &[u8], e: &Entry, le: bool) -> Option<f64> {
    if e.typ != 5 || e.count < 3 { return None; }
    Some(rational(d, e.off, le)? + rational(d, e.off + 8, le)? / 60.0 + rational(d, e.off + 16, le)? / 3600.0)
}

/// Scan a TIFF block (the EXIF payload after "Exif\0\0"). Appends findings to `info.meta`; sets `info.orientation`.
pub fn scan(d: &[u8], info: &mut Info) {
    if d.len() < 8 { info.warnings.push("exif: block too short".to_string()); return; }
    let le = if d[0] == b'I' && d[1] == b'I' { true } else if d[0] == b'M' && d[1] == b'M' { false } else {
        info.warnings.push("exif: bad byte-order mark".to_string()); return; };
    if u16_at(d, 2, le) != Some(42) { info.warnings.push("exif: bad TIFF magic".to_string()); return; }
    let ifd0 = match u32_at(d, 4, le) { Some(x) => x as usize, None => return };
    let e0 = entries(d, ifd0, le);
    let (mut exif_ptr, mut gps_ptr) = (0usize, 0usize);
    let mut tags = 0usize;
    for e in &e0 {
        tags += 1;
        match e.tag {
            0x0112 => { if let Some(o) = u16_at(d, e.off, le) { if o >= 1 && o <= 8 { info.orientation = o; } } }
            0x010f => info.meta.push(("exif.make".to_string(), ascii(d, e))),
            0x0110 => info.meta.push(("exif.model".to_string(), ascii(d, e))),
            0x0131 => info.meta.push(("exif.software".to_string(), ascii(d, e))),
            0x0132 => info.meta.push(("exif.datetime".to_string(), ascii(d, e))),
            0x013b => info.meta.push(("exif.artist".to_string(), ascii(d, e))),
            0x8298 => info.meta.push(("exif.copyright".to_string(), ascii(d, e))),
            0x010e => info.meta.push(("exif.description".to_string(), ascii(d, e))),
            0x9c9b | 0x9c9d => info.meta.push(("exif.windows_author".to_string(), "present".to_string())),
            0x8769 => { exif_ptr = u32_at(d, e.off, le).unwrap_or(0) as usize; }
            0x8825 => { gps_ptr = u32_at(d, e.off, le).unwrap_or(0) as usize; }
            _ => {}
        }
    }
    if exif_ptr != 0 {
        for e in &entries(d, exif_ptr, le) {
            tags += 1;
            match e.tag {
                0xa431 => info.meta.push(("exif.body_serial".to_string(), ascii(d, e))),
                0xa435 => info.meta.push(("exif.lens_serial".to_string(), ascii(d, e))),
                0xa430 => info.meta.push(("exif.owner_name".to_string(), ascii(d, e))),
                0xa420 => info.meta.push(("exif.image_unique_id".to_string(), ascii(d, e))),
                0x9003 => info.meta.push(("exif.datetime_original".to_string(), ascii(d, e))),
                0x927c => info.meta.push(("exif.makernote".to_string(), format!("{} bytes", e.count))),
                0x9286 => info.meta.push(("exif.user_comment".to_string(), "present".to_string())),
                _ => {}
            }
        }
    }
    if gps_ptr != 0 {
        let g = entries(d, gps_ptr, le);
        let mut lat: Option<f64> = None; let mut lon: Option<f64> = None;
        let (mut ns, mut ew) = (b'N', b'E');
        for e in &g {
            match e.tag {
                1 => { if e.off < d.len() { ns = d[e.off]; } }
                2 => { lat = deg(d, e, le); }
                3 => { if e.off < d.len() { ew = d[e.off]; } }
                4 => { lon = deg(d, e, le); }
                _ => {}
            }
        }
        match (lat, lon) {
            (Some(a), Some(b)) => {
                let a = if ns == b'S' { -a } else { a }; let b = if ew == b'W' { -b } else { b };
                info.meta.push(("exif.gps".to_string(), format!("location {:.5},{:.5}", a, b)));
            }
            _ => { if !g.is_empty() { info.meta.push(("exif.gps".to_string(), format!("{} GPS tags", g.len()))); } }
        }
    }
    if tags == 0 && !e0.is_empty() { info.warnings.push("exif: no readable tags".to_string()); }
}
