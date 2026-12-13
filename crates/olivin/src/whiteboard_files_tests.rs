use std::fs;

use gpui::TestAppContext;
use olivin_vault::VaultEvent;

use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, apply, opening, path, repaint, start, workspace};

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
