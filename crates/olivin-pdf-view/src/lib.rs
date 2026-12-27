//! The PDF reader view (`docs/contracts.md`, "Stage 16: PDF viewer", "olivin-pdf-view"): the same view in a tab, an
//! embed and a page preview. Declared by the orchestrator; three packages fill `session.rs`, `surface.rs` and
//! `chrome.rs`. A field a package needs is added here by the orchestrator only.

pub mod chrome;
pub mod edit;
pub mod session;
pub mod surface;

use gpui::{Context, EventEmitter, FocusHandle, Focusable, IntoElement, Render, Window, div, prelude::*};
use olivin_core::Vec2;
use olivin_pdf::layout::{History, Layout, Position, Spread, Zoom};
use olivin_pdf::links::Fragment;
use olivin_pdf::model::PdfRect;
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
    /// A change of the file itself (W1–W6); the host writes it and shows the new bytes.
    Change(olivin_pdf_edit::Change),
    /// "Paste link here": the host reads the copied link, finds what it names in the vault and writes it.
    PasteLink { at: LinkPlace, text: String },
    /// A row that needs the bytes of another file of the vault, read by the host (W3).
    PickFile(FileRequest),
}

/// Where a pasted link goes.
#[derive(Clone, Debug, PartialEq)]
pub enum LinkPlace {
    /// New links over these places, by page.
    New(Vec<(usize, Vec<PdfRect>)>),
    /// The new target of this link.
    Existing(u32),
}

/// The file another PDF is taken from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FileRequest {
    /// The pages of the file, before the page `at` of this one.
    InsertPages { at: usize },
    /// The pages of the file, at the end of this one.
    Append,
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
    /// The settings' "Change PDF files": the reader shows the rows that change the file (W1–W6).
    pub can_change: bool,
}

pub struct PdfView {
    /// The file name without extension, for links and aliases.
    pub file: String,
    pub options: Options,
    pub session: session::Session,
    pub surface: surface::State,
    pub chrome: chrome::State,
    pub edit: edit::State,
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
        Self::with_password(file, bytes, None, options, cx)
    }

    /// Opens a file that is encrypted with the password the user typed for it before.
    pub fn with_password(
        file: String,
        bytes: Vec<u8>,
        password: Option<String>,
        options: Options,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut view = Self {
            file,
            options,
            session: session::Session::default(),
            surface: surface::State::default(),
            chrome: chrome::State::default(),
            edit: edit::State::default(),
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
        session::open(&mut view, bytes, password, cx);
        view
    }

    /// Shows a fragment (`#page=3&selection=…`): now when the document is open, else once it is.
    pub fn open_fragment(&mut self, fragment: Fragment, cx: &mut Context<Self>) {
        self.pending = Some(fragment);
        surface::show_pending(self, cx);
    }

    /// The bytes the reader shows: the file as it was when this view opened it. A change of the file is applied to
    /// these, never to whatever is on disk now (`pdf_edit.rs` of the app).
    pub fn source(&self) -> &[u8] {
        self.session.source()
    }

    /// The password that opened the file, while it is open.
    pub fn password(&self) -> Option<&str> {
        self.session.password()
    }

    /// The position on screen, even during the delay before the next PositionChanged event.
    pub fn current_position(&self) -> Option<Position> {
        let page = surface::current_page(self)?;
        Some(Position { page, zoom: self.zoom, scroll: self.scroll })
    }

    /// Takes from the reader this one replaces what a reload must not lose: the sidebar and the way back.
    pub fn take_over(&mut self, old: &mut PdfView) {
        self.chrome.take_over(&old.chrome);
        self.history = std::mem::take(&mut old.history);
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
        let overlay = edit::overlay(self, cx);
        div()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(chrome::key_down))
            .on_key_down(cx.listener(surface::key_down))
            .on_mouse_up(gpui::MouseButton::Left, cx.listener(|view, _, _, _| edit::release(view)))
            .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(|view, _, _, _| edit::release(view)))
            .group("pdf-reader")
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(toolbar)
            .children(find)
            .child(div().flex_1().min_h_0().flex().flex_row().children(sidebar).child(surface))
            .children(overlay)
    }
}
