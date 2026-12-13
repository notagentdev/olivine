use super::*;
use async_zip::{Compression, ZipEntryBuilder, base::write::ZipFileWriter};

fn archive(nav: &str, extra: &[(&str, &str)]) -> Vec<u8> {
    block_on(async {
        let mut writer = ZipFileWriter::new(Vec::new());
        let opf = format!(
            r#"<package><metadata><title>Book</title><creator>Author</creator><language>en</language></metadata><manifest><item id="b" href="two.xhtml"/><item id="a" href="text/one.xhtml"/>{nav}</manifest><spine toc="nav"><itemref idref="a"/><itemref idref="b"/></spine></package>"#
        );
        for (name,data) in [("mimetype","application/epub+zip"),("META-INF/container.xml",r#"<container><rootfiles><rootfile full-path="OEBPS/book.opf"/></rootfiles></container>"#),("OEBPS/book.opf",&opf),("OEBPS/text/one.xhtml",r#"<html><body><h1>One</h1><p>Hello <em>Été</em> <a href="../two.xhtml#part">next</a></p><img src="../pic%201.png" alt="cover"/><blockquote>quote</blockquote><ul><li>list</li></ul><table><tr><th>Title</th></tr><tr><td>cell</td></tr></table></body></html>"#),("OEBPS/two.xhtml",r#"<html><body><p>Second</p><p id="part">été</p></body></html>"#),("OEBPS/pic 1.png","image")].into_iter().chain(extra.iter().copied()) {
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
fn epub2_nested_ncx() {
    let book = Book::open(&archive(r#"<item id="nav" href="toc.ncx" media-type="application/x-dtbncx+xml"/>"#,&[("OEBPS/toc.ncx",r#"<ncx><navMap><navPoint><navLabel><text>One</text></navLabel><content src="text/one.xhtml"/><navPoint><navLabel><text>Part</text></navLabel><content src="two.xhtml#part"/></navPoint></navPoint></navMap></ncx>"#)])).unwrap();
    assert_eq!(book.toc()[1], TocItem { title: "Part".into(), chapter: 1, depth: 1, anchor: Some("part".into()) });
}

#[test]
fn damaged_and_encrypted_books_are_errors() {
    for bytes in [vec![], b"not a zip".to_vec(), archive(r#"<item id="nav" href="missing.ncx"/>"#, &[])] {
        assert!(!Book::open(&bytes).unwrap_err().to_string().is_empty());
    }
    assert!(matches!(
        Book::open(&archive("", &[("META-INF/encryption.xml", "<encryption><EncryptedData/></encryption>")])),
        Err(EpubError::Encrypted)
    ));
}
