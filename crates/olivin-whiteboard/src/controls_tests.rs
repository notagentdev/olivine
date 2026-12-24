//! Headless tests of the controls: the groups of buttons, the bar at the
//! bottom, the bar over the selection with its panels, and the right button.

use gpui::{Entity, Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px};
use olivin_canvas::{Dash, Edge, End, Way};

use super::*;
use crate::controls::*;
use crate::ui_tests::*;

/// An edge of the document, non-directional and without a colour or a label.
fn edge(id: &str, from: &str, to: &str) -> Edge {
    Edge {
        id: id.to_owned(),
        from_node: from.to_owned(),
        from_side: None,
        from_end: None,
        to_node: to.to_owned(),
        to_side: None,
        // The spec draws an arrow at the end of a link unless told not to.
        to_end: Some(End::None),
        color: None,
        label: None,
        extra: Default::default(),
    }
}

/// The board of [`board`] with one link from its first card to its second.
fn linked() -> (CanvasDoc, String, String) {
    let (mut doc, one, two) = board();
    doc.edges.push(edge("ab", &one, &two));
    (doc, one, two)
}

/// The debug names of the buttons of the bar, in their order.
fn bar_ids(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Vec<&'static str> {
    view.read_with(cx, |view, _| bar_buttons(view).into_iter().map(|button| button.id).collect())
}

/// Selects these cards and links, then draws the frame that shows them.
fn select(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, cards: &[&str], links: &[&str]) {
    let cards: Vec<String> = cards.iter().map(|id| (*id).to_owned()).collect();
    let links: Vec<String> = links.iter().map(|id| (*id).to_owned()).collect();
    view.update(cx, |view, cx| {
        view.selected = cards;
        view.links = links;
        cx.notify();
    });
    paint(view, cx);
}

fn panel_of(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Option<Panel> {
    view.read_with(cx, |view, _| view.panel)
}

fn settings_of(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> BoardSettings {
    view.read_with(cx, |view, _| view.settings)
}

fn card_color(view: &Entity<WhiteboardView>, cx: &TestAppContext, id: &str) -> Option<String> {
    view.read_with(cx, |view, _| view.doc.node(id).and_then(|node| node.color.clone()))
}

fn edge_color(view: &Entity<WhiteboardView>, cx: &TestAppContext, id: &str) -> Option<String> {
    view.read_with(cx, |view, _| view.doc.edges.iter().find(|edge| edge.id == id).and_then(|edge| edge.color.clone()))
}

/// The label of the one open label edit, if any.
fn label_edit(view: &Entity<WhiteboardView>, cx: &TestAppContext) -> Option<String> {
    view.read_with(cx, |view, _| view.label_edit.as_ref().map(|label| label.edge.clone()))
}

/// A press and a release of the right button, as the platform sends them.
fn right_click(view: &Entity<WhiteboardView>, cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(at, MouseButton::Right, Modifiers::none());
    paint(view, cx);
}

#[gpui::test]
fn the_bar_shows_the_buttons_the_selection_asks_for(cx: &mut TestAppContext) {
    let (doc, one, two) = linked();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    view.update(cx, |view, cx| {
        view.doc.nodes.push(file_card("f", Rect::from_origin_size(Vec2::ZERO, Vec2::new(10.0, 10.0)), "a.md"));
        cx.notify();
    });

    // A text card: everything, with its own edit.
    select(&view, cx, &[&one], &[]);
    assert_eq!(
        bar_ids(&view, cx),
        ["selection-remove", "selection-color", "selection-zoom", "selection-edit", "selection-shape"]
    );

    // A file card is written by the host, so it cannot be edited here.
    select(&view, cx, &["f"], &[]);
    assert_eq!(bar_ids(&view, cx), ["selection-remove", "selection-color", "selection-zoom"]);

    // Two cards align.
    select(&view, cx, &[&one, &two], &[]);
    assert_eq!(
        bar_ids(&view, cx),
        [
            "selection-remove",
            "selection-color",
            "selection-zoom",
            "selection-shape",
            "selection-connect",
            "selection-align"
        ]
    );

    // A card and a link together: no align, no line direction, no edit.
    select(&view, cx, &[&one], &["ab"]);
    assert_eq!(bar_ids(&view, cx), ["selection-remove", "selection-color", "selection-zoom"]);

    // One link alone: its direction, its label.
    select(&view, cx, &[], &["ab"]);
    assert_eq!(
        bar_ids(&view, cx),
        [
            "selection-remove",
            "selection-color",
            "selection-zoom",
            "selection-direction",
            "selection-line",
            "selection-edit-label"
        ]
    );

    // A label can be removed once one is there.
    select(&view, cx, &[], &["ab"]);
    view.update(cx, |view, cx| {
        if let Some(link) = view.doc.edges.first_mut() {
            link.label = Some("a label".to_owned());
        }
        cx.notify();
    });
    paint(&view, cx);
    assert_eq!(
        bar_ids(&view, cx),
        [
            "selection-remove",
            "selection-color",
            "selection-zoom",
            "selection-direction",
            "selection-line",
            "selection-edit-label",
            "selection-remove-label",
        ]
    );

    // Two links of different directions have no direction in common, so only
    // the button that offers one shows; two labels cannot be edited at once.
    view.update(cx, |view, cx| {
        let mut back = edge("ba", &two, &one);
        back.to_end = Some(End::Arrow);
        view.doc.edges.push(back);
        cx.notify();
    });
    select(&view, cx, &[], &["ab", "ba"]);
    assert_eq!(
        bar_ids(&view, cx),
        [
            "selection-remove",
            "selection-color",
            "selection-zoom",
            "selection-direction",
            "selection-line",
            "selection-remove-label"
        ],
        "the label of the first link can still be removed"
    );

    // Nothing selected: no bar at all.
    select(&view, cx, &[], &[]);
    assert!(view.read_with(cx, |view, _| !bar_shown(view)), "with nothing selected there is no bar");
}

#[gpui::test]
fn a_read_only_board_shows_only_the_zoom_button(cx: &mut TestAppContext) {
    let (doc, one, two) = linked();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let read_only = BoardSettings { read_only: true, ..BoardSettings::default() };
    view.update(cx, |view, cx| view.set_settings(read_only, cx));
    select(&view, cx, &[&one, &two], &["ab"]);

    assert_eq!(bar_ids(&view, cx), ["selection-zoom"], "a read-only board offers to look, nothing else");
    assert!(view.read_with(cx, |view, _| bar_shown(view)), "the bar still stands over the selection");
}

#[gpui::test]
fn the_bar_stands_above_the_selection_or_below_it_when_there_is_no_room(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &[&one], &[]);

    // Card "one" is at world (0,0)-(100,100), so at view (250,250)-(350,350)
    // with the camera of `camera()`: five buttons of 28 with 2 between them,
    // the padding of a group and its border are 5*28 + 4*2 + 2*5 = 158 wide
    // and 28 + 2*5 = 38 high, centred on 300 and 8 above the card.
    let bar = control_bounds(cx, "selection-bar");
    assert_eq!(bar.origin, point(px(221.0), px(204.0)), "centred on the selection, 8 above it");
    assert_eq!(bar.size, size(px(158.0), px(38.0)));

    // With the card against the top of the view there is no room above it, so
    // the bar goes below.
    place(&view, cx, Camera { center: Vec2::new(50.0, 290.0), zoom: 1.0 });
    let bar = control_bounds(cx, "selection-bar");
    assert_eq!(bar.origin, point(px(321.0), px(118.0)), "8 below the selection when above is outside the view");
}

#[gpui::test]
fn the_bar_is_hidden_while_dragging_and_while_editing(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &[&one], &[]);
    assert!(view.read_with(cx, |view, _| bar_shown(view)));

    // A drag that has not been released yet.
    cx.simulate_mouse_down(at(camera(), Vec2::new(50.0, 50.0)), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at(camera(), Vec2::new(60.0, 60.0)), Some(MouseButton::Left), Modifiers::none());
    paint(&view, cx);
    assert!(!view.read_with(cx, |view, _| bar_shown(view)), "a drag hides the bar");
    cx.simulate_mouse_up(at(camera(), Vec2::new(60.0, 60.0)), MouseButton::Left, Modifiers::none());
    paint(&view, cx);

    // A card being written.
    select(&view, cx, &[&one], &[]);
    double_click(&view, cx, at(camera(), Vec2::new(60.0, 60.0)));
    assert!(editing(&view, cx).is_some(), "the second click opened the text of the card");
    assert!(!view.read_with(cx, |view, _| bar_shown(view)), "an edit hides the bar");
}

#[gpui::test]
fn removing_from_the_bar_is_one_undo_step(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &[&one, &two], &[]);
    assert_eq!(steps(&view, cx), (false, false), "nothing has changed yet");

    press_control(&view, cx, "selection-remove");
    assert!(selected(&view, cx).is_empty(), "nothing is selected once it is gone");
    assert!(board_of(&view, cx).node(&one).is_none(), "the card was removed");
    assert_eq!(steps(&view, cx), (true, false), "removing both cards is one step");

    press_control(&view, cx, "board-undo");
    assert!(board_of(&view, cx).node(&one).is_some(), "one undo brings the cards back");
    assert_eq!(steps(&view, cx), (false, true));
}

#[gpui::test]
fn zooming_to_the_selection_fits_one_link_with_its_two_cards(cx: &mut TestAppContext) {
    let (doc, _, _) = linked();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &[], &["ab"]);

    press_control(&view, cx, "selection-zoom");
    let both = Rect::from_origin_size(Vec2::ZERO, Vec2::new(300.0, 100.0));
    assert!(
        same_camera(camera_of(&view, cx), fit_of(both)),
        "the two cards of the link are fitted: {:?}",
        camera_of(&view, cx)
    );
}

#[gpui::test]
fn the_edit_button_writes_the_text_of_the_one_card(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &[&one], &[]);

    press_control(&view, cx, "selection-edit");
    assert_eq!(editing(&view, cx), Some((one, "one".to_owned())), "the text of the card is in an editor");

    // A file card has no text of its own to write here.
    view.update(cx, |view, cx| {
        view.doc.nodes.push(file_card(
            "f",
            Rect::from_origin_size(Vec2::new(400.0, 0.0), Vec2::new(100.0, 100.0)),
            "a.md",
        ));
        view.edit = None;
        cx.notify();
    });
    keys(&view, cx, "escape");
    select(&view, cx, &[], &[]);
    cx.update(|w, cx| view.update(cx, |v, cx| v.edit_card(w, cx)));
    assert_eq!(editing(&view, cx), None);
    select(&view, cx, &["f"], &[]);
    cx.update(|w, cx| view.update(cx, |v, cx| v.edit_card(w, cx)));
    assert_eq!(editing(&view, cx), None);
    press_control(&view, cx, "selection-edit");
    assert_eq!(editing(&view, cx), None, "a file card is written by the host");
}

#[gpui::test]
fn removing_a_label_can_be_undone_without_removing_the_link(cx: &mut TestAppContext) {
    let (mut doc, _, _) = linked();
    doc.edges[0].label = Some("related".into());
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &[], &["ab"]);
    press_control(&view, cx, "selection-remove-label");
    assert_eq!(board_of(&view, cx).edges[0].label, None);
    press_control(&view, cx, "board-undo");
    assert_eq!(board_of(&view, cx).edges[0].label.as_deref(), Some("related"));
}

#[gpui::test]
fn the_edit_label_button_opens_the_label_of_the_one_link(cx: &mut TestAppContext) {
    let (doc, _, _) = linked();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &[], &["ab"]);

    press_control(&view, cx, "selection-edit-label");
    assert_eq!(label_edit(&view, cx), Some("ab".to_owned()), "the field of the label of the link is open");
    cx.simulate_input("related");
    view.update(cx, |v, cx| v.set_settings(BoardSettings { read_only: true, ..v.settings() }, cx));
    assert_eq!(label_edit(&view, cx), None);
    assert_eq!(board_of(&view, cx).edges[0].label.as_deref(), Some("related"));
}

#[gpui::test]
fn the_color_panel_has_seven_fields_and_sets_the_color_of_cards_and_links(cx: &mut TestAppContext) {
    let (doc, one, _) = linked();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &[&one], &["ab"]);

    press_control(&view, cx, "selection-color");
    assert_eq!(panel_of(&view, cx), Some(Panel::Color), "the color panel is open");
    for id in COLOR_IDS {
        assert_eq!(control_bounds(cx, id).size, size(px(COLOR_FIELD), px(COLOR_FIELD)), "the field {id} is 24 square");
    }

    let fields = control_bounds(cx, "selection-color-panel");
    assert_eq!(
        fields.size.width,
        px(7.0 * COLOR_FIELD + 6.0 * BAR_GAP + 2.0 * (PANEL_PADDING + GROUP_BORDER)),
        "seven fields in a row"
    );

    press_control(&view, cx, "selection-color-3");
    assert_eq!(card_color(&view, cx, &one).as_deref(), Some("3"), "the card takes the third preset");
    assert_eq!(edge_color(&view, cx, "ab").as_deref(), Some("3"), "and so does the link");
    assert_eq!(panel_of(&view, cx), None, "the panel closes on a choice");

    // The field of the colour they share carries the ring, and the field of no
    // colour takes it away.
    select(&view, cx, &[&one], &["ab"]);
    press_control(&view, cx, "selection-color");
    assert_eq!(
        view.read_with(cx, |view, _| common_color(&view.doc, &view.selected, &view.links)),
        Some(Some("3".to_owned())),
        "both have the third preset, so its field is ringed"
    );
    press_control(&view, cx, "selection-color-none");
    assert_eq!(card_color(&view, cx, &one), None, "no colour takes the colour away from the card");
    assert_eq!(edge_color(&view, cx, "ab"), None, "and from the link");
    assert_eq!(panel_of(&view, cx), None);
}

#[gpui::test]
fn the_align_panel_lists_every_arrange_and_moves_the_cards(cx: &mut TestAppContext) {
    let (doc, one, two) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &[&one, &two], &[]);

    press_control(&view, cx, "selection-align");
    assert_eq!(panel_of(&view, cx), Some(Panel::Arrange));
    let rows = arrange_rows();
    let names: Vec<&str> = rows.iter().map(|(_, name, _)| *name).collect();
    assert_eq!(
        names,
        [
            "Align left",
            "Align center",
            "Align right",
            "Align top",
            "Align middle",
            "Align bottom",
            "Arrange in a row",
            "Arrange in a column",
            "Arrange in a grid",
            "Distribute horizontal spacing",
            "Distribute vertical spacing",
            "Justify horizontally",
            "Justify vertically",
        ]
    );
    for (id, _, _) in rows {
        assert_eq!(control_bounds(cx, id).size.height, px(ROW), "the row {id} is one row high");
    }

    press_control(&view, cx, "arrange-align-left");
    assert_eq!(rect_of(&view, cx, &two).min.x, 0.0, "the second card moved to the left edge of the selection");
    assert_eq!(rect_of(&view, cx, &one).min.x, 0.0, "the first card stayed");
    assert_eq!(panel_of(&view, cx), None, "the panel closes on a choice");
}

#[gpui::test]
fn the_direction_panel_checks_the_shared_direction_and_writes_both_ends(cx: &mut TestAppContext) {
    let (doc, _, _) = linked();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &[], &["ab"]);

    press_control(&view, cx, "selection-direction");
    assert_eq!(panel_of(&view, cx), Some(Panel::Direction));
    for (id, _, _) in direction_rows() {
        assert!(control_bounds(cx, id).size.height == px(ROW), "the row {id} is drawn");
    }
    // The checked row is the one the selection has: the row draws its check
    // from this very value.
    assert_eq!(view.read_with(cx, |view, _| view.link_direction()), Some(LinkDirection::None));

    press_control(&view, cx, "direction-both");
    let ends = view.read_with(cx, |view, _| view.doc.edges.first().map(|edge| (edge.start_end(), edge.finish_end())));
    assert_eq!(ends, Some((End::Arrow, End::Arrow)), "both ends of the link carry an arrow");
    assert_eq!(panel_of(&view, cx), None, "the panel closes on a choice");
}

#[gpui::test]
fn the_reset_zoom_button_keeps_the_middle_of_the_view(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    let away = Camera { center: Vec2::new(900.0, 900.0), zoom: 2.5 };
    place(&view, cx, away);
    let middle = away.view_to_world(viewport() / 2.0, viewport());

    press_control(&view, cx, "board-reset-zoom");
    let camera = camera_of(&view, cx);
    assert_eq!(camera.zoom, 1.0, "the zoom is 1 again");
    assert!(close(camera.center, middle), "the middle of the view stayed where it was: {:?}", camera.center);
}

#[gpui::test]
fn the_settings_panel_stands_left_of_its_button_and_flips_the_settings(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    // A press on the board, which is how the keys reach it.
    click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));

    press_control(&view, cx, "board-settings");
    assert_eq!(panel_of(&view, cx), Some(Panel::Settings), "the panel is open");
    let button = control_bounds(cx, "board-settings");
    let panel = control_bounds(cx, "board-settings-panel");
    assert_eq!(
        button.origin.x - (panel.origin.x + panel.size.width),
        px(PANEL_AWAY),
        "the panel stands 8 left of its button"
    );
    assert_eq!(panel.origin.y, button.origin.y, "and their tops are in line");

    // Each row flips its setting and leaves the panel open; the check mark of
    // a row is drawn from the very value the rows report.
    press_control(&view, cx, "board-settings-snap-grid");
    assert!(!settings_of(&view, cx).snap_to_grid, "the first row turns the snapping to the grid off");
    assert_eq!(panel_of(&view, cx), Some(Panel::Settings), "the panel stays open");
    assert_eq!(
        view.read_with(cx, |view, _| setting_rows(view)),
        [("Snap to grid", false), ("Snap to objects", true), ("Read-only", false)]
    );

    press_control(&view, cx, "board-settings-snap-objects");
    press_control(&view, cx, "board-settings-read-only");
    assert_eq!(
        view.read_with(cx, |view, _| setting_rows(view)),
        [("Snap to grid", false), ("Snap to objects", false), ("Read-only", true)]
    );

    // The escape key closes the panel, and so does a press on the board.
    keys(&view, cx, "escape");
    assert_eq!(panel_of(&view, cx), None, "escape closed the panel");
    press_control(&view, cx, "board-settings");
    assert_eq!(panel_of(&view, cx), Some(Panel::Settings));
    click(&view, cx, at(camera(), Vec2::new(500.0, 300.0)));
    assert_eq!(panel_of(&view, cx), None, "a press on the board closed the panel");
}

#[gpui::test]
fn the_bottom_bar_asks_for_a_note_or_a_media_file_in_the_middle_of_the_view(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let events = events(&view, cx);

    press_control(&view, cx, "board-add-note");
    assert_eq!(events.borrow().as_slice(), ["pick Note 150 50"], "the middle of the view is world (150,50)");

    press_control(&view, cx, "board-add-media");
    assert_eq!(
        events.borrow().as_slice(),
        ["pick Note 150 50", "pick Media 150 50"],
        "a media file is asked for at the same place"
    );
}

#[gpui::test]
fn a_read_only_board_has_no_bottom_bar(cx: &mut TestAppContext) {
    let (doc, _, _) = board();
    let (view, cx) = open(doc, cx);
    let read_only = BoardSettings { read_only: true, ..BoardSettings::default() };
    view.update(cx, |view, cx| view.set_settings(read_only, cx));
    // The first frame of this window is already read-only, so nothing of the
    // bar is ever laid out.
    place(&view, cx, camera());

    // The bar is not laid out at all, so nothing of it is drawn. (A debug
    // name keeps the bounds of every frame it was ever drawn in, so its
    // absence is asked of the element itself.)
    let drawn = view.update(cx, |view, cx| {
        let palette = theme(cx).clone();
        view.add_button(&palette, cx).is_none()
    });
    assert!(drawn, "a read-only board has no bar to add a card, a note or a media file");
    control_bounds(cx, "board-settings");
}

#[gpui::test]
fn the_right_button_picks_what_its_menu_is_for(cx: &mut TestAppContext) {
    let (doc, one, _) = linked();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());

    // A card that is not selected is selected alone, and offers the menu of
    // the cards.
    let events = events(&view, cx);
    right_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert_eq!(
        selected(&view, cx).as_slice(),
        std::slice::from_ref(&one),
        "the card under the right button is selected"
    );
    assert_eq!(events.borrow().as_slice(), ["menu cards at 300 300"]);

    // A card that is selected keeps the whole selection.
    shift_click(&view, cx, at(camera(), Vec2::new(250.0, 50.0)));
    assert_eq!(selected(&view, cx).len(), 2, "both cards are selected");
    events.borrow_mut().clear();
    right_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert_eq!(selected(&view, cx).len(), 2, "the selection is kept as it was");
    assert_eq!(events.borrow().as_slice(), ["menu cards at 300 300"]);

    // A link between the cards offers its own menu, selected alone.
    events.borrow_mut().clear();
    right_click(&view, cx, at(camera(), Vec2::new(150.0, 50.0)));
    assert!(selected(&view, cx).is_empty(), "the cards are no longer selected");
    assert_eq!(view.read_with(cx, |view, _| view.links.clone()), ["ab".to_owned()]);
    assert_eq!(events.borrow().as_slice(), ["menu link at 400 300"]);

    // The empty board offers its menu at the point pressed, and keeps the
    // selection.
    events.borrow_mut().clear();
    right_click(&view, cx, at(camera(), Vec2::new(500.0, 300.0)));
    assert_eq!(view.read_with(cx, |view, _| view.links.clone()), ["ab".to_owned()], "the link stays selected");
    assert_eq!(events.borrow().as_slice(), ["menu board 500 300 at 750 550"]);

    // The body of a group that is not selected is the board; selected, it is
    // the menu of what it is selected with.
    view.update(cx, |view, cx| {
        view.doc.nodes.push(group("g", Rect::from_origin_size(Vec2::new(400.0, 0.0), Vec2::new(200.0, 200.0)), "box"));
        cx.notify();
    });
    paint(&view, cx);
    events.borrow_mut().clear();
    right_click(&view, cx, at(camera(), Vec2::new(500.0, 100.0)));
    assert_eq!(events.borrow().as_slice(), ["menu board 500 100 at 750 350"]);
    view.update(cx, |view, cx| {
        view.selected = vec!["g".to_owned()];
        cx.notify();
    });
    paint(&view, cx);
    events.borrow_mut().clear();
    right_click(&view, cx, at(camera(), Vec2::new(500.0, 100.0)));
    assert_eq!(events.borrow().as_slice(), ["menu cards at 750 350"]);

    // A right press while a card is written writes it and shows no menu.
    view.update(cx, |view, cx| {
        view.selected = vec![one.clone()];
        cx.notify();
    });
    paint(&view, cx);
    double_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert!(editing(&view, cx).is_some());
    events.borrow_mut().clear();
    right_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert!(editing(&view, cx).is_none(), "the right press ended the edit");
    assert!(events.borrow().is_empty(), "and showed no menu");
}

#[gpui::test]
fn turning_the_board_read_only_ends_the_edit_and_writes_what_was_typed(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    double_click(&view, cx, at(camera(), Vec2::new(50.0, 50.0)));
    assert!(editing(&view, cx).is_some());
    cx.simulate_input("X");
    paint(&view, cx);

    let read_only = BoardSettings { read_only: true, ..BoardSettings::default() };
    view.update(cx, |view, cx| view.set_settings(read_only, cx));
    paint(&view, cx);
    assert_eq!(editing(&view, cx), None, "the edit is over");
    let text = board_of(&view, cx).node(&one).and_then(|node| node.text.clone());
    assert_eq!(text.as_deref(), Some("oneX"), "what was typed was written");

    // Nothing is written after the switch.
    cx.simulate_input("Y");
    paint(&view, cx);
    let text = board_of(&view, cx).node(&one).and_then(|node| node.text.clone());
    assert_eq!(text.as_deref(), Some("oneX"), "the read-only board took no more keys");
}

#[gpui::test]
fn a_press_on_the_bar_or_a_panel_row_does_not_reach_the_board(cx: &mut TestAppContext) {
    let (doc, one, _) = board();
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &[&one], &[]);
    let before = rect_of(&view, cx, &one);

    press_control(&view, cx, "selection-color");
    assert_eq!(selected(&view, cx).as_slice(), std::slice::from_ref(&one), "opening a panel keeps the selection");
    press_control(&view, cx, "selection-color-6");
    assert_eq!(selected(&view, cx).as_slice(), std::slice::from_ref(&one), "a field of the panel keeps the selection");
    assert_eq!(rect_of(&view, cx, &one), before, "and moves no card");
    assert_eq!(card_color(&view, cx, &one).as_deref(), Some("6"), "but it does set the colour");

    press_control(&view, cx, "board-settings");
    assert_eq!(selected(&view, cx).as_slice(), std::slice::from_ref(&one), "opening the settings keeps the selection");
    press_control(&view, cx, "board-settings-snap-grid");
    assert!(selected(&view, cx).as_slice() == std::slice::from_ref(&one), "a row of the settings keeps the selection");
    assert_eq!(rect_of(&view, cx, &one), before, "and moves no card");
    assert!(!settings_of(&view, cx).snap_to_grid, "but it does flip the setting");
}

#[gpui::test]
fn connect_links_three_cards_in_their_order_as_one_undo_step(cx: &mut TestAppContext) {
    let (mut doc, one, two) = board();
    let three = doc.add_text_node(Rect::from_origin_size(Vec2::new(0.0, 200.0), Vec2::new(100.0, 100.0)), "three");
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    let before = board_of(&view, cx);
    let log = events(&view, cx);
    select(&view, cx, &[&two, &one, &three], &[]);

    press_control(&view, cx, "selection-connect");
    let pairs: Vec<(String, String)> =
        board_of(&view, cx).edges.iter().map(|edge| (edge.from_node.clone(), edge.to_node.clone())).collect();
    assert_eq!(
        pairs,
        vec![(two.clone(), one.clone()), (one.clone(), three.clone())],
        "the first to the second, the second to the third"
    );
    assert!(board_of(&view, cx).edges.iter().all(|edge| !edge.is_branch()));
    assert_eq!(*log.borrow(), vec!["changed".to_owned()]);

    // Again: every link is there, so nothing is made twice.
    press_control(&view, cx, "selection-connect");
    assert_eq!(board_of(&view, cx).edges.len(), 2);

    press_control(&view, cx, "board-undo");
    assert_eq!(board_of(&view, cx), before, "one undo step takes both links away");
}

#[gpui::test]
fn the_line_panel_checks_what_the_links_share_and_sets_stroke_and_way(cx: &mut TestAppContext) {
    let (mut doc, one, two) = linked();
    doc.edges.push(edge("ba", &two, &one));
    if let Some(link) = doc.edges.iter_mut().find(|link| link.id == "ba") {
        link.set_dash(Dash::Long);
    }
    let (view, cx) = open(doc, cx);
    place(&view, cx, camera());
    select(&view, cx, &[], &["ab", "ba"]);
    let style = |view: &Entity<WhiteboardView>, cx: &TestAppContext| {
        view.read_with(cx, |view, _| view.doc.edges.iter().map(|edge| (edge.dash(), edge.way())).collect::<Vec<_>>())
    };

    press_control(&view, cx, "selection-line");
    assert_eq!(panel_of(&view, cx), Some(Panel::Line));
    for (id, _, _) in dash_rows().into_iter().chain(way_rows().into_iter().map(|(id, name, _)| (id, name, Dash::Solid)))
    {
        assert_eq!(control_bounds(cx, id).size.height, px(ROW), "the row {id} is one row high");
    }
    let shared = view.read_with(cx, |view, _| {
        (links::common(&view.doc, &view.links, Edge::dash), links::common(&view.doc, &view.links, Edge::way))
    });
    assert_eq!(shared, (None, Some(Way::Curved)), "the strokes differ, the way is the same");

    press_control(&view, cx, "line-dotted");
    assert_eq!(style(&view, cx), vec![(Dash::Dotted, Way::Curved); 2], "both links get the stroke");
    assert_eq!(panel_of(&view, cx), None, "the panel closes on a choice");

    press_control(&view, cx, "selection-line");
    press_control(&view, cx, "line-square");
    assert_eq!(style(&view, cx), vec![(Dash::Dotted, Way::Square); 2], "and the way");
    // The handles stand at the ends of the square way.
    let ends = view.read_with(cx, |view, _| links::line(&view.doc, "ab").map(|line| (line.start, line.end)));
    assert_eq!(ends, Some((Vec2::new(100.0, 50.0), Vec2::new(200.0, 50.0))));

    press_control(&view, cx, "board-undo");
    assert_eq!(style(&view, cx), vec![(Dash::Dotted, Way::Curved); 2], "one click is one undo step");
}
