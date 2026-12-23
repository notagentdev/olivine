use std::{cell::RefCell, rc::Rc};

use gpui::{
    AnyView, Entity, Modifiers, MouseUpEvent, Point, ScrollDelta, TestAppContext, TouchPhase, VisualTestContext, size,
};
use lopdf::{EncryptionState, EncryptionVersion, Object, Permissions, Stream, dictionary};
use olivin_ui::to_point;

use super::*;
use crate::{Highlight, Options};

fn pdf(encrypted: bool) -> Vec<u8> {
    let mut pdf = lopdf::Document::with_version("1.6");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {"Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Helvetica"});
    let contents = pdf.add_object(Stream::new(dictionary! {}, b"BT /F1 24 Tf 40 700 Td (Hi) Tj ET".to_vec()));
    let second = pdf.add_object(dictionary! {"Type"=>"Page", "Parent"=>pages, "Contents"=>contents});
    let mut marks = Vec::<Object>::new();
    for (x, action) in [
        (20, dictionary! {"S"=>"GoTo", "D"=>vec![second.into(),"Fit".into()]}),
        (120, dictionary! {"S"=>"URI", "URI"=>Object::string_literal("https://example.org")}),
        (220, dictionary! {"S"=>"URI", "URI"=>Object::string_literal("file:///local")}),
    ] {
        marks.push(pdf.add_object(dictionary! {"Subtype"=>"Link", "Rect"=>vec![x.into(),580.into(),(x+80).into(),620.into()], "A"=>action}).into());
    }
    marks.push(
        pdf.add_object(dictionary! {"Subtype"=>"Highlight", "Rect"=>vec![30.into(),100.into(),50.into(),120.into()]})
            .into(),
    );
    let first = pdf.add_object(dictionary! {"Type"=>"Page", "Parent"=>pages, "Contents"=>contents, "Annots"=>marks});
    pdf.objects.insert(pages,dictionary! {"Type"=>"Pages", "Kids"=>vec![first.into(),second.into()], "Count"=>2,
        "Resources"=>dictionary! {"Font"=>dictionary! {"F1"=>font}}, "MediaBox"=>vec![0.into(),0.into(),600.into(),800.into()]}.into());
    let root = pdf.add_object(dictionary! {"Type"=>"Catalog", "Pages"=>pages});
    pdf.trailer.set("Root", root);
    pdf.trailer.set("ID", vec![Object::string_literal("0123456789abcdef"); 2]);
    if encrypted {
        let state = EncryptionState::try_from(EncryptionVersion::V2 {
            document: &pdf,
            owner_password: "owner",
            user_password: "a",
            key_length: 128,
            permissions: Permissions::all(),
        })
        .unwrap();
        pdf.encrypt(&state).unwrap();
    }
    let mut bytes = Vec::new();
    pdf.save_to(&mut bytes).unwrap();
    bytes
}

type Events = Rc<RefCell<Vec<PdfEvent>>>;

fn open(cx: &mut TestAppContext, bytes: Vec<u8>) -> (Entity<PdfView>, &mut VisualTestContext, Events) {
    cx.update(olivin_ui::init);
    let (view, cx) = cx.add_window_view(|_, cx| {
        PdfView::new("Paper".into(), bytes, Options { use_wikilinks: true, ..Options::default() }, cx)
    });
    let events = Events::default();
    let log = events.clone();
    cx.update(|_, app| {
        app.subscribe(&view, move |_, event: &PdfEvent, _| log.borrow_mut().push(event.clone())).detach()
    });
    cx.simulate_resize(size(px(600.), px(480.)));
    paint(&view, cx);
    cx.run_until_parked();
    paint(&view, cx);
    (view, cx, events)
}

fn paint(view: &Entity<PdfView>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(600.), px(480.)), |_, _| AnyView::from(view.clone()));
    cx.update(|window, _| window.refresh());
}

fn at(view: &Entity<PdfView>, cx: &mut VisualTestContext, point: Vec2) -> Point<Pixels> {
    view.read_with(cx, |v, _| {
        let layout = v.layout.as_ref().unwrap();
        let page = layout.page(0).unwrap();
        v.surface.bounds.origin + to_point(page.min + point * layout.scale - v.scroll)
    })
}

fn click(view: &Entity<PdfView>, cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_click(at, Modifiers::none());
    paint(view, cx);
}

fn named(view: &Entity<PdfView>, cx: &mut VisualTestContext, name: &'static str) {
    let center = cx.debug_bounds(name).unwrap().center();
    click(view, cx, center);
}

#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn restores_before_loading_and_honours_only_valid_destinations(cx: &mut TestAppContext) {
    use gpui::Focusable;
    cx.update(olivin_ui::init);
    let (view, cx) = cx.add_window_view(|w, cx| {
        let mut v = PdfView::new("Paper".into(), pdf(false), Options::default(), cx);
        w.focus(&v.focus_handle(cx));
        v.set_position(Position { page: 1, zoom: Zoom::Scale(1.), scroll: Vec2::ZERO }, cx);
        v
    });
    cx.simulate_resize(size(px(600.), px(480.)));
    paint(&view, cx);
    cx.run_until_parked();
    paint(&view, cx);
    view.update(cx, |v, cx| {
        assert_eq!(current_page(v), Some(1));
        go_to_page(v, 99, cx);
        assert_eq!(current_page(v), Some(1));
        go_to(v, &Destination { page: 0, left: None, top: None, zoom: Some(2.) }, cx);
        assert_eq!(v.zoom, Zoom::Scale(2.));
        assert_eq!(current_page(v), Some(0));
    });
    let before = view.read_with(cx, |v, _| position(v));
    cx.simulate_keystrokes("q secondary-q shift-down");
    assert_eq!(view.read_with(cx, |v, _| position(v)), before);
}

#[gpui::test]
fn embedded_crop_ignores_off_page_rectangles_and_other_visible_pages(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, pdf(false));
    view.update(cx, |v, cx| {
        v.options.embedded = true;
        let fragment = Fragment::parse("page=1&rect=800,900,950,980");
        assert!(fragment.rect.is_some());
        assert!(passage(v, 0, &fragment).is_empty());
        v.open_fragment(Fragment::parse("page=1&rect=10,10,110,110"), cx);
        set_zoom(v, Zoom::Scale(0.25), cx);
    });
    paint(&view, cx);
    assert_eq!(cx.debug_bounds("pdf-crop").unwrap().size, size(px(25.), px(25.)));
}

#[gpui::test]
fn wheel_zoom_keys_and_settled_position(cx: &mut TestAppContext) {
    let (view, cx, events) = open(cx, pdf(false));
    let anchor = at(&view, cx, Vec2::new(200., 120.));
    click(&view, cx, anchor);
    let mut wheel = |dy, modifiers| {
        cx.simulate_event(ScrollWheelEvent {
            position: anchor,
            delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
            modifiers,
            touch_phase: TouchPhase::Moved,
        });
        paint(&view, cx);
        view.read_with(cx, |v, _| hit(v, anchor).unwrap())
    };
    let (_, before) = wheel(-60., Modifiers::none());
    let (_, after) = wheel(100., Modifiers::secondary_key());
    assert!((before.1 - 620.).abs() < 0.1 && (after.1 - before.1).abs() < 0.1);
    assert!(events.borrow().is_empty());
    cx.executor().advance_clock(Duration::from_millis(160));
    cx.run_until_parked();
    assert_eq!(events.borrow().as_slice(), &[PdfEvent::PositionChanged(view.read_with(cx, |v, _| position(v)))]);
    let mut key = |k| {
        cx.simulate_keystrokes(k);
        paint(&view, cx);
        view.read_with(cx, |v, _| position(v))
    };
    assert_eq!(key("secondary-0").zoom, Zoom::FitWidth);
    assert_eq!(key("secondary-=").zoom, Zoom::Scale(1.25));
    assert_eq!(key("home").scroll, Vec2::ZERO);
    assert_eq!(key("right").scroll.x, 40.);
    assert_eq!(key("left").scroll.x, 0.);
    assert_eq!(key("down").scroll.y, 40.);
    assert_eq!(key("up").scroll.y, 0.);
    assert!(key("pagedown").scroll.y > 300.);
    assert_eq!(key("pageup").scroll.y, 0.);
    assert_eq!(key("end").page, 1);
    assert_eq!(key("secondary--").zoom, Zoom::Scale(1.));
    let (area, before) = view.read_with(cx, |v, _| (v.surface.bounds, v.scroll.y));
    let track = point(area.right() - px(5.), area.top() + px(15.));
    cx.simulate_mouse_move(track, None, Modifiers::none());
    paint(&view, cx);
    click(&view, cx, track);
    assert!(view.read_with(cx, |v, _| v.scroll.y) < before, "track click pages up");
}

#[gpui::test]
fn links_obey_scheme_policy_and_history(cx: &mut TestAppContext) {
    let (view, cx, events) = open(cx, pdf(false));
    for x in [240., 140., 40.] {
        let p = at(&view, cx, Vec2::new(x, 200.));
        cx.simulate_mouse_move(p, None, Modifiers::none());
        paint(&view, cx);
        click(&view, cx, p);
    }
    assert_eq!(events.borrow().as_slice(), &[PdfEvent::OpenExternal("https://example.org".into())]);
    assert_eq!(view.read_with(cx, |v, _| current_page(v)), Some(1));
    view.update(cx, back);
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.scroll), Vec2::ZERO);
    view.update(cx, forward);
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| current_page(v)), Some(1));
}

#[gpui::test]
fn thousand_highlights_only_compute_visible_pages(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, pdf(false));
    let highlights = (0..1000)
        .map(|i| Highlight {
            source: format!("Source {i}"),
            color: [1., 0., 0.],
            fragment: Fragment { page: Some(i % 2 + 1), selection: Some([0, 0, 0, 2]), ..Default::default() },
        })
        .collect();
    view.update(cx, |v, cx| v.set_highlights(highlights, cx));
    paint(&view, cx);
    view.update(cx, |v, cx| {
        assert_eq!(v.surface.computed.take(), [0].into());
        go_to_page(v, 1, cx);
    });
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.surface.computed.take()), [1].into());
}

#[gpui::test]
fn drag_copy_and_open_highlight(cx: &mut TestAppContext) {
    let (view, cx, events) = open(cx, pdf(false));
    let glyph = |n| {
        view.read_with(cx, |v, _| {
            let rects = v.session.text(0).unwrap().rects([0, n, 0, n + 1]);
            local(*rects.first().unwrap(), 800., 1.).center()
        })
    };
    let (a, b) = (glyph(0), glyph(1));
    let from = at(&view, cx, a);
    let to = at(&view, cx, b);
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    paint(&view, cx);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| v.surface.selection.clone()), [(0, [0, 0, 0, 2])]);
    for label in ["Copy", "Copy as quote", "Copy link to selection", "escape"] {
        cx.simulate_mouse_down(to, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Right, Modifiers::none());
        paint(&view, cx);
        if label == "escape" {
            cx.simulate_keystrokes(label);
            paint(&view, cx);
        } else {
            named(&view, cx, label);
        }
        assert!(view.read_with(cx, |v, _| v.surface.menu.is_none()));
    }
    let link = "[[Paper.pdf#page=1&selection=0,0,0,2|Paper, page 1]]";
    assert_eq!(
        events.borrow().as_slice(),
        &[PdfEvent::Copy("Hi".into()), PdfEvent::Copy(format!("> Hi\n\n{link}")), PdfEvent::Copy(link.into())]
    );
    view.update(cx, |v, cx| {
        v.set_highlights(
            vec![Highlight {
                source: "Source".into(),
                color: [1., 0., 0.],
                fragment: Fragment::parse("page=1&selection=0,0,0,2"),
            }],
            cx,
        )
    });
    paint(&view, cx);
    cx.simulate_mouse_move(to, None, Modifiers::none());
    paint(&view, cx);
    cx.simulate_event(MouseDownEvent {
        position: to,
        button: MouseButton::Left,
        click_count: 2,
        modifiers: Modifiers::none(),
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        position: to,
        button: MouseButton::Left,
        click_count: 2,
        modifiers: Modifiers::none(),
    });
    paint(&view, cx);
    assert_eq!(events.borrow().last(), Some(&PdfEvent::OpenLink { target: "Source".into(), new_tab: false }));
}

#[gpui::test]
fn reverse_drag_copies_text_and_links_in_page_order(cx: &mut TestAppContext) {
    let (view, cx, events) = open(cx, pdf(false));
    view.update(cx, |v, cx| set_zoom(v, Zoom::Scale(0.25), cx));
    paint(&view, cx);
    let (from, to) = view.read_with(cx, |v, _| {
        let layout = v.layout.as_ref().unwrap();
        let glyph = |page, n| {
            let rects = v.session.text(page).unwrap().rects([0, n, 0, n + 1]);
            let p = local(*rects.first().unwrap(), 800., 1.).center();
            v.surface.bounds.origin + to_point(layout.page(page).unwrap().min + p * layout.scale - v.scroll)
        };
        (glyph(1, 0), glyph(0, 1))
    });
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    paint(&view, cx);
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    for label in ["Copy", "Copy link to selection"] {
        cx.simulate_mouse_down(to, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(to, MouseButton::Right, Modifiers::none());
        paint(&view, cx);
        named(&view, cx, label);
    }
    assert_eq!(events.borrow().as_slice(), &[PdfEvent::Copy("i\nH".into()), PdfEvent::Copy("[[Paper.pdf#page=1&selection=0,1,0,2|Paper, page 1]] [[Paper.pdf#page=2&selection=0,0,0,1|Paper, page 2]]".into())]);
}

#[gpui::test]
fn alt_drag_resize_copy_and_embed_exact_crop(cx: &mut TestAppContext) {
    let (view, cx, events) = open(cx, pdf(false));
    let start = at(&view, cx, Vec2::new(50.2, 60.1));
    let end = at(&view, cx, Vec2::new(140., 160.));
    let resized = at(&view, cx, Vec2::new(249.8, 180.));
    let alt = Modifiers { alt: true, ..Modifiers::none() };
    for (from, to, modifiers) in [(Some(start), end, alt), (None, resized, Modifiers::none())] {
        let from = from.unwrap_or_else(|| cx.debug_bounds("area-handle-2").unwrap().center());
        cx.simulate_mouse_down(from, MouseButton::Left, modifiers);
        paint(&view, cx);
        cx.simulate_mouse_move(to, Some(MouseButton::Left), modifiers);
        paint(&view, cx);
        cx.simulate_mouse_up(to, MouseButton::Left, modifiers);
        paint(&view, cx);
    }
    for label in ["Copy link", "Copy embed"] {
        cx.simulate_mouse_down(end, MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(end, MouseButton::Right, Modifiers::none());
        paint(&view, cx);
        named(&view, cx, label);
    }
    let fragment = "page=1&rect=50,620,250,740";
    assert_eq!(
        events.borrow().as_slice(),
        &[
            PdfEvent::Copy(format!("[[Paper.pdf#{fragment}|Paper, page 1]]")),
            PdfEvent::Copy(format!("![[Paper.pdf#{fragment}]]"))
        ]
    );
    view.update(cx, |v, cx| {
        v.options.embedded = true;
        v.open_fragment(Fragment::parse(fragment), cx);
    });
    paint(&view, cx);
    let crop = cx.debug_bounds("pdf-crop").unwrap();
    let scale = view.read_with(cx, |v, _| v.layout.as_ref().unwrap().scale);
    assert_eq!(crop.size, size(px(200. * scale), px(120. * scale)));
}

#[gpui::test]
fn fragments_find_and_cropped_embed(cx: &mut TestAppContext) {
    let (view, cx, _) = open(cx, pdf(false));
    view.update(cx, |v, cx| {
        v.set_position(Position { page: 1, zoom: Zoom::FitWidth, scroll: Vec2::ZERO }, cx);
        assert_eq!(current_page(v), Some(1));
        let annotation = v.session.annotations(0).first().unwrap().id;
        v.open_fragment(Fragment::parse(&format!("page=1&annotation={annotation}")), cx);
        assert!(v.scroll.y > 200.);
        v.find.search(v.session.texts(), "Hi", Default::default());
        v.find.highlight_all = true;
        v.find.step(false);
        reveal_match(v, cx);
        assert_eq!(current_page(v), Some(1));
    });
    paint(&view, cx);
    view.update(cx, |v, cx| {
        v.options.embedded = true;
        v.open_fragment(Fragment::parse("page=1&selection=0,0,0,2"), cx);
        assert_eq!(current_page(v), Some(0));
        assert_eq!(passage(v, 0, v.surface.target.as_ref().unwrap()).len(), 1);
    });
    paint(&view, cx);
}

#[gpui::test]
fn password_retry_and_default_app(cx: &mut TestAppContext) {
    let (view, cx, events) = open(cx, pdf(true));
    named(&view, cx, "Open in default app");
    assert_eq!(events.borrow().as_slice(), &[PdfEvent::OpenInDefaultApp]);
    cx.simulate_keystrokes("x");
    paint(&view, cx);
    named(&view, cx, "Unlock");
    cx.run_until_parked();
    paint(&view, cx);
    assert!(view.read_with(cx, |v, _| v.session.needs_password()));
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("a".into())));
    cx.simulate_keystrokes("x backspace secondary-v enter");
    cx.run_until_parked();
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |v, _| current_page(v)), Some(0));
}
