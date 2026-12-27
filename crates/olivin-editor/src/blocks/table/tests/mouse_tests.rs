//! What the mouse does with a table, in a headless window: the handles, the drags
//! (each one also ended by `escape`), the buttons "+", a block of cells, the width
//! of a column, and the rows of the menu.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{ClipboardItem, MouseButton, MouseDownEvent, MouseUpEvent};

use super::super::mouse::{GAP, HANDLE, PLUS, Selection, Shape, Whole, shapes};
use super::*;
use crate::EditorEvent;

const LEFT: MouseButton = MouseButton::Left;

fn table_shape(view: &Entity<Editor>, cx: &mut TestAppContext) -> Shape {
    view.read_with(cx, |view, _| shapes(view)).into_iter().next().expect("a table on screen")
}

fn column_handle(shape: &Shape, column: usize) -> Point<Pixels> {
    let x = (shape.lefts[column] + shape.lefts[column + 1]) / 2.;
    point(shape.origin.x + x, shape.origin.y - GAP - HANDLE / 2.)
}

fn row_handle(shape: &Shape, row: usize) -> Point<Pixels> {
    let y = (shape.tops[row] + shape.tops[row + 1]) / 2.;
    point(shape.origin.x - GAP - HANDLE / 2., shape.origin.y + y)
}

fn cell_at(shape: &Shape, row: usize, column: usize) -> Point<Pixels> {
    let x = (shape.lefts[column] + shape.lefts[column + 1]) / 2.;
    let y = (shape.tops[row] + shape.tops[row + 1]) / 2.;
    point(shape.origin.x + x, shape.origin.y + y)
}

fn plus_row(shape: &Shape) -> Point<Pixels> {
    point(shape.origin.x + shape.width() / 2., shape.origin.y + shape.height() + GAP + PLUS / 2.)
}

fn plus_column(shape: &Shape) -> Point<Pixels> {
    point(shape.origin.x + shape.width() + GAP + PLUS / 2., shape.origin.y + shape.height() / 2.)
}

/// The line between a column and the next one, at the height of the first body row.
fn border(shape: &Shape, column: usize) -> Point<Pixels> {
    point(shape.origin.x + shape.lefts[column + 1], shape.origin.y + (shape.tops[1] + shape.tops[2]) / 2.)
}

fn down(view: &Entity<Editor>, cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_down(at, LEFT, Modifiers::none());
    paint(view, cx);
}

fn drag_to(view: &Entity<Editor>, cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_move(at, Some(LEFT), Modifiers::none());
    paint(view, cx);
}

fn up(view: &Entity<Editor>, cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_mouse_up(at, LEFT, Modifiers::none());
    paint(view, cx);
}

fn click(view: &Entity<Editor>, cx: &mut VisualTestContext, at: Point<Pixels>) {
    down(view, cx, at);
    up(view, cx, at);
}

fn selection(view: &Entity<Editor>, cx: &mut TestAppContext) -> Option<Selection> {
    view.read_with(cx, |view, _| view.state.borrow().table.selection())
}

fn dragging(view: &Entity<Editor>, cx: &mut TestAppContext) -> bool {
    view.read_with(cx, |view, _| view.state.borrow().table.dragging())
}

fn clipboard(cx: &mut VisualTestContext) -> Option<String> {
    cx.update(|_, app| app.read_from_clipboard()).and_then(|item| item.text())
}

fn log(view: &Entity<Editor>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<EditorEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|app| {
        app.subscribe(view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    log
}

fn widths_told(log: &Rc<RefCell<Vec<EditorEvent>>>) -> Vec<Vec<TableWidths>> {
    log.borrow()
        .iter()
        .filter_map(|event| match event {
            EditorEvent::TableWidths(widths) => Some(widths.clone()),
            _ => None,
        })
        .collect()
}

fn open_table<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    let (view, cx) = open(source, cx);
    focus(&view, cx);
    (view, cx)
}

#[gpui::test]
fn the_pointer_over_a_table_shows_its_handles(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let shape = table_shape(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.state.borrow().table.hovered()), None);
    cx.simulate_mouse_move(cell_at(&shape, 1, 0), None, Modifiers::none());
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.state.borrow().table.hovered()), Some(0));
    cx.simulate_mouse_move(point(px(5.), px(590.)), None, Modifiers::none());
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.state.borrow().table.hovered()), None);
}

#[gpui::test]
fn a_click_on_the_handle_of_a_column_selects_it_and_delete_empties_it(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let shape = table_shape(&view, cx);
    let at = column_handle(&shape, 1);
    click(&view, cx, at);
    assert_eq!(selection(&view, cx), Some(Selection { index: 0, rows: 0..3, columns: 1..2, whole: Whole::Columns }));
    press(&view, cx, "delete");
    assert_eq!(text(&view, cx), "| a |  |\n| --- | :---: |\n| 1 |  |\n| 3 |  |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);
}

#[gpui::test]
fn a_click_on_the_handle_of_a_row_selects_it_and_escape_lets_go(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let shape = table_shape(&view, cx);
    let at = row_handle(&shape, 2);
    click(&view, cx, at);
    assert_eq!(selection(&view, cx), Some(Selection { index: 0, rows: 2..3, columns: 0..2, whole: Whole::Rows }));
    press(&view, cx, "escape");
    assert_eq!(selection(&view, cx), None);
    assert_eq!(text(&view, cx), TABLE);
}

#[gpui::test]
fn a_row_selected_by_its_handle_is_copied_cut_and_pasted_as_a_table(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let shape = table_shape(&view, cx);
    let at = row_handle(&shape, 1);
    click(&view, cx, at);
    press(&view, cx, "secondary-c");
    assert_eq!(clipboard(cx).as_deref(), Some("| 1 | 2 |\n| --- | :---: |"));
    assert_eq!(text(&view, cx), TABLE);
    press(&view, cx, "secondary-x");
    assert_eq!(text(&view, cx), "| a | b |\n| --- | :---: |\n| 3 | 4 |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);
}

#[gpui::test]
fn a_drag_of_a_row_handle_moves_the_row_and_escape_cancels_it(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let shape = table_shape(&view, cx);
    let (from, to) = (row_handle(&shape, 1), point(row_handle(&shape, 1).x, shape.origin.y + shape.tops[3] - px(1.)));
    down(&view, cx, from);
    drag_to(&view, cx, to);
    assert!(dragging(&view, cx));
    press(&view, cx, "escape");
    assert!(!dragging(&view, cx));
    up(&view, cx, to);
    assert_eq!(text(&view, cx), TABLE);
    assert_eq!(selection(&view, cx), None);

    down(&view, cx, from);
    drag_to(&view, cx, to);
    up(&view, cx, to);
    assert_eq!(text(&view, cx), "| a | b |\n| --- | :---: |\n| 3 | 4 |\n| 1 | 2 |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);
}

#[gpui::test]
fn a_drag_of_a_column_handle_moves_the_column_with_its_alignment(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let shape = table_shape(&view, cx);
    let from = column_handle(&shape, 0);
    let to = point(shape.origin.x + shape.lefts[2] - px(1.), from.y);
    down(&view, cx, from);
    drag_to(&view, cx, to);
    assert!(dragging(&view, cx));
    press(&view, cx, "escape");
    up(&view, cx, to);
    assert_eq!(text(&view, cx), TABLE);

    down(&view, cx, from);
    drag_to(&view, cx, to);
    up(&view, cx, to);
    assert_eq!(text(&view, cx), "| b | a |\n| :---: | --- |\n| 2 | 1 |\n| 4 | 3 |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);
}

#[gpui::test]
fn a_drag_that_ends_where_it_began_changes_nothing(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let shape = table_shape(&view, cx);
    let from = row_handle(&shape, 1);
    let beside = point(from.x, shape.origin.y + shape.tops[2] - px(1.));
    down(&view, cx, from);
    drag_to(&view, cx, beside);
    up(&view, cx, beside);
    // The place under the row it came from is no move.
    assert_eq!(text(&view, cx), TABLE);
}

#[gpui::test]
fn the_button_at_the_foot_adds_a_row_and_a_drag_of_it_adds_or_takes_away_many(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let shape = table_shape(&view, cx);
    click(&view, cx, plus_row(&shape));
    assert_eq!(text(&view, cx), "| a | b |\n| --- | :---: |\n| 1 | 2 |\n| 3 | 4 |\n|  |  |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);

    let shape = table_shape(&view, cx);
    let step = shape.tops[3] - shape.tops[2];
    let from = plus_row(&shape);
    let to = point(from.x, from.y + step * 2.);
    down(&view, cx, from);
    drag_to(&view, cx, to);
    press(&view, cx, "escape");
    up(&view, cx, to);
    assert_eq!(text(&view, cx), TABLE);
    down(&view, cx, from);
    drag_to(&view, cx, to);
    up(&view, cx, to);
    assert_eq!(text(&view, cx).lines().count(), 6);
    assert_eq!(text(&view, cx).lines().last(), Some("|  |  |"));
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);

    // Empty rows go again when the button is dragged back; a row with text stays.
    let source = "| a | b |\n| --- | --- |\n| 1 | 2 |\n|  |  |\n|  |  |";
    view.update(cx, |view, cx| view.set_text(source.to_owned(), cx));
    paint(&view, cx);
    let shape = table_shape(&view, cx);
    let step = shape.tops[2] - shape.tops[1];
    let from = plus_row(&shape);
    let to = point(from.x, from.y - step * 5.);
    down(&view, cx, from);
    drag_to(&view, cx, to);
    up(&view, cx, to);
    assert_eq!(text(&view, cx), "| a | b |\n| --- | --- |\n| 1 | 2 |");
}

#[gpui::test]
fn the_button_at_the_right_edge_adds_columns(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let shape = table_shape(&view, cx);
    click(&view, cx, plus_column(&shape));
    assert_eq!(text(&view, cx), "| a | b |  |\n| --- | :---: | --- |\n| 1 | 2 |  |\n| 3 | 4 |  |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);

    let shape = table_shape(&view, cx);
    let step = shape.lefts[2] - shape.lefts[1];
    let from = plus_column(&shape);
    let to = point(from.x + step * 2., from.y);
    down(&view, cx, from);
    drag_to(&view, cx, to);
    press(&view, cx, "escape");
    up(&view, cx, to);
    assert_eq!(text(&view, cx), TABLE);
    down(&view, cx, from);
    drag_to(&view, cx, to);
    up(&view, cx, to);
    assert_eq!(text(&view, cx).lines().next(), Some("| a | b |  |  |"));
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);
}

#[gpui::test]
fn a_drag_over_cells_selects_a_block_for_copy_cut_paste_and_delete(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let shape = table_shape(&view, cx);
    let (from, to) = (cell_at(&shape, 1, 0), cell_at(&shape, 2, 1));
    down(&view, cx, from);
    drag_to(&view, cx, to);
    assert_eq!(selection(&view, cx), Some(Selection { index: 0, rows: 1..3, columns: 0..2, whole: Whole::Block }));
    press(&view, cx, "escape");
    assert_eq!(selection(&view, cx), None);
    assert!(!dragging(&view, cx));
    up(&view, cx, to);
    assert_eq!(text(&view, cx), TABLE);

    down(&view, cx, from);
    drag_to(&view, cx, to);
    up(&view, cx, to);
    press(&view, cx, "secondary-c");
    assert_eq!(clipboard(cx).as_deref(), Some("| 1 | 2 |\n| --- | :---: |\n| 3 | 4 |"));
    press(&view, cx, "secondary-x");
    assert_eq!(text(&view, cx), "| a | b |\n| --- | :---: |\n|  |  |\n|  |  |");
    // The block goes back where the selection began.
    press(&view, cx, "secondary-v");
    assert_eq!(text(&view, cx), "| a | b |\n| --- | :---: |\n| 1 | 2 |\n| 3 | 4 |");
    press(&view, cx, "secondary-z");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);

    // `delete` empties the cells of the block, `backspace` too.
    let from = cell_at(&shape, 1, 1);
    let to = cell_at(&shape, 2, 1);
    down(&view, cx, from);
    drag_to(&view, cx, to);
    up(&view, cx, to);
    press(&view, cx, "backspace");
    assert_eq!(text(&view, cx), "| a | b |\n| --- | :---: |\n| 1 |  |\n| 3 |  |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);
}

#[gpui::test]
fn text_with_tabs_fills_the_cells_from_the_caret_and_adds_what_it_needs(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("x\ty\tz\np\tq\tr".to_owned())));
    let start = view.read_with(cx, |view, _| {
        let note = view.buffer.text();
        let syntax = olivin_markdown::syntax::syntax(note);
        table_source::read(&syntax, 0).and_then(|source| source.cell(1, 0).map(|cell| cell.start))
    });
    move_caret(&view, cx, start.expect("a cell"));
    press(&view, cx, "secondary-v");
    assert_eq!(text(&view, cx), "| a | b |  |\n| --- | :---: | --- |\n| x | y | z |\n| p | q | r |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);

    // A table on the clipboard goes in as cells, a text of Japanese and umlauts too.
    cx.update(|_, app| app.write_to_clipboard(ClipboardItem::new_string("日本\tä\n".to_owned())));
    move_caret(&view, cx, start.expect("a cell"));
    press(&view, cx, "secondary-v");
    assert_eq!(text(&view, cx), "| a | b |\n| --- | :---: |\n| 日本 | ä |\n| 3 | 4 |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);
}

#[gpui::test]
fn a_drag_of_the_line_between_two_columns_sets_the_width_of_the_left_one(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let told = log(&view, cx);
    let before = table_shape(&view, cx);
    let wide = before.lefts[1] - before.lefts[0] - px(1.);
    let from = border(&before, 0);
    let to = point(from.x + px(40.), from.y);
    down(&view, cx, from);
    drag_to(&view, cx, to);
    let during = table_shape(&view, cx);
    assert!((during.lefts[1] - during.lefts[0] - px(1.) - (wide + px(40.))).abs() < px(0.5));
    press(&view, cx, "escape");
    up(&view, cx, to);
    // `escape` gives back the width and tells nobody.
    let after = table_shape(&view, cx);
    assert!((after.lefts[1] - after.lefts[0] - px(1.) - wide).abs() < px(0.5));
    assert!(widths_told(&told).is_empty());
    assert_eq!(text(&view, cx), TABLE);

    down(&view, cx, from);
    drag_to(&view, cx, to);
    up(&view, cx, to);
    let told_now = widths_told(&told);
    let [kept] = told_now.as_slice() else { panic!("one answer: {told_now:?}") };
    let [TableWidths { header, widths }] = kept.as_slice() else { panic!("one table: {kept:?}") };
    assert_eq!(header, &vec!["a".to_owned(), "b".to_owned()]);
    let width = widths[0].expect("a width") * before.scale;
    assert!((px(width) - (wide + px(40.))).abs() < px(0.5), "{width}");
    assert_eq!(widths[1], None);
    // The note is not touched: Markdown has no place for a width.
    assert_eq!(text(&view, cx), TABLE);

    // A double click on the line gives the width of the content back.
    let line = border(&table_shape(&view, cx), 0);
    cx.simulate_event(MouseDownEvent {
        button: LEFT,
        position: line,
        modifiers: Modifiers::none(),
        click_count: 2,
        first_mouse: false,
    });
    cx.simulate_event(MouseUpEvent { button: LEFT, position: line, modifiers: Modifiers::none(), click_count: 2 });
    paint(&view, cx);
    let told_now = widths_told(&told);
    assert_eq!(told_now.last(), Some(&Vec::new()));
    let back = table_shape(&view, cx);
    assert!((back.lefts[1] - back.lefts[0] - px(1.) - wide).abs() < px(0.5));
}

#[gpui::test]
fn the_widths_of_the_host_are_applied_to_the_table_with_that_header(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let natural = table_shape(&view, cx);
    let scale = natural.scale;
    view.update(cx, |view, cx| {
        view.set_table_widths(
            vec![
                TableWidths { header: vec!["a".to_owned(), "b".to_owned()], widths: vec![Some(200.), None] },
                TableWidths { header: vec!["other".to_owned()], widths: vec![Some(500.)] },
            ],
            cx,
        )
    });
    paint(&view, cx);
    let fixed = table_shape(&view, cx);
    let width = fixed.lefts[1] - fixed.lefts[0] - px(1.);
    assert!((width - px(200. * scale)).abs() < px(0.5), "{width}");
    // The second column keeps the width of its content.
    assert!((fixed.lefts[2] - fixed.lefts[1] - (natural.lefts[2] - natural.lefts[1])).abs() < px(0.5));
}

#[gpui::test]
fn the_menu_moves_duplicates_and_sorts(cx: &mut TestAppContext) {
    let source = "| k | n |\n| --- | --- |\n| b | 10 |\n| A | 9 |\n| c | 2 |";
    let (view, cx) = open_table(source, cx);
    for (command, row, expected) in [
        ("Move row up", 2, "| k | n |\n| --- | --- |\n| A | 9 |\n| b | 10 |\n| c | 2 |"),
        ("Move row down", 1, "| k | n |\n| --- | --- |\n| A | 9 |\n| b | 10 |\n| c | 2 |"),
        ("Duplicate row", 1, "| k | n |\n| --- | --- |\n| b | 10 |\n| b | 10 |\n| A | 9 |\n| c | 2 |"),
        ("Move column left", 2, "| n | k |\n| --- | --- |\n| 10 | b |\n| 9 | A |\n| 2 | c |"),
        ("Duplicate column", 2, "| k | k | n |\n| --- | --- | --- |\n| b | b | 10 |\n| A | A | 9 |\n| c | c | 2 |"),
        ("Sort by column (A to Z)", 2, "| k | n |\n| --- | --- |\n| A | 9 |\n| b | 10 |\n| c | 2 |"),
        ("Sort by column (Z to A)", 2, "| k | n |\n| --- | --- |\n| c | 2 |\n| b | 10 |\n| A | 9 |"),
    ] {
        let shape = table_shape(&view, cx);
        let column = usize::from(command == "Move column left");
        let at = cell_at(&shape, row, column);
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        paint(&view, cx);
        let item = cx.debug_bounds(command).expect(command);
        cx.simulate_click(item.center(), Modifiers::none());
        paint(&view, cx);
        assert_eq!(text(&view, cx), expected, "{command}");
        press(&view, cx, "secondary-z");
        assert_eq!(text(&view, cx), source, "{command} is one step");
    }
    // The numbers sort as numbers.
    let shape = table_shape(&view, cx);
    cx.simulate_mouse_down(cell_at(&shape, 2, 1), MouseButton::Right, Modifiers::none());
    paint(&view, cx);
    let item = cx.debug_bounds("Sort by column (A to Z)").expect("an item");
    cx.simulate_click(item.center(), Modifiers::none());
    paint(&view, cx);
    assert_eq!(text(&view, cx), "| k | n |\n| --- | --- |\n| c | 2 |\n| A | 9 |\n| b | 10 |");
}

#[gpui::test]
fn a_table_of_one_column_and_a_cell_with_an_escaped_pipe_survive_every_menu_row(cx: &mut TestAppContext) {
    let source = "| a\\|b |\n| --- |\n| ü |\n|  |";
    let (view, cx) = open_table(source, cx);
    for command in [
        "Move row up",
        "Move row down",
        "Move column left",
        "Move column right",
        "Duplicate row",
        "Sort by column (Z to A)",
    ] {
        let at = cell_at(&table_shape(&view, cx), 1, 0);
        cx.simulate_mouse_down(at, MouseButton::Right, Modifiers::none());
        paint(&view, cx);
        let item = cx.debug_bounds(command).expect(command);
        cx.simulate_click(item.center(), Modifiers::none());
        paint(&view, cx);
        let now = text(&view, cx);
        assert!(now.contains("a\\|b"), "{command}: {now}");
        press(&view, cx, "secondary-z");
        assert_eq!(text(&view, cx), source, "{command}");
    }
}

#[gpui::test]
fn a_selection_of_cells_is_over_when_the_caret_or_the_text_moves(cx: &mut TestAppContext) {
    let source = format!("word\n\n{TABLE}");
    let (view, cx) = open_table(&source, cx);
    move_caret(&view, cx, 4);
    let handle = column_handle(&table_shape(&view, cx), 0);
    click(&view, cx, handle);
    assert!(selection(&view, cx).is_some());
    press(&view, cx, "left");
    assert_eq!(selection(&view, cx), None, "it is not shown any more either");
    press(&view, cx, "backspace");
    assert_eq!(text(&view, cx), format!("wod\n\n{TABLE}"), "one letter, not the column");
    // Text that comes from outside ends it too.
    let handle = column_handle(&table_shape(&view, cx), 0);
    click(&view, cx, handle);
    let reloaded = format!("wod\n\n| new |\n| --- |\n| x |\n\n{TABLE}");
    view.update(cx, |view, cx| view.set_text(reloaded.clone(), cx));
    press(&view, cx, "delete");
    assert!(text(&view, cx).ends_with(TABLE) && text(&view, cx).contains("| new |"), "{}", text(&view, cx));
}

#[gpui::test]
fn a_click_on_the_lines_around_a_table_puts_the_caret_there(cx: &mut TestAppContext) {
    let source = format!("above\n\n{TABLE}\n\nbelow");
    let (view, cx) = open_table(&source, cx);
    let end = source.len();
    for line in [6, end - 6, end - 5] {
        let start = point_at(&view, cx, line);
        // From the first to the last pixel of the line.
        for down in [0., 8., 18.] {
            move_caret(&view, cx, 0);
            paint(&view, cx);
            click(&view, cx, point(start.x + px(20.), start.y + px(down)));
            assert_eq!(text(&view, cx), source, "line {line}, {down} below its top");
            assert_eq!(selection(&view, cx), None);
            assert!(caret(&view, cx) >= line, "line {line}, {down}: {}", caret(&view, cx));
        }
    }
}

#[gpui::test]
fn a_table_in_reading_view_has_no_handles(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let edited = heights(&view, cx);
    view.update(cx, |view, cx| view.set_mode(crate::Mode::Reading, cx));
    paint(&view, cx);
    let shape = table_shape(&view, cx);
    cx.simulate_mouse_move(cell_at(&shape, 1, 0), None, Modifiers::none());
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |view, _| view.state.borrow().table.hovered()), None);
    let read = heights(&view, cx);
    let sum = |heights: &[Pixels]| heights.iter().fold(px(0.), |sum, height| sum + *height);
    assert_eq!(
        sum(&edited) - sum(&read),
        GAP + HANDLE + GAP + PLUS,
        "the room of the handles, only while they are there"
    );
}

#[gpui::test]
fn d1fix_a_click_that_drifts_by_a_pixel_is_a_click(cx: &mut TestAppContext) {
    let (view, cx) = open_table(TABLE, cx);
    let shape = table_shape(&view, cx);
    let at = column_handle(&shape, 1);
    down(&view, cx, at);
    drag_to(&view, cx, at + point(px(1.), px(1.)));
    up(&view, cx, at + point(px(1.), px(1.)));
    assert_eq!(selection(&view, cx), Some(Selection { index: 0, rows: 0..3, columns: 1..2, whole: Whole::Columns }));
    press(&view, cx, "escape");
    let at = plus_row(&shape);
    down(&view, cx, at);
    drag_to(&view, cx, at + point(px(2.), px(1.)));
    up(&view, cx, at + point(px(2.), px(1.)));
    assert_eq!(text(&view, cx).lines().count(), TABLE.lines().count() + 1);
}

#[gpui::test]
fn d1fix_the_tags_of_the_selected_cell_stay(cx: &mut TestAppContext) {
    let (view, cx) = open_table("| a | b |\n| --- | --- |\n| 1 | x<br>y |", cx);
    let shape = table_shape(&view, cx);
    click(&view, cx, cell_at(&shape, 1, 0));
    press(&view, cx, "tab");
    assert!(view.read_with(cx, |view, _| view.buffer.selection().is_some()), "tab selects the cell");
    assert_eq!(drawn(&view, cx, 1, 1).as_deref(), Some("x<br>y"));
}

#[gpui::test]
fn d1fix_a_width_dragged_in_an_embedded_note_is_told_for_that_note(cx: &mut TestAppContext) {
    let (host, cx) = open_table("![[Note]]\n", cx);
    let link = host.update(cx, |editor, cx| {
        let link = editor.embeds().remove(0);
        let text = "| a | b |\n| --- | --- |\n| 1 | 2 |".to_owned();
        editor.set_embeds(vec![(link.clone(), crate::Embed::Note { name: "Note".into(), text })], cx);
        link
    });
    let source = crate::PassageSource::Embed(link);
    let kept = TableWidths { header: vec!["a".into(), "b".into()], widths: vec![Some(150.), None] };
    let other = TableWidths { header: vec!["z".into()], widths: vec![Some(90.)] };
    host.update(cx, |editor, cx| {
        editor.set_passage_table_widths(vec![(source.clone(), vec![kept.clone(), other.clone()])], cx)
    });
    paint(&host, cx);
    paint(&host, cx);
    let nested = host
        .read_with(cx, |editor, _| editor.state.borrow().embed.live.values().next().map(|(_, live)| live.view.clone()));
    let nested = nested.expect("the editor of the embedded note");
    assert_eq!(nested.read_with(cx, |editor, _| editor.table_widths()), [kept, other.clone()]);
    let log = log(&host, cx);
    let shape = nested.read_with(cx, |editor, _| shapes(editor)).into_iter().next().expect("a table");
    let at = border(&shape, 0);
    down(&host, cx, at);
    drag_to(&host, cx, at + point(px(40.), px(0.)));
    up(&host, cx, at + point(px(40.), px(0.)));
    let told = log.borrow().iter().find_map(|event| match event {
        EditorEvent::TableWidthsFrom { widths, from } => Some((widths.clone(), from.clone())),
        _ => None,
    });
    let (widths, from) = told.expect("the widths are told");
    assert_eq!(from, source);
    assert!(widths[0].widths[0].is_some_and(|width| width > 170.), "{widths:?}");
    assert_eq!(widths[1], other, "the other tables of that note stay");
}
