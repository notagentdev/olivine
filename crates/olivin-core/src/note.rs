use std::ops::Range;

/// What a Markdown note says about itself and what it points to.
///
/// Produced by `olivin-markdown`, consumed by `olivin-index`.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ParsedNote {
    /// Front matter `title`, else the text of the first level-1 heading.
    pub title: Option<String>,
    /// Front matter `aliases`: other names this note can be linked by.
    pub aliases: Vec<String>,
    /// Tags from the text and from front matter `tags`, without the `#`,
    /// in order of first appearance, without duplicates.
    pub tags: Vec<String>,
    /// Links in source order. Links inside code are not links.
    pub links: Vec<Link>,
    /// Headings in source order.
    pub headings: Vec<Heading>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LinkKind {
    /// `[[target]]`
    Wiki,
    /// `[text](target.md)`; links to URLs with a scheme are not recorded.
    Markdown,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub kind: LinkKind,
    /// The linked file as written, without heading and alias:
    /// `Note`, `folder/Note`, `image.png`. Empty for a link into the same
    /// note such as `[[#Heading]]`.
    pub target: String,
    /// The part after `#`, e.g. `Heading` or `^block-id`.
    pub heading: Option<String>,
    /// The display text: after `|` in a wikilink, the link text otherwise.
    pub alias: Option<String>,
    /// `![[target]]` or `![alt](target)`: the target is embedded, not just
    /// referenced.
    pub embed: bool,
    /// Byte range of the whole link in the note text.
    pub range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Heading {
    /// 1 to 6.
    pub level: u8,
    pub text: String,
    /// Byte offset of the heading line in the note text.
    pub offset: usize,
}
