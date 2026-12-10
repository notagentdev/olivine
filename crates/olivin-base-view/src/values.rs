use std::path::PathBuf;

use gpui::prelude::FluentBuilder;
use gpui::{
    ClickEvent, Context, Div, FontWeight, InteractiveElement, ObjectFit, ParentElement, StatefulInteractiveElement,
    Styled, StyledImage, div, img, px,
};
use olivin_bases::expr::Value;
use olivin_core::VaultPath;
use olivin_editor::WebPicture;
use olivin_ui::{IconName, RADIUS_S, icon, theme, tooltip};

use crate::{BaseView, BaseViewEvent};

pub(crate) fn is_web(address: &str) -> bool {
    address.starts_with("https://") || address.starts_with("http://")
}

pub(crate) fn image_address(value: &Value) -> Option<&str> {
    match value {
        Value::Image(address) if is_web(address) => Some(address),
        _ => None,
    }
}

pub(crate) fn visible_text(value: &Value) -> String {
    match value {
        Value::Date(date) => {
            let moment = date.moment;
            let (year, month, day) = (moment.date.year, moment.date.month, moment.date.day);
            let day = format!("{year:04}-{month:02}-{day:02}");
            if date.has_time { format!("{day} {:02}:{:02}", moment.hour, moment.minute) } else { day }
        }
        Value::Duration(duration) => {
            let mut parts = Vec::new();
            duration_words(duration.months, &[(12., "year"), (1., "month")], &mut parts);
            duration_words(
                duration.milliseconds / 1000.,
                &[(86400., "day"), (3600., "hour"), (60., "minute"), (1., "second")],
                &mut parts,
            );
            if parts.is_empty() { "0 seconds".to_owned() } else { parts.join(" ") }
        }
        Value::Html(html) => without_tags(html),
        _ => value.display(),
    }
}

fn duration_words(mut remaining: f64, units: &[(f64, &str)], parts: &mut Vec<String>) {
    for (unit, name) in units {
        let count = if *unit == 1. { remaining } else { (remaining / unit).trunc() };
        remaining %= unit;
        if count != 0. {
            parts.push(format!("{count} {name}{}", if count.abs() == 1. { "" } else { "s" }));
        }
    }
}

fn without_tags(mut html: &str) -> String {
    let mut text = String::new();
    while let Some((before, tag)) = html.split_once('<') {
        text.push_str(before);
        let end = if let Some(comment) = tag.strip_prefix("!--") {
            comment.split_once("-->").map(|(_, rest)| rest)
        } else if tag.starts_with(|c: char| c.is_ascii_alphabetic() || matches!(c, '/' | '!' | '?')) {
            let mut quote = None;
            tag.char_indices()
                .find_map(|(i, c)| match quote {
                    Some(open) if c == open => {
                        quote = None;
                        None
                    }
                    None if matches!(c, '\'' | '"') => {
                        quote = Some(c);
                        None
                    }
                    None if c == '>' => Some(i + 1),
                    _ => None,
                })
                .and_then(|i| tag.get(i..))
        } else {
            None
        };
        match end {
            Some(rest) => html = rest,
            None => {
                text.push('<');
                html = tag;
            }
        }
    }
    text.push_str(html);
    text
}

impl BaseView {
    pub(crate) fn picture(&self, address: &str) -> Option<PathBuf> {
        if is_web(address) {
            match self.pictures.get(address) {
                Some(WebPicture::File(path)) => Some(path.clone()),
                _ => None,
            }
        } else {
            VaultPath::new(address).map(|path| path.to_fs(&self.root))
        }
    }

    pub(crate) fn value(&self, value: &Value, from: &VaultPath, title: bool, cx: &Context<Self>) -> Div {
        let colors = theme(cx);
        let root = div().min_w_0().max_w_full().overflow_hidden();
        let text = |value: String| {
            div()
                .min_w_0()
                .when_else(title, |d| d.font_weight(FontWeight::BOLD).line_clamp(2), Styled::truncate)
                .child(value)
        };
        let root = root.debug_selector(|| format!("base-value:{}:{}", value.type_name(), visible_text(value)));
        match value {
            Value::Null => root,
            Value::Bool(checked) => root.child(
                div()
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .size(px(16.))
                    .rounded(RADIUS_S)
                    .border_1()
                    .border_color(if *checked { colors.accent } else { colors.text_faint })
                    .when(*checked, |d| {
                        d.bg(colors.accent).child(icon(IconName::Check).size(px(12.)).text_color(colors.on_accent))
                    }),
            ),
            Value::List(items) => root.flex().items_center().gap(px(4.)).children(
                items
                    .iter()
                    .map(|value| text(visible_text(value)).rounded(RADIUS_S).px(px(6.)).py(px(1.)).bg(colors.control)),
            ),
            Value::Link(link) => {
                let from = from.clone();
                let target = link
                    .heading
                    .as_ref()
                    .map_or_else(|| link.target.clone(), |heading| format!("{}#{heading}", link.target));
                let path = link.path.clone();
                root.child(
                    text(value.display())
                        .id("base-link")
                        .text_color(colors.accent_text)
                        .cursor_pointer()
                        .hover(|d| d.underline())
                        .on_click(cx.listener(move |_, click: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            cx.emit(path.clone().map_or_else(
                                || BaseViewEvent::OpenLink { target: target.clone(), from: from.clone() },
                                |path| BaseViewEvent::Open { path, new_tab: click.modifiers().secondary() },
                            ));
                        })),
                )
            }
            Value::File(path) => {
                let path = path.clone();
                root.child(
                    text(value.display())
                        .id("base-file")
                        .text_color(colors.accent_text)
                        .cursor_pointer()
                        .hover(|d| d.underline())
                        .on_click(cx.listener(move |_, click: &ClickEvent, _, cx| {
                            cx.stop_propagation();
                            cx.emit(BaseViewEvent::Open { path: path.clone(), new_tab: click.modifiers().secondary() });
                        })),
                )
            }
            Value::Url(url) => {
                let address = url.address.clone();
                root.child(
                    text(value.display())
                        .id("base-url")
                        .text_color(colors.accent_text)
                        .cursor_pointer()
                        .hover(|d| d.underline())
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.stop_propagation();
                            cx.emit(BaseViewEvent::OpenUrl(address.clone()));
                        })),
                )
            }
            Value::Image(address) => root
                .size_full()
                .p(px(2.))
                .children(self.picture(address).map(|path| img(path).size_full().object_fit(ObjectFit::Contain))),
            Value::Icon(name) => root.child(
                IconName::ALL
                    .iter()
                    .copied()
                    .find(|icon| {
                        icon.path().strip_prefix("icons/").and_then(|path| path.strip_suffix(".svg")) == Some(name)
                    })
                    .map_or_else(
                        || gpui::IntoElement::into_any_element(text(name.clone())),
                        |name| {
                            gpui::IntoElement::into_any_element(icon(name).size(px(16.)).text_color(colors.text_muted))
                        },
                    ),
            ),
            Value::Error(message) => root.child(
                text(message.clone()).id("base-error").text_color(colors.error).tooltip(tooltip(message.clone())),
            ),
            _ => root.child(text(visible_text(value))),
        }
    }
}
