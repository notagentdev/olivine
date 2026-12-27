use super::*;
use async_zip::{Compression, ZipEntryBuilder, base::write::ZipFileWriter};

fn archive(nav: &str, extra: &[(&str, &str)]) -> Vec<u8> {
    let opf = format!(
        r#"<package><metadata><title>Book</title><creator>Author</creator><language>en</language></metadata><manifest><item id="b" href="two.xhtml"/><item id="a" href="text/one.xhtml"/>{nav}</manifest><spine toc="nav"><itemref idref="a"/><itemref idref="b"/></spine></package>"#
    );
    package(&opf, extra)
}

fn package(opf: &str, extra: &[(&str, &str)]) -> Vec<u8> {
    block_on(async {
        let mut writer = ZipFileWriter::new(Vec::new());
        for (name,data) in [("mimetype","application/epub+zip"),("META-INF/container.xml",r#"<container><rootfiles><rootfile full-path="OEBPS/book.opf"/></rootfiles></container>"#),("OEBPS/book.opf",opf),("OEBPS/text/one.xhtml",r#"<html><body><h1>One</h1><p>Hello <em>Été</em> <a href="../two.xhtml#part">next</a></p><img src="../pic%201.png" alt="cover"/><blockquote>quote</blockquote><ul><li>list</li></ul><table><tr><th>Title</th></tr><tr><td>cell</td></tr></table></body></html>"#),("OEBPS/two.xhtml",r#"<html><body><p>Second</p><p id="part">été</p></body></html>"#),("OEBPS/pic 1.png","image")].into_iter().chain(extra.iter().copied()) {
            writer.write_entry_whole(ZipEntryBuilder::new(name.into(),if name=="mimetype" {Compression::Stored} else {Compression::Deflate}),data.as_bytes()).await.unwrap();
        }
        writer.close().await.unwrap()
    })
}

#[test]
fn epub3_spine_navigation_resources_and_search() {
    let book = Book::open(&archive(r#"<item properties="nav" href="nav.xhtml" id="nav"/>"#,&[("OEBPS/nav.xhtml",r#"<html xmlns:epub="http://www.idpf.org/2007/ops"><nav epub:type="toc"><ol><li><a href="text/one.xhtml">First</a><ol><li><a href="two.xhtml#part">Second</a></li></ol></li></ol></nav></html>"#)])).unwrap();
    assert_eq!((&*book.title, &*book.author, &*book.language), ("Book", "Author", "en"));
    assert_eq!(book.chapters()[0].title, "First");
    assert_eq!(book.toc()[1], TocItem { title: "Second".into(), chapter: 1, depth: 1, anchor: Some("part".into()) });
    let md = &book.chapters()[0].markdown;
    for value in
        ["# One", "*Été*", "[next](#chapter=1&anchor=part)", "![cover](OEBPS/pic%201.png)", "> quote", "list", "| cell"]
    {
        assert!(md.contains(value), "{value}: {md}");
    }
    assert_eq!(book.resource("OEBPS/pic%201.png"), Some(b"image".as_slice()));
    assert_eq!(book.find("été", false).len(), 2);
    assert_eq!(book.find("été", true).len(), 1);
    assert!(book.find("chapter=", false).is_empty());
    let hit = &book.find("Hello Été", true)[0];
    assert_eq!(book.chapters()[0].selected_text(hit.range.clone()), "Hello Été");
    assert_eq!(book.chapters()[0].first_match("Hello Été"), Some(hit.range.clone()));
    assert_eq!(book.chapters()[0].first_match(""), None);
    assert!(book.chapters()[1].anchor("part").unwrap() > 0);
}

#[test]
fn code_search_excludes_delimiters_and_keeps_private_use_text() {
    let opf =
        r#"<package><manifest><item id="a" href="a.xhtml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    let chapter = "<html><body><code>café</code> \u{e000} <a href='other.xhtml'>other</a></body></html>";
    let book = Book::open(&package(opf, &[("OEBPS/a.xhtml", chapter)])).unwrap();
    let chapter = &book.chapters()[0];
    assert!(chapter.markdown.contains('\u{e000}'));
    assert!(chapter.markdown.contains("other.xhtml"));
    let range = chapter.first_match("café").unwrap();
    assert_eq!(chapter.markdown.get(range), Some("café"));
    assert!(book.find("`", false).is_empty());
}

#[test]
fn excessive_chapter_nesting_is_rejected_before_conversion() {
    let opf =
        r#"<package><manifest><item id="a" href="a.xhtml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    let deep = format!("{}text{}", "<div>".repeat(130), "</div>".repeat(130));
    assert!(matches!(
        Book::open(&package(opf, &[("OEBPS/a.xhtml", &deep)])),
        Err(EpubError::Invalid("chapter nesting too deep"))
    ));
}

/// The same archive with the directory of a ZIP64 file that names `count` files.
fn zip64(data: &[u8], count: Option<u64>) -> Vec<u8> {
    let end = data.len() - 22;
    let number = |at: usize, len: usize| {
        data[end + at..end + at + len].iter().rev().fold(0, |sum, byte| sum << 8 | u64::from(*byte))
    };
    let (files, size, offset) = (number(10, 2), number(12, 4), number(16, 4));
    let mut out = data[..end].to_vec();
    out.extend(b"PK\x06\x06");
    out.extend(44_u64.to_le_bytes());
    out.extend([45, 0, 45, 0]);
    out.extend([0; 8]);
    for value in [count.unwrap_or(files), count.unwrap_or(files), size, offset] {
        out.extend(value.to_le_bytes());
    }
    out.extend(b"PK\x06\x07");
    out.extend([0; 4]);
    out.extend((end as u64).to_le_bytes());
    out.extend(1_u32.to_le_bytes());
    out.extend(b"PK\x05\x06");
    out.extend([0; 4]);
    out.extend([0xff; 12]);
    out.extend([0; 2]);
    out
}

#[test]
fn a_zip64_book_opens_and_one_that_claims_too_many_files_does_not() {
    let data = archive("", &[]);
    let book = Book::open(&zip64(&data, None)).unwrap();
    assert_eq!((&*book.title, book.chapters().len()), ("Book", 2));
    assert!(Book::open(&zip64(&data, Some(1 << 60))).is_err(), "no room is reserved for files that are not there");
}

#[test]
fn a_book_of_more_than_256_megabytes_opens() {
    let picture = vec![7; 257 * 1024 * 1024];
    let mut writer = ZipFileWriter::new(Vec::new());
    let opf =
        r#"<package><manifest><item id="a" href="one.xhtml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    let container = r#"<container><rootfiles><rootfile full-path="book.opf"/></rootfiles></container>"#;
    let data = block_on(async {
        for (name, data) in [
            ("META-INF/container.xml", container.as_bytes()),
            ("book.opf", opf.as_bytes()),
            ("one.xhtml", b"<html><body><p>One</p></body></html>"),
            ("big.png", &picture),
        ] {
            let entry = ZipEntryBuilder::new(name.into(), Compression::Stored);
            writer.write_entry_whole(entry, data).await.unwrap();
        }
        writer.close().await.unwrap()
    });
    assert_eq!(Book::open(&data).unwrap().resource("big.png").map(<[u8]>::len), Some(picture.len()));
}

#[test]
fn epub2_nested_ncx() {
    let book = Book::open(&archive(r#"<item id="nav" href="toc.ncx" media-type="application/x-dtbncx+xml"/>"#,&[("OEBPS/toc.ncx",r#"<ncx><navMap><navPoint><navLabel><text>One</text></navLabel><content src="text/one.xhtml"/><navPoint><navLabel><text>Part</text></navLabel><content src="two.xhtml#part"/></navPoint></navPoint></navMap></ncx>"#)])).unwrap();
    assert_eq!(book.toc()[1], TocItem { title: "Part".into(), chapter: 1, depth: 1, anchor: Some("part".into()) });
}

#[test]
fn invalid_packages_cannot_supply_a_reading_order() {
    for opf in [
        "<package>",
        "<package/>",
        "<package><spine/></package>",
        r#"<package><spine><itemref idref="unknown"/></spine></package>"#,
        r#"<package><manifest><item id="a" href="missing.xhtml"/></manifest><spine><itemref idref="a"/></spine></package>"#,
        r#"<package><manifest><item id="a" href="https://other.invalid/OEBPS/two.xhtml"/></manifest><spine><itemref idref="a"/></spine></package>"#,
    ] {
        assert!(Book::open(&package(opf, &[])).is_err(), "{opf}");
    }
}

#[test]
fn nav_toc_wins_over_ncx_and_skips_non_chapter_links() {
    let items = r#"<item id="nav" href="toc.ncx" media-type="application/x-dtbncx+xml"/>
        <item id="contents" properties="scripted nav" href="index/nav.xhtml"/>"#;
    let nav = r#"<html xmlns:epub="http://www.idpf.org/2007/ops">
        <nav epub:type="landmarks"><a href="../text/one.xhtml">Start</a></nav>
        <nav epub:type="toc"><a href="../two.xhtml#%C3%A9"> 第 <em>二</em> </a>
        <a href="../pic%201.png">Cover</a><a href="https://other.invalid/OEBPS/two.xhtml">External</a></nav></html>"#;
    let book = Book::open(&archive(items, &[("OEBPS/index/nav.xhtml", nav)])).unwrap();
    assert_eq!(book.toc(), &[TocItem { title: "第 二".into(), chapter: 1, depth: 0, anchor: Some("é".into()) }]);
}

#[test]
fn books_without_navigation_use_headings_then_chapter_numbers() {
    let book = Book::open(&archive("", &[])).unwrap();
    let entries: Vec<_> = book.toc().iter().map(|t| (t.chapter, t.title.as_str())).collect();
    assert_eq!(entries, [(0, "One"), (1, "Chapter 2")]);
}

#[test]
fn obfuscated_fonts_do_not_block_reading() {
    let xml = r#"<encryption><EncryptedData><EncryptionMethod Algorithm="http://www.idpf.org/2008/embedding"/></EncryptedData></encryption>"#;
    let book = Book::open(&archive("", &[("META-INF/encryption.xml", xml)])).unwrap();
    assert_eq!(book.chapters().len(), 2);
}

#[test]
fn damaged_and_encrypted_books_are_errors() {
    let mut damaged = archive("", &[]);
    let directory = damaged.windows(4).position(|bytes| bytes == b"PK\x01\x02").unwrap();
    damaged[directory + 16] ^= 1; // CRC-32 of the first entry.
    assert!(matches!(Book::open(&damaged), Err(EpubError::Invalid("damaged ZIP entry"))));
    let mut truncated = archive("", &[]);
    truncated.truncate(truncated.len() / 2);
    for bytes in [vec![], b"not a zip".to_vec(), truncated, archive(r#"<item id="nav" href="missing.ncx"/>"#, &[])] {
        assert!(!Book::open(&bytes).unwrap_err().to_string().is_empty());
    }
    assert!(matches!(
        Book::open(&archive("", &[("META-INF/encryption.xml", "<encryption><EncryptedData/></encryption>")])),
        Err(EpubError::Encrypted)
    ));
}

fn one_chapter(chapter: &str) -> Result<String, EpubError> {
    let opf =
        r#"<package><manifest><item id="a" href="a.xhtml"/></manifest><spine><itemref idref="a"/></spine></package>"#;
    Ok(Book::open(&package(opf, &[("OEBPS/a.xhtml", chapter)]))?.chapters()[0].markdown.clone())
}

#[test]
fn xhtml_doctype_with_named_entities_opens() {
    let chapter = r#"<?xml version="1.0"?>
<!DOCTYPE html PUBLIC "-//W3C//DTD XHTML 1.1//EN" "http://www.w3.org/TR/xhtml11/DTD/xhtml11.dtd">
<html xmlns="http://www.w3.org/1999/xhtml"><body><p title="a&nbsp;b">one&nbsp;two &mdash; &copy; &amp; &lt;x&gt; &#233; &NotEqualTilde;</p></body></html>"#;
    let md = one_chapter(chapter).unwrap();
    for value in ["one\u{a0}two", "—", "©", "& \\<x>", "é", "≂\u{338}"] {
        assert!(md.contains(value), "{value}: {md}");
    }
}

#[test]
fn html5_doctype_opens_in_every_file() {
    let doctype = "<!DOCTYPE html>";
    let opf = format!(
        r#"{doctype}<package><manifest><item id="n" properties="nav" href="nav.xhtml"/><item id="a" href="a.xhtml"/></manifest><spine><itemref idref="a"/></spine></package>"#
    );
    let container =
        format!(r#"{doctype}<container><rootfiles><rootfile full-path="OEBPS/book.opf"/></rootfiles></container>"#);
    let nav = format!(
        r#"{doctype}<html xmlns:epub="http://www.idpf.org/2007/ops"><nav epub:type="toc"><a href="a.xhtml">Start&nbsp;here</a></nav></html>"#
    );
    let chapter = format!("{doctype}<html><body><p>plain</p></body></html>");
    let book = Book::open(&package(
        &opf,
        &[("META-INF/container.xml", &container), ("OEBPS/nav.xhtml", &nav), ("OEBPS/a.xhtml", &chapter)],
    ))
    .unwrap();
    assert_eq!(book.toc()[0].title, "Start here");
    assert!(book.chapters()[0].markdown.contains("plain"));
}

#[test]
fn unknown_entities_and_bare_ampersands_do_not_fail_the_book() {
    let md = one_chapter("<html><body><p>a &nonsense; b &amp c & d</p></body></html>").unwrap();
    assert!(md.contains("a &nonsense; b &amp c & d"), "{md}");
}

#[test]
fn cdata_comments_and_internal_entities_stay_as_they_are() {
    let chapter = r#"<!DOCTYPE html [<!ENTITY mine "x">]>
<html><body><!-- &nbsp; --><p>&mine; &nbsp; <![CDATA[&nbsp; <b>]]></p><?pi &nbsp;?></body></html>"#;
    let files = package::Files::from([("a.xhtml".to_owned(), chapter.as_bytes().to_vec())]);
    assert_eq!(package::xml(&files, "a.xhtml").unwrap(), chapter.replace("&nbsp; <![CDATA[", "&#160; <![CDATA["));
    assert!(one_chapter(chapter).is_ok());
}

#[test]
fn entity_expansion_bombs_are_still_refused() {
    let mut dtd = String::from(r#"<!ENTITY a0 "lol">"#);
    for i in 1..12 {
        let refs = format!("&a{};", i - 1).repeat(10);
        dtd.push_str(&format!(r#"<!ENTITY a{i} "{refs}">"#));
    }
    let chapter = format!("<!DOCTYPE html [{dtd}]><html><body><p>&a11;</p></body></html>");
    assert!(one_chapter(&chapter).is_err());
}
