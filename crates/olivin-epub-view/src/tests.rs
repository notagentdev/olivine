use super::*;
use async_zip::{Compression, ZipEntryBuilder, base::write::ZipFileWriter};
use gpui::{AnyView, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use std::{cell::RefCell, rc::Rc};

fn book() -> Book {
    let bytes = futures_lite::future::block_on(async {
        let mut writer = ZipFileWriter::new(Vec::new());
        let filler = "<p>Some more writing.</p>".repeat(55);
        let first = format!(
            r#"<html><body><p><a href="second.xhtml#part">Next chapter</a></p><p><a href="https://example.org">Outside</a></p><p><a href="Other.md">Local</a></p><p>one needle</p>{filler}<img src="pic.png" alt="cover"/></body></html>"#
        );
        let second = format!(r#"<html><body><p>Two</p><p id="part">second needle</p>{filler}</body></html>"#);
        for (name, value) in [
            ("mimetype", "application/epub+zip"),
            (
                "META-INF/container.xml",
                r#"<container><rootfiles><rootfile full-path="book.opf"/></rootfiles></container>"#,
            ),
            (
                "book.opf",
                r#"<package><metadata><title>Book</title></metadata><manifest><item id="a" href="first.xhtml"/><item id="b" href="second.xhtml"/></manifest><spine><itemref idref="a"/><itemref idref="b"/></spine></package>"#,
            ),
            ("first.xhtml", &first),
            ("second.xhtml", &second),
            ("pic.png", "image"),
        ] {
            writer
                .write_entry_whole(ZipEntryBuilder::new(name.into(), Compression::Stored), value.as_bytes())
                .await
                .unwrap();
        }
        writer.close().await.unwrap()
    });
    Book::open(&bytes).unwrap()
}

struct Reader<'a> {
    view: Entity<EpubView>,
    cx: &'a mut VisualTestContext,
    log: Rc<RefCell<Vec<EpubEvent>>>,
}

impl<'a> Reader<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        cx.update(olivin_editor::init);
        let (view, cx) = cx.add_window_view(|w, cx| {
            let view = EpubView::new(book(), Options::default(), w, cx);
            w.focus(&view.focus_handle(cx));
            view
        });
        let log = Rc::new(RefCell::new(Vec::new()));
        let sink = log.clone();
        cx.update(|_, cx| {
            cx.subscribe(&view, move |_, event: &EpubEvent, _| sink.borrow_mut().push(event.clone())).detach()
        });
        cx.simulate_resize(size(px(1000.), px(600.)));
        cx.run_until_parked();
        let mut reader = Self { view, cx, log };
        reader.paint();
        reader
    }

    fn paint(&mut self) {
        self.cx.draw(point(px(0.), px(0.)), size(px(1000.), px(600.)), |_, _| AnyView::from(self.view.clone()));
        self.cx.update(|window, _| window.refresh());
    }

    fn click(&mut self, label: &'static str) {
        let point = self.cx.debug_bounds(label).unwrap_or_else(|| panic!("missing {label}")).center();
        self.cx.simulate_click(point, Modifiers::none());
        self.paint();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.paint();
    }

    fn read<R>(&self, f: impl FnOnce(&EpubView) -> R) -> R {
        self.view.read_with(self.cx, |view, _| f(view))
    }

    fn scroll(&self) -> f32 {
        self.view.read_with(self.cx, |v, cx| v.body.read(cx).scroll_top())
    }
}

#[gpui::test]
fn local_links_leave_the_reader_and_book_images_stay_local(cx: &mut TestAppContext) {
    let r = Reader::new(cx);
    r.view.read_with(r.cx, |v, cx| assert!(v.body.read(cx).embeds().iter().any(|e| e.target == "pic.png")));
    let origin = r.cx.debug_bounds("book").unwrap().origin;
    r.cx.simulate_click(origin + point(px(42.), px(139.)), Modifiers::none());
    assert!(r.log.borrow().contains(&EpubEvent::OpenLink("Other.md".into())));
}

#[gpui::test]
fn fragment_validation_and_selection_across_chapter_breaks(cx: &mut TestAppContext) {
    let r = Reader::new(cx);
    r.view.update(r.cx, |v, cx| {
        assert!(!v.open_fragment("#chapter=x", cx));
        assert!(!v.open_fragment("#chapter=9", cx));
        assert!(v.open_fragment("#chapter=1&future=true&text=Two", cx));
        v.set_position(9, 0, cx);
        assert_eq!(v.linked.as_ref().unwrap().chapter, 1);
        let start = v.starts[1];
        assert_eq!(v.selected(start..start + 3, true).as_deref(), Some("[[book.epub#chapter=1&text=Two]]"));
        assert_eq!(v.selected(start + 3..start + 4, false), None);
    });
}

#[gpui::test]
fn wheel_and_scrollbar_page_through_book(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    let book = r.cx.debug_bounds("book").unwrap();
    r.cx.simulate_event(gpui::ScrollWheelEvent {
        position: book.center(),
        delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-80.))),
        ..Default::default()
    });
    r.paint();
    let before = r.scroll();
    assert!(before > 0.);
    let track = point(book.right() - px(5.), book.bottom() - px(20.));
    r.cx.simulate_mouse_move(track, None, Modifiers::none());
    r.paint();
    r.cx.simulate_click(track, Modifiers::none());
    r.paint();
    assert!(r.scroll() > before);
}

#[gpui::test]
fn contents_position_and_appearance(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("toc-1");
    assert_eq!(r.read(|v| v.position), (1, 0));
    assert!(r.log.borrow().contains(&EpubEvent::PositionChanged { chapter: 1, offset: 0 }));
    r.click("toc-0");
    assert_eq!(r.read(|v| v.position), (0, 0));
    r.click("Contents");
    assert!(!r.read(|v| v.sidebar));
    r.click("Larger");
    assert!(r.read(|v| v.options.scale) > 1.);
    r.click("Reset");
    assert_eq!(r.read(|v| v.options.scale), 1.);
    r.click("Smaller");
    assert!(r.read(|v| v.options.scale) < 1.);
    for (name, width) in [("Narrow", 520.), ("Normal", 760.), ("Wide", 1000.)] {
        r.click(name);
        assert_eq!(r.cx.debug_bounds("book").unwrap().size.width, px(width));
    }
}

#[gpui::test]
fn reflow_keeps_the_reader_in_the_current_chapter(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("toc-1");
    for control in ["Larger", "Narrow", "Smaller", "Wide", "Reset"] {
        r.click(control);
        assert_eq!(r.read(|v| v.position.0), 1, "{control}");
    }
}

#[gpui::test]
fn reading_keys_only_with_focus(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    for (forward, back) in
        [("down", "up"), ("pagedown", "pageup"), ("right", "left"), ("space", "home"), ("end", "home")]
    {
        r.keys(forward);
        assert!(r.scroll() > 0., "{forward}");
        r.keys(back);
        assert_eq!(r.scroll(), 0., "{back}");
    }
    r.cx.update(|w, _| w.blur());
    r.keys("down right pagedown space end secondary-f");
    assert_eq!(r.scroll(), 0.);
    assert!(!r.read(|v| v.finding));
}

#[gpui::test]
fn search_across_chapters_and_restore_quotes(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.view.update(r.cx, |v, cx| {
        v.set_highlights(vec![(0, "one needle".into())], cx);
        assert!(v.open_fragment("#chapter=1&text=second%20needle", cx));
        assert_eq!(v.linked.as_ref().unwrap().chapter, 1);
    });
    r.paint();
    assert_eq!(r.read(|v| v.position.0), 1);
    r.keys("secondary-f");
    assert!(r.read(|v| v.finding));
    r.cx.simulate_input("needle");
    r.paint();
    assert_eq!(r.read(|v| v.hits.len()), 2);
    for key in ["enter", "shift-enter"] {
        r.keys(key);
        assert_eq!(r.read(|v| v.position.0), usize::from(key == "enter"));
    }
    r.click("Previous");
    assert_eq!(r.read(|v| v.current), 1);
    r.click("Next");
    assert_eq!(r.read(|v| v.current), 0);
    r.keys("escape");
    assert!(r.read(|v| !v.finding && v.hits.is_empty() && v.quotes.len() == 1));
    r.click("Find");
    r.click("Close find");
    assert!(!r.read(|v| v.finding));
}

#[gpui::test]
fn unsuccessful_find_keeps_the_chapter_and_returns_focus_on_close(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("toc-1");
    r.click("Find");
    r.cx.simulate_input("不存在🔎");
    r.paint();
    assert!(r.read(|v| v.hits.is_empty()));
    r.click("Next");
    r.click("Previous");
    r.keys("enter shift-enter home");
    assert_eq!(r.read(|v| v.position.0), 1);
    r.click("Close find");
    r.keys("home");
    assert_eq!(r.scroll(), 0.);
}

#[gpui::test]
fn copy_without_a_selection_leaves_the_clipboard_alone(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.keys("secondary-c");
    r.click("Copy");
    r.click("Copy link");
    assert!(!r.log.borrow().iter().any(|e| matches!(e, EpubEvent::Copy(_))));
}

#[gpui::test]
fn copy_selection_and_follow_links(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    let origin = r.cx.debug_bounds("book").unwrap().origin;
    r.cx.simulate_click(origin + point(px(42.), px(43.)), Modifiers::none());
    r.paint();
    assert_eq!(r.read(|v| v.position.0), 1);
    r.keys("home");
    r.cx.simulate_click(origin + point(px(42.), px(91.)), Modifiers::none());
    r.paint();
    assert!(
        r.log
            .borrow()
            .iter()
            .any(|e| matches!(e, EpubEvent::OpenExternal(url) if url.starts_with("https://example.org")))
    );
    r.keys("secondary-a secondary-c");
    r.click("Copy");
    assert_eq!(r.log.borrow().iter().filter(|e| matches!(e, EpubEvent::Copy(text) if text.starts_with("Next chapter") && text.contains("second needle"))).count(), 2);
    r.click("Copy link");
    assert!(r.log.borrow().contains(&EpubEvent::Copy("[[book.epub#chapter=0&text=Next%20chapter]]".into())));
}
