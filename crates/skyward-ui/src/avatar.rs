//! The owner's avatar: the picture the phone keeps of its user, shown in
//! the device card's tile on the home page once the data partition opens.

use crate::canvas::Canvas;

/// The most bytes of a picture the pages take.
pub const MAX_BYTES: usize = 512 * 1024;
/// The most a picture may measure on a side; a wider one is not taken.
pub const MAX_SIDE: u32 = 512;

/// A picture read out of a PNG or a JPEG, as a straight-alpha RGBA canvas.
pub fn decode(bytes: &[u8]) -> Option<Canvas> {
    if bytes.len() > MAX_BYTES {
        return None;
    }
    if bytes.starts_with(&[0x89, b'P', b'N', b'G']) {
        decode_png(bytes)
    } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
        decode_jpeg(bytes)
    } else {
        None
    }
}

fn decode_png(bytes: &[u8]) -> Option<Canvas> {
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

/// The JPEG the Xiaomi account keeps of its user, decoded into RGBA.
fn decode_jpeg(bytes: &[u8]) -> Option<Canvas> {
    let options = zune_jpeg::zune_core::options::DecoderOptions::default()
        .jpeg_set_out_colorspace(zune_jpeg::zune_core::colorspace::ColorSpace::RGBA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(bytes, options);
    decoder.decode_headers().ok()?;
    let (w, h) = decoder.dimensions()?;
    if w == 0 || h == 0 || w > MAX_SIDE as usize || h > MAX_SIDE as usize {
        return None;
    }
    let rgba = match decoder.decode() {
        Ok(rgba) => rgba,
        Err(e) => {
            eprintln!("jpeg decode failed: {e:?}");
            return None;
        }
    };
    Some(Canvas::from_rgba(w as u32, h as u32, rgba))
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
    fn a_jpeg_reads_into_the_avatar_canvas() {
        let c = decode(include_bytes!("../tests/avatar.jpg")).expect("a JPEG");
        assert_eq!((c.width(), c.height()), (8, 8));
        let px = c.pixel(0, 0);
        assert_eq!(px[3], 255, "opaque");
        // The picture holds different colours, as a photo does.
        let mut colours = std::collections::BTreeSet::new();
        for y in 0..8 {
            for x in 0..8 {
                colours.insert(c.pixel(x, y));
            }
        }
        assert!(colours.len() > 8, "the picture is not one flat colour");
    }

    #[test]
    fn nothing_else_reads_as_a_picture() {
        assert!(decode(b"not a png").is_none());
        assert!(decode(&[]).is_none());
        assert!(decode(&[0x89, b'P', b'N', b'G']).is_none());
    }
}
