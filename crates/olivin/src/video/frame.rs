//! Bounded decoding of the JPEG packets in an AVI movie.

use std::{io::Cursor, sync::Arc};

use gpui::RenderImage;
use image::{DynamicImage, Frame, ImageDecoder, Limits, codecs::jpeg::JpegDecoder};

use super::avi::Movie;

/// The largest number of pixels accepted in one decoded frame.
pub(super) const MAX_PIXELS: u64 = 16 * 1024 * 1024;
/// The largest number of bytes accepted for the pixels of one decoded frame.
pub(super) const MAX_PIXEL_BYTES: u64 = 64 * 1024 * 1024;
/// The declared bound on everything the JPEG decoder may hold at once: the
/// RGB picture it reads and the BGRA picture it hands over.
const MAX_DECODER_ALLOC: u64 = MAX_PIXEL_BYTES.saturating_add(MAX_PIXELS.saturating_mul(3));
const MAX_DIMENSION: u32 = 16_384;

/// Why a video frame could not be decoded.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Error {
    /// The movie has no frame with the requested number.
    MissingFrame,
    /// The JPEG does not have the dimensions promised by the movie header.
    DimensionMismatch { expected: (u32, u32), actual: (u32, u32) },
    /// The JPEG would make a frame larger than the limits allow.
    TooLarge(String),
    /// The JPEG data is not a picture this reader can decode.
    Invalid(String),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Error::MissingFrame => write!(formatter, "the movie has no such frame"),
            Error::DimensionMismatch { expected, actual } => write!(
                formatter,
                "the movie says the frame is {} by {} pixels, but the JPEG is {} by {} pixels",
                expected.0, expected.1, actual.0, actual.1
            ),
            Error::TooLarge(reason) => write!(formatter, "the video frame is too large: {reason}"),
            Error::Invalid(reason) => write!(formatter, "the video frame cannot be decoded: {reason}"),
        }
    }
}

impl std::error::Error for Error {}

/// Decode one frame from a movie into a renderer-ready picture.
pub(super) fn decode(movie: &Movie, frame: usize) -> Result<Arc<RenderImage>, Error> {
    let bytes = movie.frame(frame).ok_or(Error::MissingFrame)?;
    decode_packet(bytes, movie.width(), movie.height())
}

/// Decode one JPEG packet and check it against the movie's dimensions.
fn decode_packet(bytes: &[u8], expected_width: u32, expected_height: u32) -> Result<Arc<RenderImage>, Error> {
    let mut decoder = JpegDecoder::new(Cursor::new(bytes)).map_err(|error| Error::Invalid(error.to_string()))?;
    let actual = decoder.dimensions();
    if actual != (expected_width, expected_height) {
        return Err(Error::DimensionMismatch { expected: (expected_width, expected_height), actual });
    }
    check_size(actual)?;

    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_DIMENSION);
    limits.max_image_height = Some(MAX_DIMENSION);
    limits.max_alloc = Some(MAX_DECODER_ALLOC);
    decoder.set_limits(limits).map_err(|error| Error::TooLarge(error.to_string()))?;

    let picture = DynamicImage::from_decoder(decoder).map_err(|error| Error::Invalid(error.to_string()))?;
    let mut pixels = picture.into_rgba8();
    for pixel in pixels.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new(vec![Frame::new(pixels)])))
}

/// Check the dimensions before any pixel storage is allocated.
fn check_size((width, height): (u32, u32)) -> Result<(), Error> {
    if width == 0 || height == 0 {
        return Err(Error::TooLarge("the frame has no pixels".into()));
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(Error::TooLarge(format!(
            "it is {width} by {height} pixels, and pictures up to {MAX_DIMENSION} by {MAX_DIMENSION} are read"
        )));
    }
    let pixels = u64::from(width).saturating_mul(u64::from(height));
    if pixels > MAX_PIXELS {
        return Err(Error::TooLarge(format!("it has {pixels} pixels, and up to {MAX_PIXELS} are read")));
    }
    let bytes = pixels.saturating_mul(4);
    if bytes > MAX_PIXEL_BYTES {
        return Err(Error::TooLarge(format!("it needs {bytes} pixel bytes, and up to {MAX_PIXEL_BYTES} are read")));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use image::{Rgb, RgbImage, codecs::jpeg::JpegEncoder};

    use super::{Error, MAX_DIMENSION, check_size, decode_packet};

    fn jpeg(width: u32, height: u32) -> Vec<u8> {
        let picture = RgbImage::from_pixel(width, height, Rgb([220, 30, 10]));
        let mut bytes = Vec::new();
        JpegEncoder::new_with_quality(&mut bytes, 100).encode_image(&picture).unwrap();
        bytes
    }

    #[test]
    fn decodes_a_synthetic_jpeg_into_bgra() {
        let bytes = jpeg(2, 2);
        // JPEG is lossy even at quality 100. Compare with the decoded RGB channels.
        let reference = image::load_from_memory(&bytes).unwrap().to_rgb8();
        let rendered = decode_packet(&bytes, 2, 2).unwrap();
        assert_eq!(rendered.size(0).width.0, 2);
        assert_eq!(rendered.size(0).height.0, 2);
        let pixels = rendered.as_bytes(0).unwrap();
        assert_eq!(pixels.len(), 2 * 2 * 4);
        for (pixel, rgb) in pixels.chunks_exact(4).zip(reference.pixels()) {
            assert_eq!(pixel, &[rgb[2], rgb[1], rgb[0], 255], "blue comes first for the renderer");
        }
    }

    #[test]
    fn refuses_a_jpeg_whose_dimensions_do_not_match_the_movie() {
        let error = decode_packet(&jpeg(2, 2), 3, 2).unwrap_err();
        assert_eq!(error, Error::DimensionMismatch { expected: (3, 2), actual: (2, 2) });
    }

    #[test]
    fn refuses_oversized_dimensions_before_decoding_pixels() {
        let picture = jpeg(MAX_DIMENSION + 1, 1);
        let error = decode_packet(&picture, MAX_DIMENSION + 1, 1).unwrap_err();
        assert!(matches!(error, Error::TooLarge(_)), "{error:?}");
    }

    #[test]
    fn refuses_a_frame_past_the_declared_pixel_bound() {
        let error = check_size((16_384, 1_025)).unwrap_err();
        assert!(matches!(error, Error::TooLarge(_)), "{error:?}");
        assert!(check_size((16_384, 1_024)).is_ok(), "a frame of the bound is read");
        assert!(check_size((0, 10)).is_err(), "a frame with no pixels is refused");
    }

    #[test]
    fn refuses_invalid_jpeg_data() {
        let error = decode_packet(b"not a jpeg", 2, 2).unwrap_err();
        assert!(matches!(error, Error::Invalid(_)), "{error:?}");
    }
}
