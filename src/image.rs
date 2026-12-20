// Core types: decoded image, limits, error convention.
// Errors are plain strings of the form "code: message" so the report can split them.

pub type R<T> = Result<T, String>;

pub fn err<T>(code: &str, msg: &str) -> R<T> { Err(format!("{}: {}", code, msg)) }

#[derive(Clone, Debug)]
pub struct Limits {
    pub max_pixels: u64,
    pub max_dim: u64,
    pub max_bytes: u64,
    pub max_frames: u64,
    /// decode damaged or truncated data as far as possible instead of rejecting
    pub lenient: bool,
    /// JPEG only: decode at 1/denom size (1, 2, 4 or 8) when the caller is going to shrink the image anyway
    pub denom: u32,
}

impl Limits {
    pub fn default_limits() -> Limits {
        Limits { max_pixels: 40_000_000, max_dim: 32_768, max_bytes: 128 * 1024 * 1024, max_frames: 500, lenient: false, denom: 1 }
    }
    /// Check dimensions before any allocation. Returns the pixel count.
    pub fn check_dims(&self, w: u64, h: u64) -> R<usize> {
        if w == 0 || h == 0 { return err("bad_dimensions", "image has a zero width or height"); }
        if w > self.max_dim || h > self.max_dim {
            return err("too_large", &format!("{}x{} exceeds the maximum dimension {}", w, h, self.max_dim));
        }
        let px = w * h;
        if px > self.max_pixels {
            return err("too_many_pixels", &format!("{}x{} = {} pixels exceeds the limit {}", w, h, px, self.max_pixels));
        }
        Ok(px as usize)
    }
}

/// RGBA, 8 bits per channel, row-major, no padding. Straight (not premultiplied) alpha.
#[derive(Clone)]
pub struct Img {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
    pub has_alpha: bool,
}

impl Img {
    pub fn new(w: usize, h: usize) -> Img { Img { w, h, px: vec![0u8; w * h * 4], has_alpha: false } }
}

/// Facts a decoder learns while it works; the threat report prints them.
#[derive(Clone, Debug)]
pub struct Info {
    pub format: String,
    pub width: u64,
    pub height: u64,
    pub frames: u64,
    pub bit_depth: u32,
    pub color: String,
    pub orientation: u32,
    /// (kind, detail), for example ("exif.gps", "latitude/longitude present")
    pub meta: Vec<(String, String)>,
    pub warnings: Vec<String>,
    /// byte offset one past the end of the image data, if the decoder found one
    pub end: usize,
    pub icc: bool,
    /// the embedded ICC profile, if any (kept only to convert to sRGB; never copied to the output)
    pub icc_data: Vec<u8>,
    /// byte ranges that are not pixel data (metadata, comments, gaps): polyglot signs are searched here and in trailing data
    pub regions: Vec<(usize, usize)>,
}

impl Info {
    pub fn new(format: &str) -> Info {
        Info { format: format.to_string(), width: 0, height: 0, frames: 1, bit_depth: 8, color: String::new(),
               orientation: 1, meta: Vec::new(), warnings: Vec::new(), end: 0, icc: false, icc_data: Vec::new(), regions: Vec::new() }
    }
}

pub struct Decoded {
    pub frames: Vec<Img>,
    pub info: Info,
    /// the frames are 1/scale of the real size (JPEG DCT-domain scaling); 1 = full size
    pub scale: u32,
}
