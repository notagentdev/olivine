//! Headless tests on gpui's test platform: a real window, so the board lays
//! out, hit-tests and paints its canvas for real. No frame runs on its own, so
//! every frame here is one a test asked for.
//!
//! What a frame draws can only be checked through what painting leaves behind
//! (the shaped texts, the known bounds), so the drawing tests assert that a
//! frame paints without panicking and that the text a card would show was
//! shaped for the size the camera gives it.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{
    AnyView, Entity, Modifiers, MouseButton, MouseDownEvent, MouseUpEvent, Pixels, Point, ScrollDelta,
    ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, point, px, size,
};
use olivin_canvas::{Edge, MIN_NODE_SIZE};

use super::*;

/// The board fills the window from its origin, so window and view coordinates
/// are the same.
pub(crate) const VIEW_WIDTH: f32 = 800.0;
pub(crate) const VIEW_HEIGHT: f32 = 600.0;

pub(crate) fn viewport() -> Vec2 {
    Vec2::new(VIEW_WIDTH, VIEW_HEIGHT)
}

pub(crate) fn close(a: Vec2, b: Vec2) -> bool {
    (a - b).length() < 1e-3
}

pub(crate) fn same_camera(a: Camera, b: Camera) -> bool {
    close(a.center, b.center) && (a.zoom - b.zoom).abs() < 1e-3
}

/// The camera that shows `rect` with the padding the board leaves around it.
pub(crate) fn fit_of(rect: Rect) -> Camera {
    let mut camera = Camera::default();
    camera.fit(rect, viewport(), FIT_PADDING);
    camera
}

/// A camera that shows world (0, 0) at view (250, 250) and world (500, 300) at
/// view (750, 550), at zoom 1.
pub(crate) fn camera() -> Camera {
    Camera { center: Vec2::new(150.0, 50.0), zoom: 1.0 }
}

/// Two 100 by 100 text cards at (0, 0) and (200, 0), by id.
pub(crate) fn board() -> (CanvasDoc, String, String) {
    let mut doc = CanvasDoc::default();
    let one = doc.add_text_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 100.0)), "one");
    let two = doc.add_text_node(Rect::from_origin_size(Vec2::new(200.0, 0.0), Vec2::new(100.0, 100.0)), "two");
    (doc, one, two)
}

/// A card of any size, so a test can build what a document from disk may hold
/// but the editor never makes.
pub(crate) fn card(id: &str, rect: Rect, text: &str) -> Node {
    Node {
        id: id.to_owned(),
        x: rect.min.x as i64,
        y: rect.min.y as i64,
        width: rect.width() as i64,
        height: rect.height() as i64,
        color: None,
        kind: NodeType::Text,
        text: Some(text.to_owned()),
        file: None,
        subpath: None,
        url: None,
        label: None,
        background: None,
        background_style: None,
        extra: Default::default(),
    }
}

pub(crate) fn group(id: &str, rect: Rect, label: &str) -> Node {
    Node { kind: NodeType::Group, text: None, label: Some(label.to_owned()), ..card(id, rect, "") }
}

pub(crate) fn link(id: &str, rect: Rect, url: &str) -> Node {
    Node { kind: NodeType::Link, url: Some(url.to_owned()), ..card(id, rect, "") }
}

pub(crate) fn edge_mut<'a>(doc: &'a mut CanvasDoc, id: Option<&str>) -> Option<&'a mut Edge> {
    let id = id?;
    doc.edges.iter_mut().find(|edge| edge.id == id)
}

/// The text of the coloured card `index` of the example board.
pub(crate) fn example_card(index: usize) -> String {
    format!("card {index}\nsecond line\nand a third one that is long enough to wrap")
}

/// The board of `examples/board.rs`: a group holding four coloured cards, a
/// file card and three edges, one labelled, one drawn with two arrows.
pub(crate) fn example_board() -> CanvasDoc {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(group("group", Rect::from_origin_size(Vec2::new(40.0, 40.0), Vec2::new(720.0, 400.0)), "Reading"));

    let corners = [Vec2::new(80.0, 80.0), Vec2::new(380.0, 80.0), Vec2::new(80.0, 240.0), Vec2::new(380.0, 240.0)];
    let colors = ["1", "2", "3", "4"];
    let mut cards = Vec::new();
    for (index, (min, color)) in corners.into_iter().zip(colors).enumerate() {
        let id = doc.add_text_node(Rect::from_origin_size(min, Vec2::new(260.0, 140.0)), &example_card(index));
        if let Some(node) = doc.nodes.iter_mut().find(|node| node.id == id) {
            node.color = Some(color.to_owned());
        }
        cards.push(id);
    }
    let file =
        doc.add_file_node(Rect::from_origin_size(Vec2::new(80.0, 480.0), Vec2::new(260.0, 90.0)), "Notes/Ideas.md");

    if let [first, second, ..] = cards.as_slice() {
        doc.add_edge(first, second);
    }
    let labelled = cards.get(1).and_then(|second| doc.add_edge(second, &file));
    if let Some(edge) = edge_mut(&mut doc, labelled.as_deref()) {
        edge.label = Some("talks about".to_owned());
        edge.color = Some("#FF0000".to_owned());
    }
    let back = cards.first().and_then(|first| doc.add_edge(&file, first));
    if let Some(edge) = edge_mut(&mut doc, back.as_deref()) {
        edge.from_end = Some(End::Arrow);
    }
    doc
}

/// A view of `doc` in its own window, with the keys the board answers to.
pub(crate) fn open(doc: CanvasDoc, cx: &mut TestAppContext) -> (Entity<WhiteboardView>, &mut VisualTestContext) {
    cx.update(|app| {
        olivin_ui::init(app);
        olivin_editor::init(app);
        init(app);
    });
    let (view, cx) = cx.add_window_view(|_, cx| WhiteboardView::new(doc, cx));
    cx.simulate_resize(size(px(VIEW_WIDTH), px(VIEW_HEIGHT)));
    (view, cx)
}

/// Paints one frame, the view filling the window from its origin.
pub(crate) fn paint(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.0), px(0.0)), size(px(VIEW_WIDTH), px(VIEW_HEIGHT)), |_, _| AnyView::from(view.clone()));
    // The window completes this frame on its next effect cycle. Finishing it
    // here keeps one mouse listener per element: a frame left dirty shares its
    // listeners with the frame the window draws over it, and every click then
    // arrives twice.
    cx.update(|window, _| window.refresh());
}

/// Puts the camera where the test wants it, then draws the frame showing it. A
/// board is otherwise fitted into the viewport by its first paint, and a shape
/// cached for the old zoom would hide the new one.
pub(crate) fn place(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, camera: Camera) {
    view.update(cx, |view, cx| {
        view.camera.set(Some(camera));
        view.text.borrow_mut().clear();
        cx.notify();
    });
    paint(view, cx);
}

/// Forgets the camera, the way a view that was never drawn has none, then draws
/// the frame that fits one.
pub(crate) fn unfitted(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.camera.set(None);
        view.text.borrow_mut().clear();
        cx.notify();
    });
    paint(view, cx);
}

pub(crate) fn camera_of(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Camera {
    view.read_with(cx, |view, _| view.camera())
}

pub(crate) fn board_of(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> CanvasDoc {
    view.read_with(cx, |view, _| view.doc.clone())
}

pub(crate) fn selected(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Vec<String> {
    view.read_with(cx, |view, _| view.selected.clone())
}

/// The rectangle of a node as the view has it now.
pub(crate) fn rect_of(view: &Entity<WhiteboardView>, cx: &TestAppContext, id: &str) -> Rect {
    view.read_with(cx, |view, _| view.doc.node(id).map(Node::rect).unwrap_or_default())
}

/// Whether an undo and a redo step is available.
pub(crate) fn steps(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> (bool, bool) {
    view.read_with(cx, |view, _| (view.history.can_undo(), view.history.can_redo()))
}

/// The open edit: the card it writes and the text the editor holds.
pub(crate) fn editing(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Option<(String, String)> {
    view.read_with(cx, |view, cx| {
        let editing = view.edit.as_ref()?;
        Some((editing.edit.id.clone(), editing.editor.read(cx).text().to_owned()))
    })
}

/// Every text the last frames shaped, with the size it was shaped for.
pub(crate) fn shaped(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Vec<(String, f32)> {
    view.read_with(cx, |view, _| {
        view.text.borrow().iter().map(|(body, shaped)| (body.clone(), f32::from(shaped.font_size))).collect()
    })
}

pub(crate) fn text_size(view: &Entity<WhiteboardView>, cx: &TestAppContext, body: &str) -> Option<f32> {
    shaped(view, cx).into_iter().find(|(text, _)| text == body).map(|(_, size)| size)
}

/// Every event the view emits from now on: "changed", "open <path>", "open
/// url <address>", "menu <target> … at <x> <y>" or "pick <kind> <x> <y>".
pub(crate) fn events(view: &Entity<WhiteboardView>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<String>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|app| {
        app.subscribe(view, move |_, event: &WhiteboardEvent, _| {
            sink.borrow_mut().push(match event {
                WhiteboardEvent::Changed => "changed".to_owned(),
                WhiteboardEvent::Typing => return,
                WhiteboardEvent::OpenFile(file) => format!("open {file}"),
                WhiteboardEvent::OpenPdf { file, page } => format!("open {file}#page={page}"),
                WhiteboardEvent::OpenUrl(url) => format!("open url {url}"),
                WhiteboardEvent::Menu { target, position } => match target {
                    MenuTarget::Board(at) => {
                        format!("menu board {} {} at {} {}", at.x, at.y, f32::from(position.x), f32::from(position.y))
                    }
                    MenuTarget::Cards => format!("menu cards at {} {}", f32::from(position.x), f32::from(position.y)),
                    MenuTarget::Link => format!("menu link at {} {}", f32::from(position.x), f32::from(position.y)),
                },
                WhiteboardEvent::PickFile { kind, at } => format!("pick {kind:?} {} {}", at.x, at.y),
                WhiteboardEvent::CardsShown => return,
                WhiteboardEvent::OpenLink { card, link } => format!("link {card} {}", link.target),
                WhiteboardEvent::NoteEdited { file, subpath, text, .. } => {
                    format!("note {file}{} {text}", subpath.as_deref().unwrap_or_default())
                }
                WhiteboardEvent::ShowPage { id, url, always } => format!("page {id} {url} {always}"),
                WhiteboardEvent::LoadWebPicture { address, always } => format!("picture {address} {always}"),
            });
        })
        .detach();
    });
    log
}

/// A world point in window pixels.
pub(crate) fn at(camera: Camera, world: Vec2) -> Point<Pixels> {
    to_point(camera.world_to_view(world, viewport()))
}

pub(crate) fn click(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_click(at, Modifiers::none());
    paint(view, cx);
}

pub(crate) fn shift_click(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_click(at, Modifiers::shift());
    paint(view, cx);
}

/// Presses at `from`, moves to `to` and releases there.
pub(crate) fn drag(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    paint(view, cx);
}

/// A double click as the platform sends it: one press and one release, both
/// counted as the second click.
pub(crate) fn double_click(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_event(MouseDownEvent {
        position: at,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent {
        position: at,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
    });
    paint(view, cx);
}

pub(crate) fn scroll(
    view: &Entity<WhiteboardView>,
    cx: &mut VisualTestContext,
    at: Point<Pixels>,
    dy: f32,
    modifiers: Modifiers,
) {
    cx.simulate_event(ScrollWheelEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.0), px(dy))),
        modifiers,
        touch_phase: TouchPhase::Moved,
    });
    paint(view, cx);
}

pub(crate) fn keys(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, keystrokes: &str) {
    cx.simulate_keystrokes(keystrokes);
    paint(view, cx);
}

/// A file card by its path in the document.
pub(crate) fn file_card(id: &str, rect: Rect, path: &str) -> Node {
    Node { kind: NodeType::File, file: Some(path.to_owned()), ..card(id, rect, "") }
}

/// Gives the view the texts of its file cards, the way the app does after
/// loading them.
pub(crate) fn set_texts(view: &Entity<WhiteboardView>, cx: &mut TestAppContext, pairs: &[(&str, &str)]) {
    let texts = pairs.iter().map(|(path, text)| ((*path).to_owned(), (*text).to_owned())).collect();
    view.update(cx, |view, cx| view.set_file_texts(texts, cx));
}

/// Paints another frame from `camera`, keeping the shapes of the frames before,
/// so a reused shape stays reused and only a real reshape shows in its count.
pub(crate) fn look(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, camera: Camera) {
    view.update(cx, |view, cx| {
        view.camera.set(Some(camera));
        cx.notify();
    });
    paint(view, cx);
}

/// Paints a frame that shapes every text again, so what it leaves in the cache
/// is exactly what this frame drew.
pub(crate) fn repaint(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext) {
    view.update(cx, |view, cx| {
        view.text.borrow_mut().clear();
        cx.notify();
    });
    paint(view, cx);
}

/// How many times the view shaped `body`, which tells a reused shape from a
/// reshaped one.
pub(crate) fn shapes(view: &Entity<WhiteboardView>, cx: &TestAppContext, body: &str) -> usize {
    view.read_with(cx, |view, _| view.text.borrow().get(body).map_or(0, |shaped| shaped.shapes))
}

#[gpui::test]
fn draws_an_empty_board(cx: &mut TestAppContext) {
    let (view, cx) = open(CanvasDoc::default(), cx);
    paint(&view, cx);
    paint(&view, cx);

    let bounds = view.read_with(cx, |view, _| *view.bounds.borrow());
    assert_eq!(bounds.origin, point(px(0.0), px(0.0)));
    assert_eq!(bounds.size, size(px(VIEW_WIDTH), px(VIEW_HEIGHT)));
    assert_eq!(camera_of(&view, cx), Camera::default(), "there is nothing to fit into the viewport");
    assert!(shaped(&view, cx).is_empty(), "an empty board shapes no text");
}

#[gpui::test]
fn fits_the_board_into_the_viewport_until_a_camera_is_set(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);

    unfitted(&view, cx);
    let fitted = camera_of(&view, cx);
    assert!(fitted.zoom > 1.0, "a board of 300 by 100 is magnified to fill the viewport: {fitted:?}");
    let visible = fitted.visible_world(viewport());
    assert!(
        visible.contains(Vec2::ZERO) && visible.contains(Vec2::new(300.0, 100.0)),
        "the whole board is shown: {fitted:?} shows {visible:?}"
    );
    assert_eq!(text_size(&view, cx, "one"), Some((FONT_SIZE * fitted.zoom).max(MIN_FONT_SIZE)));

    // A fit is what a view without a camera gets; a camera it has is kept.
    place(&view, cx, camera());
    assert_eq!(camera_of(&view, cx), camera());
    assert_eq!(text_size(&view, cx, "one"), Some(FONT_SIZE));
    assert_eq!(text_size(&view, cx, "two"), Some(FONT_SIZE), "every card is shaped again for the new zoom");
}

#[gpui::test]
fn draws_a_card_at_every_zoom(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.add_text_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 100.0)), "one");
    let (view, cx) = open(doc, cx);

    for zoom in [0.02, 0.05, 0.2, 0.5, 1.0, 2.0, Camera::MAX_ZOOM] {
        place(&view, cx, Camera { center: Vec2::new(50.0, 50.0), zoom });
        // Text never shrinks below the readable minimum, and grows with the card.
        let expected = (FONT_SIZE * zoom).max(MIN_FONT_SIZE);
        let size = text_size(&view, cx, "one");
        assert!(
            size.is_some_and(|size| (size - expected).abs() < 1e-3),
            "at zoom {zoom} the card text is shaped for {size:?} instead of {expected}"
        );
    }
}

#[gpui::test]
fn draws_the_example_board_at_any_zoom(cx: &mut TestAppContext) {
    let (view, cx) = open(example_board(), cx);
    let center = Vec2::new(400.0, 240.0);

    for zoom in [0.02, 0.5, 1.0] {
        place(&view, cx, Camera { center, zoom });
        assert_eq!(
            text_size(&view, cx, "Reading"),
            Some((f32::from(FONT_UI_MEDIUM) * zoom).max(MIN_FONT_SIZE)),
            "a group label is medium sized, at zoom {zoom}"
        );
        assert_eq!(
            text_size(&view, cx, "Ideas"),
            Some((f32::from(FONT_UI_SMALL) * zoom).max(MIN_FONT_SIZE)),
            "a file card is titled with its file name in the small size, at zoom {zoom}"
        );
        assert_eq!(
            text_size(&view, cx, "talks about"),
            Some((LABEL_SIZE * zoom).max(MIN_FONT_SIZE)),
            "an edge label is smaller than card text, at zoom {zoom}"
        );
        assert!(text_size(&view, cx, &example_card(0)).is_some(), "a coloured card shows its text, at zoom {zoom}");
    }

    // Magnified, the file card is under the viewport and is not drawn; an edge
    // label is drawn whether or not the ends it runs between are.
    for zoom in [2.0, Camera::MAX_ZOOM] {
        place(&view, cx, Camera { center, zoom });
        assert!(text_size(&view, cx, "Ideas").is_none(), "a card outside the viewport is not drawn");
        assert!(text_size(&view, cx, "Reading").is_some(), "the group around the viewport is drawn, at zoom {zoom}");
        assert!(text_size(&view, cx, "talks about").is_some(), "an edge label is drawn, at zoom {zoom}");
    }
}

#[gpui::test]
fn draws_only_what_the_camera_shows(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.add_text_node(Rect::from_origin_size(Vec2::new(10_000.0, 10_000.0), Vec2::new(100.0, 100.0)), "shown");
    doc.add_text_node(Rect::from_origin_size(Vec2::new(9_900.0, 10_000.0), Vec2::new(100.0, 100.0)), "half");
    doc.add_text_node(Rect::from_origin_size(Vec2::new(9_000.0, 9_000.0), Vec2::new(100.0, 100.0)), "gone");
    let (view, cx) = open(doc, cx);

    // A board far outside the viewport of a camera showing the origin.
    place(&view, cx, camera());
    assert!(shaped(&view, cx).is_empty(), "a board outside the viewport is not shaped at all");

    place(&view, cx, Camera { center: Vec2::new(10_050.0, 10_050.0), zoom: 1.0 });
    assert!(text_size(&view, cx, "shown").is_some());
    assert!(text_size(&view, cx, "half").is_some(), "a card that reaches into the viewport is drawn");
    assert!(text_size(&view, cx, "gone").is_none(), "a card outside it is not");
}

#[gpui::test]
fn draws_cards_without_text_and_cards_with_an_impossible_size(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.add_text_node(Rect::from_origin_size(Vec2::new(0.0, 300.0), Vec2::new(100.0, 100.0)), "");
    doc.nodes.push(card("zero", Rect::from_origin_size(Vec2::new(200.0, 300.0), Vec2::ZERO), "zero"));
    doc.nodes.push(card("negative", Rect::from_origin_size(Vec2::new(400.0, 300.0), Vec2::new(-50.0, -50.0)), "worse"));
    doc.nodes.push(card("ok", Rect::from_origin_size(Vec2::new(600.0, 300.0), Vec2::new(100.0, 100.0)), "fine"));
    let (view, cx) = open(doc, cx);

    place(&view, cx, Camera { center: Vec2::new(400.0, 150.0), zoom: 1.0 });
    assert_eq!(text_size(&view, cx, "fine"), Some(FONT_SIZE), "a card with room for text still draws it");
    assert!(text_size(&view, cx, "zero").is_none(), "a card of no size has no room for text");
    assert!(text_size(&view, cx, "worse").is_none(), "nor has one whose size is negative");
    assert!(shaped(&view, cx).iter().all(|(body, _)| !body.is_empty()), "a card without text has nothing to shape");
}

#[gpui::test]
fn draws_odd_text(cx: &mut TestAppContext) {
    let long = "long ".repeat(200);
    let mut doc = CanvasDoc::default();
    let scrolls = doc.add_text_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, 100.0)), &long);
    doc.add_text_node(Rect::from_origin_size(Vec2::new(300.0, 0.0), Vec2::new(200.0, 100.0)), "日本語のテキスト");
    doc.add_text_node(Rect::from_origin_size(Vec2::new(600.0, 0.0), Vec2::new(200.0, 100.0)), "🙂 emoji");
    doc.add_text_node(Rect::from_origin_size(Vec2::new(0.0, 200.0), Vec2::new(200.0, 100.0)), "line\nline\n\nlast");
    // The smallest card a document allows, filled with far more text than fits.
    doc.add_text_node(Rect::from_origin_size(Vec2::new(300.0, 200.0), Vec2::new(MIN_NODE_SIZE, MIN_NODE_SIZE)), &long);
    // A card around the centre of the camera, so it is on screen at any zoom,
    // and large enough to keep a text area at the largest one.
    doc.add_text_node(Rect::from_origin_size(Vec2::new(300.0, 50.0), Vec2::new(200.0, 200.0)), "tiny");

    let (view, cx) = open(doc, cx);
    let camera = Camera { center: Vec2::new(400.0, 150.0), zoom: 1.0 };

    place(&view, cx, camera);
    assert!(
        view.read_with(cx, |view, _| view.readers.contains_key(&scrolls)),
        "text longer than its card scrolls in an editor"
    );
    assert_eq!(text_size(&view, cx, "日本語のテキスト"), Some(FONT_SIZE));
    assert_eq!(text_size(&view, cx, "🙂 emoji"), Some(FONT_SIZE));
    assert_eq!(text_size(&view, cx, "line\nline\n\nlast"), Some(FONT_SIZE));

    // The same text is shaped again for another size. Only the card around the
    // centre stays on screen as the camera moves in.
    for zoom in [0.02, 0.1] {
        place(&view, cx, Camera { zoom, ..camera });
        let expected = (FONT_SIZE * zoom).max(MIN_FONT_SIZE);
        assert_eq!(text_size(&view, cx, "tiny"), Some(expected), "at zoom {zoom}");
        assert_eq!(text_size(&view, cx, &long), Some(expected), "at zoom {zoom}");
    }
    for zoom in [4.0, Camera::MAX_ZOOM] {
        place(&view, cx, Camera { zoom, ..camera });
        let expected = (FONT_SIZE * zoom).max(MIN_FONT_SIZE);
        assert_eq!(text_size(&view, cx, "tiny"), Some(expected), "at zoom {zoom}");
    }
}

#[gpui::test]
fn draws_edges_in_every_state(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    let one = doc.add_text_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 100.0)), "one");
    let two = doc.add_text_node(Rect::from_origin_size(Vec2::new(300.0, 0.0), Vec2::new(100.0, 100.0)), "two");

    // One arrow, then none at all.
    let arrows = doc.add_edge(&one, &two);
    if let Some(edge) = edge_mut(&mut doc, arrows.as_deref()) {
        edge.to_end = Some(End::None);
    }
    // Both arrows, a chosen side at each end, a colour and a label.
    let both = doc.add_edge(&two, &one);
    if let Some(edge) = edge_mut(&mut doc, both.as_deref()) {
        edge.from_end = Some(End::Arrow);
        edge.from_side = Some(Side::Left);
        edge.to_side = Some(Side::Bottom);
        edge.color = Some("#FF0000".to_owned());
        edge.label = Some("a label".to_owned());
    }
    // An edge whose other end is not in the document, as a hand-edited file
    // can hold.
    doc.edges.push(Edge {
        id: "broken".to_owned(),
        from_node: one.clone(),
        from_side: None,
        from_end: None,
        to_node: "missing".to_owned(),
        to_side: None,
        to_end: None,
        color: None,
        label: Some("never drawn".to_owned()),
        extra: Default::default(),
    });

    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    assert_eq!(text_size(&view, cx, "a label"), Some(LABEL_SIZE), "an edge label is drawn at its own size");
    assert!(text_size(&view, cx, "never drawn").is_none(), "an edge with an end that is not there is skipped whole");
    assert_eq!(text_size(&view, cx, "one"), Some(FONT_SIZE), "the cards at the ends are drawn as usual");
}

#[gpui::test]
fn draws_the_selection_and_while_dragging_a_connection(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    // One selected card draws its ports and its resize handle, at any zoom.
    for zoom in [Camera::MIN_ZOOM, 1.0, Camera::MAX_ZOOM] {
        view.update(cx, |view, cx| {
            view.selected = vec![one.clone()];
            view.camera.set(Some(Camera { zoom, ..camera() }));
            cx.notify();
        });
        paint(&view, cx);
        assert_eq!(selected(&view, cx), vec![one.clone()]);
        assert!(text_size(&view, cx, "one").is_some(), "the selected card is still drawn, at zoom {zoom}");
    }

    // Several selected cards draw neither: there is no single corner or side
    // to aim at.
    view.update(cx, |view, cx| {
        view.selected = vec![one.clone(), two.clone()];
        view.camera.set(Some(camera()));
        cx.notify();
    });
    paint(&view, cx);
    assert_eq!(selected(&view, cx), vec![one.clone(), two.clone()]);

    // A selection whose card is not there draws nothing and does not break.
    view.update(cx, |view, cx| {
        view.selected = vec!["gone".to_owned()];
        cx.notify();
    });
    paint(&view, cx);

    // A connection being dragged is drawn from its port to the pointer.
    view.update(cx, |view, cx| {
        view.selected = vec![one.clone()];
        cx.notify();
    });
    paint(&view, cx);
    cx.simulate_mouse_down(at(camera(), Vec2::new(100.0, 50.0)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(px(700.0), px(400.0)), Some(MouseButton::Left), Modifiers::none());
    paint(&view, cx);
    let preview = view.read_with(cx, |view, _| view.drag.as_ref().and_then(interact::Drag::preview));
    assert_eq!(
        preview,
        Some((Vec2::new(100.0, 50.0), Side::Right, camera().view_to_world(Vec2::new(700.0, 400.0), viewport()))),
        "the curve starts at the port it was dragged from and ends at the pointer"
    );

    // Releasing over nothing leaves a card there, linked from the port.
    cx.simulate_mouse_up(at(camera(), Vec2::new(500.0, 300.0)), MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    assert!(view.read_with(cx, |view, _| view.drag.is_none()));
    assert_eq!(board_of(&view, cx).edges.len(), 1, "the curve became a link to the card left there");
}

#[gpui::test]
fn draws_a_connection_drag_once_a_frame(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    view.update(cx, |view, cx| {
        view.selected = vec![one];
        cx.notify();
    });
    paint(&view, cx);
    cx.simulate_mouse_down(at(camera(), Vec2::new(100.0, 50.0)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(point(px(700.0), px(400.0)), Some(MouseButton::Left), Modifiers::none());
    paint(&view, cx);
    assert_eq!(counted::DRAG_PATHS.take(), 1, "a frame paints the curve of the drag once");
}

#[gpui::test]
fn a_body_shaped_before_is_not_copied_again(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    counted::COPIES.set(0);
    place(&view, cx, camera());
    assert_eq!(counted::COPIES.take(), 2, "an empty cache copies the body of each of the two cards once");
    paint(&view, cx);
    assert_eq!(counted::COPIES.take(), 0, "a body the cache holds is looked up, not copied again");
}

#[gpui::test]
fn draws_only_the_edges_in_view(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    // Two cards far outside the view, so the curve honouring their sides goes
    // off the view as well.
    let far = doc.add_text_node(Rect::from_origin_size(Vec2::new(10_000.0, 10_000.0), Vec2::new(100.0, 100.0)), "far");
    let far_off =
        doc.add_text_node(Rect::from_origin_size(Vec2::new(12_000.0, 10_000.0), Vec2::new(100.0, 100.0)), "off");
    assert!(doc.add_edge(&one, &two).is_some(), "the cards in view are joined");
    assert!(doc.add_edge(&far, &far_off).is_some(), "and so are the cards far off");

    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    assert_eq!(counted::EDGE_PATHS.take(), 1, "a frame draws the edge in view and skips the one out of it");
}

#[gpui::test]
fn draws_while_editing(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    double_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert_eq!(editing(&view, cx), Some((one.clone(), "one".to_owned())));
    let area = view.read_with(cx, |view, _| view.edit_area());
    let Some(area) = area else {
        panic!("an edit is open, so there is an area to draw it in");
    };
    // The box starts at the card, but is never smaller than the readable size.
    assert_eq!(to_vec2(area.origin), Vec2::new(250.0, 250.0));
    assert_eq!(Vec2::new(area.size.width.into(), area.size.height.into()), interact::EDIT_MIN);

    // The card stays drawn under the editor, so its colour and text show
    // around it.
    paint(&view, cx);
    assert_eq!(text_size(&view, cx, "one"), Some(FONT_SIZE));
}

#[gpui::test]
fn a_click_selects_the_card_under_the_pointer_and_raises_it(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);
    assert_eq!(steps(&view, cx), (false, false));

    // The card on top changes neither the order nor the document.
    click(&view, cx, at(camera(), Vec2::new(250.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![two.clone()]);
    assert!(events.borrow().is_empty(), "a click that changes nothing reports nothing");
    assert_eq!(steps(&view, cx), (false, false), "and records nothing");

    // The card below it is raised, which is a change of the document.
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![one.clone()]);
    assert_eq!(events.borrow().clone(), vec!["changed".to_owned()]);
    let top = view.read_with(cx, |view, _| view.doc.nodes.last().map(|node| node.id.clone()));
    assert_eq!(top, Some(one.clone()));
    assert_eq!(steps(&view, cx), (true, false), "raising a card is one step");

    // A press on the background clears the selection and nothing else.
    click(&view, cx, at(camera(), Vec2::new(500.0, 300.0)));
    assert!(selected(&view, cx).is_empty());
    assert_eq!(events.borrow().len(), 1);
}

#[gpui::test]
fn shift_click_adds_and_removes_from_the_selection(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![one.clone()]);
    shift_click(&view, cx, at(camera(), Vec2::new(250.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![one.clone(), two.clone()]);
    shift_click(&view, cx, at(camera(), Vec2::new(250.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![one.clone()], "a second shift click takes the card out again");
}

#[gpui::test]
fn dragging_moves_the_selection_and_is_one_undo_step(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    // Exact numbers: a snapped move would land on the grid instead.
    view.update(cx, |view, cx| {
        view.set_settings(BoardSettings { snap_to_grid: false, snap_to_objects: false, read_only: false }, cx);
    });
    let events = events(&view, cx);
    let before = board_of(&view, cx);

    drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(80.0, 30.0)));
    assert_eq!(rect_of(&view, cx, &one).min, Vec2::new(30.0, -20.0));
    assert_eq!(events.borrow().clone(), vec!["changed".to_owned()], "one drag reports one change");
    assert_eq!(steps(&view, cx), (true, false));

    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx), before, "one drag is one step back");
    assert_eq!(events.borrow().len(), 2, "undo is a change of its own");
    assert!(selected(&view, cx).is_empty(), "undo drops a selection that may be gone");
    assert_eq!(steps(&view, cx), (false, true));

    keys(&view, cx, "secondary-shift-z");
    assert_eq!(rect_of(&view, cx, &one).min, Vec2::new(30.0, -20.0));
    assert_eq!(events.borrow().len(), 3);

    // Nothing left to redo, and nothing to report.
    keys(&view, cx, "secondary-shift-z");
    assert_eq!(events.borrow().len(), 3);
}

#[gpui::test]
fn dragging_follows_the_pointer_at_any_zoom(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc.clone(), cx);

    view.update(cx, |view, cx| {
        view.set_settings(BoardSettings { snap_to_grid: false, snap_to_objects: false, read_only: false }, cx);
    });
    for zoom in [0.5, 1.0, 2.0] {
        view.update(cx, |view, cx| view.set_doc(doc.clone(), cx));
        let camera = Camera { zoom, ..camera() };
        place(&view, cx, camera);
        drag(&view, cx, at(camera, Vec2::new(50.0, 50.0)), at(camera, Vec2::new(120.0, 90.0)));
        assert_eq!(
            rect_of(&view, cx, &one).min,
            Vec2::new(70.0, 40.0),
            "seventy world units right and forty down, whatever the pixels in between, at zoom {zoom}"
        );
    }
}

#[gpui::test]
fn dragging_a_group_takes_what_lies_inside_it(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    let inside = doc.add_text_node(Rect::from_origin_size(Vec2::new(10.0, 10.0), Vec2::new(50.0, 50.0)), "inside");
    let outside = doc.add_text_node(Rect::from_origin_size(Vec2::new(500.0, 500.0), Vec2::new(50.0, 50.0)), "outside");
    doc.nodes.insert(0, group("group", Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, 200.0)), "frame"));
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    view.update(cx, |view, cx| {
        view.set_settings(BoardSettings { snap_to_grid: false, snap_to_objects: false, read_only: false }, cx);
    });

    // The group's own area, where no card lies on top of it.
    drag(&view, cx, at(camera(), Vec2::new(150.0, 150.0)), at(camera(), Vec2::new(160.0, 180.0)));
    assert_eq!(selected(&view, cx), vec!["group".to_owned()]);
    assert_eq!(rect_of(&view, cx, "group").min, Vec2::new(10.0, 30.0));
    assert_eq!(rect_of(&view, cx, &inside).min, Vec2::new(20.0, 40.0), "the card inside moves along");
    assert_eq!(rect_of(&view, cx, &outside).min, Vec2::new(500.0, 500.0), "the card outside stays");
}

#[gpui::test]
fn dragging_the_handle_resizes_down_to_the_smallest_size(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));

    // The handle sits on the bottom-right corner; dragging it past the top-left
    // one stops at the smallest card a document allows.
    drag(&view, cx, at(camera(), Vec2::new(100.0, 100.0)), at(camera(), Vec2::new(0.0, 0.0)));
    let resized = rect_of(&view, cx, &one);
    assert_eq!(resized.size(), Vec2::new(MIN_NODE_SIZE, MIN_NODE_SIZE), "the smallest size stops the handle");
    assert_eq!(resized.min, Vec2::ZERO, "resizing keeps the opposite corner");
}

#[gpui::test]
fn dragging_from_a_port_makes_an_edge(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));

    // The right port of the first card, released over the second one.
    drag(&view, cx, at(camera(), Vec2::new(100.0, 50.0)), at(camera(), Vec2::new(250.0, 50.0)));
    let board = board_of(&view, cx);
    let Some(edge) = board.edges.first() else {
        panic!("releasing over a card makes an edge");
    };
    assert_eq!((edge.from_node.as_str(), edge.to_node.as_str()), (one.as_str(), two.as_str()));
    assert_eq!(edge.from_side, Some(Side::Right), "the edge leaves from the port it was dragged from");
    assert_eq!(events.borrow().len(), 2, "the click and the drag each report one change");
}

#[gpui::test]
fn a_connection_released_over_nothing_leaves_a_card_there(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    let events = events(&view, cx);
    let before = board_of(&view, cx);

    drag(&view, cx, at(camera(), Vec2::new(100.0, 50.0)), at(camera(), Vec2::new(500.0, 300.0)));
    let board = board_of(&view, cx);
    assert_eq!(board.nodes.len(), 3, "a card is left where the drag ended");
    let Some(card) = board.nodes.last() else {
        panic!("the new card is on top");
    };
    assert_eq!(card.rect().center(), Vec2::new(500.0, 300.0), "its middle is at the pointer");
    assert_eq!(card.rect().size(), interact::NEW_CARD, "of the size a double click makes");
    let Some(edge) = board.edges.first() else {
        panic!("the new card is linked to the port");
    };
    assert_eq!((edge.from_node.as_str(), edge.to_node.as_str()), (one.as_str(), card.id.as_str()));
    assert_eq!(edge.from_side, Some(Side::Right), "the link leaves from the port it was dragged from");
    let id = card.id.clone();
    assert_eq!(selected(&view, cx), vec![id.clone()], "the new card is the selection");
    assert_eq!(editing(&view, cx), Some((id, String::new())), "and its text is open to be written");
    assert_eq!(*events.borrow(), vec!["changed".to_owned()], "the new card and its link report one change");

    keys(&view, cx, "escape");
    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx), before, "one step takes away the card and its link");
}

#[gpui::test]
fn deleting_and_undoing_through_the_keys(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    doc.add_edge(&one, &two);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);

    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    let before = board_of(&view, cx);
    keys(&view, cx, "delete");
    let board = board_of(&view, cx);
    assert_eq!(board.nodes.len(), 1, "the selected card is gone");
    assert!(board.edges.is_empty(), "and so is its edge");
    assert!(selected(&view, cx).is_empty());
    assert_eq!(*events.borrow(), vec!["changed".to_owned(); 2], "the click and the delete each report one change");

    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx), before, "the card and its edge come back together");

    // The other key does the same.
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    keys(&view, cx, "backspace");
    assert_eq!(board_of(&view, cx).nodes.len(), 1);
}

#[gpui::test]
fn double_clicking_a_text_card_edits_it_in_place(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);

    double_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert_eq!(editing(&view, cx), Some((one.clone(), "one".to_owned())));
    assert!(events.borrow().is_empty(), "opening an editor changes no document yet");
    assert_eq!(steps(&view, cx), (false, false));

    // The caret starts at the end, so typing goes on writing there.
    cx.simulate_input(" more");
    paint(&view, cx);
    assert_eq!(editing(&view, cx), Some((one.clone(), "one more".to_owned())));
    assert!(events.borrow().is_empty(), "writing is not reported until the edit ends");

    keys(&view, cx, "escape");
    assert_eq!(editing(&view, cx), None);
    assert_eq!(board_of(&view, cx).node(&one).and_then(|node| node.text.clone()), Some("one more".to_owned()));
    assert_eq!(events.borrow().clone(), vec!["changed".to_owned()], "the whole edit is one change");
    assert_eq!(steps(&view, cx), (true, false), "and one step");

    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx).node(&one).and_then(|node| node.text.clone()), Some("one".to_owned()));
}

#[gpui::test]
fn ending_an_edit_without_a_change_reports_nothing(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);
    let before = board_of(&view, cx);

    double_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    keys(&view, cx, "escape");

    assert_eq!(editing(&view, cx), None);
    assert_eq!(board_of(&view, cx), before);
    assert!(events.borrow().is_empty(), "an edit that wrote nothing is no change");
    assert_eq!(steps(&view, cx), (false, false), "and no step");
}

#[gpui::test]
fn backspace_in_the_editor_deletes_a_character_not_the_card(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    double_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    keys(&view, cx, "backspace");
    assert_eq!(editing(&view, cx), Some((one.clone(), "on".to_owned())), "the open editor keeps the keys");
    assert!(board_of(&view, cx).node(&one).is_some());

    keys(&view, cx, "escape");
    assert_eq!(board_of(&view, cx).node(&one).and_then(|node| node.text.clone()), Some("on".to_owned()));
}

#[gpui::test]
fn a_press_outside_the_edit_box_ends_the_edit_and_does_nothing_else(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);

    double_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    cx.simulate_input(" more");
    paint(&view, cx);
    assert_eq!(editing(&view, cx), Some((one.clone(), "one more".to_owned())));

    // A press in the box belongs to the editor.
    click(&view, cx, point(px(300.0), px(280.0)));
    assert!(editing(&view, cx).is_some(), "a press in the box leaves the edit open");

    // A press on the board only ends it: no card is selected, none is added.
    click(&view, cx, point(px(700.0), px(560.0)));
    assert_eq!(editing(&view, cx), None);
    assert_eq!(board_of(&view, cx).nodes.len(), 2, "the press made no card");
    assert!(selected(&view, cx).is_empty(), "and selected nothing");
    assert_eq!(board_of(&view, cx).node(&one).and_then(|node| node.text.clone()), Some("one more".to_owned()));
    assert_eq!(events.borrow().clone(), vec!["changed".to_owned()], "the edit is written once");
}

#[gpui::test]
fn double_clicking_the_background_makes_a_card_and_edits_it(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);
    let world = Vec2::new(500.0, 300.0);

    double_click(&view, cx, at(camera(), world));
    let board = board_of(&view, cx);
    assert_eq!(board.nodes.len(), 3, "a card was added");
    let Some(card) = board.nodes.last() else {
        panic!("the new card is on top");
    };
    assert_eq!(card.rect(), Rect::from_center_size(world, interact::NEW_CARD), "the card is made where the pointer is");
    assert_eq!(card.text.as_deref(), Some(""));
    assert_eq!(selected(&view, cx), vec![card.id.clone()]);
    let id = card.id.clone();
    assert_eq!(editing(&view, cx), Some((id.clone(), String::new())), "the new card is written in at once");
    assert_eq!(events.borrow().clone(), vec!["changed".to_owned()], "adding the card is reported");

    cx.simulate_input("hi");
    paint(&view, cx);
    keys(&view, cx, "escape");
    assert_eq!(board_of(&view, cx).node(&id).and_then(|node| node.text.clone()), Some("hi".to_owned()));
    assert_eq!(events.borrow().len(), 2, "writing the text is the second change");

    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx).nodes.len(), 3, "one step back, the card is still there");
    assert_eq!(board_of(&view, cx).node(&id).and_then(|node| node.text.clone()), Some(String::new()));
    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx).nodes.len(), 2, "the second step back takes the card away");
}

#[gpui::test]
fn double_clicking_a_file_card_asks_to_open_it(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    let file = doc.add_file_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, 100.0)), "Notes/Ideas.md");
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);
    let before = board_of(&view, cx);

    double_click(&view, cx, at(camera(), Vec2::new(100.0, 50.0)));
    assert_eq!(events.borrow().clone(), vec!["open Notes/Ideas.md".to_owned()]);
    assert_eq!(editing(&view, cx), None, "a file card has no text to write");
    assert_eq!(selected(&view, cx), vec![file], "it is selected like any other card");
    assert_eq!(board_of(&view, cx), before, "opening a file changes no board");
}

#[gpui::test]
fn double_clicking_a_group_or_a_link_starts_no_edit(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.add_text_node(Rect::from_origin_size(Vec2::new(300.0, 0.0), Vec2::new(100.0, 100.0)), "card");
    doc.nodes.insert(0, group("frame", Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, 200.0)), "frame"));
    doc.nodes.push(link(
        "link",
        Rect::from_origin_size(Vec2::new(600.0, 0.0), Vec2::new(200.0, 100.0)),
        "https://example.com",
    ));
    let (view, cx) = open(doc, cx);
    // World x is view x, world y is view y - 250.
    let camera = Camera { center: Vec2::new(400.0, 50.0), zoom: 1.0 };
    place(&view, cx, camera);
    let events = events(&view, cx);
    let before = board_of(&view, cx);

    double_click(&view, cx, at(camera, Vec2::new(150.0, 150.0)));
    assert_eq!(editing(&view, cx), None, "a group has no text to write");
    double_click(&view, cx, at(camera, Vec2::new(700.0, 50.0)));
    assert_eq!(editing(&view, cx), None, "nor has a link card");
    assert_eq!(board_of(&view, cx), before, "neither was raised or changed");
    assert_eq!(*events.borrow(), vec!["open url https://example.com".to_owned()], "a web card opens its page");
}

#[gpui::test]
fn dragging_the_background_pans_the_camera(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);
    let before = camera_of(&view, cx);
    let start = point(px(700.0), px(560.0));
    let end = point(px(600.0), px(510.0));
    let held = before.view_to_world(to_vec2(start), viewport());

    // The camera moves with the middle button; the left one now selects.
    cx.simulate_mouse_down(start, MouseButton::Middle, Modifiers::none());
    cx.simulate_mouse_move(end, Some(MouseButton::Middle), Modifiers::none());
    cx.simulate_mouse_up(end, MouseButton::Middle, Modifiers::none());
    paint(&view, cx);
    let after = camera_of(&view, cx);
    assert_eq!(after.zoom, before.zoom, "panning does not zoom");
    assert!(close(after.view_to_world(to_vec2(end), viewport()), held), "the world point under the pointer stays put");
    assert!(events.borrow().is_empty(), "panning changes no document");
    assert_eq!(steps(&view, cx), (false, false));
}

#[gpui::test]
fn scrolling_pans_and_secondary_scrolling_zooms_about_the_pointer(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);
    let at = point(px(600.0), px(500.0));

    // A plain scroll moves the board with the wheel.
    let before = camera_of(&view, cx);
    scroll(&view, cx, at, 100.0, Modifiers::none());
    let after = camera_of(&view, cx);
    assert_eq!(after.zoom, before.zoom, "a plain scroll does not zoom");
    assert_eq!(after.center, before.center + Vec2::new(0.0, 100.0), "it moves the board by the wheel's distance");

    // A secondary scroll zooms about the pointer, which stays over the same
    // place on the board.
    let before = camera_of(&view, cx);
    let held = before.view_to_world(to_vec2(at), viewport());
    scroll(&view, cx, at, 100.0, Modifiers::secondary_key());
    let after = camera_of(&view, cx);
    assert!(after.zoom > before.zoom, "scrolling with the secondary key zooms in");
    assert!(close(after.view_to_world(to_vec2(at), viewport()), held), "the point under the pointer stays put");

    // However long the wheel turns, the zoom stays in its limits.
    for _ in 0..20 {
        scroll(&view, cx, at, 2000.0, Modifiers::secondary_key());
    }
    assert_eq!(camera_of(&view, cx).zoom, Camera::MAX_ZOOM);
    for _ in 0..20 {
        scroll(&view, cx, at, -2000.0, Modifiers::secondary_key());
    }
    assert_eq!(camera_of(&view, cx).zoom, Camera::MIN_ZOOM);
    assert!(events.borrow().is_empty(), "the camera belongs to the view, not to the document");
}

#[gpui::test]
fn a_scroll_ends_an_edit_and_keeps_its_text(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);
    let away = point(px(700.0), px(560.0));

    double_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    cx.simulate_input(" more");
    paint(&view, cx);
    scroll(&view, cx, away, 40.0, Modifiers::none());

    assert_eq!(editing(&view, cx), None, "the board moves under the card, so the edit ends");
    assert_eq!(board_of(&view, cx).node(&one).and_then(|node| node.text.clone()), Some("one more".to_owned()));
    assert_eq!(events.borrow().clone(), vec!["changed".to_owned()]);

    // With nothing to write, a scroll reports nothing.
    scroll(&view, cx, away, 40.0, Modifiers::none());
    assert_eq!(events.borrow().len(), 1);
}

#[gpui::test]
fn set_doc_replaces_the_board_and_keeps_the_camera(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    let camera = Camera { center: Vec2::new(150.0, 50.0), zoom: 2.0 };
    place(&view, cx, camera);
    let events = events(&view, cx);

    click(&view, cx, at(camera, Vec2::new(50.0, 50.0)));
    drag(&view, cx, at(camera, Vec2::new(50.0, 50.0)), at(camera, Vec2::new(80.0, 30.0)));
    assert_eq!(steps(&view, cx), (true, false));
    let reported = events.borrow().len();

    let mut other = CanvasDoc::default();
    other.add_text_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, 200.0)), "other");
    view.update(cx, |view, cx| view.set_doc(other.clone(), cx));
    paint(&view, cx);

    assert_eq!(board_of(&view, cx), other, "the board is the new one");
    assert_eq!(camera_of(&view, cx), camera, "the camera belongs to the view, not to the document");
    assert!(selected(&view, cx).is_empty(), "the old selection names cards of another board");
    assert_eq!(steps(&view, cx), (false, false), "the other document has its own history");
    assert_eq!(events.borrow().len(), reported, "opening a document reports no change");
}

#[gpui::test]
fn set_doc_while_editing_drops_the_edit_without_writing_it(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);

    double_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    cx.simulate_input(" more");
    paint(&view, cx);

    let mut other = CanvasDoc::default();
    other.add_text_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, 200.0)), "other");
    view.update(cx, |view, cx| view.set_doc(other.clone(), cx));
    paint(&view, cx);

    assert_eq!(editing(&view, cx), None, "the edit belonged to the board that is gone");
    assert_eq!(board_of(&view, cx), other, "nothing of the edit was written");
    assert!(events.borrow().is_empty(), "nothing was written, so nothing is reported");
}

#[gpui::test]
fn an_escape_with_no_edit_open_does_nothing(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);
    // The topmost card, so the click changes nothing either.
    click(&view, cx, at(camera(), Vec2::new(250.0, 50.0)));
    let before = board_of(&view, cx);

    keys(&view, cx, "escape");

    assert_eq!(board_of(&view, cx), before);
    assert!(!selected(&view, cx).is_empty(), "escape ends an edit, it does not clear the selection");
    assert!(events.borrow().is_empty());
}

/// A board holding one file card of the usual size, around the origin.
fn file_board(path: &str) -> CanvasDoc {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(file_card("note", Rect::from_origin_size(Vec2::ZERO, Vec2::new(400.0, 300.0)), path));
    doc
}

#[gpui::test]
fn a_file_card_shows_its_name_and_the_start_of_its_note(cx: &mut TestAppContext) {
    let (view, cx) = open(file_board("Notes/Ideas.md"), cx);
    set_texts(&view, cx, &[("Notes/Ideas.md", "A note\nwith two lines")]);

    place(&view, cx, camera());
    assert_eq!(
        text_size(&view, cx, "Ideas"),
        Some(f32::from(FONT_UI_SMALL)),
        "a file card is titled with its file name, in the small size"
    );
    assert_eq!(text_size(&view, cx, "A note\nwith two lines"), Some(FONT_SIZE), "and shows the start of its note");
    assert!(text_size(&view, cx, "Notes/Ideas.md").is_none(), "the path is not what a file card shows");
}

#[gpui::test]
fn pdf_card_turns_pages_with_undo_and_opens_at_that_page(cx: &mut TestAppContext) {
    let (view, cx) = open(file_board("book.PDF"), cx);
    place(&view, cx, camera());
    let log = events(&view, cx);
    assert!(cx.debug_bounds("board-page-next").is_none());
    let counts = [("book.PDF".into(), 2), ("book.PDF#page=2".into(), 2)].into();
    view.update(cx, |view, cx| view.set_file_image_status(Default::default(), counts, cx));
    let center = at(camera(), Vec2::new(120., 70.));
    cx.simulate_mouse_move(center, None, Modifiers::none());
    repaint(&view, cx);
    press_control(&view, cx, "board-page-prev");
    press_control(&view, cx, "board-page-next");
    press_control(&view, cx, "board-page-next");
    assert_eq!(log.borrow().as_slice(), ["changed"]);
    press_control(&view, cx, "board-page-prev");
    assert_eq!(board_of(&view, cx).node("note").unwrap().subpath.as_deref(), Some("#page=1"));
    keys(&view, cx, "secondary-z");
    double_click(&view, cx, center);
    assert_eq!(log.borrow().as_slice(), ["changed", "changed", "changed", "open book.PDF#page=2"]);
}

#[gpui::test]
fn picture_status_keeps_the_file_name(cx: &mut TestAppContext) {
    let (view, cx) = open(file_board("Photos/Sky.png"), cx);
    place(&view, cx, camera());
    for message in ["Loading…", "Cannot read this file"] {
        view.update(cx, |view, cx| {
            view.set_file_image_status([("Photos/Sky.png".into(), message.into())].into(), Default::default(), cx)
        });
        repaint(&view, cx);
        assert!(text_size(&view, cx, "Sky.png").is_some());
        assert!(text_size(&view, cx, message).is_some());
    }
}

#[gpui::test]
fn a_file_card_without_text_shows_its_name_alone(cx: &mut TestAppContext) {
    let (view, cx) = open(file_board("Notes/Ideas.md"), cx);
    // The texts of a vault need not hold every card's path.
    set_texts(&view, cx, &[("Notes/Other.md", "another note")]);

    place(&view, cx, camera());
    assert_eq!(
        shaped(&view, cx),
        vec![("Ideas".to_owned(), f32::from(FONT_UI_SMALL))],
        "the name is all a file card without a note shows"
    );
}

#[gpui::test]
fn front_matter_is_skipped_in_a_file_card(cx: &mut TestAppContext) {
    let (view, cx) = open(file_board("Notes/Ideas.md"), cx);
    set_texts(&view, cx, &[("Notes/Ideas.md", "---\ntags: [a]\n---\n# Title\nbody")]);

    // Drawn as blocks: a readable zoom draws the note in Reading view.
    let zoom = READABLE_ZOOM * 0.9;
    place(&view, cx, Camera { zoom, ..camera() });
    assert_eq!(text_size(&view, cx, "# Title\nbody"), Some(FONT_SIZE * zoom), "the note starts after its front matter");
    assert!(shaped(&view, cx).iter().all(|(body, _)| !body.contains("tags")), "the front matter itself is not drawn");
}

#[gpui::test]
fn a_file_card_shows_as_much_of_its_note_as_it_has_room_for(cx: &mut TestAppContext) {
    let text = "é".repeat(98_000);
    let mut doc = CanvasDoc::default();
    let size = |width, height| Rect::from_origin_size(Vec2::ZERO, Vec2::new(width, height));
    doc.nodes.push(file_card("small", size(200.0, 100.0), "Small.md"));
    doc.nodes.push(file_card("large", size(2000.0, 2000.0), "Large.md"));
    let (view, cx) = open(doc, cx);
    set_texts(&view, cx, &[("Small.md", &text), ("Large.md", &format!("a{text}"))]);

    // At a readable zoom an editor scrolls the note; below it the board draws the note itself.
    place(&view, cx, Camera { zoom: READABLE_ZOOM * 0.9, ..camera() });
    let longest = |start: char| {
        let bodies = shaped(&view, cx).into_iter().map(|(body, _)| body);
        bodies.filter(|body| body.starts_with(start) && body.contains('é')).map(|body| body.len()).max().unwrap()
    };
    // 2,000 by 2,000 units take more than 20,000 characters; a small card does not shape the whole note.
    assert!(longest('a') > 40_000, "the large card is filled: {}", longest('a'));
    assert!(longest('é') < 4_000, "the small card shapes what it can show: {}", longest('é'));
}

#[gpui::test]
fn a_file_card_too_small_for_a_line_still_shows_its_name(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(file_card("note", Rect::from_origin_size(Vec2::ZERO, Vec2::new(10.0, 10.0)), "Notes/Ideas.md"));
    let (view, cx) = open(doc, cx);
    set_texts(&view, cx, &[("Notes/Ideas.md", "a note")]);

    place(&view, cx, camera());
    assert_eq!(
        shaped(&view, cx),
        vec![("Ideas".to_owned(), f32::from(FONT_UI_SMALL))],
        "the name stands above the card, where ten pixels still leave room for it"
    );
}

#[gpui::test]
fn set_file_texts_changes_what_a_card_shows(cx: &mut TestAppContext) {
    let (view, cx) = open(file_board("Notes/Ideas.md"), cx);
    let events = events(&view, cx);

    set_texts(&view, cx, &[("Notes/Ideas.md", "first note")]);
    repaint(&view, cx);
    assert!(text_size(&view, cx, "first note").is_some(), "a card shows the text it was given");

    set_texts(&view, cx, &[("Notes/Ideas.md", "second note")]);
    repaint(&view, cx);
    assert!(text_size(&view, cx, "second note").is_some(), "the next text is shown");
    assert!(text_size(&view, cx, "first note").is_none(), "and the one before it is gone");
    assert!(events.borrow().is_empty(), "giving texts changes no document");
}

#[gpui::test]
fn panning_reuses_a_shape_and_zooming_shapes_it_again(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(file_card(
        "note",
        Rect::from_center_size(camera().center, Vec2::new(400.0, 300.0)),
        "Notes/Ideas.md",
    ));
    let (view, cx) = open(doc, cx);
    set_texts(&view, cx, &[("Notes/Ideas.md", "a note")]);

    place(&view, cx, camera());
    assert_eq!(shapes(&view, cx, "Ideas"), 1, "the first frame shapes the name");

    look(&view, cx, camera());
    look(&view, cx, Camera { center: Vec2::new(200.0, 100.0), zoom: 1.0 });
    assert_eq!(shapes(&view, cx, "Ideas"), 1, "another frame and a pan change neither text nor size");

    look(&view, cx, Camera { center: Vec2::new(150.0, 50.0), zoom: 2.0 });
    assert_eq!(shapes(&view, cx, "Ideas"), 2, "another zoom shapes it again");
}

#[gpui::test]
fn adding_a_file_card_puts_it_in_the_middle_of_the_view_selected(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    // Panned and zoomed away from the default view, so the card's place shows
    // which middle it was made in.
    let cam = Camera { center: Vec2::new(500.0, 400.0), zoom: 2.0 };
    place(&view, cx, cam);
    // A press on the background focuses the board and selects nothing.
    click(&view, cx, point(px(400.0), px(300.0)));
    let events = events(&view, cx);
    let before = board_of(&view, cx);

    view.update(cx, |view, cx| view.add_file_card("Notes/New.md".to_owned(), cx));
    paint(&view, cx);

    let board = board_of(&view, cx);
    let Some(card) = board.nodes.last() else {
        panic!("the new file card is on top");
    };
    assert_eq!(card.kind, NodeType::File);
    assert_eq!(card.file.as_deref(), Some("Notes/New.md"));
    assert_eq!(
        card.rect(),
        Rect::from_center_size(cam.center, interact::FILE_CARD),
        "the card is made in the middle of what the view shows"
    );
    assert_eq!(selected(&view, cx), vec![card.id.clone()], "and is the only selected card");
    assert_eq!(events.borrow().clone(), vec!["changed".to_owned()], "adding the card is reported once");
    assert_eq!(steps(&view, cx), (true, false), "and is one step");

    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx), before, "one step back takes the card away");
}

#[gpui::test]
fn shift_1_fits_the_whole_board(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    let away = Camera { center: Vec2::new(900.0, 900.0), zoom: 3.0 };
    place(&view, cx, away);
    click(&view, cx, point(px(700.0), px(560.0)));
    let events = events(&view, cx);

    keys(&view, cx, "shift-1");
    assert!(
        same_camera(camera_of(&view, cx), fit(&board_of(&view, cx), viewport())),
        "the whole board is fitted into the viewport, from {:?}",
        camera_of(&view, cx)
    );
    assert!(events.borrow().is_empty(), "fitting the board changes no document");

    // An empty board has nothing to fit, so the default view is shown.
    view.update(cx, |view, cx| view.set_doc(CanvasDoc::default(), cx));
    place(&view, cx, away);
    click(&view, cx, point(px(700.0), px(560.0)));
    keys(&view, cx, "shift-1");
    assert_eq!(camera_of(&view, cx), Camera::default());
}

#[gpui::test]
fn shift_2_fits_the_selection(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(500.0, 300.0)));
    let events = events(&view, cx);

    keys(&view, cx, "shift-2");
    assert_eq!(camera_of(&view, cx), camera(), "with nothing selected there is nothing to fit");

    view.update(cx, |view, cx| {
        view.selected = vec![one.clone()];
        cx.notify();
    });
    paint(&view, cx);
    keys(&view, cx, "shift-2");
    assert!(
        same_camera(camera_of(&view, cx), fit_of(rect_of(&view, cx, &one))),
        "one selected card is fitted: {:?}",
        camera_of(&view, cx)
    );

    view.update(cx, |view, cx| {
        view.selected = vec![one.clone(), two.clone()];
        cx.notify();
    });
    paint(&view, cx);
    keys(&view, cx, "shift-2");
    let both = rect_of(&view, cx, &one).union(rect_of(&view, cx, &two));
    assert!(
        same_camera(camera_of(&view, cx), fit_of(both)),
        "every selected card is fitted: {:?}",
        camera_of(&view, cx)
    );
    assert!(events.borrow().is_empty(), "fitting the selection changes no document");
}

#[gpui::test]
fn secondary_a_selects_every_node(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(500.0, 300.0)));
    let events = events(&view, cx);
    let before = board_of(&view, cx);

    keys(&view, cx, "secondary-a");
    assert_eq!(selected(&view, cx), vec![one, two], "every node, in the order of the document");
    assert_eq!(board_of(&view, cx), before, "selecting changes no document");
    assert!(events.borrow().is_empty(), "and reports nothing");

    // Selecting everything again changes nothing either.
    keys(&view, cx, "secondary-a");
    assert_eq!(selected(&view, cx).len(), 2);
    assert!(events.borrow().is_empty());
}

#[gpui::test]
fn the_board_keys_belong_to_the_editor_while_a_card_is_edited(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    double_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert_eq!(editing(&view, cx), Some((one.clone(), "one".to_owned())));

    // The shifted key types its character; the board does not fit itself.
    keys(&view, cx, "shift-1->!");
    assert_eq!(editing(&view, cx), Some((one.clone(), "one!".to_owned())), "the editor keeps the shifted key");
    assert_eq!(camera_of(&view, cx), camera(), "the board did not fit itself");

    keys(&view, cx, "shift-2");
    assert_eq!(camera_of(&view, cx), camera(), "nor did it fit a selection");

    // The editor selects its own text, not every card of the board.
    keys(&view, cx, "secondary-a");
    assert!(selected(&view, cx).is_empty(), "opening an edit selected no card, and the key selected none either");
    cx.simulate_input("X");
    paint(&view, cx);
    assert_eq!(editing(&view, cx), Some((one, "X".to_owned())), "the whole text was selected and replaced");
}

/// The bounds of the floating control with the given debug name.
pub(crate) fn control_bounds(cx: &mut VisualTestContext, name: &'static str) -> Bounds<Pixels> {
    cx.debug_bounds(name).unwrap_or_else(|| panic!("no control named {name}"))
}

/// Clicks the floating control with the given debug name, then repaints.
pub(crate) fn press_control(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, name: &'static str) {
    let center = control_bounds(cx, name).center();
    cx.simulate_click(center, Modifiers::none());
    paint(view, cx);
}

#[gpui::test]
fn the_zoom_in_button_zooms_about_the_middle_of_the_view(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let middle = camera().view_to_world(viewport() / 2.0, viewport());

    press_control(&view, cx, "board-zoom-in");
    let camera = camera_of(&view, cx);
    assert!((camera.zoom - ZOOM_STEP).abs() < 1e-3, "one press zooms by {ZOOM_STEP}, not to {}", camera.zoom);
    assert!(
        close(camera.view_to_world(viewport() / 2.0, viewport()), middle),
        "the middle of the view stays where it is"
    );
}

#[gpui::test]
fn the_zoom_out_button_zooms_out_about_the_middle_of_the_view(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let middle = camera().view_to_world(viewport() / 2.0, viewport());

    press_control(&view, cx, "board-zoom-out");
    let camera = camera_of(&view, cx);
    assert!((camera.zoom - 1.0 / ZOOM_STEP).abs() < 1e-3, "one press zooms out by {ZOOM_STEP}, not to {}", camera.zoom);
    assert!(
        close(camera.view_to_world(viewport() / 2.0, viewport()), middle),
        "the middle of the view stays where it is"
    );
}

#[gpui::test]
fn the_fit_button_shows_the_whole_board(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, Camera { center: Vec2::new(900.0, 900.0), zoom: 3.0 });
    let events = events(&view, cx);

    press_control(&view, cx, "board-fit");
    assert!(
        same_camera(camera_of(&view, cx), fit(&board_of(&view, cx), viewport())),
        "the whole board is fitted into the viewport, from {:?}",
        camera_of(&view, cx)
    );
    assert!(events.borrow().is_empty(), "fitting the board changes no document");
}

#[gpui::test]
fn the_undo_and_redo_buttons_step_through_the_history(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let before = rect_of(&view, cx, &one);
    drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(150.0, 150.0)));
    let moved = rect_of(&view, cx, &one);
    assert_ne!(moved, before, "the card was dragged");

    press_control(&view, cx, "board-undo");
    assert_eq!(rect_of(&view, cx, &one), before, "undo takes the drag back");

    press_control(&view, cx, "board-redo");
    assert_eq!(rect_of(&view, cx, &one), moved, "redo puts the drag back");
}

#[gpui::test]
fn the_add_button_adds_a_card_in_the_middle_of_the_view(cx: &mut TestAppContext) {
    let (view, cx) = open(CanvasDoc::default(), cx);
    place(&view, cx, camera());
    let events = events(&view, cx);

    press_control(&view, cx, "board-add-card");
    let doc = board_of(&view, cx);
    let [node] = doc.nodes.as_slice() else {
        panic!("one card is added, not {}", doc.nodes.len());
    };
    let middle = camera().view_to_world(viewport() / 2.0, viewport());
    assert!(
        close(node.rect().center(), middle),
        "the card is in the middle of the view, at {:?}",
        node.rect().center()
    );
    assert_eq!(selected(&view, cx), vec![node.id.clone()], "the new card is selected");
    assert_eq!(editing(&view, cx).map(|(id, _)| id), Some(node.id.clone()), "and opened to be written");
    assert_eq!(*events.borrow(), vec!["changed".to_owned()], "adding a card is one change to save");
}

#[gpui::test]
fn a_press_on_a_control_does_not_reach_the_board(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![one.clone()], "the card under the pointer is selected");
    let before = board_of(&view, cx);

    // The buttons stand over empty board, where a press of the board's own
    // would clear the selection and start a drag.
    press_control(&view, cx, "board-fit");
    assert_eq!(selected(&view, cx), vec![one], "a press on a control leaves the selection alone");
    assert_eq!(board_of(&view, cx), before, "and changes nothing on the board");
}

/// The selected links as the view has them.
fn links_now(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Vec<String> {
    view.read_with(cx, |view, _| view.links.clone())
}

fn use_tool(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, tool: Tool) {
    view.update(cx, |view, cx| view.set_tool(tool, cx));
    paint(view, cx);
}

/// The ends of the only link of the board: from, its side, to, its side.
fn only_link(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> (String, Option<Side>, String, Option<Side>) {
    let doc = board_of(view, cx);
    let [link] = doc.edges.as_slice() else {
        panic!("one link, not {}", doc.edges.len());
    };
    assert!(!link.is_branch(), "a link drawn by hand is an ordinary one");
    (link.from_node.clone(), link.from_side, link.to_node.clone(), link.to_side)
}

#[gpui::test]
fn the_ports_of_the_card_under_the_pointer_work_without_a_selection(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let log = events(&view, cx);

    // Over the right port of the first card, which is not selected.
    cx.simulate_mouse_move(at(camera(), Vec2::new(103.0, 50.0)), None, Modifiers::none());
    paint(&view, cx);
    let hot = view.read_with(cx, |view, _| (view.hover_card.clone(), view.hot_port.clone()));
    assert_eq!(hot, (Some(one.clone()), Some((one.clone(), Side::Right))), "its ports show, the one under the pointer");

    drag(&view, cx, at(camera(), Vec2::new(103.0, 50.0)), at(camera(), Vec2::new(250.0, 50.0)));
    assert_eq!(only_link(&view, cx), (one, Some(Side::Right), two, None), "the side at the far card stays open");
    assert!(selected(&view, cx).is_empty(), "a press on a port selects nothing");
    assert_eq!(*log.borrow(), vec!["changed".to_owned()]);
}

#[gpui::test]
fn a_link_let_go_near_a_port_ends_at_that_side_and_beside_it_leaves_the_side_open(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    use_tool(&view, cx, Tool::Connector);

    // Ten view pixels left of the left port of the second card, outside it.
    drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(190.0, 50.0)));
    assert_eq!(only_link(&view, cx), (one.clone(), None, two.clone(), Some(Side::Left)));

    keys(&view, cx, "secondary-z");
    drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(260.0, 70.0)));
    assert_eq!(only_link(&view, cx), (one, None, two, None), "on the card away from its ports");
}

#[gpui::test]
fn the_tool_links_any_card_and_marks_the_one_it_would_end_at(cx: &mut TestAppContext) {
    let (mut doc, one, _) = board();
    doc.nodes.push(file_card(
        "ink",
        Rect::from_origin_size(Vec2::new(0.0, 200.0), Vec2::new(100.0, 100.0)),
        "Ink/a.svg",
    ));
    let stroke = olivin_canvas::Stroke {
        points: vec![Vec2::new(0.0, 50.0), Vec2::new(100.0, 50.0)],
        color: "#000000".to_owned(),
        width: 2.0,
        opacity: 1.0,
        smooth: false,
    };
    let view_box = Rect::from_origin_size(Vec2::ZERO, Vec2::new(100.0, 100.0));
    doc.drawings.insert("ink".to_owned(), olivin_canvas::Drawing { view: view_box, strokes: vec![stroke] });
    doc.nodes.insert(0, group("frame", Rect::from_origin_size(Vec2::new(300.0, 150.0), Vec2::new(200.0, 200.0)), "G"));
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    use_tool(&view, cx, Tool::Connector);

    // While it is drawn, the card under the pointer is the one marked.
    cx.simulate_mouse_down(at(camera(), Vec2::new(50.0, 50.0)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at(camera(), Vec2::new(50.0, 250.0)), Some(MouseButton::Left), Modifiers::none());
    paint(&view, cx);
    let preview = view.read_with(cx, |view, _| view.drag.as_ref().and_then(interact::Drag::preview));
    assert_eq!(preview.map(|(start, side, _)| (start, side)), Some((Vec2::new(50.0, 100.0), Side::Bottom)));
    cx.simulate_mouse_up(at(camera(), Vec2::new(50.0, 250.0)), MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    assert_eq!(only_link(&view, cx), (one.clone(), None, "ink".to_owned(), None), "a drawing is an end");

    // A group is one as well.
    keys(&view, cx, "secondary-z");
    drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(450.0, 300.0)));
    assert_eq!(only_link(&view, cx), (one.clone(), None, "frame".to_owned(), None), "a group is an end");

    // Let go on the card it began at: nothing.
    let before = board_of(&view, cx);
    drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(70.0, 30.0)));
    assert_eq!(board_of(&view, cx), before, "a link to itself is no link");

    // A press on the empty board does nothing, and the tool stays.
    drag(&view, cx, at(camera(), Vec2::new(-150.0, -150.0)), at(camera(), Vec2::new(50.0, 50.0)));
    assert_eq!(board_of(&view, cx), before);
    assert_eq!(view.read_with(cx, |view, _| view.tool()), Tool::Connector);
}

#[gpui::test]
fn the_tool_let_go_on_the_empty_board_leaves_a_card_to_write(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    use_tool(&view, cx, Tool::Connector);
    let before = board_of(&view, cx);

    drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(50.0, 300.0)));
    let board = board_of(&view, cx);
    let Some(card) = board.nodes.last() else {
        panic!("a card is left there");
    };
    assert_eq!(card.rect().center(), Vec2::new(50.0, 300.0));
    assert_eq!(only_link(&view, cx), (one, None, card.id.clone(), None), "no side is fixed at its start");
    assert_eq!(editing(&view, cx), Some((card.id.clone(), String::new())), "its text is written at once");

    keys(&view, cx, "escape");
    keys(&view, cx, "secondary-z");
    assert_eq!(board_of(&view, cx), before, "one step takes away the card and its link");
}

#[gpui::test]
fn a_second_link_between_the_same_two_cards_selects_the_first(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    use_tool(&view, cx, Tool::Connector);
    drag(&view, cx, at(camera(), Vec2::new(50.0, 50.0)), at(camera(), Vec2::new(250.0, 50.0)));
    let first = board_of(&view, cx).edges.first().map(|edge| edge.id.clone());
    let log = events(&view, cx);

    drag(&view, cx, at(camera(), Vec2::new(30.0, 70.0)), at(camera(), Vec2::new(270.0, 30.0)));
    assert_eq!(board_of(&view, cx).edges.len(), 1, "no second link is made");
    assert_eq!(Some(links_now(&view, cx)), first.map(|id| vec![id]), "the one there is selected");
    assert!(log.borrow().is_empty(), "and nothing changed");

    // The other way round is a link of its own.
    drag(&view, cx, at(camera(), Vec2::new(250.0, 50.0)), at(camera(), Vec2::new(50.0, 50.0)));
    assert_eq!(board_of(&view, cx).edges.len(), 2);
}

#[gpui::test]
fn a_read_only_board_has_no_ports_and_draws_no_link(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    view.update(cx, |view, cx| view.set_settings(BoardSettings { read_only: true, ..BoardSettings::default() }, cx));
    use_tool(&view, cx, Tool::Connector);
    assert_eq!(view.read_with(cx, |view, _| view.tool()), Tool::Select, "only Select on a read-only board");
    let before = board_of(&view, cx);

    cx.simulate_mouse_move(at(camera(), Vec2::new(100.0, 50.0)), None, Modifiers::none());
    paint(&view, cx);
    let shown = view.read_with(cx, |view, _| (view.port_card(), view.hot_port.clone()));
    assert_eq!(shown, (None, None), "no ports show");

    drag(&view, cx, at(camera(), Vec2::new(100.0, 50.0)), at(camera(), Vec2::new(250.0, 50.0)));
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    drag(&view, cx, at(camera(), Vec2::new(100.0, 50.0)), at(camera(), Vec2::new(250.0, 50.0)));
    assert_eq!(board_of(&view, cx), before, "no link and no card are made");
    assert_eq!(selected(&view, cx), vec![one], "the board still selects");
}

#[gpui::test]
fn every_way_and_stroke_paints(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let mut ids = Vec::new();
    for (index, (dash, way)) in [
        (Dash::Solid, Way::Square),
        (Dash::Dotted, Way::Straight),
        (Dash::Short, Way::Curved),
        (Dash::Long, Way::Square),
    ]
    .into_iter()
    .enumerate()
    {
        let (from, to) = if index % 2 == 0 { (&one, &two) } else { (&two, &one) };
        let id = doc.add_edge(from, to);
        if let Some(edge) = edge_mut(&mut doc, id.as_deref()) {
            edge.set_dash(dash);
            edge.set_way(way);
            edge.label = Some(format!("label {index}"));
        }
        ids.extend(id);
    }
    let (view, cx) = open(doc, cx);
    for zoom in [0.5, 1.0, 3.0] {
        place(&view, cx, Camera { zoom, ..camera() });
        assert_eq!(counted::EDGE_PATHS.take(), 4, "every link is drawn at zoom {zoom}");
    }
    assert!(text_size(&view, cx, "label 3").is_some(), "the label of a square link stands at its middle");
    assert_eq!(ids.len(), 4);
}
