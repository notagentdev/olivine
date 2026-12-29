//! Pasted HTML as Markdown, from a reader the host gives to the editor.
//!
//! A dropped `.html` or `.htm` file is converted like a paste of its page, with the same conditions,
//! so a page written into a note looks like the same page pasted into it.
//!
//! Contract: `docs/contracts.md`, "Stage 8, thirteenth set: pasted HTML as Markdown (olivin-editor)".

use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{Context, Task, Window};
use htmd::HtmlToMarkdown;
use htmd::options::{BulletListMarker, Options};
use olivin_markdown::syntax::{LineKind, Syntax};

use crate::{Editor, EditorEvent, pairs};

type Fragment = Task<Result<(String, String), String>>;

#[cfg(test)]
mod external_tests {
    use crate::ui_tests::open;
    use gpui::TestAppContext;
    use std::rc::Rc;

    #[gpui::test]
    fn external_html_uses_plain_text_when_conversion_is_disabled(cx: &mut TestAppContext) {
        let (view, cx) = open("", cx);
        let version = view.read_with(cx, |editor, _| editor.text_version());
        let selection = view.read_with(cx, |editor, _| editor.selection());
        view.update(cx, |editor, cx| {
            editor.set_html_paste(None, cx);
            editor.paste_external_selection(
                Some("<b>chosen</b>".into()),
                "chosen".into(),
                version,
                selection,
                Rc::new(|_| true),
                cx,
            );
        });
        cx.run_until_parked();
        assert_eq!(view.read_with(cx, |editor, _| editor.text().to_owned()), "chosen");
    }

    #[gpui::test]
    fn external_selection_rejects_stale_version_and_closed_owner(cx: &mut TestAppContext) {
        let (view, cx) = open("before", cx);
        let version = view.read_with(cx, |editor, _| editor.text_version());
        let selection = view.read_with(cx, |editor, _| editor.selection());
        view.update(cx, |editor, cx| editor.insert("x", cx));
        view.update(cx, |editor, cx| {
            editor.paste_external_selection(None, "bad".into(), version, selection, Rc::new(|_| true), cx)
        });
        cx.run_until_parked();
        assert!(!view.read_with(cx, |editor, _| editor.text().contains("bad")));
        let version = view.read_with(cx, |editor, _| editor.text_version());
        let selection = view.read_with(cx, |editor, _| editor.selection());
        view.update(cx, |editor, cx| {
            editor.paste_external_selection(None, "bad".into(), version, selection, Rc::new(|_| false), cx)
        });
        cx.run_until_parked();
        assert!(!view.read_with(cx, |editor, _| editor.text().contains("bad")));
    }
}

/// A formatted selection being dragged from another view in this app.
/// The source starts reading on drag, while the page still owns its selection.
#[derive(Default)]
pub struct HtmlDrag(std::cell::RefCell<Option<Fragment>>);

impl HtmlDrag {
    pub fn capture(&self, selection: Fragment) {
        drop(self.0.replace(Some(selection)));
    }
}

impl Editor {
    /// Inserts an external selection only while the original editor and selection remain unchanged.
    /// HTML conversion runs off the UI thread; `valid` checks that the host still owns the note.
    pub fn paste_external_selection(
        &mut self,
        html: Option<String>,
        text: String,
        version: u64,
        selection: Range<usize>,
        valid: Rc<dyn Fn(&gpui::App) -> bool>,
        cx: &mut Context<Self>,
    ) {
        if self.is_input()
            || self.passages.is_child()
            || crate::reading::on(self.mode)
            || self.buffer.multiple()
            || self.buffer.version() != version
            || self.selection() != selection
        {
            return;
        }
        let convert = self.html_paste.is_some()
            && self.layout.borrow_mut().paste_converts(self.buffer.text(), std::slice::from_ref(&selection));
        cx.spawn(async move |this, cx| {
            let converted = if convert {
                if let Some(html) = html {
                    cx.background_executor().spawn(async move { markdown(&html) }).await
                } else {
                    None
                }
            } else {
                None
            };
            this.update(cx, |editor, cx| {
                if valid(cx)
                    && editor.buffer.version() == version
                    && editor.selection() == selection
                    && !editor.buffer.multiple()
                    && !crate::reading::on(editor.mode)
                {
                    let insert = converted.unwrap_or(text);
                    if !insert.is_empty() {
                        editor.insert(&insert, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    pub(crate) fn drop_fragment(&mut self, drag: &HtmlDrag, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_input() || self.passages.is_child() || crate::reading::on(self.mode) {
            return;
        }
        let Some(fragment) = drag.0.take() else { return };
        let at = self.offset_for(window.mouse_position());
        let version = self.buffer.version();
        let as_markdown = self.layout.borrow_mut().paste_converts(self.buffer.text(), std::slice::from_ref(&(at..at)));
        cx.spawn(async move |this, cx| {
            let Ok((text, html)) = fragment.await else { return };
            let converted = if as_markdown && !html.is_empty() {
                cx.background_executor().spawn(async move { markdown(&html) }).await
            } else {
                None
            };
            this.update(cx, |editor, cx| {
                if editor.buffer.version() == version && !crate::reading::on(editor.mode) {
                    let insert = if editor.html_paste.is_some() { converted.unwrap_or(text) } else { text };
                    if !insert.is_empty() {
                        editor.move_to(at, cx);
                        editor.insert(&insert, cx);
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// Puts the Markdown of a dropped HTML file where it was dropped, and answers whether it took it.
    ///
    /// Only a drop of exactly one HTML file converts, and only where a paste would: with a source,
    /// with the caret outside code and the front matter, with one caret, and not in the reading view.
    /// Any other drop takes the host's attachment path whole and in its own order, so nothing is
    /// read twice or reordered. The page is read and converted on a background thread, so a large one
    /// never stalls the UI thread, and its text goes in only when the note is still as it was. A page
    /// that cannot be converted, or a note that changed meanwhile, is handed back to the host through
    /// [`EditorEvent::Dropped`], so a dropped file is never lost.
    pub(crate) fn drop_html(&mut self, paths: &[PathBuf], at: usize, cx: &mut Context<Self>) -> bool {
        if paths.len() != 1 {
            return false;
        }
        let Some(path) = paths.first().cloned() else {
            return false;
        };
        if !is_html(&path) || self.html_paste.is_none() || crate::reading::on(self.mode) {
            return false;
        }
        if self.buffer.multiple() || !self.layout.borrow_mut().paste_converts(self.buffer.text(), &[at..at]) {
            return false;
        }
        let version = self.buffer.version();
        let read = path.clone();
        cx.spawn(async move |this, cx| {
            let found =
                cx.background_executor().spawn(async move { read_html(&read).and_then(|html| markdown(&html)) }).await;
            this.update(cx, |editor, cx| {
                let unchanged = editor.buffer.version() == version && !crate::reading::on(editor.mode);
                match found.filter(|_| unchanged) {
                    Some(markdown) => {
                        editor.move_to(at, cx);
                        editor.insert(&markdown, cx);
                    }
                    None => cx.emit(EditorEvent::Dropped(vec![path])),
                }
            })
            .ok();
        })
        .detach();
        true
    }
}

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

/// The most of an HTML file a drop reads.
pub(crate) const MAX_HTML_FILE: u64 = 4 << 20;

/// Whether `path` names an HTML page: `.html` or `.htm`, in any case.
pub(crate) fn is_html(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| extension.eq_ignore_ascii_case("html") || extension.eq_ignore_ascii_case("htm"))
}

/// The HTML of the regular file at `path`, when it is at most [`MAX_HTML_FILE`] bytes of UTF-8.
///
/// The link's own metadata is read first and only a regular file is opened: a symbolic link or a
/// pipe named like a page is refused, so a drop never waits on something that may never end.
pub(crate) fn read_html(path: &Path) -> Option<String> {
    let metadata = std::fs::symlink_metadata(path).ok()?;
    if !metadata.is_file() || metadata.len() > MAX_HTML_FILE {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    let mut bytes = Vec::new();
    file.take(MAX_HTML_FILE + 1).read_to_end(&mut bytes).ok()?;
    if u64::try_from(bytes.len()).is_ok_and(|length| length > MAX_HTML_FILE) {
        return None;
    }
    String::from_utf8(bytes).ok()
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
