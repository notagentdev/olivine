use gpui::{ClipboardItem, Image, ImageFormat, TestAppContext};

use crate::root::Launch;
use crate::ui_tests::{Fixture, opening, repaint, start, text, workspace};

#[gpui::test]
fn pasting_an_image_writes_and_links_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("note.md", "")]);
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    cx.update(|_, app| {
        app.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, vec![1, 2, 3])))
    });
    cx.simulate_keystrokes("secondary-v");
    repaint(cx);
    assert_eq!(std::fs::read(fixture.root.join("Pasted image.png")).unwrap(), [1, 2, 3]);
    assert_eq!(text(cx, &workspace).as_deref(), Some("![[Pasted image.png]]"));
}
