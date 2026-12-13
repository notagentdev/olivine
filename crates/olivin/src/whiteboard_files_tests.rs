use std::fs;

use gpui::TestAppContext;
use olivin_vault::VaultEvent;

use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, apply, opening, path, repaint, start, workspace};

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
                State::Loaded(result) => result.clone(),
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
