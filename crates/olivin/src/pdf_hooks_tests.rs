use super::*;
use crate::ui_tests::path;

#[gpui::test]
fn embedded_readers_keep_their_position_only_for_the_same_host_slot_and_fragment(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Paper.pdf", "bad"), ("a.md", "")]);
    let mut launch = opening(&fixture);
    launch.open.push("a.md".into());
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    ws.update(cx, |ws, cx| {
        let host = ws.note_for_test().unwrap().entity_id();
        let mut reader = |slot, heading| ws.hosted_pdf(path("Paper.pdf"), Some(heading), Some((host, slot)), cx);
        let first = reader(0, "page=2");
        assert_eq!(reader(0, "page=2"), first);
        assert_ne!(reader(1, "page=2"), first);
        assert_ne!(reader(0, "page=3"), first);
    });
    cx.run_until_parked();
    cx.read(|app| assert_eq!(ws.read(app).pdf_files().count(), 0));
}
