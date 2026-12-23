//! Pasted HTML as Markdown, from a reader the host gives to the editor.
//!
//! Contract: `docs/contracts.md`, "Stage 8, thirteenth set: pasted HTML as Markdown (olivin-editor)".

use std::ops::Range;
use std::rc::Rc;

use gpui::Context;
use htmd::HtmlToMarkdown;
use htmd::options::{BulletListMarker, Options};
use olivin_markdown::syntax::{LineKind, Syntax};

use crate::{Editor, pairs};

/// Reads the HTML the system clipboard holds now, or `None` when it holds none.
pub type HtmlSource = Rc<dyn Fn() -> Option<String>>;

/// The Markdown of `html`, or `None` when there is none to insert.
pub(crate) fn markdown(html: &str) -> Option<String> {
    // Dash markers and one space: `- one`, `1. one`, nested by two and three spaces.
    let options = Options {
        bullet_list_marker: BulletListMarker::Dash,
        ul_bullet_spacing: 1,
        ol_number_spacing: 1,
        ..Options::default()
    };
    let markdown = HtmlToMarkdown::builder()
        .options(options)
        .skip_tags(vec!["script", "style", "head"])
        .build()
        .convert(html)
        .ok()?;
    (!markdown.trim().is_empty()).then_some(markdown)
}

/// Whether a paste at these selections may convert: outside code and the front matter.
pub(crate) fn converts(syntax: &Syntax, selections: &[Range<usize>]) -> bool {
    selections.iter().all(|selection| !pairs::in_code(syntax, selection) && !in_front_matter(syntax, selection))
}

fn in_front_matter(syntax: &Syntax, selection: &Range<usize>) -> bool {
    let index = syntax.lines.partition_point(|line| line.range.end < selection.start);
    syntax
        .lines
        .iter()
        .skip(index)
        .take_while(|line| line.range.start <= selection.end)
        .any(|line| matches!(line.kind, LineKind::FrontMatter | LineKind::FrontMatterEdge))
}

impl Editor {
    /// With a source, Paste asks it first and puts HTML in as Markdown. `None` turns the conversion off.
    pub fn set_html_paste(&mut self, source: Option<HtmlSource>, cx: &mut Context<Self>) {
        let unchanged = match (&self.html_paste, &source) {
            (None, None) => true,
            (Some(old), Some(new)) => Rc::ptr_eq(old, new),
            _ => false,
        };
        if unchanged {
            return;
        }
        self.html_paste = source;
        self.set_passage_html_paste(cx);
        cx.notify();
    }

    pub fn html_paste(&self) -> bool {
        self.html_paste.is_some()
    }

    /// The Markdown of the HTML on the clipboard, when this paste converts it.
    pub(crate) fn pasted_markdown(&mut self) -> Option<String> {
        if self.is_input() || self.buffer.multiple() {
            return None;
        }
        let source = self.html_paste.clone()?;
        let html = source()?;
        let selections = self.buffer.selections();
        if !self.layout.borrow_mut().paste_converts(self.buffer.text(), &selections) {
            return None;
        }
        markdown(&html)
    }
}
