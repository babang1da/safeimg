// ICC profiles: matrix/TRC RGB profiles (sRGB, Display P3, Adobe RGB, ...) are converted to sRGB. LUT-based profiles are left alone and reported.
use crate::image::*;

pub struct Profile { pub desc: String, m: [[f64; 3]; 3], trc: [Vec<f32>; 3] }

fn be32(d: &[u8], o: usize) -> usize { if o + 4 > d.len() { 0 } else { (d[o] as usize) << 24 | (d[o + 1] as usize) << 16 | (d[o + 2] as usize) << 8 | d[o + 3] as usize } }
fn be16(d: &[u8], o: usize) -> usize { if o + 2 > d.len() { 0 } else { (d[o] as usize) << 8 | d[o + 1] as usize } }
fn s15(d: &[u8], o: usize) -> f64 { be32(d, o) as u32 as i32 as f64 / 65536.0 }

fn tag<'a>(d: &'a [u8], sig: &[u8; 4]) -> Option<&'a [u8]> {
    let n = be32(d, 128);
    if n > 200 { return None; }
    for i in 0..n {
        let o = 132 + i * 12;
        if o + 12 > d.len() { return None; }
        if &d[o..o + 4] == sig {
            let (off, sz) = (be32(d, o + 4), be32(d, o + 8));
            if off.checked_add(sz)? > d.len() || sz < 8 { return None; }
            return Some(&d[off..off + sz]);
        }
    }
    None
}

fn xyz(d: &[u8], sig: &[u8; 4]) -> Option<[f64; 3]> {
    let t = tag(d, sig)?;
    if t.len() < 20 || &t[..4] != b"XYZ " { return None; }
    Some([s15(t, 8), s15(t, 12), s15(t, 16)])
}

/// Evaluate a 'curv' or 'para' tone curve at x in 0..=1.
fn curve(d: &[u8], sig: &[u8; 4]) -> Option<Vec<f32>> {
    let t = tag(d, sig)?;
    let mut lut = vec![0f32; 256];
    if t.len() >= 12 && &t[..4] == b"curv" {
        let n = be32(t, 8);
        if 12 + n * 2 > t.len() { return None; }
        for i in 0..256usize {
            let x = i as f64 / 255.0;
            lut[i] = if n == 0 { x } else if n == 1 { x.powf(be16(t, 12) as f64 / 256.0) } else {
                let p = x * (n - 1) as f64; let k = (p.floor() as usize).min(n - 2); let f = p - k as f64;
                (be16(t, 12 + k * 2) as f64 * (1.0 - f) + be16(t, 12 + (k + 1) * 2) as f64 * f) / 65535.0
            } as f32;
        }
        return Some(lut);
    }
    if t.len() >= 16 && &t[..4] == b"para" {
        let ft = be16(t, 8);
        let np = match ft { 0 => 1, 1 => 3, 2 => 4, 3 => 5, 4 => 7, _ => return None };
        if 12 + np * 4 > t.len() { return None; }
        let mut p = [0f64; 7]; for k in 0..np { p[k] = s15(t, 12 + k * 4); }
        let (g, a, b, c, dd, e, f) = (p[0], p[1], p[2], p[3], p[4], p[5], p[6]);
        for i in 0..256usize {
            let x = i as f64 / 255.0;
            let y = match ft {
                0 => x.powf(g),
                1 => if a != 0.0 && x >= -b / a { (a * x + b).max(0.0).powf(g) } else { 0.0 },
                2 => if a != 0.0 && x >= -b / a { (a * x + b).max(0.0).powf(g) + c } else { c },
                3 => if x >= dd { (a * x + b).max(0.0).powf(g) } else { c * x },
                _ => if x >= dd { (a * x + b).max(0.0).powf(g) + e } else { c * x + f },
            };
            lut[i] = y.clamp(0.0, 1.0) as f32;
        }
        return Some(lut);
    }
    None
}

fn description(d: &[u8]) -> String {
    let t = match tag(d, b"desc") { Some(t) => t, None => return String::new() };
    let mut s = String::new();
    if t.len() >= 12 && &t[..4] == b"desc" {
        let n = be32(t, 8);
        for i in 0..n.min(64) { if 12 + i < t.len() { let c = t[12 + i]; if c == 0 { break; } if c >= 32 && c < 127 { s.push(c as char); } } }
    } else if t.len() >= 28 && &t[..4] == b"mluc" {
        let (len, off) = (be32(t, 20), be32(t, 24));
        for i in 0..(len / 2).min(64) { let o = off + i * 2; if o + 2 <= t.len() { let c = be16(t, o); if c >= 32 && c < 127 { s.push(c as u8 as char); } } }
    }
    s
}

/// Parse a matrix/TRC RGB profile. Returns None for anything else (LUT-based, CMYK, gray, damaged).
pub fn parse(d: &[u8]) -> Option<Profile> {
    if d.len() < 132 || &d[36..40] != b"acsp" || &d[16..20] != b"RGB " || &d[20..24] != b"XYZ " { return None; }
    let (r, g, b) = (xyz(d, b"rXYZ")?, xyz(d, b"gXYZ")?, xyz(d, b"bXYZ")?);
    let m = [[r[0], g[0], b[0]], [r[1], g[1], b[1]], [r[2], g[2], b[2]]];
    Some(Profile { desc: description(d), m, trc: [curve(d, b"rTRC")?, curve(d, b"gTRC")?, curve(d, b"bTRC")?] })
}

const SRGB_D50: [[f64; 3]; 3] = [[0.43607, 0.38515, 0.14307], [0.22249, 0.71687, 0.06061], [0.01392, 0.09708, 0.71410]];

fn inv3(m: &[[f64; 3]; 3]) -> [[f64; 3]; 3] {
    let det = m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0]) + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0]);
    let d = if det.abs() < 1e-12 { 1e-12 } else { det };
    [[(m[1][1] * m[2][2] - m[1][2] * m[2][1]) / d, (m[0][2] * m[2][1] - m[0][1] * m[2][2]) / d, (m[0][1] * m[1][2] - m[0][2] * m[1][1]) / d],
     [(m[1][2] * m[2][0] - m[1][0] * m[2][2]) / d, (m[0][0] * m[2][2] - m[0][2] * m[2][0]) / d, (m[0][2] * m[1][0] - m[0][0] * m[1][2]) / d],
     [(m[1][0] * m[2][1] - m[1][1] * m[2][0]) / d, (m[0][1] * m[2][0] - m[0][0] * m[2][1]) / d, (m[0][0] * m[1][1] - m[0][1] * m[1][0]) / d]]
}

fn srgb_eotf(x: f64) -> f64 { if x <= 0.04045 { x / 12.92 } else { ((x + 0.055) / 1.055).powf(2.4) } }
fn srgb_oetf(x: f64) -> f64 { if x <= 0.0031308 { x * 12.92 } else { 1.055 * x.powf(1.0 / 2.4) - 0.055 } }

impl Profile {
    /// True if the profile already is (nearly) sRGB, so nothing needs to change.
    pub fn is_srgb(&self) -> bool {
        for i in 0..3 { for j in 0..3 { if (self.m[i][j] - SRGB_D50[i][j]).abs() > 0.004 { return false; } } }
        for c in 0..3 { for k in [16usize, 64, 128, 200, 255] { if (self.trc[c][k] as f64 - srgb_eotf(k as f64 / 255.0)).abs() > 0.012 { return false; } } }
        true
    }
    pub fn to_srgb(&self, img: &mut Img) {
        let inv = inv3(&SRGB_D50);
        let mut c = [[0f32; 3]; 3];
        for i in 0..3 { for j in 0..3 { let mut s = 0.0; for k in 0..3 { s += inv[i][k] * self.m[k][j]; } c[i][j] = s as f32; } }
        const N: usize = 16384;
        let enc: Vec<u8> = (0..=N).map(|i| (srgb_oetf(i as f64 / N as f64) * 255.0 + 0.5).clamp(0.0, 255.0) as u8).collect();
        for p in img.px.chunks_mut(4) {
            let (r, g, b) = (self.trc[0][p[0] as usize], self.trc[1][p[1] as usize], self.trc[2][p[2] as usize]);
            for k in 0..3 {
                let v = c[k][0] * r + c[k][1] * g + c[k][2] * b;
                let v = if v < 0.0 { 0.0 } else if v > 1.0 { 1.0 } else { v };
                p[k] = enc[(v * N as f32 + 0.5) as usize];
            }
        }
    }
}

/// What the report says about the profile: (description, action).
pub fn describe(d: &[u8]) -> (String, String) {
    if d.len() < 132 || &d[36..40] != b"acsp" { return (String::new(), "ignored: damaged profile".to_string()); }
    match parse(d) {
        Some(p) => { let a = if p.is_srgb() { "none: already sRGB" } else { "converted to sRGB" }; (p.desc.clone(), a.to_string()) }
        None => (description(d), "ignored: not a matrix/TRC RGB profile, pixels are written as they are".to_string()),
    }
}
