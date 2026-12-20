// Minimal JSON parser (with line/column errors) and string escaping.
#[derive(Clone, Debug)]
pub enum J { Null, Bool(bool), Num(f64), Str(String), Arr(Vec<J>), Obj(Vec<(String, J)>) }

pub struct JErr { pub line: usize, pub col: usize, pub msg: String }

struct P<'a> { s: &'a [u8], i: usize, line: usize, col: usize }

impl<'a> P<'a> {
    fn err<T>(&self, m: &str) -> Result<T, JErr> { Err(JErr { line: self.line, col: self.col, msg: m.to_string() }) }
    fn peek(&self) -> u8 { if self.i < self.s.len() { self.s[self.i] } else { 0 } }
    fn bump(&mut self) {
        if self.i < self.s.len() {
            if self.s[self.i] == b'\n' { self.line += 1; self.col = 1; } else { self.col += 1; }
            self.i += 1;
        }
    }
    fn ws(&mut self) { while self.i < self.s.len() && (self.peek() == b' ' || self.peek() == b'\n' || self.peek() == b'\t' || self.peek() == b'\r') { self.bump(); } }
    fn value(&mut self, depth: usize) -> Result<J, JErr> {
        if depth > 64 { return self.err("nesting too deep"); }
        self.ws();
        let c = self.peek();
        if c == b'{' {
            self.bump();
            let mut items: Vec<(String, J)> = Vec::new();
            self.ws();
            if self.peek() == b'}' { self.bump(); return Ok(J::Obj(items)); }
            loop {
                self.ws();
                if self.peek() != b'"' { return self.err("expected a string key in double quotes"); }
                let k = self.string()?;
                self.ws();
                if self.peek() != b':' { return self.err("expected ':' after key"); }
                self.bump();
                let v = self.value(depth + 1)?;
                items.push((k, v));
                self.ws();
                if self.peek() == b',' { self.bump(); continue; }
                if self.peek() == b'}' { self.bump(); break; }
                return self.err("expected ',' or '}'");
            }
            Ok(J::Obj(items))
        } else if c == b'[' {
            self.bump();
            let mut items: Vec<J> = Vec::new();
            self.ws();
            if self.peek() == b']' { self.bump(); return Ok(J::Arr(items)); }
            loop {
                let v = self.value(depth + 1)?;
                items.push(v);
                self.ws();
                if self.peek() == b',' { self.bump(); continue; }
                if self.peek() == b']' { self.bump(); break; }
                return self.err("expected ',' or ']'");
            }
            Ok(J::Arr(items))
        } else if c == b'"' {
            Ok(J::Str(self.string()?))
        } else if c == b't' || c == b'f' || c == b'n' {
            for (w, v) in [("true", J::Bool(true)), ("false", J::Bool(false)), ("null", J::Null)] {
                if self.s[self.i..].starts_with(w.as_bytes()) {
                    for _ in 0..w.len() { self.bump(); }
                    return Ok(v);
                }
            }
            self.err("unknown literal")
        } else if c == b'-' || c.is_ascii_digit() || c == b'N' {
            let st = self.i;
            if c == b'N' {
                if self.s[self.i..].starts_with(b"NaN") { for _ in 0..3 { self.bump(); } return Ok(J::Num(f64::NAN)); }
                return self.err("unexpected character");
            }
            while self.i < self.s.len() && (self.peek().is_ascii_digit() || self.peek() == b'-' || self.peek() == b'+' || self.peek() == b'.' || self.peek() == b'e' || self.peek() == b'E') { self.bump(); }
            let t = std::str::from_utf8(&self.s[st..self.i]).unwrap_or("");
            match t.parse::<f64>() { Ok(v) => Ok(J::Num(v)), Err(_) => self.err("bad number") }
        } else if c == 0 {
            self.err("unexpected end of input")
        } else {
            self.err("unexpected character")
        }
    }
    fn string(&mut self) -> Result<String, JErr> {
        self.bump();
        let mut out: Vec<u8> = Vec::new();
        loop {
            if self.i >= self.s.len() { return self.err("unterminated string"); }
            let c = self.peek();
            if c == b'"' { self.bump(); break; }
            if c == b'\\' {
                self.bump();
                let e = self.peek();
                self.bump();
                match e {
                    b'n' => out.push(b'\n'), b't' => out.push(b'\t'), b'r' => out.push(b'\r'),
                    b'b' => out.push(8), b'f' => out.push(12),
                    b'u' => {
                        let mut v = 0u32;
                        for _ in 0..4 { let h = self.peek(); self.bump(); v = v * 16 + (h as char).to_digit(16).unwrap_or(0); }
                        if let Some(ch) = char::from_u32(v) { let mut b = [0u8; 4]; out.extend_from_slice(ch.encode_utf8(&mut b).as_bytes()); }
                    }
                    other => out.push(other),
                }
            } else { out.push(c); self.bump(); }
        }
        Ok(String::from_utf8_lossy(&out).to_string())
    }
}

pub fn parse(s: &str) -> Result<J, JErr> {
    let mut p = P { s: s.as_bytes(), i: 0, line: 1, col: 1 };
    let v = p.value(0)?;
    p.ws();
    if p.i < p.s.len() { return p.err("unexpected text after the JSON value"); }
    Ok(v)
}

impl J {
    pub fn get(&self, k: &str) -> Option<&J> {
        if let J::Obj(v) = self { for (a, b) in v { if a == k { return Some(b); } } }
        None
    }
    pub fn as_str(&self) -> Option<&str> { if let J::Str(s) = self { Some(s) } else { None } }
    pub fn as_f64(&self) -> Option<f64> { if let J::Num(n) = self { Some(*n) } else { None } }
}

pub fn esc(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""), '\\' => o.push_str("\\\\"), '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"), '\t' => o.push_str("\\t"),
            c if (c as u32) < 32 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

pub fn num(v: f64) -> String {
    if !v.is_finite() { return "null".to_string(); }
    let r = (v * 1e6).round() / 1e6;
    if r == r.trunc() && r.abs() < 1e15 { format!("{}", r as i64) } else { format!("{}", r) }
}
