use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AnyView, ClipboardItem, Entity, Image, ImageFormat, TestAppContext, VisualTestContext, point, px, size};
use olivin_core::Edit;

use crate::html_paste::MAX_HTML_FILE;
use crate::{Editor, EditorEvent, init};

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| AnyView::from(view.clone()));
}

fn open<'a>(text: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(text.to_owned(), cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    paint(&view, cx);
    (view, cx)
}

fn events(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<EditorEvent>>> {
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    cx.update(|_, app| {
        app.subscribe(view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    events
}

/// The paths of the last drop the editor left for the host to attach.
fn attached(log: &Rc<RefCell<Vec<EditorEvent>>>) -> Vec<PathBuf> {
    log.borrow()
        .iter()
        .rev()
        .find_map(|event| match event {
            EditorEvent::Dropped(paths) => Some(paths.clone()),
            _ => None,
        })
        .unwrap_or_default()
}

/// A folder of this test's own.
fn folder(tag: &str) -> PathBuf {
    let folder = std::env::temp_dir().join(format!("olivin-drop-{}-{tag}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    folder
}

/// A file of `contents` in this test's folder.
fn file(tag: &str, name: &str, contents: &[u8]) -> PathBuf {
    let path = folder(tag).join(name);
    std::fs::write(&path, contents).unwrap();
    path
}

/// An HTML file that claims more bytes than a drop reads, without writing them.
fn oversized(tag: &str) -> PathBuf {
    let path = folder(tag).join("big.html");
    std::fs::File::create(&path).unwrap().set_len(MAX_HTML_FILE + 1).unwrap();
    path
}

/// Gives the editor the clipboard source a drop needs to convert a page.
fn paste_source(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| view.set_html_paste(Some(Rc::new(|| None)), cx));
}

#[gpui::test]
fn invalid_host_edits_clear_extra_carets_without_changing_text(cx: &mut TestAppContext) {
    let (view, cx) = open("aébc", cx);
    view.update(cx, |v, cx| {
        v.buffer.toggle_caret(3);
        assert_eq!(v.buffer.extra_carets().len(), 1);
        assert!(!v.edit(&Edit { range: 1..2, text: "x".into() }, cx));
        assert!(v.buffer.extra_carets().is_empty());
        assert_eq!(v.text(), "aébc");
    });
}

#[gpui::test]
fn host_edits_preserve_selection_and_undo(cx: &mut TestAppContext) {
    let (view, cx) = open("aébcdef", cx);
    let log = events(&view, cx);
    view.update(cx, |v, _| v.buffer.select(3..5));
    view.update(cx, |v, cx| assert!(v.edit(&Edit { range: 0..1, text: "123".into() }, cx)));
    assert_eq!(view.read_with(cx, |v, _| (v.cursor(), v.selection())), (7, 5..7));
    assert_eq!(log.borrow().iter().filter(|e| **e == EditorEvent::Changed).count(), 1);
    view.update(cx, |v, cx| {
        assert!(!v.edit(&Edit { range: 500..501, text: "x".into() }, cx));
        assert!(!v.edit(&Edit { range: 0..0, text: String::new() }, cx));
        assert!(v.buffer.undo());
        cx.notify();
    });
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "aébcdef");
    paint(&view, cx);
}

#[gpui::test]
fn insert_replaces_selection_and_keeps_line_endings(cx: &mut TestAppContext) {
    let (view, cx) = open("hello", cx);
    view.update(cx, |v, cx| {
        v.buffer.select(1..4);
        v.insert("x\r\ny", cx);
    });
    assert_eq!(view.read_with(cx, |v, _| (v.text().to_owned(), v.cursor())), ("hx\r\nyo".into(), 5));
    view.update(cx, |v, _| assert!(v.buffer.undo()));
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "hello");
    paint(&view, cx);
}

#[gpui::test]
fn clipboard_image_and_drop_are_events(cx: &mut TestAppContext) {
    let (view, cx) = open("one\ntwo\nthree", cx);
    let log = events(&view, cx);
    let handle = view.read_with(cx, |v, _| v.focus_handle.clone());
    cx.update(|window, app| {
        window.focus(&handle);
        app.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, vec![1, 2, 3])));
    });
    paint(&view, cx);
    cx.simulate_keystrokes("secondary-v");
    paint(&view, cx);
    assert!(
        matches!(log.borrow().first(), Some(EditorEvent::Pasted(a)) if a.name == "Pasted image.png" && a.bytes == [1,2,3])
    );
    for (format, extension) in [
        (ImageFormat::Jpeg, "jpg"),
        (ImageFormat::Webp, "webp"),
        (ImageFormat::Gif, "gif"),
        (ImageFormat::Svg, "svg"),
        (ImageFormat::Bmp, "bmp"),
        (ImageFormat::Tiff, "tiff"),
    ] {
        cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(format, vec![4, 5]))));
        cx.simulate_keystrokes("secondary-v");
        paint(&view, cx);
        assert!(
            matches!(log.borrow().last(), Some(EditorEvent::Pasted(a)) if a.name == format!("Pasted image.{extension}") && a.bytes == [4,5])
        );
    }
    let paths = vec!["one.png".into(), "two.png".into()];
    view.update(cx, |v, cx| {
        let origin = v.text_origin(v.column.get());
        let y = v.layout.borrow().caret(8).y;
        v.drop_paths(paths, point(origin.x, origin.y + y), cx);
    });
    assert!(matches!(log.borrow().last(), Some(EditorEvent::Dropped(paths)) if paths.len() == 2));
    assert!(view.read_with(cx, |v, _| v.cursor()) >= 8);
    paint(&view, cx);
}

#[gpui::test]
fn scroll_is_restored_and_edit_above_keeps_visible_line(cx: &mut TestAppContext) {
    let source = (0..2000).map(|i| format!("line {i}\n")).collect::<String>();
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| {
        let mut v = Editor::new(source, cx);
        v.set_scroll_top(12000., cx);
        v
    });
    cx.simulate_resize(size(px(800.), px(600.)));
    paint(&view, cx);
    let first = |v: &Editor| {
        let offset = v.layout.borrow().index_for_point(point(px(0.), v.scroll.get()));
        v.text().get(offset..).unwrap_or_default().lines().next().unwrap_or_default().to_owned()
    };
    let before = view.read_with(cx, |v, _| first(v));
    assert!(view.read_with(cx, |v, _| v.scroll_top()) > 10000.);
    view.update(cx, |v, cx| assert!(v.edit(&Edit { range: 0..0, text: "new line\n".repeat(50) }, cx)));
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| first(v)), before);
    view.update(cx, |v, cx| v.set_scroll_top(1_000_000., cx));
    paint(&view, cx);
    assert!(view.read_with(cx, |v, _| v.scroll_top()) < 1_000_000.);
}

#[gpui::test]
fn selection_reports_byte_offsets_after_keys(cx: &mut TestAppContext) {
    let (view, cx) = open("éabc", cx);
    let handle = view.read_with(cx, |v, _| v.focus_handle.clone());
    cx.update(|window, _| window.focus(&handle));
    paint(&view, cx);
    cx.simulate_keystrokes("shift-right shift-right shift-right");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| (v.cursor(), v.selection())), (4, 0..4));
    cx.simulate_keystrokes("secondary-a");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.selection()), 0..5);
}

#[gpui::test]
fn single_line_and_passage_do_not_emit_attachments(cx: &mut TestAppContext) {
    let (host, cx) = open("![[Note]]", cx);
    host.update(cx, |v, cx| {
        let link = v.embeds().remove(0);
        v.set_embeds(vec![(link, crate::Embed::Note { name: "Note".into(), text: "body".into() })], cx);
    });
    paint(&host, cx);
    paint(&host, cx);
    let child = host.read_with(cx, |v, _| v.embed_passage(0)).unwrap().1;
    let (input, _) = cx.add_window_view(|_, cx| Editor::single_line("".into(), "", cx));
    let child_events = events(&child, cx);
    let input_events = events(&input, cx);
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_image(&Image::from_bytes(ImageFormat::Png, vec![1]))));
    for editor in [&child, &input] {
        editor.update(cx, |v, cx| {
            v.set_web_pictures(
                vec![("https://example.org/a.png".into(), crate::WebPicture::Failed("offline".into()))],
                cx,
            );
            assert!(v.web_pictures().is_empty());
            v.set_folds(&[0], cx);
            assert!(v.folds().is_empty());
            v.paste_from_clipboard(false, cx);
            v.drop_paths(vec!["a.png".into()], point(px(0.), px(0.)), cx);
        });
    }
    assert!(child_events.borrow().is_empty());
    assert!(input_events.borrow().is_empty());
}

#[gpui::test]
fn edits_around_caret_and_input_without_focus(cx: &mut TestAppContext) {
    let (view, cx) = open("abcdef", cx);
    view.update(cx, |v, cx| {
        v.move_to(3, cx);
        assert!(v.edit(&Edit { range: 4..6, text: "Z".into() }, cx));
        assert_eq!(v.cursor(), 3);
        assert!(v.edit(&Edit { range: 1..4, text: "XY".into() }, cx));
        assert_eq!(v.cursor(), 3);
        let len = v.text().len();
        assert!(v.edit(&Edit { range: 0..len, text: "new".into() }, cx));
        assert_eq!(v.cursor(), 3);
    });
    let (input, _) = cx.add_window_view(|_, cx| Editor::single_line("hello".into(), "", cx));
    input.update(cx, |v, cx| {
        assert!(v.edit(&Edit { range: 0..1, text: "H".into() }, cx));
        assert_eq!(v.text(), "Hello");
    });
    paint(&view, cx);
}

#[gpui::test]
fn text_clipboard_takes_precedence_and_empty_drop_does_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open("a", cx);
    let log = events(&view, cx);
    let handle = view.read_with(cx, |v, _| v.focus_handle.clone());
    cx.update(|window, app| {
        window.focus(&handle);
        app.write_to_clipboard(ClipboardItem::new_string("hello".into()));
    });
    paint(&view, cx);
    cx.simulate_keystrokes("secondary-v");
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "helloa");
    let count = log.borrow().len();
    view.update(cx, |v, cx| v.drop_paths(Vec::new(), point(px(200.), px(200.)), cx));
    assert_eq!(log.borrow().len(), count);
    assert!(!log.borrow().iter().any(|e| matches!(e, EditorEvent::Pasted(_))));
}

#[gpui::test]
fn a_dropped_html_file_becomes_markdown_where_it_is_dropped(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    paste_source(&view, cx);
    let log = events(&view, cx);
    let page = file("html", "page.html", b"<h1>Title</h1>");
    view.update(cx, |v, cx| v.drop_paths(vec![page], point(px(0.), px(0.)), cx));
    cx.run_until_parked();
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "# Title");
    assert_eq!(view.read_with(cx, |v, _| v.cursor()), "# Title".len());
    assert!(attached(&log).is_empty());
    view.update(cx, |v, _| assert!(v.buffer.undo()));
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "");
}

#[gpui::test]
fn a_drop_of_several_files_attaches_all_of_them_in_their_own_order(cx: &mut TestAppContext) {
    let (view, cx) = open("note\n", cx);
    paste_source(&view, cx);
    let log = events(&view, cx);
    let page = file("several", "page.HTM", b"<h1>Title</h1>");
    let more = file("several", "more.html", b"<ul><li>a</li><li>b</li></ul>");
    let shot = PathBuf::from("shot.png");
    let drop = vec![page.clone(), shot.clone(), more.clone()];
    view.update(cx, |v, cx| v.drop_paths(drop, point(px(0.), px(0.)), cx));
    cx.run_until_parked();
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "note\n");
    assert_eq!(attached(&log), vec![page, shot, more]);
}

#[gpui::test]
fn a_page_a_drop_cannot_read_is_attached_instead(cx: &mut TestAppContext) {
    let (view, cx) = open("note", cx);
    paste_source(&view, cx);
    let log = events(&view, cx);
    let broken = file("unreadable", "broken.html", b"<p>\xff</p>");
    view.update(cx, |v, cx| v.drop_paths(vec![broken.clone()], point(px(0.), px(0.)), cx));
    cx.run_until_parked();
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "note");
    assert_eq!(attached(&log), vec![broken]);
}

#[gpui::test]
fn a_page_too_large_for_a_drop_is_attached_instead(cx: &mut TestAppContext) {
    let (view, cx) = open("note", cx);
    paste_source(&view, cx);
    let log = events(&view, cx);
    let big = oversized("oversized");
    view.update(cx, |v, cx| v.drop_paths(vec![big.clone()], point(px(0.), px(0.)), cx));
    cx.run_until_parked();
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "note");
    assert_eq!(attached(&log), vec![big]);
}

#[gpui::test]
fn an_html_file_dropped_into_code_is_attached_instead(cx: &mut TestAppContext) {
    let (view, cx) = open("```\ncode\n```", cx);
    paste_source(&view, cx);
    let log = events(&view, cx);
    let page = file("code", "page.html", b"<h1>Title</h1>");
    view.update(cx, |v, cx| {
        let origin = v.text_origin(v.column.get());
        let y = v.layout.borrow().caret(6).y;
        let position = point(origin.x, origin.y + y);
        let at = v.offset_for(position);
        assert!((4..=8).contains(&at), "{at} is not inside the fenced code");
        v.drop_paths(vec![page.clone()], position, cx);
    });
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "```\ncode\n```");
    assert_eq!(attached(&log), vec![page]);
}

#[gpui::test]
fn a_page_dropped_while_the_note_is_edited_is_attached_instead(cx: &mut TestAppContext) {
    let (view, cx) = open("note", cx);
    paste_source(&view, cx);
    let log = events(&view, cx);
    let page = file("edited", "page.html", b"<h1>Title</h1>");
    view.update(cx, |v, cx| v.drop_paths(vec![page.clone()], point(px(0.), px(0.)), cx));
    view.update(cx, |v, cx| v.insert("x", cx));
    cx.run_until_parked();
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "xnote");
    assert_eq!(attached(&log), vec![page]);
}

#[gpui::test]
fn a_page_dropped_without_a_source_is_attached_instead(cx: &mut TestAppContext) {
    let (view, cx) = open("note", cx);
    let log = events(&view, cx);
    let page = file("unsourced", "page.html", b"<h1>Title</h1>");
    view.update(cx, |v, cx| v.drop_paths(vec![page.clone()], point(px(0.), px(0.)), cx));
    cx.run_until_parked();
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "note");
    assert_eq!(attached(&log), vec![page]);
}
