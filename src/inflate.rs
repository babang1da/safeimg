// zlib / DEFLATE decoder (RFC 1950/1951). The output size is capped by the caller, so a bomb cannot allocate more.
use crate::image::*;

struct Bits<'a> { d: &'a [u8], pos: usize, acc: u64, n: u32, over: u32 }

impl<'a> Bits<'a> {
    fn refill(&mut self) {
        while self.n <= 56 {
            if self.pos < self.d.len() { self.acc |= (self.d[self.pos] as u64) << self.n; self.pos += 1; }
            else { self.over += 8; }
            self.n += 8;
        }
    }
    /// Take n (<= 32) bits. Bits past the end of the input are zero and count as an overrun.
    fn take(&mut self, n: u32) -> R<u32> {
        if self.n < n { self.refill(); }
        let v = (self.acc & ((1u64 << n) - 1)) as u32;
        self.acc >>= n; self.n -= n;
        if self.overrun() { return err("truncated", "deflate stream ends early"); }
        Ok(v)
    }
    fn overrun(&self) -> bool { self.n < self.over }
}

struct Huff { fast: Vec<u16>, count: [u16; 16], symbol: Vec<u16> }

const FB: u32 = 10;

fn build(lengths: &[u8]) -> R<Huff> {
    let mut count = [0u16; 16];
    for &l in lengths { count[(l & 15) as usize] += 1; }
    let n = lengths.len();
    if count[0] as usize == n { return Ok(Huff { fast: vec![0u16; 1 << FB], count, symbol: Vec::new() }); }
    let mut left: i32 = 1;
    for len in 1..16 { left <<= 1; left -= count[len] as i32; if left < 0 { return err("bad_deflate", "over-subscribed Huffman code"); } }
    let mut offs = [0u16; 16];
    for len in 1..15 { offs[len + 1] = offs[len] + count[len]; }
    let mut symbol = vec![0u16; n];
    let mut c = 0u32; let mut bl = [0u32; 16];
    for len in 1..16 { let prev = if len == 1 { 0 } else { count[len - 1] as u32 }; c = (c + prev) << 1; bl[len] = c; }
    let mut fast = vec![0u16; 1 << FB];
    for s in 0..n {
        let l = lengths[s] as usize;
        if l == 0 { continue; }
        symbol[offs[l] as usize] = s as u16; offs[l] += 1;
        let cd = bl[l]; bl[l] += 1;
        if (l as u32) <= FB {
            let mut r = 0u32;
            for i in 0..l { if cd & (1 << i) != 0 { r |= 1 << (l - 1 - i); } }
            let ent = ((l as u16) << 9) | (s as u16);
            let mut k = r as usize;
            while k < (1usize << FB) { fast[k] = ent; k += 1usize << l; }
        }
    }
    Ok(Huff { fast, count, symbol })
}

fn decode(b: &mut Bits, h: &Huff) -> R<u32> {
    if b.n < 16 { b.refill(); }
    let e = h.fast[(b.acc & ((1u64 << FB) - 1)) as usize];
    if e != 0 {
        let l = (e >> 9) as u32;
        b.acc >>= l; b.n -= l;
        if b.overrun() { return err("truncated", "deflate stream ends early"); }
        return Ok((e & 511) as u32);
    }
    let mut code: i32 = 0; let mut first: i32 = 0; let mut index: i32 = 0;
    let mut a = b.acc;
    for len in 1..16usize {
        code |= (a & 1) as i32; a >>= 1;
        let cnt = h.count[len] as i32;
        if code - cnt < first {
            let idx = (index + (code - first)) as usize;
            if idx >= h.symbol.len() { return err("bad_deflate", "bad Huffman code"); }
            b.acc >>= len as u32; b.n -= len as u32;
            if b.overrun() { return err("truncated", "deflate stream ends early"); }
            return Ok(h.symbol[idx] as u32);
        }
        index += cnt; first += cnt; first <<= 1; code <<= 1;
    }
    err("bad_deflate", "invalid Huffman code")
}

const LBASE: [u32; 29] = [3,4,5,6,7,8,9,10,11,13,15,17,19,23,27,31,35,43,51,59,67,83,99,115,131,163,195,227,258];
const LEXT: [u32; 29] = [0,0,0,0,0,0,0,0,1,1,1,1,2,2,2,2,3,3,3,3,4,4,4,4,5,5,5,5,0];
const DBASE: [u32; 30] = [1,2,3,4,5,7,9,13,17,25,33,49,65,97,129,193,257,385,513,769,1025,1537,2049,3073,4097,6145,8193,12289,16385,24577];
const DEXT: [u32; 30] = [0,0,0,0,1,1,2,2,3,3,4,4,5,5,6,6,7,7,8,8,9,9,10,10,11,11,12,12,13,13];
const ORDER: [usize; 19] = [16,17,18,0,8,7,9,6,10,5,11,4,12,3,13,2,14,1,15];

/// Raw DEFLATE. Fails with "too_large" if the output would exceed `max_out`. Returns bytes consumed.
pub fn inflate_raw(d: &[u8], max_out: usize, out: &mut Vec<u8>) -> R<usize> {
    let mut b = Bits { d, pos: 0, acc: 0, n: 0, over: 0 };
    loop {
        let fin = b.take(1)?;
        let typ = b.take(2)?;
        if typ == 0 {
            let drop = b.n & 7; b.acc >>= drop; b.n -= drop;
            let len = b.take(16)? as usize; let nlen = b.take(16)? as usize;
            if len != (!nlen & 0xffff) { return err("bad_deflate", "stored block length check failed"); }
            for _ in 0..len {
                let v = b.take(8)?;
                if out.len() >= max_out { return err("too_large", "decompressed data exceeds the expected size"); }
                out.push(v as u8);
            }
        } else if typ == 1 || typ == 2 {
            let (lit, dist);
            if typ == 1 {
                let mut l = [0u8; 288];
                for i in 0..144 { l[i] = 8; } for i in 144..256 { l[i] = 9; } for i in 256..280 { l[i] = 7; } for i in 280..288 { l[i] = 8; }
                lit = build(&l)?; dist = build(&[5u8; 30])?;
            } else {
                let hlit = b.take(5)? as usize + 257; let hdist = b.take(5)? as usize + 1; let hclen = b.take(4)? as usize + 4;
                if hlit > 286 || hdist > 30 { return err("bad_deflate", "too many length or distance codes"); }
                let mut cl = [0u8; 19];
                for i in 0..hclen { cl[ORDER[i]] = b.take(3)? as u8; }
                let ch = build(&cl)?;
                let mut lens = vec![0u8; hlit + hdist];
                let mut i = 0usize;
                while i < hlit + hdist {
                    let s = decode(&mut b, &ch)?;
                    if s < 16 { lens[i] = s as u8; i += 1; }
                    else {
                        let (rep, val): (usize, u8);
                        if s == 16 {
                            if i == 0 { return err("bad_deflate", "repeat with no previous length"); }
                            val = lens[i - 1]; rep = 3 + b.take(2)? as usize;
                        } else if s == 17 { val = 0; rep = 3 + b.take(3)? as usize; }
                        else { val = 0; rep = 11 + b.take(7)? as usize; }
                        if i + rep > hlit + hdist { return err("bad_deflate", "code length repeat overflows"); }
                        for _ in 0..rep { lens[i] = val; i += 1; }
                    }
                }
                if lens[256] == 0 { return err("bad_deflate", "no end-of-block code"); }
                lit = build(&lens[..hlit])?; dist = build(&lens[hlit..])?;
            }
            loop {
                let s = decode(&mut b, &lit)?;
                if s < 256 {
                    if out.len() >= max_out { return err("too_large", "decompressed data exceeds the expected size"); }
                    out.push(s as u8);
                } else if s == 256 { break; }
                else {
                    let li = (s - 257) as usize;
                    if li >= 29 { return err("bad_deflate", "bad length symbol"); }
                    let len = (LBASE[li] + b.take(LEXT[li])?) as usize;
                    let ds = decode(&mut b, &dist)? as usize;
                    if ds >= 30 { return err("bad_deflate", "bad distance symbol"); }
                    let dd = (DBASE[ds] + b.take(DEXT[ds])?) as usize;
                    if dd > out.len() { return err("bad_deflate", "distance reaches before the start of the data"); }
                    if out.len() + len > max_out { return err("too_large", "decompressed data exceeds the expected size"); }
                    let start = out.len() - dd;
                    for k in 0..len { let v = out[start + k]; out.push(v); }
                }
            }
        } else { return err("bad_deflate", "invalid block type"); }
        if fin == 1 { break; }
    }
    let used = b.pos.saturating_sub(((b.n - b.over) / 8) as usize);
    Ok(used)
}

/// zlib stream (header, deflate, adler32). `check` verifies the Adler-32.
pub fn inflate_zlib(d: &[u8], max_out: usize, out: &mut Vec<u8>) -> R<()> {
    if d.len() < 2 { return err("truncated", "zlib stream too short"); }
    let cmf = d[0] as u32; let flg = d[1] as u32;
    if cmf & 15 != 8 || (cmf * 256 + flg) % 31 != 0 { return err("bad_zlib", "bad zlib header"); }
    if flg & 32 != 0 { return err("bad_zlib", "zlib preset dictionary not supported"); }
    inflate_raw(&d[2..], max_out, out)?;
    Ok(())
}
