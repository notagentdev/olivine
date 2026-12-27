use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{
    App, Entity, FocusHandle, Keystroke, Modifiers, MouseButton, TestAppContext, VisualTestContext, Window, canvas,
};
use olivin_core::Edit;

use super::*;
use crate::Embed;
use crate::ui_tests::{focus, open, paint, point_at};

const BLOCK: &str = "Before\n```base\nrows\n```\nAfter";
const EMBED: &str = "Before\n![[Table.base]]\nAfter";
const HEIGHT: f32 = 84.;

#[derive(Default)]
struct Probe {
    bounds: Cell<Option<Bounds<Pixels>>>,
    presses: Cell<usize>,
    keys: RefCell<Vec<String>>,
}

struct BoxView {
    probe: Rc<Probe>,
    focus: FocusHandle,
}

impl Render for BoxView {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let measured = self.probe.clone();
        let clicked = self.probe.clone();
        let typed = self.probe.clone();
        let focus = self.focus.clone();
        div().child(
            div()
                .size_full()
                .bg(gpui::rgb(0x447766))
                .track_focus(&self.focus)
                .on_mouse_down(MouseButton::Left, move |_, window: &mut Window, _| {
                    clicked.presses.set(clicked.presses.get() + 1);
                    window.focus(&focus);
                })
                .on_key_down(move |event, _, _| typed.keys.borrow_mut().push(event.keystroke.key.clone()))
                .child(canvas(move |bounds, _, _| measured.bounds.set(Some(bounds)), |_, _, _, _| {}).size_full()),
        )
    }
}

fn test_box(cx: &mut TestAppContext) -> (HostView, Rc<Probe>) {
    let probe = Rc::new(Probe::default());
    let measured = probe.clone();
    let view = cx.update(|app: &mut App| app.new(|cx| BoxView { probe: measured, focus: cx.focus_handle() }));
    (HostView { view: view.into(), height: px(HEIGHT), fit: None }, probe)
}

fn draw(view: &Entity<Editor>, probe: &Probe, cx: &mut VisualTestContext) -> Option<Bounds<Pixels>> {
    probe.bounds.set(None);
    paint(view, cx);
    probe.bounds.get()
}

fn embed(view: &Entity<Editor>, answer: Embed, cx: &mut TestAppContext) {
    view.update(cx, |editor, cx| {
        let link = editor.embeds().into_iter().next().unwrap();
        editor.set_embeds(vec![(link, answer)], cx);
    });
}

fn host_block(view: &Entity<Editor>, answer: HostView, cx: &mut TestAppContext) {
    view.update(cx, |editor, cx| {
        editor.set_host_languages(vec!["base".into()], cx);
        editor.set_host_views(vec![Some(answer)], cx);
    });
}

fn shown(view: &Entity<Editor>, row: usize, cx: &mut TestAppContext) -> (Option<String>, Pixels) {
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        (layout.paragraph_text(row).map(str::to_owned), layout.paragraph_heights()[row])
    })
}

fn press(key: &str, cx: &mut VisualTestContext) {
    cx.update(|window, cx| {
        window.refresh();
        window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx);
    });
}

#[gpui::test]
fn embed_view_takes_the_column_but_leaves_the_link_when_editing_or_inline(cx: &mut TestAppContext) {
    let (editor, cx) = open(EMBED, cx);
    let (answer, probe) = test_box(cx);
    embed(&editor, Embed::View(answer.clone()), cx);
    let box_bounds = draw(&editor, &probe, cx).unwrap();
    let column = editor.read_with(cx, |editor, _| editor.column.get());
    assert_eq!(box_bounds.left(), column.left());
    assert_eq!(box_bounds.size.width, column.size.width);
    assert_eq!(box_bounds.size.height, px(HEIGHT));
    assert_eq!(shown(&editor, 1, cx), (None, px(HEIGHT)));

    editor.update(cx, |editor, cx| editor.move_to(EMBED.find("Table").unwrap(), cx));
    let below = draw(&editor, &probe, cx).unwrap();
    assert_eq!(shown(&editor, 1, cx).0.as_deref(), Some("![[Table.base]]"));
    assert!(below.top() > box_bounds.top());

    editor.update(cx, |editor, _| editor.buffer.select(0..EMBED.find("After").unwrap()));
    let selected = draw(&editor, &probe, cx).unwrap();
    assert_eq!(shown(&editor, 1, cx).0.as_deref(), Some("![[Table.base]]"));
    assert_eq!(selected, below);

    let inline = "Before\nSee ![[Table.base]] here\nAfter";
    editor.update(cx, |editor, cx| {
        editor.set_text(inline.into(), cx);
        editor.move_to(0, cx);
    });
    embed(&editor, Embed::View(answer), cx);
    let below = draw(&editor, &probe, cx).unwrap();
    assert!(shown(&editor, 1, cx).0.unwrap().contains("Table.base"));
    assert!(below.top() > point_at(&editor, cx, inline.find("See").unwrap()).y);
    assert_eq!(below.size.height, px(HEIGHT));
    editor.update(cx, |editor, cx| editor.set_mode(Mode::Source, cx));
    assert_eq!(draw(&editor, &probe, cx), None);
}

#[gpui::test]
fn a_view_with_a_height_of_its_own_grows_with_a_card_and_not_with_the_text_size_of_a_note(cx: &mut TestAppContext) {
    let (editor, cx) = open(EMBED, cx);
    let (answer, probe) = test_box(cx);
    embed(&editor, Embed::View(answer), cx);
    editor.update(cx, |editor, cx| editor.set_scale(2., cx));
    assert_eq!(draw(&editor, &probe, cx).unwrap().size.height, px(HEIGHT));
    editor.update(cx, |editor, cx| editor.set_bare(true, cx));
    draw(&editor, &probe, cx);
    editor.update(cx, |editor, cx| editor.set_scale(3., cx));
    assert_eq!(draw(&editor, &probe, cx).unwrap().size.height, px(HEIGHT * 3.));
}

#[gpui::test]
fn both_kinds_of_host_view_own_the_pointer_and_the_focused_keys(cx: &mut TestAppContext) {
    for (source, fence) in [(EMBED, false), (BLOCK, true)] {
        let (editor, cx) = open(source, cx);
        let (answer, probe) = test_box(cx);
        if fence {
            host_block(&editor, answer, cx);
        } else {
            embed(&editor, Embed::View(answer), cx);
        }
        focus(&editor, cx);
        let bounds = probe.bounds.get().unwrap();
        cx.update(|window, _| window.refresh());
        let modifiers = Modifiers::none();
        let after = point_at(&editor, cx, source.find("After").unwrap());
        cx.simulate_mouse_down(bounds.center(), MouseButton::Left, modifiers);
        cx.simulate_mouse_move(after, MouseButton::Left, modifiers);
        cx.simulate_mouse_up(after, MouseButton::Left, modifiers);
        paint(&editor, cx);
        assert_eq!(probe.presses.get(), 1);
        assert_eq!(editor.read_with(cx, |editor, _| editor.selection()), 0..0);

        press("x", cx);
        press("backspace", cx);
        assert_eq!(probe.keys.borrow().as_slice(), ["x", "backspace"]);
        editor.read_with(cx, |editor, _| assert_eq!(editor.text(), source));

        let before = point_at(&editor, cx, 0);
        cx.update(|window, _| window.refresh());
        cx.simulate_click(before, Modifiers::none());
        paint(&editor, cx);
        cx.update(|window, _| window.refresh());
        cx.simulate_keystrokes("y");
        editor.read_with(cx, |editor, _| assert_eq!(editor.text(), format!("y{source}")));
        assert_eq!(probe.keys.borrow().as_slice(), ["x", "backspace"]);
    }
}

#[gpui::test]
fn lists_closed_blocks_in_order_with_exact_body_ranges(cx: &mut TestAppContext) {
    let source = "```BaSe settings\r\nline 1\r\nline 2\r\n```\r\n```rust\nother\n```\n~~~BASE\n~~~\n```base\nunclosed";
    let (editor, cx) = open(source, cx);
    assert!(editor.read_with(cx, |editor, _| editor.host_blocks()).is_empty());
    editor.update(cx, |editor, cx| editor.set_host_languages(vec!["base".into()], cx));
    let blocks = editor.read_with(cx, |editor, _| editor.host_blocks());
    let text = "line 1\r\nline 2";
    let start = source.find(text).unwrap();
    let empty = source.find("~~~\n```").unwrap();
    assert_eq!(
        blocks,
        [
            HostBlock { language: "BaSe".into(), text: text.into(), range: start..start + text.len() },
            HostBlock { language: "BASE".into(), text: String::new(), range: empty..empty },
        ]
    );
    editor.update(cx, |editor, cx| {
        assert!(editor.edit(&Edit { range: blocks[1].range.clone(), text: "row\n".into() }, cx));
        assert_eq!(editor.host_blocks()[1].text, "row");
    });
}

#[gpui::test]
fn modes_and_arrows_show_the_view_or_the_fenced_code(cx: &mut TestAppContext) {
    let (editor, cx) = open(BLOCK, cx);
    let (answer, probe) = test_box(cx);
    host_block(&editor, answer, cx);
    focus(&editor, cx);
    let bounds = probe.bounds.get().unwrap();
    assert_eq!(bounds.size.width, editor.read_with(cx, |editor, _| editor.column.get().size.width));
    assert_eq!(shown(&editor, 1, cx), (None, px(HEIGHT)));
    assert_eq!(shown(&editor, 2, cx), (None, px(0.)));
    assert_eq!(shown(&editor, 3, cx), (None, px(0.)));

    let open = BLOCK.find("```base").unwrap();
    let close = BLOCK.rfind("```").unwrap();
    press("down", cx);
    assert_eq!(draw(&editor, &probe, cx), None);
    assert_eq!(editor.read_with(cx, |editor, _| editor.cursor()), open);
    assert_eq!(shown(&editor, 2, cx).0.as_deref(), Some("rows"));

    editor.update(cx, |editor, cx| editor.move_to(BLOCK.find("After").unwrap(), cx));
    assert!(draw(&editor, &probe, cx).is_some());
    press("up", cx);
    assert_eq!(draw(&editor, &probe, cx), None);
    assert_eq!(editor.read_with(cx, |editor, _| editor.cursor()), close);
    assert_eq!(shown(&editor, 3, cx).0.as_deref(), Some("```"));

    editor.update(cx, |editor, cx| editor.set_mode(Mode::Reading, cx));
    assert!(draw(&editor, &probe, cx).is_some());
    editor.update(cx, |editor, cx| {
        editor.move_to(0, cx);
        editor.set_mode(Mode::Source, cx);
    });
    assert_eq!(draw(&editor, &probe, cx), None);
    assert_eq!(shown(&editor, 1, cx).0.as_deref(), Some("```base"));

    editor.update(cx, |editor, cx| {
        editor.set_mode(Mode::LivePreview, cx);
        editor.buffer.select(0..open + 1);
    });
    assert_eq!(draw(&editor, &probe, cx), None);
    assert_eq!(shown(&editor, 2, cx).0.as_deref(), Some("rows"));
    editor.update(cx, |editor, cx| {
        editor.move_to(0, cx);
        editor.set_host_views(vec![None], cx);
    });
    assert_eq!(draw(&editor, &probe, cx), None);
    assert_eq!(shown(&editor, 2, cx).0.as_deref(), Some("rows"));
}

#[gpui::test]
fn only_changes_to_the_ordered_languages_and_bodies_ask_for_views(cx: &mut TestAppContext) {
    let (editor, cx) = open(BLOCK, cx);
    let (answer, probe) = test_box(cx);
    let changes = Rc::new(Cell::new(0));
    let count = changes.clone();
    cx.update(|_, cx| {
        cx.subscribe(&editor, move |_, event, _| {
            if matches!(event, EditorEvent::HostBlocksChanged) {
                count.set(count.get() + 1);
            }
        })
        .detach();
    });
    editor.update(cx, |editor, cx| editor.set_host_languages(vec!["base".into()], cx));
    assert_eq!(changes.get(), 1);
    editor.update(cx, |editor, cx| editor.set_host_views(vec![Some(answer)], cx));
    assert_eq!(changes.get(), 1);
    let original = draw(&editor, &probe, cx).unwrap();

    editor.update(cx, |editor, cx| {
        assert!(editor.edit(&Edit { range: 0..0, text: "New line\n".into() }, cx));
        editor.set_host_languages(vec!["BASE".into(), "unused".into()], cx);
    });
    let moved = draw(&editor, &probe, cx).unwrap();
    assert!(moved.top() > original.top());
    assert_eq!(moved.size, original.size);
    assert_eq!(changes.get(), 1);
    editor.update(cx, |editor, cx| {
        let range = editor.host_blocks()[0].range.clone();
        assert!(editor.edit(&Edit { range, text: "new rows\nmore".into() }, cx));
        assert_eq!(editor.host_blocks()[0].text, "new rows\nmore");
    });
    assert_eq!(changes.get(), 2);
    assert_eq!(draw(&editor, &probe, cx), None);
    editor.update(cx, |editor, cx| {
        let end = editor.text().len();
        assert!(editor.edit(&Edit { range: end..end, text: "\n```base\nadded\n```".into() }, cx));
        assert_eq!(editor.host_blocks().len(), 2);
    });
    assert_eq!(changes.get(), 3);
    editor.update(cx, |editor, cx| {
        let start = editor.text().rfind("\n```base").unwrap();
        let end = editor.text().len();
        assert!(editor.edit(&Edit { range: start..end, text: String::new() }, cx));
        assert_eq!(editor.host_blocks().len(), 1);
    });
    assert_eq!(changes.get(), 4);
}

#[gpui::test]
fn an_embedded_note_keeps_its_blocks_as_code(cx: &mut TestAppContext) {
    let (editor, cx) = open("![[Note]]\nAfter", cx);
    let (answer, probe) = test_box(cx);
    editor.update(cx, |editor, cx| {
        editor.set_host_languages(vec!["base".into()], cx);
        editor.move_to_end(cx);
    });
    embed(&editor, Embed::Note { name: "Note".into(), text: BLOCK.into() }, cx);
    paint(&editor, cx);
    let (_, child) = editor.read_with(cx, |editor, _| editor.embed_passage(0)).unwrap();
    child.update(cx, |editor, cx| {
        editor.set_host_languages(vec!["base".into()], cx);
        editor.set_host_views(vec![Some(answer)], cx);
        assert!(editor.host_blocks().is_empty());
    });
    assert_eq!(draw(&editor, &probe, cx), None);
    assert_eq!(shown(&child, 2, cx).0.as_deref(), Some("rows"));
}

/// A box whose content is this high.
struct Tall(Rc<Cell<f32>>);

impl Render for Tall {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(div().h(px(self.0.get())))
    }
}

#[gpui::test]
fn a_view_that_fits_is_as_high_as_its_content_and_keeps_its_height_for_the_next_answer(cx: &mut TestAppContext) {
    for (source, fence) in [(EMBED, false), (BLOCK, true)] {
        let (editor, cx) = open(source, cx);
        let content = Rc::new(Cell::new(700.));
        let answer = |cx: &mut VisualTestContext| {
            let content = content.clone();
            let view = cx.update(|_, app| app.new(|_| Tall(content)));
            HostView { view: view.into(), height: px(100.), fit: Some(px(50.)) }
        };
        let set = |answer: HostView, cx: &mut VisualTestContext| {
            if fence { host_block(&editor, answer, cx) } else { embed(&editor, Embed::View(answer), cx) }
        };
        let row = editor.read_with(cx, |editor, _| {
            editor.text().lines().position(|line| line.starts_with("![[") || line.starts_with("```")).unwrap()
        });
        let first = answer(cx);
        set(first, cx);
        paint(&editor, cx);
        paint(&editor, cx);
        assert_eq!(shown(&editor, row, cx).1, px(700.), "{source}");
        content.set(20.);
        paint(&editor, cx);
        paint(&editor, cx);
        assert_eq!(shown(&editor, row, cx).1, px(50.), "never lower than the least height");
        content.set(900.);
        paint(&editor, cx);
        paint(&editor, cx);
        let next = answer(cx);
        set(next, cx);
        paint(&editor, cx);
        assert_eq!(shown(&editor, row, cx).1, px(900.), "a new answer does not move the text");
    }
}
