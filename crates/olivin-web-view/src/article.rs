//! The article of a page, read out of its HTML: the reader view and the note that "Save page to vault" writes.
//! Contract: `docs/contracts.md`, "Web viewer: reader view, saving, ad blocking, history, and the rest for agents".
//!
//! The page gives its HTML as a whole (`document.documentElement.outerHTML`), or a plain request does on Linux. What
//! is here is only the read: a tolerant tree of the markup, the article's own container (a Readability-style scoring
//! by text, link density, tag and class), and its pieces as Markdown. No note is written and nothing is fetched.

use std::collections::HashMap;
use std::fmt::Write as _;

use url::Url;

/// The shortest text that still counts as an article, in characters.
pub const LEAST: usize = 200;

/// One piece of an article, in the order of the page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Block {
    Heading {
        level: u8,
        text: String,
    },
    Paragraph(String),
    /// A quotation, with the blocks it holds: text, lists, and quotations of their own.
    Quote(Vec<Block>),
    Item {
        depth: u8,
        marker: String,
        text: String,
    },
    /// A code block, and the language the page named for it.
    Code {
        text: String,
        language: Option<String>,
    },
    Picture {
        source: String,
        alt: String,
    },
    Table {
        head: Vec<String>,
        rows: Vec<Vec<String>>,
    },
}

impl Block {
    fn characters(&self) -> usize {
        match self {
            Self::Heading { text, .. } | Self::Paragraph(text) | Self::Item { text, .. } => text.chars().count(),
            Self::Quote(blocks) => blocks.iter().map(Self::characters).sum(),
            Self::Code { text, .. } => text.chars().count(),
            Self::Picture { alt, .. } => alt.chars().count(),
            Self::Table { head, rows } => {
                head.iter().chain(rows.iter().flatten()).map(|cell| cell.chars().count()).sum()
            }
        }
    }

    fn is_empty(&self) -> bool {
        match self {
            Self::Heading { text, .. } | Self::Paragraph(text) | Self::Item { text, .. } => text.trim().is_empty(),
            Self::Quote(blocks) => blocks.iter().all(Self::is_empty),
            Self::Code { text, .. } => text.trim().is_empty(),
            Self::Picture { .. } => false,
            Self::Table { head, rows } => head.is_empty() && rows.is_empty(),
        }
    }
}

/// The article of a page: what a reader shows, and what the note of "Save page to vault" holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Article {
    pub title: String,
    pub author: Option<String>,
    pub site: Option<String>,
    pub published: Option<String>,
    pub url: String,
    pub blocks: Vec<Block>,
}

impl Article {
    /// The article as Markdown, without properties.
    pub fn markdown(&self) -> String {
        markdown_blocks(&self.blocks, &|_| None)
    }

    /// The article as Markdown, with each picture replaced by what `picture` answers for its address: the markup the
    /// vault uses for a picture saved beside the note. A picture it answers nothing for keeps its address.
    pub fn markdown_with(&self, picture: &dyn Fn(&str) -> Option<String>) -> String {
        markdown_blocks(&self.blocks, picture)
    }

    /// The note "Save page to vault" writes: the properties `title`, `source`, `author`, `published`, `created`, then
    /// the Markdown of the article. A property the page does not tell is left out.
    pub fn note(&self, created: &str) -> String {
        self.note_with(created, &|_| None)
    }

    /// The note "Save page to vault" writes, with the pictures it took into the vault.
    pub fn note_with(&self, created: &str, picture: &dyn Fn(&str) -> Option<String>) -> String {
        let mut note = self.front(created);
        note.push_str(&self.markdown_with(picture));
        if !note.ends_with('\n') {
            note.push('\n');
        }
        note
    }

    /// The note "Save selection to vault" writes: the properties of the page's note, then the words the user picked,
    /// quoted line by line.
    pub fn selection_note(&self, selection: &str, created: &str) -> String {
        let mut note = self.front(created);
        quote(&mut note, selection);
        note
    }

    /// The properties of a note about this page: `title`, `source`, `author`, `published`, `created`, then a blank
    /// line. A property the page does not tell is left out.
    fn front(&self, created: &str) -> String {
        let mut note = String::from("---\n");
        let _ = writeln!(note, "title: {}", yaml(&self.title));
        let _ = writeln!(note, "source: {}", yaml(&self.url));
        if let Some(author) = &self.author {
            let _ = writeln!(note, "author: {}", yaml(author));
        }
        if let Some(published) = &self.published {
            let _ = writeln!(note, "published: {}", yaml(published));
        }
        let _ = writeln!(note, "created: {}", yaml(created));
        note.push_str("---\n\n");
        note
    }

    /// The article as the reader view shows it: its title as a heading, then who and where it is from, then its
    /// Markdown.
    pub fn reader_markdown(&self) -> String {
        let mut text = String::from("# ");
        escape_text(&mut text, &self.title);
        text.push('\n');
        let byline = self.byline();
        if !byline.is_empty() {
            text.push_str("\n*");
            escape_text(&mut text, &byline);
            text.push_str("*\n");
        }
        let markdown = self.markdown();
        if !markdown.trim().is_empty() {
            text.push('\n');
            text.push_str(&markdown);
            if !text.ends_with('\n') {
                text.push('\n');
            }
        }
        text
    }

    /// The characters of the article's text, for the shortest-article check.
    pub fn characters(&self) -> usize {
        self.blocks.iter().map(Block::characters).sum()
    }

    /// Who wrote the article, where it stands and when: the line under its title in the reader view. Empty parts are
    /// left out.
    pub fn byline(&self) -> String {
        [self.author.clone(), self.site.clone(), self.published.clone()]
            .into_iter()
            .flatten()
            .collect::<Vec<String>>()
            .join(" · ")
    }

    /// Only the words, for the reading view of a page that has no article of its own.
    pub fn text(&self) -> String {
        let mut text = String::new();
        push_block_text(&self.blocks, &mut text);
        text
    }
}

/// The words of `blocks`, one block after the other, without markup.
fn push_block_text(blocks: &[Block], text: &mut String) {
    for block in blocks {
        let line = match block {
            Block::Heading { text, .. } | Block::Paragraph(text) | Block::Item { text, .. } => text.clone(),
            Block::Quote(blocks) => {
                let mut quoted = String::new();
                push_block_text(blocks, &mut quoted);
                quoted
            }
            Block::Code { text, .. } => text.clone(),
            Block::Picture { alt, .. } => alt.clone(),
            Block::Table { head, rows } => {
                head.iter().chain(rows.iter().flatten()).cloned().collect::<Vec<String>>().join(" ")
            }
        };
        if line.trim().is_empty() {
            continue;
        }
        if !text.is_empty() {
            text.push_str("\n\n");
        }
        text.push_str(line.trim());
    }
}

/// The note "Save selection to vault" writes for a page that has no article: the title and address the page does
/// tell, then the words the user picked, quoted line by line.
pub fn quoted_note(title: &str, url: &str, selection: &str, created: &str) -> String {
    let title = match title.trim() {
        "" => url.to_owned(),
        title => title.to_owned(),
    };
    let page = Article { title, author: None, site: None, published: None, url: url.to_owned(), blocks: Vec::new() };
    let mut note = page.front(created);
    quote(&mut note, selection);
    note
}

/// Appends the words of a selection to the body of a note, each line quoted, an empty line as it is.
fn quote(note: &mut String, selection: &str) {
    for line in selection.lines() {
        let line = line.trim_end();
        if line.is_empty() {
            note.push('\n');
        } else {
            let _ = writeln!(note, "> {line}");
        }
    }
    if !note.ends_with('\n') {
        note.push('\n');
    }
}

/// Reads the article of `html`, at `url`. `None` when the page has no article: a list of links, an error, a search.
pub fn read(html: &str, url: &str) -> Option<Article> {
    let document = parse(html);
    let base = Url::parse(url).ok();
    let meta = meta_map(&document);
    let title = title_of(&document, &meta)?;
    let candidate = best_container(&document)?;
    let mut blocks = Vec::new();
    collect_blocks(candidate, 0, base.as_ref(), &mut blocks);
    blocks.retain(|block| !block.is_empty());
    if blocks.iter().map(Block::characters).sum::<usize>() < LEAST {
        return None;
    }
    if let Some(Block::Heading { level: 1, text }) = blocks.first()
        && text.eq_ignore_ascii_case(&title)
    {
        blocks.remove(0);
    }
    let site = meta
        .get("og:site_name")
        .filter(|name| !name.is_empty())
        .cloned()
        .or_else(|| base.as_ref().and_then(|base| base.host_str()).map(str::to_owned));
    let published = ["article:published_time", "datepublished", "citation_publication_date", "date", "pubdate"]
        .iter()
        .find_map(|key| meta.get(*key))
        .map(|date| date_of(date));
    let author = ["author", "article:author", "citation_author", "og:article:author"]
        .iter()
        .find_map(|key| meta.get(*key))
        .map(|author| collapse(author))
        .filter(|author| !author.is_empty());
    Some(Article { title, author, site, published, url: url.to_owned(), blocks })
}

fn date_of(text: &str) -> String {
    let text = text.trim();
    let head = text.get(..10).unwrap_or_default();
    let looks_like_a_day = head.len() == 10
        && head.as_bytes().iter().enumerate().all(|(index, byte)| match index {
            4 | 7 => *byte == b'-',
            _ => byte.is_ascii_digit(),
        });
    if looks_like_a_day { head.to_owned() } else { text.to_owned() }
}

fn title_of(document: &Element, meta: &HashMap<String, String>) -> Option<String> {
    for key in ["og:title", "twitter:title"] {
        if let Some(title) = meta.get(key).map(|title| collapse(title)).filter(|title| !title.is_empty()) {
            return Some(title);
        }
    }
    let mut title = String::new();
    if let Some(element) = find(document, "title")
        && let Some(text) = element.children.iter().find_map(|item| match item {
            Item::Text(text) => Some(text.clone()),
            Item::Element(_) => None,
        })
    {
        title = collapse(&text);
    }
    if title.is_empty()
        && let Some(heading) = find(document, "h1")
    {
        title = inline(heading, None);
    }
    if title.is_empty() {
        return None;
    }
    Some(strip_site_suffix(&title, meta.get("og:site_name")))
}

/// "The title | The site" is "The title": a page repeats its site in its title.
fn strip_site_suffix(title: &str, site: Option<&String>) -> String {
    let Some(site) = site.map(|site| site.trim()).filter(|site| !site.is_empty()) else {
        return title.to_owned();
    };
    for separator in [" | ", " - ", " — ", " · ", " – "] {
        if let Some(head) = title.strip_suffix(site).and_then(|head| head.strip_suffix(separator))
            && !head.trim().is_empty()
        {
            return head.trim().to_owned();
        }
    }
    title.to_owned()
}

/// The properties of the page's `meta` tags, by the name or property of the tag, in lowercase.
fn meta_map(document: &Element) -> HashMap<String, String> {
    let mut meta = HashMap::new();
    for element in walk(document) {
        if element.tag != "meta" {
            continue;
        }
        let Some(key) = element.attr("property").or_else(|| element.attr("name")) else { continue };
        let Some(content) = element.attr("content") else { continue };
        let key = key.to_ascii_lowercase();
        meta.entry(key).or_insert_with(|| content.to_owned());
    }
    meta
}

fn walk(element: &Element) -> Vec<&Element> {
    let mut elements = vec![element];
    let mut at = 0;
    while let Some(current) = elements.get(at) {
        let current: &Element = current;
        for item in &current.children {
            if let Item::Element(child) = item {
                elements.push(child);
            }
        }
        at += 1;
    }
    elements
}

fn find<'a>(element: &'a Element, tag: &str) -> Option<&'a Element> {
    walk(element).into_iter().find(|element| element.tag == tag)
}

/// The words that tell the article's own container.
const GOOD: [&str; 10] = ["article", "content", "post", "entry", "story", "main", "text", "body", "read", "page"];
/// The words that tell what stands beside the article.
const JUNK: [&str; 22] = [
    "comment",
    "sidebar",
    "share",
    "social",
    "related",
    "newsletter",
    "subscribe",
    "advert",
    "ads",
    "promo",
    "banner",
    "cookie",
    "footer",
    "header-nav",
    "menu",
    "popup",
    "modal",
    "sponsor",
    "outbrain",
    "taboola",
    "disqus",
    "nav",
];

fn names(element: &Element) -> String {
    let class = element.attr("class").unwrap_or_default();
    let id = element.attr("id").unwrap_or_default();
    format!("{class} {id}").to_ascii_lowercase()
}

fn hint(element: &Element) -> f64 {
    let names = names(element);
    if JUNK.iter().any(|word| names.contains(word)) {
        return -400.0;
    }
    if GOOD.iter().any(|word| names.contains(word)) { 120.0 } else { 0.0 }
}

fn is_junk(element: &Element) -> bool {
    let tag = element.tag.as_str();
    matches!(
        tag,
        "nav"
            | "aside"
            | "footer"
            | "form"
            | "button"
            | "select"
            | "textarea"
            | "script"
            | "style"
            | "noscript"
            | "template"
            | "svg"
            | "iframe"
            | "object"
            | "embed"
    ) || hint(element) <= -400.0
}

fn text_of(element: &Element) -> String {
    let mut text = String::new();
    for item in &element.children {
        match item {
            Item::Text(part) => text.push_str(part),
            Item::Element(child) => {
                if !matches!(child.tag.as_str(), "script" | "style" | "noscript" | "template" | "svg") {
                    text.push_str(&text_of(child));
                }
            }
        }
    }
    text
}

fn link_text_of(element: &Element) -> String {
    let mut text = String::new();
    for item in &element.children {
        if let Item::Element(child) = item {
            if child.tag == "a" {
                text.push_str(&text_of(child));
            } else {
                text.push_str(&link_text_of(child));
            }
        }
    }
    text
}

fn counted(text: &str) -> f64 {
    text.chars().filter(|character| !character.is_whitespace()).count() as f64
}

fn candidate_score(element: &Element) -> f64 {
    if is_junk(element) {
        return 0.0;
    }
    let text = counted(&text_of(element));
    if text < 140.0 {
        return 0.0;
    }
    let linked = counted(&link_text_of(element));
    let density = (linked / text).min(1.0);
    let tag = match element.tag.as_str() {
        "article" => 250.0,
        "main" => 120.0,
        "body" | "html" => -400.0,
        "p" => -120.0,
        _ => 0.0,
    };
    text * (1.0 - density) + tag + hint(element)
}

/// The element whose text is the article: the highest score, and never one with almost no text of its own.
fn best_container(document: &Element) -> Option<&Element> {
    let mut best: Option<(&Element, f64)> = None;
    for element in walk(document) {
        let score = candidate_score(element);
        if score > 0.0 && best.is_none_or(|(_, best)| score > best) {
            best = Some((element, score));
        }
    }
    best.map(|(element, _)| element).filter(|element| counted(&text_of(element)) >= LEAST as f64)
}

fn block_tag(tag: &str) -> bool {
    matches!(
        tag,
        "p" | "div"
            | "section"
            | "article"
            | "main"
            | "header"
            | "h1"
            | "h2"
            | "h3"
            | "h4"
            | "h5"
            | "h6"
            | "ul"
            | "ol"
            | "li"
            | "blockquote"
            | "pre"
            | "table"
            | "figure"
            | "dl"
            | "dd"
            | "dt"
    )
}

fn has_blocks(element: &Element) -> bool {
    element.children.iter().any(|item| match item {
        Item::Element(child) => block_tag(&child.tag) && !is_junk(child),
        Item::Text(_) => false,
    })
}

fn collect_blocks(element: &Element, depth: u8, base: Option<&Url>, out: &mut Vec<Block>) {
    for item in &element.children {
        match item {
            Item::Text(text) => {
                let paragraph = inline_text(text);
                if !paragraph.is_empty() {
                    out.push(Block::Paragraph(paragraph));
                }
            }
            Item::Element(child) => one_block(child, depth, base, out),
        }
    }
}

/// The text of the page as one line of Markdown, and nothing more.
fn inline_text(text: &str) -> String {
    let mut out = String::new();
    escape_text(&mut out, text);
    squeeze(&out)
}

fn one_block(element: &Element, depth: u8, base: Option<&Url>, out: &mut Vec<Block>) {
    if is_junk(element) {
        return;
    }
    match element.tag.as_str() {
        "br" | "hr" | "source" | "track" | "head" | "meta" | "link" => {}
        "h1" | "h2" | "h3" | "h4" | "h5" | "h6" => {
            let level = element.tag.get(1..).and_then(|level| level.parse().ok()).unwrap_or(2);
            let text = inline(element, base);
            if !text.is_empty() {
                out.push(Block::Heading { level, text });
            }
        }
        "p" => {
            let text = inline(element, base);
            if !text.is_empty() {
                out.push(Block::Paragraph(text));
            }
        }
        "blockquote" => {
            let mut inner = Vec::new();
            collect_blocks(element, depth, base, &mut inner);
            inner.retain(|block| !block.is_empty());
            if inner.is_empty() {
                let text = inline(element, base);
                if !text.is_empty() {
                    inner.push(Block::Paragraph(text));
                }
            }
            if !inner.is_empty() {
                out.push(Block::Quote(inner));
            }
        }
        "pre" => {
            let code = text_of(element);
            if !code.trim().is_empty() {
                out.push(Block::Code { text: code.trim_end().to_owned(), language: code_language(element) });
            }
        }
        "img" => {
            if let Some((source, alt)) = picture(element, base) {
                out.push(Block::Picture { source, alt });
            }
        }
        "figure" => {
            for item in &element.children {
                if let Item::Element(child) = item {
                    one_block(child, depth, base, out);
                }
            }
        }
        "ul" | "ol" => list(element, depth, base, out),
        "table" => table(element, base, out),
        _ => {
            if has_blocks(element) {
                collect_blocks(element, depth, base, out);
            } else {
                let text = inline(element, base);
                if !text.is_empty() {
                    out.push(Block::Paragraph(text));
                }
            }
        }
    }
}

fn list(element: &Element, depth: u8, base: Option<&Url>, out: &mut Vec<Block>) {
    let ordered = element.tag == "ol";
    let mut index = 1;
    for item in &element.children {
        let Item::Element(child) = item else { continue };
        if child.tag != "li" || is_junk(child) {
            continue;
        }
        let text = inline(child, base);
        let marker = if ordered { format!("{index}.") } else { "-".to_owned() };
        index += 1;
        if !text.is_empty() {
            out.push(Block::Item { depth, marker, text });
        }
        for nested in child.children.iter().filter_map(|item| match item {
            Item::Element(child) => Some(child),
            Item::Text(_) => None,
        }) {
            if nested.tag == "ul" || nested.tag == "ol" {
                list(nested, depth + 1, base, out);
            }
        }
    }
}

fn table(element: &Element, base: Option<&Url>, out: &mut Vec<Block>) {
    let mut rows: Vec<Vec<String>> = Vec::new();
    for row in walk(element) {
        if row.tag != "tr" {
            continue;
        }
        let cells: Vec<String> = row
            .children
            .iter()
            .filter_map(|item| match item {
                Item::Element(cell) if cell.tag == "td" || cell.tag == "th" => Some(escape_pipes(&inline(cell, base))),
                _ => None,
            })
            .collect();
        if !cells.is_empty() {
            rows.push(cells);
        }
    }
    let mut rows = rows.into_iter();
    let mut head = rows.next().unwrap_or_default();
    let mut rows: Vec<Vec<String>> = rows.collect();
    // A row that is short or long against the head is filled up or cut, since Markdown wants as many cells.
    let cells = head.len();
    for row in std::iter::once(&mut head).chain(rows.iter_mut()) {
        row.resize(cells, String::new());
    }
    out.push(Block::Table { head, rows });
}

/// The language a code block names, from `class="language-rust"` or `class="lang-rust"`.
fn code_language(element: &Element) -> Option<String> {
    let mut named = |class: &str| {
        class
            .split_whitespace()
            .find_map(|name| name.strip_prefix("language-").or_else(|| name.strip_prefix("lang-")))
            .map(str::to_owned)
    };
    element
        .attr("class")
        .and_then(&mut named)
        .or_else(|| find(element, "code").and_then(|code| code.attr("class")).and_then(&mut named))
}

fn picture(element: &Element, base: Option<&Url>) -> Option<(String, String)> {
    let alt = collapse(element.attr("alt").unwrap_or_default());
    for name in ["src", "data-src", "data-original", "data-lazy-src"] {
        if let Some(source) = element.attr(name).and_then(|source| picture_address(base, source)) {
            return Some((source, alt));
        }
    }
    for name in ["srcset", "data-srcset"] {
        let widest = element.attr(name).and_then(widest_of_set);
        if let Some(source) = widest.and_then(|source| picture_address(base, &source)) {
            return Some((source, alt));
        }
    }
    None
}

/// The address of a picture of the page: an address of the web, or the bytes of a `data:` picture.
fn picture_address(base: Option<&Url>, source: &str) -> Option<String> {
    let source = source.trim();
    if source.is_empty() {
        return None;
    }
    if source.starts_with("data:image/") {
        return Some(source.to_owned());
    }
    let address = match base {
        Some(base) => base.join(source).map(|url| url.to_string()).unwrap_or_else(|_| source.to_owned()),
        None => source.to_owned(),
    };
    (address.starts_with("http://") || address.starts_with("https://")).then_some(address)
}

/// The widest candidate of a `srcset`: the address written before `800w` or similar.
fn widest_of_set(set: &str) -> Option<String> {
    set.split(',')
        .filter_map(|candidate| {
            let mut parts = candidate.split_whitespace();
            let source = parts.next()?;
            let width =
                parts.next().and_then(|size| size.trim_end_matches(['w', 'x']).parse::<f64>().ok()).unwrap_or(0.);
            Some((width, source.to_owned()))
        })
        .max_by(|one, other| one.0.total_cmp(&other.0))
        .map(|(_, source)| source)
}

/// The text of `element` as Markdown, with the white space the page has around and inside its words.
fn inline(element: &Element, base: Option<&Url>) -> String {
    let mut out = String::new();
    inline_into(&mut out, element, base);
    squeeze(&out)
}

fn inline_into(out: &mut String, element: &Element, base: Option<&Url>) {
    for item in &element.children {
        match item {
            Item::Text(text) => escape_text(out, text),
            Item::Element(child) => match child.tag.as_str() {
                "script" | "style" | "template" | "noscript" | "svg" | "form" | "button" | "input" | "select"
                | "textarea" | "iframe" | "ul" | "ol" => {}
                "br" => out.push(BREAK),
                "strong" | "b" => wrap(out, "**", &inline(child, base)),
                "em" | "i" => wrap(out, "*", &inline(child, base)),
                "del" | "s" | "strike" => wrap(out, "~~", &inline(child, base)),
                "mark" => wrap(out, "==", &inline(child, base)),
                "sup" => wrap(out, "<sup>", &inline(child, base)),
                "sub" => wrap(out, "<sub>", &inline(child, base)),
                "code" | "kbd" | "samp" => code_span(out, &text_of(child)),
                "a" => qualification(out, child, base),
                "img" => inline_picture(out, child, base),
                _ => inline_into(out, child, base),
            },
        }
    }
}

/// A link: the words the page shows, and the address behind them.
fn qualification(out: &mut String, child: &Element, base: Option<&Url>) {
    let text = inline(child, base);
    match child.attr("href").and_then(|href| absolute(base, href)) {
        Some(href) if !text.trim().is_empty() => {
            let markup = format!("[{}]({})", text.trim(), link_address(&href));
            place(out, &text, markup);
        }
        _ => out.push_str(&text),
    }
}

/// A picture in the flow of a line: `![the words the page gives it](its address)`.
fn inline_picture(out: &mut String, child: &Element, base: Option<&Url>) {
    if let Some((source, alt)) = picture(child, base) {
        out.push_str(&picture_markup(&alt, &source));
    }
}

/// Wraps the words of a link or a picture: `[` and `]` in the words, and spaces and brackets in the address, would
/// end the link early.
fn escaped_alt(alt: &str) -> String {
    alt.replace('\\', "\\\\").replace('[', "\\[").replace(']', "\\]")
}

fn link_address(address: &str) -> String {
    address.replace(' ', "%20").replace('(', "%28").replace(')', "%29").replace('<', "%3C").replace('>', "%3E")
}

fn picture_markup(alt: &str, source: &str) -> String {
    format!("![{}]({})", escaped_alt(alt), link_address(source))
}

/// Wraps `text` in `marker`, the way `open` opens it, and puts the white space at the edges of the text outside.
fn wrap(out: &mut String, open: &str, text: &str) {
    let close = match open.strip_prefix('<').and_then(|tag| tag.strip_suffix('>')) {
        Some(tag) => format!("</{tag}>"),
        None => open.to_owned(),
    };
    let inner = text.trim();
    place(out, text, format!("{open}{inner}{close}"));
}

/// Puts `markup` where `text` stood, keeping the white space at the edges of the text around it.
fn place(out: &mut String, text: &str, markup: String) {
    let lead = text.starts_with(char::is_whitespace);
    let trail = text.ends_with(char::is_whitespace);
    if lead && !out.is_empty() {
        out.push(' ');
    }
    if text.trim().is_empty() {
        if (lead || trail) && !out.is_empty() {
            out.push(' ');
        }
        return;
    }
    out.push_str(&markup);
    if trail {
        out.push(' ');
    }
}

/// A word of code in a line: a backtick of its own, two when the word holds one.
fn code_span(out: &mut String, raw: &str) {
    let text = collapse(raw);
    if text.is_empty() {
        return;
    }
    let marker = if text.contains('`') { "``" } else { "`" };
    let padded = if text.contains('`') { format!(" {text} ") } else { text };
    place(out, raw, format!("{marker}{padded}{marker}"));
}

fn absolute(base: Option<&Url>, href: &str) -> Option<String> {
    let href = href.trim();
    if href.is_empty() || href.starts_with('#') || href.starts_with("javascript:") {
        return None;
    }
    let address = match base {
        Some(base) => base.join(href).ok()?.to_string(),
        None => href.to_owned(),
    };
    if address.starts_with("http://") || address.starts_with("https://") { Some(address) } else { None }
}

/// The text of the page as it reads: no emphasis, no link around a word, and nothing Markdown would read as markup.
fn escape_text(out: &mut String, text: &str) {
    for character in text.chars() {
        if matches!(character, '[' | ']' | '\\' | '*' | '_' | '`' | '<' | '$') {
            out.push('\\');
        }
        out.push(character);
    }
}

/// The text of a table cell: a `|` would end the cell.
fn escape_pipes(text: &str) -> String {
    text.replace('|', "\\|")
}

/// The mark of a line break of the page: a break that stays a break in Markdown.
const BREAK: char = '\u{0}';

/// The white space of the page, as Markdown reads it: one space where the page has any, and the breaks it has.
fn squeeze(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut space = false;
    for character in text.chars() {
        if character == BREAK {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push_str("  \n");
            space = false;
            continue;
        }
        if character.is_whitespace() {
            space = true;
            continue;
        }
        if space && !out.is_empty() {
            out.push(' ');
        }
        space = false;
        out.push(character);
    }
    out.trim().to_owned()
}

fn collapse(text: &str) -> String {
    text.split_whitespace().collect::<Vec<&str>>().join(" ")
}

/// One line of text of the page: what Markdown would take for a heading, a list or a quotation is escaped.
fn protect(line: &str) -> String {
    let mut chars = line.chars();
    let escaped = match chars.next() {
        Some(character @ ('#' | '-' | '+' | '*' | '>' | '=')) => !(character == '=' && line.starts_with("==")),
        Some(digit) if digit.is_ascii_digit() => {
            let digits: String = line.chars().take_while(char::is_ascii_digit).collect();
            let mut rest = line.chars().skip(digits.chars().count());
            let dot = rest.next();
            dot.is_some_and(|dot| dot == '.' || dot == ')') && rest.next().is_none_or(|next| next.is_whitespace())
        }
        _ => false,
    };
    if escaped { format!("\\{line}") } else { line.to_owned() }
}

fn markdown_blocks(blocks: &[Block], picture: &dyn Fn(&str) -> Option<String>) -> String {
    let mut out = String::new();
    push_blocks(&mut out, blocks, picture);
    out.trim_end().to_owned()
}

fn push_blocks(out: &mut String, blocks: &[Block], picture: &dyn Fn(&str) -> Option<String>) {
    for block in blocks {
        match block {
            Block::Heading { level, text } => {
                let hashes = "#".repeat(usize::from(*level).clamp(1, 6));
                for line in text.lines() {
                    let _ = writeln!(out, "{hashes} {}", protect(line));
                }
                out.push('\n');
            }
            Block::Paragraph(text) => {
                for line in text.lines() {
                    let _ = writeln!(out, "{}", protect(line));
                }
                out.push('\n');
            }
            Block::Quote(inner) => {
                let mut quoted = String::new();
                push_blocks(&mut quoted, inner, picture);
                for line in quoted.lines() {
                    if line.trim().is_empty() {
                        out.push_str(">\n");
                    } else {
                        let _ = writeln!(out, "> {line}");
                    }
                }
                out.push('\n');
            }
            Block::Item { depth, marker, text } => {
                let indentation = "  ".repeat(usize::from(*depth));
                let text = text.replace('\n', &format!("\n{indentation}  "));
                let _ = writeln!(out, "{indentation}{marker} {text}");
            }
            Block::Code { text, language } => {
                let fence = "`".repeat(fence_length(text));
                let _ = writeln!(out, "{fence}{}", language.as_deref().unwrap_or_default());
                let _ = writeln!(out, "{text}");
                let _ = writeln!(out, "{fence}");
                out.push('\n');
            }
            Block::Picture { source, alt } => {
                match picture(source) {
                    Some(markup) => out.push_str(&markup),
                    None => out.push_str(&picture_markup(alt, source)),
                }
                out.push_str("\n\n");
            }
            Block::Table { head, rows } => {
                if !head.is_empty() {
                    let _ = writeln!(out, "| {} |", head.join(" | "));
                    let _ = writeln!(out, "|{}", " --- |".repeat(head.len()));
                    for row in rows {
                        let _ = writeln!(out, "| {} |", row.join(" | "));
                    }
                    out.push('\n');
                }
            }
        }
    }
}

/// How many backticks a code block needs: one more than the longest run it holds, and never fewer than three.
fn fence_length(code: &str) -> usize {
    let mut longest = 0;
    let mut run = 0;
    for character in code.chars() {
        if character == '`' {
            run += 1;
            longest = longest.max(run);
        } else {
            run = 0;
        }
    }
    (longest + 1).max(3)
}

/// A property value of the front matter: plain when it reads plain, quoted when it does not.
fn yaml(text: &str) -> String {
    let text = text.trim();
    let plain = !text.is_empty()
        && !text
            .starts_with(['#', '-', '?', ':', '&', '*', '!', '|', '>', '%', '@', '`', '"', '\'', '[', ']', '{', '}'])
        && !text.contains(['#', '"', '\'', '\n', '\t', '[', ']', '{', '}'])
        && !text.contains(": ")
        && !text.ends_with(':')
        && !text.ends_with(' ');
    if plain {
        return text.to_owned();
    }
    let mut quoted = String::from("\"");
    for character in text.chars() {
        if character == '"' || character == '\\' {
            quoted.push('\\');
        }
        if character == '\n' {
            quoted.push_str("\\n");
            continue;
        }
        quoted.push(character);
    }
    quoted.push('"');
    quoted
}

/// One element of the markup, and the text and elements in it.
#[derive(Clone, Debug, Default)]
struct Element {
    tag: String,
    attrs: Vec<(String, String)>,
    children: Vec<Item>,
}

impl Element {
    fn new(tag: &str) -> Self {
        Self { tag: tag.to_owned(), attrs: Vec::new(), children: Vec::new() }
    }

    fn attr(&self, name: &str) -> Option<&str> {
        self.attrs.iter().find(|(attr, _)| attr == name).map(|(_, value)| value.as_str())
    }
}

#[derive(Clone, Debug)]
enum Item {
    Element(Element),
    Text(String),
}

const VOID: [&str; 14] =
    ["area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track", "wbr", "param"];
const RAW: [&str; 5] = ["script", "style", "textarea", "title", "noscript"];

fn parse(html: &str) -> Element {
    let bytes = html.as_bytes();
    let mut stack = vec![Element::new("#document")];
    let mut at = 0;
    let mut text_at = 0;
    while let Some(open) = find_bytes(bytes, at, b"<") {
        if open > text_at {
            push_text(&mut stack, &decode(text_at_of(html, text_at, open)));
        }
        let rest = text_at_of(html, open, html.len());
        if rest.starts_with("<!--") {
            at = find_bytes(bytes, open, b"-->").map_or(bytes.len(), |end| end + 3);
            text_at = at;
            continue;
        }
        if rest.starts_with("<!") || rest.starts_with("<?") {
            at = find_bytes(bytes, open, b">").map_or(bytes.len(), |end| end + 1);
            text_at = at;
            continue;
        }
        if rest.starts_with("</") {
            let end = find_bytes(bytes, open, b">").map_or(bytes.len(), |end| end + 1);
            let name = text_at_of(html, open + 2, end.saturating_sub(1)).trim().to_ascii_lowercase();
            close(&mut stack, &name);
            at = end;
            text_at = at;
            continue;
        }
        let Some(end) = tag_end(bytes, open + 1) else { break };
        let (tag, attrs, closed) = read_tag(text_at_of(html, open + 1, end));
        if RAW.contains(&tag.as_str()) {
            let needle = format!("</{tag}");
            let stop = find_ignore_case(bytes, end + 1, needle.as_bytes()).unwrap_or(bytes.len());
            if tag == "title" {
                let text = decode(text_at_of(html, end + 1, stop));
                let element = Element { tag: tag.clone(), attrs, children: vec![Item::Text(text)] };
                push_element(&mut stack, element);
            }
            at = find_bytes(bytes, stop, b">").map_or(bytes.len(), |close| close + 1);
            text_at = at;
            continue;
        }
        if tag.is_empty() {
            at = end + 1;
            text_at = at;
            continue;
        }
        let element = Element { tag: tag.clone(), attrs, children: Vec::new() };
        if closed || VOID.contains(&tag.as_str()) {
            push_element(&mut stack, element);
        } else {
            stack.push(element);
        }
        at = end + 1;
        text_at = at;
    }
    if html.len() > text_at {
        push_text(&mut stack, &decode(text_at_of(html, text_at, html.len())));
    }
    while stack.len() > 1 {
        close(&mut stack, "");
    }
    stack.pop().unwrap_or_else(|| Element::new("#document"))
}

fn push_element(stack: &mut [Element], element: Element) {
    if let Some(parent) = stack.last_mut() {
        parent.children.push(Item::Element(element));
    }
}

fn push_text(stack: &mut [Element], text: &str) {
    let Some(parent) = stack.last_mut() else { return };
    if text.is_empty() {
        return;
    }
    match parent.children.last_mut() {
        Some(Item::Text(last)) => last.push_str(text),
        _ => parent.children.push(Item::Text(text.to_owned())),
    }
}

fn close(stack: &mut Vec<Element>, name: &str) {
    if stack.len() < 2 {
        return;
    }
    if !name.is_empty() && !stack.iter().any(|element| element.tag == name) {
        return;
    }
    while stack.len() > 1 {
        let Some(element) = stack.pop() else { return };
        let done = name.is_empty() || element.tag == name;
        push_element(stack, element);
        if done {
            return;
        }
    }
}

fn text_at_of(html: &str, from: usize, to: usize) -> &str {
    html.get(from..to).unwrap_or_default()
}

fn find_bytes(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    let rest = haystack.get(from..)?;
    if needle.is_empty() || needle.len() > rest.len() {
        return None;
    }
    rest.windows(needle.len()).position(|window| window == needle).map(|found| found + from)
}

fn find_ignore_case(haystack: &[u8], from: usize, needle: &[u8]) -> Option<usize> {
    let rest = haystack.get(from..)?;
    if needle.is_empty() || needle.len() > rest.len() {
        return None;
    }
    rest.windows(needle.len()).position(|window| window.eq_ignore_ascii_case(needle)).map(|found| found + from)
}

fn tag_end(bytes: &[u8], from: usize) -> Option<usize> {
    let mut quote = None;
    let mut at = from;
    while let Some(byte) = bytes.get(at) {
        match (quote, *byte) {
            (None, b'"') | (None, b'\'') => quote = Some(*byte),
            (Some(open), byte) if byte == open => quote = None,
            (None, b'>') => return Some(at),
            _ => {}
        }
        at += 1;
    }
    None
}

fn read_tag(inner: &str) -> (String, Vec<(String, String)>, bool) {
    let closed = inner.trim_end().ends_with('/');
    let name_end = inner.find(|character: char| character.is_whitespace() || character == '/').unwrap_or(inner.len());
    let tag = inner.get(..name_end).unwrap_or_default().trim().to_ascii_lowercase();
    let mut attrs = Vec::new();
    let mut rest = inner.get(name_end..).unwrap_or_default();
    loop {
        let before = rest.len();
        rest = rest.trim_start();
        if rest.is_empty() || rest == "/" {
            break;
        }
        let name_end = rest.find(|character: char| character.is_whitespace() || character == '=' || character == '/');
        let name_end = name_end.unwrap_or(rest.len());
        let name = rest.get(..name_end).unwrap_or_default().to_ascii_lowercase();
        rest = rest.get(name_end..).unwrap_or_default();
        let mut value = String::new();
        if let Some(after) = rest.strip_prefix('=') {
            let after = after.trim_start();
            let quote = after.chars().next().filter(|character| matches!(character, '"' | '\''));
            match quote {
                Some(quote) => {
                    let body = after.get(1..).unwrap_or_default();
                    let end = body.find(quote).unwrap_or(body.len());
                    value = body.get(..end).unwrap_or_default().to_owned();
                    rest = body.get(end..).unwrap_or_default().get(quote.len_utf8()..).unwrap_or_default();
                }
                None => {
                    let end = after.find(char::is_whitespace).unwrap_or(after.len());
                    value = after.get(..end).unwrap_or_default().to_owned();
                    rest = after.get(end..).unwrap_or_default();
                }
            }
        }
        if !name.is_empty() {
            attrs.push((name, decode(&value)));
        }
        if rest.len() == before {
            break;
        }
    }
    (tag, attrs, closed)
}

fn decode(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(and) = rest.find('&') {
        out.push_str(rest.get(..and).unwrap_or_default());
        let tail = rest.get(and..).unwrap_or_default();
        let semicolon = match tail.get(1..).and_then(|tail| tail.find(';')) {
            Some(found) if found <= 10 => found + 1,
            _ => {
                out.push('&');
                rest = tail.get(1..).unwrap_or_default();
                continue;
            }
        };
        let entity = tail.get(1..semicolon).unwrap_or_default();
        let decoded = match entity {
            "amp" => Some('&'),
            "lt" => Some('<'),
            "gt" => Some('>'),
            "quot" => Some('"'),
            "apos" | "#39" => Some('\''),
            "nbsp" => Some(' '),
            "hellip" => Some('…'),
            "mdash" => Some('—'),
            "ndash" => Some('–'),
            "rsquo" | "#8217" => Some('’'),
            "lsquo" | "#8216" => Some('‘'),
            "ldquo" | "#8220" => Some('“'),
            "rdquo" | "#8221" => Some('”'),
            "copy" => Some('©'),
            "reg" => Some('®'),
            "trade" => Some('™'),
            _ => None,
        };
        let decoded = decoded.or_else(|| {
            let number = entity.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)
        });
        match decoded {
            Some(character) => {
                out.push(character);
                rest = tail.get(semicolon + 1..).unwrap_or_default();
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
