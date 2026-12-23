use gpui::{
    AnyElement, Context, Div, FontWeight, InteractiveElement, IntoElement, ListAlignment, ListOffset, ListState,
    ParentElement, Pixels, Styled, div, list, px,
};
use olivin_bases::expr::Value;
use olivin_bases::query::{Row, ViewResult};
use olivin_ui::theme;

use crate::{BaseView, values::visible_text};

const OVERDRAW: Pixels = px(200.);

/// One line of the list: a group heading, or the row at `index` of `group`.
#[derive(Clone, Copy)]
enum Line {
    Group(usize),
    Row { group: usize, index: usize },
}

/// The list layout, drawn by a virtualized list so only the lines near the viewport are built.
pub(crate) struct Lines {
    pub(super) state: ListState,
    lines: Vec<Line>,
    #[cfg(test)]
    pub(crate) drawn: std::cell::Cell<usize>,
}

impl Default for Lines {
    fn default() -> Self {
        Self {
            state: ListState::new(0, ListAlignment::Top, OVERDRAW),
            lines: Vec::new(),
            #[cfg(test)]
            drawn: std::cell::Cell::new(0),
        }
    }
}

impl Lines {
    pub(crate) fn set(&mut self, result: &ViewResult) {
        let top = self.state.logical_scroll_top().item_ix;
        self.lines.clear();
        for (group, entry) in result.groups.iter().enumerate() {
            if result.grouped {
                self.lines.push(Line::Group(group));
            }
            self.lines.extend((0..entry.rows.len()).map(|index| Line::Row { group, index }));
        }
        self.state.reset(self.lines.len());
        self.state.scroll_to(ListOffset { item_ix: top.min(self.lines.len()), offset_in_item: px(0.) });
    }
}

impl BaseView {
    pub(crate) fn render_list(&mut self, cx: &Context<Self>) -> impl IntoElement {
        let colors = theme(cx);
        #[cfg(test)]
        self.list.drawn.set(0);
        let rows =
            list(self.list.state.clone(), cx.processor(|this: &mut Self, index, _, cx| this.list_line(index, cx)));
        div().id("base-list").size_full().px(px(16.)).py(px(8.)).text_color(colors.text).child(rows.size_full())
    }

    fn list_line(&self, index: usize, cx: &Context<Self>) -> AnyElement {
        let Some(line) = self.list.lines.get(index).copied() else { return div().into_any_element() };
        #[cfg(test)]
        self.list.drawn.set(self.list.drawn.get() + 1);
        match line {
            Line::Group(group) => {
                let Some(entry) = self.result.groups.get(group) else { return div().into_any_element() };
                div()
                    .id(("base-list-group", group))
                    .child(self.group_label(&entry.key, entry.rows.len(), cx))
                    .into_any_element()
            }
            Line::Row { group, index } => {
                let Some(row) = self.result.groups.get(group).and_then(|entry| entry.rows.get(index)) else {
                    return div().into_any_element();
                };
                self.list_row(row, index, cx).into_any_element()
            }
        }
    }

    pub(crate) fn group_label(&self, key: &Value, count: usize, cx: &Context<Self>) -> Div {
        let colors = theme(cx);
        let label = if matches!(key, Value::Null) { "None".to_owned() } else { visible_text(key) };
        div()
            .flex()
            .items_center()
            .gap(px(8.))
            .h(px(32.))
            .min_w_0()
            .child(div().truncate().font_weight(FontWeight::BOLD).child(label))
            .child(div().flex_none().text_color(colors.text_faint).child(count.to_string()))
    }

    fn list_row(&self, row: &Row, index: usize, cx: &Context<Self>) -> impl gpui::IntoElement {
        let colors = theme(cx);
        let indented = self.view.option_bool("indentProperties").unwrap_or(false);
        let separator = self.view.option_text("separator").unwrap_or(", ");
        let marker = match self.view.option_text("markers") {
            Some("number") => Some(format!("{}.", index + 1)),
            Some("none") => None,
            _ => Some("•".to_owned()),
        };
        let properties = self.shown.iter().copied().filter_map(|col| Some((col, row.cells.get(col)?)));
        let mut main = div().flex().items_center().h(px(28.)).min_w_0();
        if let Some(marker) = marker {
            main = main.child(
                div()
                    .flex_none()
                    .w(px(20.))
                    .text_color(colors.text_faint)
                    .debug_selector(|| format!("base-list-marker:{marker}"))
                    .child(marker),
            );
        }
        if let Some((col, value)) = properties.clone().next() {
            main =
                main.child(div().id(("base-list-value", col)).min_w_0().child(self.value(value, &row.path, false, cx)));
        }
        let mut entry = div().id(("base-list-row", index)).debug_selector(|| format!("base-list-row:{index}"));
        if indented {
            entry = entry.child(main).children(properties.skip(1).filter_map(|(col, value)| {
                let name = &self.result.columns.get(col)?.name;
                Some(
                    div()
                        .id(("base-list-value", col))
                        .flex()
                        .items_center()
                        .h(px(24.))
                        .pl(px(24.))
                        .gap(px(4.))
                        .debug_selector(|| format!("base-list-indent:{name}"))
                        .child(div().flex_none().text_color(colors.text_faint).child(format!("{name}:")))
                        .child(self.value(value, &row.path, false, cx)),
                )
            }));
        } else {
            entry = entry.child(main.children(properties.skip(1).flat_map(|(col, value)| {
                [
                    div()
                        .id(("base-list-separator", col))
                        .flex_none()
                        .text_color(colors.text_muted)
                        .debug_selector(|| format!("base-list-separator:{separator}"))
                        .child(separator.to_owned()),
                    div()
                        .id(("base-list-value", col))
                        .min_w_0()
                        .text_color(colors.text_muted)
                        .child(self.value(value, &row.path, false, cx)),
                ]
            })));
        }
        entry
    }
}
