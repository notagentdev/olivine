use super::*;
use crate::ui_tests::{Fixture, active_path, click, opening, repaint, row_of, start, workspace};
use gpui::TestAppContext;
use olivin_pdf::layout::Position;
use olivin_pdf::links::Fragment;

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
