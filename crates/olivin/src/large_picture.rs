//! Pictures larger than the graphics can draw: they are drawn scaled down, never refused.

use std::io::Cursor;

use gpui::RenderImage;
use image::codecs::gif::{GifDecoder, GifEncoder, Repeat};
use image::codecs::webp::WebPDecoder;
use image::{AnimationDecoder, DynamicImage, Frame, ImageDecoder, ImageFormat, ImageReader};

/// The longest side the graphics draw on every system; a longer picture is scaled down to it.
pub(crate) const SIDE: u32 = 8192;
/// A file that claims to need more memory than this is taken for a broken or a hostile one.
pub(crate) const MOST_MEMORY: u64 = 4 << 30;

/// The size a picture of this size is drawn in, when it is too large for the graphics.
pub(crate) fn smaller(width: u32, height: u32) -> Option<(u32, u32)> {
    let long = width.max(height);
    let side = |length: u32| (u64::from(length) * u64::from(SIDE) / u64::from(long)).max(1) as u32;
    (long > SIDE).then(|| (side(width), side(height)))
}

/// Decodes one picture that does not move, without a limit for its sides.
pub(crate) fn decode(bytes: &[u8], format: ImageFormat) -> Option<DynamicImage> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    reader.no_limits();
    let decoder = reader.into_decoder().ok()?;
    if decoder.total_bytes() > MOST_MEMORY {
        return None;
    }
    DynamicImage::from_decoder(decoder).ok()
}

/// The frames of an animation. Each one is as large as the whole picture.
fn frames<'a>(decoder: impl ImageDecoder + AnimationDecoder<'a>) -> Option<image::Frames<'a>> {
    let (width, height) = decoder.dimensions();
    (u64::from(width) * u64::from(height) * 4 <= MOST_MEMORY).then(|| decoder.into_frames())
}

pub(crate) fn animation(bytes: &[u8], format: ImageFormat) -> Option<image::Frames<'_>> {
    match format {
        ImageFormat::Gif => frames(GifDecoder::new(Cursor::new(bytes)).ok()?),
        ImageFormat::WebP => frames(WebPDecoder::new(Cursor::new(bytes)).ok()?),
        _ => None,
    }
}

fn scaled(frame: Frame, (width, height): (u32, u32)) -> Frame {
    let delay = frame.delay();
    Frame::from_parts(image::imageops::thumbnail(frame.buffer(), width, height), 0, 0, delay)
}

/// The picture in `bytes`, drawn in `size`.
pub(crate) fn render(bytes: &[u8], format: ImageFormat, size: (u32, u32)) -> Option<RenderImage> {
    let mut frames: Vec<Frame> = if format == ImageFormat::Gif {
        animation(bytes, format)?.map(|frame| Some(scaled(frame.ok()?, size))).collect::<Option<_>>()?
    } else {
        vec![Frame::new(decode(bytes, format)?.thumbnail_exact(size.0, size.1).into_rgba8())]
    };
    for frame in &mut frames {
        // gpui takes blue before red.
        for pixel in frame.buffer_mut().pixels_mut() {
            pixel.0.swap(0, 2);
        }
    }
    (!frames.is_empty()).then(|| RenderImage::new(frames))
}

/// The animation in `bytes` as a GIF whose frames take `most` bytes together. `None` when its frames cannot be read,
/// `Some(None)` when it can stay as it is.
pub(crate) fn lighter(bytes: &[u8], format: ImageFormat, most: u64) -> Option<Option<Vec<u8>>> {
    let (mut size, mut total) = ((0, 0), 0_u64);
    for frame in animation(bytes, format)? {
        size = frame.ok()?.buffer().dimensions();
        total += u64::from(size.0) * u64::from(size.1) * 4;
    }
    if total == 0 {
        return None;
    }
    let (width, height) = smaller(size.0, size.1).unwrap_or(size);
    let scale = (most as f64 / total as f64).sqrt() * f64::from(size.0) / f64::from(width);
    if size == (width, height) && scale >= 1. {
        return Some(None);
    }
    let side = |length: u32| (f64::from(length) * scale.min(1.)).max(1.) as u32;
    let mut gif = Vec::new();
    {
        let mut encoder = GifEncoder::new_with_speed(&mut gif, 10);
        encoder.set_repeat(Repeat::Infinite).ok()?;
        for frame in animation(bytes, format)? {
            encoder.encode_frame(scaled(frame.ok()?, (side(width), side(height)))).ok()?;
        }
    }
    Some(Some(gif))
}

/// The SVG `text`, `width` by `height` large, with a longer side of `side`.
pub(crate) fn svg(text: &str, (width, height): (f32, f32), side: f32) -> Option<String> {
    let options = roxmltree::ParsingOptions { allow_dtd: true, ..Default::default() };
    let root = roxmltree::Document::parse_with_options(text, options).ok()?.root_element().range();
    let scale = side / width.max(height);
    Some(format!(
        "{}<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"{}\" height=\"{}\" viewBox=\"0 0 {width} {height}\">{}</svg>",
        text.get(..root.start)?,
        (width * scale).max(1.),
        (height * scale).max(1.),
        text.get(root)?,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heavy_animation_gets_smaller_frames_and_keeps_all_of_them() {
        let mut gif = Vec::new();
        let mut encoder = GifEncoder::new(&mut gif);
        for shade in [0, 100, 200] {
            let frame = image::RgbaImage::from_pixel(40, 20, image::Rgba([shade, 0, 0, 255]));
            encoder.encode_frame(Frame::from_parts(frame, 0, 0, image::Delay::from_numer_denom_ms(70, 1))).unwrap();
        }
        drop(encoder);
        assert_eq!(lighter(&gif, ImageFormat::Gif, 40 * 20 * 4 * 3), Some(None), "it fits");
        let small = lighter(&gif, ImageFormat::Gif, 20 * 10 * 4 * 3).unwrap().unwrap();
        let frames: Vec<Frame> = animation(&small, ImageFormat::Gif).unwrap().map(Result::unwrap).collect();
        assert_eq!(frames.len(), 3);
        assert!(frames.iter().all(|frame| frame.buffer().dimensions() == (20, 10)));
        assert!(frames.iter().all(|frame| frame.delay().numer_denom_ms() == (70, 1)));
        assert_eq!(lighter(b"GIF89a", ImageFormat::Gif, 100), None);
    }

    #[test]
    fn a_file_that_claims_more_than_the_memory_is_refused() {
        let mut gif = Vec::new();
        GifEncoder::new(&mut gif).encode(&[1, 2, 3], 1, 1, image::ExtendedColorType::Rgb8).unwrap();
        gif.splice(6..10, [255; 4]);
        assert!(animation(&gif, ImageFormat::Gif).is_none(), "65,535 by 65,535 pixels");
        assert_eq!(smaller(65_535, 1), Some((8192, 1)));
        assert_eq!(smaller(8192, 8192), None);
    }
}
