//! The input, scrolling list and chrome shared by the switcher and command palette.

use std::rc::Rc;

use gpui::{
    AnyElement, App, BoxShadow, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    IntoElement, ScrollStrategy, SharedString, Stateful, Subscription, UniformListScrollHandle, Window, div, point,
    prelude::*, px, uniform_list,
};
use olivin_editor::{Editor, EditorEvent};
use olivin_ui::{FONT_UI_MEDIUM, FONT_UI_SMALL, FONT_UI_SMALLER, RADIUS_L, RADIUS_S, Theme, theme};

use crate::{named, switcher};

pub(crate) const WIDTH: f32 = 640.;
pub(crate) const MAX_ROWS: usize = 50;
const MARGIN: f32 = 16.;
const VISIBLE_ROWS: usize = 10;
const ROW_HEIGHT: f32 = 32.;
const FIELD_HEIGHT: f32 = 44.;
const EDGE: f32 = 8.;

pub(crate) struct ModalChrome {
    pub name: &'static str,
    pub footer: Vec<String>,
    pub question: Option<String>,
}

pub(crate) struct Modal<T> {
    input: Entity<Editor>,
    rows: Rc<Vec<T>>,
    marked: usize,
    scroll: UniformListScrollHandle,
    queried: bool,
    _input: Subscription,
}

impl<T: 'static> Modal<T> {
    pub(crate) fn new<V: EventEmitter<E>, E: 'static>(
        placeholder: &'static str,
        query: fn(String) -> E,
        cx: &mut Context<V>,
    ) -> Self {
        Self::with_text(String::new(), placeholder, query, cx)
    }

    pub(crate) fn with_text<V: EventEmitter<E>, E: 'static>(
        text: String,
        placeholder: impl Into<SharedString>,
        query: fn(String) -> E,
        cx: &mut Context<V>,
    ) -> Self {
        let input = cx.new(|cx| Editor::single_line(text, placeholder, cx));
        let subscription = cx.subscribe(&input, move |_, input, event: &EditorEvent, cx| {
            if matches!(event, EditorEvent::Changed) {
                cx.emit(query(input.read(cx).text().to_string()));
            }
        });
        Self {
            input,
            rows: Rc::new(Vec::new()),
            marked: 0,
            scroll: UniformListScrollHandle::new(),
            queried: false,
            _input: subscription,
        }
    }

    pub(crate) fn query(&self, cx: &App) -> String {
        self.input.read(cx).text().to_string()
    }

    pub(crate) fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.input.read(cx).focus_handle(cx)
    }

    pub(crate) fn select_all<V: 'static>(&self, cx: &mut Context<V>) {
        self.input.update(cx, |input, cx| input.select_all(cx));
    }

    pub(crate) fn set_rows<V: 'static>(&mut self, mut rows: Vec<T>, cx: &mut Context<V>) {
        rows.truncate(MAX_ROWS);
        self.rows = Rc::new(rows);
        self.marked = 0;
        if !self.rows.is_empty() {
            self.scroll.scroll_to_item(0, ScrollStrategy::Center);
        }
        cx.notify();
    }

    pub(crate) fn selected(&self) -> Option<&T> {
        self.rows.get(self.marked)
    }

    #[cfg(test)]
    pub(crate) fn rows(&self) -> &[T] {
        &self.rows
    }

    #[cfg(test)]
    pub(crate) fn marked(&self) -> usize {
        self.marked
    }

    pub(crate) fn navigate<V: 'static>(&mut self, next: bool, cx: &mut Context<V>) {
        let len = self.rows.len();
        if len > 0 {
            self.marked = if next { (self.marked + 1) % len } else { (self.marked + len - 1) % len };
            self.scroll.scroll_to_item(self.marked, ScrollStrategy::Center);
            cx.notify();
        }
    }

    pub(crate) fn first_query<V: EventEmitter<E>, E: 'static>(&mut self, query: fn(String) -> E, cx: &mut Context<V>) {
        // In the first render, not in `new`: the workspace has subscribed by then.
        if !self.queried {
            self.queried = true;
            cx.emit(query(self.query(cx)));
        }
    }

    pub(crate) fn render<V: EventEmitter<E>, E: 'static>(
        &self,
        name: &'static str,
        run_label: &'static str,
        choose: fn(&T) -> E,
        content: fn(Stateful<Div>, &T, &Theme) -> Stateful<Div>,
        window: &Window,
        cx: &Context<V>,
    ) -> Stateful<Div> {
        self.render_with(
            ModalChrome {
                name,
                footer: ["↑↓ to move", run_label, "esc to close"].map(str::to_owned).into(),
                question: None,
            },
            choose,
            content,
            window,
            cx,
        )
    }

    pub(crate) fn render_with<V: EventEmitter<E>, E: 'static>(
        &self,
        chrome: ModalChrome,
        choose: fn(&T) -> E,
        content: fn(Stateful<Div>, &T, &Theme) -> Stateful<Div>,
        window: &Window,
        cx: &Context<V>,
    ) -> Stateful<Div> {
        let ModalChrome { name, footer, question } = chrome;
        let colors = theme(cx);
        let count = if question.is_some() { 0 } else { self.rows.len() };
        let width = f32::from(window.viewport_size().width - px(2. * MARGIN)).min(WIDTH);
        named(div().flex().flex_col().w(px(width)).overflow_hidden(), name)
            .key_context(switcher::CONTEXT)
            .bg(colors.background)
            .text_color(colors.text)
            .text_size(FONT_UI_SMALL)
            .border_1()
            .border_color(colors.border)
            .rounded(RADIUS_L)
            .shadow(vec![BoxShadow {
                color: colors.shadow,
                offset: point(px(0.), px(8.)),
                blur_radius: px(24.),
                spread_radius: px(0.),
            }])
            .child(
                div()
                    .flex()
                    .items_center()
                    .h(px(FIELD_HEIGHT))
                    .px(px(EDGE + 4.))
                    .text_size(FONT_UI_MEDIUM)
                    .border_b_1()
                    .border_color(colors.border)
                    .child(self.input.clone()),
            )
            .when(count > 0, |panel| {
                let (rows, marked) = (self.rows.clone(), self.marked);
                let owner = cx.weak_entity();
                let list = uniform_list(SharedString::from(format!("{name}-rows")), count, move |range, _, cx| {
                    let colors = theme(cx);
                    let hover = colors.surface_hover;
                    range
                        .filter_map(|index| {
                            let row = rows.get(index)?;
                            let owner = owner.clone();
                            let rows = rows.clone();
                            let line = named(
                                div().flex().flex_row().items_center().gap_2().w_full().h(px(ROW_HEIGHT)),
                                format!("{name}-row-{index}"),
                            )
                            .px(px(EDGE))
                            .rounded(RADIUS_S)
                            .cursor_pointer()
                            .when(index == marked, |line| line.bg(hover))
                            .hover(move |style| style.bg(hover));
                            Some(content(line, row, colors).on_click(move |_, _, cx| {
                                if let Some(row) = rows.get(index) {
                                    owner.update(cx, |_, cx| cx.emit(choose(row))).ok();
                                }
                            }))
                        })
                        .collect()
                });
                panel.child(
                    div()
                        .px(px(EDGE))
                        .h(px(count.min(VISIBLE_ROWS) as f32 * ROW_HEIGHT))
                        .overflow_hidden()
                        .relative()
                        .child(list.track_scroll(self.scroll.clone()).h_full())
                        .child(olivin_ui::scrollbar(
                            SharedString::from(format!("{name}-bar")),
                            gpui::Axis::Vertical,
                            &self.scroll,
                        )),
                )
            })
            .children(question.map(|text| named(div().px(px(EDGE + 4.)).py_2().child(text), "switcher-question")))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_3()
                    .h(px(32.))
                    .px(px(EDGE + 4.))
                    .text_size(FONT_UI_SMALLER)
                    .text_color(colors.text_faint)
                    .children(footer),
            )
    }
}

/// The text in runs of matched and unmatched characters; offsets never cut a character.
pub(crate) fn split(text: &str, marks: &[usize]) -> Vec<(String, bool)> {
    let mut runs: Vec<(String, bool)> = Vec::new();
    for (offset, character) in text.char_indices() {
        let marked = marks.contains(&offset);
        match runs.last_mut() {
            Some((run, last)) if *last == marked => run.push(character),
            _ => runs.push((character.to_string(), marked)),
        }
    }
    runs
}

/// The pieces of a row's text: the matched ones in `marked`, the rest in `plain`.
pub(crate) fn parts(runs: &[(String, bool)], plain: Hsla, marked: Hsla) -> Vec<AnyElement> {
    runs.iter()
        .map(|(text, matched)| {
            div()
                .flex_shrink_0()
                .text_color(if *matched { marked } else { plain })
                .when(*matched, |run| run.font_weight(FontWeight::SEMIBOLD))
                .child(SharedString::from(text.clone()))
                .into_any_element()
        })
        .collect()
}

pub(crate) fn title(runs: &[(String, bool)], colors: &Theme) -> Div {
    div().flex().flex_row().flex_1().overflow_hidden().children(parts(runs, colors.text_muted, colors.text))
}
