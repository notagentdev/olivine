use gpui::prelude::FluentBuilder;
use gpui::{Context, Div, FontWeight, InteractiveElement, ParentElement, StatefulInteractiveElement, Styled, div, px};
use olivin_bases::expr::Value;
use olivin_bases::query::Row;
use olivin_ui::theme;

use crate::{BaseView, values::visible_text};

impl BaseView {
    pub(crate) fn render_list(&self, cx: &Context<Self>) -> impl gpui::IntoElement {
        let colors = theme(cx);
        div()
            .id("base-list")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.rows)
            .px(px(16.))
            .py(px(8.))
            .children(self.result.groups.iter().enumerate().map(|(index, group)| {
                div()
                    .id(("base-list-group", index))
                    .when(self.result.grouped, |d| d.child(self.group_label(&group.key, group.rows.len(), cx)))
                    .children(group.rows.iter().enumerate().map(|(i, row)| self.list_row(row, i, cx)))
            }))
            .text_color(colors.text)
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
