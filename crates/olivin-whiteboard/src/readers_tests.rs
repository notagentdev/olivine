//! Markdown in cards, the wheel, links and task boxes in them, a note edited in place, the lasso, a loop, the
//! buttons of web cards and the help panel: each with simulated input. Contract: `docs/contracts.md`, "Whiteboards:
//! Markdown in cards, group pictures, menus".

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{Modifiers, MouseButton, TestAppContext, VisualTestContext, point, px};
use olivin_editor::{EditorEvent, Mode, WebPicture};
use olivin_ui::FONT_TEXT;

use super::*;
use crate::ui_tests::*;

const LONG: &str = "# Long\n\n- one\n- two\n- three\n- four\n- five\n- six\n- seven\n- eight\n- nine\n- ten\n- eleven\n- twelve\n- thirteen\n- fourteen\n- fifteen\n- sixteen";

/// A board with one text card per text, 200 by 100, side by side from (0, 0).
fn cards(texts: &[&str]) -> (CanvasDoc, Vec<String>) {
    let mut doc = CanvasDoc::default();
    let ids = texts
        .iter()
        .enumerate()
        .map(|(at, text)| {
            doc.add_text_node(Rect::from_origin_size(Vec2::new(at as f32 * 300.0, 0.0), Vec2::new(200.0, 100.0)), text)
        })
        .collect();
    (doc, ids)
}

fn readers(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Vec<String> {
    view.read_with(cx, |view, _| view.card_editors().into_iter().map(|(id, _)| id).collect())
}

fn reader(view: &Entity<WhiteboardView>, cx: &TestAppContext, id: &str) -> Option<Entity<Editor>> {
    view.read_with(cx, |view, _| view.readers.get(id).map(|reader| reader.editor.clone()))
}

/// The top left corner of the text of a card in window pixels, and the scale its editor draws at.
fn text_origin(view: &Entity<WhiteboardView>, cx: &TestAppContext, id: &str) -> (Point<Pixels>, f32) {
    view.read_with(cx, |view, _| {
        let node = view.doc.node(id).cloned().unwrap_or_else(|| panic!("no card {id}"));
        let zoom = view.camera().zoom;
        let area = view.inner_area(&node, CARD_PADDING * zoom);
        (to_point(area.min), zoom * FONT_SIZE / f32::from(FONT_TEXT))
    })
}

/// Two frames: the debug bounds of the window then hold nothing of a frame before the last change.
fn settle(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext) {
    paint(view, cx);
    paint(view, cx);
}

/// Clicks at `(x, y)` of the text of the card `id`, measured at scale 1.
fn click_text(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, id: &str, x: f32, y: f32) {
    let (origin, scale) = text_origin(view, cx, id);
    click(view, cx, point(origin.x + px(x * scale), origin.y + px(y * scale)));
}

#[gpui::test]
fn a_card_with_markdown_moves_is_edited_and_is_linked_from_its_text(cx: &mut TestAppContext) {
    let (doc, ids) = cards(&["# Head\n\nplain words", "other"]);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    settle(&view, cx);
    let [first, second] = ids.as_slice() else { panic!("two cards") };
    assert!(reader(&view, cx, first).is_some(), "an editor lies over the card");
    let before = rect_of(&view, cx, first);
    drag(&view, cx, at(camera(), Vec2::new(60.0, 40.0)), at(camera(), Vec2::new(60.0, 140.0)));
    assert_eq!(selected(&view, cx), std::slice::from_ref(first));
    assert_eq!(rect_of(&view, cx, first).min.y, before.min.y + 100.0, "the card moves with a drag of its text");

    view.update(cx, |view, cx| view.set_tool(Tool::Connector, cx));
    drag(&view, cx, at(camera(), Vec2::new(60.0, 140.0)), at(camera(), Vec2::new(400.0, 50.0)));
    let board = board_of(&view, cx);
    let Some(edge) = board.edges.first() else { panic!("a link was drawn") };
    assert_eq!((&edge.from_node, &edge.to_node), (first, second));

    view.update(cx, |view, cx| view.set_tool(Tool::Select, cx));
    double_click(&view, cx, at(camera(), Vec2::new(60.0, 140.0)));
    assert_eq!(editing(&view, cx).map(|(id, _)| id).as_ref(), Some(first));
}

#[gpui::test]
fn a_card_over_a_card_with_markdown_leaves_the_board_in_its_place(cx: &mut TestAppContext) {
    let (mut doc, ids) = cards(&["# Head\n\nplain words"]);
    let over = doc.add_text_node(Rect::from_origin_size(Vec2::new(100.0, 20.0), Vec2::new(200.0, 60.0)), "over");
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    settle(&view, cx);
    assert!(reader(&view, cx, &ids[0]).is_some());
    let bounds = view.read_with(cx, |view, _| *view.bounds.borrow());
    assert_eq!(bounds.origin, point(px(0.), px(0.)), "every run of the board lies over the whole view");
    click(&view, cx, at(camera(), Vec2::new(250.0, 50.0)));
    assert_eq!(selected(&view, cx), vec![over]);
}

#[gpui::test]
fn the_page_of_a_web_card_goes_when_its_address_changes_also_by_undo(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    let area = Rect::from_origin_size(Vec2::ZERO, Vec2::new(300.0, 150.0));
    doc.nodes.push(link("web", area, "https://example.org/one"));
    let web = "web".to_owned();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    settle(&view, cx);
    let asked = Rc::new(RefCell::new(0));
    let count = asked.clone();
    cx.update(|_, app| {
        app.subscribe(&view, move |_, event: &WhiteboardEvent, _| {
            if matches!(event, WhiteboardEvent::CardsShown) {
                *count.borrow_mut() += 1;
            }
        })
        .detach();
    });
    // Any view stands for the page here.
    let page: gpui::AnyView = cx.new(|cx| Editor::new("page".to_owned(), cx)).into();
    let show = |cx: &mut VisualTestContext| {
        view.update(cx, |view, cx| view.set_card_views([(web.clone(), page.clone())].into(), cx));
        settle(&view, cx);
    };
    let shows = |cx: &mut VisualTestContext| view.read_with(cx, |view, _| view.card_views().contains_key(&web));
    show(cx);
    assert!(shows(cx));
    assert_eq!(*asked.borrow(), 0);

    view.update(cx, |view, cx| view.set_card_url(&web, "https://example.org/two", cx));
    settle(&view, cx);
    assert!(!shows(cx), "the page of the address before is gone");
    assert_eq!(*asked.borrow(), 1, "and the host is asked for the new one");
    show(cx);
    view.update(cx, |view, cx| view.undo_now(cx));
    settle(&view, cx);
    assert!(!shows(cx), "an undo gives the card its old address, not the page of the new one");
    assert_eq!(*asked.borrow(), 2);
}

#[gpui::test]
fn a_shape_card_that_centres_its_text_keeps_the_text_on_the_board(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    let diamond =
        doc.add_text_node(Rect::from_origin_size(Vec2::ZERO, Vec2::new(200.0, 100.0)), "# Start\n- [ ] one\n\nleft");
    doc.set_shape(&diamond, olivin_canvas::Shape::Diamond);
    let plain =
        doc.add_text_node(Rect::from_origin_size(Vec2::new(300.0, 0.0), Vec2::new(200.0, 100.0)), "# Back\n- [ ] two");
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    paint(&view, cx);
    assert_eq!(readers(&view, cx), std::slice::from_ref(&plain), "only the plain card has an editor");
    assert!(reader(&view, cx, &diamond).is_none(), "a shape centres its text, it never puts it in a corner");
}

#[gpui::test]
fn a_web_picture_asked_for_in_a_card_editor_is_asked_for_by_the_board(cx: &mut TestAppContext) {
    let (doc, ids) = cards(&["# Head\n\n![a](https://pictures.example.org/a.png)"]);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    paint(&view, cx);
    let events = events(&view, cx);
    let editor = reader(&view, cx, &ids[0]).expect("the card has an editor");
    let address = "https://pictures.example.org/a.png";
    editor.update(cx, |_, cx| cx.emit(EditorEvent::LoadWebPicture { address: address.to_owned(), always_host: true }));
    assert_eq!(events.borrow().last().cloned(), Some(format!("picture {address} true")));
}

#[gpui::test]
fn the_first_fit_shows_markdown_cards_without_a_click_or_pan(cx: &mut TestAppContext) {
    let (doc, ids) = cards(&["# A heading", "- [ ] task"]);
    let (view, cx) = open(doc, cx);
    // No calls to paint or place here. The board must ask for the frame after it fits.
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(32));
    cx.run_until_parked();
    for id in ids {
        let card = reader(&view, cx, &id).expect("a visible card after the initial fit");
        card.read_with(cx, |editor, _| {
            assert_eq!(editor.mode(), Mode::Reading);
            assert!(editor.content_height().is_some());
        });
    }
}

#[gpui::test]
fn a_card_with_markdown_has_an_editor_in_reading_view_while_it_is_in_view_and_readable(cx: &mut TestAppContext) {
    let (doc, ids) = cards(&["# Head\n- [ ] task", "plain words"]);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    paint(&view, cx);
    let [marked, plain] = ids.as_slice() else { panic!("two cards") };
    assert_eq!(readers(&view, cx), std::slice::from_ref(marked), "plain words are drawn by the board");
    let editor = reader(&view, cx, marked).unwrap();
    editor.read_with(cx, |editor, _| {
        assert_eq!(editor.mode(), Mode::Reading);
        assert_eq!(editor.text(), "# Head\n- [ ] task");
        assert!((editor.scale() - FONT_SIZE / f32::from(FONT_TEXT)).abs() < 1e-4, "at the zoom of the board");
    });
    assert!(text_size(&view, cx, "plain words").is_some(), "the plain card is shaped as today");
    // A zoom at which text cannot be read draws the plain blocks, and keeps no editor.
    place(&view, cx, Camera { zoom: READABLE_ZOOM / 2.0, ..camera() });
    paint(&view, cx);
    assert!(readers(&view, cx).is_empty());
    // Back in view: a new editor; the card out of view: dropped.
    place(&view, cx, Camera { zoom: 2.0, ..camera() });
    paint(&view, cx);
    assert_eq!(readers(&view, cx), std::slice::from_ref(marked));
    let scale = reader(&view, cx, marked).unwrap().read_with(cx, |editor, _| editor.scale());
    assert!((scale - 2.0 * FONT_SIZE / f32::from(FONT_TEXT)).abs() < 1e-4, "scaled as a picture");
    place(&view, cx, Camera { center: Vec2::new(5000.0, 5000.0), zoom: 1.0 });
    paint(&view, cx);
    assert!(readers(&view, cx).is_empty());
    let _ = plain;
}

#[gpui::test]
fn the_wheel_scrolls_the_text_of_the_selected_card_and_moves_the_board_over_another(cx: &mut TestAppContext) {
    let (doc, ids) = cards(&[LONG, LONG]);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    paint(&view, cx);
    let [first, second] = ids.as_slice() else { panic!("two cards") };
    click(&view, cx, at(camera(), Vec2::new(100.0, 90.0)));
    assert_eq!(selected(&view, cx), std::slice::from_ref(first));
    paint(&view, cx);
    assert!(cx.debug_bounds("card-scroll-bar").is_some(), "a scroll bar shows when there is more");
    let before = camera_of(&view, cx);
    scroll(&view, cx, at(camera(), Vec2::new(100.0, 50.0)), -40.0, Modifiers::none());
    paint(&view, cx);
    assert!(same_camera(camera_of(&view, cx), before), "the board stays under the selected card");
    let top = reader(&view, cx, first).unwrap().read_with(cx, |editor, _| editor.scroll_top());
    assert!(top > 0.0, "the text of the selected card scrolled: {top}");
    // Over the card that is not selected the board moves, and its text stays.
    let over = at(camera(), Vec2::new(400.0, 50.0));
    scroll(&view, cx, over, -40.0, Modifiers::none());
    assert!(!same_camera(camera_of(&view, cx), before), "the board moved");
    let other = reader(&view, cx, second).unwrap().read_with(cx, |editor, _| editor.scroll_top());
    assert_eq!(other, 0.0, "the other card did not scroll");
}

#[gpui::test]
fn a_click_on_a_link_in_a_card_opens_it_and_a_click_on_a_task_box_sets_the_task(cx: &mut TestAppContext) {
    let (doc, ids) = cards(&["[[Target]] after", "- [ ] task"]);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    paint(&view, cx);
    let events = events(&view, cx);
    let [link, task] = ids.as_slice() else { panic!("two cards") };
    click_text(&view, cx, link, 10.0, 8.0);
    assert!(events.borrow().iter().any(|event| *event == format!("link {link} Target")), "{:?}", events.borrow());
    assert_eq!(selected(&view, cx), std::slice::from_ref(link), "the press selects the card too");

    click_text(&view, cx, task, 12.0, 8.0);
    paint(&view, cx);
    assert_eq!(board_of(&view, cx).node(task).and_then(|node| node.text.clone()).as_deref(), Some("- [x] task"));
    assert!(steps(&view, cx).0, "one undo step");
    view.update(cx, |view, cx| view.undo_now(cx));
    paint(&view, cx);
    assert_eq!(board_of(&view, cx).node(task).and_then(|node| node.text.clone()).as_deref(), Some("- [ ] task"));
    assert_eq!(reader(&view, cx, task).unwrap().read_with(cx, |editor, _| editor.text().to_owned()), "- [ ] task");
}

#[gpui::test]
fn a_task_box_in_a_note_card_and_an_edit_in_place_reach_the_note(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(file_card("note", Rect::from_origin_size(Vec2::ZERO, Vec2::new(300.0, 150.0)), "Note.md"));
    let (view, cx) = open(doc, cx);
    set_texts(&view, cx, &[("Note.md", "- [ ] task\n\ntext")]);
    place(&view, cx, camera());
    paint(&view, cx);
    let events = events(&view, cx);
    click_text(&view, cx, "note", 12.0, 8.0);
    assert!(events.borrow().iter().any(|event| event == "note Note.md - [x] task\n\ntext"), "{:?}", events.borrow());

    double_click(&view, cx, at(camera(), Vec2::new(150.0, 140.0)));
    assert_eq!(editing(&view, cx), Some(("note".to_owned(), "- [x] task\n\ntext".to_owned())));
    cx.simulate_input(" more");
    keys(&view, cx, "escape");
    assert!(editing(&view, cx).is_none());
    assert!(
        events.borrow().iter().any(|event| event == "note Note.md - [x] task\n\ntext more"),
        "{:?}",
        events.borrow()
    );
    assert!(!steps(&view, cx).0, "the note is saved, the board is not changed");
}

#[gpui::test]
fn enter_on_a_selected_note_card_opens_its_note(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(file_card("note", Rect::from_origin_size(Vec2::ZERO, Vec2::new(300.0, 150.0)), "Note.md"));
    let (view, cx) = open(doc, cx);
    set_texts(&view, cx, &[("Note.md", "text")]);
    place(&view, cx, camera());
    paint(&view, cx);

    click(&view, cx, at(camera(), Vec2::new(150.0, 140.0)));
    assert_eq!(selected(&view, cx), vec!["note".to_owned()]);
    assert!(editing(&view, cx).is_none(), "a click only selects");
    // The panel says "Edit the selected card": a note card writes its note like a text card writes its text.
    keys(&view, cx, "enter");
    assert_eq!(editing(&view, cx), Some(("note".to_owned(), "text".to_owned())));
}

#[gpui::test]
fn a_board_reloaded_while_a_note_is_typed_keeps_the_typed_text(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(file_card("note", Rect::from_origin_size(Vec2::ZERO, Vec2::new(300.0, 150.0)), "Note.md"));
    let (view, cx) = open(doc, cx);
    set_texts(&view, cx, &[("Note.md", "text")]);
    place(&view, cx, camera());
    paint(&view, cx);
    let events = events(&view, cx);

    double_click(&view, cx, at(camera(), Vec2::new(150.0, 140.0)));
    cx.simulate_input(" more");
    // The `.canvas` file changed on disk under the edit.
    view.update(cx, |view, cx| view.set_doc(CanvasDoc::default(), cx));
    assert!(
        events.borrow().iter().any(|event| event == "note Note.md text more"),
        "the typed text reaches the note before the document goes: {:?}",
        events.borrow()
    );
}

#[gpui::test]
fn the_open_note_card_gives_its_unsaved_text_once_and_escape_gives_only_what_came_after(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(file_card("note", Rect::from_origin_size(Vec2::ZERO, Vec2::new(300.0, 150.0)), "Note.md"));
    let (view, cx) = open(doc, cx);
    set_texts(&view, cx, &[("Note.md", "text")]);
    place(&view, cx, camera());
    paint(&view, cx);
    let events = events(&view, cx);
    assert_eq!(view.update(cx, |view, cx| view.unsaved_note_edit(cx)), None, "no edit is open");
    double_click(&view, cx, at(camera(), Vec2::new(150.0, 140.0)));
    assert_eq!(view.update(cx, |view, cx| view.unsaved_note_edit(cx)), None, "nothing typed yet");
    cx.simulate_input(" one");
    let taken = view.update(cx, |view, cx| view.unsaved_note_edit(cx));
    assert_eq!(taken, Some(("Note.md".to_owned(), None, "text".to_owned(), "text one".to_owned())));
    assert!(editing(&view, cx).is_some(), "the edit stays open");
    assert_eq!(view.update(cx, |view, cx| view.unsaved_note_edit(cx)), None, "the text was taken");
    cx.simulate_input(" two");
    keys(&view, cx, "escape");
    assert!(events.borrow().iter().any(|event| event == "note Note.md text one two"), "{:?}", events.borrow());
}

#[gpui::test]
fn a_long_plain_text_scrolls_in_its_card_as_markdown_does(cx: &mut TestAppContext) {
    let long = "plain words without any marks, ".repeat(40);
    let (doc, ids) = cards(&[long.as_str(), "plain words"]);
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    paint(&view, cx);
    let [first, _] = ids.as_slice() else { panic!("two cards") };
    assert_eq!(readers(&view, cx), std::slice::from_ref(first), "only the text that does not fit has an editor");
    click(&view, cx, at(camera(), Vec2::new(100.0, 90.0)));
    paint(&view, cx);
    assert!(cx.debug_bounds("card-scroll-bar").is_some(), "a scroll bar shows when there is more");
    scroll(&view, cx, at(camera(), Vec2::new(100.0, 50.0)), -40.0, Modifiers::none());
    paint(&view, cx);
    let top = reader(&view, cx, first).unwrap().read_with(cx, |editor, _| editor.scroll_top());
    assert!(top > 0.0, "the plain text scrolled: {top}");
}

#[gpui::test]
fn a_note_card_gives_its_text_when_the_board_turns_read_only_and_opens_again_over_a_new_card(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(file_card("note", Rect::from_origin_size(Vec2::ZERO, Vec2::new(300.0, 150.0)), "Note.md"));
    let (view, cx) = open(doc, cx);
    set_texts(&view, cx, &[("Note.md", "text")]);
    place(&view, cx, camera());
    paint(&view, cx);
    let events = events(&view, cx);
    double_click(&view, cx, at(camera(), Vec2::new(150.0, 140.0)));
    cx.simulate_input(" one");
    let before = view.read_with(cx, |view, _| view.settings());
    let locked = crate::BoardSettings { read_only: true, ..before };
    view.update(cx, |view, cx| view.set_settings(locked, cx));
    assert!(events.borrow().iter().any(|event| event == "note Note.md text one"), "{:?}", events.borrow());
    // The host could not save it, and a new card was opened meanwhile.
    view.update(cx, |view, cx| view.set_settings(before, cx));
    cx.update(|window, app| {
        view.update(app, |view, cx| {
            view.add_card_at(Vec2::new(900.0, 900.0), window, cx);
            view.resume_note_edit("Note.md", None, "text", "text one", window, cx);
        });
    });
    let kept = view.update(cx, |view, cx| view.unsaved_note_edit(cx));
    assert_eq!(kept, Some(("Note.md".to_owned(), None, "text".to_owned(), "text one".to_owned())));
}

#[gpui::test]
fn alt_drag_on_the_board_draws_a_lasso_and_selects_what_lies_inside(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    // A bent line around the first card only, from the empty board.
    let path = [
        Vec2::new(-20.0, -20.0),
        Vec2::new(150.0, -30.0),
        Vec2::new(130.0, 60.0),
        Vec2::new(150.0, 130.0),
        Vec2::new(-20.0, 130.0),
    ];
    let alt = Modifiers { alt: true, ..Modifiers::none() };
    cx.simulate_mouse_down(at(camera(), path[0]), MouseButton::Left, alt);
    for point in &path[1..] {
        cx.simulate_mouse_move(at(camera(), *point), Some(MouseButton::Left), alt);
        paint(&view, cx);
    }
    let line = view.read_with(cx, |view, _| view.drag.as_ref().and_then(|drag| drag.lasso_line().map(<[Vec2]>::len)));
    assert_eq!(line, Some(path.len()), "the lasso follows the pointer");
    cx.simulate_mouse_up(at(camera(), path[4]), MouseButton::Left, alt);
    paint(&view, cx);
    assert_eq!(selected(&view, cx), std::slice::from_ref(&one));
    assert!(board_of(&view, cx).nodes.len() == 2, "no copy was made");
    let _ = two;
}

#[gpui::test]
fn a_link_dragged_to_another_port_of_its_card_is_a_loop(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    drag(&view, cx, at(camera(), Vec2::new(100.0, 50.0)), at(camera(), Vec2::new(50.0, 0.0)));
    let board = board_of(&view, cx);
    let Some(edge) = board.edges.first() else { panic!("a loop was made") };
    assert_eq!((edge.from_node.as_str(), edge.to_node.as_str()), (one.as_str(), one.as_str()));
    assert_eq!((edge.from_side, edge.to_side), (Some(Side::Right), Some(Side::Top)));
    assert!(links::line_of(&board, edge).is_some(), "it is drawn");
    paint(&view, cx);
}

#[gpui::test]
fn a_link_dragged_out_of_its_card_and_back_to_the_same_port_is_a_loop(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    // Out of the right port, away from the card, and back into the same port.
    let port = at(camera(), Vec2::new(100.0, 50.0));
    let away = at(camera(), Vec2::new(400.0, 300.0));
    let none = Modifiers::none();
    cx.simulate_mouse_down(port, MouseButton::Left, none);
    paint(&view, cx);
    cx.simulate_mouse_move(away, Some(MouseButton::Left), none);
    paint(&view, cx);
    cx.simulate_mouse_move(port, Some(MouseButton::Left), none);
    paint(&view, cx);
    cx.simulate_mouse_up(port, MouseButton::Left, none);
    paint(&view, cx);
    let board = board_of(&view, cx);
    let Some(edge) = board.edges.first() else { panic!("a loop was made") };
    assert_eq!((edge.from_node.as_str(), edge.to_node.as_str()), (one.as_str(), one.as_str()));
    assert_eq!((edge.from_side, edge.to_side), (Some(Side::Right), Some(Side::Right)), "at the side it began at");
    assert!(links::line_of(&board, edge).is_some(), "it is drawn");
}

#[gpui::test]
fn the_buttons_of_web_cards_ask_the_host(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    let picture = "https://pictures.example.org/a.png";
    let page = "https://example.org/page";
    doc.nodes.push(link("picture", Rect::from_origin_size(Vec2::ZERO, Vec2::new(300.0, 200.0)), picture));
    doc.nodes.push(link("page", Rect::from_origin_size(Vec2::new(350.0, 0.0), Vec2::new(300.0, 200.0)), page));
    let (view, cx) = open(doc, cx);
    place(&view, cx, Camera { center: Vec2::new(325.0, 100.0), zoom: 1.0 });
    paint(&view, cx);
    let events = events(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.web_pictures()), [picture]);
    let load = cx.debug_bounds("web-picture-load").expect("Load this picture");
    for (button, want) in [("web-picture-load", "false"), ("web-picture-always", "true")] {
        let bounds = cx.debug_bounds(button).unwrap_or_else(|| panic!("{button}"));
        click(&view, cx, bounds.center());
        assert_eq!(events.borrow().last().cloned(), Some(format!("picture {picture} {want}")));
    }
    // Loading, then the picture: the buttons are gone, a click where one was asks nothing. gpui keeps the debug
    // bounds of an element that was drawn once, so the click is the check.
    let asked =
        |events: &Rc<RefCell<Vec<String>>>| events.borrow().iter().filter(|event| event.starts_with("picture")).count();
    view.update(cx, |view, cx| view.set_web_pictures_on(true, cx));
    settle(&view, cx);
    click(&view, cx, load.center());
    assert_eq!(asked(&events), 2, "loading: no button");
    view.update(cx, |view, cx| view.set_web_pictures(vec![(picture.into(), WebPicture::Failed("No".into()))], cx));
    settle(&view, cx);
    click(&view, cx, load.center());
    assert_eq!(asked(&events), 2, "answered: no button");

    // A page with a web view: its buttons show on the selected card.
    view.update(cx, |view, cx| view.set_web_native(true, cx));
    let center = to_point(
        Camera { center: Vec2::new(325.0, 100.0), zoom: 1.0 }.world_to_view(Vec2::new(500.0, 20.0), viewport()),
    );
    click(&view, cx, center);
    assert_eq!(selected(&view, cx), ["page"]);
    for (button, want) in [("web-page-show", "false"), ("web-page-always", "true")] {
        let bounds = cx.debug_bounds(button).unwrap_or_else(|| panic!("{button}"));
        click(&view, cx, bounds.center());
        assert_eq!(events.borrow().last().cloned(), Some(format!("page page {page} {want}")));
    }
    // Without a web view: the title, the address and "Open in browser".
    view.update(cx, |view, cx| {
        view.set_web_native(false, cx);
        view.set_web_titles([(page.to_owned(), "A page".to_owned())].into(), cx);
    });
    paint(&view, cx);
    let bounds = cx.debug_bounds("web-open-browser").expect("Open in browser");
    click(&view, cx, bounds.center());
    assert_eq!(events.borrow().last().cloned(), Some(format!("open url {page}")));
}

#[gpui::test]
fn the_help_panel_of_the_board_opens_and_closes(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    paint(&view, cx);
    view.update(cx, |view, cx| view.show_shortcuts(cx));
    paint(&view, cx);
    assert!(view.read_with(cx, |view, _| view.shortcuts_shown()));
    assert!(cx.debug_bounds("board-help").is_some());
    let close = cx.debug_bounds("board-help-close").expect("a close button");
    click(&view, cx, close.center());
    assert!(!view.read_with(cx, |view, _| view.shortcuts_shown()));
}

#[gpui::test]
fn a_group_background_and_its_style_are_one_undo_step_each(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    doc.nodes.push(group("g", Rect::from_origin_size(Vec2::ZERO, Vec2::new(400.0, 300.0)), "G"));
    let (view, cx) = open(doc, cx);
    paint(&view, cx);
    let events = events(&view, cx);
    view.update(cx, |view, cx| view.set_group_background("g", Some("Pictures/a.png".into()), cx));
    for style in olivin_canvas::BackgroundStyle::ALL {
        view.update(cx, |view, cx| view.set_group_background_style("g", style, cx));
        paint(&view, cx);
        assert_eq!(board_of(&view, cx).node("g").map(Node::background_style), Some(style));
    }
    view.update(cx, |view, cx| view.set_group_background("g", None, cx));
    assert_eq!(board_of(&view, cx).node("g").and_then(|node| node.background.clone()), None);
    assert_eq!(events.borrow().iter().filter(|event| *event == "changed").count(), 4, "cover was the style already");
    view.update(cx, |view, cx| view.undo_now(cx));
    assert_eq!(
        board_of(&view, cx).node("g").and_then(|node| node.background.clone()).as_deref(),
        Some("Pictures/a.png")
    );
}

#[gpui::test]
fn select_all_and_paste_make_what_the_menu_asks(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    paint(&view, cx);
    view.update(cx, |view, cx| view.select_all_cards(cx));
    assert_eq!(selected(&view, cx), [one, two]);
    view.update(cx, |view, cx| view.paste_at(Vec2::new(500.0, 500.0), "pasted text", cx));
    let board = board_of(&view, cx);
    assert_eq!(board.nodes.last().and_then(|node| node.text.clone()).as_deref(), Some("pasted text"));
    view.update(cx, |view, cx| view.paste_at(Vec2::new(500.0, 500.0), "https://example.org", cx));
    let board = board_of(&view, cx);
    assert_eq!(board.nodes.last().and_then(|node| node.url.clone()).as_deref(), Some("https://example.org"));
}

/// The budget of a frame at 60 frames a second.
const FRAME: Duration = Duration::from_micros(16_667);

#[gpui::test]
fn moving_a_board_of_a_thousand_cards_stays_in_the_frame_budget(cx: &mut TestAppContext) {
    let mut doc = CanvasDoc::default();
    for at in 0..1000 {
        let origin = Vec2::new((at % 40) as f32 * 260.0, (at / 40) as f32 * 160.0);
        let text = if at % 2 == 0 { format!("# Card {at}\n- [ ] task [[Note {at}]]") } else { format!("card {at}") };
        doc.add_text_node(Rect::from_origin_size(origin, Vec2::new(200.0, 100.0)), &text);
    }
    let (view, cx) = open(doc, cx);
    paint(&view, cx);
    let whole = camera_of(&view, cx);
    assert!(whole.zoom < READABLE_ZOOM, "the whole board is drawn as blocks: {}", whole.zoom);
    // The whole board, then a readable part of it, each moved for 60 frames.
    for zoom in [whole.zoom, 1.0] {
        let start = Instant::now();
        for frame in 0..60 {
            look(&view, cx, Camera { center: whole.center + Vec2::new(frame as f32 * 20.0, 0.0), zoom });
        }
        let each = start.elapsed() / 60;
        let kept = readers(&view, cx).len();
        assert!(kept <= 12, "only the cards in view keep an editor: {kept}");
        assert!(each < FRAME, "a frame at zoom {zoom} took {each:?}");
    }
}
