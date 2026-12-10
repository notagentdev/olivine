//! The about dialog: the app icon, the name, the version and a copy of it.
//! Contract: `docs/contracts.md`, "olivin (the app): the about dialog".

use gpui::{
    ClipboardItem, Context, EventEmitter, FocusHandle, FontWeight, IntoElement, MouseButton, Render, Stateful, Window,
    deferred, div, prelude::*, px,
};
use olivin_ui::{FONT_TEXT, FONT_UI_SMALL, RADIUS_L, RADIUS_S, Theme, theme};

use crate::named;
use crate::picker::app_icon;
use crate::switcher::DismissSwitcher;

use super::Workspace;

/// The width of the panel, as `docs/design.md` says.
const WIDTH: f32 = 360.;
/// The one line of text under the version.
const TAGLINE: &str = "A local-first knowledge base. Your notes stay plain Markdown files.";

/// "Version 0.1.0", the version of the package.
fn version_line() -> String {
    format!("Version {}", env!("CARGO_PKG_VERSION"))
}

/// What "Copy version" puts on the clipboard: the name, the version, the system
/// and its architecture, which is what a bug report needs.
fn copy_text() -> String {
    format!("Olivine {} ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH)
}

pub(super) enum AboutEvent {
    Dismiss,
}

/// The about dialog, over the whole window.
pub(super) struct AboutDialog {
    focus: FocusHandle,
}

impl EventEmitter<AboutEvent> for AboutDialog {}

/// A button of the dialog: the look of the ones the dialog that deletes a file
/// asks its question with, `surface_hover` under the pointer.
fn button(id: &str, label: &'static str, colors: &Theme) -> Stateful<gpui::Div> {
    let hover = colors.surface_hover;
    named(div(), id)
        .h(px(32.))
        .px(px(8.))
        .flex()
        .items_center()
        .rounded(RADIUS_S)
        .cursor_pointer()
        .hover(move |style| style.bg(hover))
        .child(label)
}

impl AboutDialog {
    pub(super) fn new(cx: &mut Context<Self>) -> Self {
        Self { focus: cx.focus_handle() }
    }

    /// Where the keys go while the dialog is open.
    pub(super) fn focus_handle(&self) -> &FocusHandle {
        &self.focus
    }
}

impl Workspace {
    /// Puts the about dialog on screen, over whatever was open.
    pub(super) fn open_about(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.settings_view = None;
        self.dismiss_modal(window, cx);
        let dialog = cx.new(AboutDialog::new);
        cx.subscribe_in(&dialog, window, |this, _, event: &AboutEvent, window, cx| match event {
            AboutEvent::Dismiss => this.dismiss_modal(window, cx),
        })
        .detach();
        window.focus(dialog.read(cx).focus_handle());
        self.about = Some(dialog);
        cx.notify();
    }
}

impl Render for AboutDialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx).clone();
        let panel = named(
            div()
                .flex()
                .flex_col()
                .items_center()
                .occlude()
                .w(px(WIDTH))
                .p(px(24.))
                .bg(colors.surface)
                .border_1()
                .border_color(colors.border)
                .rounded(RADIUS_L)
                .text_color(colors.text)
                .text_size(FONT_UI_SMALL),
            "about",
        )
        .track_focus(&self.focus)
        .key_context(crate::switcher::CONTEXT)
        .child(app_icon())
        .child(named(
            div().mt(px(16.)).text_size(FONT_TEXT).font_weight(FontWeight::BOLD).child("Olivine"),
            "about-name",
        ))
        .child(named(div().mt(px(4.)).text_color(colors.text_muted).child(version_line()), "about-version"))
        .child(named(
            div().mt(px(12.)).w_full().text_center().text_color(colors.text_muted).child(TAGLINE),
            "about-tagline",
        ))
        .child(
            div()
                .mt(px(20.))
                .flex()
                .gap_2()
                .child(button("about-copy", "Copy version", &colors).on_click(cx.listener(|_, _, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(copy_text()));
                })))
                .child(
                    button("about-close", "Close", &colors)
                        .on_click(cx.listener(|_, _, _, cx| cx.emit(AboutEvent::Dismiss))),
                ),
        )
        .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(AboutEvent::Dismiss)));

        deferred(
            named(div(), "about-layer")
                .absolute()
                .inset_0()
                .child(
                    named(div(), "about-scrim")
                        .absolute()
                        .inset_0()
                        .bg(colors.scrim)
                        .occlude()
                        .on_mouse_down(MouseButton::Left, cx.listener(|_, _, _, cx| cx.emit(AboutEvent::Dismiss))),
                )
                .child(div().absolute().inset_0().flex().items_center().justify_center().child(panel)),
        )
    }
}

#[cfg(test)]
impl AboutDialog {
    /// The lines the panel shows, under the icon.
    pub(crate) fn texts_for_test(&self) -> [String; 2] {
        ["Olivine".to_owned(), version_line()]
    }
}

#[cfg(test)]
#[path = "about_tests.rs"]
mod about_tests;
