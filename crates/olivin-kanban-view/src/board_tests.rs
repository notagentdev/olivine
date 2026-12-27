use super::{BoardFormat, Duration, KanbanEvent, KanbanView, Settings, TagAction, ops};
use gpui::{
    AnyView, Entity, Modifiers, MouseButton, MouseDownEvent, Pixels, Point, TestAppContext, VisualTestContext, point,
    px, size,
};
use olivin_kanban::Board;
use std::{cell::RefCell, rc::Rc};

struct Ui<'a> {
    entity: Entity<KanbanView>,
    cx: &'a mut VisualTestContext,
    events: Rc<RefCell<Vec<KanbanEvent>>>,
}
fn open(board: Board, settings: Settings, cx: &mut TestAppContext) -> Ui<'_> {
    cx.update(|app| {
        olivin_ui::init(app);
        olivin_editor::init(app);
    });
    let (entity, cx) = cx.add_window_view(|_, cx| KanbanView::new(board, settings, cx));
    cx.simulate_resize(size(px(1040.), px(840.)));
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    cx.update(|_, app| app.subscribe(&entity, move |_, e: &KanbanEvent, _| sink.borrow_mut().push(e.clone())).detach());
    let mut ui = Ui { entity, cx, events };
    ui.paint();
    ui
}
fn sample() -> Board {
    let mut board = Board::default();
    ops::add_lane(&mut board, "Ideas".into(), false);
    ops::add_lane(&mut board, "Done".into(), true);
    ops::add_card(&mut board, 0, "Zephyr #gh @[ [x] @{2026-03-16} [rank:: 1]".into(), false).unwrap();
    ops::add_card(&mut board, 0, "Ant [rank:: 2]".into(), false).unwrap();
    board
}
impl Ui<'_> {
    fn paint(&mut self) {
        self.cx.draw(point(px(0.), px(0.)), size(px(1040.), px(840.)), |_, _| AnyView::from(self.entity.clone()));
        self.cx.update(|w, _| w.refresh());
    }
    fn center(&mut self, key: &'static str) -> Point<Pixels> {
        self.cx.debug_bounds(key).unwrap_or_else(|| panic!("missing {key}")).center()
    }
    fn click(&mut self, key: &'static str) {
        let p = self.center(key);
        self.cx.simulate_mouse_move(p, None, Modifiers::none());
        self.cx.simulate_click(p, Modifiers::none());
        self.paint();
    }
    fn double(&mut self, key: &'static str) {
        let position = self.center(key);
        self.cx.simulate_event(MouseDownEvent {
            button: MouseButton::Left,
            position,
            click_count: 2,
            ..Default::default()
        });
        self.cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
        self.paint();
    }
    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.paint();
    }
    fn input(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.paint();
    }
    fn board(&mut self) -> Board {
        self.cx.update(|_, cx| self.entity.read(cx).board.clone())
    }
    fn card_menu(&mut self, action: &'static str) {
        let p = self.center("card-0-0");
        self.cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
        self.cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
        self.paint();
        self.click(action);
    }
    fn lane_menu(&mut self, action: &'static str) {
        self.click("menu-0");
        self.click(action);
    }
    fn drag(&mut self, from: &'static str, to: &'static str) {
        let a = self.center(from);
        let b = self.center(to);
        drag_between(self.cx, a, b);
        self.paint();
    }
}

fn drag_between(cx: &mut VisualTestContext, a: Point<Pixels>, b: Point<Pixels>) {
    let m = Modifiers::none();
    cx.simulate_mouse_move(a, None, m);
    cx.simulate_mouse_down(a, MouseButton::Left, m);
    cx.simulate_mouse_move(point(a.x + px(10.), a.y), MouseButton::Left, m);
    cx.simulate_mouse_move(b, MouseButton::Left, m);
    cx.simulate_mouse_up(b, MouseButton::Left, m);
}

#[gpui::test]
fn dragging_between_boards_transfers_cards_and_whole_lanes(cx: &mut TestAppContext) {
    use gpui::{AppContext, Context, IntoElement, ParentElement, Render, Styled, Window, div};
    struct Pair(Entity<KanbanView>, Entity<KanbanView>);
    impl Render for Pair {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
                .size_full()
                .flex()
                .child(div().w(px(800.)).h_full().child(self.0.clone()))
                .child(div().w(px(800.)).h_full().child(self.1.clone()))
        }
    }
    cx.update(|app| {
        olivin_ui::init(app);
        olivin_editor::init(app);
    });
    let (pair, cx) = cx.add_window_view(|_, cx| {
        let mut left = sample();
        left.lanes.pop();
        let mut right = sample();
        right.lanes[0].cards.clear();
        Pair(
            cx.new(|cx| KanbanView::new(left, Settings::default(), cx)),
            cx.new(|cx| KanbanView::new(right, Settings::default(), cx)),
        )
    });
    let viewport = size(px(1600.), px(840.));
    cx.simulate_resize(viewport);
    let paint =
        |cx: &mut VisualTestContext| cx.draw(point(px(0.), px(0.)), viewport, |_, _| AnyView::from(pair.clone()));
    paint(cx);
    let card = cx.debug_bounds("card-0-0").unwrap().center();
    let footer = cx.debug_bounds("foot-1").unwrap().center();
    drag_between(cx, card, footer);
    paint(cx);
    pair.read_with(cx, |pair, cx| {
        assert_eq!(pair.0.read(cx).board.lanes[0].cards.len(), 1);
        assert_eq!(pair.1.read(cx).board.lanes[1].cards[0].status, 'x');
    });
    let header = point(card.x, cx.debug_bounds("head-1").unwrap().center().y);
    let lane = cx.debug_bounds("lane-1").unwrap().center();
    drag_between(cx, header, lane);
    pair.read_with(cx, |pair, cx| {
        assert!(pair.0.read(cx).board.lanes.is_empty());
        assert!(pair.1.read(cx).board.lanes[1].cards[0].text.starts_with("Ant"));
    });
}

#[gpui::test]
fn wheel_and_track_scroll_a_lane_and_the_board(cx: &mut TestAppContext) {
    let mut board = sample();
    for i in 0..50 {
        ops::add_card(&mut board, 0, format!("Card {i}"), false).unwrap();
    }
    for i in 0..8 {
        ops::add_lane(&mut board, format!("Lane {i}"), false);
    }
    let mut ui = open(board, Settings::default(), cx);
    let (lane, board) = ui.entity.read_with(ui.cx, |view, _| {
        (view.board_state.stacks.get(&(0, String::new())).unwrap().clone(), view.board_state.scroll.clone())
    });
    let start = ui.center("card-0-0");
    let bounds = board.bounds();
    let m = Modifiers::none();
    ui.cx.simulate_mouse_down(start, MouseButton::Left, m);
    ui.cx.simulate_mouse_move(point(start.x + px(20.), start.y), MouseButton::Left, m);
    ui.cx.simulate_mouse_move(point(bounds.right() - px(4.), start.y), MouseButton::Left, m);
    assert!(board.offset().x < px(0.));
    ui.cx.simulate_mouse_move(point(bounds.left() + px(4.), start.y), MouseButton::Left, m);
    ui.cx.simulate_mouse_up(start, MouseButton::Left, m);
    assert_eq!(board.offset().x, px(0.));
    for (scroll, horizontal) in [(lane, false), (board, true)] {
        let area = scroll.bounds();
        let delta = if horizontal { point(px(-10000.), px(0.)) } else { point(px(0.), px(-10000.)) };
        ui.cx.simulate_event(gpui::ScrollWheelEvent {
            position: area.center(),
            delta: gpui::ScrollDelta::Pixels(delta),
            modifiers: Modifiers::none(),
            touch_phase: gpui::TouchPhase::Moved,
        });
        ui.paint();
        let offset = || if horizontal { scroll.offset().x } else { scroll.offset().y };
        let end = offset();
        assert!(end < px(0.));
        let track = if horizontal {
            point(area.left() + px(5.), area.bottom() - px(5.))
        } else {
            point(area.right() - px(5.), area.top() + px(5.))
        };
        ui.cx.simulate_mouse_move(track, None, Modifiers::none());
        ui.paint();
        ui.cx.simulate_click(track, Modifiers::none());
        ui.paint();
        assert!(offset() > end);
    }
}

#[gpui::test]
fn empty_board_repeated_add_edit_cancel_layout_and_header(cx: &mut TestAppContext) {
    let mut ui = open(Board::default(), Settings::default(), cx);
    ui.input("Doing (2)");
    ui.keys("enter");
    ui.input("Done");
    ui.click("Completion list");
    ui.click("Save");
    ui.keys("escape");
    assert_eq!(ui.board().lanes[0].wip_limit, Some(2));
    assert!(ui.board().lanes[1].complete);
    ui.click("add-list");
    ui.click("Cancel");
    ui.double("head-0");
    assert!(ui.cx.update(|_, cx| matches!(
        ui.entity.read(cx).board_state.form.as_ref().map(|f| f.target),
        Some(super::Target::Lane(0))
    )));
    ui.keys("secondary-a");
    ui.input("Working");
    assert_eq!(
        ui.cx.update(|_, cx| ui.entity.read(cx).board_state.form.as_ref().unwrap().editor.read(cx).text().to_string()),
        "Working"
    );
    ui.keys("enter");
    assert_eq!(ui.board().lanes[0].title, "Working");
    ui.click("collapse-0");
    assert_eq!(ui.cx.debug_bounds("lane-0").unwrap().size.width, px(40.));
    ui.click("collapse-0");
    ui.click("list");
    assert!(ui.center("head-0").y < ui.center("head-1").y);
    ui.click("table");
    assert_eq!(ui.board().format, BoardFormat::Table);
    ui.click("board");
    ui.click("markdown");
    assert_eq!(ui.events.borrow().last(), Some(&KanbanEvent::ShowMarkdown));
    ui.click("settings");
}
#[gpui::test]
fn an_external_reload_to_empty_accepts_the_first_new_lane_without_echoing_the_reload(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings::default(), cx);
    ui.entity.update(ui.cx, |v, cx| v.set_board(Board::default(), cx));
    ui.paint();
    assert!(ui.events.borrow().is_empty());
    ui.click("add-list");
    ui.input("Über 雪");
    ui.keys("enter");
    ui.keys("escape");
    let board = ui.board();
    assert_eq!(board.lanes.len(), 1);
    assert_eq!(board.lanes[0].title, "Über 雪");
    assert_eq!(*ui.events.borrow(), [KanbanEvent::Changed(board)]);
}

#[gpui::test]
fn one_host_edit_emits_one_change_for_two_lanes_and_a_failed_edit_emits_none(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings::default(), cx);
    ui.entity
        .update(ui.cx, |v, cx| {
            v.edit(cx, |board| {
                ops::add_lane(board, "Review".into(), false);
                ops::add_lane(board, "Archived".into(), true);
                Ok(())
            })
        })
        .unwrap();
    ui.paint();
    let changed = ui.board();
    assert_eq!(changed.lanes.len(), 4);
    assert!(ui.center("head-2").x < ui.center("head-3").x);
    assert!(ui.entity.update(ui.cx, |v, cx| v.edit(cx, |board| ops::delete_lane(board, 4).map(drop))).is_err());
    ui.paint();
    assert_eq!(ui.board(), changed);
    assert_eq!(*ui.events.borrow(), [KanbanEvent::Changed(changed)]);
}

#[gpui::test]
fn click_away_saves_before_another_edit(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings::default(), cx);
    ui.click("add-0");
    ui.input("Keep me");
    ui.double("head-1");
    assert_eq!(ui.board().lanes[0].cards[2].text, "Keep me");
    ui.input(" now");
    ui.click("end");
    assert_eq!(ui.board().lanes[1].title, "Done now");
    ui.click("add-list");
    ui.click("head-0");
    assert_eq!(ui.board().lanes.len(), 2);
    assert!(ui.cx.update(|_, cx| ui.entity.read(cx).board_state.form.is_none()));
}

#[gpui::test]
fn card_multiline_submit_edit_split_and_move(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings::default(), cx);
    ui.click("foot-1");
    ui.input("A");
    ui.keys("shift-enter");
    ui.input("B");
    ui.keys("enter");
    assert_eq!(ui.board().lanes[1].cards[0].status, 'x');
    ui.click("add-0");
    ui.input("C");
    ui.keys("escape");
    assert_eq!(ui.board().lanes[0].cards.len(), 2);
    ui.double("card-0-0");
    ui.keys("secondary-a");
    ui.input("First");
    ui.keys("secondary-enter");
    ui.input("Second");
    ui.click("Save");
    ui.card_menu("Split card");
    assert_eq!(ui.board().lanes[0].cards[1].text, "Second");
    ui.card_menu("Duplicate card");
    ui.card_menu("Delete card");
    ui.card_menu("Move to bottom");
    ui.card_menu("Move to top");
    ui.card_menu("Move to 2 · Done");
    assert_eq!(ui.board().lanes[1].cards[0].text, "Second");
    for action in ["Insert card before", "Insert card after", "Edit card"] {
        ui.card_menu(action);
        ui.input("Inserted");
        ui.keys("enter");
    }
    assert_eq!(ui.board().lanes[0].cards.len(), 4);
}
#[gpui::test]
fn sort_insert_confirm_and_cancel(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings::default(), cx);
    ui.lane_menu("Sort by Text");
    assert!(ui.board().lanes[0].cards[0].text.starts_with("Ant"));
    ui.lane_menu("Sort by Text");
    assert!(ui.board().lanes[0].cards[0].text.starts_with("Zephyr"));
    for name in ["Sort by Date", "Sort by Tags", "Sort by Field: rank"] {
        ui.lane_menu(name);
    }
    ui.lane_menu("Archive cards");
    ui.click("Cancel");
    assert!(ui.board().archive.is_empty());
    ui.lane_menu("Archive cards");
    ui.click("Confirm");
    assert_eq!(ui.board().archive.len(), 2);
    for name in ["Insert list before", "Insert list after", "Edit list"] {
        ui.lane_menu(name);
        ui.input("Testing");
        ui.keys("enter escape");
    }
    for action in ["Delete list", "Archive list"] {
        ui.lane_menu(action);
        ui.click("Confirm");
    }
    assert_eq!(ui.board().lanes.len(), 2);
}
#[gpui::test]
fn drag_cards_and_lanes_including_collapsed_target(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings::default(), cx);
    ui.drag("card-0-1", "card-0-0");
    assert!(ui.board().lanes[0].cards[0].text.starts_with("Ant"));
    ui.drag("card-0-0", "foot-1");
    assert_eq!(ui.board().lanes[1].cards[0].status, 'x');
    ui.click("collapse-0");
    ui.drag("card-1-0", "lane-0");
    assert_eq!(ui.board().lanes[0].cards[1].status, ' ');
    ui.drag("head-1", "lane-0");
    assert_eq!(ui.board().lanes[0].title, "Done");
    assert!(ops::collapsed(&ui.board(), 1).unwrap());
    ui.drag("head-0", "end");
    assert_eq!(ui.board().lanes[1].title, "Done");
}
#[gpui::test]
fn tag_host_actions_and_archive(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings { show_checkboxes: true, ..Settings::default() }, cx);
    ui.click("tag-0-0-0");
    ui.card_menu("Copy link to card");
    ui.card_menu("New note from card");
    ui.card_menu("Move to board");
    assert_eq!(
        ui.events.borrow().as_slice(),
        [
            KanbanEvent::SearchTag("#gh".into()),
            KanbanEvent::CopyCardLink((0, 0)),
            KanbanEvent::NewNoteFromCard((0, 0)),
            KanbanEvent::MoveToBoard((0, 0))
        ]
    );
    ui.click("toggle-0-0");
    ui.click("archive");
    assert_eq!(ui.board().archive.len(), 1);
    ui.card_menu("Archive card");
    assert_eq!(ui.board().archive.len(), 2);
}
#[gpui::test]
fn archive_separator_respects_board_override(cx: &mut TestAppContext) {
    let mut board = sample();
    board.settings.insert("append-archive-date".into(), true.into());
    let mut ui = open(
        board,
        Settings {
            archive_with_date: true,
            append_archive_date: true,
            archive_date_separator: "|".into(),
            archive_date_format: "123".into(),
            ..Default::default()
        },
        cx,
    );
    ui.card_menu("Archive card");
    let board = ui.board();
    assert_eq!(board.settings["append-archive-date"], true);
    assert!(board.archive[0].text.ends_with("| 123"));
}

#[gpui::test]
fn add_lane_leaves_table_and_find_shortcut_opens_search(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings::default(), cx);
    ui.click("table");
    ui.click("add-list");
    assert_eq!(ui.board().format, BoardFormat::Board);
    ui.keys("escape secondary-f");
    assert!(ui.cx.debug_bounds("cancel").is_some());
    ui.keys("escape");
    assert!(ui.cx.debug_bounds("search").is_some());
}

#[gpui::test]
fn linked_card_moves_metadata_out_of_the_reader_and_previews_the_page(cx: &mut TestAppContext) {
    use olivin_kanban::{
        projection::LinkedPage,
        settings::{DateColor, MetadataKey, MetadataPosition},
    };
    let mut board = sample();
    board.lanes[0].cards[0].text = "[[Linked#Part]] #gh #gh2 @{2000-03-16} [rank:: 1] 🔼".into();
    board.lanes[0].cards[1].text = "Ant @@{14:30} 🔽".into();
    let mut ui = open(
        board,
        Settings {
            move_task_metadata: true,
            card_colors: true,
            move_tags: true,
            move_dates: true,
            show_relative_date: true,
            inline_metadata_position: MetadataPosition::Footer,
            date_colors: vec![DateColor {
                is_before: true,
                is_today: true,
                is_after: true,
                color: Some("#ff0000".into()),
                ..Default::default()
            }],
            metadata_keys: vec![
                MetadataKey {
                    metadata_key: "owner".into(),
                    label: "Person".into(),
                    contains_markdown: true,
                    ..Default::default()
                },
                MetadataKey { metadata_key: "area".into(), label: "Area".into(), ..Default::default() },
            ],
            ..Default::default()
        },
        cx,
    );
    let mut page = LinkedPage::default();
    page.yaml.insert("owner".into(), "Alex".into());
    page.yaml.insert("area".into(), "Garden".into());
    for n in 0..8 {
        page.yaml.insert(format!("more{n}"), "x".into());
    }
    ui.entity.update(ui.cx, |v, cx| v.set_linked_pages([("Linked".into(), page)].into(), cx));
    ui.paint();
    ui.entity.read_with(ui.cx, |v, cx| {
        let text = v.board_state.readers[&((0, 0), String::new())].read(cx).text();
        assert_eq!(text.split_whitespace().collect::<Vec<_>>(), ["[[Linked#Part]]", "**Person:**", "Alex"]);
        for (c, color) in v.board.lanes[0].cards.iter().zip([super::theme(cx).warning, super::theme(cx).success]) {
            let facts = super::project(c, &v.settings);
            assert_eq!(super::card_color(&facts, &v.settings, cx), Some(color));
        }
    });
    let p = ui.cx.debug_bounds("reader-0-0").unwrap().origin + point(px(10.), px(10.));
    ui.cx.simulate_mouse_move(p, None, Modifiers::secondary_key());
    ui.paint();
    assert!(ui.entity.read_with(ui.cx, |v, _| v.board_state.hovered.as_ref().unwrap().1.secondary));
    assert!(ui.cx.debug_bounds("linked-property-9").is_some(), "every property of the page is shown");
    ui.cx.simulate_click(p, Modifiers::secondary_key());
    assert_eq!(ui.events.borrow().last(), Some(&KanbanEvent::OpenLink { target: "Linked#Part".into(), new_tab: true }));
}

#[gpui::test]
fn card_bar_prefers_first_rule_then_priority(cx: &mut TestAppContext) {
    use olivin_kanban::settings::TagColor;
    let mut board = sample();
    board.lanes[0].cards[0].text = "#later #first 🔺".into();
    let settings = Settings {
        card_colors: true,
        tag_colors: vec![
            TagColor { tag_key: "#first".into(), color: "#ff0000".into(), background_color: String::new() },
            TagColor { tag_key: "later".into(), color: "#000000".into(), background_color: String::new() },
        ],
        ..Settings::default()
    };
    let ui = open(board.clone(), settings.clone(), cx);
    ui.cx.update(|_, cx| {
        let mut f = super::project(&board.lanes[0].cards[0], &settings);
        assert_eq!(super::card_color(&f, &settings, cx), Some(gpui::rgb(0xff0000).into()));
        f.tags.clear();
        assert_eq!(super::card_color(&f, &settings, cx), Some(super::theme(cx).error));
        assert_eq!(super::card_color(&f, &Settings::default(), cx), None);
    });
}

#[gpui::test]
fn wrap_reflows_lanes_on_resize(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings { lane_wrap: true, ..Settings::default() }, cx);
    assert_eq!(ui.center("head-0").y, ui.center("head-1").y);
    let narrow = size(px(500.), px(840.));
    ui.cx.simulate_resize(narrow);
    ui.cx.draw(point(px(0.), px(0.)), narrow, |_, _| AnyView::from(ui.entity.clone()));
    assert!(ui.center("head-1").y > ui.center("foot-0").y);
    assert_eq!(ui.center("head-0").x, ui.center("head-1").x);
}

#[gpui::test]
fn swimlanes_fold_and_change_tags_and_priority_on_drop(cx: &mut TestAppContext) {
    let mut board = sample();
    board.lanes[0].cards[0].text = "First #a 🔼".into();
    board.lanes[0].cards[1].text = "Second #b 🔽".into();
    let mut ui = open(board, Settings { lane_wrap: true, ..Default::default() }, cx);
    ui.click("Swimlanes");
    ui.click("Tag");
    assert_eq!(ui.board().settings["olivin-swimlanes"], "tag");
    let before = ui.center("#b");
    ui.click("#a");
    assert!(ui.center("#b").y < before.y);
    ui.click("#a");
    ui.drag("card-0-0", "foot-1-b");
    assert_eq!(ui.board().lanes[1].cards[0].text, "First #b 🔼");
    ui.drag("card-1-0", "foot-1-");
    assert_eq!(ui.board().lanes[1].cards[0].text, "First 🔼");
    ui.click("Swimlanes");
    ui.click("Priority");
    ui.drag("card-1-0", "foot-0-🔽");
    assert_eq!(ui.board().lanes[0].cards[1].text, "First 🔽");
    ui.click("Swimlanes");
    ui.click("None");
    assert!(!ui.board().settings.contains_key("olivin-swimlanes"));
}

#[gpui::test]
fn completion_date_on_click_and_drag(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings { completed_date: true, show_checkboxes: true, ..Settings::default() }, cx);
    let stamp = format!(" ✅ {}", super::Local::now().date_naive());
    ui.click("toggle-0-0");
    assert!(ui.board().lanes[0].cards[0].text.ends_with(&stamp));
    ui.click("toggle-0-0");
    assert_eq!(ui.board(), sample());
    ui.drag("card-0-0", "foot-1");
    assert!(ui.board().lanes[1].cards[0].text.ends_with(&stamp));
    ui.drag("card-1-0", "card-0-0");
    assert_eq!(ui.board(), sample());
}

#[gpui::test]
fn tag_filter_unions_counts_and_intersects_search(cx: &mut TestAppContext) {
    let mut board = sample();
    board.lanes[0].cards[1].text = "Ant #work #work".into();
    let mut ui = open(board.clone(), Settings::default(), cx);
    let full = ui.center("foot-0");
    ui.click("Filter by tag");
    ui.click("#gh (1)");
    ui.click("#work (1)");
    ui.click("Done");
    assert_eq!(ui.center("foot-0"), full);
    ui.click("Filter by tag");
    ui.click("#work (1)");
    ui.click("Done");
    let one = ui.center("foot-0");
    assert!(one.y < full.y);
    ui.click("search");
    ui.input("Ant");
    ui.cx.executor().advance_clock(Duration::from_millis(260));
    ui.cx.run_until_parked();
    ui.paint();
    let empty = ui.center("foot-0");
    assert!(empty.y < one.y);
    ui.click("Clear tags");
    assert!(ui.center("foot-0").y > empty.y);
    assert_eq!(ui.board(), board);
    assert!(ui.events.borrow().is_empty());
}

#[gpui::test]
fn search_filter_cancel_and_local_tags(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings { tag_action: TagAction::Kanban, ..Settings::default() }, cx);
    let top = ui.center("card-0-0");
    ui.click("search");
    ui.input("  ANT ");
    ui.cx.executor().advance_clock(Duration::from_millis(260));
    ui.cx.run_until_parked();
    ui.paint();
    assert_eq!(ui.cx.update(|_, cx| ui.entity.read(cx).search.clone()), "ANT");
    assert!(ui.center("card-0-1").y <= top.y);
    ui.click("cancel");
    ui.click("tag-0-0-0");
    let short = ui.center("foot-0");
    ui.keys("escape");
    assert!(ui.center("foot-0").y > short.y);
}
#[gpui::test]
fn compact_prepend_reverse_enter_ellipsis_and_modifier_archive(cx: &mut TestAppContext) {
    let mut ui = open(
        sample(),
        Settings {
            new_line_trigger: super::NewLineTrigger::Enter,
            new_card_insertion_method: super::InsertionMethod::PrependCompact,
            show_checkboxes: true,
            ..Settings::default()
        },
        cx,
    );
    ui.click("add-0");
    ui.input("First");
    ui.keys("enter");
    ui.input("Second");
    ui.keys("shift-enter");
    assert_eq!(ui.board().lanes[0].cards[0].text, "First\nSecond");
    let p = ui.center("card-0-0");
    ui.cx.simulate_mouse_move(p, None, Modifiers::none());
    ui.paint();
    ui.click("actions-0-0");
    ui.click("Duplicate card");
    assert_eq!(ui.board().lanes[0].cards.len(), 4);
    let p = ui.center("toggle-0-0");
    ui.cx.simulate_click(p, Modifiers::secondary_key());
    ui.paint();
    assert_eq!(ui.board().archive.len(), 1);
}
#[gpui::test]
fn nested_task_and_link(cx: &mut TestAppContext) {
    let mut board = sample();
    board.lanes[0].cards[0].text = "- [ ] Task".into();
    board.lanes[0].cards[1].text = "[[Linked]]".into();
    let mut ui = open(board, Settings::default(), cx);
    let p = ui.cx.debug_bounds("reader-0-0").unwrap().origin + point(px(10.), px(10.));
    ui.cx.simulate_click(p, Modifiers::none());
    ui.paint();
    assert_eq!(ui.board().lanes[0].cards[0].text, "- [x] Task");
    let p = ui.cx.debug_bounds("reader-0-1").unwrap().origin + point(px(10.), px(10.));
    ui.cx.simulate_mouse_move(p, None, Modifiers::none());
    ui.paint();
    ui.cx.simulate_click(p, Modifiers::none());
    ui.paint();
    assert_eq!(ui.events.borrow().last(), Some(&KanbanEvent::OpenLink { target: "Linked".into(), new_tab: false }));
    ui.cx.simulate_mouse_move(p, None, Modifiers::secondary_key());
    ui.paint();
    ui.cx.simulate_click(p, Modifiers::secondary_key());
    ui.paint();
    assert_eq!(ui.events.borrow().last(), Some(&KanbanEvent::OpenLink { target: "Linked".into(), new_tab: true }));
    ui.events.borrow_mut().clear();
    ui.cx.simulate_mouse_move(p, None, Modifiers::none());
    ui.paint();
    ui.cx.simulate_mouse_down(p, MouseButton::Middle, Modifiers::none());
    ui.cx.simulate_mouse_up(p, MouseButton::Middle, Modifiers::none());
    ui.paint();
    assert_eq!(ui.events.borrow().last(), Some(&KanbanEvent::OpenLink { target: "Linked".into(), new_tab: true }));
}
#[gpui::test]
fn external_reader_link_opens_in_the_browser(cx: &mut TestAppContext) {
    let mut board = sample();
    board.lanes[0].cards[0].text = "[Docs](https://example.org/docs)".into();
    let ui = open(board, Settings::default(), cx);
    let p = ui.cx.debug_bounds("reader-0-0").unwrap().origin + point(px(10.), px(10.));
    ui.cx.simulate_click(p, Modifiers::none());
    assert_eq!(ui.cx.opened_url().as_deref(), Some("https://example.org/docs"));
}

#[gpui::test]
fn daily_note_setting_inserts_a_link_in_the_card_editor(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings { link_date_to_daily_note: true, ..Default::default() }, cx);
    ui.click("add-0");
    ui.input("When @");
    ui.click("15");
    ui.keys("enter");
    let board = ui.board();
    let text = &board.lanes[0].cards[2].text;
    assert!(text.starts_with("When @[[") && text.ends_with("-15]]"), "{text}");
}

#[gpui::test]
fn calendar_and_time_menu_keyboard_and_triggers(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings::default(), cx);
    ui.click("date-0-0");
    ui.click("prev");
    ui.click("next");
    ui.keys("left right up down right enter enter");
    assert!(ui.board().lanes[0].cards[0].text.contains("2026-03-17"));
    ui.card_menu("Add time");
    ui.click("00:15");
    ui.keys("enter");
    assert!(ui.board().lanes[0].cards[0].text.contains("@@{00:15}"));
    ui.card_menu("Edit time");
    ui.keys("down enter enter");
    ui.card_menu("Remove time");
    ui.card_menu("Remove date");
    ui.card_menu("Add date");
    ui.click("15");
    ui.keys("enter");
    ui.click("add-0");
    ui.input("When @");
    ui.keys("enter");
    ui.input(" @@14:4");
    ui.keys("enter enter");
    assert!(ui.board().lanes[0].cards[2].text.contains("@@{14:45}"));
}

#[gpui::test]
fn the_public_commands_add_a_lane_archive_completed_and_switch_the_format(cx: &mut TestAppContext) {
    let mut board = sample();
    ops::add_card(&mut board, 1, "Shipped".into(), false).unwrap();
    let mut ui = open(board, Settings::default(), cx);
    let entity = ui.entity.clone();
    ui.cx.update(|window, cx| entity.update(cx, |view, cx| view.add_lane(window, cx)));
    ui.paint();
    ui.input("Later");
    ui.keys("enter");
    assert_eq!(ui.board().lanes.len(), 3);
    assert_eq!(ui.board().lanes.get(2).map(|lane| lane.title.as_str()), Some("Later"));
    ui.cx.update(|_, cx| entity.update(cx, |view, cx| view.archive_completed(cx)));
    assert!(ui.board().lanes.get(1).is_some_and(|lane| lane.cards.is_empty()));
    assert_eq!(ui.board().archive.len(), 1);
    ui.cx.update(|window, cx| entity.update(cx, |view, cx| view.set_format(BoardFormat::Table, window, cx)));
    assert_eq!(ui.board().format, BoardFormat::Table);
    assert!(ui.events.borrow().iter().any(|event| matches!(event, KanbanEvent::Changed(_))));
}

fn texts(board: &Board) -> Vec<&str> {
    board.lanes[0].cards.iter().map(|c| c.text.as_str()).collect()
}

#[gpui::test]
fn an_open_form_follows_its_card_through_an_outside_change(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings::default(), cx);
    ui.double("card-0-0");
    ui.input("!");
    let mut outside = sample();
    ops::add_card(&mut outside, 0, "Brand new from disk".into(), true).unwrap();
    ui.entity.update(ui.cx, |v, cx| v.set_board(outside, cx));
    ui.paint();
    ui.keys("enter");
    let board = ui.board();
    assert_eq!(texts(&board), ["Brand new from disk", "Zephyr #gh @[ [x] @{2026-03-16} [rank:: 1]!", "Ant [rank:: 2]"]);
}

#[gpui::test]
fn a_form_whose_card_is_gone_closes_writes_nothing_and_shows_the_text(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings::default(), cx);
    ui.double("card-0-0");
    ui.input("!");
    let mut outside = sample();
    ops::delete_card(&mut outside, (0, 0)).unwrap();
    ui.entity.update(ui.cx, |v, cx| v.set_board(outside.clone(), cx));
    ui.paint();
    ui.click("Copy text");
    assert_eq!(
        ui.cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text())).as_deref(),
        Some("Zephyr #gh @[ [x] @{2026-03-16} [rank:: 1]!")
    );
    assert_eq!(ui.board(), outside);
    assert!(ui.events.borrow().is_empty());
}

#[gpui::test]
fn the_card_menu_follows_its_card_and_a_question_about_a_changed_list_closes(cx: &mut TestAppContext) {
    let mut ui = open(sample(), Settings::default(), cx);
    let p = ui.center("card-0-0");
    ui.cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    ui.cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    ui.paint();
    let mut outside = sample();
    ops::add_card(&mut outside, 0, "Brand new from disk".into(), true).unwrap();
    ui.entity.update(ui.cx, |v, cx| v.set_board(outside.clone(), cx));
    ui.paint();
    ui.click("Delete card");
    assert_eq!(texts(&ui.board()), ["Brand new from disk", "Ant [rank:: 2]"]);
    ui.lane_menu("Delete list");
    ops::add_card(&mut outside, 0, "Another one".into(), true).unwrap();
    ui.entity.update(ui.cx, |v, cx| v.set_board(outside.clone(), cx));
    ui.paint();
    assert!(ui.cx.update(|_, cx| ui.entity.read(cx).board_state.menu.is_none()));
    assert_eq!(ui.board(), outside);
}
