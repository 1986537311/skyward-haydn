//! The owner's avatar: the picture the phone keeps of its user, shown in
//! the device card's tile on the home page once the data partition opens.

use crate::canvas::Canvas;

/// The most bytes of a picture the pages take.
pub const MAX_BYTES: usize = 512 * 1024;
/// The most a picture may measure on a side; a wider one is not taken.
pub const MAX_SIDE: u32 = 512;

/// A picture read out of a PNG, as a straight-alpha RGBA canvas.
pub fn decode(bytes: &[u8]) -> Option<Canvas> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    let mut reader = png::Decoder::new(bytes).read_info().ok()?;
    if reader.info().color_type != png::ColorType::Rgba || reader.info().bit_depth != png::BitDepth::Eight {
        return None;
    }
    let (w, h) = (reader.info().width, reader.info().height);
    if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE {
        return None;
    }
    let mut buf = vec![0; reader.output_buffer_size()];
    reader.next_frame(&mut buf).ok()?;
    Some(Canvas::from_rgba(w, h, buf))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A 2×2 PNG with a known pixel in each corner.
    fn png() -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut enc = png::Encoder::new(&mut out, 2, 2);
            enc.set_color(png::ColorType::Rgba);
            enc.set_depth(png::BitDepth::Eight);
            let mut w = enc.write_header().unwrap();
            w.write_image_data(&[
                255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 0,
            ])
            .unwrap();
        }
        out
    }

    #[test]
    fn a_png_reads_into_the_avatar_canvas() {
        let c = decode(&png()).expect("a PNG");
        assert_eq!((c.width(), c.height()), (2, 2));
        let px = c.pixel(0, 0);
        assert_eq!(px, [255, 0, 0, 255], "the first pixel");
        let px = c.pixel(1, 1);
        assert_eq!(px, [255, 255, 255, 0], "the last pixel, transparent");
    }

    #[test]
    fn nothing_else_reads_as_a_picture() {
        assert!(decode(b"not a png").is_none());
        assert!(decode(&[]).is_none());
        assert!(decode(&[0x89, b'P', b'N', b'G']).is_none());
    }
}
