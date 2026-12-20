// Command line: convert (default), check, batch, mcp.
use crate::image::*;
use crate::imgops;
use crate::json::esc;
use crate::pipeline::{self, Opts, OutFile};
use crate::report::{self, Analysis};

const HELP: &str = "safeimg: untrusted images in, clean images out
usage:
  safeimg IN -o OUT.png|OUT.jpg [options]     decode IN with memory-safe parsers, re-encode a clean image (IN or OUT may be - for stdin/stdout)
  safeimg check IN... [--json]                threat report only, writes nothing
  safeimg batch DIR -o OUTDIR [-r] [options]  clean every image in a directory (also: safeimg IN1 IN2... -o OUTDIR)
  safeimg mcp                                 MCP server on stdio (tools: safeimg_check, safeimg_clean)
  safeimg version
options:
  --max-side N        shrink so the longer side is at most N (never enlarges)
  --size WxH          shrink to fit inside WxH
  --filter F          lanczos (default) | area | bilinear | nearest
  --quality Q         JPEG quality 1-100 (default 85);  --444  no chroma subsampling
  --format png|jpg    output format for batch mode and extension-less -o (default: JPEG in -> JPEG out, everything else PNG)
  --bg RRGGBB         background for transparent pixels when writing JPEG (default ffffff)
  --keep-orientation  do not apply the EXIF orientation
  --exact             JPEG: decode at full size before shrinking (slower; default pre-scales in the DCT domain like libvips)
  --all-frames        write every GIF frame as OUT-000.png, OUT-001.png, ...
  --lenient           decode damaged/truncated files as far as possible instead of rejecting
  --allow-polyglot    convert even if ZIP/PHP/HTML/JS/SVG signatures are found (output is still re-encoded)
  --json              machine-readable report on stdout
limits (decompression bombs are refused before anything big is allocated):
  --max-pixels N (default 40000000)  --max-dim N (32768)  --max-bytes N (134217728)  --max-frames N (500)
exit code: 0 clean, 1 rejected (reason printed), 2 usage or I/O error
";

pub fn hint(code: &str) -> &'static str {
    match code {
        "too_many_pixels" | "too_large" => "raise --max-pixels / --max-dim / --max-bytes only if you trust the source",
        "too_many_frames" => "raise --max-frames only if you trust the source",
        "unsupported_format" => "convert it with a trusted tool first, or reject the upload",
        "polyglot" => "treat the file as hostile; --allow-polyglot re-encodes it anyway",
        "truncated" | "corrupt" | "bad_deflate" | "bad_zlib" | "bad_crc" => "--lenient decodes what it can",
        _ => "the file is malformed; reject it or re-export it from the source",
    }
}

fn split_reason(r: &str) -> (String, String) {
    match r.find(": ") { Some(i) => (r[..i].to_string(), r[i + 2..].to_string()), None => ("rejected".to_string(), r.to_string()) }
}

fn num(s: &str, name: &str) -> Result<u64, String> {
    match s.replace('_', "").parse::<u64>() { Ok(v) => Ok(v), Err(_) => Err(format!("error: {} needs a whole number, got `{}`; fix: e.g. {} 1024", name, s, name)) }
}

pub struct Args { pub opts: Opts, pub out: Option<String>, pub json: bool, pub recursive: bool, pub inputs: Vec<String>, pub quiet: bool }

pub fn parse(args: &[String]) -> Result<Args, String> {
    let mut a = Args { opts: Opts::new(), out: None, json: false, recursive: false, inputs: Vec::new(), quiet: false };
    let mut i = 0;
    while i < args.len() {
        let s = args[i].as_str();
        let mut val = |i: &mut usize| -> Result<String, String> {
            *i += 1;
            match args.get(*i) { Some(v) => Ok(v.clone()), None => Err(format!("error: {} needs a value; fix: see `safeimg --help`", s)) }
        };
        match s {
            "-o" | "--out" => { a.out = Some(val(&mut i)?); }
            "--json" => a.json = true,
            "-r" | "--recursive" => a.recursive = true,
            "-q" | "--quiet" => a.quiet = true,
            "--max-side" => { a.opts.max_side = num(&val(&mut i)?, s)? as usize; }
            "--size" => {
                let v = val(&mut i)?;
                let parts: Vec<&str> = v.split('x').collect();
                if parts.len() != 2 { return Err(format!("error: --size needs WxH, got `{}`; fix: --size 800x600", v)); }
                a.opts.box_w = num(parts[0], "--size")? as usize; a.opts.box_h = num(parts[1], "--size")? as usize;
            }
            "--filter" => { let v = val(&mut i)?; match imgops::parse_filter(&v) { Some(f) => a.opts.filter = f, None => return Err(format!("error: unknown filter `{}`; fix: lanczos, area, bilinear or nearest", v)) } }
            "--quality" => { let q = num(&val(&mut i)?, s)?; if q < 1 || q > 100 { return Err("error: --quality must be 1 to 100".to_string()); } a.opts.quality = q as u32; }
            "--444" => a.opts.sub444 = true,
            "--format" => { let v = val(&mut i)?; a.opts.format = match v.as_str() { "png" => "png".to_string(), "jpg" | "jpeg" => "jpeg".to_string(), _ => return Err(format!("error: unknown format `{}`; fix: png or jpg", v)) }; }
            "--bg" => {
                let v = val(&mut i)?; let v = v.trim_start_matches('#').to_string();
                if v.len() != 6 || !v.chars().all(|c| c.is_ascii_hexdigit()) { return Err(format!("error: --bg needs 6 hex digits, got `{}`", v)); }
                for k in 0..3 { a.opts.bg[k] = u8::from_str_radix(&v[k * 2..k * 2 + 2], 16).unwrap_or(255); }
            }
            "--keep-orientation" => a.opts.keep_orientation = true,
            "--exact" => a.opts.exact = true,
            "--all-frames" => a.opts.all_frames = true,
            "--lenient" => a.opts.lim.lenient = true,
            "--allow-polyglot" => a.opts.allow_polyglot = true,
            "--max-pixels" => { a.opts.lim.max_pixels = num(&val(&mut i)?, s)?; }
            "--max-dim" => { a.opts.lim.max_dim = num(&val(&mut i)?, s)?; }
            "--max-bytes" => { a.opts.lim.max_bytes = num(&val(&mut i)?, s)?; }
            "--max-frames" => { a.opts.lim.max_frames = num(&val(&mut i)?, s)?; }
            _ => {
                if s.starts_with("--") { return Err(format!("error: unknown option `{}`; fix: see `safeimg --help`", s)); }
                a.inputs.push(s.to_string());
            }
        }
        i += 1;
    }
    Ok(a)
}

fn kb(n: usize) -> String { if n >= 1_000_000 { format!("{:.1} MB", n as f64 / 1e6) } else { format!("{:.1} KB", n as f64 / 1e3) } }

fn rejected_line(a: &Analysis) -> String {
    let (code, msg) = split_reason(&a.reason);
    format!("rejected: {}: {} ({}); fix: {}", a.name, msg, code, hint(&code))
}

fn with_extra(json: &str, extra: &str) -> String { let t = json.trim_end_matches('}'); format!("{},{}}}", t, extra) }

pub fn out_json(outs: &[OutFile], ms: u64) -> String {
    let o: Vec<String> = outs.iter().map(|f| format!("{{\"path\":{},\"format\":{},\"width\":{},\"height\":{},\"bytes\":{}}}", esc(&f.path), esc(&f.format), f.w, f.h, f.bytes)).collect();
    format!("\"output\":[{}],\"ms\":{}", o.join(","), ms)
}

fn run_one(inp: &str, outp: &str, a: &Args) -> (i32, String) {
    let t0 = std::time::Instant::now();
    let (an, outs, e) = pipeline::clean(inp, outp, &a.opts);
    let ms = t0.elapsed().as_millis() as u64;
    if let Some(e) = e {
        let (code, msg) = split_reason(&e);
        if a.json { return (2, with_extra(&report::to_json(&an), &format!("\"error\":{{\"code\":{},\"message\":{}}}", esc(&code), esc(&msg)))); }
        return (2, format!("error: {}: {} ({})", inp, msg, code));
    }
    if an.decision != "clean" {
        if a.json { return (1, report::to_json(&an)); }
        return (1, rejected_line(&an));
    }
    if a.json { return (0, with_extra(&report::to_json(&an), &out_json(&outs, ms))); }
    let i = an.info.clone().unwrap_or(Info::new("?"));
    let mut s = String::new();
    for (k, o) in outs.iter().enumerate() {
        if k > 0 { s.push('\n'); }
        let mut extras: Vec<String> = Vec::new();
        if !i.meta.is_empty() { extras.push(format!("stripped {} metadata item(s)", i.meta.len())); }
        if let Some((_, n, k)) = &an.trailing { extras.push(format!("dropped {} trailing bytes ({})", n, k)); }
        s.push_str(&format!("{} -> {}  {} {}x{} -> {}x{}, {}{}, {}, {} ms", inp, o.path, an.detected, i.width, i.height, o.w, o.h,
            if extras.is_empty() { String::new() } else { extras.join(", ") + ", " }, "re-encoded", kb(o.bytes), ms));
    }
    if !i.warnings.is_empty() && !a.quiet { for w in &i.warnings { s.push_str(&format!("\nwarning: {}: {}", inp, w)); } }
    (0, s)
}

fn is_dir(p: &str) -> bool { std::fs::metadata(p).map(|m| m.is_dir()).unwrap_or(false) }

fn list_dir(dir: &str, rec: bool, out: &mut Vec<String>, depth: usize) {
    let rd = match std::fs::read_dir(dir) { Ok(r) => r, Err(_) => return };
    let mut names: Vec<String> = Vec::new();
    for e in rd { if let Ok(e) = e { names.push(e.file_name().to_string_lossy().to_string()); } }
    names.sort();
    for n in names {
        if n.starts_with('.') { continue; }
        let p = if dir.ends_with('/') { format!("{}{}", dir, n) } else { format!("{}/{}", dir, n) };
        let md = match std::fs::symlink_metadata(&p) { Ok(m) => m, Err(_) => continue };
        if md.is_dir() { if rec && depth < 16 { list_dir(&p, true, out, depth + 1); } }
        else if md.is_file() { out.push(p); }
    }
}

fn batch(files: Vec<String>, root: &str, a: &Args) -> i32 {
    let outdir = match &a.out { Some(o) => o.trim_end_matches('/').to_string(), None => { eprintln!("error: batch mode needs -o OUTDIR; fix: safeimg batch photos/ -o clean/"); return 2; } };
    if std::fs::create_dir_all(&outdir).is_err() { eprintln!("error: cannot create {}", outdir); return 2; }
    let (mut ok, mut rej, mut errs) = (0usize, 0usize, 0usize);
    let mut used: Vec<String> = Vec::new();
    let mut jsons: Vec<String> = Vec::new();
    let t0 = std::time::Instant::now();
    for f in files.iter() {
        let rel = if !root.is_empty() && f.starts_with(root) { f[root.len()..].trim_start_matches('/').to_string() } else { match f.rfind('/') { Some(i) => f[i + 1..].to_string(), None => f.clone() } };
        let (dirpart, base) = match rel.rfind('/') { Some(i) => (rel[..i].to_string(), rel[i + 1..].to_string()), None => (String::new(), rel.clone()) };
        let stem = match base.rfind('.') { Some(i) if i > 0 => base[..i].to_string(), _ => base.clone() };
        let target_dir = if dirpart.is_empty() { outdir.clone() } else { format!("{}/{}", outdir, dirpart) };
        if !dirpart.is_empty() && std::fs::create_dir_all(&target_dir).is_err() { eprintln!("error: cannot create {}", target_dir); errs += 1; continue; }
        let fmt_ext = if a.opts.format == "jpeg" || (a.opts.format.is_empty() && report::ext_format(&base) == "jpeg") { "jpg" } else { "png" };
        let mut out = format!("{}/{}.{}", target_dir, stem, fmt_ext);
        let mut n = 1;
        while used.contains(&out) { out = format!("{}/{}-{}.{}", target_dir, stem, n, fmt_ext); n += 1; }
        used.push(out.clone());
        let (rc, msg) = run_one(f, &out, a);
        if rc == 0 { ok += 1; } else if rc == 1 { rej += 1; } else { errs += 1; }
        if a.json { jsons.push(msg); } else if !a.quiet || rc != 0 { println!("{}", msg); }
    }
    if a.json { println!("[{}]", jsons.join(",")); }
    else { println!("{} cleaned, {} rejected, {} errors, {} files in {} ms", ok, rej, errs, files.len(), t0.elapsed().as_millis()); }
    if errs > 0 { 2 } else if rej > 0 { 1 } else { 0 }
}

fn check(a: &Args) -> i32 {
    let mut files: Vec<String> = Vec::new();
    for p in a.inputs.iter() { if is_dir(p) { list_dir(p, a.recursive, &mut files, 0); } else { files.push(p.clone()); } }
    if files.is_empty() { eprintln!("error: no input files; fix: safeimg check photo.jpg --json"); return 2; }
    let mut rc = 0; let mut js: Vec<String> = Vec::new();
    for f in files.iter() {
        let d = pipeline::read_input(f, &a.opts.lim);
        let an = match d {
            Ok(d) => report::analyze(f, &d, &a.opts.lim, false, a.opts.allow_polyglot),
            Err(e) => { let mut x = report::analyze(f, &[], &a.opts.lim, false, false); x.error = Some(e.clone()); x.reason = e; x.decision = "rejected".to_string(); x.detected = "unknown".to_string(); x.bytes = 0; x }
        };
        if an.decision != "clean" { rc = 1; }
        if a.json { js.push(report::to_json(&an)); } else { println!("{}", human(&an)); }
    }
    if a.json { if js.len() == 1 { println!("{}", js[0]); } else { println!("[{}]", js.join(",")); } }
    rc
}

fn human(a: &Analysis) -> String {
    let mut s = String::new();
    if a.decision == "clean" { s.push_str(&format!("clean: {}  {} {}", a.name, a.detected, match &a.info { Some(i) => format!("{}x{}", i.width, i.height), None => String::new() })); }
    else { s.push_str(&rejected_line(a)); }
    if !a.ext.is_empty() && a.ext != a.detected { s.push_str(&format!("\n  extension mismatch: named .{} but the bytes are {}", a.ext, a.detected)); }
    if let Some(i) = &a.info {
        for (k, v) in &i.meta { s.push_str(&format!("\n  metadata {}: {}", k, v)); }
        for w in &i.warnings { s.push_str(&format!("\n  malformed: {}", w)); }
    }
    if let Some((o, n, k)) = &a.trailing { s.push_str(&format!("\n  trailing data: {} bytes at offset {} ({})", n, o, k)); }
    for h in &a.hits { s.push_str(&format!("\n  polyglot sign: {} at offset {} ({})", h.kind, h.offset, h.place)); }
    s
}

pub fn run(args: Vec<String>) -> i32 {
    if args.is_empty() { print!("{}", HELP); return 2; }
    match args[0].as_str() {
        "-h" | "--help" | "help" => { print!("{}", HELP); return 0; }
        "version" | "--version" | "-V" => { println!("safeimg {}", crate::VERSION); return 0; }
        "mcp" => { return crate::mcp::serve(); }
        _ => {}
    }
    let (mode, rest) = match args[0].as_str() { "check" => ("check", &args[1..]), "batch" => ("batch", &args[1..]), "clean" | "convert" => ("convert", &args[1..]), _ => ("convert", &args[..]) };
    let a = match parse(rest) { Ok(a) => a, Err(e) => { eprintln!("{}", e); return 2; } };
    if mode == "check" { return check(&a); }
    if a.inputs.is_empty() { eprintln!("error: no input; fix: safeimg photo.jpg -o clean.png"); return 2; }
    let out_is_dir = match &a.out { Some(o) => is_dir(o) || o.ends_with('/'), None => false };
    if mode == "batch" || a.inputs.len() > 1 || is_dir(&a.inputs[0]) {
        let mut files: Vec<String> = Vec::new();
        let mut root = String::new();
        for p in a.inputs.iter() {
            if is_dir(p) { if a.inputs.len() == 1 { root = p.trim_end_matches('/').to_string(); } list_dir(p, a.recursive, &mut files, 0); } else { files.push(p.clone()); }
        }
        if files.is_empty() { eprintln!("error: no files found; fix: pass a directory with images (add -r to recurse)"); return 2; }
        return batch(files, &root, &a);
    }
    let _ = out_is_dir;
    let out = match &a.out { Some(o) => o.clone(), None => { eprintln!("error: no output; fix: safeimg {} -o clean.png (or `safeimg check {}` for a report only)", a.inputs[0], a.inputs[0]); return 2; } };
    let (rc, msg) = run_one(&a.inputs[0], &out, &a);
    if out == "-" { eprintln!("{}", msg); }
    else if rc == 0 || a.json { println!("{}", msg); } else { eprintln!("{}", msg); }
    rc
}
