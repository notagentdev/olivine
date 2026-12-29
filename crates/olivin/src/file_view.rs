//! The tab of a file that is no note and no whiteboard: a PDF, a picture, an audio file that is played here, or a
//! page with the name, the size and a button that opens the file in the app of the system.
//! Contract: `docs/contracts.md`, "a tab for a picture and for any other file".

use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{
    App, Context, Image, ImageFormat, ImageSource, IntoElement, ObjectFit, Render, RenderImage, Subscription, Window,
    canvas, div, img, prelude::*, px,
};
use olivin_core::{Camera, FileKind, VaultPath, Vec2};
use olivin_pdf::layout::Position;
use olivin_pdf::links::Fragment;
use olivin_pdf_view::{Highlight, Options, PdfEvent, PdfView};
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, IconName, RADIUS_S, icon, theme};
use olivin_vault::Vault;

use super::epub_tab::{Reader, is_epub};
use super::wav_controls::WavControls;
use super::{TabKind, Workspace};
use crate::large_picture::{self, SIDE};
use crate::named;
use crate::video::VideoView;
use crate::wav_player::{Decoded, decode_audio};

#[path = "file_view/video_tab.rs"]
mod video_tab;

#[cfg(test)]
#[path = "file_view/video_tab_tests.rs"]
mod video_tab_tests;

/// The space around a picture that is fitted to its tab.
const MARGIN: f32 = 16.;
const ENDINGS: [&str; 8] = ["avif", "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg"];
const CANNOT_SHOW: &str = "Cannot show this picture";
pub(super) const CANNOT_READ: &str = "Cannot read this file";
/// An audio file larger than this is not read: the player holds 64 MB of samples.
const MAX_WAV_BYTES: u64 = 65 << 20;
const TOO_LARGE: &str = "This audio file is too large to play";

/// Whether the ending of `path` is one of a picture.
pub(crate) fn is_picture(path: &VaultPath) -> bool {
    path.extension().is_some_and(|ending| ENDINGS.iter().any(|known| ending.eq_ignore_ascii_case(known)))
}

pub(crate) fn is_pdf(path: &VaultPath) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("pdf"))
}

/// Whether `path` is an audio file, which is played in its tab.
pub(crate) fn is_audio(path: &VaultPath) -> bool {
    path.extension().is_some_and(|ext| {
        ["wav", "flac", "aiff", "aif", "aifc", "au", "snd"].iter().any(|supported| ext.eq_ignore_ascii_case(supported))
    })
}

/// Whether Olivine has its own view for this file type.
pub(crate) fn opens_in_app(path: &VaultPath) -> bool {
    matches!(path.kind(), FileKind::Note | FileKind::Canvas)
        || super::base_tab::is_base(path)
        || is_picture(path)
        || is_pdf(path)
        || is_audio(path)
        || video_tab::is_video(path)
        || is_epub(path)
        || olivin_widgets::is_widget(path)
}

/// The size a picture of `natural` size is shown in, inside a tab of `tab` size: its own size, or as large
/// as fits with [`MARGIN`] around it and never larger than its own size.
pub(crate) fn picture_size(natural: (f32, f32), tab: (f32, f32), own: bool) -> (f32, f32) {
    let (width, height) = natural;
    if own || width <= 0. || height <= 0. {
        return natural;
    }
    let scale = ((tab.0 - 2. * MARGIN) / width).min((tab.1 - 2. * MARGIN) / height).clamp(0., 1.);
    (width * scale, height * scale)
}

/// A size in bytes as text: "512 B", "12 KB", "1.2 MB".
pub(crate) fn size_text(bytes: u64) -> String {
    if bytes < 1024 {
        return format!("{bytes} B");
    }
    let mut value = bytes as f64 / 1024.;
    let mut unit = 0;
    while value >= 1023.5 && unit < 2 {
        value /= 1024.;
        unit += 1;
    }
    let unit = ["KB", "MB", "GB"].get(unit).copied().unwrap_or("GB");
    if value < 9.95 { format!("{value:.1} {unit}").replace(".0 ", " ") } else { format!("{value:.0} {unit}") }
}

struct Picture {
    /// Decoded once, off the main thread: a file that cannot be decoded is no picture.
    image: Arc<RenderImage>,
    width: f32,
    height: f32,
}

enum Content<P = gpui::Entity<PdfView>, W = gpui::Entity<WavControls>, V = gpui::Entity<VideoView>> {
    Loading,
    Pdf(P),
    // The reader takes the parsed book when a window is available on first render.
    Epub(Option<Box<olivin_epub::Book>>),
    EpubError(String),
    Picture(Picture),
    /// An audio file: its decoded samples while it loads, and the controls that play it once the tab shows it.
    Wav(W),
    /// A movie: the view that plays it.
    Video(V),
    /// The page of a file: the line of a fault, when there is one.
    Page(Option<&'static str>),
}

struct Loaded {
    size: u64,
    content: Content<Vec<u8>, Result<Decoded, String>, Vec<u8>>,
}

/// Reads `path` for the view. Runs off the main thread.
fn load(root: &Path, path: &VaultPath, decode_with: impl FnOnce(Image) -> Option<Arc<RenderImage>>) -> Loaded {
    let page = |size, fault| Loaded { size, content: Content::Page(fault) };
    let Ok(metadata) = std::fs::metadata(path.to_fs(root)) else { return page(0, Some(CANNOT_READ)) };
    let size = metadata.len();
    if is_pdf(path) || is_epub(path) {
        return match Vault::open(root).and_then(|vault| vault.read_bytes(path)) {
            Ok(bytes) if is_epub(path) => {
                let content = match olivin_epub::Book::open(&bytes) {
                    Ok(book) => Content::Epub(Some(Box::new(book))),
                    Err(error) => Content::EpubError(error.to_string()),
                };
                Loaded { size, content }
            }
            Ok(bytes) => Loaded { size, content: Content::Pdf(bytes) },
            Err(_) => page(size, Some(CANNOT_READ)),
        };
    }
    if is_audio(path) && size > MAX_WAV_BYTES {
        return page(size, Some(TOO_LARGE));
    }
    if is_audio(path) {
        return match Vault::open(root).and_then(|vault| vault.read_bytes(path)) {
            Ok(bytes) => Loaded { size, content: Content::Wav(decode_audio(&bytes)) },
            Err(_) => page(size, Some(CANNOT_READ)),
        };
    }
    if video_tab::is_video(path) {
        return match crate::video::read::read(root, path) {
            Ok(bytes) if video_tab::supported(&bytes) => Loaded { size, content: Content::Video(bytes) },
            Ok(_) => page(size, Some(video_tab::CANNOT_SHOW)),
            Err(crate::video::read::ReadError::TooLarge) => page(size, Some(video_tab::TOO_LARGE)),
            Err(crate::video::read::ReadError::Io(_)) => page(size, Some(CANNOT_READ)),
        };
    }
    if !is_picture(path) {
        return page(size, None);
    }
    let bytes = match Vault::open(root).and_then(|vault| vault.read_bytes(path)) {
        Ok(bytes) => bytes,
        Err(_) => return page(size, Some(CANNOT_READ)),
    };
    match decode(bytes, path, decode_with) {
        Some(picture) => Loaded { size, content: Content::Picture(picture) },
        None => page(size, Some(CANNOT_SHOW)),
    }
}

/// The controls that play the decoded audio, made in the thread of the window.
fn controls(audio: Result<Decoded, String>, cx: &mut Context<FileView>) -> gpui::Entity<WavControls> {
    cx.new(|_| WavControls::new(audio))
}

/// Reads a file for a whiteboard card as for a file tab.
pub(super) fn load_card(
    root: &Path,
    path: &VaultPath,
    decode_with: impl FnOnce(Image) -> Option<Arc<RenderImage>>,
    render_pdf: impl FnOnce(Vec<u8>) -> Result<(Arc<RenderImage>, usize), String>,
) -> Result<(Arc<RenderImage>, Option<usize>), String> {
    match load(root, path, decode_with).content {
        Content::Picture(picture) => Ok((picture.image, None)),
        Content::Pdf(bytes) => render_pdf(bytes).map(|(image, pages)| (image, Some(pages))),
        Content::Page(Some(message)) => Err(message.into()),
        _ => Err(CANNOT_READ.into()),
    }
}

/// Decode the primary still image and its optional alpha plane on the file loader's thread.
/// Read both AV1 headers before allocating image planes. Bound the larger 16-bit layout
/// and reject an alpha plane whose extent differs from the primary image.
fn avif(bytes: &[u8]) -> Option<Picture> {
    // Reject partial ISO BMFF boxes before handing them to the AV1 parser.
    let mut rest = bytes;
    while !rest.is_empty() {
        let size = u32::from_be_bytes(rest.get(..4)?.try_into().ok()?);
        let (header, length) = match size {
            0 => (8, rest.len()),
            1 => (16, usize::try_from(u64::from_be_bytes(rest.get(8..16)?.try_into().ok()?)).ok()?),
            short => (8, usize::try_from(short).ok()?),
        };
        if length < header {
            return None;
        }
        rest = rest.get(length..)?;
    }
    // A malformed nested box can still trip a debug assertion inside avif-parse.
    std::panic::catch_unwind(|| avif_picture(bytes)).ok().flatten()
}

fn avif_picture(bytes: &[u8]) -> Option<Picture> {
    use avif_decode::Image as Pixels;
    let mut input = bytes;
    let data = avif_parse::read_avif(&mut input).ok()?;
    let extent = |meta: &avif_parse::AV1Metadata| (meta.max_frame_width.get(), meta.max_frame_height.get());
    let meta = data.primary_item_metadata().ok()?;
    let (width, height) = extent(&meta);
    if u64::from(width) * u64::from(height) > large_picture::MOST_MEMORY / 8
        || data.alpha_item_metadata().ok()?.is_some_and(|meta| extent(&meta) != (width, height))
    {
        return None;
    }
    // avif-decode 1.0.2 divides twice for premultiplied images. Repack the
    // original AV1 items without the prem reference and undo it once below.
    let premultiplied = data.premultiplied_alpha;
    let mut packed = Vec::new();
    let input = if premultiplied {
        avif_serialize::Aviffy::new()
            .set_chroma_subsampling(meta.chroma_subsampling)
            .set_monochrome(meta.monochrome)
            .write(&mut packed, &data.primary_item, Some(data.alpha_item.as_ref()?), width, height, meta.bit_depth)
            .ok()?;
        packed.as_slice()
    } else {
        bytes
    };
    drop(data);
    let decoded = avif_decode::Decoder::from_avif(input).ok()?.to_image().ok()?;
    drop(packed);
    let low = avif_low;
    let rgba = match decoded {
        Pixels::Rgb8(img) => rgba8(img.width(), img.height(), img.pixels().map(|p| [p.r, p.g, p.b, 255])),
        Pixels::Rgba8(img) => rgba8(
            img.width(),
            img.height(),
            img.pixels().map(|p| avif_rgba([p.r, p.g, p.b, p.a].map(|c| u16::from(c) * 257), premultiplied)),
        ),
        Pixels::Rgb16(img) => {
            rgba8(img.width(), img.height(), img.pixels().map(|p| [low(p.r), low(p.g), low(p.b), 255]))
        }
        Pixels::Rgba16(img) => {
            rgba8(img.width(), img.height(), img.pixels().map(|p| avif_rgba([p.r, p.g, p.b, p.a], premultiplied)))
        }
        Pixels::Gray8(img) => {
            rgba8(img.width(), img.height(), img.pixels().map(|p| [p.value(), p.value(), p.value(), 255]))
        }
        Pixels::Gray16(img) => rgba8(
            img.width(),
            img.height(),
            img.pixels().map(|p| {
                let v = low(p.value());
                [v, v, v, 255]
            }),
        ),
    }?;
    let (width, height) = rgba.dimensions();
    let mut frame = match large_picture::smaller(width, height) {
        Some((w, h)) => image::imageops::thumbnail(&rgba, w, h),
        None => rgba,
    };
    avif_bgra(&mut frame);
    let image = Arc::new(RenderImage::new(vec![image::Frame::new(frame)]));
    Some(Picture { image, width: width as f32, height: height as f32 })
}

fn avif_rgba([r, g, b, a]: [u16; 4], premultiplied: bool) -> [u8; 4] {
    if !premultiplied || a == u16::MAX {
        return [r, g, b, a].map(avif_low);
    }
    if a == 0 {
        return [0; 4];
    }
    let alpha = u32::from(a);
    let straight = |c| ((u32::from(c) * 255 + alpha / 2) / alpha).min(255) as u8;
    [straight(r), straight(g), straight(b), avif_low(a)]
}

#[test]
fn premultiplied_avif_keeps_color_and_uses_straight_alpha() {
    let color = avif_parse::read_avif(&mut include_bytes!("../tests/fixtures/red.avif").as_slice()).unwrap();
    let alpha = avif_parse::read_avif(&mut include_bytes!("../tests/fixtures/alpha.avif").as_slice()).unwrap();
    let bytes = avif_serialize::Aviffy::new().set_premultiplied_alpha(true).to_vec(
        &color.primary_item,
        Some(&alpha.primary_item),
        8,
        4,
        8,
    );
    assert!(avif_parse::read_avif(&mut bytes.as_slice()).unwrap().premultiplied_alpha);
    let picture = avif(&bytes).unwrap();
    let pixels = picture.image.as_bytes(0).unwrap();
    assert_eq!(pixels.len(), 8 * 4 * 4);
    for pixel in pixels.chunks_exact(4) {
        assert!(pixel[2] > 230 && (112..=144).contains(&pixel[3]), "{pixel:?}");
    }
    assert_eq!(avif_rgba([8192, 16384, 40960, 32768], true), [64, 128, 255, 128]);
    assert_eq!(avif_rgba([65535, 1, 1, 0], true), [0; 4]);
}

fn avif_low(channel: u16) -> u8 {
    ((u32::from(channel) + 128) / 257) as u8
}

// GPUI's image loader uses straight-alpha BGRA, not premultiplied BGRA.
fn avif_bgra(frame: &mut image::RgbaImage) {
    for pixel in frame.pixels_mut() {
        pixel.0.swap(0, 2);
    }
}

fn rgba8(width: usize, height: usize, pixels: impl Iterator<Item = [u8; 4]>) -> Option<image::RgbaImage> {
    let count = width.checked_mul(height)?.checked_mul(4)?;
    if count == 0 || u64::try_from(count).ok()? > large_picture::MOST_MEMORY {
        return None;
    }
    let mut data = Vec::new();
    data.try_reserve_exact(count).ok()?;
    data.extend(pixels.flatten());
    image::RgbaImage::from_raw(u32::try_from(width).ok()?, u32::try_from(height).ok()?, data)
}

#[test]
fn avif_output_keeps_straight_alpha_and_bounded_dimensions() {
    let mut image = rgba8(3, 1, [[200, 100, 50, 128], [20, 20, 20, 0], [255, 0, 0, 255]].into_iter()).unwrap();
    avif_bgra(&mut image);
    assert_eq!(image.into_raw(), [50, 100, 200, 128, 20, 20, 20, 0, 0, 0, 255, 255]);
    assert_eq!([0, 128, 32768, 65535].map(avif_low), [0, 0, 128, 255]);
    let gray = avif_low(32768);
    let mut image = rgba8(1, 1, [[gray, gray, gray, 255]].into_iter()).unwrap();
    avif_bgra(&mut image);
    assert_eq!(image.into_raw(), [128, 128, 128, 255]);
    assert!(rgba8(usize::MAX, 2, std::iter::empty()).is_none());
    assert!(rgba8(0, 1, std::iter::empty()).is_none());
    assert!(rgba8(2, 1, [[0, 0, 0, 0]].into_iter()).is_none());
}

#[test]
fn avif_channels_are_in_display_order_and_truncated_files_are_rejected() {
    let bytes = include_bytes!("../tests/fixtures/red.avif");
    let picture = avif(bytes).unwrap();
    assert_eq!((picture.width, picture.height), (8., 4.));
    let frame = picture.image.as_bytes(0).unwrap();
    assert_eq!(frame.len(), 8 * 4 * 4);
    for pixel in frame.chunks_exact(4) {
        let [b, g, r, a] = pixel else { panic!("incomplete pixel") };
        assert!(*r > 200 && *g < 40 && *b < 40 && *a == 255, "{pixel:?}");
    }
    assert!(avif(&bytes[..bytes.len() / 2]).is_none());
}

/// The picture in `bytes` and its own size, unless it cannot be shown. The bytes say which format it is;
/// only an SVG has no mark of its own. A picture too large for the graphics is drawn scaled down.
fn decode(
    bytes: Vec<u8>,
    path: &VaultPath,
    decode_with: impl FnOnce(Image) -> Option<Arc<RenderImage>>,
) -> Option<Picture> {
    let (format, (width, height)) = match image::guess_format(&bytes) {
        Ok(image::ImageFormat::Avif) => return avif(&bytes),
        Ok(raster) => {
            let shown = match raster {
                image::ImageFormat::Png => ImageFormat::Png,
                image::ImageFormat::Jpeg => ImageFormat::Jpeg,
                image::ImageFormat::Gif => ImageFormat::Gif,
                image::ImageFormat::WebP => ImageFormat::Webp,
                image::ImageFormat::Bmp => ImageFormat::Bmp,
                image::ImageFormat::Tiff => ImageFormat::Tiff,
                _ => return None,
            };
            let mut reader = image::ImageReader::with_format(Cursor::new(&bytes), raster);
            reader.no_limits();
            let (width, height) = reader.into_dimensions().ok()?;
            if let Some(size) = large_picture::smaller(width, height) {
                let image = Arc::new(large_picture::render(&bytes, raster, size)?);
                return Some(Picture { image, width: width as f32, height: height as f32 });
            }
            (shown, (width as f32, height as f32))
        }
        Err(_) if path.extension().is_some_and(|ending| ending.eq_ignore_ascii_case("svg")) => {
            let tree = usvg::Tree::from_data(&bytes, &usvg::Options::default()).ok()?;
            let (width, height) = (tree.size().width(), tree.size().height());
            if width.max(height) > SIDE as f32 {
                let bytes = if bytes.starts_with(&[0x1f, 0x8b]) { usvg::decompress_svgz(&bytes).ok()? } else { bytes };
                let svg = large_picture::svg(std::str::from_utf8(&bytes).ok()?, (width, height), SIDE as f32)?;
                let image = decode_with(Image::from_bytes(ImageFormat::Svg, svg.into_bytes()))?;
                return Some(Picture { image, width, height });
            }
            (ImageFormat::Svg, (width, height))
        }
        Err(_) => return None,
    };
    if width < 1. || height < 1. {
        return None;
    }
    let image = decode_with(Image::from_bytes(format, bytes))?;
    let own = image.size(0);
    Some(Picture { image, width: own.width.0 as f32, height: own.height.0 as f32 })
}

#[test]
fn a_card_reads_files_of_any_size() {
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, start: &[u8], size: u64| {
        let path = VaultPath::new(name).unwrap();
        std::fs::write(path.to_fs(dir.path()), start).unwrap();
        std::fs::File::options().write(true).open(path.to_fs(dir.path())).unwrap().set_len(size).unwrap();
        path
    };
    let mut read = 0;
    let pdf = file("book.pdf", b"%PDF", 201 * 1024 * 1024);
    let _ = load_card(
        dir.path(),
        &pdf,
        |_| None,
        |bytes| {
            read = bytes.len();
            Err(String::new())
        },
    );
    assert_eq!(read, 201 * 1024 * 1024);
    // A picture with 51 MB behind its end.
    let png = include_bytes!("../../../assets/app-icon/png/olivin-16.png");
    let png = file("picture.png", png, 51 * 1024 * 1024);
    let mut drawn = false;
    let _ = load_card(
        dir.path(),
        &png,
        |_| {
            drawn = true;
            None
        },
        |_| Err(String::new()),
    );
    assert!(drawn);
}

#[test]
fn a_picture_wider_than_a_texture_is_drawn_smaller_and_keeps_its_own_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = VaultPath::new("wide.png").unwrap();
    let wide = image::RgbaImage::from_pixel(40_000, 20, image::Rgba([10, 20, 30, 255]));
    wide.save(path.to_fs(dir.path())).unwrap();
    let Content::Picture(picture) = load(dir.path(), &path, |_| None).content else { panic!("no picture") };
    assert_eq!((picture.width, picture.height), (40_000., 20.));
    let drawn = picture.image.size(0);
    assert_eq!((drawn.width.0, drawn.height.0), (8192, 4));
    // The renderer takes blue before red.
    assert_eq!(picture.image.as_bytes(0).unwrap().get(..4), Some([30, 20, 10, 255].as_slice()));
}

#[test]
fn a_large_svg_reaches_the_renderer_in_a_size_it_can_draw() {
    let path = VaultPath::new("image.svg").unwrap();
    for size in [r#"width="50000" height="25000""#, r#"viewBox="0 0 50000 25000""#] {
        let svg = format!(
            r#"<?xml version="1.0"?><svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" {size}><rect width="9" height="9"/></svg>"#
        );
        let mut drawn = None;
        decode(svg.into_bytes(), &path, |image| {
            let tree = usvg::Tree::from_data(image.bytes(), &usvg::Options::default()).unwrap();
            drawn = Some((tree.size().width(), tree.size().height()));
            assert!(tree.root().has_children(), "the drawing is still in it");
            None
        });
        assert_eq!(drawn, Some((8192., 4096.)), "{size}");
    }
}

#[test]
fn directories_with_media_extensions_are_not_readable_cards() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["docs.pdf", "photos.jpg", "beep.wav"] {
        let path = VaultPath::new(name).unwrap();
        std::fs::create_dir(path.to_fs(dir.path())).unwrap();
        let loaded = load_card(dir.path(), &path, |_| panic!("decoded {name}"), |_| panic!("rendered {name}"));
        assert_eq!(loaded.err().as_deref(), Some(CANNOT_READ));
    }
}

#[test]
fn invalid_images_never_reach_the_renderer() {
    let path = VaultPath::new("image.svg").unwrap();
    for bytes in [b"\xff\xd8\xff".as_slice(), b"GIF89a", b"RIFF1234WEBP", b"BM", b"II*\0", b"P6\n"] {
        assert!(decode(bytes.to_vec(), &path, |_| panic!("unexpected render")).is_none());
    }
}

pub(crate) struct FileView {
    scroll: gpui::ScrollHandle,
    pub(super) path: VaultPath,
    root: PathBuf,
    pub(super) epub: Reader,
    pub(super) options: Options,
    pub(super) position: Option<Position>,
    pending: Option<Fragment>,
    pub(super) highlights: Vec<Highlight>,
    size: u64,
    content: Content,
    visible: bool,
    /// Whether the picture is shown in its own size (a click changes it).
    own_size: bool,
    wheel_zoom: Option<f32>,
    /// The size of the tab, as it was drawn last.
    tab: (f32, f32),
    /// Bumped by every read, so an answer nobody waits for is dropped.
    job: u64,
    /// Takes the picture out of the caches of gpui when the view goes.
    _release: Subscription,
    #[cfg(test)]
    opened: Vec<PathBuf>,
}

impl FileView {
    pub(crate) fn new(path: VaultPath, root: PathBuf, cx: &mut Context<Self>) -> Self {
        let release = cx.on_release(|this, cx| {
            this.drop_picture(cx);
            this.stop_media(cx);
        });
        let mut view = Self {
            scroll: gpui::ScrollHandle::new(),
            path,
            root,
            epub: Reader::default(),
            options: Options::default(),
            position: None,
            pending: None,
            highlights: Vec::new(),
            size: 0,
            content: Content::Loading,
            visible: true,
            own_size: false,
            wheel_zoom: None,
            tab: (0., 0.),
            job: 0,
            _release: release,
            #[cfg(test)]
            opened: Vec::new(),
        };
        view.reload(cx);
        view
    }

    /// Reads the file again, off the main thread. Media stops immediately; other content stays until loaded.
    pub(crate) fn reload(&mut self, cx: &mut Context<Self>) {
        self.stop_media(cx);
        if matches!(self.content, Content::Wav(_) | Content::Video(_)) {
            self.content = Content::Loading;
            cx.notify();
        }
        self.job += 1;
        let job = self.job;
        let (root, path) = (self.root.clone(), self.path.clone());
        // The renderer of gpui draws an SVG; its type cannot be named outside gpui.
        let renderer = cx.svg_renderer();
        cx.spawn(async move |this, cx| {
            let loaded = cx
                .background_executor()
                .spawn(async move { load(&root, &path, move |image| image.to_image_data(renderer).ok()) })
                .await;
            this.update(cx, |this, cx| {
                if this.job == job {
                    this.drop_picture(cx);
                    this.epub.view = None;
                    this.size = loaded.size;
                    this.content = match loaded.content {
                        Content::Pdf(bytes) => Content::Pdf(this.reader(bytes, cx)),
                        Content::Epub(book) => Content::Epub(book),
                        Content::EpubError(error) => Content::EpubError(error),
                        Content::Loading => Content::Loading,
                        Content::Picture(picture) => Content::Picture(picture),
                        Content::Wav(audio) => Content::Wav(controls(audio, cx)),
                        Content::Video(bytes) => Content::Video(this.movie(bytes, cx)),
                        Content::Page(error) => Content::Page(error),
                    };
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn pdf(&self) -> Option<&gpui::Entity<PdfView>> {
        if let Content::Pdf(view) = &self.content { Some(view) } else { None }
    }

    pub(super) fn open_fragment(&mut self, fragment: Fragment, cx: &mut Context<Self>) {
        if let Some(reader) = self.pdf() {
            reader.update(cx, |reader, cx| reader.open_fragment(fragment, cx));
        } else {
            self.pending = Some(fragment);
        }
    }

    fn reader(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) -> gpui::Entity<PdfView> {
        let old = self.pdf().cloned();
        // An edit can replace the reader before its debounced scroll event reaches the tab.
        let position = old.as_ref().and_then(|view| view.read(cx).current_position()).or(self.position);
        let password = old.as_ref().and_then(|reader| reader.read(cx).password().map(str::to_owned));
        let reader = cx.new(|cx| {
            let name = self.path.stem().to_owned();
            let mut reader = PdfView::with_password(name, bytes, password, self.options.clone(), cx);
            reader.set_highlights(self.highlights.clone(), cx);
            if let Some(old) = &old {
                old.update(cx, |old, _| reader.take_over(old));
            }
            if let Some(position) = position {
                reader.set_position(position, cx);
            }
            if let Some(fragment) = self.pending.take() {
                reader.open_fragment(fragment, cx);
            }
            reader
        });
        cx.subscribe(&reader, |this, reader, event: &PdfEvent, cx| {
            if this.pdf() == Some(&reader) {
                cx.emit(event.clone());
            }
        })
        .detach();
        reader
    }

    fn drop_picture(&self, cx: &mut App) {
        if let Content::Picture(picture) = &self.content {
            cx.drop_image(picture.image.clone(), None);
        }
    }

    /// Stops media before the content is replaced or the view is released.
    fn stop_media(&mut self, cx: &mut App) {
        match &self.content {
            Content::Wav(sound) => sound.update(cx, |sound, cx| sound.stop(cx)),
            Content::Video(movie) => movie.update(cx, |movie, cx| movie.set_visible(false, cx)),
            _ => {}
        }
    }

    /// The view that plays a movie.
    fn movie(&self, bytes: Vec<u8>, cx: &mut Context<Self>) -> gpui::Entity<VideoView> {
        let name = self.path.file_name().to_owned();
        let movie = cx.new(|cx| VideoView::new(name, bytes, cx));
        if !self.visible {
            movie.update(cx, |movie, cx| movie.set_visible(false, cx));
        }
        movie
    }

    /// Pauses media while the tab is hidden, including when a load completes later.
    pub(crate) fn set_visible(&mut self, visible: bool, cx: &mut Context<Self>) {
        if self.visible == visible {
            return;
        }
        self.visible = visible;
        if !visible && let Content::Wav(sound) = &self.content {
            sound.update(cx, |sound, cx| sound.pause(cx));
        }
        if let Content::Video(movie) = &self.content {
            let movie = movie.clone();
            movie.update(cx, |movie, cx| movie.set_visible(visible, cx));
        }
    }

    /// The file was renamed or moved: it is shown under its new name.
    pub(crate) fn set_path(&mut self, path: VaultPath, cx: &mut Context<Self>) {
        self.path = path;
        self.reload(cx);
    }

    /// The file the button opens in the app of the system.
    pub(crate) fn system_path(&self) -> PathBuf {
        self.path.to_fs(&self.root)
    }

    pub(super) fn open_default(&mut self, cx: &mut Context<Self>) {
        let path = self.system_path();
        // The test platform of gpui cannot start another app.
        #[cfg(test)]
        {
            self.opened.push(path);
            cx.notify();
        }
        #[cfg(not(test))]
        cx.open_with_system(&path);
    }

    fn picture_dimensions(&self, picture: &Picture) -> (f32, f32) {
        match self.wheel_zoom {
            Some(zoom) => (picture.width * zoom, picture.height * zoom),
            None => picture_size((picture.width, picture.height), self.tab, self.own_size),
        }
    }

    fn zoom_picture(&mut self, event: &gpui::ScrollWheelEvent, _: &mut Window, cx: &mut Context<Self>) {
        // Leave precise two-finger scrolling to the scroller unless the shortcut key is held.
        if matches!(event.delta, gpui::ScrollDelta::Pixels(_)) && !event.modifiers.secondary() {
            return;
        }
        let Content::Picture(picture) = &self.content else { return };
        let delta = f32::from(event.delta.pixel_delta(px(20.)).y);
        let (width, height) = self.picture_dimensions(picture);
        if delta == 0. || !delta.is_finite() || width <= 0. || height <= 0. {
            return;
        }
        let viewport = Vec2::new(self.tab.0, self.tab.1);
        let margin = |tab: f32, picture: f32| ((tab - picture) * 0.5).max(MARGIN);
        let origin =
            Vec2::new(margin(self.tab.0, width), margin(self.tab.1, height)) + olivin_ui::to_vec2(self.scroll.offset());
        let zoom = width / picture.width;
        let mut camera = Camera { zoom, center: (viewport * 0.5 - origin) / zoom };
        let cursor = olivin_ui::to_vec2(event.position - self.scroll.bounds().origin);
        camera.zoom_about(cursor, viewport, (delta * 0.0025).exp());
        let top = camera.world_to_view(Vec2::ZERO, viewport);
        let offset = |tab: f32, side: f32, start: f32| {
            let overflow = (side * camera.zoom + 2. * MARGIN - tab).max(0.);
            (start - MARGIN).clamp(-overflow, 0.)
        };
        self.scroll.set_offset(olivin_ui::to_point(Vec2::new(
            offset(self.tab.0, picture.width, top.x),
            offset(self.tab.1, picture.height, top.y),
        )));
        self.wheel_zoom = Some(camera.zoom);
        cx.stop_propagation();
        cx.notify();
    }

    fn picture(&self, picture: &Picture, cx: &mut Context<Self>) -> gpui::AnyElement {
        let (width, height) = self.picture_dimensions(picture);
        let shown = named(div(), "file-picture")
            .flex_none()
            .w(px(width))
            .h(px(height))
            .cursor_pointer()
            .on_scroll_wheel(cx.listener(Self::zoom_picture))
            .child(img(ImageSource::Render(picture.image.clone())).size_full().object_fit(ObjectFit::Fill))
            .on_click(cx.listener(|this, _, _, cx| {
                this.own_size = this.wheel_zoom.take().is_none() && !this.own_size;
                this.scroll.set_offset(Default::default());
                cx.notify();
            }));
        // Centred only where it fits: a picture larger than the tab starts at the edge, so all of it can be scrolled to.
        let image = named(div(), "file-scroll")
            .size_full()
            .flex()
            .p(px(MARGIN))
            .overflow_scroll()
            .track_scroll(&self.scroll)
            .when(width + 2. * MARGIN <= self.tab.0, |scroller| scroller.justify_center())
            .when(height + 2. * MARGIN <= self.tab.1, |scroller| scroller.items_center())
            .child(shown);
        div()
            .relative()
            .size_full()
            .child(image)
            .child(olivin_ui::scrollbar("file-vertical", gpui::Axis::Vertical, &self.scroll))
            .child(olivin_ui::scrollbar("file-horizontal", gpui::Axis::Horizontal, &self.scroll))
            .into_any_element()
    }

    /// The button that opens the file in the app of the system.
    fn open_button(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        named(div(), "file-open")
            .px(px(10.))
            .py(px(4.))
            .rounded(RADIUS_S)
            .cursor_pointer()
            .whitespace_nowrap()
            .text_size(FONT_UI_SMALL)
            .text_color(theme.text_muted)
            .hover(move |style| style.bg(theme.control_hover))
            .child("Open in default app")
            .on_click(cx.listener(|this, _, _, cx| this.open_default(cx)))
    }

    /// The tab of an audio file: the controls of its player, with the button that opens the file in another app.
    fn wav(&self, sound: &gpui::Entity<WavControls>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = theme(cx).clone();
        let line = |key: &'static str, text: String| {
            named(div(), key).text_size(FONT_UI_SMALL).text_color(theme.text_muted).child(text)
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .size_full()
            .child(icon(IconName::FileMedia).size(px(48.)).text_color(theme.text_faint))
            .child(
                named(div(), "file-name")
                    .text_size(FONT_UI_MEDIUM)
                    .text_color(theme.text)
                    .child(self.path.file_name().to_owned()),
            )
            .child(line("file-size", size_text(self.size)))
            .child(sound.clone())
            .child(self.open_button(cx))
            .into_any_element()
    }

    /// The tab of a movie: the player of it, with the button that opens the file in another app.
    fn movie_tab(&self, movie: &gpui::Entity<VideoView>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = theme(cx).clone();
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .size_full()
            .child(movie.clone())
            .child(
                named(div(), "file-size")
                    .text_size(FONT_UI_SMALL)
                    .text_color(theme.text_muted)
                    .child(size_text(self.size)),
            )
            .child(self.open_button(cx))
            .into_any_element()
    }

    fn page(&self, fault: Option<&str>, cx: &mut Context<Self>) -> gpui::AnyElement {
        let theme = theme(cx).clone();
        let button = self.open_button(cx);
        let line = |key: &'static str, text: String| {
            named(div(), key).text_size(FONT_UI_SMALL).text_color(theme.text_muted).child(text)
        };
        div()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(12.))
            .size_full()
            .child(icon(IconName::File).size(px(48.)).text_color(theme.text_faint))
            .child(
                named(div(), "file-name")
                    .text_size(FONT_UI_MEDIUM)
                    .text_color(theme.text)
                    .child(self.path.file_name().to_owned()),
            )
            .child(line("file-size", size_text(self.size)))
            .children(fault.map(|fault| line("file-fault", fault.to_owned())))
            .child(button)
            .into_any_element()
    }
}

impl gpui::EventEmitter<PdfEvent> for FileView {}

impl Render for FileView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let view = cx.entity().downgrade();
        let measure = canvas(
            move |bounds, _, cx| {
                let tab = (f32::from(bounds.size.width), f32::from(bounds.size.height));
                view.update(cx, |this, cx| {
                    if this.tab != tab {
                        this.tab = tab;
                        cx.notify();
                    }
                })
                .ok();
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        if let Content::Epub(book) = &mut self.content
            && let Some(book) = book.take()
        {
            self.epub.open(*book, &self.path, window, cx);
        }
        let body = match &self.content {
            Content::Epub(_) => {
                self.epub.view.clone().map_or_else(|| div().into_any_element(), IntoElement::into_any_element)
            }
            Content::EpubError(error) => self.page(Some(error), cx),
            Content::Loading => div().into_any_element(),
            Content::Pdf(view) => view.clone().into_any_element(),
            Content::Picture(picture) => self.picture(picture, cx),
            Content::Wav(sound) => self.wav(sound, cx),
            Content::Video(movie) => self.movie_tab(movie, cx),
            Content::Page(fault) => self.page(*fault, cx),
        };
        named(div(), "file-view").relative().size_full().bg(theme(cx).background).child(measure).child(body)
    }
}

impl Workspace {
    /// Reads the file of every tab that shows `path` again.
    pub(super) fn reload_file_tabs(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        for view in self.pdf.live() {
            if &view.read(cx).path == path {
                view.update(cx, |view, cx| view.reload(cx));
            }
        }
        for tab in &self.tabs {
            if let (TabKind::File(view), Some(shown)) = (&tab.kind, tab.path())
                && shown == path
            {
                view.update(cx, |view, cx| view.reload(cx));
            }
        }
    }
}

#[cfg(test)]
impl Workspace {
    /// The view of the active tab, when it shows a file.
    pub(crate) fn file_view_for_test(&self) -> Option<&gpui::Entity<FileView>> {
        match &self.tabs.get(self.active?)?.kind {
            TabKind::File(view) => Some(view),
            _ => None,
        }
    }
}

#[cfg(test)]
impl FileView {
    pub(crate) fn is_loading(&self) -> bool {
        matches!(self.content, Content::Loading)
    }

    /// The line of a fault the page shows, when there is one.
    pub(crate) fn fault(&self) -> Option<&'static str> {
        match self.content {
            Content::Page(fault) => fault,
            _ => None,
        }
    }

    /// The own size of the picture, unless the file is not shown as one.
    pub(crate) fn natural(&self) -> Option<(f32, f32)> {
        match &self.content {
            Content::Picture(picture) => Some((picture.width, picture.height)),
            _ => None,
        }
    }

    /// The size of the tab, as it was drawn last, and whether the picture is in its own size.
    pub(crate) fn state(&self) -> ((f32, f32), bool) {
        (self.tab, self.own_size)
    }

    pub(crate) fn opened(&self) -> &[PathBuf] {
        &self.opened
    }

    pub(crate) fn name(&self) -> &str {
        self.path.file_name()
    }

    pub(crate) fn size_line(&self) -> String {
        size_text(self.size)
    }

    /// Whether the tab shows a movie.
    #[cfg(test)]
    pub(crate) fn shows_video(&self) -> bool {
        matches!(self.content, Content::Video(_))
    }

    /// The movie of the tab, so a test can see whether it is dropped with the tab.
    #[cfg(test)]
    pub(crate) fn video_for_test(&self) -> Option<gpui::WeakEntity<VideoView>> {
        match &self.content {
            Content::Video(movie) => Some(movie.downgrade()),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_is_fitted_with_a_margin_and_never_enlarged() {
        let near = |(a, b): (f32, f32), (c, d): (f32, f32)| (a - c).abs() < 0.01 && (b - d).abs() < 0.01;
        assert_eq!(picture_size((100., 50.), (800., 600.), false), (100., 50.));
        assert!(near(picture_size((3000., 1500.), (800., 600.), false), (768., 384.)));
        assert!(near(picture_size((1000., 2000.), (800., 600.), false), (284., 568.)));
        assert_eq!(picture_size((3000., 1500.), (800., 600.), true), (3000., 1500.));
        assert_eq!(picture_size((3000., 1500.), (0., 0.), false), (0., 0.));
    }

    #[test]
    fn a_size_is_written_in_the_unit_that_fits() {
        assert_eq!(size_text(0), "0 B");
        assert_eq!(size_text(512), "512 B");
        assert_eq!(size_text(1024), "1 KB");
        assert_eq!(size_text(12 * 1024), "12 KB");
        assert_eq!(size_text(1_258_291), "1.2 MB");
        assert_eq!(size_text(1024 * 1024 - 1), "1 MB");
        assert_eq!(size_text(3 * 1024 * 1024 * 1024), "3 GB");
    }

    #[test]
    fn supported_audio_files_open_in_the_app() {
        for name in ["a.wav", "a.WAV", "a.Wav", "a.flac", "a.FLAC", "a.aiff", "a.AIF", "a.aifc", "a.au", "a.SND"] {
            assert!(opens_in_app(&VaultPath::new(name).unwrap()), "{name}");
        }
        for name in ["a.mp3", "a.ogg", "a.m4a", "wav"] {
            assert!(!opens_in_app(&VaultPath::new(name).unwrap()), "{name}");
        }
    }

    /// The bytes of an audio file of `samples`: one channel, 8 kHz, 16 bits, as the recorder writes it.
    fn wave(samples: &[i16]) -> Vec<u8> {
        let samples: Vec<u8> = samples.iter().flat_map(|sample| sample.to_le_bytes()).collect();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"RIFF");
        bytes.extend_from_slice(&(36 + samples.len() as u32).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16u32.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&1u16.to_le_bytes());
        bytes.extend_from_slice(&8_000u32.to_le_bytes());
        bytes.extend_from_slice(&16_000u32.to_le_bytes());
        bytes.extend_from_slice(&2u16.to_le_bytes());
        bytes.extend_from_slice(&16u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&(samples.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&samples);
        bytes
    }

    #[test]
    fn the_bytes_of_a_wave_file_are_read_for_the_player() {
        let dir = tempfile::tempdir().unwrap();
        let path = VaultPath::new("beep.wav").unwrap();
        let bytes = wave(&[0, 16_384, -16_384]);
        std::fs::write(path.to_fs(dir.path()), &bytes).unwrap();
        let loaded = load(dir.path(), &path, |_| panic!("a sound is no picture"));
        assert_eq!(loaded.size, bytes.len() as u64);
        match loaded.content {
            Content::Wav(read) => assert!(read.is_ok(), "{read:?}"),
            _ => panic!("the file is not read as a wave"),
        }
    }

    #[test]
    fn aiff_and_au_tabs_decode_before_showing_controls() {
        let dir = tempfile::tempdir().unwrap();
        for (name, bytes) in
            [("tone.aiff", crate::wav_player::aiff_fixture()), ("tone.au", crate::wav_player::au_fixture())]
        {
            let path = VaultPath::new(name).unwrap();
            std::fs::write(path.to_fs(dir.path()), bytes).unwrap();
            let loaded = load(dir.path(), &path, |_| panic!("unexpected image decoder"));
            assert!(matches!(loaded.content, Content::Wav(Ok(_))), "{name}");
        }
    }

    #[test]
    fn a_flac_tab_decodes_its_file_before_showing_controls() {
        let dir = tempfile::tempdir().unwrap();
        let path = VaultPath::new("impulse.flac").unwrap();
        std::fs::write(path.to_fs(dir.path()), crate::wav_player::FLAC_IMPULSE).unwrap();
        let loaded = load(dir.path(), &path, |_| panic!("unexpected image decoder"));
        assert!(matches!(loaded.content, Content::Wav(Ok(_))));
    }

    #[test]
    fn a_wave_file_too_large_for_the_player_is_a_page_instead() {
        let dir = tempfile::tempdir().unwrap();
        let path = VaultPath::new("long.wav").unwrap();
        let file = std::fs::File::create(path.to_fs(dir.path())).unwrap();
        file.set_len(MAX_WAV_BYTES + 1).unwrap();
        let loaded = load(dir.path(), &path, |_| panic!("a sound is no picture"));
        match loaded.content {
            Content::Page(Some(fault)) => assert_eq!(fault, TOO_LARGE),
            _ => panic!("a file this large is not read"),
        }
    }

    #[test]
    fn the_endings_of_a_picture_are_known_in_any_case() {
        for name in [
            "a.avif", "a.AVIF", "a.png", "a.PNG", "a.jpg", "a.jpeg", "a.JPEG", "a.gif", "a.webp", "a.bmp", "a.BMP",
            "a.svg",
        ] {
            assert!(is_picture(&VaultPath::new(name).unwrap()), "{name}");
        }
        for name in ["a.pdf", "a.mp3", "png", ".png"] {
            assert!(!is_picture(&VaultPath::new(name).unwrap()), "{name}");
        }
    }
}
