use base64::prelude::{Engine, BASE64_STANDARD};
use jpeg_encoder::{ColorType, Encoder};

use crate::brain::model::ImageInput;

/// Small text on screenshots stays readable at this quality.
const QUALITY: u8 = 85;

/// Base64 JPEG, which every provider accepts.
pub(super) fn jpeg_base64(image: &ImageInput) -> Option<String> {
    let (w, h) = (
        u16::try_from(image.width).ok()?,
        u16::try_from(image.height).ok()?,
    );
    let mut jpeg = Vec::new();
    Encoder::new(&mut jpeg, QUALITY)
        .encode(&image.rgb, w, h, ColorType::Rgb)
        .ok()?;
    Some(BASE64_STANDARD.encode(jpeg))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes_a_jpeg() {
        let image = ImageInput {
            width: 16,
            height: 8,
            rgb: vec![120; 16 * 8 * 3],
        };
        let bytes = BASE64_STANDARD
            .decode(jpeg_base64(&image).unwrap())
            .unwrap();
        assert_eq!(bytes[..3], [0xFF, 0xD8, 0xFF]);
    }

    #[test]
    fn broken_images_are_left_out() {
        let image = ImageInput {
            width: 16,
            height: 8,
            rgb: vec![0; 5],
        };
        assert_eq!(jpeg_base64(&image), None);
    }
}
