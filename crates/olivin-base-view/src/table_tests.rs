use gpui::{
    Entity, Modifiers, MouseButton, MouseDownEvent, ScrollDelta, ScrollWheelEvent, TestAppContext, VisualTestContext,
    point, px,
};
use olivin_bases::expr::{LinkValue, Value};
use olivin_bases::model::View;
use olivin_bases::query::{Group, Summary};
use olivin_markdown::PropertyValue;

use crate::selection::{Cell, Selection};
use crate::tests::{center, events, open, paint, path, result, row};
use crate::{BaseMenu, BaseView, BaseViewEvent};

fn selection(base: &Entity<BaseView>, cx: &mut VisualTestContext) -> Option<Selection> {
    cx.update(|_, cx| base.read(cx).table.selection)
}

fn key(base: &Entity<BaseView>, cx: &mut VisualTestContext, keys: &str) {
    paint(base, cx);
    cx.simulate_keystrokes(keys);
}

fn click(base: &Entity<BaseView>, cx: &mut VisualTestContext, selector: &'static str, modifiers: Modifiers) {
    paint(base, cx);
    let at = center(cx, selector);
    cx.simulate_click(at, modifiers);
}

fn at(row: usize, col: usize) -> Cell {
    Cell { row, col }
}

fn text(s: &str) -> Value {
    Value::Text(s.to_owned())
}

fn plain_rows(count: usize) -> Vec<olivin_bases::query::Row> {
    (0..count).map(|i| row(&format!("{i}.md"), vec![text("Test"), Value::Number(12.), Value::Bool(false)])).collect()
}

#[gpui::test]
fn frame_builds_only_visible_rows_and_columns_and_header_stays(cx: &mut TestAppContext) {
    let properties = vec!["text"; 50];
    let (base, cx) = open(View::default(), result(&properties, plain_rows(10_000)), cx);
    assert!(cx.debug_bounds("base-row-0").is_some());
    assert_eq!(cx.update(|_, cx| base.read(cx).table.drawn.get()), (16, 6));
    assert!(cx.debug_bounds("base-row-9999").is_none());
    assert!(cx.debug_bounds("base-cell-0-5").is_some());
    let header = cx.debug_bounds("base-table-head");
    let position = center(cx, "base-row-1");
    cx.simulate_event(ScrollWheelEvent {
        position: point(px(450.), position.y),
        delta: ScrollDelta::Pixels(point(px(0.), px(-3000.))),
        ..Default::default()
    });
    paint(&base, cx);
    assert!(cx.debug_bounds("base-row-100").is_some());
    assert_eq!(cx.update(|_, cx| base.read(cx).table.drawn.get()), (16, 6));
    assert!(cx.debug_bounds("base-row-116").is_none());
    let position = point(px(450.), px(100.));
    cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(-1800.), px(0.))),
        ..Default::default()
    });
    paint(&base, cx);
    assert!(cx.debug_bounds("base-cell-100-10").is_some());
    assert_eq!(cx.update(|_, cx| base.read(cx).table.drawn.get()), (16, 6));
    assert!(cx.debug_bounds("base-head-10").is_some());
    assert_eq!(cx.debug_bounds("base-table-head"), header);
    let track = point(header.unwrap().right() - px(5.), px(350.));
    cx.simulate_mouse_move(track, None, Modifiers::none());
    paint(&base, cx);
    cx.simulate_click(track, Modifiers::none());
    paint(&base, cx);
    assert!(cx.debug_bounds("base-row-120").is_some(), "track click pages down");
}

#[gpui::test]
fn resize_groups_summary_and_menus(cx: &mut TestAppContext) {
    let mut view = View::default();
    view.set_option_text("rowHeight", "tall");
    let mut results = result(&["file.name", "score"], plain_rows(4));
    results.grouped = true;
    results.summaries = vec![None, Some(Summary { name: "Total".into(), value: Value::Number(48.) })];
    let group = results.groups.first_mut().unwrap();
    group.key = text("North");
    group.summaries = vec![None, Some(Summary { name: "Total".into(), value: Value::Number(24.) })];
    let rows = group.rows.split_off(2);
    results.groups.push(Group { key: Value::Null, rows, summaries: Vec::new() });
    let (base, cx) = open(view, results, cx);
    let log = events(&base, cx);
    assert_eq!(cx.debug_bounds("base-row-0").unwrap().size.height, px(72.));
    assert_eq!(cx.debug_bounds("base-group-0").unwrap().size.height, px(32.));
    assert!(cx.debug_bounds("base-group-1").is_some());
    let group_value = cx.debug_bounds("base-summary-value-24").unwrap();
    assert!(cx.debug_bounds("base-group-0").unwrap().contains(&group_value.center()));
    let summary = cx.debug_bounds("base-table-summary").unwrap();
    assert_eq!(summary.origin.y, px(470.));
    assert!(summary.contains(&center(cx, "base-summary-value-48")));
    click(&base, cx, "base-summary-1", Modifiers::none());
    let head = center(cx, "base-head-1");
    cx.simulate_mouse_down(head, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(head, MouseButton::Right, Modifiers::none());
    let grab = center(cx, "base-width-0");
    let drop = grab + point(px(75.), px(100.));
    cx.simulate_mouse_down(grab, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(drop, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(drop, MouseButton::Left, Modifiers::none());
    paint(&base, cx);
    assert_eq!(cx.debug_bounds("base-head-0").unwrap().size.width, px(255.));
    assert!(matches!(log.borrow().as_slice(), [
        BaseViewEvent::Menu { menu: BaseMenu::Summary(summary), .. },
        BaseViewEvent::Menu { menu: BaseMenu::Column(column), .. },
        BaseViewEvent::ViewChanged(view),
    ] if summary == "score" && column == "score" && view.option_numbers("columnSize") == Some(vec![("file.name".into(), 255.)])));
}

#[gpui::test]
fn paste_validates_typed_columns_and_clears_empty_fields(cx: &mut TestAppContext) {
    use olivin_bases::expr::DateValue;
    use olivin_vault::{Date, Moment};
    let date = Date { year: 2026, month: 8, day: 2 };
    let mut view = View::default();
    view.set_option_text("rowHeight", "extra-tall");
    let rows = vec![
        row(
            "A.md",
            vec![
                text("old"),
                Value::Bool(false),
                Value::list([text("old")]),
                Value::Date(DateValue::midnight(date)),
                Value::Date(DateValue::from_moment(Moment { date, hour: 1, minute: 2, second: 0 })),
            ],
        ),
        row("B.md", vec![Value::Null; 5]),
    ];
    let (base, cx) = open(view, result(&["title", "ready", "tags", "day", "start"], rows), cx);
    let log = events(&base, cx);
    click(&base, cx, "base-cell-0-0", Modifiers::none());
    cx.update(|_, cx| {
        cx.write_to_clipboard(gpui::ClipboardItem::new_string(
            "\ttrue\tα, , β\t2026-08-03\t2026-08-03T11:30\r\nnext\tbad\tfoo\tbad\tbad".into(),
        ))
    });
    key(&base, cx, "secondary-v");
    let values = log
        .borrow()
        .iter()
        .filter_map(|e| match e {
            BaseViewEvent::SetProperty { value, .. } => Some(value.clone()),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(
        values,
        [
            None,
            Some(PropertyValue::Checkbox(true)),
            Some(PropertyValue::List(vec!["α".into(), "β".into()])),
            Some(PropertyValue::Date("2026-08-03".into())),
            Some(PropertyValue::DateTime("2026-08-03T11:30".into())),
            Some(PropertyValue::Text("next".into())),
            Some(PropertyValue::List(vec!["foo".into()]))
        ]
    );
    key(&base, cx, "right right secondary-c");
    assert_eq!(cx.update(|_, cx| cx.read_from_clipboard().unwrap().text()).as_deref(), Some("old"));
}

#[gpui::test]
fn context_menu_replaces_an_unrelated_selection(cx: &mut TestAppContext) {
    let (base, cx) =
        open(View::default(), result(&["title"], vec![row("A.md", vec![text("A")]), row("B.md", vec![text("B")])]), cx);
    let log = events(&base, cx);
    click(&base, cx, "base-cell-0-0", Modifiers::none());
    let position = center(cx, "base-cell-1-0");
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    paint(&base, cx);
    key(&base, cx, "tab q secondary-q");
    assert_eq!(selection(&base, cx).unwrap().head, at(1, 0));
    assert!(
        matches!(log.borrow().as_slice(),[BaseViewEvent::Menu{menu:BaseMenu::Files(files),..}] if files==&[path("B.md")])
    );
}

#[gpui::test]
fn selection_shortcuts(cx: &mut TestAppContext) {
    let mut results = result(&["note.name", "score", "ready"], plain_rows(42));
    results.grouped = true;
    let rows = results.groups.first_mut().unwrap().rows.split_off(40);
    results.groups.push(Group { key: text("B"), rows, summaries: Vec::new() });
    let (base, cx) = open(View::default(), results, cx);
    click(&base, cx, "base-cell-1-0", Modifiers::none());
    assert_eq!(selection(&base, cx), Some(Selection { anchor: at(1, 0), head: at(1, 0) }));
    click(&base, cx, "base-cell-2-2", Modifiers { shift: true, ..Modifiers::none() });
    assert_eq!(selection(&base, cx), Some(Selection { anchor: at(1, 0), head: at(2, 2) }));
    for (keys, row, col) in [
        ("left", 2, 1),
        ("up", 1, 1),
        ("right", 1, 2),
        ("down", 2, 2),
        ("tab", 3, 0),
        ("shift-tab", 2, 2),
        ("home", 2, 0),
        ("end", 2, 2),
        ("pagedown", 17, 2),
        ("pageup", 2, 2),
    ] {
        key(&base, cx, keys);
        assert_eq!(selection(&base, cx), Some(Selection { anchor: at(row, col), head: at(row, col) }), "{keys}");
    }
    key(&base, cx, "shift-left");
    assert_eq!(selection(&base, cx), Some(Selection { anchor: at(2, 2), head: at(2, 1) }));
    key(&base, cx, "secondary-a");
    assert_eq!(selection(&base, cx), Some(Selection { anchor: at(0, 0), head: at(39, 2) }));
    key(&base, cx, "escape");
    assert_eq!(selection(&base, cx), None);
}

#[gpui::test]
fn a_reverse_range_copies_the_refreshed_cells_in_reading_order(cx: &mut TestAppContext) {
    let columns = ["title", "points"];
    let (base, cx) = open(View::default(), result(&columns, plain_rows(3)), cx);
    click(&base, cx, "base-cell-1-1", Modifiers::none());
    click(&base, cx, "base-cell-0-0", Modifiers::shift());
    let rows = vec![row("A.md", vec![text("雪"), Value::Number(7.)]), row("B.md", vec![text("ö"), Value::Number(8.)])];
    base.update(cx, |v, cx| v.set(View::default(), result(&columns, rows), cx));
    paint(&base, cx);
    key(&base, cx, "secondary-c");
    assert_eq!(
        cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text())).as_deref(),
        Some("雪\t7\nö\t8")
    );
    key(&base, cx, "shift-right");
    assert_eq!(selection(&base, cx), Some(Selection { anchor: at(1, 1), head: at(0, 1) }));
}

#[gpui::test]
fn removing_either_range_endpoint_cancels_destructive_keys(cx: &mut TestAppContext) {
    let columns = ["title", "points"];
    let (base, cx) = open(View::default(), result(&columns, plain_rows(2)), cx);
    let log = events(&base, cx);
    for (anchor, head, refreshed) in [
        ("base-cell-1-1", "base-cell-0-0", result(&columns, plain_rows(1))),
        ("base-cell-0-0", "base-cell-1-1", result(&["title"], plain_rows(2))),
        ("base-cell-0-0", "base-cell-0-0", result(&columns, Vec::new())),
    ] {
        base.update(cx, |v, cx| v.set(View::default(), result(&columns, plain_rows(2)), cx));
        click(&base, cx, anchor, Modifiers::none());
        click(&base, cx, head, Modifiers::shift());
        assert!(selection(&base, cx).is_some());
        base.update(cx, |v, cx| v.set(View::default(), refreshed, cx));
        paint(&base, cx);
        assert_eq!(selection(&base, cx), None);
        key(&base, cx, "backspace");
        assert!(log.borrow().is_empty());
    }
}

#[gpui::test]
fn edits_only_note_properties_and_keeps_invalid_input(cx: &mut TestAppContext) {
    let (base, cx) = open(
        View::default(),
        result(
            &["note.label", "score", "ready", "file.name", "formula.answer"],
            vec![
                row("A.md", vec![text("Alpha"), Value::Number(12.), Value::Bool(false), text("A"), Value::Number(5.)]),
                row("B.md", vec![Value::Null, Value::Null, Value::Null, text("B"), Value::Number(8.)]),
            ],
        ),
        cx,
    );
    let log = events(&base, cx);
    click(&base, cx, "base-cell-0-2", Modifiers::none());
    key(&base, cx, "enter");
    click(&base, cx, "base-cell-0-0", Modifiers::none());
    key(&base, cx, "enter secondary-a");
    cx.simulate_input("Bravo");
    key(&base, cx, "enter");
    click(&base, cx, "base-cell-1-1", Modifiers::none());
    key(&base, cx, "enter");
    paint(&base, cx);
    cx.simulate_input("x");
    key(&base, cx, "enter");
    paint(&base, cx);
    assert!(cx.debug_bounds("base-cell-error").is_some());
    key(&base, cx, "secondary-a");
    cx.simulate_input("1.5");
    key(&base, cx, "enter");
    assert_eq!(log.borrow().len(), 3);
    click(&base, cx, "base-cell-0-3", Modifiers::none());
    key(&base, cx, "enter backspace");
    click(&base, cx, "base-cell-0-4", Modifiers::none());
    key(&base, cx, "enter backspace");
    assert!(cx.update(|_, cx| base.read(cx).table.edit.is_none()));
    let position = center(cx, "base-cell-0-0");
    cx.simulate_event(MouseDownEvent {
        position,
        modifiers: Modifiers::none(),
        button: MouseButton::Left,
        click_count: 2,
        first_mouse: false,
    });
    paint(&base, cx);
    assert!(cx.debug_bounds("base-cell-editor").is_some());
    key(&base, cx, "escape");
    assert!(cx.update(|_, cx| base.read(cx).table.edit.is_none()));
    assert!(
        matches!(log.borrow().as_slice(), [
        BaseViewEvent::SetProperty { path: a, key: ready, value: Some(PropertyValue::Checkbox(true)) },
        BaseViewEvent::SetProperty { path: b, key: label, value: Some(PropertyValue::Text(bravo)) },
        BaseViewEvent::SetProperty { path: c, key: score, value: Some(PropertyValue::Number(n)) },
    ] if a == &path("A.md") && b == a && c == &path("B.md") && ready == "ready" && label == "label" && bravo == "Bravo" && score == "score" && *n == 1.5),
        "{:?}",
        log.borrow()
    );
}

#[gpui::test]
fn copy_paste_backspace_and_files_menu(cx: &mut TestAppContext) {
    let rows = vec![
        row("A.md", vec![text("one"), Value::Number(2.)]),
        row("B.md", vec![text("two"), Value::Number(3.)]),
        row("C.md", vec![Value::Null, Value::Null]),
        row("D.md", vec![Value::Null, Value::Null]),
    ];
    let (base, cx) = open(View::default(), result(&["title", "points"], rows), cx);
    let log = events(&base, cx);
    click(&base, cx, "base-cell-0-0", Modifiers::none());
    click(&base, cx, "base-cell-1-1", Modifiers { shift: true, ..Modifiers::none() });
    let position = center(cx, "base-cell-0-1");
    cx.simulate_mouse_down(position, MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(position, MouseButton::Right, Modifiers::none());
    key(&base, cx, "secondary-c backspace");
    cx.update(|_, app| {
        assert_eq!(app.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some("one\t2\ntwo\t3"))
    });
    click(&base, cx, "base-cell-2-0", Modifiers::none());
    key(&base, cx, "secondary-v");
    let log = log.borrow();
    assert!(
        matches!(log.first(), Some(BaseViewEvent::Menu { menu: BaseMenu::Files(paths), .. }) if paths == &[path("A.md"), path("B.md")])
    );
    assert_eq!(log.len(), 9);
    assert!(log.iter().skip(1).take(4).all(|event| matches!(event, BaseViewEvent::SetProperty { value: None, .. })));
    for (event, (note, name, expected)) in log.iter().skip(5).zip([
        ("C.md", "title", PropertyValue::Text("one".into())),
        ("C.md", "points", PropertyValue::Number(2.)),
        ("D.md", "title", PropertyValue::Text("two".into())),
        ("D.md", "points", PropertyValue::Number(3.)),
    ]) {
        assert!(matches!(event, BaseViewEvent::SetProperty { path: source, key, value: Some(value) }
            if source == &path(note) && key == name && value == &expected));
    }
}

#[gpui::test]
fn paste_ending_in_a_line_break_leaves_the_next_row_alone(cx: &mut TestAppContext) {
    let rows = vec![row("A.md", vec![text("a")]), row("B.md", vec![text("b")]), row("C.md", vec![text("precious")])];
    let (base, cx) = open(View::default(), result(&["title"], rows), cx);
    let log = events(&base, cx);
    click(&base, cx, "base-cell-0-0", Modifiers::none());
    cx.update(|_, cx| cx.write_to_clipboard(gpui::ClipboardItem::new_string("one\n\r\n".into())));
    key(&base, cx, "secondary-v");
    let written = log
        .borrow()
        .iter()
        .filter_map(|e| match e {
            BaseViewEvent::SetProperty { path, value, .. } => Some((path.as_str().to_owned(), value.clone())),
            _ => None,
        })
        .collect::<Vec<_>>();
    assert_eq!(written, [("A.md".to_owned(), Some(PropertyValue::Text("one".into()))), ("B.md".to_owned(), None)]);
}

#[gpui::test]
fn the_field_of_a_link_holds_the_whole_link(cx: &mut TestAppContext) {
    let link = Value::Link(LinkValue {
        target: "Plans/Alpha".into(),
        heading: None,
        path: Some(path("Plans/Alpha.md")),
        display: Some(std::sync::Arc::new(text("Alpha"))),
    });
    let (base, cx) = open(View::default(), result(&["plan"], vec![row("A.md", vec![link])]), cx);
    let log = events(&base, cx);
    click(&base, cx, "base-cell-0-0", Modifiers::none());
    key(&base, cx, "enter");
    let field = cx.update(|_, cx| base.read(cx).table.edit.as_ref().map(|edit| edit.field.read(cx).text().to_owned()));
    assert_eq!(field.as_deref(), Some("[[Plans/Alpha|Alpha]]"));
    key(&base, cx, "enter");
    assert!(cx.update(|_, cx| base.read(cx).table.edit.is_none()));
    assert!(log.borrow().is_empty(), "nothing was changed, so nothing is written");
}

#[gpui::test]
fn a_copied_link_is_pasted_as_a_link(cx: &mut TestAppContext) {
    let link =
        |target: &str| Value::Link(LinkValue { target: target.into(), heading: None, path: None, display: None });
    let rows =
        vec![row("A.md", vec![link("Plan")]), row("B.md", vec![Value::List(vec![link("One"), link("Two")].into())])];
    let (base, cx) = open(View::default(), result(&["plan"], rows), cx);
    click(&base, cx, "base-cell-0-0", Modifiers::none());
    click(&base, cx, "base-cell-1-0", Modifiers { shift: true, ..Modifiers::none() });
    key(&base, cx, "secondary-c");
    let copied = cx.update(|_, app| app.read_from_clipboard().and_then(|item| item.text()));
    assert_eq!(copied.as_deref(), Some("[[Plan]]\n[[One]], [[Two]]"));
}
