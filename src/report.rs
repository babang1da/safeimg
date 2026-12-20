// Threat report: real format by magic bytes, metadata, trailing data, polyglot signs, malformed parts, decision.
use crate::image::*;
use crate::json::esc;

/// Detect the real format from the first bytes. Returns a short lowercase name, or "unknown".
pub fn sniff(d: &[u8]) -> &'static str {
    if d.len() >= 8 && d[0] == 0x89 && &d[1..4] == b"PNG" { return "png"; }
    if d.len() >= 3 && d[0] == 0xFF && d[1] == 0xD8 && d[2] == 0xFF { return "jpeg"; }
    if d.len() >= 6 && (&d[..6] == b"GIF87a" || &d[..6] == b"GIF89a") { return "gif"; }
    if d.len() >= 12 && &d[..4] == b"RIFF" && &d[8..12] == b"WEBP" { return "webp"; }
    if d.len() >= 18 && d[0] == b'B' && d[1] == b'M' {
        let hs = d[14] as u32 | (d[15] as u32) << 8;
        if (hs == 12 || hs == 40 || hs == 52 || hs == 56 || hs == 64 || hs == 108 || hs == 124) && d[15] == 0 { return "bmp"; }
    }
    if d.len() >= 4 && ((&d[..4] == b"II*\0") || (&d[..4] == b"MM\0*")) { return "tiff"; }
    if d.len() >= 4 && &d[..4] == b"%PDF" { return "pdf"; }
    if d.len() >= 4 && &d[..4] == b"PK\x03\x04" { return "zip"; }
    if d.len() >= 4 && &d[..4] == b"\x7fELF" { return "elf"; }
    if d.len() >= 2 && &d[..2] == b"MZ" { return "pe"; }
    if d.len() >= 12 && &d[4..8] == b"ftyp" { return "heif/avif/mp4"; }
    if d.len() >= 4 && &d[..4] == b"8BPS" { return "psd"; }
    if d.len() >= 4 && d[0] == 0 && d[1] == 0 && d[2] == 1 && d[3] == 0 { return "ico"; }
    let head = &d[..d.len().min(2048)];
    let lower: Vec<u8> = head.iter().map(|c| c.to_ascii_lowercase()).collect();
    let has = |p: &[u8]| -> bool { lower.windows(p.len()).any(|w| w == p) };
    if has(b"<svg") { return "svg"; }
    if has(b"<html") || has(b"<!doctype html") || has(b"<script") { return "html"; }
    if has(b"<?php") { return "php"; }
    "unknown"
}

pub fn ext_format(name: &str) -> String {
    let base = match name.rfind('/') { Some(i) => &name[i + 1..], None => name };
    match base.rfind('.') {
        Some(i) => { let e = base[i + 1..].to_ascii_lowercase(); match e.as_str() { "jpg" | "jpeg" | "jpe" | "jfif" => "jpeg".to_string(), "tif" => "tiff".to_string(), _ => e } }
        None => String::new(),
    }
}

pub struct Hit { pub kind: String, pub offset: usize, pub place: String }

fn text_pats() -> Vec<(&'static [u8], &'static str)> {
    vec![(b"<?php", "php"), (b"<script", "javascript"), (b"<html", "html"), (b"<!doctype html", "html"), (b"<svg", "svg"), (b"<iframe", "html"),
         (b"javascript:", "javascript"), (b"<%@ page", "jsp"), (b"#!/bin/", "shell_script"), (b"#!/usr/bin", "shell_script"), (b"base64_decode(", "php"),
         (b"powershell", "powershell")]
}

fn bin_pats() -> Vec<(&'static [u8], &'static str)> {
    vec![(b"PK\x03\x04\x14\x00", "zip"), (b"PK\x03\x04\x0a\x00", "zip"), (b"PK\x03\x04\x2d\x00", "zip"), (b"PK\x05\x06\x00\x00", "zip"),
         (b"\x7fELF\x02\x01\x01", "elf"), (b"\x7fELF\x01\x01\x01", "elf"), (b"%PDF-1.", "pdf"), (b"%PDF-2.", "pdf"), (b"Rar!\x1a\x07", "rar"),
         (b"7z\xbc\xaf\x27\x1c", "7z"), (b"This program cannot be run", "pe_executable")]
}

/// Search the whole file for polyglot signs. `end` is where the image data ends: hits after it are "trailing".
pub fn polyglot(d: &[u8], end: usize, regions: &[(usize, usize)]) -> Vec<Hit> {
    let mut hits: Vec<Hit> = Vec::new();
    let tp = text_pats(); let bp = bin_pats();
    let mut first = [false; 256];
    for (p, _) in tp.iter() { first[p[0] as usize] = true; first[p[0].to_ascii_uppercase() as usize] = true; }
    for (p, _) in bp.iter() { first[p[0] as usize] = true; }
    let n = d.len();
    let mut spans: Vec<(usize, usize)> = regions.iter().map(|&(a, b)| (a.min(n), b.min(n))).collect();
    if end < n { spans.push((end, n)); }
    for &(sa, sb) in spans.iter() {
    let mut i = sa;
    while i < sb {
        if !first[d[i] as usize] { i += 1; continue; }
        let mut matched = false;
        for (p, k) in tp.iter() {
            if i + p.len() <= sb && d[i..i + p.len()].iter().zip(p.iter()).all(|(a, b)| a.to_ascii_lowercase() == *b) {
                hits.push(Hit { kind: k.to_string(), offset: i, place: if i >= end { "trailing".to_string() } else { "embedded".to_string() } });
                matched = true; break;
            }
        }
        if !matched {
            for (p, k) in bp.iter() {
                if i + p.len() <= sb && &d[i..i + p.len()] == *p {
                    hits.push(Hit { kind: k.to_string(), offset: i, place: if i >= end { "trailing".to_string() } else { "embedded".to_string() } });
                    break;
                }
            }
        }
        if hits.len() >= 64 { break; }
        i += 1;
    }
    }
    hits
}

pub fn trailing_kind(t: &[u8]) -> String {
    if t.iter().all(|&c| c == 0 || c == b' ' || c == b'\n' || c == b'\r' || c == b'\t') { return "padding".to_string(); }
    let s = sniff(t);
    if s != "unknown" { return s.to_string(); }
    let printable = t.iter().take(512).filter(|&&c| (c >= 32 && c < 127) || c == b'\n' || c == b'\r' || c == b'\t').count();
    if printable * 10 >= t.len().min(512) * 9 { "text".to_string() } else { "binary".to_string() }
}

pub struct Analysis {
    pub name: String,
    pub bytes: usize,
    pub detected: String,
    pub ext: String,
    pub info: Option<Info>,
    pub decoded: Option<Decoded>,
    pub trailing: Option<(usize, usize, String)>,
    pub hits: Vec<Hit>,
    pub error: Option<String>,
    pub decision: String,
    pub reason: String,
}

pub fn privacy_flags(meta: &[(String, String)]) -> Vec<String> {
    let mut f: Vec<String> = Vec::new();
    let mut add = |s: &str| { if !f.iter().any(|x| x == s) { f.push(s.to_string()); } };
    for (k, v) in meta {
        let k = k.as_str();
        if k == "exif.gps" { add("gps_location"); }
        else if k == "exif.body_serial" || k == "exif.lens_serial" || k == "exif.image_unique_id" { if !v.is_empty() { add("camera_serial"); } }
        else if k == "exif.owner_name" || k == "exif.artist" || k == "exif.windows_author" || k == "exif.copyright" { add("personal_name"); }
        else if k == "exif.make" || k == "exif.model" || k == "exif.software" { add("device_info"); }
        else if k == "exif.datetime" || k == "exif.datetime_original" || k == "png.time" { add("timestamp"); }
        else if k == "xmp" { add("xmp"); }
        else if k == "comment" || k == "png.text" || k == "exif.description" || k == "exif.user_comment" { add("comment_text"); }
        else if k == "iptc" { add("iptc"); }
        else if k == "exif.makernote" { add("makernote"); }
    }
    f
}

pub fn decision(a: &mut Analysis, allow_polyglot: bool) {
    if let Some(e) = &a.error { a.decision = "rejected".to_string(); a.reason = e.clone(); return; }
    if !allow_polyglot {
        let bad: Vec<&Hit> = a.hits.iter().collect();
        if !bad.is_empty() {
            let h = bad[0];
            a.decision = "rejected".to_string();
            a.reason = format!("polyglot: {} signature at offset {} ({}){}", h.kind, h.offset, h.place, if bad.len() > 1 { format!(" and {} more", bad.len() - 1) } else { String::new() });
            return;
        }
    }
    a.decision = "clean".to_string(); a.reason = String::new();
}

pub fn analyze(name: &str, d: &[u8], lim: &Limits, all_frames: bool, allow_polyglot: bool) -> Analysis {
    let detected = sniff(d).to_string();
    let mut a = Analysis { name: name.to_string(), bytes: d.len(), detected: detected.clone(), ext: ext_format(name), info: None, decoded: None,
                           trailing: None, hits: Vec::new(), error: None, decision: String::new(), reason: String::new() };
    if d.len() as u64 > lim.max_bytes { a.error = Some(format!("too_large: file is {} bytes, the limit is {}", d.len(), lim.max_bytes)); decision(&mut a, allow_polyglot); return a; }
    let res: R<Decoded> = match detected.as_str() {
        "png" => crate::pngdec::decode(d, lim),
        "jpeg" => crate::jpegdec::decode(d, lim),
        "gif" => crate::gifdec::decode(d, lim, all_frames),
        "bmp" => crate::bmpdec::decode(d, lim),
        "webp" => crate::webp::decode(d, lim),
        "svg" => err("unsupported_format", "SVG is a script-capable document format, not decoded; never put it through an image pipeline"),
        "unknown" => err("unsupported_format", "not a recognized image format (no PNG/JPEG/GIF/BMP/WebP magic bytes)"),
        other => err("unsupported_format", &format!("detected {}; only PNG, JPEG, GIF, BMP and WebP are decoded", other)),
    };
    let end;
    match res {
        Ok(dec) => { end = if dec.info.end > 0 && dec.info.end <= d.len() { dec.info.end } else { d.len() }; a.info = Some(dec.info.clone()); a.decoded = Some(dec); }
        Err(e) => {
            a.error = Some(e);
            if detected == "webp" { let i = crate::webp::probe(d); if i.width > 0 { end = if i.end > 0 && i.end <= d.len() { i.end } else { d.len() }; a.info = Some(i); } else { end = d.len(); } } else { end = d.len(); }
        }
    }
    if (a.error.is_none() || a.info.is_some()) && end < d.len() { let k = trailing_kind(&d[end..]); a.trailing = Some((end, d.len() - end, k)); }
    let regs: Vec<(usize, usize)> = match &a.info { Some(i) => i.regions.clone(), None => Vec::new() };
    a.hits = polyglot(d, end, &regs);
    decision(&mut a, allow_polyglot);
    a
}

fn jstr_list(v: &[String]) -> String { format!("[{}]", v.iter().map(|s| esc(s)).collect::<Vec<_>>().join(",")) }

pub fn to_json(a: &Analysis) -> String {
    let mut s = String::from("{");
    let base = match a.name.rfind('/') { Some(i) => &a.name[i + 1..], None => a.name.as_str() };
    let raw_ext = match base.rfind('.') { Some(i) => base[i + 1..].to_ascii_lowercase(), None => String::new() };
    s.push_str(&format!("\"file\":{},\"bytes\":{},\"detected_format\":{},\"extension\":{},\"extension_matches\":{}", esc(&a.name), a.bytes, esc(&a.detected), esc(&raw_ext),
        a.ext.is_empty() || a.ext == a.detected));
    if let Some(i) = &a.info {
        s.push_str(&format!(",\"width\":{},\"height\":{},\"frames\":{},\"color\":{},\"bit_depth\":{},\"orientation\":{}", i.width, i.height, i.frames, esc(&i.color), i.bit_depth, i.orientation));
        let meta: Vec<String> = i.meta.iter().map(|(k, v)| format!("{{\"kind\":{},\"detail\":{}}}", esc(k), esc(v))).collect();
        s.push_str(&format!(",\"metadata\":[{}]", meta.join(",")));
        s.push_str(&format!(",\"privacy\":{}", jstr_list(&privacy_flags(&i.meta))));
        if i.icc { let (dsc, act) = if i.icc_data.is_empty() { (String::new(), "ignored: profile could not be read".to_string()) } else { crate::icc::describe(&i.icc_data) }; s.push_str(&format!(",\"icc_profile\":{{\"description\":{},\"action\":{}}}", esc(&dsc), esc(&act))); }
        s.push_str(&format!(",\"malformed\":{}", jstr_list(&i.warnings)));
    }
    match &a.trailing {
        Some((o, n, k)) => s.push_str(&format!(",\"trailing_data\":{{\"offset\":{},\"bytes\":{},\"kind\":{}}}", o, n, esc(k))),
        None => s.push_str(",\"trailing_data\":null"),
    }
    let hits: Vec<String> = a.hits.iter().map(|h| format!("{{\"kind\":{},\"offset\":{},\"where\":{}}}", esc(&h.kind), h.offset, esc(&h.place))).collect();
    s.push_str(&format!(",\"polyglot\":[{}]", hits.join(",")));
    s.push_str(&format!(",\"decision\":{}", esc(&a.decision)));
    if a.decision == "rejected" {
        let (code, msg) = match a.reason.find(": ") { Some(i) => (&a.reason[..i], &a.reason[i + 2..]), None => ("rejected", a.reason.as_str()) };
        s.push_str(&format!(",\"reason\":{{\"code\":{},\"message\":{}}}", esc(code), esc(msg)));
    } else {
        let mut acts: Vec<String> = Vec::new();
        if let Some(i) = &a.info {
            if !i.meta.is_empty() { acts.push(format!("strip {} metadata item(s)", i.meta.len())); }
        }
        if let Some((_, n, _)) = &a.trailing { acts.push(format!("drop {} trailing byte(s)", n)); }
        if !a.hits.is_empty() { acts.push("polyglot signatures ignored by --allow-polyglot; output is re-encoded".to_string()); }
        acts.push("re-encode pixels".to_string());
        s.push_str(&format!(",\"actions\":{}", jstr_list(&acts)));
    }
    s.push('}');
    s
}
