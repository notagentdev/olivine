use std::path::Path;

use gpui::prelude::FluentBuilder;
use gpui::{
    App, Context, Div, InteractiveElement, MouseButton, ObjectFit, ParentElement, Pixels, Stateful,
    StatefulInteractiveElement, Styled, StyledImage, div, img, px, rgb,
};
use olivin_bases::expr::Value;
use olivin_bases::model::View;
use olivin_bases::query::Row;
use olivin_core::VaultPath;
use olivin_ui::{FONT_UI_SMALLER, RADIUS_M, theme};

use crate::{BaseMenu, BaseView, BaseViewEvent, values::is_web};

#[derive(Clone, Copy)]
pub(crate) enum Cover<'a> {
    Picture(&'a str),
    Color(u32),
}

impl<'a> Cover<'a> {
    pub(crate) fn address(self) -> Option<&'a str> {
        match self {
            Self::Picture(address) if is_web(address) => Some(address),
            _ => None,
        }
    }
}

fn picture_file(path: &VaultPath) -> bool {
    Path::new(path.as_str()).extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
        ["avif", "bmp", "gif", "jpeg", "jpg", "png", "svg", "webp"].iter().any(|kind| ext.eq_ignore_ascii_case(kind))
    })
}

fn parse_hex(text: &str) -> Option<u32> {
    let hex = text.strip_prefix('#')?;
    if hex.len() != 6 || !hex.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(hex, 16).ok()
}

pub(crate) fn positive_option(view: &View, key: &str, fallback: f32) -> f32 {
    view.option_number(key)
        .map(|value| value as f32)
        .filter(|value| value.is_finite() && *value > 0.)
        .unwrap_or(fallback)
}

pub(crate) fn card_surface(cx: &App) -> Div {
    let colors = theme(cx);
    div().bg(colors.surface).border_1().border_color(colors.border).rounded(RADIUS_M).overflow_hidden()
}

impl BaseView {
    pub(crate) fn cover<'a>(&self, row: &'a Row) -> Option<Cover<'a>> {
        match row.cells.get(self.cover_column?)? {
            Value::Image(address) | Value::Url(olivin_bases::expr::UrlValue { address, .. }) => {
                Some(Cover::Picture(address))
            }
            Value::Link(link) => {
                link.path.as_ref().filter(|path| picture_file(path)).map(|path| Cover::Picture(path.as_str()))
            }
            Value::File(path) if picture_file(path) => Some(Cover::Picture(path.as_str())),
            Value::Text(text) if is_web(text) => Some(Cover::Picture(text)),
            Value::Text(text) => parse_hex(text).map(Cover::Color),
            _ => None,
        }
    }

    pub(crate) fn render_cards(&self, cx: &Context<Self>) -> impl gpui::IntoElement {
        let width = px(positive_option(&self.view, "cardSize", 200.));
        div()
            .id("base-card-grid")
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.rows)
            .p(px(16.))
            .flex()
            .flex_col()
            .gap(px(12.))
            .children(self.result.groups.iter().enumerate().map(|(i, group)| {
                div()
                    .id(("base-card-group", i))
                    .flex_none()
                    .when(self.result.grouped, |d| d.child(self.group_label(&group.key, group.rows.len(), cx)))
                    .child(
                        div().flex().flex_wrap().items_start().gap(px(12.)).children(
                            group.rows.iter().enumerate().map(|(index, row)| self.card(row, index, width, cx)),
                        ),
                    )
            }))
    }

    pub(crate) fn card(&self, row: &Row, index: usize, width: Pixels, cx: &Context<Self>) -> Stateful<Div> {
        let target = row.path.clone();
        let menu = target.clone();
        let colors = theme(cx);
        card_surface(cx)
            .id(("base-card", index))
            .w(width)
            .flex_none()
            .debug_selector(|| format!("base-card:{}", row.path.as_str()))
            .cursor_pointer()
            .hover(|d| d.border_color(colors.accent))
            .on_click(cx.listener(move |_, click: &gpui::ClickEvent, _, cx| {
                cx.emit(BaseViewEvent::Open { path: target.clone(), new_tab: click.modifiers().secondary() });
            }))
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |_, event: &gpui::MouseDownEvent, _, cx| {
                    cx.emit(BaseViewEvent::Menu {
                        menu: BaseMenu::Files(vec![menu.clone()]),
                        position: event.position,
                    });
                }),
            )
            .child(self.card_face(row, width, cx))
    }

    pub(crate) fn card_face(&self, row: &Row, width: Pixels, cx: &Context<Self>) -> Div {
        let colors = theme(cx);
        let cover = self.cover(row).map(|cover| {
            let height = width * positive_option(&self.view, "imageAspectRatio", 1.);
            let fit = if self.view.option_text("imageFit") == Some("contain") {
                ObjectFit::Contain
            } else {
                ObjectFit::Cover
            };
            let cover_div = div()
                .w_full()
                .h(height)
                .flex_none()
                .overflow_hidden()
                .debug_selector(|| format!("base-cover:{}", row.path.as_str()));
            match cover {
                Cover::Color(color) => cover_div.bg(rgb(color)),
                Cover::Picture(address) => cover_div.children(self.picture(address).map(|path| {
                    div()
                        .size_full()
                        .debug_selector(|| format!("base-cover-picture:{}", path.display()))
                        .child(img(path).size_full().object_fit(fit))
                })),
            }
        });
        let properties = self.shown.iter().copied().enumerate().filter_map(|(i, col)| {
            let column = self.result.columns.get(col)?;
            let value = self.value(row.cells.get(col)?, &row.path, i == 0, cx);
            let line = div().id(("base-card-property", col)).min_w_0();
            Some(if i == 0 {
                line.debug_selector(|| format!("base-card-title:{}", row.path.as_str())).child(value)
            } else {
                line.flex()
                    .items_center()
                    .gap(px(4.))
                    .debug_selector(|| format!("base-card-property:{}:{}", row.path.as_str(), column.name))
                    .child(
                        div()
                            .flex_none()
                            .text_size(FONT_UI_SMALLER)
                            .text_color(colors.text_faint)
                            .child(column.name.clone()),
                    )
                    .child(value)
            })
        });
        div()
            .flex()
            .flex_col()
            .children(cover)
            .child(div().flex().flex_col().min_w_0().p(px(10.)).gap(px(4.)).children(properties))
    }
}
