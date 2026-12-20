// safeimg: untrusted images in, clean images out.
mod image; mod inflate; mod exif; mod pngenc; mod pngdec; mod jpegdec; mod gifdec; mod bmpdec; mod webp; mod json; mod jpegtab; mod jpegenc; mod imgops; mod icc; mod report; mod pipeline; mod cli; mod mcp;

pub const VERSION: &str = "0.1.0";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    std::process::exit(cli::run(args));
}
