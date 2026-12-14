use super::*;
use crate::ui_tests::{Fixture, active_path, apply, click, opening, path, repaint, row_of, start, workspace};
use async_zip::{Compression, ZipEntryBuilder, base::write::ZipFileWriter};
use gpui::TestAppContext;
use olivin_editor::EditorEvent;
use olivin_vault::VaultEvent;

fn fixture(cx: &TestAppContext) -> Fixture {
    let fixture = Fixture::new(&[
        ("Book.EPUB", ""),
        ("other.epub", "broken"),
        (
            "source.md",
            "[[Book.EPUB#chapter=1&text=Two%20words]] [[other.epub#chapter=0&text=ignored]] [[Book.EPUB#chapter=0]]",
        ),
    ]);
    let bytes = cx.background_executor.block(async {
        let mut writer = ZipFileWriter::new(Vec::new());
        let chapter = format!("<html><body><p>Two words</p>{}</body></html>", "<p>Filler</p>".repeat(80));
        for (name, value) in [
            ("mimetype", "application/epub+zip"),
            ("META-INF/container.xml", r#"<container><rootfiles><rootfile full-path="book.opf"/></rootfiles></container>"#),
            ("book.opf", r#"<package><metadata><title>Book</title></metadata><manifest><item id="a" href="first.xhtml"/><item id="b" href="second.xhtml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#),
            ("first.xhtml", &chapter),
            ("second.xhtml", &chapter),
        ] {
            writer.write_entry_whole(ZipEntryBuilder::new(name.into(), Compression::Stored), value.as_bytes()).await.unwrap();
        }
        writer.close().await.unwrap()
    });
    std::fs::write(fixture.root.join("Book.EPUB"), bytes).unwrap();
    fixture
}

#[gpui::test]
fn epub_note_links_and_backlinks_follow_the_index(cx: &mut TestAppContext) {
    let fixture = fixture(cx);
    let mut launch = opening(&fixture);
    launch.open.push("source.md".into());
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    let (editor, link) = ws.read_with(cx, |ws, _| {
        let link = ws.session.index().links(&path("source.md")).first().unwrap().clone();
        (ws.note_for_test().unwrap().clone(), link)
    });
    editor.update(cx, |_, cx| cx.emit(EditorEvent::OpenLink(link)));
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Book.EPUB"));
    let file = ws.read_with(cx, |ws, _| ws.file_view_for_test().unwrap().clone());
    file.read_with(cx, |file, _| {
        assert_eq!(file.epub.position.chapter, 1);
        assert_eq!(file.epub.quotes, [(1, "Two words".to_owned())]);
    });
    std::fs::write(fixture.root.join("source.md"), "[[Book.EPUB#chapter=0&text=Filler]]").unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path("source.md"))]);
    repaint(cx);
    assert_eq!(file.read_with(cx, |file, _| file.epub.quotes.clone()), [(0, "Filler".to_owned())]);
    ws.update(cx, |ws, cx| ws.open_epub_fragment(&path("Book.EPUB"), Some("chapter=0"), cx));
    repaint(cx);
    assert_eq!(file.read_with(cx, |file, _| file.epub.position.chapter), 0);
}

#[gpui::test]
fn epub_position_write_failure_does_not_block_following_a_web_link(cx: &mut TestAppContext) {
    let fixture = fixture(cx);
    std::fs::create_dir_all(fixture.root.join(".olivin").join("epub.json")).unwrap();
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    ws.update(cx, |ws, cx| {
        ws.set_settings_file(fixture.dir.path().join("settings.json"), cx);
        ws.settings.as_mut().unwrap().1.web_viewer_links = true;
    });
    click(cx, &row_of(cx, &ws, "Book.EPUB"));
    repaint(cx);
    click(cx, "Larger");
    repaint(cx);
    assert!(crate::ui_tests::status(cx, &ws).unwrap().starts_with("Cannot save EPUB positions:"));
    let view = ws.read_with(cx, |ws, cx| ws.file_view_for_test().unwrap().read(cx).epub.view.clone().unwrap());
    view.update(cx, |_, cx| cx.emit(EpubEvent::OpenExternal("https://example.com/".into())));
    repaint(cx);
    assert_eq!(ws.read_with(cx, |ws, _| ws.breadcrumb_for_test()), "example.com");
}

#[gpui::test]
fn epub_routes_events_and_restores_position_and_appearance(cx: &mut TestAppContext) {
    let fixture = fixture(cx);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    click(cx, &row_of(cx, &ws, "Book.EPUB"));
    repaint(cx);
    let view = ws.read_with(cx, |ws, cx| ws.file_view_for_test().unwrap().read(cx).epub.view.clone().unwrap());
    click(cx, "Larger");
    repaint(cx);
    click(cx, "Narrow");
    repaint(cx);
    view.update(cx, |view, cx| view.set_position(1, 120, cx));
    repaint(cx);
    view.update(cx, |_, cx| {
        cx.emit(EpubEvent::Copy("quote".into()));
        cx.emit(EpubEvent::OpenExternal("file:///private".into()));
        cx.emit(EpubEvent::OpenLink("source.md".into()));
    });
    repaint(cx);
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("quote"));
    assert_eq!(active_path(cx, &ws).as_deref(), Some("source.md"));
    let saved: Books =
        serde_json::from_slice(&std::fs::read(fixture.root.join(".olivin").join("epub.json")).unwrap()).unwrap();
    let position = saved.get(&path("Book.EPUB")).unwrap();
    assert_eq!(position.chapter, 1);
    assert!(position.offset > 0);
    assert_eq!(position.width, LineWidth::Narrow);
    assert!(position.scale > 1.);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    click(cx, &row_of(cx, &ws, "Book.EPUB"));
    repaint(cx);
    ws.read_with(cx, |ws, cx| {
        let reader = &ws.file_view_for_test().unwrap().read(cx).epub;
        let options = reader.view.as_ref().unwrap().read(cx).options();
        assert_eq!(options.file, "Book.EPUB");
        assert_eq!(options.width, position.width);
        assert_eq!(options.scale, position.scale);
        assert_eq!(reader.position.offset, position.offset);
        assert_eq!(reader.position.chapter, 1);
    });
}
