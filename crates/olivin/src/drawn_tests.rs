use std::fs;

use gpui::{ClipboardEntry, Focusable as _, TestAppContext, VisualTestContext};

use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, opening, path, repaint, start, status, workspace};

const NOTE: &str = "Before\n\n```mermaid\ngraph TD\n  A[Grüße] --> B[Straße]\n```\n\n$$x^2$$\n\nAfter\n";

fn open(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, Entity<Editor>, &mut VisualTestContext) {
    let fixture = Fixture::new(&[("notes/Note.md", NOTE)]);
    let launch = Launch { open: vec!["notes/Note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);
    let editor = cx.read(|app| ws.read(app).open_editor(&path("notes/Note.md")).unwrap().clone());
    (fixture, ws, editor, cx)
}

fn caret(cx: &mut VisualTestContext, editor: &Entity<Editor>, offset: usize) {
    cx.update(|_, app| editor.update(app, |editor, cx| editor.move_to(offset, cx)));
    repaint(cx);
}

fn run(cx: &mut VisualTestContext, id: &str) {
    cx.update(|window, app| window.dispatch_action((crate::commands::find(id).unwrap().action)(), app));
    repaint(cx);
}

fn drawn(cx: &mut VisualTestContext, editor: &Entity<Editor>) -> Arc<str> {
    cx.read(|app| {
        let editor = editor.read(app);
        editor.drawn_at(editor.cursor()).unwrap().svg
    })
}

fn svg_size(svg: &str) -> (u32, u32) {
    let size = usvg::Tree::from_str(svg, &usvg::Options::default()).unwrap().size().to_int_size();
    (size.width(), size.height())
}

fn png_size(bytes: &[u8]) -> (u32, u32) {
    let image = image::load_from_memory_with_format(bytes, image::ImageFormat::Png).unwrap();
    (image.width(), image.height())
}

fn clipboard(cx: &mut VisualTestContext) -> ClipboardEntry {
    cx.read(|app| app.read_from_clipboard().unwrap().entries().first().unwrap().clone())
}

#[gpui::test]
fn the_menu_has_the_three_rows_only_at_a_formula_or_a_diagram(cx: &mut TestAppContext) {
    let (_fixture, _ws, editor, cx) = open(cx);
    let ids = |cx: &mut VisualTestContext| {
        cx.read(|app| menu_items(editor.read(app)).into_iter().map(|button| button.id).collect::<Vec<_>>())
    };
    assert!(ids(cx).is_empty(), "the caret stands in plain text");
    let all: Vec<String> = COMMANDS.iter().map(|command| command.id.to_owned()).collect();
    caret(cx, &editor, NOTE.find("Grüße").unwrap());
    assert_eq!(ids(cx), all);
    caret(cx, &editor, NOTE.find("x^2").unwrap());
    assert_eq!(ids(cx), all);
    caret(cx, &editor, NOTE.find("After").unwrap());
    assert!(ids(cx).is_empty());
}

#[gpui::test]
fn svg_and_png_of_a_diagram_and_a_formula_go_to_the_clipboard(cx: &mut TestAppContext) {
    let (_fixture, _ws, editor, cx) = open(cx);
    for at in [NOTE.find("Grüße").unwrap(), NOTE.find("x^2").unwrap()] {
        caret(cx, &editor, at);
        let svg = drawn(cx, &editor);
        run(cx, "editor:copy-drawn-svg");
        let ClipboardEntry::String(text) = clipboard(cx) else { panic!("no text on the clipboard") };
        assert_eq!(text.text(), &*svg);
        run(cx, "editor:copy-drawn-picture");
        let ClipboardEntry::Image(image) = clipboard(cx) else { panic!("no picture on the clipboard") };
        assert_eq!(image.format(), ImageFormat::Png);
        let (width, height) = svg_size(&svg);
        assert_eq!(png_size(image.bytes()), (width * 2, height * 2), "twice the size");
    }
}

#[gpui::test]
fn save_as_writes_svg_or_png_by_the_name_chosen(cx: &mut TestAppContext) {
    let (fixture, ws, editor, cx) = open(cx);
    caret(cx, &editor, NOTE.find("Grüße").unwrap());
    let svg = drawn(cx, &editor);
    for name in ["Picture.svg", "Picture.PNG"] {
        let target = fixture.dir.path().join(name);
        run(cx, "editor:save-drawn-picture");
        assert!(cx.did_prompt_for_new_path());
        let chosen = target.clone();
        cx.simulate_new_path_selection(move |folder| {
            assert!(folder.ends_with("notes"), "{folder:?}");
            Some(chosen)
        });
        repaint(cx);
        let bytes = fs::read(&target).unwrap();
        if name.ends_with(".svg") {
            assert_eq!(String::from_utf8(bytes).unwrap(), &*svg);
        } else {
            let (width, height) = svg_size(&svg);
            assert_eq!(png_size(&bytes), (width * 2, height * 2));
        }
    }
    assert_eq!(status(cx, &ws), None);
}

#[gpui::test]
fn without_a_picture_at_the_caret_the_commands_say_so(cx: &mut TestAppContext) {
    let (_fixture, ws, _editor, cx) = open(cx);
    run(cx, "editor:copy-drawn-svg");
    assert_eq!(status(cx, &ws).as_deref(), Some("No formula or diagram at the caret"));
    assert!(cx.read(|app| app.read_from_clipboard()).is_none());
}

#[test]
fn the_words_of_a_picture_are_drawn_with_the_fonts_of_the_system() {
    let with = |text: &str| {
        format!(
            "<svg xmlns=\"http://www.w3.org/2000/svg\" width=\"120\" height=\"40\">\
             <text x=\"4\" y=\"28\" font-size=\"20\" fill=\"#000\">{text}</text></svg>"
        )
    };
    let inked = |text: &str| {
        let image = image::load_from_memory(&png(&with(text)).unwrap()).unwrap().into_rgba8();
        assert_eq!(image.dimensions(), (240, 80));
        image.pixels().filter(|pixel| pixel.0[3] > 0).count()
    };
    assert_eq!(inked(""), 0);
    let plain = inked("Grusse");
    assert!(plain > 100, "{plain}");
    assert_ne!(inked("Grüße"), plain, "the umlaut and the sharp s are drawn");
}

#[test]
fn a_png_is_asked_for_by_its_extension_only() {
    assert!(wants_png(Path::new("a.png")));
    assert!(wants_png(Path::new("a.PNG")));
    assert!(!wants_png(Path::new("a.svg")));
    assert!(!wants_png(Path::new("png")));
}

#[test]
fn d1fix_save_as_puts_the_new_file_in_place_of_the_old_one() {
    let folder = tempfile::tempdir().unwrap();
    let (file, other) = (folder.path().join("a.svg"), folder.path().join("b.svg"));
    fs::write(&file, "old").unwrap();
    fs::hard_link(&file, &other).unwrap();
    replace(&file, b"new").unwrap();
    assert_eq!(fs::read_to_string(&file).unwrap(), "new");
    assert_eq!(fs::read_to_string(&other).unwrap(), "old", "the old file is not written into");
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2, "no temporary file stays");
}

#[gpui::test]
fn d1fix_the_export_rows_are_those_of_the_right_clicked_formula(cx: &mut TestAppContext) {
    let note = "a $x^2$ b $y$\n\nAfter\n";
    let fixture = Fixture::new(&[("n.md", note)]);
    let launch = Launch { open: vec!["n.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);
    let editor = cx.read(|app| ws.read(app).open_editor(&path("n.md")).unwrap().clone());
    // The end of the blank before the formula is where its picture starts.
    cx.update(|window, app| {
        editor.update(app, |editor, cx| {
            window.focus(&editor.focus_handle(cx));
            editor.move_to(1, cx);
        })
    });
    repaint(cx);
    cx.simulate_keystrokes("shift-right");
    repaint(cx);
    let blank = cx.read(|app| editor.read(app).selection_bounds()).unwrap();
    caret(cx, &editor, note.find("After").unwrap());
    let at = gpui::point(blank.right() + gpui::px(4.), blank.center().y);
    cx.simulate_mouse_down(at, gpui::MouseButton::Right, gpui::Modifiers::none());
    repaint(cx);
    assert!(cx.debug_bounds("toolbar-menu").is_some());
    let svg = cx.read(|app| {
        let editor = editor.read(app);
        assert_eq!(menu_items(editor).len(), 3);
        editor.drawn_at(note.find("$x^2$").unwrap()).unwrap().svg
    });
    run(cx, "editor:copy-drawn-svg");
    let ClipboardEntry::String(text) = clipboard(cx) else { panic!("no text on the clipboard") };
    assert_eq!(text.text(), &*svg);
}
