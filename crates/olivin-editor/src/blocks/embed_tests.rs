//! What an embed draws, in a headless window: a picture below its line or in
//! place of it, the box of a file, the box of a note, and what a click does.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AnyView, Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use olivin_core::LinkKind;

use super::*;
use crate::{EditorEvent, PADDING};

/// The editor fills the window, so window coordinates are view coordinates.
const WIDTH: f32 = 800.0;
const HEIGHT: f32 = 600.0;

/// A picture that loads: the smallest one the program carries.
const PNG: &[u8] = include_bytes!("../../../../assets/app-icon/png/olivin-16.png");

/// A picture on disk for a note to embed, in a folder of this call only.
///
/// The tests run side by side: with one file for all of them, one test could
/// read the picture while another wrote it again, and a load that fails is
/// kept for the whole run of that test.
fn picture(name: &str) -> PathBuf {
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let folder = std::env::temp_dir().join(format!("olivin-embeds-{}-{call}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder for the picture");
    let path = folder.join(name);
    std::fs::write(&path, PNG).expect("the picture");
    path
}

/// The link `![[target]]` parses to, for handing to `set_embeds`.
fn link(target: &str) -> Link {
    Link { kind: LinkKind::Wiki, target: target.to_owned(), heading: None, alias: None, embed: true, range: 0..0 }
}

/// A view of `text` in its own window, drawn once.
fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(crate::init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    paint(&view, cx);
    (view, cx)
}

/// Draws one frame.
fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.0), px(0.0)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
}

/// Focuses the editor and draws, which registers its input handler.
fn focus(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    let handle = view.read_with(cx, |view, _| view.focus_handle.clone());
    cx.update(|window, _| window.focus(&handle));
    paint(view, cx);
}

/// What the host resolved the embeds to, then a frame.
fn set_embeds(view: &Entity<Editor>, cx: &mut TestAppContext, embeds: Vec<(Link, Embed)>) {
    view.update(cx, |view, cx| view.set_embeds(embeds, cx));
}

/// Waits for the picture of the paragraph at `index` to be decoded.
///
/// The decode runs off the main thread, so parking the executor can return
/// before the size is known: draw again, with a short real wait, for a bounded
/// time.
fn wait_for_height(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize, want: Pixels) -> Pixels {
    // Generous: the decode shares the machine with whatever else builds and tests on it.
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        cx.run_until_parked();
        paint(view, cx);
        let got = height(view, cx, index);
        if got == want {
            return got;
        }
        assert!(
            std::time::Instant::now() < deadline,
            "the picture of paragraph {index} is still {got} tall after 60 s, not {want}"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
}

/// Moves the caret off the first line, so the line draws its embed.
fn caret_away(view: &Entity<Editor>, cx: &mut TestAppContext) {
    view.update(cx, |view, cx| view.move_to_end(cx));
}

fn heights(view: &Entity<Editor>, cx: &mut TestAppContext) -> Vec<Pixels> {
    view.read_with(cx, |view, _| view.layout.borrow().paragraph_heights())
}

fn height(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Pixels {
    heights(view, cx).get(index).copied().unwrap_or(px(0.))
}

/// The top of the paragraph at `index`, in document pixels.
fn top(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Pixels {
    heights(view, cx).into_iter().take(index).fold(px(0.), |top, height| top + height)
}

/// The text drawn for the paragraph at `index`: `None` when it draws none.
fn drawn(view: &Entity<Editor>, cx: &mut TestAppContext, index: usize) -> Option<String> {
    view.read_with(cx, |view, _| view.layout.borrow().paragraph_text(index).map(str::to_owned))
}

/// Clicks `above_bottom` pixels over the bottom of the paragraph at `index`.
fn click_box(view: &Entity<Editor>, cx: &mut VisualTestContext, index: usize, above_bottom: Pixels) {
    let (left, column_top) = view.read_with(cx, |view, _| {
        let column = view.column.get();
        (column.left(), column.top())
    });
    let at = point(
        left + px(40.0),
        column_top + px(PADDING) + top(view, cx, index) + height(view, cx, index) - above_bottom,
    );
    cx.simulate_click(at, Modifiers::none());
}

/// Collects the events the editor emits.
fn events(view: &Entity<Editor>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<EditorEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|app| {
        app.subscribe(view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    log
}

fn embeds_changed(log: &Rc<RefCell<Vec<EditorEvent>>>) -> bool {
    log.borrow().iter().any(|event| matches!(event, EditorEvent::EmbedsChanged))
}

fn opened(log: &Rc<RefCell<Vec<EditorEvent>>>) -> Option<String> {
    log.borrow().iter().find_map(|event| match event {
        EditorEvent::OpenLink(link) => Some(link.target.clone()),
        _ => None,
    })
}

fn opened_url(log: &Rc<RefCell<Vec<EditorEvent>>>) -> Option<String> {
    log.borrow().iter().find_map(|event| match event {
        EditorEvent::OpenUrl(url) => Some(url.clone()),
        _ => None,
    })
}

const ALONE: &str = "![[pic.png|120x80]]\nnext";

#[gpui::test]
fn an_embed_alone_on_its_line_draws_instead_of_the_text(cx: &mut TestAppContext) {
    let path = picture("pic.png");
    let (view, cx) = open(ALONE, cx);
    caret_away(&view, cx);
    set_embeds(&view, cx, vec![(link("pic.png"), Embed::Image(path))]);
    paint(&view, cx);

    // The line of the embed draws no text at all, and makes room for a picture
    // of 120 by 80.
    assert_eq!(drawn(&view, cx, 0), None);
    assert_eq!(height(&view, cx, 0), px(80.0));
    // The line after it sits at least the picture below the top of the first.
    assert!(top(&view, cx, 1) >= px(80.0), "the next line is {} below", top(&view, cx, 1));
}

#[gpui::test]
fn a_caret_on_the_line_shows_the_source_and_keeps_the_picture(cx: &mut TestAppContext) {
    let path = picture("pic.png");
    let (view, cx) = open(ALONE, cx);
    set_embeds(&view, cx, vec![(link("pic.png"), Embed::Image(path))]);
    paint(&view, cx);

    // The caret is on the line, so its source shows…
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("![[pic.png|120x80]]"));
    // …with the picture below it, one gap under the text of the line.
    let line = view.read_with(cx, |view, _| view.layout.borrow().line_height());
    assert_eq!(height(&view, cx, 0), line + px(8.0) + px(80.0));
}

#[gpui::test]
fn an_embed_nothing_resolved_is_a_box_with_its_name(cx: &mut TestAppContext) {
    let (view, cx) = open(ALONE, cx);
    caret_away(&view, cx);
    paint(&view, cx);
    // Before the first `set_embeds` the link is missing: a box.
    assert_eq!(drawn(&view, cx, 0), None);
    assert_eq!(height(&view, cx, 0), px(44.0));

    // The host answered for another link only, so this one is still missing.
    set_embeds(&view, cx, vec![(link("other.png"), Embed::File { name: "other.png".to_owned() })]);
    paint(&view, cx);
    assert_eq!(height(&view, cx, 0), px(44.0));
}

#[gpui::test]
fn reader_picture_from_bytes(cx: &mut TestAppContext) {
    let (view, cx) = open("![[pic.png]]\nnext", cx);
    caret_away(&view, cx);
    set_embeds(&view, cx, vec![(link("pic.png"), Embed::ImageBytes(PNG.into()))]);
    paint(&view, cx);
    assert_eq!(wait_for_height(&view, cx, 0, px(16.)), px(16.));
}

#[gpui::test]
fn a_picture_takes_the_size_it_has_on_disk(cx: &mut TestAppContext) {
    let path = picture("pic.png");
    let (view, cx) = open("![[pic.png]]\nnext", cx);
    caret_away(&view, cx);
    set_embeds(&view, cx, vec![(link("pic.png"), Embed::Image(path.clone()))]);
    paint(&view, cx);
    // The picture is loaded off the main thread: the first frame falls back to
    // the box, a later one knows its size.
    assert_eq!(wait_for_height(&view, cx, 0, px(16.0)), px(16.0), "the picture on disk is 16 by 16");
}

#[gpui::test]
fn pictures_retry_failures_and_reload_changes_without_resetting_unchanged_sizes(cx: &mut TestAppContext) {
    let path = picture("pic.png");
    std::fs::write(&path, b"garbage").unwrap();
    let (view, cx) = open("![[pic.png]]\nnext", cx);
    caret_away(&view, cx);
    let embeds = vec![(link("pic.png"), Embed::Image(path.clone()))];
    set_embeds(&view, cx, embeds.clone());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        cx.run_until_parked();
        paint(&view, cx);
        if view.read_with(cx, |v, _| v.state.borrow().embed.pictures.get(&path) == Some(&None)) {
            break;
        }
        assert!(std::time::Instant::now() < deadline);
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(height(&view, cx, 0), px(44.));
    std::fs::write(&path, PNG).unwrap();
    set_embeds(&view, cx, embeds.clone());
    wait_for_height(&view, cx, 0, px(16.));
    set_embeds(&view, cx, embeds.clone());
    paint(&view, cx);
    assert_eq!(height(&view, cx, 0), px(16.));
    let png = [
        137, 80, 78, 71, 13, 10, 26, 10, 0, 0, 0, 13, 73, 72, 68, 82, 0, 0, 0, 32, 0, 0, 0, 8, 8, 6, 0, 0, 0, 152, 133,
        253, 175, 0, 0, 0, 26, 73, 68, 65, 84, 120, 156, 99, 248, 207, 192, 240, 127, 32, 49, 195, 168, 3, 70, 29, 48,
        234, 128, 129, 118, 0, 0, 56, 68, 254, 16, 62, 188, 114, 113, 0, 0, 0, 0, 73, 69, 78, 68, 174, 66, 96, 130,
    ];
    std::fs::write(&path, png).unwrap();
    set_embeds(&view, cx, embeds);
    wait_for_height(&view, cx, 0, px(8.));
}

#[gpui::test]
fn an_embedded_note_draws_a_box_as_high_as_its_text(cx: &mut TestAppContext) {
    let text: String = (0..100).map(|line| format!("line {line}\n")).collect();
    let (view, cx) = open("![[Note]]\nnext", cx);
    caret_away(&view, cx);
    set_embeds(&view, cx, vec![(link("Note"), Embed::Note { name: "Note".to_owned(), text })]);
    paint(&view, cx);

    let box_height = height(&view, cx, 0);
    assert!(box_height > px(44.0), "the box holds text: {box_height}");
    assert!(box_height >= px(100. * 24.), "all 100 lines have their room: {box_height}");
    assert!(top(&view, cx, 1) >= box_height, "the next line is below the box");
}

#[gpui::test]
fn a_click_on_the_name_of_an_embedded_note_opens_it(cx: &mut TestAppContext) {
    let (view, cx) = open("![[Note]]\nnext", cx);
    caret_away(&view, cx);
    set_embeds(&view, cx, vec![(link("Note"), Embed::Note { name: "Note".to_owned(), text: "body".to_owned() })]);
    paint(&view, cx);
    let log = events(&view, cx);

    let box_height = height(&view, cx, 0);
    click_box(&view, cx, 0, box_height - px(16.0));
    assert_eq!(opened(&log), Some("Note".to_owned()));

    // Clicking the editable body, unlike the title, does not open the note.
    log.borrow_mut().clear();
    let (body, _) = view.read_with(cx, |editor, _| editor.embed_passage(0)).expect("editable body");
    cx.simulate_click(body.center(), Modifiers::none());
    assert_eq!(opened(&log), None);
    assert_eq!(opened_url(&log), None);
}

#[gpui::test]
fn a_click_on_the_box_of_a_file_opens_it(cx: &mut TestAppContext) {
    let (view, cx) = open("![[doc.pdf]]\nnext", cx);
    caret_away(&view, cx);
    set_embeds(&view, cx, vec![(link("doc.pdf"), Embed::File { name: "doc.pdf".to_owned() })]);
    paint(&view, cx);
    let log = events(&view, cx);
    click_box(&view, cx, 0, px(10.0));
    assert_eq!(opened(&log), Some("doc.pdf".to_owned()));
}

#[gpui::test]
fn a_picture_from_the_web_is_no_embed_and_opens_its_url(cx: &mut TestAppContext) {
    let url = "https://e.org/p.png";
    let (view, cx) = open(&format!("![x]({url})\nnext"), cx);
    caret_away(&view, cx);
    paint(&view, cx);
    assert!(view.read_with(cx, |view, _| view.embeds()).is_empty());

    let log = events(&view, cx);
    click_box(&view, cx, 0, px(10.0));
    assert_eq!(opened_url(&log), Some(url.to_owned()));
    assert_eq!(opened(&log), None);
}

#[gpui::test]
fn typing_an_embed_tells_the_host_its_embeds_changed(cx: &mut TestAppContext) {
    let (view, cx) = open("", cx);
    let log = events(&view, cx);
    focus(&view, cx);

    cx.simulate_input("![[b]]");
    paint(&view, cx);
    assert!(embeds_changed(&log), "a new embed: {:?}", log.borrow());

    // A letter next to it changes no embed.
    log.borrow_mut().clear();
    cx.simulate_input(" x");
    paint(&view, cx);
    assert!(!embeds_changed(&log), "no embed changed: {:?}", log.borrow());

    // Text set from the disk is no edit of the user.
    log.borrow_mut().clear();
    view.update(cx, |view, cx| view.set_text("![[c]]".to_owned(), cx));
    paint(&view, cx);
    assert!(!embeds_changed(&log), "set text: {:?}", log.borrow());
}

#[gpui::test]
fn typing_above_an_embed_reuses_links_and_placement(cx: &mut TestAppContext) {
    let (view, cx) = open("before\n![[Note]]", cx);
    focus(&view, cx);
    let link = view.read_with(cx, |view, _| view.embeds().remove(0));
    let old_range = link.range.clone();
    set_embeds(&view, cx, vec![(link, Embed::Note { name: "Note".into(), text: "Body".into() })]);
    paint(&view, cx);
    let log = events(&view, cx);
    let parses = view.read_with(cx, |view, _| view.markdown_embed_parses());

    cx.simulate_input("x");
    assert!(!embeds_changed(&log));
    let new_start = old_range.start + 1;
    view.read_with(cx, |view, _| {
        let links = view.embeds();
        assert_eq!(links.first().unwrap().range, new_start..old_range.end + 1);
        assert_eq!(view.markdown_embed_parses(), parses);
        let whole = gpui::Bounds::new(point(px(0.), px(0.)), size(px(WIDTH), px(HEIGHT)));
        assert!(view.state.borrow().embed.placed_bounds(new_start, whole).is_some());
    });

    view.update(cx, |view, cx| view.move_to(new_start + 3, cx));
    paint(&view, cx);
    cx.simulate_input("A");
    assert!(embeds_changed(&log));
    view.read_with(cx, |view, _| {
        assert_eq!(view.embeds().first().unwrap().target, "ANote");
        assert_eq!(view.markdown_embed_parses(), parses + 1);
    });
}

#[gpui::test]
fn source_mode_draws_the_source_of_an_embed(cx: &mut TestAppContext) {
    let path = picture("pic.png");
    let (view, cx) = open(ALONE, cx);
    caret_away(&view, cx);
    set_embeds(&view, cx, vec![(link("pic.png"), Embed::Image(path))]);
    paint(&view, cx);
    assert_eq!(height(&view, cx, 0), px(80.0));

    view.update(cx, |view, cx| view.set_mode(Mode::Source, cx));
    paint(&view, cx);
    let line = view.read_with(cx, |view, _| view.layout.borrow().line_height());
    assert_eq!(height(&view, cx, 0), line, "a source line is as tall as its text");
    assert_eq!(drawn(&view, cx, 0).as_deref(), Some("![[pic.png|120x80]]"));
}

#[gpui::test]
fn the_arrows_pass_a_line_with_a_picture_below_it(cx: &mut TestAppContext) {
    let path = picture("pic.png");
    let (view, cx) = open("top\n![[pic.png|120x80]]\nnext", cx);
    focus(&view, cx);
    set_embeds(&view, cx, vec![(link("pic.png"), Embed::Image(path))]);
    paint(&view, cx);
    let line = |view: &Entity<Editor>, cx: &mut VisualTestContext| {
        view.read_with(cx, |view, _| view.text().get(..view.buffer.cursor()).unwrap().matches('\n').count())
    };
    for (key, want) in [("down", 1), ("down", 2), ("up", 1), ("up", 0)] {
        cx.simulate_keystrokes(key);
        paint(&view, cx);
        assert_eq!(line(&view, cx), want, "{key}");
    }
}

#[test]
fn the_host_of_an_address_has_no_user_port_or_path() {
    for (address, host) in [
        ("https://pictures.example.org:8080/a/b.png?x=1", "pictures.example.org"),
        ("http://user:secret@e.org/p.png", "e.org"),
        ("https://[::1]:80/p.png", "::1"),
        ("https://e.org?p.png", "e.org"),
    ] {
        assert_eq!(host_of(address), host, "{address}");
    }
}

#[gpui::test]
fn the_box_of_a_web_picture_without_an_answer_loads_it_or_every_picture_of_its_host(cx: &mut TestAppContext) {
    let url = "https://pictures.example.org:8080/a/b.png?x=1";
    for mode in [Mode::LivePreview, Mode::Reading] {
        let (view, cx) = open(&format!("![[{url}]]\nnext"), cx);
        view.update(cx, |view, cx| {
            view.set_mode(mode, cx);
            view.move_to_end(cx);
        });
        paint(&view, cx);
        // `paint` draws the editor a second time into the frame of the window: a frame of its own registers each
        // mouse listener once.
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        let log = events(&view, cx);
        let buttons = view.read_with(cx, |view, _| view.web_picture_buttons());
        let labels: Vec<_> = buttons.iter().map(|(label, _, always)| (label.as_str(), *always)).collect();
        assert_eq!(labels, [("Load this picture", false), ("Always from pictures.example.org", true)], "{mode:?}");
        let column = view.read_with(cx, |view, _| view.column.get());
        let origin = point(column.left(), column.top() + px(PADDING));
        for (_, button, _) in &buttons {
            assert!(button.top() > origin.y && button.bottom() < origin.y + BOX, "inside the box: {button:?}");
            cx.simulate_click(button.center(), Modifiers::none());
        }
        let loads: Vec<_> =
            log.borrow().iter().filter(|event| matches!(event, EditorEvent::LoadWebPicture { .. })).cloned().collect();
        assert_eq!(
            loads,
            [
                EditorEvent::LoadWebPicture { address: url.into(), always_host: false },
                EditorEvent::LoadWebPicture { address: url.into(), always_host: true },
            ],
            "{mode:?}"
        );
        // Beside the buttons the box opens the address as before.
        cx.simulate_click(origin + point(PAD + px(2.), BOX / 2.), Modifiers::none());
        assert!(log.borrow().iter().any(|event| matches!(event, EditorEvent::OpenUrl(open) if open == url)));
        // An answer takes the buttons away.
        view.update(cx, |view, cx| view.set_web_pictures(vec![(url.into(), WebPicture::Failed("No".into()))], cx));
        paint(&view, cx);
        assert!(view.read_with(cx, |view, _| view.web_picture_buttons()).is_empty(), "{mode:?}");
    }
}
