use std::fmt::Write as _;
use std::time::Instant;

use gpui::{AnyView, Entity, Keystroke, Modifiers, TestAppContext, VisualTestContext};
use olivin_ui::{ThemeMode, set_theme_mode};

use super::*;

const SOURCE: &str = "Before\n```mermaid\ngraph TD; A-->B;\n```\nAfter";
const WIDTH: f32 = 800.;
const HEIGHT: f32 = 640.;

fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(crate::init);
    let window = cx.add_window(|_, cx| Editor::new(source.to_owned(), cx));
    let view = window.root(cx).unwrap();
    let cx = VisualTestContext::from_window(*window, cx).into_mut();
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    let focus = view.read_with(cx, |editor, _| editor.focus_handle.clone());
    cx.update(|window, _| window.focus(&focus));
    (view, cx)
}

fn draw(view: &Entity<Editor>, cx: &mut VisualTestContext, width: f32) {
    cx.draw(point(px(0.), px(0.)), size(px(width), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    draw(view, cx, WIDTH);
}

fn settle(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    paint(view, cx);
    cx.run_until_parked();
    paint(view, cx);
}

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, key: &str) {
    cx.update(|window, cx| window.dispatch_keystroke(Keystroke::parse(key).unwrap(), cx));
    paint(view, cx);
}

fn go(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) {
    view.update(cx, |editor, cx| editor.move_to(offset, cx));
    paint(view, cx);
}

fn count(view: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |editor, _| editor.state.borrow().diagram.renders)
}

fn picture(view: &Entity<Editor>, cx: &mut VisualTestContext) -> (Bounds<Pixels>, Bounds<Pixels>) {
    view.read_with(cx, |editor, _| {
        let start = *editor.state.borrow().diagram.blocks.first_key_value().unwrap().0;
        let layout = editor.layout.borrow();
        let column = editor.column.get();
        let origin = editor.text_origin(column);
        let slot = Bounds::new(
            point(origin.x, origin.y + layout.caret(start).y),
            size(column.size.width, layout.paragraph_heights()[1]),
        );
        let state = editor.state.borrow();
        let block = state.diagram.blocks.get(&start).unwrap();
        let picture = block.result.as_ref().unwrap().as_ref().unwrap();
        (picture.bounds(slot), slot)
    })
}

fn assert_picture(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    let (image, slot) = picture(view, cx);
    assert!((image.center().x - slot.center().x).abs() < px(0.01));
    assert!(image.size.width <= slot.size.width);
    assert_eq!(image.top(), slot.top() + PAD);
    assert!((slot.bottom() - image.bottom() - PAD).abs() < px(0.01));
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        for row in 1..=3 {
            assert_eq!(layout.paragraph_text(row), None);
        }
        assert_eq!(&layout.paragraph_heights()[2..4], &[px(0.), px(0.)]);
    });
}

#[gpui::test]
fn renders_in_preview_and_reading_but_not_source(cx: &mut TestAppContext) {
    let (view, cx) = open(SOURCE, cx);
    paint(&view, cx);
    view.read_with(cx, |editor, _| {
        let state = editor.state.borrow();
        assert!(state.diagram.blocks.first_key_value().unwrap().1.result.is_none());
        assert_eq!(editor.layout.borrow().paragraph_text(2), Some("graph TD; A-->B;"));
    });
    settle(&view, cx);
    assert_picture(&view, cx);
    view.update(cx, |editor, cx| editor.set_mode(Mode::Reading, cx));
    paint(&view, cx);
    assert_picture(&view, cx);
    view.update(cx, |editor, cx| editor.set_mode(Mode::Source, cx));
    paint(&view, cx);
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        assert_eq!(layout.paragraph_text(1), Some("```mermaid"));
        assert_eq!(layout.paragraph_text(2), Some("graph TD; A-->B;"));
        assert_eq!(layout.paragraph_text(3), Some("```"));
    });
    assert_eq!(count(&view, cx), 1);
}

#[gpui::test]
fn languages_and_diagram_kinds(cx: &mut TestAppContext) {
    let (view, cx) = open(SOURCE, cx);
    for (name, body) in [
        ("Mermaid", "graph TD; A-->B;"),
        ("MERMAID", "graph TD; A-->B;"),
        ("mermaid", "sequenceDiagram\nAlice->>Bob: Hello"),
        ("mermaid", "pie\n\"Apples\": 2\n\"Pears\": 3"),
    ] {
        view.update(cx, |editor, cx| editor.set_text(format!("Before\n```{name}\n{body}\n```\nAfter"), cx));
        settle(&view, cx);
        assert!(picture(&view, cx).0.size.width > px(0.), "{body}");
        assert_eq!(count(&view, cx), 1);
    }
    for name in ["rust", ""] {
        view.update(cx, |editor, cx| editor.set_text(format!("Before\n```{name}\nfn main() {{}}\n```\nAfter"), cx));
        settle(&view, cx);
        assert_eq!(count(&view, cx), 0);
        view.read_with(cx, |editor, _| assert_eq!(editor.layout.borrow().paragraph_text(2), Some("fn main() {}")));
    }
}

#[gpui::test]
fn mouse_and_arrows_reveal_the_source_without_rerendering(cx: &mut TestAppContext) {
    let (view, cx) = open(SOURCE, cx);
    settle(&view, cx);
    let (image, _) = picture(&view, cx);
    cx.simulate_click(image.center(), Modifiers::none());
    paint(&view, cx);
    view.read_with(cx, |editor, _| {
        assert_eq!(editor.cursor(), SOURCE.find("graph").unwrap());
        let layout = editor.layout.borrow();
        assert_eq!(layout.paragraph_text(1), Some("```mermaid"));
        assert_eq!(layout.paragraph_text(3), Some("```"));
    });
    go(&view, cx, 0);
    assert_picture(&view, cx);
    press(&view, cx, "down");
    assert_eq!(view.read_with(cx, |editor, _| editor.cursor()), SOURCE.find("```mermaid").unwrap());
    go(&view, cx, SOURCE.find("After").unwrap());
    assert_picture(&view, cx);
    press(&view, cx, "up");
    assert_eq!(view.read_with(cx, |editor, _| editor.cursor()), SOURCE.rfind("```").unwrap());
    go(&view, cx, 0);
    assert_picture(&view, cx);
    assert_eq!(count(&view, cx), 1);
}

#[gpui::test]
fn invalid_diagram_leaves_code_and_a_warning_until_corrected(cx: &mut TestAppContext) {
    let source = SOURCE.replace("A-->B;", "A--");
    let (view, cx) = open(&source, cx);
    paint(&view, cx);
    let initial = view.read_with(cx, |editor, _| editor.layout.borrow().paragraph_heights()[3]);
    settle(&view, cx);
    view.read_with(cx, |editor, _| {
        let layout = editor.layout.borrow();
        assert_eq!(layout.paragraph_text(2), Some("graph TD; A--"));
        assert!((layout.paragraph_heights()[3] - initial - WARNING_HEIGHT).abs() < px(0.01));
        let state = editor.state.borrow();
        let result = &state.diagram.blocks.first_key_value().unwrap().1.result;
        assert!(matches!(result, Some(Err(message)) if !message.is_empty()));
    });
    go(&view, cx, source.find("A--").unwrap() + 3);
    press(&view, cx, ">");
    press(&view, cx, "B");
    go(&view, cx, 0);
    settle(&view, cx);
    assert_picture(&view, cx);
}

#[gpui::test]
fn a_superseded_job_does_not_show_its_warning(cx: &mut TestAppContext) {
    let source = SOURCE.replace("A-->B;", "A--");
    let (view, cx) = open(&source, cx);
    paint(&view, cx);
    assert_eq!(count(&view, cx), 1);
    let start = source.find("A--").unwrap();
    view.update(cx, |editor, cx| {
        let changed = editor.buffer.replace_range(start..start + 3, "A-->B;");
        editor.after_edit(changed, cx);
    });
    cx.run_until_parked();
    view.read_with(cx, |editor, _| {
        let state = editor.state.borrow();
        assert!(!matches!(state.diagram.blocks.first_key_value().unwrap().1.result, Some(Err(_))));
    });
    go(&view, cx, 0);
    settle(&view, cx);
    assert_picture(&view, cx);
    assert_eq!(count(&view, cx), 2);
}

#[gpui::test]
fn theme_and_column_width_refresh_proportionate_picture(cx: &mut TestAppContext) {
    let source = SOURCE.replace("graph TD; A-->B;", "graph LR; Apple-->Banana-->Cherry-->Date-->Elderberry;");
    let (view, cx) = open(&source, cx);
    cx.update(|_, cx| set_theme_mode(ThemeMode::Dark, cx));
    settle(&view, cx);
    let (natural, _) = picture(&view, cx);
    cx.update(|_, cx| set_theme_mode(ThemeMode::Light, cx));
    settle(&view, cx);
    assert_eq!(count(&view, cx), 2);
    const NARROW: f32 = 220.;
    cx.simulate_resize(size(px(NARROW), px(HEIGHT)));
    draw(&view, cx, NARROW);
    cx.run_until_parked();
    draw(&view, cx, NARROW);
    let (small, slot) = picture(&view, cx);
    assert_eq!(count(&view, cx), 3);
    assert!(small.size.width < natural.size.width);
    assert!((small.size.width - slot.size.width).abs() < px(0.01));
    assert!((small.size.height / small.size.width - natural.size.height / natural.size.width).abs() < 0.001);
    view.update(cx, |editor, cx| editor.set_scale(1.25, cx));
    draw(&view, cx, NARROW);
    cx.run_until_parked();
    assert_eq!(count(&view, cx), 4);
}

#[gpui::test]
fn caches_unchanged_source_and_keeps_the_image_until_replaced(cx: &mut TestAppContext) {
    let (view, cx) = open(SOURCE, cx);
    settle(&view, cx);
    for _ in 0..20 {
        paint(&view, cx);
    }
    go(&view, cx, 1);
    press(&view, cx, "x");
    go(&view, cx, SOURCE.len() + 1);
    press(&view, cx, "x");
    assert_eq!(count(&view, cx), 1);
    let id = |cx: &mut VisualTestContext| {
        view.read_with(cx, |editor, _| {
            editor
                .state
                .borrow()
                .diagram
                .blocks
                .first_key_value()
                .unwrap()
                .1
                .result
                .as_ref()
                .unwrap()
                .as_ref()
                .unwrap()
                .image
                .clone()
        })
    };
    let before = id(cx);
    go(&view, cx, SOURCE.find("B;").unwrap() + 2);
    press(&view, cx, "x");
    go(&view, cx, 0);
    assert_picture(&view, cx);
    assert!(Arc::ptr_eq(&before, &id(cx)));
    settle(&view, cx);
    assert_eq!(count(&view, cx), 2);
    assert!(!Arc::ptr_eq(&before, &id(cx)));
}

#[gpui::test]
fn oversized_blocks_remain_code(cx: &mut TestAppContext) {
    let source = format!("Before\n```mermaid\n{}```\nAfter", "graph TD; A-->B;\n".repeat(1_001));
    let (view, cx) = open(&source, cx);
    settle(&view, cx);
    assert_eq!(count(&view, cx), 0);
    view.read_with(cx, |editor, _| assert_eq!(editor.layout.borrow().paragraph_text(2), Some("graph TD; A-->B;")));
}

#[gpui::test]
fn selecting_and_copying_a_diagram_copies_its_original_source(cx: &mut TestAppContext) {
    let (view, cx) = open(SOURCE, cx);
    settle(&view, cx);
    assert_picture(&view, cx);
    for mode in [Mode::LivePreview, Mode::Reading, Mode::Source] {
        view.update(cx, |editor, cx| editor.set_mode(mode, cx));
        press(&view, cx, "secondary-a");
        press(&view, cx, "secondary-c");
        view.read_with(cx, |editor, cx| {
            assert_eq!(editor.text(), SOURCE);
            assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).as_deref(), Some(SOURCE));
        });
        go(&view, cx, 0);
    }
}

#[gpui::test]
#[ignore = "manual editor timing"]
fn benchmark_100_node_diagram(cx: &mut TestAppContext) {
    let mut source = "Before\n```mermaid\ngraph LR\n".to_owned();
    for node in 1..100 {
        writeln!(source, "N{} --> N{node}", node - 1).unwrap();
    }
    source.push_str("```\nAfter");
    let (view, cx) = open(&source, cx);
    let started = Instant::now();
    paint(&view, cx);
    let first = started.elapsed();
    cx.run_until_parked();
    paint(&view, cx);
    let ready = started.elapsed();
    let _ = picture(&view, cx);
    go(&view, cx, source.len());
    let started = Instant::now();
    press(&view, cx, "x");
    let typing = started.elapsed();
    let started = Instant::now();
    paint(&view, cx);
    eprintln!(
        "Mermaid 100 nodes: first frame {first:?}, picture {ready:?}, typed below {typing:?}, unchanged {:?}",
        started.elapsed()
    );
    assert_eq!(count(&view, cx), 1);
}
