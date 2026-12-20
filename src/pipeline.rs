// The clean pipeline: read, analyze, orient, resize, convert to 8-bit sRGB, strip metadata, re-encode, write.
use crate::image::*;
use crate::imgops::{self, Filter};
use crate::report::{self, Analysis};
use crate::{jpegenc, pngenc};
use std::io::Read;

#[derive(Clone)]
pub struct Opts {
    pub lim: Limits,
    pub max_side: usize,
    pub box_w: usize,
    pub box_h: usize,
    pub filter: Filter,
    pub quality: u32,
    pub sub444: bool,
    pub keep_orientation: bool,
    pub all_frames: bool,
    pub allow_polyglot: bool,
    pub bg: [u8; 3],
    pub format: String,
}

impl Opts {
    pub fn new() -> Opts {
        Opts { lim: Limits::default_limits(), max_side: 0, box_w: 0, box_h: 0, filter: Filter::Lanczos, quality: 85, sub444: false,
               keep_orientation: false, all_frames: false, allow_polyglot: false, bg: [255, 255, 255], format: String::new() }
    }
}

pub struct OutFile { pub path: String, pub format: String, pub w: usize, pub h: usize, pub bytes: usize }

/// Read a file (or stdin for "-") without ever holding more than max_bytes + 1 bytes.
pub fn read_input(path: &str, lim: &Limits) -> R<Vec<u8>> {
    if path == "-" {
        let mut buf: Vec<u8> = Vec::new();
        let mut chunk = vec![0u8; 65536];
        let mut stdin = std::io::stdin();
        loop {
            let n = match stdin.read(&mut chunk) { Ok(n) => n, Err(_) => return err("io", "cannot read stdin") };
            if n == 0 { break; }
            buf.extend_from_slice(&chunk[..n]);
            if buf.len() as u64 > lim.max_bytes { return err("too_large", &format!("input is larger than the limit of {} bytes", lim.max_bytes)); }
        }
        return Ok(buf);
    }
    let md = match std::fs::metadata(path) { Ok(m) => m, Err(_) => return err("io", &format!("cannot read {}", path)) };
    if md.len() > lim.max_bytes { return err("too_large", &format!("file is {} bytes, the limit is {}", md.len(), lim.max_bytes)); }
    match std::fs::read(path) { Ok(d) => Ok(d), Err(_) => err("io", &format!("cannot read {}", path)) }
}

pub fn out_format(path: &str, fallback: &str) -> R<String> {
    let e = report::ext_format(path);
    match e.as_str() {
        "png" => Ok("png".to_string()),
        "jpeg" => Ok("jpeg".to_string()),
        "" => if fallback.is_empty() { Ok("png".to_string()) } else { Ok(fallback.to_string()) },
        other => err("usage", &format!("cannot write .{} files; use .png or .jpg", other)),
    }
}

fn encode(img: &Img, fmt: &str, o: &Opts) -> Vec<u8> {
    if fmt == "jpeg" { return jpegenc::encode(&imgops::flatten(img, o.bg), o.quality, !o.sub444); }
    let opaque = !img.has_alpha || img.px.chunks(4).all(|p| p[3] == 255);
    if opaque {
        let mut rgb: Vec<u8> = Vec::with_capacity(img.w * img.h * 3);
        for p in img.px.chunks(4) { rgb.push(p[0]); rgb.push(p[1]); rgb.push(p[2]); }
        pngenc::encode(img.w, img.h, 3, &rgb)
    } else { pngenc::encode(img.w, img.h, 4, &img.px) }
}

pub fn process_image(img: &Img, orientation: u32, o: &Opts) -> Img {
    let orient = if o.keep_orientation { 1 } else { orientation };
    let swap = orient >= 5 && orient <= 8;
    let (mut tw, mut th) = (img.w, img.h);
    if o.box_w > 0 && o.box_h > 0 {
        let (bw, bh) = if swap { (o.box_h, o.box_w) } else { (o.box_w, o.box_h) };
        let s = (bw as f64 / img.w as f64).min(bh as f64 / img.h as f64);
        if s < 1.0 { tw = ((img.w as f64 * s).round() as usize).max(1); th = ((img.h as f64 * s).round() as usize).max(1); }
    } else if o.max_side > 0 {
        let (a, b) = imgops::fit(img.w, img.h, o.max_side); tw = a; th = b;
    }
    let r = if tw != img.w || th != img.h { imgops::resize(img, tw, th, o.filter) } else { img.clone() };
    imgops::orient(&r, orient)
}

/// Full job for one file. Returns the analysis and, when cleaned, the written files.
pub fn clean(inp: &str, outp: &str, o: &Opts) -> (Analysis, Vec<OutFile>, Option<String>) {
    let d = match read_input(inp, &o.lim) {
        Ok(d) => d,
        Err(e) => {
            let mut a = report::analyze(inp, &[], &o.lim, false, o.allow_polyglot);
            a.error = Some(e); a.bytes = 0; a.detected = "unknown".to_string(); a.decision = "rejected".to_string(); a.reason = a.error.clone().unwrap_or_default();
            return (a, Vec::new(), None);
        }
    };
    let mut a = report::analyze(inp, &d, &o.lim, o.all_frames, o.allow_polyglot);
    drop(d);
    if a.decision != "clean" { return (a, Vec::new(), None); }
    let fmt = match out_format(outp, &o.format) { Ok(f) => f, Err(e) => return (a, Vec::new(), Some(e)) };
    if inp != "-" && inp == outp { return (a, Vec::new(), Some("usage: output path is the input path; refusing to overwrite".to_string())); }
    let dec = match a.decoded.take() { Some(x) => x, None => return (a, Vec::new(), Some("internal: no decoded image".to_string())) };
    let orient = dec.info.orientation;
    let mut outs: Vec<OutFile> = Vec::new();
    let multi = dec.frames.len() > 1;
    let ext = if fmt == "jpeg" { "jpg" } else { "png" };
    for (i, f) in dec.frames.iter().enumerate() {
        let img = process_image(f, orient, o);
        let bytes = encode(&img, &fmt, o);
        let path = if multi {
            let stem = match outp.rfind('.') { Some(k) => &outp[..k], None => outp };
            format!("{}-{:03}.{}", stem, i, ext)
        } else { outp.to_string() };
        if outp != "-" {
            if std::fs::write(&path, &bytes).is_err() { return (a, outs, Some(format!("io: cannot write {}", path))); }
        } else {
            use std::io::Write;
            let _ = std::io::stdout().write_all(&bytes);
        }
        outs.push(OutFile { path, format: fmt.clone(), w: img.w, h: img.h, bytes: bytes.len() });
    }
    a.decoded = Some(dec);
    (a, outs, None)
}
