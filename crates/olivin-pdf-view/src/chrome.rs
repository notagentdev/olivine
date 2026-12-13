//! Toolbar, sidebar and find bar (`docs/contracts.md`, "Stage 16", `chrome.rs`).

use gpui::{AnyElement, Context, IntoElement, KeyDownEvent, Window, div};

use crate::PdfView;

/// Sidebar mode, page field, menus. Declared by the orchestrator; the chrome worker fills it.
#[derive(Default)]
pub struct State {}

/// The toolbar. Declared; the chrome worker fills it.
pub fn toolbar(_view: &mut PdfView, _window: &mut Window, _cx: &mut Context<PdfView>) -> AnyElement {
    div().into_any_element()
}

/// The sidebar with thumbnails or outline, when shown. Declared; the chrome worker fills it.
pub fn sidebar(_view: &mut PdfView, _window: &mut Window, _cx: &mut Context<PdfView>) -> Option<AnyElement> {
    None
}

/// The find bar, when open. Declared; the chrome worker fills it.
pub fn find_bar(_view: &mut PdfView, _window: &mut Window, _cx: &mut Context<PdfView>) -> Option<AnyElement> {
    None
}

/// Keys of the chrome: `secondary-f` opens the find bar, Escape closes it, Enter and `shift-enter` step through
/// matches. Wired on the root of the view; handles only these keys and stops propagation for them.
pub fn key_down(_view: &mut PdfView, _event: &KeyDownEvent, _window: &mut Window, _cx: &mut Context<PdfView>) {}
