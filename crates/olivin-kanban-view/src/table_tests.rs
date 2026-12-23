use std::{cell::RefCell, rc::Rc};

use super::*;
use gpui::{AnyView, Modifiers, Point, TestAppContext, VisualTestContext, point, size};
use olivin_kanban::{
    Board, BoardFormat, Lane,
    projection::LinkedPage,
    settings::{MetadataKey, Settings},
};

struct Host(Entity<KanbanView>);

impl Render for Host {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.0.update(cx, |view, cx| render(view, window, cx))
    }
}

struct Fixture {
    host: Entity<Host>,
    view: Entity<KanbanView>,
    events: Rc<RefCell<Vec<KanbanEvent>>>,
}

fn open(cx: &mut TestAppContext) -> (Fixture, &mut VisualTestContext) {
    cx.update(|app| {
        olivin_ui::init(app);
        olivin_editor::init(app);
    });
    let (host, cx) = cx.add_window_view(|_, cx| {
        let mut board = Board {
            format: BoardFormat::Table,
            lanes: vec![
                Lane { title: "Open".into(), ..Lane::default() },
                Lane { title: "Done".into(), complete: true, ..Lane::default() },
            ],
            ..Board::default()
        };
        ops::add_card(&mut board, 0, "Zulu [[Note]] @{2026-03-16} @@{14:30} #tag [area:: Home]".into(), false).unwrap();
        ops::add_card(&mut board, 0, "Alpha".into(), false).unwrap();
        let view = cx.new(|cx| KanbanView::new(board, Settings::default(), cx));
        cx.observe(&view, |_, _, cx| cx.notify()).detach();
        Host(view)
    });
    let view = host.read_with(cx, |host, _| host.0.clone());
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = events.clone();
    cx.update(|_, app| app.subscribe(&view, move |_, e: &KanbanEvent, _| sink.borrow_mut().push(e.clone())).detach());
    let f = Fixture { host, view, events };
    cx.simulate_resize(size(px(1150.), px(600.)));
    f.paint(cx);
    (f, cx)
}

fn center(cx: &mut VisualTestContext, name: &'static str) -> Point<Pixels> {
    cx.debug_bounds(name).unwrap_or_else(|| panic!("missing {name}")).center()
}

impl Fixture {
    fn paint(&self, cx: &mut VisualTestContext) {
        cx.draw(point(px(0.), px(0.)), size(px(1150.), px(600.)), |_, _| AnyView::from(self.host.clone()));
        cx.update(|window, _| window.refresh());
    }
    fn click(&self, cx: &mut VisualTestContext, name: &'static str) {
        let p = center(cx, name);
        cx.simulate_click(p, Modifiers::none());
        self.paint(cx);
    }
    fn board(&self, cx: &mut VisualTestContext) -> Board {
        self.view.read_with(cx, |v, _| v.board.clone())
    }
}

#[gpui::test]
fn projection_links_filter_and_reversible_sort(cx: &mut TestAppContext) {
    let (f, cx) = open(cx);
    let initial = f.board(cx);
    let first = center(cx, "card-0-0");
    f.click(cx, "head-card");
    assert_eq!(center(cx, "card-0-1"), first);
    f.click(cx, "head-card");
    assert_eq!(center(cx, "card-0-0"), first);
    f.click(cx, "head-card");
    assert_eq!(f.board(cx), initial);
    assert!(f.events.borrow().is_empty());
    f.view.update(cx, |view, cx| {
        view.settings.metadata_keys.push(MetadataKey {
            metadata_key: "owner".into(),
            label: "Person".into(),
            should_hide_label: false,
            contains_markdown: false,
        });
        let mut page = LinkedPage::default();
        page.yaml.insert("owner".into(), "Alex".into());
        view.set_linked_pages([("Note".into(), page)].into(), cx);
        view.search = "ALEX".into();
        let table = rows(view, &State::default(), "alex");
        assert_eq!(table.rows.len(), 1);
        assert!(table.columns.contains(&("owner".into(), "Person".into())));
        assert_eq!(table.rows[0].cells["area"], "Home");
        assert_eq!(table.rows[0].cells["date"], "2026-03-16 14:30");
        assert_eq!(table.rows[0].cells["card-tags"], "tag");
    });
    f.paint(cx);
    assert!(cx.debug_bounds("owner-0-0").is_some());
    f.view.update(cx, |view, cx| {
        view.search = "alpha".into();
        cx.notify();
    });
    f.paint(cx);
    assert_eq!(center(cx, "card-0-1"), first);
    f.click(cx, "toggle-0-1");
    assert_eq!(f.board(cx).lanes[0].cards[1].status, 'x');
    assert_eq!(f.events.borrow().len(), 1);
}

#[gpui::test]
fn prefix_search_intersects_tag_filter_and_keeps_relative_dates(cx: &mut TestAppContext) {
    let (f, cx) = open(cx);
    f.view.update(cx, |v, _| {
        v.board_state.filter_tags.insert("tag".into());
        v.settings.show_relative_date = true;
        let table = rows(v, &State::default(), "zul");
        assert_eq!(table.rows.len(), 1);
        assert!(table.rows[0].cells["date"].starts_with("2026-03-16 14:30 ("));
        assert!(rows(v, &State::default(), "alp").rows.is_empty());
    });
}

#[gpui::test]
fn calendar_appends_a_daily_note_link_to_an_undated_card(cx: &mut TestAppContext) {
    let (f, cx) = open(cx);
    f.view.update(cx, |v, _| v.settings.link_date_to_daily_note = true);
    f.click(cx, "date-0-1");
    f.click(cx, "choice-15");
    let board = f.board(cx);
    let text = &board.lanes[0].cards[1].text;
    assert!(text.starts_with("Alpha @[[") && text.ends_with("-15]]"), "{text}");
}

#[gpui::test]
fn active_edit_tracks_a_moved_card_but_not_its_replacement(cx: &mut TestAppContext) {
    let (f, cx) = open(cx);
    f.click(cx, "actions-0-1");
    f.click(cx, "choice-Edit card");
    cx.simulate_input("!");
    let mut board = f.board(cx);
    board.lanes[0].cards.reverse();
    f.view.update(cx, |v, cx| v.set_board(board, cx));
    f.paint(cx);
    cx.simulate_keystrokes("enter");
    f.paint(cx);
    assert_eq!(f.board(cx).lanes[0].cards[0].text, "Alpha!");
    f.click(cx, "actions-0-0");
    f.click(cx, "choice-Edit card");
    cx.simulate_input("?");
    let mut board = f.board(cx);
    board.lanes[0].cards.remove(0);
    f.view.update(cx, |v, cx| v.set_board(board.clone(), cx));
    f.paint(cx);
    cx.simulate_keystrokes("enter");
    assert_eq!(f.board(cx), board);
}

#[gpui::test]
fn divider_previews_and_saves_once_on_release(cx: &mut TestAppContext) {
    let (f, cx) = open(cx);
    let from = center(cx, "divider-card");
    let to = from - point(px(150.), px(0.));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    f.paint(cx);
    cx.simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::none());
    f.paint(cx);
    assert!(f.events.borrow().is_empty());
    assert_eq!(cx.debug_bounds("head-card").unwrap().size.width, px(60.));
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
    f.paint(cx);
    assert_eq!(f.board(cx).settings["table-sizing"]["card"], 60.);
    assert_eq!(f.events.borrow().len(), 1);
    assert!(center(cx, "card-0-0").y < center(cx, "card-0-1").y);
}

#[gpui::test]
fn lane_and_calendar_pickers_edit_original_address(cx: &mut TestAppContext) {
    let (f, cx) = open(cx);
    f.click(cx, "head-card");
    f.click(cx, "date-0-0");
    f.click(cx, "choice-›");
    f.click(cx, "choice-‹");
    f.click(cx, "choice-24");
    assert!(f.board(cx).lanes[0].cards[0].text.contains("@{2026-03-24} @@{14:30}"));
    f.click(cx, "date-0-0");
    f.click(cx, "choice-Remove date");
    let text = &f.board(cx).lanes[0].cards[0].text;
    assert!(!text.contains("@{2026-03-24}"));
    assert!(text.contains("@@{14:30}"));
    f.click(cx, "lane-0-1");
    f.click(cx, "choice-Done");
    let board = f.board(cx);
    assert_eq!(board.lanes[1].cards[0].text, "Alpha");
    assert_eq!(board.lanes[1].cards[0].status, 'x');
    assert_eq!(f.events.borrow().len(), 3);
}

#[gpui::test]
fn double_click_edits_source_and_escape_cancels(cx: &mut TestAppContext) {
    let (f, cx) = open(cx);
    let position = center(cx, "card-0-1");
    cx.simulate_event(MouseDownEvent {
        button: MouseButton::Left,
        position,
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_mouse_up(position, MouseButton::Left, Modifiers::none());
    f.paint(cx);
    cx.simulate_input("!");
    f.paint(cx);
    cx.simulate_keystrokes("enter");
    f.paint(cx);
    assert_eq!(f.board(cx).lanes[0].cards[1].text, "Alpha!");
    f.click(cx, "actions-0-1");
    f.click(cx, "choice-Edit card");
    cx.simulate_input("?");
    f.paint(cx);
    cx.simulate_keystrokes("escape");
    f.paint(cx);
    assert_eq!(f.board(cx).lanes[0].cards[1].text, "Alpha!");
    assert_eq!(f.events.borrow().len(), 1);
    f.view.update(cx, |view, _| view.settings.new_line_trigger = NewLineTrigger::Enter);
    f.click(cx, "actions-0-1");
    f.click(cx, "choice-Edit card");
    cx.simulate_input("?");
    f.paint(cx);
    cx.simulate_keystrokes("shift-enter");
    f.paint(cx);
    assert_eq!(f.board(cx).lanes[0].cards[1].text, "Alpha!?");
    f.click(cx, "actions-0-1");
    f.click(cx, "choice-Edit card");
    cx.simulate_input(".");
    f.paint(cx);
    f.click(cx, "head-card");
    assert_eq!(f.board(cx).lanes[0].cards[1].text, "Alpha!?.");
}

#[gpui::test]
fn card_actions_and_host_requests(cx: &mut TestAppContext) {
    let (f, cx) = open(cx);
    let p = center(cx, "card-0-1");
    cx.simulate_mouse_down(p, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(p, MouseButton::Right, Modifiers::none());
    f.paint(cx);
    f.click(cx, "choice-Cancel");
    for choice in ["choice-Copy link to card", "choice-New note from card", "choice-Move to board…"] {
        f.click(cx, "actions-0-1");
        f.click(cx, choice);
    }
    assert_eq!(
        *f.events.borrow(),
        vec![KanbanEvent::CopyCardLink((0, 1)), KanbanEvent::NewNoteFromCard((0, 1)), KanbanEvent::MoveToBoard((0, 1))]
    );
    for choice in ["choice-Duplicate card", "choice-Delete card", "choice-Archive card"] {
        f.click(cx, "actions-0-1");
        f.click(cx, choice);
    }
    assert_eq!(f.board(cx).archive[0].text, "Alpha");
    assert_eq!(f.board(cx).lanes[0].cards.len(), 1);
    assert_eq!(f.events.borrow().len(), 6);
}
