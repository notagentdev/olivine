use std::{cell::RefCell, rc::Rc};

use gpui::{
    AnyView, Bounds, ClipboardItem, Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext,
    point, px, size,
};
use lopdf::{Object, Stream, dictionary};
use olivin_core::Vec2;
use olivin_pdf::{Destination, LabelRange};
use olivin_pdf_edit::{Change, Markup, Place};

use super::color;
use crate::{FileRequest, LinkPlace, Options, PdfEvent, PdfView};

/// Two pages of 600×800, a link to the second page and an address, a highlight note, and two outline entries.
fn book() -> Vec<u8> {
    let mut pdf = lopdf::Document::with_version("1.6");
    let pages = pdf.new_object_id();
    let font = pdf.add_object(dictionary! {"Type"=>"Font", "Subtype"=>"Type1", "BaseFont"=>"Helvetica"});
    let contents = pdf.add_object(Stream::new(dictionary! {}, b"BT /F1 24 Tf 40 700 Td (Hi hi hill) Tj ET".to_vec()));
    let second = pdf.add_object(dictionary! {"Type"=>"Page", "Parent"=>pages, "Contents"=>contents});
    let mut annots: Vec<Object> = Vec::new();
    for (x, action) in [
        (20, dictionary! {"S"=>"GoTo", "D"=>vec![second.into(), "Fit".into()]}),
        (120, dictionary! {"S"=>"URI", "URI"=>Object::string_literal("https://example.org")}),
        (
            240,
            dictionary! {"S"=>"GoToR", "F"=>Object::string_literal("Book.pdf"),
            "D"=>vec![0.into(), "XYZ".into(), 40.into(), 350.into(), Object::Null]},
        ),
    ] {
        annots.push(
            pdf.add_object(
                dictionary! {"Subtype"=>"Link", "Rect"=>vec![x.into(),580.into(),(x+80).into(),620.into()], "A"=>action},
            )
            .into(),
        );
    }
    annots.push(
        pdf.add_object(dictionary! {"Subtype"=>"Highlight", "Rect"=>vec![30.into(),680.into(),50.into(),700.into()]})
            .into(),
    );
    // Over the word of the page, over the link, and two kinds of other programs.
    for (kind, rect) in
        [("Highlight", [40, 700, 90, 724]), ("Stamp", [300, 100, 380, 140]), ("Widget", [400, 100, 480, 140])]
    {
        annots.push(pdf.add_object(dictionary! {"Subtype"=>kind, "Rect"=>rect.map(Object::from).to_vec()}).into());
    }
    let first = pdf.add_object(dictionary! {"Type"=>"Page", "Parent"=>pages, "Contents"=>contents, "Annots"=>annots});
    pdf.objects.insert(
        pages,
        dictionary! {"Type"=>"Pages", "Kids"=>vec![first.into(), second.into()], "Count"=>2,
        "Resources"=>dictionary! {"Font"=>dictionary! {"F1"=>font}}, "MediaBox"=>vec![0.into(),0.into(),600.into(),800.into()]}
            .into(),
    );
    let later =
        pdf.add_object(dictionary! {"Title"=>lopdf::text_string("Second"), "Dest"=>vec![second.into(), "Fit".into()]});
    let intro = pdf.add_object(
        dictionary! {"Title"=>lopdf::text_string("Intro"), "Dest"=>vec![first.into(), "Fit".into()], "Next"=>later},
    );
    let root = pdf.add_object(
        dictionary! {"Type"=>"Catalog", "Pages"=>pages, "Outlines"=>dictionary! {"First"=>intro, "Last"=>later}},
    );
    pdf.trailer.set("Root", root);
    let mut bytes = Vec::new();
    pdf.save_to(&mut bytes).unwrap();
    bytes
}

type Events = Rc<RefCell<Vec<PdfEvent>>>;

struct Reader<'a> {
    view: Entity<PdfView>,
    cx: &'a mut VisualTestContext,
    events: Events,
}

impl<'a> Reader<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        Self::opened(cx, true)
    }

    fn opened(cx: &'a mut TestAppContext, can_change: bool) -> Self {
        cx.update(olivin_ui::init);
        let (view, cx) = cx.add_window_view(|_, cx| {
            PdfView::new(
                "Paper".into(),
                book(),
                Options {
                    use_wikilinks: true,
                    can_change,
                    palette: vec![
                        ("Yellow".into(), "#ffd60a".into()),
                        ("Red".into(), "#ff3b30".into()),
                        ("Blue".into(), "#0a84ff".into()),
                    ],
                    ..Options::default()
                },
                cx,
            )
        });
        let events = Events::default();
        let log = events.clone();
        cx.update(|_, app| {
            app.subscribe(&view, move |_, event: &PdfEvent, _| log.borrow_mut().push(event.clone())).detach()
        });
        cx.simulate_resize(size(px(800.), px(600.)));
        let mut reader = Self { view, cx, events };
        reader.paint();
        reader.cx.run_until_parked();
        reader.paint();
        reader
    }

    fn paint(&mut self) {
        let view = self.view.clone();
        self.cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| AnyView::from(view));
        self.cx.update(|window, _| window.refresh());
    }

    fn bounds(&mut self, name: &'static str) -> Bounds<Pixels> {
        self.cx.debug_bounds(name).unwrap_or_else(|| panic!("missing {name}"))
    }

    fn click(&mut self, label: &'static str) {
        let at = self.bounds(label).center();
        self.cx.simulate_click(at, Modifiers::none());
        self.paint();
    }

    fn right(&mut self, at: Point<Pixels>) {
        self.cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        self.cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
        self.paint();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.paint();
    }

    fn take(&self) -> Vec<PdfEvent> {
        self.events.borrow_mut().drain(..).collect()
    }

    fn read<R>(&self, f: impl FnOnce(&PdfView) -> R) -> R {
        self.view.read_with(self.cx, |view, _| f(view))
    }

    /// The screen point of a point of a page, in the display space of the page.
    fn at(&self, page: usize, at: Vec2) -> Point<Pixels> {
        self.read(|view| crate::surface::point_at(view, page, at)).unwrap_or_else(|| point(px(0.), px(0.)))
    }

    /// The screen point of the middle of a letter of a page.
    fn glyph(&self, page: usize, n: usize) -> Point<Pixels> {
        let at = self.read(|view| {
            let height = view.session.pages().get(page).map(|info| info.height).unwrap_or_default();
            let rects = view.session.text(page).map(|text| text.rects([0, n, 0, n + 1])).unwrap_or_default();
            let rect = rects.first().copied().unwrap_or_default();
            Vec2::new((rect.x0 + rect.x1) / 2., height - (rect.y0 + rect.y1) / 2.)
        });
        self.at(page, at)
    }

    fn select(&mut self, from: Point<Pixels>, to: Point<Pixels>) {
        self.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
        self.cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
        self.paint();
        self.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
        self.paint();
    }

    fn quads(&self, page: usize) -> Vec<olivin_pdf::PdfRect> {
        self.read(|view| view.session.text(page).map(|text| text.rects([0, 0, 0, 2])).unwrap_or_default())
    }

    fn annotations(&self, page: usize) -> Vec<u32> {
        self.read(|view| view.session.annotations(page).iter().map(|mark| mark.id).collect())
    }

    fn links(&self, page: usize) -> Vec<u32> {
        self.read(|view| view.session.links(page).iter().map(|link| link.id).collect())
    }
}

#[gpui::test]
fn the_menu_marks_the_selection_with_a_palette_colour(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    let quads = r.quads(0);
    let (from, to) = (r.glyph(0, 0), r.glyph(0, 1));
    r.select(from, to);
    for (row, kind, hex) in
        [("highlight-Red", Markup::Highlight, "#ff3b30"), ("underline-Blue", Markup::Underline, "#0a84ff")]
    {
        r.right(to);
        assert!(r.cx.debug_bounds(row).is_some());
        r.click(row);
        assert_eq!(
            r.take(),
            vec![PdfEvent::Change(Change::AddMarkup {
                page: 0,
                kind,
                quads: quads.clone(),
                color: color(hex).unwrap(),
                contents: None,
            })],
            "{row}"
        );
    }
}

#[gpui::test]
fn paste_link_over_the_selection_hands_the_copied_text_to_the_host(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    let quads = r.quads(0);
    let (from, to) = (r.glyph(0, 0), r.glyph(0, 1));
    r.select(from, to);
    r.cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("https://example.org".into())));
    r.right(to);
    r.click("Paste link here");
    assert_eq!(
        r.take(),
        vec![PdfEvent::PasteLink { at: LinkPlace::New(vec![(0, quads)]), text: "https://example.org".into() }]
    );
}

#[gpui::test]
fn the_annotation_menu_changes_its_colour_comment_and_deletes_it(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    let id = r.annotations(0).first().copied().unwrap_or_default();
    let at = r.at(0, Vec2::new(40., 110.));
    r.right(at);
    r.click("annotation-Red");
    r.right(at);
    r.click("Edit comment");
    r.keys("n o t e");
    r.click("Save comment");
    r.right(at);
    r.click("Delete");
    assert_eq!(
        r.take(),
        vec![
            PdfEvent::Change(Change::SetColor { annotation: id, color: color("#ff3b30").unwrap() }),
            PdfEvent::Change(Change::SetContents { annotation: id, contents: "note".into() }),
            PdfEvent::Change(Change::DeleteAnnotation { annotation: id }),
        ]
    );
}

#[gpui::test]
fn the_link_menu_changes_the_target_and_removes_the_link(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    let id = r.links(0).first().copied().unwrap_or_default();
    let at = r.at(0, Vec2::new(60., 200.));
    r.right(at);
    r.click("Remove link");
    assert_eq!(r.take(), vec![PdfEvent::Change(Change::DeleteLink { link: id })]);
    r.cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("[[Paper.pdf#page=2]]".into())));
    r.right(at);
    r.click("Paste link here");
    assert_eq!(
        r.take(),
        vec![PdfEvent::PasteLink { at: LinkPlace::Existing(id), text: "[[Paper.pdf#page=2]]".into() }]
    );
}

#[gpui::test]
fn the_page_menu_inserts_turns_extracts_and_deletes(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("Sidebar");
    for (row, event) in [
        ("Insert blank page", PdfEvent::Change(Change::InsertBlankPage { at: 0 })),
        ("Insert pages from file", PdfEvent::PickFile(FileRequest::InsertPages { at: 0 })),
        ("Append a file", PdfEvent::PickFile(FileRequest::Append)),
        ("Turn left", PdfEvent::Change(Change::RotatePages { pages: vec![0], degrees: -90 })),
        ("Turn right", PdfEvent::Change(Change::RotatePages { pages: vec![0], degrees: 90 })),
        ("Extract page", PdfEvent::Change(Change::ExtractPages { pages: vec![0] })),
        ("Delete page", PdfEvent::Change(Change::DeletePages { pages: vec![0] })),
    ] {
        let thumb = r.bounds("thumb-0").center();
        r.right(thumb);
        r.click(row);
        assert_eq!(r.take(), vec![event], "{row}");
    }
}

#[gpui::test]
fn dragging_a_thumbnail_moves_the_page(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("Sidebar");
    let start = r.bounds("thumb-0").center();
    let over = r.bounds("thumb-1");
    let end = point(over.center().x, over.origin.y + px(140.));
    r.cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    r.cx.simulate_mouse_move(end, Some(MouseButton::Left), Modifiers::none());
    r.paint();
    r.cx.simulate_mouse_up(end, MouseButton::Left, Modifiers::none());
    r.paint();
    assert_eq!(r.take(), vec![PdfEvent::Change(Change::MovePages { pages: vec![0], to: 2 })]);
}

#[gpui::test]
fn the_outline_adds_renames_and_deletes_an_entry(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("Sidebar");
    r.click("Outline");
    r.click("Add current place");
    assert_eq!(
        r.take(),
        vec![PdfEvent::Change(Change::AddOutline {
            at: Vec::new(),
            place: Place::After,
            title: "Page 1".into(),
            destination: Destination { page: 0, left: None, top: None, zoom: None },
        })]
    );
    let first = r.bounds("section-0").center();
    r.right(first);
    r.click("Rename");
    r.keys("backspace backspace backspace backspace backspace n e w enter");
    assert_eq!(r.take(), vec![PdfEvent::Change(Change::RenameOutline { at: vec![0], title: "new".into() })]);
    r.right(first);
    r.click("Delete");
    assert_eq!(r.take(), vec![PdfEvent::Change(Change::DeleteOutline { at: vec![0] })]);
}

#[gpui::test]
fn dragging_an_outline_entry_moves_it(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("Sidebar");
    r.click("Outline");
    let (from, to) = (r.bounds("section-0").center(), r.bounds("outline-1-into").center());
    r.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    r.cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    r.paint();
    r.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    r.paint();
    assert_eq!(
        r.take(),
        vec![PdfEvent::Change(Change::MoveOutline { from: vec![0], to: vec![1], place: Place::Into })]
    );
}

#[gpui::test]
fn the_page_labels_dialog_sets_ranges(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("Display");
    r.click("Page labels");
    r.click("label-style-0");
    r.click("label-prefix-0");
    r.keys("a");
    r.click("Add range");
    assert!(r.cx.debug_bounds("label-style-1").is_some());
    r.click("Apply labels");
    assert_eq!(
        r.take(),
        vec![PdfEvent::Change(Change::SetPageLabels {
            ranges: vec![
                LabelRange { start: 0, style: Some('r'), prefix: "a".into(), first: 1 },
                LabelRange { start: 1, style: Some('D'), prefix: String::new(), first: 1 },
            ],
        })]
    );
    r.click("Display");
    r.click("Page labels");
    r.click("Cancel labels");
    assert!(r.read(|view| view.edit.labels.is_none()), "the dialog is closed without a change");
    assert!(r.take().is_empty(), "and nothing is emitted for a cancel");
}

#[gpui::test]
fn a_reader_that_may_not_change_shows_no_row_that_changes(cx: &mut TestAppContext) {
    let mut r = Reader::opened(cx, false);
    let (from, to) = (r.glyph(0, 0), r.glyph(0, 1));
    r.select(from, to);
    r.right(to);
    assert!(r.cx.debug_bounds("Copy").is_some());
    assert!(r.cx.debug_bounds("highlight-Red").is_none());
    assert!(r.cx.debug_bounds("Paste link here").is_none());
    r.keys("escape");
    r.click("Display");
    assert!(r.cx.debug_bounds("Page labels").is_none());
    r.click("Sidebar");
    r.click("Outline");
    assert!(r.cx.debug_bounds("Add current place").is_none());
    let at = r.at(0, Vec2::new(40., 110.));
    r.right(at);
    assert!(r.cx.debug_bounds("Copy").is_some());
    assert!(r.cx.debug_bounds("Delete").is_none());
    assert!(r.take().is_empty());
}

#[gpui::test]
fn review_f2_a_comment_that_was_typed_ends_with_its_menu(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    let at = r.at(0, Vec2::new(40., 110.));
    r.right(at);
    r.click("Edit comment");
    r.keys("h a l f");
    let editing = r.read(|view| {
        let menu = view.surface.menu.as_ref().unwrap();
        assert!(menu.comment.is_some());
        menu.annotation.unwrap()
    });
    let elsewhere = r.at(0, Vec2::new(300., 500.));
    r.cx.simulate_click(elsewhere, Modifiers::none());
    r.paint();
    let other = r.at(0, Vec2::new(70., 90.));
    r.right(other);
    assert!(r.cx.debug_bounds("Edit comment").is_some(), "the menu of the other annotation");
    r.read(|view| {
        let menu = view.surface.menu.as_ref().unwrap();
        assert_ne!(menu.annotation.unwrap(), editing);
        assert!(menu.comment.is_none());
    });
    assert!(r.take().is_empty());
}

#[gpui::test]
fn review_f16_a_drag_that_left_its_place_is_over(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("Sidebar");
    let start = r.bounds("thumb-0").center();
    let toolbar = r.bounds("Zoom in").center();
    let over = r.bounds("thumb-1").center() + point(px(0.), px(50.));
    // Released over the toolbar, then a release over a thumbnail that no press on one began.
    r.cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::none());
    r.cx.simulate_mouse_move(toolbar, Some(MouseButton::Left), Modifiers::none());
    r.cx.simulate_mouse_up(toolbar, MouseButton::Left, Modifiers::none());
    r.paint();
    r.cx.simulate_mouse_move(over, None, Modifiers::none());
    r.cx.simulate_mouse_up(over, MouseButton::Left, Modifiers::none());
    r.paint();
    assert!(r.take().is_empty(), "the page does not move later");
    r.click("Outline");
    let (from, to) = (r.bounds("section-0").center(), r.bounds("outline-1-into").center());
    r.cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    r.cx.simulate_mouse_up(toolbar, MouseButton::Left, Modifiers::none());
    r.cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    r.paint();
    assert!(r.take().is_empty(), "nor does the entry");
}

#[gpui::test]
fn review_f5_add_current_place_is_reached_in_a_file_without_an_outline(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    let mut doc = lopdf::Document::load_mem(&book()).unwrap();
    doc.catalog_mut().unwrap().remove(b"Outlines");
    let mut bytes = Vec::new();
    doc.save_to(&mut bytes).unwrap();
    r.view.update(r.cx, |view, cx| crate::session::open(view, bytes, None, cx));
    r.cx.run_until_parked();
    r.paint();
    r.click("Sidebar");
    r.click("Outline");
    r.click("Add current place");
    assert!(matches!(r.take().as_slice(), [PdfEvent::Change(Change::AddOutline { at, .. })] if at.is_empty()));
}

#[gpui::test]
fn review_f6_f7_a_range_takes_any_start_page_and_first_number(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("Display");
    r.click("Page labels");
    r.click("label-first-0");
    r.keys("backspace 5");
    r.click("label-page-0");
    r.keys("backspace 1 0");
    r.click("Apply labels");
    assert_eq!(
        r.take(),
        vec![PdfEvent::Change(Change::SetPageLabels {
            ranges: vec![LabelRange { start: 9, style: Some('D'), prefix: String::new(), first: 5 }],
        })]
    );
}

#[gpui::test]
fn review_f8_the_menus_that_change_still_copy_links(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("Sidebar");
    let thumb = r.bounds("thumb-1").center();
    r.right(thumb);
    r.click("Copy page link");
    r.click("Outline");
    let entry = r.bounds("section-1").center();
    r.right(entry);
    r.click("Copy section link");
    assert_eq!(
        r.take(),
        vec![
            PdfEvent::Copy("[[Paper.pdf#page=2|Paper, page 2]]".into()),
            PdfEvent::Copy("[[Paper.pdf#page=2|Second]]".into()),
        ]
    );
}

#[gpui::test]
fn review_f14_the_menu_has_the_rows_of_the_selection_and_of_what_is_under_it(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    let (from, to) = (r.glyph(0, 0), r.glyph(0, 1));
    r.select(from, to);
    r.right(to);
    for row in ["Copy", "highlight-Red", "underline-Red", "Edit comment", "Delete"] {
        assert!(r.cx.debug_bounds(row).is_some(), "{row}");
    }
    let link = r.at(0, Vec2::new(60., 200.));
    r.right(link);
    for row in ["Copy", "highlight-Red", "Paste link here", "Change link to copied", "Remove link"] {
        assert!(r.cx.debug_bounds(row).is_some(), "{row}");
    }
}

#[gpui::test]
fn review_f15_a_menu_near_the_lower_edge_stays_in_the_window(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    let (from, to) = (r.glyph(0, 0), r.glyph(0, 1));
    r.select(from, to);
    let low = point(to.x, px(590.));
    r.right(low);
    let menu = r.bounds("pdf-menu");
    assert!(menu.origin.y >= px(0.) && menu.origin.y + menu.size.height <= px(600.), "{menu:?}");
}

#[gpui::test]
fn review_f22_only_a_kind_that_can_be_drawn_again_has_colours(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    // The stamp and widget are near the bottom of the first page.
    r.view.update(r.cx, |view, cx| crate::surface::set_zoom(view, olivin_pdf::layout::Zoom::Scale(0.55), cx));
    r.paint();
    r.cx.run_until_parked();
    r.paint();
    let stamp = r.at(0, Vec2::new(340., 680.));
    assert!(stamp.y > px(0.) && stamp.y < px(600.), "{stamp:?}");
    r.right(stamp);
    assert!(r.cx.debug_bounds("Delete").is_some());
    assert!(r.cx.debug_bounds("annotation-Red").is_none());
    r.cx.simulate_click(r.at(0, Vec2::new(200., 400.)), Modifiers::none());
    r.paint();
    let field = r.at(0, Vec2::new(440., 680.));
    r.right(field);
    assert!(
        r.read(|view| view.surface.menu.as_ref().and_then(|menu| menu.annotation).is_none()),
        "a form field is no annotation of this menu"
    );
}

#[gpui::test]
fn review_f20_several_thumbnails_are_worked_on_together(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    r.click("Sidebar");
    let (first, second) = (r.bounds("thumb-0").center(), r.bounds("thumb-1").center());
    let secondary = Modifiers::secondary_key();
    let shift = Modifiers { shift: true, ..Default::default() };
    for modifiers in [secondary, shift] {
        r.cx.simulate_click(first, Modifiers::none());
        r.cx.simulate_click(second, modifiers);
        r.paint();
        r.right(second);
        assert!(r.cx.debug_bounds("Delete page").is_none(), "a PDF keeps a page");
        r.click("Turn right");
        assert_eq!(r.take(), vec![PdfEvent::Change(Change::RotatePages { pages: vec![0, 1], degrees: 90 })]);
    }
    r.right(second);
    r.click("Extract page");
    r.right(second);
    r.click("Insert blank page after");
    assert_eq!(
        r.take(),
        vec![
            PdfEvent::Change(Change::ExtractPages { pages: vec![0, 1] }),
            PdfEvent::Change(Change::InsertBlankPage { at: 2 }),
        ]
    );
}

#[gpui::test]
fn review_f19_a_selection_over_two_pages_is_marked_in_one_step(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    // Fit both lines in the viewport and drag across the page boundary.
    r.view.update(r.cx, |view, cx| {
        crate::surface::set_zoom(view, olivin_pdf::layout::Zoom::Scale(0.45), cx);
    });
    r.paint();
    r.cx.run_until_parked();
    r.paint();
    r.take();
    let (from, to) = (r.glyph(0, 0), r.glyph(1, 1));
    r.select(from, to);
    r.right(to);
    r.click("highlight-Red");
    let taken = r.take();
    let [PdfEvent::Change(Change::Together(marks))] = taken.as_slice() else { panic!("{taken:?}") };
    assert!(matches!(marks.as_slice(), [Change::AddMarkup { page: 0, .. }, Change::AddMarkup { page: 1, .. }]));
}

#[gpui::test]
fn review_f13_a_click_opens_the_point_in_the_other_file(cx: &mut TestAppContext) {
    let mut r = Reader::new(cx);
    let at = r.at(0, Vec2::new(280., 200.));
    r.cx.simulate_mouse_move(at, None, Modifiers::none());
    r.paint();
    r.cx.simulate_click(at, Modifiers::none());
    r.paint();
    let target = r
        .take()
        .into_iter()
        .find_map(|event| match event {
            PdfEvent::OpenLink { target, .. } => Some(target),
            _ => None,
        })
        .expect("a link to the other book");
    let (book, fragment) = target.split_once('#').unwrap();
    assert_eq!(book, "Book.pdf");
    let target = olivin_pdf::links::Fragment::parse(fragment);
    assert_eq!(target.page, Some(1));
    assert_eq!(target.rect, Some([40., 350., 40., 350.]));
    let before = r.read(|v| v.scroll.y);
    r.view.update(r.cx, |view, cx| view.open_fragment(target, cx));
    r.paint();
    assert!(r.read(|v| v.scroll.y) > before);
}
