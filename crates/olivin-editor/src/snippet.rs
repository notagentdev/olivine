//! The CSS snippets of the vault, drawn in a note.
//!
//! A note is drawn from its Markdown, not built as a document of elements, so
//! the reader here asks one chain at a time: the document, the blocks the line
//! stands in, and the line's own element. `olivin_ui::css::Note` answers with
//! what the snippets that are on say about it, and [`LineLook`] turns that into
//! the faces, the box and the hiding of one line.
//!
//! What a snippet sets that Olivine does not draw stays unread here: the
//! padding and the margins of a line, its opacity, and the words of a
//! `::before` or `::after` (see `docs/contracts.md`).

use std::sync::Arc;

use gpui::{App, Bounds, Global, Hsla, Pixels, Window, fill, px};
use olivin_markdown::syntax::{CalloutKind, Line, LineKind, Prefix, SpanKind};
use olivin_ui::css::{self, Align, Border, Node, Note};

use crate::inline::{Face, MarkdownRole, Tone};

/// The snippets that are on, read once under the theme on screen: what every
/// note of the window is drawn with.
///
/// Two looks are the same when they are the same read of the same files, so a
/// line is shaped again only when the snippets really changed.
#[derive(Clone, Default)]
pub struct Look(Option<Arc<Note>>);

impl Global for Look {}

impl PartialEq for Look {
    fn eq(&self, other: &Self) -> bool {
        match (&self.0, &other.0) {
            (None, None) => true,
            (Some(own), Some(theirs)) => Arc::ptr_eq(own, theirs),
            _ => false,
        }
    }
}

impl Look {
    /// The look of `note`, read under the theme on screen, and none without it.
    pub fn new(note: Option<Note>) -> Self {
        Self(note.map(Arc::new))
    }

    /// Whether no snippet is on: a note drawn as it is without one.
    pub fn is_none(&self) -> bool {
        self.0.is_none()
    }

    /// What the snippets say about one line of a note, where they say anything:
    /// the elements the line stands in, the line's own element last.
    ///
    /// A snippet styles a whole block where the note stands in one, as
    /// `blockquote { color: red }` does: the text of a block is passed down to
    /// the lines inside it, the box of a block is not.
    pub fn line(&self, line: &Line) -> Option<LineLook> {
        self.read(&chain(line))
    }

    /// What the snippets say about one element inside a line, over what they say
    /// about the line: a rule of its own wins, as `a { color: red }` does over
    /// the one of the paragraph the link stands in.
    pub fn inline(&self, line: &Line, kind: &SpanKind) -> Option<LineLook> {
        let element = span_element(kind)?;
        let mut nodes = chain(line);
        nodes.push(element);
        self.read(&nodes)
    }

    /// What the snippets say about the innermost element of `nodes`, with what
    /// its ancestors pass down to it.
    fn read(&self, nodes: &[Node]) -> Option<LineLook> {
        let note = self.0.as_deref()?;
        let mut style = css::Style::default();
        for end in 1..=nodes.len() {
            let here = note.style(&nodes[..end]);
            if end == nodes.len() {
                style.merge(&here);
            } else {
                inherit(&mut style, &here);
            }
        }
        (!style.is_empty()).then(|| LineLook::of(&style))
    }
}

/// What a block passes down to the lines inside it: the text, the family and the
/// size of it, and whether they are drawn at all. A box is not passed down.
fn inherit(into: &mut css::Style, from: &css::Style) {
    if from.colour.is_some() {
        into.colour = from.colour;
    }
    if from.font.is_some() {
        into.font = from.font.clone();
    }
    if from.size.is_some() {
        into.size = from.size;
    }
    if from.weight.is_some() {
        into.weight = from.weight;
    }
    if from.italic.is_some() {
        into.italic = from.italic;
    }
    if from.underline.is_some() {
        into.underline = from.underline;
    }
    if from.strike.is_some() {
        into.strike = from.strike;
    }
    if from.hidden.is_some() {
        into.hidden = from.hidden;
    }
}

/// The snippets a window draws its notes with: none when no snippet is on.
pub fn look(cx: &App) -> Look {
    cx.try_global::<Look>().cloned().unwrap_or_default()
}

/// Puts the snippets that are on in place: every window draws its next frame
/// with them.
pub fn set_look(cx: &mut App, note: Option<Note>) {
    let look = Look::new(note);
    if cx.try_global::<Look>() == Some(&look) {
        return;
    }
    cx.set_global(look);
    cx.refresh_windows();
}

/// What a snippet gives one line of a note, over the look the theme gives it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct LineLook {
    /// The colour of the text of the line; the markup the source shows keeps
    /// the faint colour of the editor.
    pub colour: Option<Hsla>,
    /// The family of the text, as a snippet names it.
    pub family: Option<String>,
    /// The size of the text, in pixels.
    pub size: Option<f32>,
    /// The distance between the lines, in pixels.
    pub spacing: Option<f32>,
    /// The side the text stands on.
    pub align: Option<Align>,
    /// Bold text: a weight of 600 or more.
    pub bold: Option<bool>,
    pub italic: Option<bool>,
    pub underline: Option<bool>,
    pub strike: Option<bool>,
    /// The box of the line: what it is filled with, its border and its radius.
    pub background: Option<Hsla>,
    pub border: Option<Border>,
    pub radius: Option<f32>,
    /// `display: none`: nothing of the line is drawn.
    pub hidden: bool,
}

impl LineLook {
    fn of(style: &css::Style) -> Self {
        Self {
            colour: style.colour,
            family: style.font.clone(),
            size: style.size,
            spacing: style.spacing,
            align: style.align,
            bold: style.weight.map(|weight| weight >= 600),
            italic: style.italic,
            underline: style.underline,
            strike: style.strike,
            background: style.background,
            border: style.border,
            radius: style.radius,
            hidden: style.hidden.unwrap_or(false),
        }
    }

    /// The face of one element of the line, with the colour, the weight and the
    /// decoration the snippet asks for over it.
    pub fn face(&self, face: Face) -> Face {
        self.face_of(face, false)
    }

    /// The face of the element the snippet names itself: its colour wins over
    /// the one the theme gives that element, as a rule of its own does.
    pub fn own_face(&self, face: Face) -> Face {
        self.face_of(face, true)
    }

    fn face_of(&self, face: Face, own: bool) -> Face {
        Face {
            bold: self.bold.unwrap_or(face.bold),
            italic: self.italic.unwrap_or(face.italic),
            struck: self.strike.unwrap_or(face.struck),
            underline: self.underline.unwrap_or(face.underline),
            tone: match self.colour {
                Some(colour) if own || is_text(face.tone) => Tone::Colour(colour),
                _ => face.tone,
            },
            ..face
        }
    }

    /// Whether the snippet asks for a box around the line.
    pub fn has_box(&self) -> bool {
        self.background.is_some() || self.border.is_some_and(drawn)
    }

    /// Whether the snippet says how the text of the line is drawn at all.
    pub fn touches_text(&self) -> bool {
        self.colour.is_some()
            || self.bold.is_some()
            || self.italic.is_some()
            || self.underline.is_some()
            || self.strike.is_some()
    }
}

/// Whether a border has something to draw: it is not `border: none`, and it has
/// a colour or a width of its own.
fn drawn(border: Border) -> bool {
    border.drawn.unwrap_or(true) && (border.colour.is_some() || border.width.is_some())
}

/// Whether `tone` is the colour of text, which a snippet's colour replaces: the
/// markup the source shows and a link keep the colours of the editor.
fn is_text(tone: Tone) -> bool {
    match tone {
        Tone::Faint | Tone::Invisible => false,
        Tone::Markdown(MarkdownRole::Link | MarkdownRole::LinkUrl) => false,
        _ => true,
    }
}

/// Draws the box a snippet asks for: its background, then its border.
pub fn paint(look: &LineLook, bounds: Bounds<Pixels>, window: &mut Window) {
    let radius = px(look.radius.unwrap_or(0.));
    if let Some(background) = look.background {
        window.paint_quad(fill(bounds, background).corner_radii(radius));
    }
    let Some(border) = look.border.filter(|border| drawn(*border)) else { return };
    let colour = border.colour.unwrap_or_else(gpui::transparent_black);
    let width = px(border.width.unwrap_or(1.));
    let quad = fill(bounds, gpui::transparent_black()).corner_radii(radius).border_widths(width).border_color(colour);
    window.paint_quad(quad);
}

/// The chain of elements one line of a note stands in, the document first and
/// the line's own element last.
pub fn chain(line: &Line) -> Vec<Node> {
    let mut chain = document();
    let mut own: Option<Node> = None;
    for prefix in &line.prefix {
        match prefix {
            Prefix::Quote { callout: Some(callout), .. } => {
                chain.push(Node::new("div").class("callout").attr("data-callout", callout_name(callout.kind)));
                if callout.title {
                    own = Some(Node::new("div").class("callout-title"));
                } else {
                    own = None;
                    chain.push(Node::new("div").class("callout-content"));
                }
            }
            Prefix::Quote { callout: None, .. } => {
                // A block inside a quote sits in the quote, not in its marker.
                if let Some(node) = own.take()
                    && node.tag() != "li"
                {
                    chain.push(node);
                }
                chain.push(Node::new("blockquote"));
            }
            Prefix::Item { number, task, .. } => {
                let mut list = Node::new(if number.is_some() { "ol" } else { "ul" });
                let mut item = Node::new("li");
                if let Some(task) = task {
                    list = list.class("contains-task-list");
                    item = item.class("task-list-item").attr("data-task", if task.done { "x" } else { " " });
                }
                chain.push(list);
                own = Some(item);
            }
            Prefix::Footnote { .. } => {
                chain.push(Node::new("div").class("footnote"));
                own = Some(Node::new("li"));
            }
        }
    }
    // A list item holds the text of its line, and the block of one that is not
    // text: `- # Title` is a heading inside the item.
    let own = match own {
        Some(item) if item.tag() == "li" && !matches!(line.kind, LineKind::Text | LineKind::Blank) => {
            chain.push(item);
            None
        }
        item => item,
    };
    // The element of the line: the one it stands in, the text of the line, or
    // the block it is.
    let element = match own {
        Some(item) => vec![item],
        None if matches!(line.kind, LineKind::Text | LineKind::Blank) => vec![Node::new("p")],
        None => element(line.kind),
    };
    // The element of a kind that stands in a container of its own: code in a
    // `pre`, a table row in a `thead` or a `tbody`.
    let (inner, last) = element.split_at(element.len().saturating_sub(1));
    chain.extend(inner.iter().cloned());
    chain.extend(last.iter().cloned());
    chain
}

/// The document a note is drawn as, as a selector names it.
fn document() -> Vec<Node> {
    vec![
        Node::new("body"),
        Node::new("div").classes(&["markdown-preview-view", "markdown-rendered"]),
        Node::new("div").class("markdown-preview-sizer"),
        Node::new("div").class("markdown-preview-section"),
    ]
}

/// The elements a kind of line draws itself as, the outermost first.
fn element(kind: LineKind) -> Vec<Node> {
    match kind {
        LineKind::Heading(level) => vec![Node::new(&format!("h{}", level.clamp(1, 6)))],
        LineKind::HeadingUnderline(_) => vec![Node::new("div").class("heading-underline")],
        LineKind::Rule => vec![Node::new("hr")],
        LineKind::Fence => vec![Node::new("pre")],
        LineKind::Code => vec![Node::new("pre"), Node::new("code")],
        LineKind::FrontMatter | LineKind::FrontMatterEdge => {
            vec![Node::new("div").classes(&["frontmatter", "metadata-container"])]
        }
        LineKind::Math | LineKind::MathEdge => vec![Node::new("div").classes(&["math", "math-block"])],
        LineKind::TableHead(_) => vec![Node::new("table"), Node::new("thead"), Node::new("tr"), Node::new("th")],
        LineKind::TableDelimiter(_) => vec![Node::new("table"), Node::new("thead"), Node::new("tr")],
        LineKind::TableRow(_) => vec![Node::new("table"), Node::new("tbody"), Node::new("tr"), Node::new("td")],
        LineKind::Html => vec![Node::new("div").class("html-block")],
        LineKind::Definition => vec![Node::new("div").class("footnote")],
        LineKind::Blank | LineKind::Text => vec![Node::new("p")],
    }
}

/// The element an inline span draws itself as, where a snippet can name it: the
/// text of a link, code, strong and emphasis. The syntax of an element and the
/// words a line is drawn as are nothing a snippet selects.
fn span_element(kind: &SpanKind) -> Option<Node> {
    Some(match kind {
        SpanKind::Strong => Node::new("strong"),
        SpanKind::Emphasis => Node::new("em"),
        SpanKind::Strikethrough => Node::new("del"),
        SpanKind::Highlight => Node::new("mark"),
        SpanKind::Code => Node::new("code"),
        SpanKind::Math => Node::new("span").classes(&["math", "math-inline"]),
        SpanKind::Link { url: Some(url) } => Node::new("a").attr("href", url),
        SpanKind::Link { url: None } => Node::new("a").class("internal-link"),
        SpanKind::Image { .. } => Node::new("img"),
        SpanKind::FootnoteRef => Node::new("a").class("footnote-link"),
        SpanKind::Tag => Node::new("a").class("tag"),
        SpanKind::Markup
        | SpanKind::Shown(_)
        | SpanKind::Info
        | SpanKind::Comment
        | SpanKind::Html
        | SpanKind::BlockId => return None,
    })
}

/// The name of a kind of callout a snippet selects: `data-callout="warning"`.
fn callout_name(kind: CalloutKind) -> &'static str {
    match kind {
        CalloutKind::Note => "note",
        CalloutKind::Abstract => "abstract",
        CalloutKind::Info => "info",
        CalloutKind::Todo => "todo",
        CalloutKind::Tip => "tip",
        CalloutKind::Success => "success",
        CalloutKind::Question => "question",
        CalloutKind::Warning => "warning",
        CalloutKind::Failure => "failure",
        CalloutKind::Danger => "danger",
        CalloutKind::Bug => "bug",
        CalloutKind::Example => "example",
        CalloutKind::Quote => "quote",
    }
}
