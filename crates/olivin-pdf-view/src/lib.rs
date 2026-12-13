//! The PDF reader view (`docs/contracts.md`, "Stage 16: PDF viewer", "olivin-pdf-view"): the same view in a tab, an
//! embed and a page preview. Declared by the orchestrator; three packages fill `session.rs`, `surface.rs` and
//! `chrome.rs`. A field a package needs is added here by the orchestrator only.

pub mod chrome;
pub mod session;
pub mod surface;

use gpui::{Context, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Window, div, prelude::*};
use olivin_core::Vec2;
use olivin_pdf::layout::{History, Layout, Position, Spread, Zoom};
use olivin_pdf::links::Fragment;
use olivin_pdf::text::Find;

/// What the reader asks of its host.
#[derive(Clone, Debug, PartialEq)]
pub enum PdfEvent {
    /// A link inside the document to another file of the vault, or a link the host resolves.
    OpenLink { target: String, new_tab: bool },
    /// An `http`, `https` or `mailto` link of the document; the host applies its external-link rule.
    OpenExternal(String),
    /// Text for the clipboard (copy, copy as quote, copy link).
    Copy(String),
    /// The page, zoom or scroll changed: the host keeps it for the tab and restores it with `set_position`.
    PositionChanged(Position),
    /// "Open in default app" after an error.
    OpenInDefaultApp,
}

/// A passage drawn over a page, from a link of a note (A2–A10).
#[derive(Clone, Debug, PartialEq)]
pub struct Highlight {
    pub fragment: Fragment,
    /// RGB 0..=1, from `color=` or the default colour.
    pub color: [f32; 3],
    /// The note that links here, shown on hover and opened by a double click.
    pub source: String,
}

/// The options the host passes from its settings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Options {
    pub use_wikilinks: bool,
    /// Darken pages in the dark theme (V11).
    pub adapt_to_theme: bool,
    /// Highlight every match of the find bar (Q4).
    pub highlight_all: bool,
    /// The colour names of the palette (A4, C1), name and `#RRGGBB`.
    pub palette: Vec<(String, String)>,
    /// An embed: no sidebar, height from `#height`, single page (L9–L12, B4–B9).
    pub embedded: bool,
}

pub struct PdfView {
    /// The file name without extension, for links and aliases.
    pub file: String,
    pub options: Options,
    pub session: session::Session,
    pub surface: surface::State,
    pub chrome: chrome::State,
    pub layout: Option<Layout>,
    pub spread: Spread,
    pub zoom: Zoom,
    pub scroll: Vec2,
    pub history: History,
    pub find: Find,
    pub highlights: Vec<Highlight>,
    /// The fragment to show once the document is open (`#page`, `#selection` …).
    pub pending: Option<Fragment>,
    pub error: Option<String>,
    focus: FocusHandle,
}

impl PdfView {
    /// Starts opening `bytes` on a background thread (`session.rs`).
    pub fn new(file: String, bytes: Vec<u8>, options: Options, cx: &mut Context<Self>) -> Self {
        let mut view = Self {
            file,
            options,
            session: session::Session::default(),
            surface: surface::State::default(),
            chrome: chrome::State::default(),
            layout: None,
            spread: Spread::default(),
            zoom: Zoom::default(),
            scroll: Vec2::default(),
            history: History::default(),
            find: Find::default(),
            highlights: Vec::new(),
            pending: None,
            error: None,
            focus: cx.focus_handle(),
        };
        session::open(&mut view, bytes, cx);
        view
    }

    /// Shows a fragment (`#page=3&selection=…`): now when the document is open, else once it is.
    pub fn open_fragment(&mut self, fragment: Fragment, cx: &mut Context<Self>) {
        self.pending = Some(fragment);
        surface::show_pending(self, cx);
    }

    pub fn set_highlights(&mut self, highlights: Vec<Highlight>, cx: &mut Context<Self>) {
        self.surface.index_highlights(&highlights);
        self.highlights = highlights;
        cx.notify();
    }

    pub fn set_options(&mut self, options: Options, cx: &mut Context<Self>) {
        self.options = options;
        cx.notify();
    }

    pub fn set_position(&mut self, position: Position, cx: &mut Context<Self>) {
        surface::set_position(self, position, cx);
    }
}

impl EventEmitter<PdfEvent> for PdfView {}

impl Focusable for PdfView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for PdfView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let toolbar = chrome::toolbar(self, window, cx);
        let sidebar = chrome::sidebar(self, window, cx);
        let find = chrome::find_bar(self, window, cx);
        let surface = surface::render(self, window, cx);
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(chrome::key_down))
            .on_key_down(cx.listener(surface::key_down))
            .group("pdf-reader")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .children(find)
            .child(div().flex_1().min_h_0().flex().flex_row().children(sidebar).child(surface))
    }
}
