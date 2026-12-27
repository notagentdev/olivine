//! PDF link fragments and clipboard text. No document access or script evaluation.

use std::fmt::{self, Write};

use olivin_core::VaultPath;

use crate::Destination;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fragment {
    /// One-based, unlike `Destination::page`.
    pub page: Option<usize>,
    pub selection: Option<[usize; 4]>,
    pub annotation: Option<u32>,
    pub height: Option<u32>,
    pub color: Option<String>,
    pub rect: Option<[f32; 4]>,
    /// Left, top (page points), zoom factor. Empty cells leave that axis or zoom unspecified.
    pub offset: Option<[Option<f32>; 3]>,
    pub other: Vec<(String, String)>,
    /// Preserves parameter order and the optional `#`. Leave at default for new links.
    pub format: FragmentFormat,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct FragmentFormat {
    hash: bool,
    bare_annotation: bool,
    order: Vec<Field>,
}

#[derive(Clone, Debug, PartialEq)]
enum Field {
    Known(String),
    Other { bare: bool },
}

fn tuple<T, const N: usize>(value: &str, parse: impl Fn(&str) -> Option<T>) -> Option<[T; N]> {
    let mut parts = value.split(',');
    let values = parts.by_ref().take(N).map(parse).collect::<Option<Vec<_>>>()?;
    parts.next().is_none().then_some(values)?.try_into().ok()
}

fn finite(value: &str) -> Option<f32> {
    value.parse::<f32>().ok().filter(|v| v.is_finite())
}

impl Fragment {
    /// Accept either a note heading or a fragment including `#`. The first valid occurrence wins;
    /// unsupported, malformed and repeated parameters remain in place without blocking a page jump.
    pub fn parse(input: &str) -> Self {
        let mut fragment = Self::default();
        fragment.format.hash = input.starts_with('#');
        let body = input.strip_prefix('#').unwrap_or(input);
        if !body.is_empty() {
            for part in body.split('&') {
                let (key, value) = part.split_once('=').unwrap_or((part, ""));
                let field = match fragment.set(key, value) {
                    Some(()) => Field::Known(key.into()),
                    None => {
                        fragment.other.push((key.into(), value.into()));
                        Field::Other { bare: !part.contains('=') }
                    }
                };
                fragment.format.order.push(field);
            }
        }
        fragment
    }

    fn set(&mut self, key: &str, value: &str) -> Option<()> {
        match key {
            "page" if self.page.is_none() => self.page = Some(value.parse().ok().filter(|n| *n > 0)?),
            "selection" if self.selection.is_none() => self.selection = Some(tuple(value, |n| n.parse().ok())?),
            "annotation" if self.annotation.is_none() => {
                self.annotation = Some(value.strip_suffix('R').unwrap_or(value).parse().ok()?);
                self.format.bare_annotation = !value.ends_with('R');
            }
            "height" if self.height.is_none() => self.height = Some(value.parse().ok().filter(|n| *n > 0)?),
            "color" if self.color.is_none() && !value.is_empty() => self.color = Some(value.into()),
            "rect" if self.rect.is_none() => self.rect = Some(tuple(value, finite)?),
            "offset" if self.offset.is_none() => {
                self.offset = Some(tuple(value, |n| if n.is_empty() { Some(None) } else { finite(n).map(Some) })?);
            }
            _ => return None,
        }
        Some(())
    }

    pub fn destination(&self) -> Option<Destination> {
        let [left, top, zoom] = self.offset.unwrap_or_default();
        Some(Destination { page: self.page?.checked_sub(1)?, left, top, zoom })
    }

    /// Use the registered spelling, or the default for an absent or unknown name.
    pub fn highlight_color<'a>(&self, palette: &'a [String], default: &'a str) -> &'a str {
        let Some(name) = &self.color else { return default };
        palette.iter().find(|color| color.eq_ignore_ascii_case(name)).map_or(default, String::as_str)
    }

    /// `alias` is empty to omit the display text. A plain page, selection, annotation and section
    /// all use the same target formatter. Use `embed` for the live or cropped form.
    pub fn link(&self, file: &VaultPath, alias: &str, use_wikilinks: bool) -> String {
        let fragment = self.to_string();
        let body = fragment.strip_prefix('#').unwrap_or(&fragment);
        let hash = if body.is_empty() { "" } else { "#" };
        let alias = alias.replace(['\n', '\r'], " ");
        // Some names cannot be represented in the vault's Wiki syntax.
        if use_wikilinks
            && !file.as_str().contains(['#', '|', '[', ']', '\n', '\r'])
            && !body.contains(['|', '[', ']', '\n', '\r'])
            && !alias.contains(['[', ']'])
        {
            let bar = if alias.is_empty() { "" } else { "|" };
            format!("[[{file}{hash}{body}{bar}{alias}]]")
        } else {
            let alias = alias.replace('\\', "\\\\").replace('[', "\\[").replace(']', "\\]");
            format!("[{alias}]({}{hash}{})", escape(file.as_str(), true), escape(body, false))
        }
    }

    pub fn embed(&self, file: &VaultPath, use_wikilinks: bool) -> String {
        format!("!{}", self.link(file, "", use_wikilinks))
    }
}

impl From<&Destination> for Fragment {
    fn from(dest: &Destination) -> Self {
        let offset = [dest.left, dest.top, dest.zoom];
        Self {
            page: dest.page.checked_add(1),
            offset: offset.iter().any(Option::is_some).then_some(offset),
            ..Self::default()
        }
    }
}

impl fmt::Display for Fragment {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        if self.format.hash {
            f.write_str("#")?;
        }
        let mut fields = [
            ("page", self.page.map(|n| n.to_string())),
            ("selection", self.selection.map(|[a, b, c, d]| format!("{a},{b},{c},{d}"))),
            (
                "annotation",
                self.annotation.map(|n| if self.format.bare_annotation { n.to_string() } else { format!("{n}R") }),
            ),
            ("height", self.height.map(|n| n.to_string())),
            ("color", self.color.clone()),
            ("rect", self.rect.map(|[a, b, c, d]| format!("{a},{b},{c},{d}"))),
            (
                "offset",
                self.offset.map(|values| values.map(|v| v.map(|n| n.to_string()).unwrap_or_default()).join(",")),
            ),
        ];
        let mut separator = "";
        let mut emit = |key: &str, value: &str, bare: bool| {
            let equals = if bare && value.is_empty() { "" } else { "=" };
            write!(f, "{separator}{key}{equals}{value}")?;
            separator = "&";
            Ok::<(), std::fmt::Error>(())
        };
        let mut other = self.other.iter();
        for field in &self.format.order {
            match field {
                Field::Known(name) => {
                    if let Some((key, value)) = fields.iter_mut().find(|(k, _)| *k == name)
                        && let Some(value) = value.take()
                    {
                        emit(key, &value, false)?;
                    }
                }
                Field::Other { bare } => {
                    if let Some((key, value)) = other.next() {
                        emit(key, value, *bare)?;
                    }
                }
            }
        }
        for (key, value) in fields {
            if let Some(value) = value {
                emit(key, &value, false)?;
            }
        }
        for (key, value) in other {
            emit(key, value, false)?;
        }
        Ok(())
    }
}

/// Whether a link goes out of the vault: `http`, `https` or `mailto`.
pub fn is_address(target: &str) -> bool {
    target
        .split_once(':')
        .is_some_and(|(scheme, _)| ["http", "https", "mailto"].iter().any(|s| s.eq_ignore_ascii_case(scheme)))
}

/// The file and fragment of a copied link: `[[file#page=2|alias]]`, `![[…]]` or `[alias](file#page=2)`, as `link`
/// writes them. The path of a Markdown link is percent-decoded; the fragment is taken as written.
pub fn parse_link(text: &str) -> Option<(String, Fragment)> {
    let text = text.trim();
    let text = text.strip_prefix('!').unwrap_or(text);
    if is_address(text) && !text.contains(char::is_whitespace) {
        return Some((text.to_owned(), Fragment::default()));
    }
    let (target, markdown) = if let Some(inner) = text.strip_prefix("[[").and_then(|t| t.strip_suffix("]]")) {
        (inner.split_once('|').map_or(inner, |(target, _)| target), false)
    } else {
        let start = text.rfind("](")?;
        let target = text.get(start + 2..)?.strip_suffix(')')?;
        (target, true)
    };
    if is_address(target) {
        return Some((target.to_owned(), Fragment::default()));
    }
    let (file, fragment) = target.split_once('#').unwrap_or((target, ""));
    let file = if markdown { percent_decode(file)? } else { file.to_owned() };
    (!file.is_empty()).then(|| (file, Fragment::parse(fragment)))
}

fn percent_decode(input: &str) -> Option<String> {
    let mut bytes = Vec::new();
    let mut rest = input.bytes();
    while let Some(byte) = rest.next() {
        if byte == b'%' {
            let pair = [rest.next()?, rest.next()?];
            bytes.push(u8::from_str_radix(std::str::from_utf8(&pair).ok()?, 16).ok()?);
        } else {
            bytes.push(byte);
        }
    }
    String::from_utf8(bytes).ok()
}

/// A path as the destination of a Markdown link holds it.
pub fn escape_path(path: &str) -> String {
    escape(path, true)
}

// The Markdown parser percent-decodes paths, but passes headings through unchanged.
fn escape(input: &str, path: bool) -> String {
    let mut out = String::new();
    for ch in input.chars() {
        if ch.is_control() || " ()<>[]#:\\?".contains(ch) || (path && ch == '%') {
            for byte in ch.encode_utf8(&mut [0; 4]).bytes() {
                let _ = write!(out, "%{byte:02X}");
            }
        } else {
            out.push(ch);
        }
    }
    out
}

/// Inputs to the copy action chosen by the caller (menu, palette, key, drag or automatic copy).
#[derive(Clone, Debug)]
pub struct CopyText<'a> {
    pub file: &'a VaultPath,
    pub fragment: &'a Fragment,
    pub page_label: Option<&'a str>,
    pub text: &'a str,
    pub use_wikilinks: bool,
}

impl CopyText<'_> {
    pub fn alias(&self) -> String {
        let file = self.file.stem();
        self.fragment.page.map_or_else(|| file.to_owned(), |page| format!("{file}, page {page}"))
    }

    pub fn link(&self) -> String {
        self.fragment.link(self.file, &self.alias(), self.use_wikilinks)
    }

    pub fn quote(&self) -> String {
        let mut result = String::new();
        for line in self.text.lines() {
            let _ = writeln!(result, "> {line}");
        }
        if !result.is_empty() {
            result.push('\n');
        }
        result.push_str(&self.link());
        result
    }

    /// Expand each template once. An empty display template suppresses the alias; `None` uses the
    /// default. Unknown expressions remain literal, including any inside PDF text or page labels.
    pub fn render(&self, template: &str, display: Option<&str>) -> String {
        let page = self.fragment.page.map(|n| n.to_string()).unwrap_or_default();
        let expand = |mut input: &str, alias: &str| {
            let mut out = String::new();
            while let Some((before, rest)) = input.split_once("{{") {
                let Some((key, after)) = rest.split_once("}}") else { break };
                out.push_str(before);
                match key {
                    "file" => out.push_str(self.file.stem()),
                    "page" => out.push_str(&page),
                    "pageLabel" => out.push_str(self.page_label.unwrap_or(&page)),
                    "text" => out.push_str(self.text),
                    "link" => out.push_str(&self.fragment.link(self.file, alias, self.use_wikilinks)),
                    "color" => out.push_str(self.fragment.color.as_deref().unwrap_or_default()),
                    "alias" => out.push_str(alias),
                    _ => {
                        let _ = write!(out, "{{{{{key}}}}}");
                    }
                }
                input = after;
            }
            out.push_str(input);
            out
        };
        let mut alias = self.alias();
        if let Some(display) = display {
            alias = expand(display, &alias);
        }
        expand(template, &alias)
    }
}

#[cfg(test)]
mod links_tests {
    use super::*;

    #[test]
    fn a_copied_pdf_link_is_parsed_in_both_forms() {
        let file = VaultPath::new("A folder/Pa per.pdf").unwrap();
        let fragment = Fragment { page: Some(3), selection: Some([1, 0, 2, 4]), ..Default::default() };
        for wiki in [true, false] {
            let link = fragment.link(&file, "Pa per, page 3", wiki);
            let (path, parsed) = parse_link(&link).unwrap();
            assert_eq!((path.as_str(), parsed.page, parsed.selection), (file.as_str(), Some(3), fragment.selection));
            assert_eq!(parse_link(&format!("!{link}")).map(|(_, f)| f.page), Some(Some(3)));
        }
        assert_eq!(parse_link("[[Other.pdf]]").map(|(path, f)| (path, f.page)), Some(("Other.pdf".into(), None)));
        assert_eq!(parse_link("plain text"), None);
        assert_eq!(parse_link("[a](%ZZ)"), None);
    }

    #[test]
    fn passage_link_and_quote_in_both_forms() {
        let file = VaultPath::new("Paper.pdf").unwrap();
        let fragment = Fragment::parse("page=1&selection=32,0,32,14");
        assert_eq!(fragment.selection, Some([32, 0, 32, 14]));
        let mut copy =
            CopyText { file: &file, fragment: &fragment, text: "One\r\ntwo", page_label: None, use_wikilinks: true };
        let wiki = "[[Paper.pdf#page=1&selection=32,0,32,14|Paper, page 1]]";
        assert_eq!(copy.link(), wiki);
        assert_eq!(copy.quote(), format!("> One\n> two\n\n{wiki}"));
        copy.use_wikilinks = false;
        let md = "[Paper, page 1](Paper.pdf#page=1&selection=32,0,32,14)";
        assert_eq!(copy.link(), md);
        assert_eq!(copy.quote(), format!("> One\n> two\n\n{md}"));
    }

    #[test]
    fn embeds_with_page_height_or_crop() {
        let file = VaultPath::new("Paper.pdf").unwrap();
        for suffix in ["", "#page=3", "#height=400", "#page=3&height=400", "#page=3&rect=-1,2.5,50,70"] {
            let fragment = Fragment::parse(suffix);
            assert_eq!(fragment.embed(&file, true), format!("![[Paper.pdf{suffix}]]"));
            assert_eq!(fragment.embed(&file, false), format!("![](Paper.pdf{suffix})"));
        }
        assert_eq!(Fragment::parse("height=400").height, Some(400));
        assert_eq!(Fragment::parse("rect=-1,2.5,50,70").rect, Some([-1., 2.5, 50., 70.]));
    }

    #[test]
    fn ordered_unknown_and_duplicate_fields_survive_edits() {
        let mark = Fragment::parse("#page=1&annotation=123R");
        assert_eq!(mark.annotation, Some(123));
        assert_eq!(mark.to_string(), "#page=1&annotation=123R");
        let raw = "#x=a=b&annotation=42&flag&page=2&color=RED&x=&page=9";
        let mut fragment = Fragment::parse(raw);
        assert_eq!(fragment.to_string(), raw);
        assert_eq!(fragment.annotation, Some(42));
        assert_eq!(fragment.page, Some(2));
        assert_eq!(fragment.other.len(), 4);
        assert_eq!(fragment.highlight_color(&["red".into()], "yellow"), "red");
        fragment.color = None;
        fragment.page = Some(5);
        fragment.height = Some(100);
        assert_eq!(fragment.highlight_color(&[], "yellow"), "yellow");
        assert_eq!(fragment.to_string(), "#x=a=b&annotation=42&flag&page=5&x=&page=9&height=100");
        fragment.other[0].1 = "edited".into();
        fragment.other.push(("extra".into(), "new".into()));
        assert_eq!(fragment.to_string(), "#x=edited&annotation=42&flag&page=5&x=&page=9&height=100&extra=new");
    }

    #[test]
    fn bad_fields_do_not_prevent_a_page_jump() {
        let raw = "selection=1,2,3&page=7&rect=1,NaN,2,3&offset=0,inf,2&annotation=-1&height=0";
        let fragment = Fragment::parse(raw);
        assert_eq!(fragment.to_string(), raw);
        assert_eq!(fragment.destination().unwrap().page, 6);
        assert!(fragment.selection.is_none() && fragment.rect.is_none() && fragment.offset.is_none());
        assert!(fragment.annotation.is_none() && fragment.height.is_none());
        assert!(Fragment::parse("page=0").destination().is_none());
        assert!(Fragment::parse("selection=1,2,3,4,5").selection.is_none());
    }

    #[test]
    fn section_and_view_links_restore_destinations() {
        let file = VaultPath::new("Books/A (2).pdf").unwrap();
        let mut dest = Destination { page: 1, left: None, top: Some(23.5), zoom: None };
        let section = Fragment::from(&dest);
        assert_eq!(section.link(&file, "Intro", true), "[[Books/A (2).pdf#page=2&offset=,23.5,|Intro]]");
        assert_eq!(Fragment::parse(&section.to_string()).destination(), Some(dest.clone()));
        dest.left = Some(15.);
        dest.zoom = Some(1.25);
        let view = Fragment::from(&dest);
        assert_eq!(view.link(&file, "Intro", false), "[Intro](Books/A%20%282%29.pdf#page=2&offset=15,23.5,1.25)");
        assert_eq!(Fragment::parse(&view.to_string()).destination(), Some(dest));
    }

    #[test]
    fn templates_expand_once_and_allow_no_alias_or_selection() {
        let file = VaultPath::new("Books/Paper.pdf").unwrap();
        let fragment = Fragment::parse("page=4&annotation=1&color=red");
        let mut copy = CopyText {
            file: &file,
            fragment: &fragment,
            text: "{{link}}",
            page_label: Some("iv"),
            use_wikilinks: true,
        };
        assert_eq!(
            copy.render("{{alias}} {{color}} {{text}} {{link}} {{1+2}}", Some("{{file}} {{pageLabel}}/{{page}}")),
            "Paper iv/4 red {{link}} [[Books/Paper.pdf#page=4&annotation=1&color=red|Paper iv/4]] {{1+2}}"
        );
        let page = Fragment::parse("page=4");
        copy.fragment = &page;
        copy.text = "";
        copy.page_label = None;
        assert_eq!(copy.render("{{pageLabel}} {{link}}", Some("")), "4 [[Books/Paper.pdf#page=4]]");
        assert_eq!(copy.render("{{link}}", None), "[[Books/Paper.pdf#page=4|Paper, page 4]]");
    }
}
