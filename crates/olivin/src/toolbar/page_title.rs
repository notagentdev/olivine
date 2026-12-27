//! An explicit title request for the link dialog. No scripts, cookies, or subresources.
use html5ever::{parse_document, tendril::TendrilSink};
use markup5ever_rcdom::{Handle, NodeData, RcDom};

use super::*;
use crate::workspace::web_pictures::Store;

fn child(parent: &Handle, tag: &str) -> Option<Handle> {
    parent
        .children
        .borrow()
        .iter()
        .find(|node| matches!(&node.data, NodeData::Element { name, .. } if name.local.as_ref() == tag))
        .cloned()
}

fn normalized(text: &str) -> Option<String> {
    let title = text.split_whitespace().collect::<Vec<_>>().join(" ");
    (!title.is_empty()).then_some(title)
}

fn page_title(bytes: &[u8]) -> Option<String> {
    let html = String::from_utf8_lossy(bytes);
    let doc = parse_document(RcDom::default(), Default::default()).one(html.as_ref());
    let head = child(&child(&doc.document, "html")?, "head")?;
    if let Some(title) = child(&head, "title") {
        let mut text = String::new();
        for node in title.children.borrow().iter() {
            if let NodeData::Text { contents } = &node.data {
                text.push_str(&contents.borrow());
            }
        }
        if let Some(title) = normalized(&text) {
            return Some(title);
        }
    }
    for node in head.children.borrow().iter() {
        let NodeData::Element { name, attrs, .. } = &node.data else { continue };
        if name.local.as_ref() != "meta" {
            continue;
        }
        let attrs = attrs.borrow();
        let wanted = attrs.iter().any(|a| {
            matches!(a.name.local.as_ref(), "property" | "name")
                && (a.value.eq_ignore_ascii_case("og:title") || a.value.eq_ignore_ascii_case("twitter:title"))
        });
        if wanted
            && let Some(attr) = attrs.iter().find(|a| a.name.local.as_ref() == "content")
            && let Some(title) = normalized(&attr.value)
        {
            return Some(title);
        }
    }
    None
}

impl Workspace {
    pub(super) fn fetch_page_title(&mut self, cx: &mut Context<Self>) {
        let Some(dialog) = &mut self.toolbar.dialog else { return };
        if dialog.fetching || dialog.image || dialog.id != "link" {
            return;
        }
        let url = dialog.value("URL", cx);
        let Some((_, field)) = dialog.fields.iter().find(|(name, _)| *name == "Title") else { return };
        let field = field.clone();
        let original = field.read(cx).text().to_owned();
        let limits = Store::limits(cx);
        if limits.address(url.trim()).is_err() {
            dialog.title_status = Some("Enter a public HTTP or HTTPS address.");
            cx.notify();
            return;
        }
        dialog.fetching = true;
        dialog.title_status = None;
        cx.notify();
        let request = url.clone();
        let answer = cx.background_executor().spawn(async move {
            let bytes = limits.page_head(request.trim())?;
            page_title(&bytes)
        });
        cx.spawn(async move |this, cx| {
            let answer = answer.await;
            let _ = this.update(cx, |this, cx| {
                let Some(dialog) = &mut this.toolbar.dialog else { return };
                // A reopened dialog owns a different field, even when the link is identical.
                if !dialog.fields.iter().any(|(_, view)| view == &field) {
                    return;
                }
                dialog.fetching = false;
                if dialog.image || dialog.value("URL", cx) != url || field.read(cx).text() != original {
                    dialog.title_status = Some("Link changed. Kept your edits.");
                } else if let Some(title) = answer {
                    field.update(cx, |view, cx| view.set_text(title, cx));
                    dialog.title_status = Some("Page title added.");
                } else {
                    dialog.title_status = Some("Could not read a page title. Enter one manually.");
                }
                cx.notify();
            });
        })
        .detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_titles_use_the_document_head_then_social_metadata() {
        assert_eq!(
            page_title(b"<script>'<title>fake</title>'</script><TITLE> A &amp; B\n  C </TITLE>").as_deref(),
            Some("A & B C")
        );
        assert_eq!(
            page_title(b"<title> </title><meta content='A &quot;quote&quot;' property='og:title'>").as_deref(),
            Some("A \"quote\"")
        );
        assert!(page_title(b"<!-- <title>fake</title> --><p>Body</p>").is_none());
    }
}
