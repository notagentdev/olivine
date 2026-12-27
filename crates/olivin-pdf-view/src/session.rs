//! Opening, rendering and caching on background threads (`docs/contracts.md`, "Stage 16", `session.rs`).

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use gpui::{App, AppContext, Context, RenderImage, Subscription};
use image::{Frame, RgbaImage};
use olivin_core::Vec2;
use olivin_pdf::engine::{Document, OpenError, PageSpace, Rgba};
use olivin_pdf::layout::{Layout, Spread, Zoom};
use olivin_pdf::model::{Annotation, LabelRange, OutlineItem, PageInfo, PageLink};
use olivin_pdf::text::PageText;
use olivin_ui::{Appearance, theme};

use crate::{PdfView, surface};

const CACHE_SIZE: usize = 24;
// The limits of `Document::render` (`olivin-pdf`, `engine.rs`, `render`); keep them in step.
const MAX_PIXELS: f32 = 64_000_000.;
const MAX_SIDE: f32 = 65_535.;

/// The scale to rasterize a page at: the layout scale, or the largest one the engine allows.
/// The image is stretched to the page's place. 1 % margin: the engine truncates and uses its own floats.
fn raster_scale(page: Option<&PageInfo>, scale: f32) -> f32 {
    let Some(page) = page else { return scale };
    scale
        .min(0.99 * (MAX_PIXELS / (page.width * page.height)).sqrt())
        .min(0.99 * MAX_SIDE / page.width.max(page.height))
}

struct PageData {
    space: PageSpace,
    text: PageText,
    links: Vec<PageLink>,
    annotations: Vec<Annotation>,
}

#[derive(Default)]
struct Contents {
    pages: Vec<PageInfo>,
    data: Vec<PageData>,
    outline: Vec<OutlineItem>,
}

impl Contents {
    fn read(doc: &Document) -> Result<Self, OpenError> {
        let mut contents = Self { outline: doc.outline(), ..Self::default() };
        for page in 0..doc.page_count() {
            contents.pages.push(doc.page(page).ok_or_else(|| OpenError::Damaged("Missing page".into()))?);
            contents.data.push(PageData {
                space: doc.page_space(page).ok_or_else(|| OpenError::Damaged("Missing page".into()))?,
                text: PageText::new(doc.glyphs(page)),
                links: doc.links(page),
                annotations: doc.annotations(page),
            });
        }
        Ok(contents)
    }
}

/// Only one raster is in flight: the worker borrows the document by taking ownership until it returns.
#[derive(Default)]
pub struct Session {
    generation: u64,
    encrypted: Option<Vec<u8>>,
    /// The password that opened the document: a change of the file needs it, and so does opening it again.
    password: Option<String>,
    /// The bytes this view shows, as they were when the document opened.
    source: Vec<u8>,
    document: Option<Document>,
    contents: Contents,
    viewport: Vec2,
    spread: Spread,
    zoom: Zoom,
    scale: f32,
    dark: bool,
    visible: Vec<usize>,
    images: VecDeque<(usize, Arc<RenderImage>)>,
    thumbnails: HashMap<usize, Arc<RenderImage>>,
    requested: BTreeSet<usize>,
    /// Rasters that could not be made, `(thumbnail, page)`: not tried again until the scale or theme changes.
    failed: BTreeSet<(bool, usize)>,
    _release: Option<Subscription>,
}

impl Session {
    /// The pages of the open document; empty while it opens or after an error.
    pub fn pages(&self) -> &[PageInfo] {
        &self.contents.pages
    }

    /// The rendered image of a page at the current layout scale, once ready.
    pub fn image(&self, page: usize) -> Option<Arc<RenderImage>> {
        self.images.iter().find(|(index, _)| *index == page).map(|(_, image)| image.clone())
    }

    /// The thumbnail of a page; starts rendering it when missing.
    pub fn thumbnail(&mut self, page: usize, cx: &mut Context<PdfView>) -> Option<Arc<RenderImage>> {
        self.pages().get(page)?;
        if let Some(image) = self.thumbnails.get(&page) {
            return Some(image.clone());
        }
        if self.failed.contains(&(true, page)) {
            return None;
        }
        self.requested.insert(page);
        self.render_next(cx);
        None
    }

    pub(crate) fn page_space(&self, page: usize) -> Option<PageSpace> {
        self.contents.data.get(page).map(|data| data.space)
    }

    pub fn text(&self, page: usize) -> Option<&PageText> {
        self.contents.data.get(page).map(|data| &data.text)
    }

    pub fn texts(&self) -> impl Iterator<Item = &PageText> {
        self.contents.data.iter().map(|data| &data.text)
    }

    pub fn links(&self, page: usize) -> &[PageLink] {
        self.contents.data.get(page).map_or(&[], |data| &data.links)
    }

    pub fn annotations(&self, page: usize) -> &[Annotation] {
        self.contents.data.get(page).map_or(&[], |data| &data.annotations)
    }

    pub fn outline(&self) -> &[OutlineItem] {
        &self.contents.outline
    }

    /// The page labels the file has, as ranges (W6).
    pub(crate) fn label_ranges(&self) -> Vec<LabelRange> {
        self.document.as_ref().map(|document| document.label_ranges()).unwrap_or_default()
    }

    /// The bytes the open document was made from; empty while it opens or after an error.
    pub fn source(&self) -> &[u8] {
        &self.source
    }

    pub fn password(&self) -> Option<&str> {
        self.password.as_deref()
    }

    pub fn needs_password(&self) -> bool {
        self.encrypted.is_some()
    }

    fn clear_images(&mut self, thumbnails: bool, cx: &mut App) {
        let images = std::mem::take(&mut self.images);
        self.failed.retain(|&(thumbnail, _)| thumbnail && !thumbnails);
        let thumbs = thumbnails.then(|| std::mem::take(&mut self.thumbnails));
        // During render the current window isn't in App's window list yet.
        cx.defer(move |cx| {
            for (_, image) in images.into_iter().chain(thumbs.into_iter().flatten()) {
                cx.drop_image(image, None);
            }
        });
    }

    fn render_next(&mut self, cx: &mut Context<PdfView>) {
        if self.document.is_none() {
            return;
        }
        let missing = self
            .visible
            .iter()
            .copied()
            .find(|&page| self.image(page).is_none() && !self.failed.contains(&(false, page)));
        let Some(page) = missing.or_else(|| self.requested.first().copied()) else { return };
        let Some(document) = self.document.take() else { return };
        let thumbnail = missing.is_none();
        let (generation, scale, dark) = (self.generation, self.scale, self.dark);
        let raster = raster_scale(self.contents.pages.get(page), scale);
        let job = cx.background_spawn(async move {
            let result = catch_unwind(AssertUnwindSafe(|| {
                let pixels = if thumbnail { document.thumbnail(page, 160) } else { document.render(page, raster) }?;
                render_image(pixels, dark)
            }))
            .unwrap_or_else(|_| Err("Could not render PDF page".into()));
            (document, result)
        });
        cx.spawn(async move |this, cx| {
            let (document, result) = job.await;
            this.update(cx, |view, cx| {
                let session = &mut view.session;
                if session.generation != generation {
                    return;
                }
                session.document = Some(document);
                if dark == session.dark && (thumbnail || (scale == session.scale && session.visible.contains(&page))) {
                    match result {
                        Ok(image) if thumbnail => {
                            session.requested.remove(&page);
                            session.thumbnails.insert(page, image);
                        }
                        Ok(image) => {
                            session.images.push_back((page, image));
                            // The oldest page out of view goes; what is in view stays, however many pages it is.
                            let hidden = |(page, _): &(usize, _)| !session.visible.contains(page);
                            if session.images.len() > CACHE_SIZE
                                && let Some(at) = session.images.iter().position(hidden)
                                && let Some((_, old)) = session.images.remove(at)
                            {
                                cx.drop_image(old, None);
                            }
                        }
                        // Only this page or thumbnail stays empty; the document and the other pages are fine.
                        Err(_) => {
                            if thumbnail {
                                session.requested.remove(&page);
                            }
                            session.failed.insert((thumbnail, page));
                        }
                    }
                    cx.notify();
                }
                session.render_next(cx);
            })
            .ok();
        })
        .detach();
    }
}

fn render_image(mut rgba: Rgba, dark: bool) -> Result<Arc<RenderImage>, String> {
    for pixel in rgba.pixels.chunks_exact_mut(4) {
        if let [r, g, b, _] = pixel {
            if dark {
                // Reflect HSL lightness without changing hue, saturation or alpha.
                let offset = 255 - i16::from((*r).min(*g).min(*b)) - i16::from((*r).max(*g).max(*b));
                *r = (i16::from(*r) + offset) as u8;
                *g = (i16::from(*g) + offset) as u8;
                *b = (i16::from(*b) + offset) as u8;
            }
            std::mem::swap(r, b); // gpui stores BGRA.
        }
    }
    let buffer = RgbaImage::from_raw(rgba.width, rgba.height, rgba.pixels).ok_or("Invalid PDF image")?;
    Ok(Arc::new(RenderImage::new([Frame::new(buffer)])))
}

/// Starts opening the document; sets `view.layout` or `view.error` when done.
pub fn open(view: &mut PdfView, bytes: Vec<u8>, password: Option<String>, cx: &mut Context<PdfView>) {
    start(view, bytes, password, cx);
}

fn start(view: &mut PdfView, bytes: Vec<u8>, password: Option<String>, cx: &mut Context<PdfView>) {
    let generation = view.session.generation.wrapping_add(1);
    view.session.clear_images(true, cx);
    view.session = Session {
        generation,
        viewport: view.session.viewport,
        _release: Some(cx.on_release(|view, cx| view.session.clear_images(true, cx))),
        ..Session::default()
    };
    view.layout = None;
    view.error = None;
    let job = cx.background_spawn(async move {
        let result = catch_unwind(|| {
            // The original is kept for a password retry.
            let document = Document::open(bytes.clone(), password.as_deref())?;
            let contents = Contents::read(&document)?;
            Ok((document, contents, password))
        })
        .unwrap_or_else(|_| Err(OpenError::Damaged("Could not read document".into())));
        (result, bytes)
    });
    cx.spawn(async move |this, cx| {
        let (result, bytes) = job.await;
        this.update(cx, |view, cx| {
            if view.session.generation != generation {
                return;
            }
            match result {
                Ok((document, contents, password)) => {
                    view.session.password = password;
                    view.session.source = bytes;
                    view.session.document = Some(document);
                    view.session.contents = contents;
                    refresh(view, view.session.viewport, cx);
                    surface::show_pending(view, cx);
                }
                Err(OpenError::Encrypted) => {
                    view.session.encrypted = Some(bytes);
                    view.error = Some("Enter the password to open this PDF".into());
                }
                Err(OpenError::Damaged(reason)) => view.error = Some(format!("Could not open PDF: {reason}")),
            }
            cx.notify();
        })
        .ok();
    })
    .detach();
}

/// Called by the surface in every frame with its size, also before the document is open.
pub fn refresh(view: &mut PdfView, viewport: Vec2, cx: &mut Context<PdfView>) {
    let session = &mut view.session;
    let resized = session.viewport != viewport;
    session.viewport = viewport;
    if session.pages().is_empty() || view.error.is_some() {
        return;
    }
    if resized || session.spread != view.spread || session.zoom != view.zoom || view.layout.is_none() {
        session.spread = view.spread;
        session.zoom = view.zoom;
        view.layout = Some(Layout::new(session.pages(), viewport, view.spread, view.zoom));
    }
    let Some(layout) = &view.layout else { return };
    view.scroll = layout.clamp_scroll(view.scroll);
    let dark = view.options.adapt_to_theme && theme(cx).appearance == Appearance::Dark;
    if session.scale != layout.scale || session.dark != dark {
        session.clear_images(session.dark != dark, cx);
        session.scale = layout.scale;
        session.dark = dark;
    }
    session.visible.clear();
    session.visible.extend(layout.visible_pages(view.scroll));
    session.render_next(cx);
}

/// Opens an encrypted document with a password.
pub fn unlock(view: &mut PdfView, password: String, cx: &mut Context<PdfView>) {
    if let Some(bytes) = view.session.encrypted.take() {
        start(view, bytes, Some(password), cx);
        cx.notify();
    }
}

#[cfg(test)]
#[path = "session_tests.rs"]
mod session_tests;
