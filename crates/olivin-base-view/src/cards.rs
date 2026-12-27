use std::path::Path;

use gpui::prelude::FluentBuilder;
use gpui::{
    AnyElement, App, Context, Div, InteractiveElement, IntoElement, ListAlignment, ListOffset, ListState, MouseButton,
    ObjectFit, ParentElement, Pixels, Stateful, StatefulInteractiveElement, Styled, StyledImage, Window, canvas, div,
    img, px, rgb,
};
use olivin_bases::expr::Value;
use olivin_bases::model::View;
use olivin_bases::query::{Row, ViewResult};
use olivin_core::VaultPath;
use olivin_ui::{FONT_UI_SMALLER, RADIUS_M, theme};

use crate::{BaseMenu, BaseView, BaseViewEvent, values::is_web};

const GAP: Pixels = px(12.);
const PAD: Pixels = px(16.);
const OVERDRAW: Pixels = px(200.);

/// One line of the card grid: a group heading, or as many cards as fit the width.
#[derive(Clone, Copy)]
enum Item {
    Group(usize),
    Row { group: usize, start: usize },
}

/// The card grid, drawn by a virtualized list so only the lines near the viewport are built.
pub(crate) struct Cards {
    pub(super) state: ListState,
    items: Vec<Item>,
    columns: usize,
    width: Pixels,
    #[cfg(test)]
    pub(crate) drawn: std::cell::Cell<usize>,
}

impl Default for Cards {
    fn default() -> Self {
        Self {
            state: ListState::new(0, ListAlignment::Top, OVERDRAW),
            items: Vec::new(),
            columns: 1,
            width: px(0.),
            #[cfg(test)]
            drawn: std::cell::Cell::new(0),
        }
    }
}

impl Cards {
    pub(crate) fn set(&mut self, result: &ViewResult) {
        let top = self.state.logical_scroll_top().item_ix;
        self.items.clear();
        for (group, entry) in result.groups.iter().enumerate() {
            if result.grouped {
                self.items.push(Item::Group(group));
            }
            let mut start = 0;
            while start < entry.rows.len() {
                self.items.push(Item::Row { group, start });
                start += self.columns.max(1);
            }
        }
        self.state.reset(self.items.len());
        self.state.scroll_to(ListOffset { item_ix: top.min(self.items.len()), offset_in_item: px(0.) });
    }
}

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

    pub(crate) fn render_cards(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        let width = px(positive_option(&self.view, "cardSize", 200.));
        let available = if self.cards.width > px(0.) { self.cards.width } else { window.viewport_size().width };
        let columns = (((available - PAD * 2. + GAP) / (width + GAP)).floor()).max(1.) as usize;
        if columns != self.cards.columns {
            self.cards.columns = columns;
            let result = self.result.clone();
            self.cards.set(&result);
        }
        #[cfg(test)]
        self.cards.drawn.set(0);
        let measured = self.cards.width;
        let entity = cx.weak_entity();
        let measure = canvas(
            move |bounds, window, cx| {
                if bounds.size.width != measured {
                    window.defer(cx, move |_, cx| {
                        let _ = entity.update(cx, |this, cx| {
                            this.cards.width = bounds.size.width;
                            cx.notify();
                        });
                    });
                }
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();
        let rows = self.rows(&self.cards.state, cx, move |this, index, cx| this.card_line(index, width, cx));
        let fit = self.fit;
        div()
            .id("base-card-grid")
            .size_full()
            .relative()
            .child(measure)
            .child(div().when(!fit, |d| d.absolute().inset_0()).p(PAD).child(rows))
    }

    fn card_line(&self, index: usize, width: Pixels, cx: &Context<Self>) -> AnyElement {
        let Some(item) = self.cards.items.get(index).copied() else { return div().into_any_element() };
        #[cfg(test)]
        self.cards.drawn.set(self.cards.drawn.get() + 1);
        match item {
            Item::Group(group) => {
                let Some(entry) = self.result.groups.get(group) else { return div().into_any_element() };
                div()
                    .id(("base-card-group", group))
                    .pb(GAP)
                    .child(self.group_label(&entry.key, entry.rows.len(), cx))
                    .into_any_element()
            }
            Item::Row { group, start } => {
                let Some(entry) = self.result.groups.get(group) else { return div().into_any_element() };
                div()
                    .flex()
                    .items_start()
                    .gap(GAP)
                    .pb(GAP)
                    .children(
                        (start..start + self.cards.columns)
                            .filter_map(|index| Some(self.card(entry.rows.get(index)?, index, width, cx))),
                    )
                    .into_any_element()
            }
        }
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
