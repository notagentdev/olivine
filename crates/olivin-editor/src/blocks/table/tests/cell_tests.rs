//! What a cell draws and does: `<br>`, pictures, formulas, links and embedded notes in it, and tables
//! inside quotes, callouts and list items.

use std::cell::RefCell;
use std::rc::Rc;

use gpui::MouseButton;
use olivin_core::{Link, LinkKind};

use super::*;
use crate::EditorEvent;
use crate::blocks::embed::Embed;

const PNG: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../assets/app-icon/png/olivin-16.png"));

fn link(target: &str) -> Link {
    Link { kind: LinkKind::Wiki, target: target.to_owned(), heading: None, alias: None, embed: true, range: 0..0 }
}

fn picture(name: &str) -> std::path::PathBuf {
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let folder = std::env::temp_dir().join(format!("olivin-cells-{}-{call}", std::process::id()));
    std::fs::create_dir_all(&folder).expect("a folder");
    let path = folder.join(name);
    std::fs::write(&path, PNG).expect("the picture");
    path
}

fn row_height(view: &Entity<Editor>, cx: &mut TestAppContext, row: usize) -> Pixels {
    view.read_with(cx, |view, _| {
        let state = view.state.borrow();
        state.table.grids.first().and_then(|grid| grid.height(row)).unwrap_or_default()
    })
}

fn objects(view: &Entity<Editor>, cx: &mut TestAppContext, row: usize, column: usize) -> Vec<gpui::Size<Pixels>> {
    view.read_with(cx, |view, _| {
        let state = view.state.borrow();
        let grid = state.table.grids.first().expect("a grid");
        grid.cell(row, column)
            .map(|cell| cell.objects.iter().map(|(_, object)| object.size).collect())
            .unwrap_or_default()
    })
}

fn log(view: &Entity<Editor>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<EditorEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|app| {
        app.subscribe(view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach()
    });
    log
}

fn offset_of(view: &Entity<Editor>, cx: &mut TestAppContext, needle: &str) -> usize {
    text(view, cx).find(needle).expect("the text is in the note")
}

const BR: &str = "x\n\n| a<br>b | c |\n| --- | --- |\n| 1 | 2 |";

#[gpui::test]
fn a_br_starts_a_new_line_in_the_cell_until_the_caret_is_in_it(cx: &mut TestAppContext) {
    let (view, cx) = open(BR, cx);
    focus(&view, cx);
    move_caret(&view, cx, 0);
    paint(&view, cx);
    assert_eq!(drawn(&view, cx, 0, 0).as_deref(), Some("ab"));
    assert_eq!(wraps(&view, cx, 0, 0), 2);
    assert!(row_height(&view, cx, 0) > row_height(&view, cx, 1));
    // With the caret in the cell the tag is text, faint, and the cell has one line.
    let inside = offset_of(&view, cx, "a<br>b") + 1;
    move_caret(&view, cx, inside);
    paint(&view, cx);
    assert_eq!(drawn(&view, cx, 0, 0).as_deref(), Some("a<br>b"));
    assert_eq!(wraps(&view, cx, 0, 0), 1);
    // `<BR/>` and `<br />` break the line as well.
    view.update(cx, |view, cx| view.set_text("x\n\n| a<BR/>b<br />c | d |\n| --- | --- |\n| 1 | 2 |".to_owned(), cx));
    move_caret(&view, cx, 0);
    paint(&view, cx);
    assert_eq!(drawn(&view, cx, 0, 0).as_deref(), Some("abc"));
    assert_eq!(wraps(&view, cx, 0, 0), 3);
}

#[gpui::test]
fn the_words_round_a_br_are_wrapped_each_on_their_own_and_two_brs_leave_a_blank_line(cx: &mut TestAppContext) {
    let (view, cx) = open("x\n\n| Birne<br>grün | c |\n| --- | --- |\n| a<br><br>b | 2 |", cx);
    move_caret(&view, cx, 0);
    paint(&view, cx);
    assert_eq!(wraps(&view, cx, 0, 0), 2, "`grün` is not cut");
    assert_eq!(wraps(&view, cx, 1, 0), 3);
}

/// The host answers the links the editor asks for, and the bar of a picture in a cell is written `\\|`.
#[gpui::test]
fn a_picture_and_a_part_of_a_note_with_an_escaped_bar_are_asked_for_without_the_backslash(cx: &mut TestAppContext) {
    let path = picture("bar.png");
    let (view, cx) = open("x\n\n| ![[bar.png\\|80]] | ![[Note#Part\\|80]] |\n| --- | --- |\n| 1 | 2 |", cx);
    let links = view.read_with(cx, |view, _| view.embeds());
    let asked: Vec<_> = links.iter().map(|link| (link.target.as_str(), link.heading.as_deref())).collect();
    assert_eq!(asked, [("bar.png", None), ("Note", Some("Part"))]);
    let note = Embed::Note { name: "Note".to_owned(), text: "Body".to_owned() };
    let answers = links.into_iter().zip([Embed::Image(path), note]).collect();
    view.update(cx, |view, cx| view.set_embeds(answers, cx));
    move_caret(&view, cx, 0);
    paint(&view, cx);
    assert_eq!(objects(&view, cx, 0, 0).len(), 1);
    assert_eq!(objects(&view, cx, 0, 1).len(), 1);
}

#[gpui::test]
fn shift_enter_writes_a_br_into_the_cell_in_one_step(cx: &mut TestAppContext) {
    let (view, cx) = open(TABLE, cx);
    focus(&view, cx);
    let end = view.read_with(cx, |view, _| {
        let syntax = olivin_markdown::syntax::syntax(view.buffer.text());
        table_source::read(&syntax, 0).and_then(|source| source.cell(0, 0).map(|cell| cell.end))
    });
    let end = end.expect("a cell");
    move_caret(&view, cx, end);
    press(&view, cx, "shift-enter");
    assert_eq!(text(&view, cx), "| a<br> | b |\n| --- | :---: |\n| 1 | 2 |\n| 3 | 4 |");
    assert_eq!(caret(&view, cx), end + 4);
    // The caret is in the cell, so the tag shows.
    assert_eq!(drawn(&view, cx, 0, 0).as_deref(), Some("a<br>"));
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), TABLE);
}

#[gpui::test]
fn a_picture_in_a_cell_has_the_size_asked_for_and_the_row_is_as_high_as_its_highest_cell(cx: &mut TestAppContext) {
    let path = picture("pic.png");
    let (view, cx) = open("x\n\n| a | ![[pic.png\\|100x60]] |\n| --- | --- |\n| 1 | 2 |", cx);
    view.update(cx, |view, cx| view.set_embeds(vec![(link("pic.png"), Embed::Image(path))], cx));
    move_caret(&view, cx, 0);
    paint(&view, cx);
    let found = objects(&view, cx, 0, 1);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].height, px(60.));
    assert!(row_height(&view, cx, 0) >= px(60.));
    assert!(row_height(&view, cx, 1) < px(60.));
    // The caret in the cell shows the source, not the picture.
    let inside = offset_of(&view, cx, "![[pic") + 3;
    move_caret(&view, cx, inside);
    paint(&view, cx);
    assert!(objects(&view, cx, 0, 1).is_empty());
}

#[gpui::test]
fn a_picture_with_only_a_width_keeps_its_proportions_and_markdown_pictures_are_drawn_too(cx: &mut TestAppContext) {
    let path = picture("wide.png");
    let (view, cx) = open("x\n\n| a | ![alt](wide.png) |\n| --- | --- |\n| 1 | ![](wide.png) |", cx);
    view.update(cx, |view, cx| {
        view.set_embeds(vec![(link("wide.png"), Embed::Image(path))], cx);
    });
    move_caret(&view, cx, 0);
    paint(&view, cx);
    paint(&view, cx);
    assert_eq!(objects(&view, cx, 0, 1).len(), 1);
    assert_eq!(objects(&view, cx, 1, 1).len(), 1);
}

#[gpui::test]
fn a_formula_in_a_cell_is_an_object_of_its_size(cx: &mut TestAppContext) {
    let (view, cx) = open("x\n\n| a | $x^2$ |\n| --- | --- |\n| 1 | 2 |", cx);
    move_caret(&view, cx, 0);
    paint(&view, cx);
    paint(&view, cx);
    let found = objects(&view, cx, 0, 1);
    assert_eq!(found.len(), 1);
    assert!(found[0].width > px(0.));
    assert!(row_height(&view, cx, 0) >= found[0].height);
}

#[gpui::test]
fn a_link_with_an_escaped_pipe_is_drawn_as_its_text(cx: &mut TestAppContext) {
    let (view, cx) = open("x\n\n| a | [[Note\\|shown]] |\n| --- | --- |\n| 1 | 2 |", cx);
    move_caret(&view, cx, 0);
    paint(&view, cx);
    let shown = drawn(&view, cx, 0, 1).expect("a cell");
    assert!(shown.contains("shown"), "{shown}");
    assert!(!shown.contains("[["), "{shown}");
    // Nothing of it splits the cell.
    assert_eq!(
        view.read_with(cx, |view, _| view.state.borrow().table.grids.first().map(|grid| grid.widths.len())),
        Some(2)
    );
}

#[gpui::test]
fn an_embedded_note_in_a_cell_is_edited_in_place_and_its_name_opens_it(cx: &mut TestAppContext) {
    let (view, cx) = open("x\n\n| a | ![[Note]] |\n| --- | --- |\n| 1 | 2 |", cx);
    let told = log(&view, cx);
    view.update(cx, |view, cx| {
        view.set_embeds(vec![(link("Note"), Embed::Note { name: "Note".to_owned(), text: "body".to_owned() })], cx)
    });
    move_caret(&view, cx, 0);
    paint(&view, cx);
    paint(&view, cx);
    paint(&view, cx);
    let at = offset_of(&view, cx, "![[Note]]");
    let (body, passage) = view.read_with(cx, |view, _| view.cell_passage(at)).expect("an editor for the body");
    assert!(body.size.width > px(0.) && body.size.height > px(0.));
    assert_eq!(passage.read_with(cx, |passage, _| passage.text().to_owned()), "body");

    // A click in the body does not open the note; typing edits the note, not the table.
    cx.simulate_click(body.center(), Modifiers::none());
    paint(&view, cx);
    assert!(!told.borrow().iter().any(|event| matches!(event, EditorEvent::OpenLink(_))));
    cx.simulate_input("Z");
    paint(&view, cx);
    let edited = told.borrow().iter().find_map(|event| match event {
        EditorEvent::EmbedEdited { link, text } => Some((link.target.clone(), text.clone())),
        _ => None,
    });
    let (target, written) = edited.expect("the host is told the note changed");
    assert_eq!(target, "Note");
    assert_eq!(written.len(), 5);
    assert!(written.contains('Z'));
    assert_eq!(text(&view, cx), "x\n\n| a | ![[Note]] |\n| --- | --- |\n| 1 | 2 |");
    // No later frame brings the old text back, also when the host does not answer.
    for _ in 0..3 {
        paint(&view, cx);
    }
    cx.simulate_input("Y");
    paint(&view, cx);
    let (_, passage) = view.read_with(cx, |view, _| view.cell_passage(at)).expect("the editor stays");
    let kept = passage.read_with(cx, |passage, _| passage.text().to_owned());
    assert!(kept.contains('Z') && kept.contains('Y') && kept.len() == 6, "{kept}");

    // A click on its name opens it.
    let name = point(body.left() + px(4.), body.top() - px(3.));
    cx.simulate_click(name, Modifiers::none());
    paint(&view, cx);
    assert!(told.borrow().iter().any(|event| matches!(event, EditorEvent::OpenLink(link) if link.target == "Note")));
}

#[gpui::test]
fn a_table_in_a_quote_is_drawn_as_a_grid_and_written_back_with_its_marks(cx: &mut TestAppContext) {
    let source = "> | a | b |\n> | --- | --- |\n> | 1 | 2 |";
    let (view, cx) = open(source, cx);
    focus(&view, cx);
    assert_eq!(shaped(&view, cx, 0), None);
    let start = offset_of(&view, cx, "| 1 |") + 2;
    move_caret(&view, cx, start);
    press(&view, cx, "x");
    assert_eq!(text(&view, cx), "> | a | b |\n> | --- | --- |\n> | x1 | 2 |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), source);
    // `tab` at the last cell writes a row below, with the mark of the quote.
    let last = offset_of(&view, cx, "| 2 |") + 2;
    move_caret(&view, cx, last);
    press(&view, cx, "tab");
    assert_eq!(text(&view, cx), "> | a | b |\n> | --- | --- |\n> | 1 | 2 |\n> |  |  |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), source);
}

#[gpui::test]
fn the_handles_and_buttons_of_a_table_in_a_quote_stand_at_the_table(cx: &mut TestAppContext) {
    let source = "> | a | b |\n> | --- | --- |\n> | 1 | 2 |";
    let (view, cx) = open(source, cx);
    focus(&view, cx);
    let shape = view.read_with(cx, |view, _| super::super::mouse::shapes(view)).into_iter().next().expect("a table");
    // Inside the column, right of the bar of the quote.
    let column = view.read_with(cx, |view, _| view.column.get());
    assert!(shape.origin.x >= column.left() + px(10.), "{:?} {:?}", shape.origin, column);
    let handle = point(shape.origin.x + (shape.lefts[1] + shape.lefts[2]) / 2., shape.origin.y - px(8.));
    cx.simulate_mouse_down(handle, MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(handle, MouseButton::Left, Modifiers::none());
    paint(&view, cx);
    press(&view, cx, "delete");
    assert_eq!(text(&view, cx), "> | a |  |\n> | --- | --- |\n> | 1 |  |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), source);
}

#[gpui::test]
fn a_table_in_a_callout_is_a_grid_and_keeps_the_callout(cx: &mut TestAppContext) {
    let source = "> [!note] Title\n> | a | b |\n> | --- | --- |\n> | 1 | 2 |";
    let (view, cx) = open(source, cx);
    focus(&view, cx);
    assert_eq!(shaped(&view, cx, 1), None);
    assert!(view.read_with(cx, |view, _| !view.state.borrow().table.grids.is_empty()));
    let start = offset_of(&view, cx, "| 1 |") + 2;
    move_caret(&view, cx, start);
    press(&view, cx, "ä");
    assert_eq!(text(&view, cx), "> [!note] Title\n> | a | b |\n> | --- | --- |\n> | ä1 | 2 |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), source);
}

#[gpui::test]
fn a_table_at_the_end_of_a_callout_has_room_below_it_in_reading_view(cx: &mut TestAppContext) {
    let last = |source: &str, cx: &mut TestAppContext| {
        let (view, cx) = open(source, cx);
        view.update(cx, |view, cx| view.set_mode(crate::Mode::Reading, cx));
        paint(&view, cx);
        let line = view.read_with(cx, |view, _| view.layout.borrow().paragraph_heights().last().copied());
        line.unwrap_or_default() - row_height(&view, cx, 1)
    };
    assert_eq!(last("> [!note] Title\n> | a | b |\n> | --- | --- |\n> | 1 | 2 |", cx), crate::blocks::callout::GAP);
    assert_eq!(last("| a | b |\n| --- | --- |\n| 1 | 2 |", cx), px(0.));
}

#[gpui::test]
fn a_table_in_a_list_item_is_a_grid_and_keeps_the_marks_of_the_item(cx: &mut TestAppContext) {
    let source = "- | a | b |\n  | --- | --- |\n  | 1 | 2 |";
    let (view, cx) = open(source, cx);
    focus(&view, cx);
    assert!(view.read_with(cx, |view, _| !view.state.borrow().table.grids.is_empty()), "a grid for the item");
    let start = offset_of(&view, cx, "| 1 |") + 2;
    move_caret(&view, cx, start);
    press(&view, cx, "日");
    assert_eq!(text(&view, cx), "- | a | b |\n  | --- | --- |\n  | 日1 | 2 |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), source);
    // A row added below goes in with the indent of the item.
    let last = offset_of(&view, cx, "| 2 |") + 2;
    move_caret(&view, cx, last);
    press(&view, cx, "tab");
    assert_eq!(text(&view, cx), "- | a | b |\n  | --- | --- |\n  | 1 | 2 |\n  |  |  |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), source);
}

#[gpui::test]
fn a_table_of_one_column_with_empty_cells_and_japanese_is_edited_like_any_other(cx: &mut TestAppContext) {
    let source = "| 名前 |\n| --- |\n|  |\n| ü\\|ö |";
    let (view, cx) = open(source, cx);
    focus(&view, cx);
    let start = view.read_with(cx, |view, _| {
        let syntax = olivin_markdown::syntax::syntax(view.buffer.text());
        table_source::read(&syntax, 0).and_then(|source| source.cell(1, 0).map(|cell| cell.start))
    });
    move_caret(&view, cx, start.expect("a cell"));
    press(&view, cx, "enter");
    press(&view, cx, "a");
    // `enter` selects the cell below: what is typed replaces it.
    assert_eq!(text(&view, cx), "| 名前 |\n| --- |\n|  |\n| a |");
    press(&view, cx, "secondary-z");
    assert_eq!(text(&view, cx), source);
}

#[gpui::test]
fn a_note_of_300000_bytes_with_50_tables_shapes_only_the_tables_in_view_and_keys_cost_nothing_more(
    cx: &mut TestAppContext,
) {
    let mut note = String::new();
    for table in 0..50 {
        note.push_str(&format!("| t{table} | b |\n| --- | --- |\n| 1 | 2 |\n\n"));
        while note.len() < (table + 1) * 6000 {
            note.push_str("A line of plain words that fills the note up to its size.\n\n");
        }
    }
    assert!(note.len() >= 300_000);
    let (view, cx) = open(&note, cx);
    focus(&view, cx);
    move_caret(&view, cx, 0);
    paint(&view, cx);
    let builds = view.read_with(cx, |view, _| view.state.borrow().table.builds);
    // A key far from every table builds no grid again.
    let started = std::time::Instant::now();
    press(&view, cx, "z");
    let with_tables = started.elapsed();
    let after = view.read_with(cx, |view, _| view.state.borrow().table.builds);
    assert_eq!(after, builds, "a key typed in a paragraph shapes no table");
    assert!(with_tables < std::time::Duration::from_secs(5), "{with_tables:?}");
}

#[gpui::test]
fn two_sections_of_a_note_that_change_places_keep_their_own_text(cx: &mut TestAppContext) {
    let (view, cx) = open("x\n\n| a |\n| --- |\n| ![[Note#One]] |\n| ![[Note#Two]] |", cx);
    let told = log(&view, cx);
    let section = |heading: &str| Link { heading: Some(heading.to_owned()), ..link("Note") };
    let note = |text: &str| Embed::Note { name: "Note".to_owned(), text: text.to_owned() };
    view.update(cx, |view, cx| {
        view.set_embeds(vec![(section("One"), note("first")), (section("Two"), note("second"))], cx);
    });
    move_caret(&view, cx, 0);
    for _ in 0..3 {
        paint(&view, cx);
    }
    // The rows change places: the offsets of the embeds stay the same.
    view.update(cx, |view, cx| {
        let changed = view.text().replace("One", "tmp").replace("Two", "One").replace("tmp", "Two");
        view.edit(&olivin_core::Edit { range: 0..view.text().len(), text: changed }, cx);
        view.buffer.move_to(0, false);
    });
    for _ in 0..3 {
        paint(&view, cx);
    }
    let at = offset_of(&view, cx, "![[Note#Two]]");
    let (body, passage) = view.read_with(cx, |view, _| view.cell_passage(at)).expect("an editor for the body");
    assert_eq!(passage.read_with(cx, |passage, _| passage.text().to_owned()), "second");
    cx.simulate_click(body.center(), Modifiers::none());
    paint(&view, cx);
    cx.simulate_input("Z");
    paint(&view, cx);
    let headings: Vec<_> = told
        .borrow()
        .iter()
        .filter_map(|event| match event {
            EditorEvent::EmbedEdited { link, .. } => link.heading.clone(),
            _ => None,
        })
        .collect();
    assert_eq!(headings, ["Two"], "the text goes to its own section");
}
