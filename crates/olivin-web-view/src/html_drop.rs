//! An opt-in, offline drop surface for selections from other applications.

use gpui::{Context, Entity, EventEmitter, IntoElement, Render, Window, div, prelude::*};
use olivin_widgets::Message;
use serde_json::Value;

use crate::WidgetFrame;

const MAX_BYTES: usize = 1 << 20;
const PAGE: &str = include_str!("html_drop.html");

/// The actual HTML or plain text supplied by an external drop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HtmlDropEvent {
    Html { html: String, text: String },
    Text(String),
}

fn parse(value: &Value) -> Option<HtmlDropEvent> {
    let text = value.get("text")?.as_str()?;
    match value.get("kind")?.as_str()? {
        "html" => {
            let html = value.get("html")?.as_str()?;
            if html.is_empty() || html.len().saturating_add(text.len()) > MAX_BYTES {
                return None;
            }
            Some(HtmlDropEvent::Html { html: html.to_owned(), text: text.to_owned() })
        }
        "text" if !text.is_empty() && text.len() <= MAX_BYTES => Some(HtmlDropEvent::Text(text.to_owned())),
        _ => None,
    }
}

/// A sandboxed native web view that emits dropped selections, never rendering them.
pub struct HtmlDrop {
    frame: Entity<WidgetFrame>,
}

impl EventEmitter<HtmlDropEvent> for HtmlDrop {}

impl HtmlDrop {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let frame = cx.new(|cx| WidgetFrame::new(window, cx));
        cx.subscribe(&frame, |_, frame, message: &Message, cx| {
            if let Message::Send { id, value } = message {
                if let Some(event) = parse(value) {
                    cx.emit(event);
                }
                frame.update(cx, |frame, cx| frame.settle(*id, Ok(()), cx));
            }
        })
        .detach();
        frame.update(cx, |frame, cx| frame.open(PAGE, cx));
        Self { frame }
    }

    /// Report whether the drop surface is placed and whether another view covers it.
    pub fn set_placed(&mut self, placed: bool, covered: bool, cx: &mut Context<Self>) {
        self.frame.update(cx, |frame, cx| frame.set_placed(placed, covered, cx));
    }
}

impl Render for HtmlDrop {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let unavailable = self.frame.read(cx).unavailable().map(str::to_owned);
        div().size_full().child(self.frame.clone()).when_some(unavailable, |this, reason| {
            this.child(format!("{reason} Paste the selection into the note instead."))
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn accepts_only_bounded_nonempty_drop_payloads() {
        assert_eq!(
            parse(&json!({"kind":"html", "html":"<b>x</b>", "text":"x"})),
            Some(HtmlDropEvent::Html { html: "<b>x</b>".into(), text: "x".into() })
        );
        assert_eq!(parse(&json!({"kind":"text", "text":"x"})), Some(HtmlDropEvent::Text("x".into())));
        assert_eq!(parse(&json!({"kind":"url", "text":"x"})), None);
        assert_eq!(parse(&json!({"kind":"html", "text":""})), None);
        assert_eq!(parse(&json!({"kind":"html", "html":"x", "text":"x".repeat(MAX_BYTES)})), None);
    }
}
