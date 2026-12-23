use super::*;

#[cfg(test)]
#[path = "pdf_hooks_tests.rs"]
mod pdf_hooks_tests;
use crate::ui_tests::{Fixture, active_path, click, opening, repaint, row_of, start, workspace};
use gpui::TestAppContext;
use olivin_pdf::layout::Position;
use olivin_pdf::links::Fragment;

#[gpui::test]
fn pdf_settings_change_the_open_reader(cx: &mut TestAppContext) {
    use crate::settings_view_tests::reveal;
    let fixture = Fixture::new(&[("Paper.pdf", "bad"), ("a.md", "[[Paper.pdf#page=1&annotation=1]]")]);
    let file = fixture.dir.path().join("settings.json");
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    ws.update(cx, |ws, cx| ws.set_settings_file(file.clone(), cx));
    click(cx, &row_of(cx, &ws, "Paper.pdf"));
    repaint(cx);
    let reader = ws.read_with(cx, |ws, cx| ws.active_pdf_file().unwrap().read(cx).pdf().unwrap().clone());
    cx.simulate_keystrokes("secondary-,");
    repaint(cx);
    click(cx, "settings-section-files");
    repaint(cx);
    for key in ["adapt-to-theme", "highlight-all", "colored-only", "copy"] {
        let key = format!("settings-pdf-{key}");
        reveal(cx, &key);
        click(cx, &key);
        repaint(cx);
    }
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(DEFAULT_PALETTE));
    cx.write_to_clipboard(ClipboardItem::new_string("Mint=#00FFCC".into()));
    click(cx, "settings-pdf-paste");
    repaint(cx);
    reader.read_with(cx, |reader, _| {
        assert!(reader.options.highlight_all && reader.options.adapt_to_theme);
        assert_eq!(reader.options.palette, [("Mint".to_owned(), "#00FFCC".to_owned())]);
        assert!(reader.highlights.is_empty());
    });
    assert_eq!(crate::settings::load_from(&file).pdf.get("palette"), Some(&Value::from("Mint=#00FFCC")));
    click(cx, "settings-pdf-reset");
    repaint(cx);
    assert_eq!(reader.read_with(cx, |reader, _| reader.options.palette.clone()), palette(DEFAULT_PALETTE).unwrap());
}

#[gpui::test]
fn pdf_backlinks_follow_index_changes(cx: &mut TestAppContext) {
    use crate::ui_tests::{apply, path};
    use olivin_vault::VaultEvent;
    let fixture = Fixture::new(&[
        ("Paper.pdf", "bad"),
        ("other.pdf", "bad"),
        (
            "source.md",
            "[[Paper.pdf#page=1&selection=1,0,2,1&color=rEd]] [[other.pdf#annotation=1]] [[Paper.pdf#page=2]]",
        ),
    ]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    click(cx, &row_of(cx, &ws, "Paper.pdf"));
    repaint(cx);
    let reader = ws.read_with(cx, |ws, cx| ws.active_pdf_file().unwrap().read(cx).pdf().unwrap().clone());
    reader.read_with(cx, |reader, _| {
        assert_eq!(reader.highlights.len(), 1);
        assert_eq!(reader.highlights[0].source, "source.md");
        assert_eq!(reader.highlights[0].color, [1., 96. / 255., 96. / 255.]);
    });
    std::fs::write(fixture.root.join("source.md"), "[[Paper.pdf#page=2&annotation=7]]").unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path("source.md"))]);
    assert_eq!(reader.read_with(cx, |reader, _| reader.highlights[0].fragment.annotation), Some(7));
}

#[gpui::test]
fn a_pdf_preview_opens_the_same_fragment_in_a_tab(cx: &mut TestAppContext) {
    use gpui::{point, px};
    use olivin_core::{Link, LinkKind};
    use olivin_editor::{EditorEvent, HoveredLink};
    let fixture = Fixture::new(&[("a.md", "see [[Paper.pdf]]"), ("Paper.pdf", "bad")]);
    let mut launch = opening(&fixture);
    launch.open.push("a.md".into());
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    let editor = ws.read_with(cx, |ws, _| ws.note_for_test().unwrap().clone());
    let heading = "page=3&height=240";
    let link = Link {
        target: "Paper.pdf".into(),
        heading: Some(heading.into()),
        kind: LinkKind::Wiki,
        alias: None,
        embed: false,
        range: 0..0,
    };
    editor.update(cx, |_, cx| {
        cx.emit(EditorEvent::LinkHovered(Some(HoveredLink {
            link,
            from: None,
            at: point(px(200.), px(150.)),
            secondary: true,
        })))
    });
    repaint(cx);
    crate::ui_tests::advance(cx, 310);
    let pending = ws.read_with(cx, |ws, cx| {
        let file = ws.pdf.live().next().unwrap();
        let reader = file.read(cx).pdf().unwrap().read(cx);
        assert!(reader.options.embedded);
        reader.pending.clone()
    });
    assert_eq!(pending, Some(Fragment::parse(heading)));
    click(cx, "page-preview-title");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Paper.pdf"));
    ws.read_with(cx, |ws, cx| {
        let reader = ws.active_pdf_file().unwrap().read(cx).pdf().unwrap().read(cx);
        assert!(!reader.options.embedded);
        assert_eq!(reader.pending, pending);
    });
}

#[gpui::test]
fn a_pdf_tab_routes_reader_events(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Paper.PDF", "damaged"), ("Source.md", "note")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    click(cx, &row_of(cx, &ws, "Paper.PDF"));
    repaint(cx);
    let file = ws.read_with(cx, |ws, _| ws.file_view_for_test().unwrap().clone());
    let reader = file.read_with(cx, |file, _| file.pdf().unwrap().clone());
    assert!(reader.read_with(cx, |reader, _| reader.error.is_some()));
    for (id, shown) in [("pdf:show-thumbnails", true), ("pdf:close-sidebar", false)] {
        let command = crate::commands::find(id).unwrap();
        cx.update(|window, app| window.dispatch_action((command.action)(), app));
        repaint(cx);
        let visible =
            cx.update(|window, app| reader.update(app, |view, cx| chrome::sidebar(view, window, cx).is_some()));
        assert_eq!(visible, shown, "{id}");
    }
    let heading = "page=3&selection=1,0,2,1";
    ws.update(cx, |ws, cx| ws.open_pdf_fragment(&file.read(cx).path.clone(), Some(heading), cx));
    assert_eq!(reader.read_with(cx, |reader, _| reader.pending.clone()), Some(Fragment::parse(heading)));
    let position = Position { page: 2, ..Position::default() };
    reader.update(cx, |_, cx| {
        cx.emit(PdfEvent::Copy("quote".into()));
        cx.emit(PdfEvent::PositionChanged(position));
        cx.emit(PdfEvent::OpenInDefaultApp);
        cx.emit(PdfEvent::OpenLink { target: "Source.md".into(), new_tab: false });
    });
    repaint(cx);
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("quote"));
    assert_eq!(file.read_with(cx, |file, _| file.position), Some(position));
    assert_eq!(file.read_with(cx, |file, _| file.opened().to_vec()), [fixture.root.join("Paper.PDF")]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Source.md"));
}
