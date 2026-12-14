use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualTestContext, point, px};
use olivin_bases::expr::Value;
use olivin_bases::model::{Direction, Sort, View};
use olivin_bases::query::{Group, ViewResult};
use olivin_markdown::PropertyValue;

use crate::tests::{center, events, open, paint, path, result, row};
use crate::{BaseViewEvent, NotePlace};

fn board(group_by: &str, groups: Vec<Group>) -> (View, ViewResult) {
    let mut view = View {
        kind: Some("kanban".into()),
        group_by: Some(Sort { property: group_by.into(), direction: Direction::Asc }),
        ..View::default()
    };
    view.set_option_number("columnWidth", 220.);
    let result = ViewResult { grouped: true, groups, ..result(&["title"], Vec::new()) };
    (view, result)
}

fn group(key: Value, files: &[&str]) -> Group {
    Group {
        key,
        rows: files.iter().map(|name| row(name, vec![Value::Text((*name).into())])).collect(),
        summaries: Vec::new(),
    }
}

fn start_drag(cx: &mut VisualTestContext, from: Point<Pixels>, to: Point<Pixels>) {
    let mods = Modifiers::none();
    cx.simulate_mouse_move(from, None, mods);
    cx.simulate_mouse_down(from, MouseButton::Left, mods);
    cx.simulate_mouse_move(point(from.x + px(12.), from.y + px(3.)), MouseButton::Left, mods);
    cx.simulate_mouse_move(to, MouseButton::Left, mods);
}

fn finish_drag(cx: &mut VisualTestContext, to: Point<Pixels>) {
    cx.simulate_mouse_up(to, MouseButton::Left, Modifiers::none());
}

#[gpui::test]
fn board_moves_notes_reorders_headings_and_creates_notes(cx: &mut TestAppContext) {
    let (view, result) = board(
        "note.score",
        vec![
            group(Value::Number(12.), &["First.md", "Illustration.png"]),
            group(Value::Null, &[]),
            group(Value::Number(2.), &["Last.md"]),
        ],
    );
    let (base, cx) = open(view, result, cx);
    let log = events(&base, cx);
    let first = cx.debug_bounds("base-kanban-head:0:12").unwrap();
    let middle = cx.debug_bounds("base-kanban-head:1:None").unwrap();
    let last = cx.debug_bounds("base-kanban-head:2:2").unwrap();
    assert!(first.right() < middle.left() && middle.right() < last.left());
    assert_eq!(cx.debug_bounds("base-kanban-column:0").unwrap().size.width, px(220.));

    let from = center(cx, "base-card:First.md");
    let to = center(cx, "base-kanban-column:2");
    start_drag(cx, from, to);
    assert!(cx.update(|_, cx| cx.has_active_drag()));
    paint(&base, cx);
    assert!(cx.debug_bounds("base-kanban-drop-card").is_some());
    finish_drag(cx, to);
    assert!(
        matches!(log.borrow().as_slice(), [BaseViewEvent::SetProperty { path: file, key, value: Some(PropertyValue::Number(n)) }] if file == &path("First.md") && key == "score" && *n == 2.),
        "{:?}",
        log.borrow()
    );

    paint(&base, cx);
    let from = center(cx, "base-card:Illustration.png");
    start_drag(cx, from, to);
    assert!(!cx.update(|_, cx| cx.has_active_drag()));
    finish_drag(cx, to);
    assert_eq!(log.borrow().len(), 1);

    paint(&base, cx);
    let from = center(cx, "base-card:First.md");
    start_drag(cx, from, to);
    cx.simulate_keystrokes("escape");
    assert!(!cx.update(|_, cx| cx.has_active_drag()));
    finish_drag(cx, to);
    assert_eq!(log.borrow().len(), 1);

    paint(&base, cx);
    let to = point(last.right() - px(2.), last.center().y);
    start_drag(cx, first.center(), to);
    paint(&base, cx);
    assert!(cx.debug_bounds("base-kanban-drop-head").is_some());
    finish_drag(cx, to);
    assert!(
        matches!(log.borrow().get(1), Some(BaseViewEvent::ViewChanged(view)) if view.group_order == Some(vec![None, Some("2".into()), Some("12".into())]))
    );

    paint(&base, cx);
    let add = center(cx, "base-kanban-add:0");
    cx.simulate_click(add, Modifiers::none());
    let new = center(cx, "base-kanban-new:1");
    cx.simulate_click(new, Modifiers::none());
    assert!(
        matches!(&log.borrow()[2..], [
        BaseViewEvent::NewNote { properties: filled, place: NotePlace::Host },
        BaseViewEvent::NewNote { properties: empty, place: NotePlace::Host },
    ] if filled == &[("score".into(), PropertyValue::Number(12.))] && empty.is_empty()),
        "{:?}",
        log.borrow()
    );
}

#[gpui::test]
fn board_moves_files_between_folders_and_creates_notes_there(cx: &mut TestAppContext) {
    let (view, result) = board(
        "file.folder",
        vec![
            group(Value::Text(String::new()), &["Sketch.png"]),
            group(Value::Text("Drawings".into()), &["Drawings/Layout.md"]),
        ],
    );
    let (base, cx) = open(view, result, cx);
    let log = events(&base, cx);
    assert!(cx.debug_bounds("base-kanban-head:0:None").is_some());
    for (card, column) in
        [("base-card:Sketch.png", "base-kanban-column:1"), ("base-card:Drawings/Layout.md", "base-kanban-column:0")]
    {
        paint(&base, cx);
        let from = center(cx, card);
        let to = center(cx, column);
        start_drag(cx, from, to);
        finish_drag(cx, to);
    }
    let add = center(cx, "base-kanban-add:1");
    cx.simulate_click(add, Modifiers::none());
    let new = center(cx, "base-kanban-new:0");
    cx.simulate_click(new, Modifiers::none());
    assert!(
        matches!(log.borrow().as_slice(), [
        BaseViewEvent::MoveFile { path: sketch, folder: Some(drawing) },
        BaseViewEvent::MoveFile { path: layout, folder: None },
        BaseViewEvent::NewNote { properties: child, place: NotePlace::Folder(Some(child_dir)) },
        BaseViewEvent::NewNote { properties: root, place: NotePlace::Folder(None) },
    ] if sketch == &path("Sketch.png") && layout == &path("Drawings/Layout.md") && drawing == &path("Drawings") && child_dir == drawing && child.is_empty() && root.is_empty()),
        "{:?}",
        log.borrow()
    );
}

#[gpui::test]
fn dropping_before_first_heading_preserves_list_link_targets(cx: &mut TestAppContext) {
    use olivin_bases::expr::{LinkValue, UrlValue};
    let links = Value::list([
        Value::Link(LinkValue {
            target: "Plan".into(),
            heading: Some("Next".into()),
            display: Some(Value::Text("Go".into()).into()),
            path: None,
        }),
        Value::Url(UrlValue { address: "https://example.org".into(), display: None }),
    ]);
    let (view, result) = board("tags", vec![group(Value::Null, &["A.md"]), group(links, &[])]);
    let (base, cx) = open(view, result, cx);
    let log = events(&base, cx);
    let add = center(cx, "base-kanban-add:1");
    cx.simulate_click(add, Modifiers::none());
    paint(&base, cx);
    assert!(
        matches!(log.borrow().first(),Some(BaseViewEvent::NewNote{properties,..}) if properties==&[("tags".into(),PropertyValue::List(vec!["[[Plan#Next|Go]]".into(),"https://example.org".into()]))])
    );
    let first = cx.debug_bounds("base-kanban-head:0:None").unwrap();
    let from = point(center(cx, "base-kanban-column:1").x, first.center().y);
    let to = point(first.left() + px(4.), first.center().y);
    start_drag(cx, from, to);
    paint(&base, cx);
    assert!(cx.debug_bounds("base-kanban-drop-head").unwrap().left() < first.center().x);
    finish_drag(cx, to);
    assert!(
        matches!(log.borrow().last(),Some(BaseViewEvent::ViewChanged(view)) if view.group_order.as_ref().unwrap().last()==Some(&None))
    );
}

#[gpui::test]
fn refreshing_the_board_during_a_drag_does_not_move_the_replacement(cx: &mut TestAppContext) {
    let rows = |file: &str| board("note.score", vec![group(Value::Null, &[file]), group(Value::Number(1.), &[])]);
    let (view, result) = rows("A.md");
    let (base, cx) = open(view, result, cx);
    let log = events(&base, cx);
    let from = center(cx, "base-card:A.md");
    let to = center(cx, "base-kanban-column:1");
    start_drag(cx, from, to);
    assert!(cx.update(|_, cx| cx.has_active_drag()));
    let (view, result) = rows("B.md");
    base.update(cx, |v, cx| v.set(view, result, cx));
    paint(&base, cx);
    finish_drag(cx, to);
    assert!(cx.debug_bounds("base-card:B.md").is_some());
    assert!(log.borrow().is_empty());
}

#[gpui::test]
fn folder_creation_distinguishes_root_from_invalid_keys(cx: &mut TestAppContext) {
    let (view, result) = board("file.folder", vec![group(Value::Null, &["A.md"]), group(Value::Bool(true), &[])]);
    let (base, cx) = open(view, result, cx);
    let log = events(&base, cx);
    for id in ["base-kanban-add:0", "base-kanban-add:1"] {
        let at = center(cx, id);
        cx.simulate_click(at, Modifiers::none());
        paint(&base, cx);
    }
    let from = center(cx, "base-card:A.md");
    let outside = point(px(-5.), from.y);
    start_drag(cx, from, outside);
    paint(&base, cx);
    finish_drag(cx, outside);
    assert!(matches!(log.borrow().as_slice(), [BaseViewEvent::NewNote { place: NotePlace::Folder(None), .. }]));
}

#[gpui::test]
fn formula_groups_are_read_only(cx: &mut TestAppContext) {
    let (view, result) =
        board("formula.owner", vec![group(Value::Text("Bench".into()), &["Clay.md"]), group(Value::Null, &[])]);
    let (base, cx) = open(view, result, cx);
    let log = events(&base, cx);
    assert!(cx.debug_bounds("base-kanban-add:0").is_none());
    assert!(cx.debug_bounds("base-kanban-new:0").is_none());
    let to = center(cx, "base-kanban-column:1");
    for source in ["base-card:Clay.md", "base-kanban-head:0:Bench"] {
        let from = center(cx, source);
        start_drag(cx, from, to);
        assert!(!cx.update(|_, cx| cx.has_active_drag()));
        finish_drag(cx, to);
    }
    assert!(log.borrow().is_empty(), "{:?}", log.borrow());
}

#[gpui::test]
fn frame_builds_only_visible_cards(cx: &mut TestAppContext) {
    let files: Vec<String> = (0..10_000).map(|i| format!("{i}.md")).collect();
    let files: Vec<&str> = files.iter().map(String::as_str).collect();
    let (view, result) = board("note.score", vec![group(Value::Number(1.), &files)]);
    let (base, cx) = open(view, result, cx);
    assert!(cx.debug_bounds("base-card:0.md").is_some());
    assert!(cx.debug_bounds("base-card:9999.md").is_none());
    assert!(cx.update(|_, cx| base.read(cx).board.drawn.get()) < 60);
}
