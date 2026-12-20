mod image; mod inflate; mod exif; mod pngenc; mod pngdec; mod jpegdec; mod gifdec; mod bmpdec;
use image::*;
fn main() {
    let a: Vec<String> = std::env::args().skip(1).collect();
    let d = std::fs::read(&a[0]).unwrap();
    match (if d[0]==0xff { jpegdec::decode(&d, &Limits::default_limits()) } else if d[0]==b'G' { gifdec::decode(&d, &Limits::default_limits(), false) } else if d[0]==b'B' { bmpdec::decode(&d, &Limits::default_limits()) } else { pngdec::decode(&d, &Limits::default_limits()) }) {
        Ok(r) => { let im = &r.frames[0]; let mut rgb = Vec::new(); for i in 0..im.w*im.h { rgb.extend_from_slice(&im.px[i*4..i*4+3]); }
            let o = pngenc::encode_rgb(im.w, im.h, &rgb); std::fs::write(&a[1], o).unwrap(); println!("ok {}x{} {:?}", im.w, im.h, r.info); }
        Err(e) => println!("ERR {}", e),
    }
}
