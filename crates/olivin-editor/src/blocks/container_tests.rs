//! A container keeps its geometry while the block inside it owns the content.

use std::cell::RefCell;
use std::time::{Duration, Instant};

use gpui::{AnyView, Bounds, Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};
use olivin_ui::Hue;

use super::{callout, code, list, quote, table};
use crate::{Editor, EditorEvent, Embed, Mode, init, inline};

const CONTAINERS: [(&str, &str, Pixels, usize); 3] = [
    ("", "> ", quote::INDENT, 1),
    ("> [!tip] Title\n>\n", "> ", callout::PAD, 0),
    ("- Item\n\n", "  ", list::INDENT, 0),
];

fn open<'a>(note: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(note.to_owned(), cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    let focus = view.read_with(cx, |editor, _| editor.focus_handle.clone());
    cx.update(|window, _| window.focus(&focus));
    paint(&view, cx);
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| AnyView::from(view.clone()));
}

fn move_to(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) {
    view.update(cx, |editor, cx| editor.move_to(offset, cx));
    paint(view, cx);
}

fn mode(view: &Entity<Editor>, cx: &mut VisualTestContext, mode: Mode) {
    view.update(cx, |editor, cx| editor.set_mode(mode, cx));
    paint(view, cx);
}

fn source(view: &Entity<Editor>, cx: &mut TestAppContext) -> String {
    view.read_with(cx, |editor, _| editor.text().to_owned())
}

fn heights(view: &Entity<Editor>, cx: &mut TestAppContext) -> Vec<Pixels> {
    view.read_with(cx, |editor, _| editor.layout.borrow().paragraph_heights())
}

fn drawn(view: &Entity<Editor>, cx: &mut TestAppContext, row: usize) -> Option<String> {
    view.read_with(cx, |editor, _| editor.layout.borrow().paragraph_text(row).map(str::to_owned))
}

fn point_at(view: &Entity<Editor>, cx: &mut TestAppContext, offset: usize) -> Point<Pixels> {
    view.read_with(cx, |editor, _| editor.text_origin(editor.column.get()) + editor.layout.borrow().caret(offset))
}

#[gpui::test]
fn a_grid_keeps_its_container_and_writes_its_prefixes_verbatim(cx: &mut TestAppContext) {
    const BEFORE: &str = "before  \n\n";
    const AFTER: &str = "\n\nafter  ";
    for (heading, prefix, inset, bars) in CONTAINERS {
        let note = format!("{BEFORE}{heading}{prefix}| a | b |\n{prefix}| --- | --- |\n{prefix}| c | d |{AFTER}");
        let (view, cx) = open(&note, cx);
        let first = BEFORE.len() + heading.len();
        let header = note.get(..first).unwrap().lines().count();
        let cell = note.find("| a").unwrap() + 2;
        view.read_with(cx, |editor, _| {
            let layout = editor.layout.borrow();
            assert_eq!(layout.paragraph_heights()[header + 1], px(0.));
            assert_eq!(layout.paragraph_text(header), None);
            assert_eq!(layout.caret(cell).x, inset + table::first_cell_x());
            assert_eq!(layout.bars(header), bars);
            if inset == callout::PAD {
                assert_eq!(editor.state.borrow().callout.box_insets(first), [(px(0.), px(0.))]);
            }
        });
        let cell_point = point_at(&view, cx, cell) + point(px(2.), px(3.));
        cx.simulate_click(cell_point, Modifiers::none());
        assert_eq!(view.read_with(cx, |editor, _| editor.cursor()), cell);
        cx.simulate_input("Z");
        paint(&view, cx);
        let edited = note.replacen("| a |", "| Za |", 1);
        assert_eq!(source(&view, cx), edited);
        move_to(&view, cx, edited.find("| d").unwrap() + 3);
        cx.simulate_keystrokes("tab");
        paint(&view, cx);
        assert_eq!(source(&view, cx), edited.replace(AFTER, &format!("\n{prefix}|  |  |{AFTER}")));
    }
}

#[gpui::test]
fn different_or_missing_prefixes_keep_the_source_rows(cx: &mut TestAppContext) {
    for delimiter in ["| --- | --- |", ">| --- | --- |"] {
        let note = format!("> | a | b |\n{delimiter}\n> | c | d |");
        let (view, cx) = open(&note, cx);
        assert!(heights(&view, cx).iter().all(|height| *height > px(0.)));
        assert!(drawn(&view, cx, 1).unwrap().contains("---"));
        let at = note.find("| d").unwrap() + 2;
        move_to(&view, cx, at);
        cx.simulate_input("Z");
        assert_eq!(source(&view, cx), note.replacen("| d", "| Zd", 1));
    }
}

#[gpui::test]
fn source_table_typing_and_tab_are_plain_input(cx: &mut TestAppContext) {
    for prefix in ["", "> ", "  "] {
        let header = if prefix == "  " { "- Item\n\n" } else { "" };
        let note = format!("{header}{prefix}| a| b |\n{prefix}| --- | --- |\n{prefix}| c| d |");
        let (view, cx) = open(&note, cx);
        mode(&view, cx, Mode::Source);
        let at = note.find("c|").unwrap() + 1;
        move_to(&view, cx, at);
        cx.simulate_input("Z");
        cx.simulate_keystrokes("tab");
        assert_eq!(source(&view, cx), note.replacen("c|", "cZ\t|", 1));
    }
}

#[gpui::test]
fn an_escaped_pipe_in_a_container_is_one_character(cx: &mut TestAppContext) {
    for (heading, prefix, _, _) in CONTAINERS {
        let note = format!("{heading}{prefix}| a\\|b | c |\n{prefix}| --- | --- |\n{prefix}| d | e |");
        let (view, cx) = open(&note, cx);
        let escape = note.find('\\').unwrap();
        let edited = note.replace("a\\|b", "ab");
        move_to(&view, cx, escape);
        cx.simulate_keystrokes("right");
        paint(&view, cx);
        assert_eq!(view.read_with(cx, |editor, _| editor.cursor()), escape + 2, "{prefix:?}");
        cx.simulate_keystrokes("backspace");
        paint(&view, cx);
        assert_eq!(source(&view, cx), edited);
        cx.simulate_input("Z");
        assert_eq!(source(&view, cx), edited.replace("ab", "aZb"));
    }
}

fn slots(view: &Entity<Editor>, cx: &mut TestAppContext) -> Vec<(usize, Bounds<Pixels>, Bounds<Pixels>)> {
    view.read_with(cx, |editor, _| {
        let column = editor.column.get();
        let slots = editor.layout.borrow().embed_slots(editor.text_origin(column), column, None);
        let state = editor.state.borrow();
        slots.into_iter().map(|(start, slot)| (start, slot, state.embed.placed_bounds(start, slot).unwrap())).collect()
    })
}

#[gpui::test]
fn embeds_sit_below_the_container_line_and_passage_edits_remain_separate(cx: &mut TestAppContext) {
    let path = std::env::temp_dir().join(format!("olivin-containers-{}.png", std::process::id()));
    std::fs::write(&path, include_bytes!("../../../../assets/app-icon/png/olivin-16.png")).unwrap();
    for (heading, prefix, inset, _) in CONTAINERS {
        let gaps = if prefix == "> " { ">\n" } else { "\n" };
        let note = format!(
            "{heading}{prefix}![[pic.png|900x40]]\n{prefix}![[Note#Part]]\n{prefix}![[file.pdf]]\n{gaps}{prefix}<img src=pic.png width=900 height=40>\n\nend"
        );
        let (view, cx) = open(&note, cx);
        let events = std::rc::Rc::new(RefCell::new(Vec::new()));
        let sink = events.clone();
        cx.update(|_, cx| cx.subscribe(&view, move |_, event, _| sink.borrow_mut().push(event.clone())).detach());
        view.update(cx, |editor, cx| {
            let answers = editor
                .embeds()
                .into_iter()
                .map(|link| {
                    let answer = match link.target.as_str() {
                        "pic.png" => Embed::Image(path.clone()),
                        "Note" => Embed::Note { name: "Note".into(), text: "passage".into() },
                        "file.pdf" => Embed::File { name: "File".into() },
                        target => panic!("unexpected embed: {target}"),
                    };
                    (link, answer)
                })
                .collect();
            editor.set_embeds(answers, cx);
        });
        move_to(&view, cx, note.len());
        let deadline = Instant::now() + Duration::from_secs(10);
        let own = loop {
            cx.run_until_parked();
            paint(&view, cx);
            let own = slots(&view, cx);
            if own.len() == 4 && own[0].2.size.height <= px(40.) && own[3].2.size.height <= px(40.) {
                break own;
            }
            assert!(Instant::now() < deadline, "embed slots: {own:?}");
            std::thread::sleep(Duration::from_millis(10));
        };
        for (start, slot, bounds) in &own {
            let line = point_at(&view, cx, start + prefix.len());
            assert!(slot.top() > line.y, "there is still a text band above {bounds:?}");
            assert_eq!(bounds.left(), slot.left() + inset);
            let right = if inset == callout::PAD { callout::PAD } else { px(0.) };
            assert!(bounds.right() <= slot.right() - right);
        }
        let section = own[1].0;
        let (body, child) = view.read_with(cx, |editor, _| editor.embed_passage(section)).unwrap();
        cx.simulate_click(body.origin + point(px(110.), px(5.)), Modifiers::none());
        paint(&view, cx);
        cx.simulate_input("!");
        assert_eq!(source(&child, cx), "passage!");
        assert_eq!(source(&view, cx), note);
        assert!(events.borrow().iter().any(|event| matches!(event, EditorEvent::EmbedEdited { link, text } if link.target == "Note" && text == "passage!")));
        cx.simulate_click(own[2].2.center(), Modifiers::none());
        assert!(
            events
                .borrow()
                .iter()
                .any(|event| matches!(event, EditorEvent::OpenLink(link) if link.target == "file.pdf"))
        );

        mode(&view, cx, Mode::Source);
        assert!(slots(&view, cx).is_empty());
        for (start, ..) in &own {
            let row = note.get(..*start).unwrap().lines().count();
            assert_eq!(drawn(&view, cx, row).as_deref(), note.lines().nth(row));
        }
        mode(&view, cx, Mode::Reading);
        paint(&view, cx);
        assert_eq!(slots(&view, cx).len(), 4);
        let (body, child) = view.read_with(cx, |editor, _| editor.embed_passage(section)).unwrap();
        let passage = source(&child, cx);
        cx.simulate_click(body.origin + point(px(110.), px(5.)), Modifiers::none());
        cx.simulate_input("?");
        assert_eq!(source(&child, cx), passage);
        assert_eq!(source(&view, cx), note);
    }
    std::fs::remove_file(path).unwrap();
}

#[gpui::test]
fn fence_colours_start_after_each_prefix_including_nested_callouts(cx: &mut TestAppContext) {
    for (heading, prefix, inset, _) in
        CONTAINERS.into_iter().chain([("> [!note] Outer\n> > [!tip] Inner\n> >\n", "> > ", callout::PAD * 2., 0)])
    {
        let note = format!("{heading}{prefix}```rust\n{prefix}  let x = 1;\n{prefix}```\n\nend");
        let row = heading.lines().count() + 1;
        let line = note.lines().nth(row).unwrap();
        let at = line.find("let").unwrap();
        let (view, cx) = open(&note, cx);
        move_to(&view, cx, note.len());
        cx.run_until_parked();
        paint(&view, cx);
        cx.run_until_parked();
        paint(&view, cx);
        for mode_ in [Mode::LivePreview, Mode::Source, Mode::Reading] {
            mode(&view, cx, mode_);
            view.read_with(cx, |editor, _| {
                let layout = editor.layout.borrow();
                let tokens = inline::runs(layout.faces(row), line.len());
                let pink: Vec<_> = tokens
                    .into_iter()
                    .filter(|(_, face)| face.tone == inline::Tone::Hue(Hue::Pink))
                    .map(|(range, _)| range)
                    .collect();
                assert_eq!(pink.len(), 1, "{line:?} in {mode_:?}: {pink:?}");
                assert_eq!(pink[0], at..at + 3, "{line:?} in {mode_:?}");
                if mode_ == Mode::Source {
                    assert_eq!(layout.paragraph_text(row), Some(line));
                } else {
                    assert_eq!(layout.inset(row), inset + code::INSET);
                    if inset == callout::PAD * 2. && prefix == "> > " {
                        let start = note.find(line).unwrap();
                        assert_eq!(
                            editor.state.borrow().callout.box_insets(start),
                            [(px(0.), px(0.)), (callout::PAD, callout::PAD)]
                        );
                    }
                }
            });
        }
    }
}

#[gpui::test]
fn folding_a_callout_hides_the_grid_embed_and_code_until_opened(cx: &mut TestAppContext) {
    let note = "> [!note]- Title\n> | a | b |\n> | --- | --- |\n> | c | d |\n>\n> ![[Note]]\n>\n> ```rust\n> let x = 1;\n> ```\n\nend";
    let (view, cx) = open(note, cx);
    move_to(&view, cx, note.len());
    assert!(heights(&view, cx)[1..10].iter().all(|height| *height == px(0.)));
    let chevron = view.read_with(cx, |editor, _| {
        let column = editor.column.get();
        point(column.right() - callout::PAD - olivin_ui::ICON_SIZE / 2., editor.text_origin(column).y + px(8.))
    });
    cx.simulate_click(chevron, Modifiers::none());
    paint(&view, cx);
    let open = heights(&view, cx);
    assert!(open[1] > px(0.) && open[3] > px(0.) && open[5] > px(0.) && open[8] > px(0.));
    assert_eq!(open[2], px(0.), "the grid delimiter is hidden");
    assert_eq!(slots(&view, cx).len(), 1);
    cx.simulate_click(chevron, Modifiers::none());
    paint(&view, cx);
    assert!(heights(&view, cx)[1..10].iter().all(|height| *height == px(0.)));
    assert!(slots(&view, cx).is_empty());
}

#[gpui::test]
fn a_quoted_list_item_keeps_its_bar_and_its_grid_hides_when_folded(cx: &mut TestAppContext) {
    let note = "> - Item\n>\n>   | a | b |\n>   | --- | --- |\n>   | c | d |\n>   - Child\n\nend";
    let (view, cx) = open(note, cx);
    move_to(&view, cx, note.len());
    let grid = |cx: &mut TestAppContext| {
        view.read_with(cx, |editor, _| {
            let layout = editor.layout.borrow();
            let cell = note.find("a |").unwrap();
            assert_eq!(layout.bars(2), 1);
            assert_eq!(layout.paragraph_text(2), None);
            assert_eq!(layout.paragraph_heights()[3], px(0.));
            assert_eq!(layout.caret(cell).x, quote::INDENT + list::INDENT + table::first_cell_x());
        })
    };
    grid(cx);
    let affordance = |cx: &mut TestAppContext, chip: bool| {
        view.read_with(cx, |editor, _| {
            let (arrow, folded, _) = editor.layout.borrow().fold_affordances(0);
            editor.text_origin(editor.column.get()) + if chip { folded.unwrap() } else { arrow.unwrap() }
        })
    };
    let arrow = affordance(cx, false);
    cx.simulate_mouse_move(arrow, None, Modifiers::none());
    paint(&view, cx);
    cx.simulate_click(arrow, Modifiers::none());
    paint(&view, cx);
    assert_eq!(heights(&view, cx).len(), 3);
    let chip = affordance(cx, true);
    cx.simulate_click(chip, Modifiers::none());
    paint(&view, cx);
    grid(cx);
    mode(&view, cx, Mode::Reading);
    grid(cx);
    let cell = point_at(&view, cx, note.find("a |").unwrap()) + point(px(2.), px(3.));
    cx.simulate_click(cell, Modifiers::none());
    cx.simulate_input("Z");
    cx.simulate_keystrokes("tab");
    assert_eq!(source(&view, cx), note);
}
