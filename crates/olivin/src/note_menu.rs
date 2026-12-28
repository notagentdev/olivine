//! The active note's menu and the menu styling shared with the file tree.

use gpui::{
    AnyElement, BoxShadow, Context, Div, FocusHandle, Hsla, ScrollHandle, SharedString, Stateful, Subscription, Window,
    deferred, div, point, prelude::*, px, relative,
};
use olivin_ui::{IconName, RADIUS_M, RADIUS_S, Theme, theme, tooltip};

use super::{FLOAT_GAP, HEADER_HEIGHT, RECENT_COMMANDS, Workspace};
use crate::{chrome_icon_button, commands, named};

pub(crate) const MENU_WIDTH: f32 = 170.;
pub(crate) const MENU_ITEM_HEIGHT: f32 = 28.;
pub(crate) const MENU_PADDING: f32 = 6.;

pub(crate) fn menu_surface(theme: &Theme) -> Div {
    div()
        .w(px(MENU_WIDTH))
        .p(px(MENU_PADDING))
        .flex()
        .flex_col()
        .occlude()
        .bg(theme.surface)
        .border_1()
        .border_color(theme.border)
        .rounded(RADIUS_M)
        .shadow(vec![BoxShadow {
            color: theme.shadow,
            offset: point(px(0.), px(4.)),
            blur_radius: px(12.),
            spread_radius: px(0.),
        }])
}

pub(crate) fn menu_item(id: String, label: impl Into<SharedString>, text: Hsla, theme: &Theme) -> Stateful<Div> {
    let hover = theme.surface_hover;
    named(
        div()
            .flex_none()
            .h(px(MENU_ITEM_HEIGHT))
            .px(px(MENU_PADDING))
            .flex()
            .items_center()
            .rounded(RADIUS_S)
            .cursor_pointer(),
        id,
    )
    .text_color(text)
    .hover(move |style| style.bg(hover))
    .child(label.into())
}

/// The rows of the menu, part by part: a line runs between two parts.
const PARTS: [&[(&str, &str)]; 5] = [
    &[("workspace:split-right", "Split right"), ("workspace:split-down", "Split down")],
    &[
        ("file:rename", "Rename file"),
        ("file:move", "Move file to…"),
        ("file:duplicate", "Make a copy"),
        ("bookmarks:bookmark-current-view", "Bookmark"),
        ("composer:merge", "Merge entire file with…"),
    ],
    &[
        ("editor:copy-block-link", "Copy link to block"),
        ("editor:copy-block-embed", "Copy embed of block"),
        ("editor:insert-template", "Insert template"),
        ("editor:open-search", "Find in note"),
    ],
    &[
        ("file:export-pdf", "Export to PDF"),
        ("file:copy-path", "Copy path"),
        ("file:copy-full-path", "Copy full path"),
        ("file:open-default-app", "Open in default app"),
        ("file:show-in-system", "Show in system explorer"),
        ("file:reveal-in-navigation", "Reveal file in navigation"),
    ],
    &[("file:delete", "Delete file")],
];

pub(super) struct NoteMenu {
    focus: FocusHandle,
    scroll: ScrollHandle,
    /// How tall the rows may be before they scroll: the window less the headers.
    height: f32,
    _blur: Subscription,
}

impl Workspace {
    pub(super) fn note_menu_button(&self, focused: bool, cx: &mut Context<Self>) -> Div {
        let theme = theme(cx).clone();
        let button = chrome_icon_button("note-menu", IconName::Ellipsis, &theme, theme.text_muted, theme.text)
            .tooltip(tooltip("More options"))
            .on_click(cx.listener(|this, _, window, cx| this.open_note_menu(window, cx)));
        div().relative().flex_none().child(button).when_some(
            self.note_menu.as_ref().filter(|_| focused),
            |this, menu| {
                let mut rows: Vec<AnyElement> = Vec::new();
                for (part, items) in PARTS.iter().enumerate() {
                    if part > 0 {
                        rows.push(
                            named(div().h(px(1.)).my(px(4.)).bg(theme.border), format!("note-menu-line-{part}"))
                                .into_any_element(),
                        );
                    }
                    for (id, label) in items.iter().copied() {
                        rows.push(
                            menu_item(format!("note-menu-{id}"), label, theme.text, &theme)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.note_menu = None;
                                    this.run_command(id, window, cx);
                                    cx.notify();
                                }))
                                .into_any_element(),
                        );
                    }
                }
                this.child(deferred(
                    named(menu_surface(&theme).absolute().top(relative(1.)).right_0(), "note-menu-popup")
                        .track_focus(&menu.focus)
                        .on_key_down(cx.listener(|this, event: &gpui::KeyDownEvent, window, cx| {
                            if event.keystroke.key == "escape" {
                                cx.stop_propagation();
                                this.dismiss_note_menu(window, cx);
                            }
                        }))
                        .on_mouse_down_out(cx.listener(|this, _, window, cx| this.dismiss_note_menu(window, cx)))
                        .child(
                            named(div().flex().flex_col(), "note-menu-list")
                                .max_h(px(menu.height))
                                .overflow_y_scroll()
                                .track_scroll(&menu.scroll)
                                .children(rows),
                        )
                        .child(olivin_ui::scrollbar("note-menu-bar", gpui::Axis::Vertical, &menu.scroll)),
                ))
            },
        )
    }

    fn open_note_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // A menu taller than the window scrolls: it opens below the headers.
        let viewport = f32::from(window.viewport_size().height);
        let height = (viewport - HEADER_HEIGHT - 2. * FLOAT_GAP - 2. * MENU_PADDING).max(0.);
        let focus = cx.focus_handle();
        let blur = cx.on_blur(&focus, window, |this, _, cx| {
            this.note_menu = None;
            cx.notify();
        });
        window.focus(&focus);
        self.note_menu = Some(NoteMenu { focus, scroll: ScrollHandle::new(), height, _blur: blur });
        cx.notify();
    }

    fn dismiss_note_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(menu) = self.note_menu.take() {
            if menu.focus.is_focused(window) {
                self.focus_active(window, cx);
            }
            cx.notify();
        }
    }

    #[cfg(test)]
    pub(crate) fn note_menu_open_for_test(&self) -> bool {
        self.note_menu.is_some()
    }

    pub(crate) fn run_command(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(command) = commands::find(id) else { return };
        if commands::is_note_command(id) && !self.note_shown() {
            return;
        }
        self.focus_active(window, cx);
        self.palette_recent.retain(|recent| *recent != command.id);
        self.palette_recent.insert(0, command.id);
        self.palette_recent.truncate(RECENT_COMMANDS);
        window.dispatch_action((command.action)(), cx);
    }
}
