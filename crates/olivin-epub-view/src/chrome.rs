use super::*;
use gpui::{Div, Stateful, canvas, div, px};
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, icon_button, theme, tooltip};

// The editor binds its own find and copy actions before key-down listeners run.
// Intercept only while one of this reader's two editor handles has focus.
pub(super) fn keys(body: &Entity<Editor>, query: &Entity<Editor>, cx: &mut Context<EpubView>) -> Subscription {
    let body = body.focus_handle(cx);
    let query = query.focus_handle(cx);
    let view = cx.weak_entity();
    cx.intercept_keystrokes(move |event, window, cx| {
        let reading = body.is_focused(window);
        if !reading && !query.is_focused(window) {
            return;
        }
        let key = &event.keystroke;
        let _ = view.update(cx, |v, cx| {
            match key.key.as_str() {
                "f" if key.modifiers.secondary() => v.find(true, window, cx),
                "c" if reading && key.modifiers.secondary() => v.copy(false, cx),
                "enter" if v.finding => v.step(key.modifiers.shift, cx),
                "escape" if v.finding => v.find(false, window, cx),
                other if reading && key.modifiers == gpui::Modifiers::none() => {
                    // Up, Down, Page Up and Page Down are already bound in Reading mode.
                    let page = v.page;
                    let top = v.body.read(cx).scroll_top();
                    let to = match other {
                        "left" => top - page,
                        "right" | "space" => top + page,
                        "home" => 0.,
                        "end" => f32::MAX,
                        _ => return,
                    };
                    v.body.update(cx, |editor, cx| editor.set_scroll_top(to, cx));
                }
                _ => return,
            }
            cx.stop_propagation();
        });
    })
}

fn bar(cx: &Context<EpubView>) -> Div {
    let t = theme(cx);
    div()
        .flex_none()
        .flex()
        .items_center()
        .gap(px(4.))
        .px(px(8.))
        .h(px(36.))
        .w_full()
        .bg(t.background)
        .border_b_1()
        .border_color(t.border)
        .text_size(FONT_UI_SMALL)
        .text_color(t.text_muted)
}

fn button(
    label: &'static str,
    name: IconName,
    cx: &Context<EpubView>,
    action: impl Fn(&mut EpubView, &mut Window, &mut Context<EpubView>) + 'static,
) -> Stateful<Div> {
    icon_button(label, name, cx)
        .debug_selector(|| label.into())
        .tooltip(tooltip(label))
        .cursor_pointer()
        .on_click(cx.listener(move |v, _, w, cx| action(v, w, cx)))
}

impl EpubView {
    fn find(&mut self, open: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.finding = open;
        self.search(cx);
        window.focus(&if open { self.query.focus_handle(cx) } else { self.focus_handle(cx) });
    }

    fn step(&mut self, back: bool, cx: &mut Context<Self>) {
        let delta = if back { self.hits.len().saturating_sub(1) } else { 1 };
        self.show_hit(self.current + delta, cx);
    }

    fn find_bar(&self, cx: &Context<Self>) -> Div {
        let t = theme(cx);
        let count = if self.hits.is_empty() { 0 } else { self.current + 1 };
        bar(cx)
            .child(
                div()
                    .w(px(240.))
                    .h(px(26.))
                    .px(px(8.))
                    .rounded(RADIUS_S)
                    .border_1()
                    .border_color(t.border)
                    .child(self.query.clone()),
            )
            .child(button("Previous", IconName::ArrowUp, cx, |v, _, cx| v.step(true, cx)))
            .child(button("Next", IconName::ArrowDown, cx, |v, _, cx| v.step(false, cx)))
            .child(format!("{count} of {}", self.hits.len()))
            .child(button("Close find", IconName::Close, cx, |v, w, cx| v.find(false, w, cx)))
    }

    fn toolbar(&self, cx: &Context<Self>) -> Div {
        let mut line = bar(cx).child(button("Contents", IconName::LayoutSidebarLeft, cx, |v, w, cx| {
            v.sidebar = !v.sidebar;
            w.focus(&v.focus_handle(cx));
            cx.notify();
        }));
        for (label, icon, scale) in
            [("Smaller", IconName::Dash, self.options.scale - 0.1), ("Larger", IconName::Add, self.options.scale + 0.1)]
        {
            line = line.child(button(label, icon, cx, move |v, _, cx| v.resize(scale, v.options.width, cx)));
        }
        let t = theme(cx);
        line = line.child(
            div()
                .id("Reset")
                .debug_selector(|| "Reset".into())
                .cursor_pointer()
                .tooltip(tooltip("Reset"))
                .child(format!("{:.0}%", self.options.scale * 100.))
                .on_click(cx.listener(|v, _, _, cx| v.resize(1., v.options.width, cx))),
        );
        for (label, width) in [("Narrow", LineWidth::Narrow), ("Normal", LineWidth::Normal), ("Wide", LineWidth::Wide)]
        {
            line = line.child(
                div()
                    .id(label)
                    .debug_selector(|| label.into())
                    .cursor_pointer()
                    .px(px(4.))
                    .rounded(RADIUS_S)
                    .hover(|s| s.bg(t.surface_hover))
                    .when(width == self.options.width, |d| d.text_color(t.accent_text))
                    .child(label)
                    .on_click(cx.listener(move |v, _, _, cx| v.resize(v.options.scale, width, cx))),
            );
        }
        line.child(button("Find", IconName::Search, cx, |v, w, cx| v.find(true, w, cx)))
            .child(button("Copy", IconName::Copy, cx, |v, _, cx| v.copy(false, cx)))
            .child(button("Copy link", IconName::Link, cx, |v, _, cx| v.copy(true, cx)))
    }

    fn resize(&mut self, scale: f32, width: LineWidth, cx: &mut Context<Self>) {
        self.options.width = width;
        self.body.update(cx, |body, cx| {
            let top = body.top_offset();
            body.set_scale(scale, cx);
            self.options.scale = body.scale();
            body.scroll_to_offset(top, cx);
        });
        cx.notify();
    }

    fn sidebar(&self, cx: &Context<Self>) -> Div {
        let t = theme(cx);
        let list = div()
            .id("contents")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.contents)
            .bg(t.surface)
            .border_r_1()
            .border_color(t.border)
            .text_size(FONT_UI_SMALL)
            .text_color(t.text_muted)
            .children(self.book.toc().iter().enumerate().map(|(index, item)| {
                let chapter = item.chapter;
                let offset = item
                    .anchor
                    .as_ref()
                    .and_then(|id| self.book.chapters().get(chapter)?.anchor(id))
                    .unwrap_or_default();
                div()
                    .id(("toc", index))
                    .debug_selector(move || format!("toc-{index}"))
                    .cursor_pointer()
                    .h(px(26.))
                    .pl(px(8. + 16. * item.depth as f32))
                    .truncate()
                    .hover(|s| s.bg(t.surface_hover))
                    .when(chapter == self.position.0, |row| row.text_color(t.accent_text))
                    .child(item.title.clone())
                    .on_click(cx.listener(move |v, _, w, cx| {
                        w.focus(&v.focus_handle(cx));
                        v.set_position(chapter, offset, cx);
                    }))
            }));
        div().relative().flex_none().w(px(200.)).h_full().child(list).child(olivin_ui::scrollbar(
            "contents-bar",
            gpui::Axis::Vertical,
            &self.contents,
        ))
    }
}

impl Render for EpubView {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = match self.options.width {
            LineWidth::Narrow => 520.,
            LineWidth::Normal => 760.,
            LineWidth::Wide => 1080.,
        };
        let view = cx.weak_entity();
        // Sample after the editor has measured lines and clamped its scroll position.
        let position = canvas(
            |_, _, _| (),
            move |bounds, _, window, cx| {
                window.defer(cx, move |_, cx| {
                    let _ = view.update(cx, |v, cx| {
                        v.page = (f32::from(bounds.size.height) - 40.).max(40.);
                        let (chapter, offset) = v.relative(v.body.read(cx).top_offset());
                        if v.position != (chapter, offset) {
                            v.position = (chapter, offset);
                            cx.emit(EpubEvent::PositionChanged { chapter, offset });
                            cx.notify();
                        }
                    });
                });
            },
        )
        .absolute()
        .size_full();
        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(theme(cx).background)
            .child(self.toolbar(cx))
            .when(self.finding, |d| d.child(self.find_bar(cx)))
            .child(
                div().flex().flex_1().min_h_0().when(self.sidebar, |d| d.child(self.sidebar(cx))).child(
                    div().flex().flex_1().min_w_0().justify_center().child(
                        div()
                            .size_full()
                            .max_w(px(width))
                            .debug_selector(|| "book".into())
                            .child(self.body.clone())
                            .child(position),
                    ),
                ),
            )
    }
}
