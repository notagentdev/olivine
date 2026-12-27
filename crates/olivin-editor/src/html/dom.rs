//! The tags of a block of HTML read into a tree, as a browser forgives them: a tag
//! that is never closed ends where its parent ends, a closing tag without an open
//! one is left out, `<li>`, `<p>`, `<tr>`, `<td>` and their kin end the one before
//! them, and `<script>` and `<style>` are dropped with their content.

use crate::html_block;
use olivin_markdown::syntax::SpanKind;

/// How deep elements stand in each other. What is written deeper stands beside the last one: laying out and dropping a
/// tree go down it one call for each level, and a thousand unclosed tags must not end the program.
const DEEPEST: usize = 256;

/// One node of the tree: an element or a run of text.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Node {
    Element(Element),
    Text(String),
}

/// An element with its attributes, its name in lower case.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Element {
    pub(crate) name: String,
    pub(crate) attrs: Vec<(String, String)>,
    pub(crate) children: Vec<Node>,
}

impl Element {
    /// The value of the attribute `key`, in any casing.
    pub(crate) fn get(&self, key: &str) -> Option<&str> {
        self.attrs.iter().find(|(name, _)| name.eq_ignore_ascii_case(key)).map(|(_, value)| value.as_str())
    }
}

/// Elements that hold nothing and need no closing tag.
fn void(name: &str) -> bool {
    matches!(
        name,
        "br" | "hr"
            | "img"
            | "wbr"
            | "input"
            | "meta"
            | "link"
            | "col"
            | "source"
            | "area"
            | "embed"
            | "base"
            | "param"
            | "track"
    )
}

/// Elements whose start ends an open `<p>`.
fn closes_paragraph(name: &str) -> bool {
    matches!(
        name,
        "p" | "div"
            | "ul"
            | "ol"
            | "dl"
            | "table"
            | "blockquote"
            | "pre"
            | "figure"
            | "section"
            | "article"
            | "header"
            | "footer"
            | "main"
            | "nav"
            | "aside"
            | "address"
            | "details"
            | "hr"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
    )
}

/// The open elements a start of `name` ends, as far down as the element that
/// bounds them: a new `<li>` ends the open one of its own list, not of an outer one.
fn implied(name: &str) -> Option<(&'static [&'static str], &'static [&'static str])> {
    const CELLS: &[&str] = &["td", "th"];
    match name {
        "li" => Some((&["li"], &["ul", "ol"])),
        "dt" | "dd" => Some((&["dt", "dd"], &["dl"])),
        "td" | "th" => Some((CELLS, &["tr", "table"])),
        "tr" => Some((&["tr", "td", "th"], &["table", "thead", "tbody", "tfoot"])),
        "thead" | "tbody" | "tfoot" => Some((&["thead", "tbody", "tfoot", "tr", "td", "th", "caption"], &["table"])),
        "caption" | "colgroup" => Some((&["caption", "colgroup"], &["table"])),
        "summary" => Some((&["summary"], &["details"])),
        _ => None,
    }
}

/// The characters an entity of HTML stands for: every number, and every name as Markdown reads it in running text.
fn entity(text: &str) -> Option<(String, usize)> {
    let end = text.get(1..)?.find(';').map(|at| at + 1)?;
    let body = text.get(1..end)?;
    if body.len() > 32 {
        return None;
    }
    let decoded = if let Some(number) = body.strip_prefix('#') {
        let value = match number.strip_prefix(['x', 'X']) {
            Some(hex) => u32::from_str_radix(hex, 16).ok()?,
            None => number.parse::<u32>().ok()?,
        };
        char::from_u32(value).filter(|found| *found != '\0').unwrap_or('\u{fffd}').to_string()
    } else {
        let written = text.get(..=end)?;
        olivin_markdown::syntax(written).spans.into_iter().find_map(|span| match span.kind {
            SpanKind::Shown(shown) if span.range == (0..written.len()) => Some(shown),
            _ => None,
        })?
    };
    Some((decoded, end + 1))
}

/// The text of `text` with its entities decoded.
pub(crate) fn decode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(at) = rest.find('&') {
        out.push_str(rest.get(..at).unwrap_or_default());
        let tail = rest.get(at..).unwrap_or_default();
        match entity(tail) {
            Some((decoded, len)) => {
                out.push_str(&decoded);
                rest = tail.get(len..).unwrap_or_default();
            }
            None => {
                out.push('&');
                rest = tail.get(1..).unwrap_or_default();
            }
        }
    }
    out.push_str(rest);
    out
}

/// The tree of `source`.
pub(crate) fn parse(source: &str) -> Vec<Node> {
    let mut root = Element { name: String::new(), attrs: Vec::new(), children: Vec::new() };
    // The open elements, outermost first; the root stays below them.
    let mut stack: Vec<Element> = Vec::new();
    let mut at = 0;
    let mut text = String::new();
    let flush = |text: &mut String, stack: &mut Vec<Element>, root: &mut Element| {
        if !text.is_empty() {
            let node = Node::Text(decode(text));
            stack.last_mut().unwrap_or(root).children.push(node);
            text.clear();
        }
    };
    while let Some(found) = source.get(at..).and_then(|rest| rest.find('<')) {
        text.push_str(source.get(at..at + found).unwrap_or_default());
        let offset = at + found;
        let rest = source.get(offset..).unwrap_or_default();
        if rest.starts_with("<!--") {
            flush(&mut text, &mut stack, &mut root);
            at = rest.get(4..).and_then(|tail| tail.find("-->")).map_or(source.len(), |end| offset + 4 + end + 3);
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            flush(&mut text, &mut stack, &mut root);
            at = rest.find('>').map_or(source.len(), |end| offset + end + 1);
            continue;
        }
        let Some(tag) = html_block::token(rest) else {
            text.push('<');
            at = offset + 1;
            continue;
        };
        flush(&mut text, &mut stack, &mut root);
        at = offset + tag.len;
        let name = tag.name.to_ascii_lowercase();
        if tag.closing {
            // A closing tag without an open element of its name is left out.
            if let Some(position) = stack.iter().rposition(|open| open.name == name) {
                while stack.len() > position {
                    close(&mut stack, &mut root);
                }
            }
            continue;
        }
        if name == "script" || name == "style" {
            // Never run, never drawn: its content goes with it.
            let closing = format!("</{name}");
            let lower = source.get(at..).unwrap_or_default().to_ascii_lowercase();
            at = match lower.find(&closing) {
                Some(end) => {
                    source.get(at + end..).and_then(|tail| tail.find('>')).map_or(source.len(), |gt| at + end + gt + 1)
                }
                None => source.len(),
            };
            continue;
        }
        if closes_paragraph(&name)
            && let Some(position) = stack.iter().rposition(|open| open.name == "p")
        {
            let bounded =
                stack.iter().skip(position + 1).any(|open| matches!(open.name.as_str(), "button" | "td" | "th"));
            if !bounded {
                while stack.len() > position {
                    close(&mut stack, &mut root);
                }
            }
        }
        if let Some((ends, bounds)) = implied(&name) {
            let bound = stack.iter().rposition(|open| bounds.contains(&open.name.as_str()));
            let from = bound.map_or(0, |bound| bound + 1);
            if let Some(position) =
                stack.iter().skip(from).position(|open| ends.contains(&open.name.as_str())).map(|found| from + found)
            {
                while stack.len() > position {
                    close(&mut stack, &mut root);
                }
            }
        }
        let attrs = tag.attributes().iter().map(|(key, value)| (key.to_ascii_lowercase(), decode(value))).collect();
        let element = Element { name: name.clone(), attrs, children: Vec::new() };
        if void(&name) || tag.self_closing() {
            stack.last_mut().unwrap_or(&mut root).children.push(Node::Element(element));
        } else {
            if stack.len() >= DEEPEST {
                close(&mut stack, &mut root);
            }
            stack.push(element);
        }
    }
    text.push_str(source.get(at..).unwrap_or_default());
    flush(&mut text, &mut stack, &mut root);
    // What is never closed ends where the block ends.
    while !stack.is_empty() {
        close(&mut stack, &mut root);
    }
    root.children
}

/// Closes the innermost open element into its parent.
fn close(stack: &mut Vec<Element>, root: &mut Element) {
    if let Some(element) = stack.pop() {
        stack.last_mut().unwrap_or(root).children.push(Node::Element(element));
    }
}

/// The text of a tree, without its tags.
#[cfg(test)]
pub(crate) fn text(nodes: &[Node]) -> String {
    nodes
        .iter()
        .map(|node| match node {
            Node::Text(text) => text.clone(),
            Node::Element(element) => text(&element.children),
        })
        .collect()
}

#[cfg(test)]
#[path = "dom_tests.rs"]
mod tests;
