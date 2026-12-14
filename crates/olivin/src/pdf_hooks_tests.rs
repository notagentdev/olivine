use super::*;
use crate::ui_tests::path;

#[test]
fn highlight_palette_rejects_malformed_hex_without_accepting_short_or_alpha_values() {
    use crate::workspace::pdf_hooks::color;
    assert_eq!(color("#FF00ff"), Some([1., 0., 1.]));
    for invalid in ["", "FF00FF", "#fff", "#ff00ff80", "#abcdeG", "#東京"] {
        assert_eq!(color(invalid), None, "{invalid}");
    }
}

#[gpui::test]
fn previews_do_not_share_a_reader_or_its_position(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("Paper.pdf", "bad")]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    ws.update(cx, |ws, cx| {
        let first = ws.hosted_pdf(path("Paper.pdf"), None, None, cx);
        let second = ws.hosted_pdf(path("Paper.pdf"), None, None, cx);
        assert_ne!(first, second);
        assert_eq!(ws.pdf_files().count(), 2);
    });
}

#[gpui::test]
fn a_pdf_embed_uses_the_first_palette_color_for_an_unknown_name(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[
        ("Paper.pdf", "bad"),
        ("a.md", "![[Paper.pdf]] [[Paper.pdf#page=1&annotation=1&color=unknown]]"),
    ]);
    let mut launch = opening(&fixture);
    launch.open.push("a.md".into());
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);
    ws.read_with(cx, |ws, cx| {
        let file = ws.pdf_files().next().unwrap();
        let file = file.read(cx);
        assert!(file.options.embedded);
        assert_eq!(file.highlights.len(), 1);
        let (_, hex) = file.options.palette.first().unwrap();
        assert_eq!(file.highlights[0].color, crate::workspace::pdf_hooks::color(hex).unwrap());
    });
}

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
