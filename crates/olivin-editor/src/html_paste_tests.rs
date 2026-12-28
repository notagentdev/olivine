//! Pasted HTML as Markdown: the converter on its own, and the paste paths of
//! the editor that use it.

use std::path::Path;
use std::rc::Rc;
use std::time::Duration;

use gpui::{Entity, TestAppContext, VisualTestContext, px, size};
use olivin_core::Link;

use crate::carets::Caret;
use crate::html_paste::{MAX_HTML_FILE, is_html, markdown, read_html};
use crate::ui_tests::{focus, open, paint};
use crate::{Editor, Embed, HtmlSource, Mode};

const NOTE: &str = "before\n![[Note#Part]]\nnext";
const EMBED: usize = "before\n".len();

/// A source that reads `html` from the system clipboard's HTML flavour.
fn html(html: &'static str) -> Option<HtmlSource> {
    Some(Rc::new(move || Some(html.to_owned())))
}

/// A source that finds no HTML on the clipboard.
fn no_html() -> Option<HtmlSource> {
    Some(Rc::new(|| None))
}

fn text(view: &Entity<Editor>, cx: &mut TestAppContext) -> String {
    view.read_with(cx, |view, _| view.text().to_owned())
}

fn caret(view: &Entity<Editor>, cx: &mut TestAppContext) -> usize {
    view.read_with(cx, |view, _| view.buffer.cursor())
}

fn clipboard(cx: &mut VisualTestContext, contents: &'static str) {
    cx.update(|_, app| app.write_to_clipboard(gpui::ClipboardItem::new_string(contents.to_owned())));
}

fn paste(view: &Entity<Editor>, cx: &mut TestAppContext) {
    view.update(cx, |view, cx| view.paste_from_clipboard(false, cx));
}

fn paste_plain(view: &Entity<Editor>, cx: &mut TestAppContext) {
    view.update(cx, |view, cx| view.paste_from_clipboard(true, cx));
}

fn set_embed(view: &Entity<Editor>, cx: &mut VisualTestContext, body: &str) -> Link {
    let link = view.update(cx, |editor, cx| {
        let link = editor.embeds().remove(0);
        editor.set_embeds(vec![(link.clone(), Embed::Note { name: "Note".into(), text: body.into() })], cx);
        link
    });
    paint(view, cx);
    paint(view, cx);
    link
}

#[gpui::test]
fn a_dropped_fragment_respects_the_html_conversion_preference(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    view.update(cx, |view, cx| view.set_html_paste(None, cx));
    let drag = crate::HtmlDrag::default();
    drag.capture(gpui::Task::ready(Ok(("chosen".into(), "<strong>chosen</strong>".into()))));
    view.update_in(cx, |view, window, cx| view.drop_fragment(&drag, window, cx));
    cx.run_until_parked();
    assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), "chosen");
}

fn delayed_fragment(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    let drag = crate::HtmlDrag::default();
    let timer = cx.executor().timer(Duration::from_millis(100));
    drag.capture(cx.executor().spawn(async move {
        timer.await;
        Ok(("chosen".into(), "<strong>chosen</strong>".into()))
    }));
    view.update_in(cx, |view, window, cx| view.drop_fragment(&drag, window, cx));
    cx.run_until_parked();
}

fn finish_fragment(cx: &mut VisualTestContext) {
    cx.executor().advance_clock(Duration::from_millis(100));
    cx.run_until_parked();
}

#[gpui::test]
fn a_delayed_fragment_does_not_overwrite_a_changed_or_reloaded_note(cx: &mut TestAppContext) {
    let (view, cx) = open("old", cx);
    delayed_fragment(&view, cx);
    view.update(cx, |view, cx| view.set_text("edited".into(), cx));
    finish_fragment(cx);
    assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), "edited");

    delayed_fragment(&view, cx);
    view.update(cx, |view, cx| view.set_text("another note".into(), cx));
    finish_fragment(cx);
    assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), "another note");
}

#[gpui::test]
fn a_delayed_fragment_uses_the_preference_at_insertion(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    view.update(cx, |view, cx| view.set_html_paste(html(""), cx));
    delayed_fragment(&view, cx);
    view.update(cx, |view, cx| view.set_html_paste(None, cx));
    finish_fragment(cx);
    assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), "chosen");

    view.update(cx, |view, cx| view.set_text("".into(), cx));
    delayed_fragment(&view, cx);
    view.update(cx, |view, cx| view.set_html_paste(html(""), cx));
    finish_fragment(cx);
    assert_eq!(view.read_with(cx, |view, _| view.text().to_owned()), "**chosen**");
}

#[test]
fn html_converts_to_markdown_blocks_and_inline_elements() {
    assert_eq!(markdown("<h1>Title</h1>").as_deref(), Some("# Title"));
    assert_eq!(markdown("<h2>Two</h2><p>body</p>").as_deref(), Some("## Two\n\nbody"));
    assert_eq!(
        markdown("<p>a <strong>b</strong> <em>i</em> <a href=\"https://example.com/x\">link</a></p>").as_deref(),
        Some("a **b** *i* [link](https://example.com/x)")
    );
    assert_eq!(markdown("<ul><li>one</li><li>two</li></ul>").as_deref(), Some("- one\n- two"));
    assert_eq!(markdown("<ol><li>one</li><li>two</li></ol>").as_deref(), Some("1. one\n2. two"));
    assert_eq!(markdown("<p><img src=\"pic.png\" alt=\"alt text\"></p>").as_deref(), Some("![alt text](pic.png)"));
    assert_eq!(markdown("<pre><code>let x = 1;</code></pre>").as_deref(), Some("```\nlet x = 1;\n```"));
    assert_eq!(
        markdown(
            "<table><thead><tr><th>a</th><th>b</th></tr></thead><tbody><tr><td>1</td><td>2</td></tr></tbody></table>"
        )
        .as_deref(),
        Some("| a | b |\n| - | - |\n| 1 | 2 |")
    );
    assert_eq!(markdown("<p>a<br>b</p>").as_deref(), Some("a  \nb"));
}

#[test]
fn script_style_and_head_content_is_dropped_and_empty_html_gives_nothing() {
    let page = "<html><head><title>t</title><style>p{}</style><script>1</script></head><body><p>text</p></body></html>";
    assert_eq!(markdown(page).as_deref(), Some("text"));
    assert_eq!(markdown(""), None);
    assert_eq!(markdown("   "), None);
    assert_eq!(markdown("<p>   </p>"), None);
}

#[test]
fn only_html_files_are_html() {
    assert!(is_html(Path::new("page.html")));
    assert!(is_html(Path::new("PAGE.HTM")));
    assert!(is_html(Path::new("/tmp/a.b/page.html")));
    assert!(!is_html(Path::new("page.txt")));
    assert!(!is_html(Path::new("page.html.txt")));
    assert!(!is_html(Path::new("html")));
}

#[test]
fn an_html_file_is_read_only_when_it_is_a_small_utf8_regular_file() {
    let folder = std::env::temp_dir().join(format!("olivin-html-file-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let page = folder.join("page.html");
    std::fs::write(&page, "<h1>Title</h1>").unwrap();
    assert_eq!(read_html(&page).as_deref(), Some("<h1>Title</h1>"));
    assert_eq!(read_html(&folder.join("missing.html")), None);
    assert_eq!(read_html(&folder), None);
    let broken = folder.join("broken.html");
    std::fs::write(&broken, b"<p>\xff</p>").unwrap();
    assert_eq!(read_html(&broken), None);
    let big = folder.join("big.html");
    std::fs::File::create(&big).unwrap().set_len(MAX_HTML_FILE + 1).unwrap();
    assert_eq!(read_html(&big), None);
    let empty = folder.join("empty.html");
    std::fs::write(&empty, "").unwrap();
    assert_eq!(read_html(&empty).as_deref(), Some(""));
}

#[cfg(unix)]
#[test]
fn a_symbolic_link_to_a_page_is_not_read() {
    let folder = std::env::temp_dir().join(format!("olivin-html-link-{}", std::process::id()));
    std::fs::create_dir_all(&folder).unwrap();
    let page = folder.join("page.html");
    std::fs::write(&page, "<h1>Title</h1>").unwrap();
    let link = folder.join("link.html");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&page, &link).unwrap();
    assert_eq!(read_html(&link), None);
}

#[gpui::test]
fn paste_inserts_the_markdown_of_the_source_at_the_caret(cx: &mut TestAppContext) {
    let (view, cx) = open("one\ntwo", cx);
    view.update(cx, |view, cx| view.set_html_paste(html("<h1>Title</h1>"), cx));
    clipboard(cx, "clipboard text");
    focus(&view, cx);
    view.update(cx, |view, cx| view.move_to(3, cx));
    cx.simulate_keystrokes("secondary-v");
    paint(&view, cx);
    assert_eq!(text(&view, cx), "one# Title\ntwo");
    assert_eq!(caret(&view, cx), "one# Title".len());
}

#[gpui::test]
fn a_paste_of_html_is_one_undo_step_and_replaces_the_selection(cx: &mut TestAppContext) {
    let (view, cx) = open("one two", cx);
    view.update(cx, |view, cx| view.set_html_paste(html("<ul><li>a</li><li>b</li></ul>"), cx));
    clipboard(cx, "clipboard text");
    view.update(cx, |view, _| view.buffer.select(4..7));
    paste(&view, cx);
    paint(&view, cx);
    assert_eq!(text(&view, cx), "one - a\n- b");
    view.update(cx, |view, _| assert!(view.buffer.undo()));
    paint(&view, cx);
    assert_eq!(text(&view, cx), "one two");
}

#[gpui::test]
fn a_source_without_html_lets_the_clipboard_text_through(cx: &mut TestAppContext) {
    let (view, cx) = open("a", cx);
    view.update(cx, |view, cx| view.set_html_paste(no_html(), cx));
    clipboard(cx, "hello");
    view.update(cx, |view, cx| view.move_to(1, cx));
    paste(&view, cx);
    assert_eq!(text(&view, cx), "ahello");
}

#[gpui::test]
fn html_without_text_lets_the_clipboard_text_through(cx: &mut TestAppContext) {
    let (view, cx) = open("a", cx);
    view.update(cx, |view, cx| view.set_html_paste(html("<p>   </p>"), cx));
    clipboard(cx, "hello");
    view.update(cx, |view, cx| view.move_to(1, cx));
    paste(&view, cx);
    assert_eq!(text(&view, cx), "ahello");
}

#[gpui::test]
fn no_source_pastes_and_plain_never_converts(cx: &mut TestAppContext) {
    let (view, cx) = open("a", cx);
    assert!(!view.read_with(cx, |view, _| view.html_paste()));
    clipboard(cx, "<h1>Title</h1>");
    view.update(cx, |view, cx| view.move_to(1, cx));
    paste(&view, cx);
    assert_eq!(text(&view, cx), "a<h1>Title</h1>");
    view.update(cx, |view, cx| view.set_html_paste(html("<h1>Title</h1>"), cx));
    assert!(view.read_with(cx, |view, _| view.html_paste()));
    clipboard(cx, "plain");
    focus(&view, cx);
    cx.simulate_keystrokes("secondary-shift-v");
    paint(&view, cx);
    assert_eq!(text(&view, cx), "a<h1>Title</h1>plain");
}

#[gpui::test]
fn multiple_carets_and_code_and_front_matter_paste_plain(cx: &mut TestAppContext) {
    let cases = [
        ("a\nb", vec![Caret::new(1, 1), Caret::new(3, 3)], "ax\nbx"),
        ("```\ncode\n```", vec![Caret::new(6, 6)], "```\ncoxde\n```"),
        ("a `code` b", vec![Caret::new(5, 5)], "a `coxde` b"),
        ("---\ntitle: x\n---\nbody", vec![Caret::new(7, 7)], "---\ntitxle: x\n---\nbody"),
    ];
    for (source, carets, expected) in cases {
        let (view, cx) = open(source, cx);
        view.update(cx, |view, cx| {
            view.set_html_paste(html("<h1>Title</h1>"), cx);
            view.buffer.set_carets(carets);
        });
        clipboard(cx, "x");
        paste(&view, cx);
        assert_eq!(text(&view, cx), expected, "{source}");
    }
}

#[gpui::test]
fn a_one_line_field_never_converts(cx: &mut TestAppContext) {
    cx.update(crate::init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::single_line(String::new(), "", cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    paint(&view, cx);
    view.update(cx, |view, cx| view.set_html_paste(html("<h1>Title</h1>"), cx));
    assert!(view.read_with(cx, |view, _| view.html_paste()));
    clipboard(cx, "<h1>Title</h1>");
    paste(&view, cx);
    assert_eq!(text(&view, cx), "<h1>Title</h1>");
}

#[gpui::test]
fn the_reading_view_pastes_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open("body", cx);
    view.update(cx, |view, cx| {
        view.set_html_paste(html("<h1>Title</h1>"), cx);
        view.set_mode(Mode::Reading, cx);
    });
    clipboard(cx, "hello");
    focus(&view, cx);
    cx.simulate_keystrokes("secondary-v secondary-shift-v");
    paint(&view, cx);
    assert_eq!(text(&view, cx), "body");
}

#[gpui::test]
fn an_embedded_note_pastes_html_like_the_host(cx: &mut TestAppContext) {
    let (host, cx) = open(NOTE, cx);
    host.update(cx, |host, cx| host.set_html_paste(html("<h1>Title</h1>"), cx));
    set_embed(&host, cx, "body");
    let child = host.read_with(cx, |host, _| host.embed_passage(EMBED)).unwrap().1;
    assert!(child.read_with(cx, |child, _| child.html_paste()));
    clipboard(cx, "clipboard text");
    child.update(cx, |child, _| child.buffer.move_to(4, false));
    paste(&child, cx);
    assert_eq!(text(&child, cx), "body# Title");
    host.update(cx, |host, cx| host.set_html_paste(None, cx));
    assert!(!child.read_with(cx, |child, _| child.html_paste()));
    paste_plain(&child, cx);
    assert_eq!(text(&child, cx), "body# Titleclipboard text");
}
