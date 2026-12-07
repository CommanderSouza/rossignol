
use super::*;

#[test]
fn decodes_a_real_image() {
    // 4x2 red PNG via the image crate itself.
    let img = DynamicImage::new_rgb8(4, 2);
    let mut buf = std::io::Cursor::new(Vec::new());
    img.write_to(&mut buf, image::ImageFormat::Png).unwrap();
    let decoded = decode_untrusted(buf.get_ref()).unwrap();
    assert_eq!((decoded.width(), decoded.height()), (4, 2));
}

#[test]
fn rejects_non_image_bytes() {
    assert!(decode_untrusted(b"not an image").is_none());
}
