// MCP server over stdio (newline-delimited JSON-RPC 2.0). Tools: safeimg_check, safeimg_clean.
use crate::json::{self, esc, J};
use crate::pipeline::{self, Opts};
use crate::report;
use crate::imgops;
use std::io::{BufRead, Write};

const TOOLS: &str = r#"[{"name":"safeimg_check","description":"Threat report for an untrusted image file, without writing anything: real format by magic bytes vs extension, dimensions, metadata found (EXIF GPS location, camera serial, XMP, comments), trailing data after the image end, polyglot signs (ZIP/PHP/HTML/JS/SVG inside), malformed parts, and the decision (clean or rejected, with the reason). The image is decoded by memory-safe parsers with decompression-bomb limits. Call this before you open, display or forward any image you did not make yourself.","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"Path of the image file."},"max_pixels":{"type":"integer","description":"Decompression-bomb limit, default 40000000."}},"required":["path"]}},{"name":"safeimg_clean","description":"Decode an untrusted image and write a clean copy: all metadata stripped, orientation applied, 8-bit sRGB, re-encoded as PNG or JPEG, optionally resized. Refuses (isError) when the file is a decompression bomb, malformed, an unsupported format or a polyglot. Returns the threat report as JSON plus the output path. Use the output file, never the original.","inputSchema":{"type":"object","properties":{"path":{"type":"string","description":"Input image file."},"output":{"type":"string","description":"Output file, .png or .jpg."},"max_side":{"type":"integer","description":"Shrink so the longer side is at most this many pixels."},"quality":{"type":"integer","description":"JPEG quality 1-100, default 85."},"filter":{"type":"string","enum":["lanczos","area","bilinear","nearest"]},"max_pixels":{"type":"integer"},"allow_polyglot":{"type":"boolean"}},"required":["path","output"]}}]"#;

fn reply(id: &str, result: &str) { let mut o = std::io::stdout(); let _ = writeln!(o, "{{\"jsonrpc\":\"2.0\",\"id\":{},\"result\":{}}}", id, result); let _ = o.flush(); }
fn reply_err(id: &str, code: i32, msg: &str) { let mut o = std::io::stdout(); let _ = writeln!(o, "{{\"jsonrpc\":\"2.0\",\"id\":{},\"error\":{{\"code\":{},\"message\":{}}}}}", id, code, esc(msg)); let _ = o.flush(); }
fn id_of(m: &J) -> String { match m.get("id") { Some(J::Num(n)) => json::num(*n), Some(J::Str(s)) => esc(s), _ => "null".to_string() } }
fn tool_text(text: &str, is_err: bool) -> String { format!("{{\"content\":[{{\"type\":\"text\",\"text\":{}}}],\"isError\":{}}}", esc(text), is_err) }

fn opts_from(a: &J) -> Opts {
    let mut o = Opts::new();
    if let Some(v) = a.get("max_side").and_then(|x| x.as_f64()) { if v >= 1.0 && v < 1e9 { o.max_side = v as usize; } }
    if let Some(v) = a.get("quality").and_then(|x| x.as_f64()) { if v >= 1.0 && v <= 100.0 { o.quality = v as u32; } }
    if let Some(v) = a.get("max_pixels").and_then(|x| x.as_f64()) { if v >= 1.0 && v < 1e12 { o.lim.max_pixels = v as u64; } }
    if let Some(f) = a.get("filter").and_then(|x| x.as_str()) { if let Some(f) = imgops::parse_filter(f) { o.filter = f; } }
    if let Some(J::Bool(b)) = a.get("allow_polyglot") { o.allow_polyglot = *b; }
    o
}

fn call_check(a: &J) -> String {
    let path = a.get("path").and_then(|s| s.as_str()).unwrap_or("");
    if path.is_empty() { return tool_text("error: `path` is required; fix: pass the image file path", true); }
    let o = opts_from(a);
    let an = match pipeline::read_input(path, &o.lim) {
        Ok(d) => report::analyze(path, &d, &o.lim, false, o.allow_polyglot),
        Err(e) => { let mut x = report::analyze(path, &[], &o.lim, false, false); x.error = Some(e.clone()); x.reason = e; x.decision = "rejected".to_string(); x.detected = "unknown".to_string(); x.bytes = 0; x }
    };
    tool_text(&report::to_json(&an), false)
}

fn call_clean(a: &J) -> String {
    let path = a.get("path").and_then(|s| s.as_str()).unwrap_or("");
    let out = a.get("output").and_then(|s| s.as_str()).unwrap_or("");
    if path.is_empty() || out.is_empty() { return tool_text("error: `path` and `output` are required; fix: {\"path\":\"in.jpg\",\"output\":\"clean.png\"}", true); }
    let o = opts_from(a);
    let t0 = std::time::Instant::now();
    let (an, outs, e) = pipeline::clean(path, out, &o);
    let ms = t0.elapsed().as_millis() as u64;
    let base = report::to_json(&an);
    if let Some(e) = e { return tool_text(&format!("error: {}\n{}", e, base), true); }
    if an.decision != "clean" { return tool_text(&format!("rejected: {}\n{}", an.reason, base), true); }
    let t = base.trim_end_matches('}');
    tool_text(&format!("{},{}}}", t, crate::cli::out_json(&outs, ms)), false)
}

pub fn serve() -> i32 {
    let stdin = std::io::stdin();
    for line in stdin.lock().lines() {
        let line = match line { Ok(l) => l, Err(_) => break };
        if line.trim().is_empty() { continue; }
        let m = match json::parse(&line) { Ok(m) => m, Err(_) => { reply_err("null", -32700, "parse error"); continue; } };
        let id = id_of(&m);
        let method = m.get("method").and_then(|s| s.as_str()).unwrap_or("");
        let has_id = m.get("id").is_some();
        match method {
            "initialize" => {
                let pv = m.get("params").and_then(|p| p.get("protocolVersion")).and_then(|v| v.as_str()).unwrap_or("2024-11-05");
                reply(&id, &format!("{{\"protocolVersion\":{},\"capabilities\":{{\"tools\":{{}}}},\"serverInfo\":{{\"name\":\"safeimg\",\"version\":\"{}\"}}}}", esc(pv), crate::VERSION));
            }
            "ping" => reply(&id, "{}"),
            "tools/list" => reply(&id, &format!("{{\"tools\":{}}}", TOOLS)),
            "tools/call" => {
                let p = m.get("params");
                let name = p.and_then(|p| p.get("name")).and_then(|s| s.as_str()).unwrap_or("");
                let empty = J::Obj(vec![]);
                let args = p.and_then(|p| p.get("arguments")).unwrap_or(&empty);
                match name {
                    "safeimg_check" => reply(&id, &call_check(args)),
                    "safeimg_clean" => reply(&id, &call_clean(args)),
                    _ => reply_err(&id, -32602, &format!("unknown tool {}", name)),
                }
            }
            _ => { if has_id { reply_err(&id, -32601, &format!("method not found: {}", method)); } }
        }
    }
    0
}
