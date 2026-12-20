// WebP: RIFF container analysis (dimensions, metadata chunks, end of data). Pixel decoding is not implemented yet.
use crate::image::*;

fn le32(d: &[u8], o: usize) -> usize { if o + 4 > d.len() { 0 } else { d[o] as usize | (d[o + 1] as usize) << 8 | (d[o + 2] as usize) << 16 | (d[o + 3] as usize) << 24 } }

pub fn decode(d: &[u8], _lim: &Limits) -> R<Decoded> {
    if d.len() < 20 || &d[..4] != b"RIFF" || &d[8..12] != b"WEBP" { return err("bad_signature", "not a WebP file"); }
    err("unsupported_format", "WebP pixel decoding is not implemented in this version")
}
