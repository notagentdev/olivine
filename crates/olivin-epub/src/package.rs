use super::{Book, Chapter, EpubError, TocItem, decode};
use percent_encoding::{NON_ALPHANUMERIC, utf8_percent_encode};
use roxmltree::{Document, Node};
use std::collections::HashMap;
use url::Url;

type Files = HashMap<String, Vec<u8>>;

fn text<'a>(files: &'a Files, path: &str) -> Result<&'a str, EpubError> {
    files.get(&decode(path)).and_then(|b| std::str::from_utf8(b).ok()).ok_or_else(|| EpubError::Missing(path.into()))
}

fn label(node: Node<'_, '_>) -> String {
    node.descendants()
        .filter(Node::is_text)
        .filter_map(|n| n.text())
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

fn path(url: &Url) -> &str {
    url.path().trim_start_matches('/')
}

fn resolve(base: &Url, href: &str) -> Option<Url> {
    let url = base.join(href).ok()?;
    (url.origin() == base.origin()).then_some(url)
}

pub(super) fn read(files: Files) -> Result<Book, EpubError> {
    if let Some(encryption) = files.get("META-INF/encryption.xml") {
        let xml = std::str::from_utf8(encryption).map_err(|_| EpubError::Encrypted)?;
        let doc = Document::parse(xml).map_err(|_| EpubError::Encrypted)?;
        for data in doc.descendants().filter(|n| n.has_tag_name("EncryptedData")) {
            // Obfuscated embedded fonts don't prevent reading the book in the app font.
            if !data.descendants().any(|n| {
                matches!(
                    n.attribute("Algorithm"),
                    Some("http://www.idpf.org/2008/embedding" | "http://ns.adobe.com/pdf/enc#RC")
                )
            }) {
                return Err(EpubError::Encrypted);
            }
        }
    }
    let container = Document::parse(text(&files, "META-INF/container.xml")?)?;
    let root = container
        .descendants()
        .find(|n| n.has_tag_name("rootfile"))
        .and_then(|n| n.attribute("full-path"))
        .ok_or(EpubError::Invalid("no package"))?;
    let base = Url::parse("https://epub.invalid/")
        .ok()
        .and_then(|u| resolve(&u, root))
        .ok_or(EpubError::Invalid("bad package path"))?;
    let opf = Document::parse(text(&files, path(&base))?)?;
    let field = |name: &str| opf.descendants().find(|n| n.has_tag_name(name)).map(label).unwrap_or_default();
    let mut manifest = HashMap::new();
    let mut nav = None;
    let mut ncx = None;
    for item in opf.descendants().filter(|n| n.has_tag_name("item")) {
        let (Some(id), Some(url)) = (item.attribute("id"), item.attribute("href").and_then(|h| resolve(&base, h)))
        else {
            continue;
        };
        if item.attribute("properties").is_some_and(|s| s.split_whitespace().any(|v| v == "nav")) {
            nav = Some(url.clone());
        }
        if item.attribute("media-type") == Some("application/x-dtbncx+xml") {
            ncx = Some(url.clone());
        }
        manifest.insert(id, url);
    }
    let spine = opf.descendants().find(|n| n.has_tag_name("spine")).ok_or(EpubError::Invalid("no spine"))?;
    let urls = spine
        .children()
        .filter(|n| n.has_tag_name("itemref"))
        .map(|n| n.attribute("idref").and_then(|id| manifest.get(id)).ok_or(EpubError::Invalid("unknown chapter")))
        .collect::<Result<Vec<_>, _>>()?;
    if urls.is_empty() {
        return Err(EpubError::Invalid("empty spine"));
    }
    let ids = urls.iter().enumerate().map(|(i, u)| (path(u), i)).collect::<HashMap<_, _>>();
    let mut toc = Vec::new();
    let index = nav.as_ref().or_else(|| spine.attribute("toc").and_then(|id| manifest.get(id))).or(ncx.as_ref());
    if let Some(url) = index {
        let doc = Document::parse(text(&files, path(url))?)?;
        let root = doc
            .descendants()
            .find(|n| {
                n.has_tag_name("navMap")
                    || (n.has_tag_name("nav")
                        && n.attributes()
                            .any(|a| a.name() == "type" && a.value().split_whitespace().any(|s| s == "toc")))
            })
            .or_else(|| doc.descendants().find(|n| n.has_tag_name("nav")))
            .ok_or(EpubError::Invalid("no table of contents"))?;
        for n in root.descendants() {
            let (href, title) = if n.has_tag_name("a") {
                (n.attribute("href"), label(n))
            } else if n.has_tag_name("navPoint") {
                (
                    n.children().find(|c| c.has_tag_name("content")).and_then(|c| c.attribute("src")),
                    n.children().find(|c| c.has_tag_name("navLabel")).map(label).unwrap_or_default(),
                )
            } else {
                continue;
            };
            if let Some(target) = href.and_then(|h| resolve(url, h))
                && let Some(&chapter) = ids.get(path(&target))
            {
                let depth = n
                    .ancestors()
                    .filter(|a| a.has_tag_name("li") || a.has_tag_name("navPoint"))
                    .count()
                    .saturating_sub(1);
                toc.push(TocItem { title, chapter, anchor: target.fragment().map(decode), depth });
            }
        }
    }
    let mut chapters = Vec::new();
    for (i, url) in urls.into_iter().enumerate() {
        let source = text(&files, path(url))?;
        let doc = Document::parse(source)?;
        let title = toc
            .iter()
            .find(|t| t.chapter == i)
            .map(|t| t.title.clone())
            .or_else(|| doc.descendants().find(|n| n.has_tag_name("title") || n.has_tag_name("h1")).map(label))
            .unwrap_or_else(|| format!("Chapter {}", i + 1));
        let (markdown, anchors) = convert(source, &doc, url, &ids)?;
        chapters.push(Chapter { href: path(url).into(), title, markdown, anchors });
    }
    if toc.is_empty() {
        toc.extend(chapters.iter().enumerate().map(|(chapter, c)| TocItem {
            chapter,
            title: c.title.clone(),
            anchor: None,
            depth: 0,
        }));
    }
    Ok(Book { title: field("title"), author: field("creator"), language: field("language"), chapters, toc, files })
}

fn convert(
    source: &str,
    doc: &Document<'_>,
    base: &Url,
    ids: &HashMap<&str, usize>,
) -> Result<(String, HashMap<String, usize>), EpubError> {
    // htmd walks the DOM recursively.
    if doc.descendants().any(|n| n.ancestors().nth(128).is_some()) {
        return Err(EpubError::Invalid("chapter nesting too deep"));
    }
    let mut html = String::new();
    let mut cursor = 0;
    let mut names = Vec::new();
    // Carry ids through conversion, then remove the markers in a single pass.
    const MARK: char = '\u{e000}';
    for n in doc.descendants().filter(Node::is_element) {
        if let Some(id) = n.attribute("id").or_else(|| n.attribute("name")) {
            html.push_str(source.get(cursor..n.range().start).unwrap_or_default());
            cursor = n.range().start;
            html.push_str(&format!("{MARK}{}{MARK}", names.len()));
            names.push(id);
        }
        let attr = if n.has_tag_name("a") {
            "href"
        } else if n.has_tag_name("img") {
            "src"
        } else {
            continue;
        };
        let Some(a) = n.attribute_node(attr) else { continue };
        let Some(target) = resolve(base, a.value()) else { continue };
        let value = if attr == "src" {
            path(&target).to_owned()
        } else if let Some(i) = ids.get(path(&target)) {
            let mut value = format!("#chapter={i}");
            if let Some(fragment) = target.fragment() {
                value.push_str(&format!("&amp;anchor={}", utf8_percent_encode(&decode(fragment), NON_ALPHANUMERIC)));
            }
            value
        } else {
            continue;
        };
        let range = a.range_value();
        html.push_str(source.get(cursor..range.start).unwrap_or_default());
        html.push_str(&value.replace('"', "%22").replace('\'', "%27"));
        cursor = range.end;
    }
    html.push_str(source.get(cursor..).unwrap_or_default());
    let raw = htmd::HtmlToMarkdown::builder().skip_tags(vec!["head", "style", "script"]).build().convert(&html)?;
    let mut markdown = String::new();
    let mut anchors = HashMap::new();
    let mut rest = raw.as_str();
    while let Some((before, after)) = rest.split_once(MARK) {
        markdown.push_str(before);
        if let Some((index, tail)) = after.split_once(MARK)
            && let Some(name) = index.parse::<usize>().ok().and_then(|i| names.get(i))
        {
            anchors.insert((*name).to_owned(), markdown.len());
            rest = tail;
        } else {
            markdown.push(MARK);
            rest = after;
        }
    }
    markdown.push_str(rest);
    for offset in anchors.values_mut() {
        if let Some(tail) = markdown.get(*offset..) {
            *offset += tail.len() - tail.trim_start().len();
        }
    }
    Ok((markdown, anchors))
}
