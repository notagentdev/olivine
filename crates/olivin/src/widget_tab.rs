//! The tab of a widget: its bar and its frame.
//! Contract: `docs/contracts.md`, "Stage 22", "olivin (the app): the tab". Look: `docs/design.md`, "Widgets".

use gpui::{
    AnyElement, Context, Div, Entity, EntityId, Hsla, MouseButton, SharedString, Stateful, Window, canvas, div,
    prelude::*, px,
};
use olivin_core::VaultPath;
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_M, Theme, icon, theme};
use olivin_web_view::WidgetFrame;

use super::Workspace;
use super::note_menu::{menu_item, menu_surface};
use super::widget_background::question_view;
use super::widget_net::QUESTION;
use super::widgets::Overlay;
use crate::{chrome_icon_button, named};

const BAR_HEIGHT: f32 = 36.;
/// Under this width the buttons of the bar have only their icons.
const NARROW: f32 = 420.;

pub(super) struct WidgetTab {
    pub(super) frame: Entity<WidgetFrame>,
}

/// A button of the bar: an icon and, while there is room, a label.
fn bar_button(id: &str, name: IconName, label: Option<String>, color: Hsla, theme: &Theme) -> Stateful<Div> {
    let hover = theme.surface_hover;
    named(
        div()
            .flex()
            .items_center()
            .gap(px(4.))
            .h(px(24.))
            .px(px(6.))
            .rounded(olivin_ui::RADIUS_S)
            .cursor_pointer()
            .text_color(color)
            .hover(move |style| style.bg(hover)),
        id,
    )
    .child(icon(name).text_color(color))
    .children(label)
}

fn text_button(id: &str, label: &'static str, theme: &Theme) -> Stateful<Div> {
    named(div().px(px(6.)).cursor_pointer().text_color(theme.accent_text), id).child(label)
}

impl Workspace {
    pub(super) fn build_widget(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>) -> WidgetTab {
        WidgetTab { frame: self.widget_frame(path, olivin_widgets::DEFAULT_STATE, window, cx) }
    }

    pub(super) fn widget_document(&self, tab: &WidgetTab, cx: &mut Context<Self>) -> AnyElement {
        let id = tab.frame.entity_id();
        let Some((path, doc)) = self.widgets.doc_of(id) else {
            return div().size_full().child(tab.frame.clone()).into_any_element();
        };
        let theme = theme(cx).clone();
        let path = path.clone();
        let state = doc.state_of(id).unwrap_or(olivin_widgets::DEFAULT_STATE).to_owned();
        let count = doc.versions.len();
        let version = doc.version_of(id);
        let shown = version.unwrap_or(count.saturating_sub(1));
        let errors = doc.errors.clone();
        let narrow = self.widgets.widths.borrow().get(&id).is_some_and(|width| *width < NARROW);
        let ready = self.agents_ready();
        let frame = tab.frame.clone();

        let step = |key: &str, name: IconName, to: Option<Option<usize>>, cx: &mut Context<Self>| {
            let color = if to.is_some() { theme.text_muted } else { theme.text_faint };
            let frame = frame.clone();
            chrome_icon_button(key, name, &theme, color, theme.text).on_click(cx.listener(move |this, _, _, cx| {
                if let Some(to) = to {
                    this.show_widget_version(&frame, to, cx);
                }
            }))
        };
        let mut left = div().flex().items_center().gap(px(4.));
        if count > 1 {
            let older = shown.checked_sub(1).map(Some);
            let newer = version.map(|version| Some(version + 1));
            left = left
                .child(step("widget-older", IconName::ChevronLeft, older, cx))
                .child(
                    div().text_color(theme.text_muted).text_size(FONT_UI_SMALL).child(format!("Version {}", shown + 1)),
                )
                .child(step("widget-newer", IconName::ChevronRight, newer, cx));
        }
        if version.is_some() {
            left = left
                .child(text_button("widget-restore", "Restore", &theme).on_click(cx.listener({
                    let frame = frame.clone();
                    move |this, _, _, cx| this.restore_widget_version(&frame, cx)
                })))
                .child(text_button("widget-newest", "Newest", &theme).on_click(cx.listener({
                    let frame = frame.clone();
                    move |this, _, _, cx| this.show_widget_version(&frame, None, cx)
                })));
        }

        let label = |text: String| (!narrow).then_some(text);
        let mut right = div().flex().items_center().gap(px(4.));
        if !errors.is_empty() {
            let text = if errors.len() == 1 { "1 error".to_owned() } else { format!("{} errors", errors.len()) };
            right = right.child(
                bar_button("widget-errors", IconName::Error, label(text), theme.error, &theme)
                    .on_click(cx.listener(move |this, _, _, cx| this.toggle_widget_overlay(id, Overlay::Errors, cx))),
            );
        }
        if ready {
            right = right.child(
                bar_button("widget-change", IconName::Robot, label("Change".to_owned()), theme.text_muted, &theme)
                    .on_click(cx.listener(|this, _, window, cx| this.ask_agent("Change this widget: ", window, cx))),
            );
        }
        right = right.child(
            chrome_icon_button("widget-menu", IconName::Ellipsis, &theme, theme.text_muted, theme.text).on_click(
                cx.listener(move |this, _, _, cx| this.toggle_widget_overlay(id, Overlay::Menu { clear: false }, cx)),
            ),
        );

        let (widths, workspace) = (self.widgets.widths.clone(), cx.weak_entity());
        let measure = canvas(
            move |bounds, _, cx| {
                let width = f32::from(bounds.size.width);
                if widths
                    .borrow_mut()
                    .insert(id, width)
                    .map_or(width < NARROW, |old| (old < NARROW) != (width < NARROW))
                {
                    // The labels follow the width in the next frame.
                    cx.defer(move |cx| {
                        let _ = workspace.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let bar = named(
            div()
                .relative()
                .flex()
                .flex_none()
                .items_center()
                .justify_between()
                .h(px(BAR_HEIGHT))
                .px(px(8.))
                .bg(theme.background)
                .border_b_1()
                .border_color(theme.border)
                .text_size(FONT_UI_SMALL),
            "widget-bar",
        )
        .child(measure)
        .child(left)
        .child(right);

        let overlay = self.widgets.open.filter(|(open, _)| *open == id).map(|(_, overlay)| overlay);
        let question = self.widget_question(&path, &state);
        let top = if question.is_some() { BAR_HEIGHT + QUESTION } else { BAR_HEIGHT };
        let question =
            question.map(|question| question_view("widget", question, cx.weak_entity(), &path, &state, &theme));
        let root = div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .child(bar)
            .children(question)
            .child(div().flex_1().min_h(px(0.)).child(tab.frame.clone()));
        let Some(overlay) = overlay else { return root.into_any_element() };
        let backdrop = named(div().absolute().top_0().left_0().size_full().occlude(), "widget-backdrop").on_mouse_down(
            MouseButton::Left,
            cx.listener(|this, _, _, cx| {
                this.widgets.open = None;
                cx.notify();
            }),
        );
        let panel = match overlay {
            Overlay::Errors => self.widget_error_list(errors, ready, &theme, cx),
            Overlay::Menu { clear } => self.widget_menu(&path, &state, id, clear, &theme, cx),
        };
        root.child(backdrop).child(panel.absolute().top(px(top + 4.)).right(px(8.))).into_any_element()
    }

    fn toggle_widget_overlay(&mut self, id: EntityId, overlay: Overlay, cx: &mut Context<Self>) {
        self.widgets.open = if self.widgets.open == Some((id, overlay)) { None } else { Some((id, overlay)) };
        cx.notify();
    }

    fn widget_error_list(&self, errors: Vec<String>, ready: bool, theme: &Theme, cx: &mut Context<Self>) -> Div {
        let rows = errors.into_iter().enumerate().map(|(index, error)| {
            div()
                .debug_selector(move || format!("widget-error-{index}"))
                .px(px(8.))
                .py(px(4.))
                .text_size(px(12.))
                .when_some(self.code_family(), |row, family| row.font_family(family))
                .child(error)
        });
        div()
            .w(px(360.))
            .flex()
            .flex_col()
            .occlude()
            .bg(theme.surface)
            .text_color(theme.text)
            .rounded(RADIUS_M)
            .border_1()
            .border_color(theme.border)
            .child(named(div().max_h(px(240.)).py(px(4.)), "widget-error-list").overflow_y_scroll().children(rows))
            .when(ready, |list| {
                list.child(div().h(px(1.)).bg(theme.border)).child(div().p(px(4.)).child(
                    menu_item("widget-fix".into(), "Ask the agent to fix it", theme.text, theme).on_click(cx.listener(
                        |this, _, window, cx| {
                            this.widgets.open = None;
                            this.ask_agent("Fix the errors of this widget.", window, cx);
                        },
                    )),
                ))
            })
    }

    fn widget_menu(
        &self,
        path: &VaultPath,
        state: &str,
        id: EntityId,
        clear: bool,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> Div {
        type Action = fn(&mut Workspace, &VaultPath, &mut Window, &mut Context<Workspace>);
        let clear_label = if clear { "Click again to clear saved data" } else { "Clear saved data" };
        let internet = if self.widgets.net.allowed(path) { "Block internet" } else { "Allow internet" };
        let runs = self.runs_in_background(path, state);
        let background = if runs { "Stop running in background" } else { "Run in background" };
        let rows: [(&str, &str, Action); 6] = [
            ("widget-menu-insert", "Insert into note", |this, path, window, cx| this.insert_widget(path, window, cx)),
            ("widget-menu-duplicate", "Duplicate", |this, path, window, cx| this.duplicate_widget(path, window, cx)),
            ("widget-menu-internet", internet, |this, path, _, cx| {
                let allowed = this.widgets.net.allowed(path);
                this.set_widget_internet(path, !allowed, cx);
            }),
            ("widget-menu-background", background, |_, _, _, _| {}),
            ("widget-menu-clear", clear_label, |_, _, _, _| {}),
            ("widget-menu-delete", "Delete", |this, path, window, cx| this.delete_path(path, window, cx)),
        ];
        menu_surface(theme).children(rows.map(|(key, label, action)| {
            let path = path.clone();
            let color = if key == "widget-menu-delete" { theme.error } else { theme.text };
            menu_item(key.into(), SharedString::from(label.to_owned()), color, theme).on_click(cx.listener(
                move |this, _, window, cx| {
                    if key == "widget-menu-clear" {
                        if !clear {
                            this.widgets.open = Some((id, Overlay::Menu { clear: true }));
                            return cx.notify();
                        }
                        this.clear_widget(&path, cx);
                    }
                    if key == "widget-menu-background"
                        && let Some((path, state, frame)) = this.widgets.frame_of(id)
                    {
                        this.set_widget_background(&path, &state, !runs, Some(frame), cx);
                    }
                    this.widgets.open = None;
                    action(this, &path, window, cx);
                    cx.notify();
                },
            ))
        }))
    }
}

#[cfg(test)]
#[path = "widget_tab_tests.rs"]
mod tests;
