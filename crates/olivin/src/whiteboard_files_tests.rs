use std::fs;

use gpui::{Modifiers, MouseButton, TestAppContext, point, px};
use olivin_vault::{AttachmentPlace, Vault, VaultConfig, VaultEvent};

use super::*;

#[test]
fn a_broken_pdf_card_reports_a_render_error() {
    assert!(render_page(b"not a PDF".to_vec(), 0, 64).is_err());
}
use crate::root::Launch;
use crate::ui_tests::{Fixture, advance, apply, bounds, disk, opening, path, repaint, start, workspace};

#[gpui::test]
fn whiteboard_opens_and_reloads_only_marked_svg_as_ink(cx: &mut TestAppContext) {
    let board = r#"{"nodes":[
        {"id":"a","type":"file","file":"a.svg","x":0,"y":0,"width":80,"height":80},
        {"id":"b","type":"file","file":"b.svg","x":100,"y":0,"width":80,"height":80}],"edges":[]}"#;
    let ink = r##"<svg xmlns="http://www.w3.org/2000/svg" data-olivin-drawing="1" viewBox="0 0 80 80" width="80" height="80" preserveAspectRatio="none">
        <path d="M10 10 L70 70" fill="none" stroke="#123456" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>
        </svg>"##;
    let picture = ink.replace("data-olivin-drawing=\"1\"", "");
    let fixture = Fixture::new(&[("board.canvas", board), ("a.svg", ink), ("b.svg", &picture)]);
    let launch = Launch { open: vec!["board.canvas".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);
    let check = |cx: &TestAppContext, id: &str| {
        cx.read(|app| {
            let ws = ws.read(app);
            let doc = ws.whiteboard_for_test().unwrap().read(app).doc();
            assert_eq!(doc.drawings.len(), 1);
            assert_eq!(doc.drawings[id], Drawing::from_svg(ink).unwrap());
            let pictures = &ws.tabs[0].file_images.0;
            assert_eq!(pictures.len(), 1);
            assert!(pictures.contains_key("b.svg"));
        });
    };
    check(cx, "a");
    fs::write(fixture.root.join("board.canvas"), board.replace("\"a\"", "\"changed\"")).unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path("board.canvas"))]);
    check(cx, "changed");
}

#[gpui::test]
fn whiteboard_commands_and_ink_save_before_the_board(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("notes/board.canvas", "")]);
    let vault = Vault::open(&fixture.root).unwrap();
    let mut config = VaultConfig::load(&vault);
    config.attachments = AttachmentPlace::Subfolder("assets".into());
    config.save(&vault).unwrap();
    let launch = Launch { open: vec!["notes/board.canvas".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    let board = cx.read(|app| ws.read(app).whiteboard_for_test().unwrap().clone());
    repaint(cx);
    for (id, tool) in [
        ("canvas:tool-highlighter", Tool::Highlighter),
        ("canvas:tool-eraser", Tool::Eraser),
        ("canvas:tool-select", Tool::Select),
        ("canvas:tool-pen", Tool::Pen),
    ] {
        cx.update(|window, app| window.dispatch_action((crate::commands::find(id).unwrap().action)(), app));
        repaint(cx);
        assert_eq!(cx.read(|app| board.read(app).tool()), tool);
    }
    let start = bounds(cx, "document").center();
    let end = start + point(px(60.), px(40.));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    repaint(cx);
    let node = cx.read(|app| board.read(app).doc().nodes[0].clone());
    let file = node.file.as_deref().unwrap();
    assert_eq!(file, format!("notes/assets/Drawing {}.svg", node.id));
    let svg = disk(&fixture, file);
    assert!(svg.contains("data-olivin-drawing=\"1\""));
    assert_eq!(Drawing::from_svg(&svg).unwrap().strokes.len(), 1);
    assert_eq!(disk(&fixture, "notes/board.canvas"), "");
    advance(cx, 1100);
    let saved = CanvasDoc::from_json(&disk(&fixture, "notes/board.canvas")).unwrap();
    assert_eq!(saved.nodes, std::slice::from_ref(&node));
    assert!(saved.drawings.is_empty());
    cx.simulate_keystrokes("secondary-z");
    advance(cx, 1100);
    assert!(CanvasDoc::from_json(&disk(&fixture, "notes/board.canvas")).unwrap().nodes.is_empty());
    assert_eq!(disk(&fixture, file), svg);
}

#[gpui::test]
fn pdf_card_renders_its_subpath_at_card_size(cx: &mut TestAppContext) {
    let board = r##"{"nodes":[{"id":"pdf","type":"file","file":"book.pdf","subpath":"#page=2","x":0,"y":0,"width":320,"height":180}],"edges":[]}"##;
    let fixture = Fixture::new(&[("board.canvas", board)]);
    let mut pdf = String::from("%PDF-1.4\n");
    let mut xref = String::from("xref\n0 5\n0000000000 65535 f \n");
    for (i, body) in [
        "/Type /Catalog /Pages 2 0 R",
        "/Type /Pages /Count 2 /Kids [3 0 R 4 0 R]",
        "/Type /Page /Parent 2 0 R /MediaBox [0 0 100 200] /Resources <<>>",
        "/Type /Page /Parent 2 0 R /MediaBox [0 0 200 100] /Resources <<>>",
    ]
    .iter()
    .enumerate()
    {
        xref.push_str(&format!("{:010} 00000 n \n", pdf.len()));
        pdf.push_str(&format!("{} 0 obj\n<< {body} >>\nendobj\n", i + 1));
    }
    pdf.push_str(&format!("{xref}trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n", pdf.len()));
    fs::write(fixture.root.join("book.pdf"), &pdf).unwrap();
    assert!(render_page(pdf.into_bytes(), 3, 320).is_err());
    let launch = Launch { open: vec!["board.canvas".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);
    cx.read(|app| {
        let tab = ws.read(app).tabs.first().unwrap();
        let State::Loaded(result) = &tab.file_images.0["book.pdf#page=2"] else { panic!("still loading") };
        let (image, count) = result.as_ref().unwrap();
        assert_eq!(*count, Some(2));
        assert_eq!((image.size(0).width.0, image.size(0).height.0), (320, 160));
    });
}

#[gpui::test]
fn pictures_follow_card_and_file_changes(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("board.canvas", r#"{"nodes":[],"edges":[]}"#)]);
    let picture = fixture.root.join("Sky.png");
    image::RgbaImage::new(8, 4).save(&picture).unwrap();
    let launch = Launch { open: vec!["board.canvas".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    let board = cx.read(|app| ws.read(app).whiteboard_for_test().unwrap().clone());
    board.update(cx, |view, cx| view.add_file_card("Sky.png".into(), cx));
    repaint(cx);
    let image = |cx: &TestAppContext| {
        cx.read(|app| {
            let tab = ws.read(app).tabs.first().unwrap();
            match tab.file_images.0.get("Sky.png").unwrap() {
                State::Loaded(result) => result.clone().map(|(image, _)| image),
                State::Loading { .. } => panic!("still loading"),
            }
        })
    };
    let first = image(cx).unwrap();
    assert_eq!(first.size(0).width.0, 8);
    board.update(cx, |view, cx| view.add_file_card("Sky.png".into(), cx));
    repaint(cx);
    assert!(Arc::ptr_eq(&first, &image(cx).unwrap()));
    fs::write(&picture, "not a picture").unwrap();
    apply(cx, &ws, vec![VaultEvent::Changed(path("Sky.png"))]);
    assert!(image(cx).is_err());
    board.update(cx, |view, cx| view.set_doc(Default::default(), cx));
    ws.update(cx, |ws, cx| ws.show_file_images(0, &[], cx));
    assert!(cx.read(|app| ws.read(app).tabs.first().unwrap().file_images.0.is_empty()));
}

const DRAWING: &str = r##"<svg xmlns="http://www.w3.org/2000/svg" data-olivin-drawing="1" viewBox="0 0 80 80" width="100" height="100" preserveAspectRatio="none">
  <path d="M1.0 1.0 L5.0 5.0" fill="none" stroke="#ff0000" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"/>
</svg>
"##;
const NOW: u64 = 2_000_000_000;

/// A board with the drawing `d.svg`, a recovery store, and the card made wider.
fn resize_card(cx: &mut TestAppContext, outside: &str) -> (Fixture, Result<(), String>) {
    let board =
        r#"{"nodes":[{"id":"d","type":"file","file":"d.svg","x":0,"y":0,"width":100,"height":100}],"edges":[]}"#;
    let fixture = Fixture::new(&[("b.canvas", board), ("d.svg", DRAWING)]);
    let launch = Launch { open: vec!["b.canvas".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| w.set_snapshot_folder(fixture.dir.path().join("copies"), NOW, cx));
    fs::write(fixture.root.join("d.svg"), outside).unwrap();
    let result = ws.update(cx, |w, cx| {
        let index = w.active.unwrap();
        let board = w.whiteboard_for_test().unwrap().clone();
        let mut doc = board.read(cx).doc().clone();
        doc.nodes[0].width = 200;
        board.update(cx, |b, cx| b.set_doc(doc, cx));
        w.save_drawings(index, cx)
    });
    (fixture, result)
}

#[gpui::test]
fn a_drawing_changed_outside_is_kept_in_recovery_and_the_board_saves(cx: &mut TestAppContext) {
    let outside = DRAWING.replace("ff0000", "00ff00");
    let (fixture, result) = resize_card(cx, &outside);
    assert!(result.is_ok(), "{result:?}");
    let saved = disk(&fixture, "d.svg");
    assert!(saved.contains(r#"width="200" height="100""#) && saved.contains("#ff0000"), "{saved}");
    let store = olivin_vault::Snapshots::open(fixture.dir.path().join("copies"));
    let kept = store.of(&path("d.svg")).unwrap();
    assert_eq!(kept.len(), 1);
    assert_eq!(store.text(&kept[0]).unwrap(), outside);
}

#[gpui::test]
fn a_picture_svg_in_place_of_a_drawing_is_not_kept_and_not_replaced(cx: &mut TestAppContext) {
    let (fixture, result) = resize_card(cx, "<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
    assert!(result.unwrap_err().contains("no recovery snapshot was taken"));
    assert_eq!(disk(&fixture, "d.svg"), "<svg xmlns=\"http://www.w3.org/2000/svg\"/>");
}

#[gpui::test]
fn the_background_picture_of_a_group_is_loaded_for_the_board(cx: &mut TestAppContext) {
    let board = r#"{"nodes":[
        {"id":"g","type":"group","x":0,"y":0,"width":400,"height":300,"background":"sky.svg","backgroundStyle":"repeat"}],"edges":[]}"#;
    let sky = r##"<svg xmlns="http://www.w3.org/2000/svg" width="20" height="10"><rect width="20" height="10" fill="#38f"/></svg>"##;
    let fixture = Fixture::new(&[("board.canvas", board), ("sky.svg", sky)]);
    let launch = Launch { open: vec!["board.canvas".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);
    let loaded = |cx: &TestAppContext| {
        cx.read(|app| matches!(ws.read(app).tabs[0].file_images.0.get("sky.svg"), Some(State::Loaded(Ok(_)))))
    };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while !loaded(cx) {
        assert!(std::time::Instant::now() < deadline, "the background picture was not loaded");
        std::thread::sleep(std::time::Duration::from_millis(5));
        repaint(cx);
    }
    let view = cx.read(|app| ws.read(app).whiteboard_for_test().cloned()).unwrap();
    view.update(cx, |view, cx| view.set_group_background("g", None, cx));
    repaint(cx);
    assert!(cx.read(|app| ws.read(app).tabs[0].file_images.0.is_empty()), "a picture no group shows is let go");
}
