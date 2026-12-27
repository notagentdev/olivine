use super::*;
use gpui::{AnyView, Entity, Modifiers, TestAppContext, VisualTestContext, point, size};
use lopdf::{Stream, dictionary};
use std::{cell::RefCell, rc::Rc};

fn document() -> Vec<u8> {
    let mut pdf = lopdf::Document::with_version("1.6");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {"Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Helvetica"});
    let text = pdf.add_object(Stream::new(dictionary! {}, b"BT /F1 14 Tf 10 60 Td (Hi hi hill) Tj ET".to_vec()));
    let first = pdf.add_object(dictionary! {"Type"=>"Page", "Parent"=>pages, "Contents"=>text,
    "Resources"=>dictionary! {"Font"=>dictionary! {"F1"=>font}}});
    let note = pdf.add_object(dictionary! {"Subtype"=>"Text", "Rect"=>vec![20.into(),480.into(),80.into(),520.into()],
    "T"=>lopdf::text_string("Ana"), "Contents"=>lopdf::text_string("Read this")});
    let mark =
        pdf.add_object(dictionary! {"Subtype"=>"Highlight", "Rect"=>vec![20.into(),80.into(),80.into(),120.into()]});
    let last = pdf.add_object(dictionary! {"Type"=>"Page", "Parent"=>pages,"Annots"=>vec![note.into(),mark.into()]});
    pdf.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages", "Kids"=>vec![first.into(),last.into()], "Count"=>2,
        "MediaBox"=>vec![0.into(),0.into(),400.into(),600.into()]}
        .into(),
    );
    let chapter =
        pdf.add_object(dictionary! {"Title"=>lopdf::text_string("Intro"), "Dest"=>vec![first.into(),"Fit".into()]});
    let root =
        pdf.add_object(dictionary! {"Type"=>"Catalog", "Pages"=>pages, "Outlines"=>dictionary! {"First"=>chapter}});
    pdf.trailer.set("Root", root);
    let mut bytes = vec![];
    pdf.save_to(&mut bytes).unwrap();
    bytes
}

struct Reader<'a> {
    view: Entity<PdfView>,
    cx: &'a mut VisualTestContext,
}

impl<'a> Reader<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        let (view, cx) = cx.add_window_view(|w, cx| {
            let view = PdfView::new(
                "Book".into(),
                document(),
                crate::Options { use_wikilinks: true, ..Default::default() },
                cx,
            );
            w.focus(&view.focus);
            view
        });
        cx.simulate_resize(size(px(800.), px(600.)));
        cx.run_until_parked();
        let mut reader = Self { view, cx };
        reader.paint();
        reader
    }

    fn paint(&mut self) {
        self.cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| AnyView::from(self.view.clone()));
        self.cx.update(|window, _| window.refresh());
    }

    fn click(&mut self, label: &'static str) {
        let point = self.cx.debug_bounds(label).unwrap_or_else(|| panic!("missing {label}")).center();
        self.cx.simulate_click(point, Modifiers::none());
        self.paint();
    }

    fn right(&mut self, label: &'static str) {
        let point = self.cx.debug_bounds(label).unwrap().center();
        self.cx.simulate_mouse_down(point, MouseButton::Right, Modifiers::none());
        self.cx.simulate_mouse_up(point, MouseButton::Right, Modifiers::none());
        self.paint();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.paint();
    }

    fn read<R>(&self, f: impl FnOnce(&PdfView) -> R) -> R {
        self.view.read_with(self.cx, |view, _| f(view))
    }
}

#[gpui::test]
fn find_refreshes_when_the_document_pages_change(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.keys("secondary-f h i");
    assert_eq!(r.read(|v| v.find.len()), 3);
    r.view.update(r.cx, |v, cx| crate::session::open(v, vec![], None, cx));
    r.paint();
    assert!(r.read(|v| v.find.is_empty()));
    r.view.update(r.cx, |v, cx| crate::session::open(v, document(), None, cx));
    r.cx.run_until_parked();
    r.paint();
    assert_eq!(r.read(|v| v.find.len()), 3);
}

#[gpui::test]
fn sidebar_remembers_outline_and_outside_click_dismisses_display(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("Sidebar");
    r.click("Outline");
    r.click("Sidebar");
    r.click("Sidebar");
    assert!(r.cx.debug_bounds("section-0").is_some());
    r.click("Display");
    r.click("Sidebar");
    assert!(!r.read(|v| v.chrome.display));
    r.cx.update(|w, cx| r.view.update(cx, |v, cx| fit_height(v, w, cx)));
    assert_eq!(r.read(|v| v.zoom), Zoom::FitHeight);
}

#[gpui::test]
fn toolbar_page_zoom_history_and_display(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("page-field");
    r.keys("a 2 0 backspace");
    assert_eq!(r.read(|v| v.chrome.page.value.clone()), "2");
    r.keys("enter");
    assert_eq!(r.read(surface::current_page), Some(1));
    r.click("Back");
    assert_eq!(r.read(surface::current_page), Some(0));
    r.click("Forward");
    assert_eq!(r.read(surface::current_page), Some(1));
    r.click("Zoom out");
    let small = r.read(|v| v.layout.as_ref().unwrap().scale);
    r.click("Zoom in");
    assert!(r.read(|v| v.layout.as_ref().unwrap().scale) > small);
    r.click("Display");
    r.keys("escape");
    assert!(!r.read(|v| v.chrome.display));
    for (option, zoom, spread) in [
        ("Fit height", Zoom::FitHeight, Spread::Single),
        ("Fit width", Zoom::FitWidth, Spread::Single),
        ("Two pages, odd left", Zoom::FitWidth, Spread::OddLeft),
        ("Two pages, even left", Zoom::FitWidth, Spread::EvenLeft),
        ("Single page", Zoom::FitWidth, Spread::Single),
        ("Adapt to theme", Zoom::FitWidth, Spread::Single),
    ] {
        r.click("Display");
        assert!(r.read(|v| v.chrome.display));
        r.click(option);
        assert!(!r.read(|v| v.chrome.display), "{option}");
        assert_eq!(r.read(|v| (v.zoom, v.spread)), (zoom, spread), "{option}");
    }
    assert!(r.read(|v| v.options.adapt_to_theme));
}

#[gpui::test]
fn invalid_or_cancelled_page_numbers_do_not_navigate(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("page-field");
    r.keys("2 enter");
    for keys in ["0 enter", "9 9 9 enter", "1 escape"] {
        r.click("page-field");
        r.keys(keys);
        assert_eq!(r.read(surface::current_page), Some(1), "{keys}");
    }
    r.click("Back");
    assert_eq!(r.read(surface::current_page), Some(0));
}

#[gpui::test]
fn sidebar_switch_jump_and_copy_links(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    let copies = Rc::new(RefCell::new(Vec::new()));
    let emitted = copies.clone();
    r.cx.update(|_, app| {
        app.subscribe(&r.view, move |_, event: &PdfEvent, _| {
            if let PdfEvent::Copy(text) = event {
                emitted.borrow_mut().push(text.clone());
            }
        })
        .detach()
    });
    r.click("Sidebar");
    assert!(r.read(|v| v.chrome.sidebar));
    r.click("thumb-1");
    assert_eq!(r.read(surface::current_page), Some(1));
    r.right("thumb-1");
    assert!(r.read(|v| v.chrome.copy.is_some()));
    r.keys("escape");
    assert!(r.read(|v| v.chrome.copy.is_none()));
    assert!(copies.borrow().is_empty());
    r.right("thumb-1");
    r.click("Copy page link");
    r.click("Outline");
    assert!(r.read(|v| v.chrome.tab == Tab::Outline));
    r.click("section-0");
    assert_eq!(r.read(surface::current_page), Some(0));
    r.right("section-0");
    r.click("Copy section link");
    assert_eq!(*copies.borrow(), ["[[Book.pdf#page=2|Book, page 2]]", "[[Book.pdf#page=1|Intro]]"]);
    r.click("Annotations");
    assert!(r.read(|v| v.session.annotations(1).first().unwrap().author.as_deref() == Some("Ana")));
    r.click("filter-Text");
    assert!(r.read(|v| v.chrome.kind.as_deref() == Some("Text")));
    r.click("annotation-5");
    assert_eq!(r.read(surface::current_page), Some(1));
    r.right("annotation-5");
    r.click("Copy link");
    assert_eq!(copies.borrow().last().unwrap(), "[[Book.pdf#page=2&annotation=5R|Book, page 2]]");
    r.view.update(r.cx, |view, cx| view.set_options(crate::Options::default(), cx));
    r.paint();
    r.right("annotation-5");
    r.click("Copy link");
    assert_eq!(copies.borrow().last().unwrap(), "[Book, page 2](Book.pdf#page=2&annotation=5R)");
    r.click("filter-Text");
    assert!(r.read(|v| v.chrome.kind.is_none()));
    r.click("Thumbnails");
    assert!(r.read(|v| v.chrome.tab == Tab::Thumbnails));
    r.click("Sidebar");
    assert!(!r.read(|v| v.chrome.sidebar));
}

#[gpui::test]
fn embed_shows_toolbar_on_hover(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.view.update(r.cx, |view, cx| view.set_options(crate::Options { embedded: true, ..Default::default() }, cx));
    r.paint();
    r.cx.simulate_mouse_move(point(px(300.), px(100.)), None, Modifiers::none());
    r.paint();
    r.click("Search");
    assert!(r.read(|v| v.chrome.finding));
    r.click("Close find");
    assert!(!r.read(|v| v.chrome.finding));
    // The display menu inside the deferred embed toolbar is not deferred again (gpui would panic).
    r.cx.simulate_mouse_move(point(px(300.), px(100.)), None, Modifiers::none());
    r.paint();
    r.click("Display");
    assert!(r.read(|v| v.chrome.display));
    r.click("Fit height");
    assert!(!r.read(|v| v.chrome.display));
}

#[gpui::test]
fn find_query_options_steps_and_close(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.keys("secondary-f");
    assert!(r.read(|v| v.chrome.finding));
    r.keys("h i");
    assert_eq!(r.read(|v| v.find.len()), 3);
    r.keys("shift-enter");
    assert_eq!(r.read(|v| v.find.index()), 2);
    r.keys("enter");
    assert_eq!(r.read(|v| v.find.index()), 0);
    r.click("Next");
    assert_eq!(r.read(|v| v.find.index()), 1);
    r.click("Previous");
    assert_eq!(r.read(|v| v.find.index()), 0);
    r.click("Highlight all");
    assert_eq!(r.read(|v| v.find.highlights(0).count()), 3);
    r.click("Match case");
    assert_eq!(r.read(|v| v.find.len()), 2);
    r.click("Whole words");
    assert_eq!(r.read(|v| v.find.len()), 1);
    r.click("Match accents");
    assert!(r.read(|v| v.chrome.options.accent_sensitive));
    r.click("query");
    r.keys("space x");
    assert!(r.read(|v| v.find.is_empty()));
    r.keys("backspace backspace");
    assert_eq!(r.read(|v| v.find.len()), 1);
    r.cx.update(|_, app| app.write_to_clipboard(gpui::ClipboardItem::new_string("ll".into())));
    r.keys("secondary-v");
    assert_eq!(r.read(|v| v.chrome.query.value.clone()), "hill");
    r.keys("escape");
    assert!(r.read(|v| !v.chrome.finding && v.find.is_empty()));
    r.click("Search");
    assert!(r.read(|v| v.chrome.finding));
    r.click("Close find");
    assert!(!r.read(|v| v.chrome.finding));
}
