use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{AnyView, Entity, Modifiers, TestAppContext, VisualTestContext, point, px, size};

use crate::blocks::{callout, list, quote};
use crate::{Editor, EditorEvent, Mode, PADDING, WebPicture};

const URL: &str = "https://e.org/p.png";

fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(crate::init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    paint(&view, cx);
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| AnyView::from(view.clone()));
}

fn events(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<EditorEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, cx| {
        cx.subscribe(view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach();
    });
    log
}

#[gpui::test]
fn lists_markdown_wiki_and_html_addresses_once_in_text_order(cx: &mut TestAppContext) {
    let (view, cx) = open(
        "![a](https://e.org/p.png)\n![[https://e.org/q.png]]\n<img src=\"https://e.org/r.png\">\n\n![a](https://e.org/p.png)\n\n`![code](https://e.org/code.png)`",
        cx,
    );
    assert_eq!(view.read_with(cx, |view, _| view.web_pictures()), [URL, "https://e.org/q.png", "https://e.org/r.png"]);
    assert!(view.read_with(cx, |view, _| view.embeds()).is_empty());
}

#[gpui::test]
fn pasting_a_new_address_emits_one_event_but_editing_prose_does_not(cx: &mut TestAppContext) {
    let (view, cx) = open(&format!("![a]({URL})\n\ntext"), cx);
    let log = events(&view, cx);
    let focus = view.read_with(cx, |view, _| view.focus_handle.clone());
    cx.update(|window, _| window.focus(&focus));
    view.update(cx, |view, cx| view.move_to_end(cx));
    paint(&view, cx);
    cx.simulate_input(" nearby");
    assert!(!log.borrow().iter().any(|event| matches!(event, EditorEvent::EmbedsChanged)));
    cx.write_to_clipboard(gpui::ClipboardItem::new_string("\n\n![[https://e.org/another.png]]".into()));
    cx.simulate_keystrokes("secondary-v");
    assert_eq!(log.borrow().iter().filter(|event| matches!(event, EditorEvent::EmbedsChanged)).count(), 1);
    assert_eq!(view.read_with(cx, |view, _| view.web_pictures()), [URL, "https://e.org/another.png"]);
}

#[gpui::test]
fn draws_the_address_reason_or_picture_and_secondary_click_opens_the_address(cx: &mut TestAppContext) {
    let (view, cx) = open(&format!("![[{URL}]]\nnext"), cx);
    view.update(cx, |view, cx| view.set_mode(Mode::Reading, cx));
    paint(&view, cx);
    let read_box = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.web_box_for_test()).unwrap();
    let (label, reason, room) = read_box(cx);
    assert_eq!((label.as_str(), reason, room.height), (URL, None, px(44.)));

    view.update(cx, |view, cx| {
        view.set_web_pictures(vec![(URL.into(), WebPicture::Failed("Not a picture".into()))], cx)
    });
    paint(&view, cx);
    let (label, reason, room) = read_box(cx);
    assert_eq!((label.as_str(), reason.as_deref(), room.height), (URL, Some("Not a picture"), px(64.)));

    let file = std::env::temp_dir().join(format!("olivin-web-test-{}.png", std::process::id()));
    std::fs::write(&file, include_bytes!("../../../assets/app-icon/png/olivin-16.png")).unwrap();
    view.update(cx, |view, cx| view.set_web_pictures(vec![(URL.into(), WebPicture::File(file.clone()))], cx));
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        cx.run_until_parked();
        paint(&view, cx);
        if read_box(cx).2 == size(px(16.), px(16.)) {
            break;
        }
        assert!(Instant::now() < deadline, "web picture was not decoded");
        std::thread::sleep(Duration::from_millis(10));
    }

    let log = events(&view, cx);
    let column = view.read_with(cx, |view, _| view.column.get());
    cx.simulate_click(point(column.left() + px(8.), column.top() + px(PADDING + 8.)), Modifiers::secondary_key());
    assert!(log.borrow().iter().any(|event| matches!(event, EditorEvent::OpenUrl(url) if url == URL)));

    view.update(cx, |view, cx| view.set_text(format!("![[{URL}|300]]\nnext"), cx));
    paint(&view, cx);
    assert_eq!(read_box(cx).2, size(px(300.), px(300.)));
    std::fs::remove_file(file).unwrap();
}

#[gpui::test]
fn web_markdown_and_html_pictures_keep_the_room_and_inset_of_each_container(cx: &mut TestAppContext) {
    let file = std::env::temp_dir().join(format!("olivin-web-containers-{}.png", std::process::id()));
    std::fs::write(&file, include_bytes!("../../../assets/app-icon/png/olivin-16.png")).unwrap();
    for (heading, prefix, inset, right) in [
        ("", "> ", quote::INDENT, px(0.)),
        ("> [!tip] Title\n>\n", "> ", callout::PAD, callout::PAD),
        ("- Item\n\n", "  ", list::INDENT, px(0.)),
    ] {
        let gap = if prefix == "> " { ">\n" } else { "\n" };
        for markup in [format!("![a]({URL})"), format!("<img src=\"{URL}\">")] {
            let note = format!("{heading}{prefix}{markup}\n{gap}{prefix}<img src=local.png>\n\nend");
            let (view, cx) = open(&note, cx);
            view.update(cx, |view, cx| view.set_mode(Mode::Reading, cx));
            paint(&view, cx);
            view.read_with(cx, |view, _| {
                assert_eq!(view.web_pictures(), [URL]);
                let links = view.embeds();
                assert_eq!(links.len(), 1);
                assert_eq!(links[0].target, "local.png");
            });

            let geometry = |cx: &mut VisualTestContext| {
                view.read_with(cx, |view, _| {
                    let column = view.column.get();
                    let layout = view.layout.borrow();
                    let origin = view.text_origin(column);
                    let slots = layout.embed_slots(origin, column, None);
                    assert_eq!(slots.len(), 1);
                    let (start, slot) = slots[0];
                    assert!(slot.top() > (origin + layout.caret(start + prefix.len())).y);
                    let bounds = view.state.borrow().embed.placed_bounds(start, slot).unwrap();
                    assert_eq!(bounds.left(), slot.left() + inset);
                    (bounds.size, slot.size.width - inset - right)
                })
            };
            let (drawn, room) = geometry(cx);
            assert_eq!(drawn, size(room, px(44.)));

            view.update(cx, |view, cx| view.set_web_pictures(vec![(URL.into(), WebPicture::File(file.clone()))], cx));
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                cx.run_until_parked();
                paint(&view, cx);
                if geometry(cx).0 == size(px(16.), px(16.)) {
                    break;
                }
                assert!(Instant::now() < deadline, "web picture was not decoded in {note:?}");
                std::thread::sleep(Duration::from_millis(10));
            }

            view.update(cx, |view, cx| {
                view.set_web_pictures(vec![(URL.into(), WebPicture::Failed("Not a picture".into()))], cx);
            });
            paint(&view, cx);
            let (drawn, room) = geometry(cx);
            assert_eq!(drawn, size(room, px(64.)));
            let (label, reason, _) = view.read_with(cx, |view, _| view.web_box_for_test()).unwrap();
            assert_eq!((label.as_str(), reason.as_deref()), (URL, Some("Not a picture")));
        }
    }
    std::fs::remove_file(file).unwrap();
}
