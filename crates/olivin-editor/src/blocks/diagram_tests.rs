use std::fmt::Write as _;
use std::time::Instant;

use std::cell::RefCell;

use gpui::{
    AnyView, Entity, Keystroke, Modifiers, MouseDownEvent, MouseUpEvent, ScrollDelta, ScrollWheelEvent, TestAppContext,
    TouchPhase, VisualTestContext,
};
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
fn a_diagram_of_more_than_a_thousand_lines_is_drawn(cx: &mut TestAppContext) {
    let source = format!("Before\n```mermaid\ngraph TD\n{}A-->B\n```\nAfter", "%% a comment\n".repeat(1_001));
    let (view, cx) = open(&source, cx);
    settle(&view, cx);
    assert_eq!(count(&view, cx), 1);
    assert_picture(&view, cx);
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

// Links, pan and zoom, and the picture of a diagram.

const LINKED: &str = "Before\n```mermaid\ngraph TD\n  A[Site] --> B[Other]\n  B --> C[Third]\n  D[Script] --> C\n  click A \"https://example.com\" \"A tip\"\n  click B href \"Other note#Part\"\n  class C internal-link;\n  click D call run()\n```\nAfter";

fn plain_settings() -> Settings {
    let color = gpui::black();
    Settings {
        width: px(800.),
        editor_scale: 1.,
        device_scale: 1.,
        text: color,
        muted: color,
        surface: color,
        border: color,
    }
}

fn targets(body: &str) -> Vec<Target> {
    let source = format!("graph TD\n  A[Text] --> B[Two]\n  {body}");
    let picture = render(plain_settings(), &source).unwrap_or_else(|error| panic!("{body}: {error}"));
    picture.links.iter().map(|link| link.target.clone()).collect()
}

fn note(name: &str) -> Target {
    Target::Note(name.into())
}

fn url(address: &str) -> Target {
    Target::Url(address.into())
}

#[test]
fn every_form_of_click_and_the_class_make_a_link() {
    let site = url("https://example.com");
    for (body, expected) in [
        ("click A \"https://example.com\"", vec![site.clone()]),
        ("click A \"https://example.com\" \"A tip\"", vec![site.clone()]),
        ("click A href \"https://example.com\"", vec![site.clone()]),
        ("click A href \"https://example.com\" \"A tip\"", vec![site.clone()]),
        ("click A href \"https://example.com\" \"A tip\" _blank", vec![site.clone()]),
        ("CLICK A HREF \"https://example.com\"", vec![site.clone()]),
        ("click A \"mailto:me@example.com\"", vec![url("mailto:me@example.com")]),
        ("click A \"Other note\"", vec![note("Other note")]),
        ("click A \"Other note#Part\"", vec![note("Other note#Part")]),
        ("class A internal-link;", vec![note("Text")]),
        ("class A,B internal-link", vec![note("Text"), note("Two")]),
        ("C[Third]:::internal-link --> A", vec![note("Third")]),
        ("C((Round note)):::internal-link --> A", vec![note("Round note")]),
        ("class A internal-link\n  click A \"https://example.com\"", vec![site.clone()]),
        ("click A call run()", vec![]),
        ("click A call run() \"A tip\"", vec![]),
        ("click A run", vec![]),
        ("click A run \"A tip\"", vec![]),
        ("class A other", vec![]),
    ] {
        let mut found = targets(body);
        found.sort_by_key(|target| format!("{target:?}"));
        let mut expected = expected;
        expected.sort_by_key(|target| format!("{target:?}"));
        assert_eq!(found, expected, "{body}");
    }
}

#[test]
fn the_areas_of_links_lie_on_their_nodes() {
    let picture = render(plain_settings(), "graph TD\n  A[Site] --> B[Other]\n  click A \"https://a.org\"").unwrap();
    let [link] = picture.links.as_slice() else { panic!("{:?}", picture.links) };
    let (width, height) = (picture.tree.size().width(), picture.tree.size().height());
    let area = link.area;
    assert!(area.size.width > 20. && area.size.height > 10., "{area:?}");
    assert!(area.origin.x >= 0. && area.origin.y >= 0., "{area:?}");
    assert!(area.origin.x + area.size.width <= width && area.origin.y + area.size.height <= height, "{area:?}");
    // The second node is lower than the first, and has no link.
    assert!(area.origin.y + area.size.height < height - 10.);
}

fn frame(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    paint(view, cx);
    cx.update(|window, _| window.refresh());
}

fn rooms_of(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<Room> {
    cx.update(|window, app| rooms(view.read(app), window))
}

fn start_of(source: &str) -> usize {
    source.find("```mermaid").unwrap()
}

fn view_of(view: &Entity<Editor>, cx: &mut VisualTestContext) -> View {
    view.read_with(cx, |editor, _| editor.state.borrow().diagram.blocks.values().next().unwrap().view)
}

fn centre_of(link: &Target, view: &Entity<Editor>, cx: &mut VisualTestContext) -> Point<Pixels> {
    let room = rooms_of(view, cx).remove(0);
    let (area, ..) = room.links.iter().find(|(_, target, _)| target == link).unwrap();
    room.bounds.origin + area.center()
}

fn linked(
    mode: Mode,
    cx: &mut TestAppContext,
) -> (Entity<Editor>, &mut VisualTestContext, Rc<RefCell<Vec<EditorEvent>>>) {
    let (view, cx) = open(LINKED, cx);
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| {
        app.subscribe(&view, move |_, event: &EditorEvent, _| sink.borrow_mut().push(event.clone())).detach();
    });
    view.update(cx, |editor, cx| editor.set_mode(mode, cx));
    settle(&view, cx);
    (view, cx, log)
}

fn only(log: &Rc<RefCell<Vec<EditorEvent>>>, expected: &EditorEvent) {
    // The listeners can run once for each simulated event.
    assert!(!log.borrow().is_empty(), "nothing was sent");
    assert!(log.borrow().iter().all(|event| event == expected), "{:?}", log.borrow());
}

fn link_event(name: &str, heading: Option<&str>, range: Range<usize>) -> EditorEvent {
    EditorEvent::OpenLink(Link {
        kind: LinkKind::Wiki,
        target: name.into(),
        heading: heading.map(Into::into),
        alias: None,
        embed: false,
        range,
    })
}

#[gpui::test]
fn a_secondary_click_on_a_link_opens_it_while_editing(cx: &mut TestAppContext) {
    let (view, cx, log) = linked(Mode::LivePreview, cx);
    let range = start_of(LINKED)..start_of(LINKED) + LINKED.rfind("```").unwrap() - start_of(LINKED) + 3;
    for (target, expected) in [
        (url("https://example.com"), EditorEvent::OpenUrl("https://example.com".into())),
        (note("Other note#Part"), link_event("Other note", Some("Part"), range.clone())),
        (note("Third"), link_event("Third", None, range.clone())),
    ] {
        log.borrow_mut().clear();
        let at = centre_of(&target, &view, cx);
        cx.simulate_click(at, Modifiers::secondary_key());
        frame(&view, cx);
        only(&log, &expected);
        assert_eq!(view.read_with(cx, |editor, _| editor.cursor()), 0, "the caret stays where it was");
        assert_picture(&view, cx);
    }
    // The node with a script has no link.
    assert_eq!(rooms_of(&view, cx)[0].links.len(), 3);
}

#[gpui::test]
fn a_click_on_a_link_opens_it_in_reading_without_a_key(cx: &mut TestAppContext) {
    let (view, cx, log) = linked(Mode::Reading, cx);
    let at = centre_of(&url("https://example.com"), &view, cx);
    cx.simulate_click(at, Modifiers::none());
    frame(&view, cx);
    only(&log, &EditorEvent::OpenUrl("https://example.com".into()));
    log.borrow_mut().clear();
    let at = centre_of(&note("Third"), &view, cx);
    cx.simulate_click(at, Modifiers::none());
    frame(&view, cx);
    assert!(log.borrow().iter().all(|event| matches!(event, EditorEvent::OpenLink(link) if link.target == "Third")));
    assert!(!log.borrow().is_empty());
}

#[gpui::test]
fn a_click_without_the_key_puts_the_caret_in_and_a_click_beside_a_link_opens_nothing(cx: &mut TestAppContext) {
    let (view, cx, log) = linked(Mode::LivePreview, cx);
    let at = centre_of(&url("https://example.com"), &view, cx);
    cx.simulate_click(at, Modifiers::none());
    frame(&view, cx);
    assert!(log.borrow().is_empty(), "{:?}", log.borrow());
    assert_eq!(view.read_with(cx, |editor, _| editor.cursor()), LINKED.find("graph").unwrap());
    for mode in [Mode::LivePreview, Mode::Reading] {
        view.update(cx, |editor, cx| {
            editor.set_mode(mode, cx);
            editor.move_to(0, cx);
        });
        settle(&view, cx);
        let room = rooms_of(&view, cx).remove(0);
        // A corner of the room, and the empty row between the nodes.
        let beside = [
            room.bounds.origin + point(px(3.), px(3.)),
            room.bounds.origin + point(room.bounds.size.width - px(3.), room.bounds.size.height - px(3.)),
        ];
        for at in beside {
            assert!(room.links.iter().all(|(area, ..)| !area.contains(&(at - room.bounds.origin))));
            cx.simulate_click(at, Modifiers::secondary_key());
            frame(&view, cx);
            cx.simulate_click(at, Modifiers::none());
            frame(&view, cx);
        }
        assert!(log.borrow().is_empty(), "{mode:?}: {:?}", log.borrow());
    }
}

#[gpui::test]
fn the_pointer_is_a_hand_over_a_link_only(cx: &mut TestAppContext) {
    let (view, cx, _) = linked(Mode::LivePreview, cx);
    let at = centre_of(&note("Third"), &view, cx);
    let hand =
        |at: Point<Pixels>, cx: &mut VisualTestContext| cx.update(|window, app| link_at(view.read(app), window, at));
    assert_eq!(hand(at, cx), Some(note("Third")));
    let room = rooms_of(&view, cx).remove(0);
    assert_eq!(hand(room.bounds.origin + point(px(3.), px(3.)), cx), None);
    assert_eq!(hand(point(px(1.), px(1.)), cx), None);
}

fn button(name: &'static str, view: &Entity<Editor>, cx: &mut VisualTestContext) {
    let at = cx.debug_bounds(name).unwrap().center();
    cx.simulate_click(at, Modifiers::none());
    frame(view, cx);
}

#[gpui::test]
fn three_buttons_zoom_and_give_the_first_size_back(cx: &mut TestAppContext) {
    let (view, cx) = open(SOURCE, cx);
    settle(&view, cx);
    let height = view.read_with(cx, |editor, _| editor.layout.borrow().paragraph_heights()[1]);
    frame(&view, cx);
    assert!(view_of(&view, cx).is_first());
    button("diagram-larger", &view, cx);
    assert_eq!(view_of(&view, cx).zoom, STEP);
    button("diagram-larger", &view, cx);
    assert_eq!(view_of(&view, cx).zoom, STEP * STEP);
    button("diagram-smaller", &view, cx);
    assert_eq!(view_of(&view, cx).zoom, STEP);
    button("diagram-smaller", &view, cx);
    assert!(view_of(&view, cx).is_first(), "the first size is exact");
    button("diagram-smaller", &view, cx);
    assert_eq!(view_of(&view, cx).zoom, 1. / STEP);
    button("diagram-larger", &view, cx);
    button("diagram-larger", &view, cx);
    button("diagram-first", &view, cx);
    assert!(view_of(&view, cx).is_first());
    view.read_with(cx, |editor, _| {
        assert_eq!(editor.cursor(), 0, "a button does not put the caret into the code");
        assert_eq!(editor.layout.borrow().paragraph_heights()[1], height, "the room keeps its height");
    });
    assert_picture(&view, cx);
}

#[gpui::test]
fn the_room_keeps_its_height_at_every_zoom(cx: &mut TestAppContext) {
    let (view, cx) = open(SOURCE, cx);
    settle(&view, cx);
    let start = start_of(SOURCE);
    let heights = |view: &Entity<Editor>, cx: &mut VisualTestContext| {
        view.read_with(cx, |editor, _| editor.layout.borrow().paragraph_heights().to_vec())
    };
    let first = heights(&view, cx);
    for factor in [4., 0.1, 30.] {
        view.update(cx, |editor, cx| editor.diagram_zoom(start, factor, None, cx));
        settle(&view, cx);
        assert_eq!(heights(&view, cx), first, "{factor}");
    }
}

fn wheel(at: Point<Pixels>, dy: f32, modifiers: Modifiers) -> ScrollWheelEvent {
    ScrollWheelEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        modifiers,
        touch_phase: TouchPhase::Moved,
    }
}

#[gpui::test]
fn the_wheel_with_the_key_zooms_at_the_pointer_and_the_wheel_alone_scrolls_the_note(cx: &mut TestAppContext) {
    // A note longer than the window, so that the wheel has something to scroll.
    let source = format!("{SOURCE}{}", "\nline".repeat(200));
    let (view, cx) = open(&source, cx);
    settle(&view, cx);
    frame(&view, cx);
    let room = rooms_of(&view, cx).remove(0);
    let at = room.bounds.origin + point(room.bounds.size.width / 2. + px(20.), px(30.));
    let scroll =
        |view: &Entity<Editor>, cx: &mut VisualTestContext| view.read_with(cx, |editor, _| editor.scroll.get());
    cx.simulate_event(wheel(at, -80., Modifiers::none()));
    assert!(scroll(&view, cx) > px(0.), "the wheel alone goes on to the note");
    assert!(view_of(&view, cx).is_first());
    view.update(cx, |editor, _| editor.scroll.set(px(0.)));
    frame(&view, cx);
    let before = view_of(&view, cx);
    let geometry = {
        let room = rooms_of(&view, cx).remove(0);
        view.read_with(cx, |editor, _| {
            let state = editor.state.borrow();
            let picture = state.diagram.blocks.values().next().unwrap().result.as_ref().unwrap().as_ref().unwrap();
            Geometry::new(picture, room.bounds.size.width)
        })
    };
    cx.simulate_event(wheel(at, 60., Modifiers::secondary_key()));
    let after = view_of(&view, cx);
    assert_eq!(scroll(&view, cx), px(0.), "the wheel with the key does not scroll");
    assert!(after.zoom > 1.);
    // The point of the picture under the pointer stays under it, unless the edge stopped the move.
    let inside = at - room.bounds.origin;
    let world = |view: View| {
        let origin = view.origin(&geometry);
        point((inside.x - origin.x) / view.zoom, (inside.y - origin.y) / view.zoom)
    };
    // Narrower than its room, the picture stays in the middle across; down it keeps the point.
    assert_eq!(after.shift.x, px(0.), "{after:?}");
    assert!((world(before).y - world(after).y).abs() < px(0.5), "{before:?} {after:?}");
    // The other way zooms out again.
    cx.simulate_event(wheel(at, -60., Modifiers::secondary_key()));
    assert!(view_of(&view, cx).is_first());
}

#[gpui::test]
fn a_drag_moves_a_diagram_that_is_larger_than_its_room_and_stops_at_its_edges(cx: &mut TestAppContext) {
    let (view, cx) = open(SOURCE, cx);
    settle(&view, cx);
    frame(&view, cx);
    let start = start_of(SOURCE);
    let room = rooms_of(&view, cx).remove(0);
    let from = room.bounds.center();
    // At the first size nothing moves, and the press goes on to put the caret in.
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    frame(&view, cx);
    cx.simulate_mouse_move(from + point(px(40.), px(30.)), Some(MouseButton::Left), Modifiers::none());
    cx.simulate_mouse_up(from, MouseButton::Left, Modifiers::none());
    frame(&view, cx);
    assert!(view_of(&view, cx).is_first());
    view.update(cx, |editor, cx| editor.move_to(0, cx));
    view.update(cx, |editor, cx| editor.diagram_zoom(start, 4., None, cx));
    settle(&view, cx);
    let zoomed = view_of(&view, cx);
    assert_eq!(zoomed.shift, point(px(0.), px(0.)));
    cx.simulate_mouse_down(from, MouseButton::Left, Modifiers::none());
    frame(&view, cx);
    for step in [(10., 7.), (30., 21.)] {
        cx.simulate_mouse_move(from + point(px(step.0), px(step.1)), Some(MouseButton::Left), Modifiers::none());
        frame(&view, cx);
    }
    let moved = view_of(&view, cx);
    assert_eq!(moved.zoom, zoomed.zoom);
    let geometry = view.read_with(cx, |editor, _| {
        let state = editor.state.borrow();
        let picture = state.diagram.blocks.values().next().unwrap().result.as_ref().unwrap().as_ref().unwrap();
        Geometry::new(picture, room.bounds.size.width)
    });
    let reach_y = (geometry.fitted.height * moved.zoom - geometry.room.height) / 2.;
    let reach_x = (geometry.fitted.width * moved.zoom - geometry.room.width) / 2.;
    assert_eq!(moved.shift.x, px(30.).min(reach_x.max(px(0.))));
    assert_eq!(moved.shift.y, px(21.).min(reach_y.max(px(0.))));
    assert!(moved.shift.x > px(0.) || moved.shift.y > px(0.));
    // Far beyond the room, at the corner of the window, it stops at the edge; the button released outside ends the drag.
    let corner = point(px(WIDTH - 2.), px(HEIGHT - 2.));
    cx.simulate_mouse_move(corner, Some(MouseButton::Left), Modifiers::none());
    frame(&view, cx);
    let far = view_of(&view, cx);
    assert_eq!((far.shift.x, far.shift.y), (reach_x.max(px(0.)), reach_y.max(px(0.))));
    cx.simulate_mouse_up(point(px(5000.), px(5000.)), MouseButton::Left, Modifiers::none());
    frame(&view, cx);
    assert!(view.read_with(cx, |editor, _| editor.state.borrow().diagram.drag.is_none()));
    cx.simulate_mouse_move(from, Some(MouseButton::Left), Modifiers::none());
    frame(&view, cx);
    assert_eq!(view_of(&view, cx), far, "after the release the pointer moves nothing");
    // The caret stayed out of the code through all of it.
    assert_eq!(view.read_with(cx, |editor, _| editor.cursor()), 0);
}

#[gpui::test]
fn a_double_click_gives_the_first_size_back(cx: &mut TestAppContext) {
    let (view, cx) = open(SOURCE, cx);
    settle(&view, cx);
    frame(&view, cx);
    let start = start_of(SOURCE);
    view.update(cx, |editor, cx| editor.diagram_zoom(start, 3., None, cx));
    frame(&view, cx);
    assert!(!view_of(&view, cx).is_first());
    let at = rooms_of(&view, cx).remove(0).bounds.center();
    for count in [1, 2] {
        cx.simulate_event(MouseDownEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: count,
            first_mouse: false,
        });
        cx.simulate_event(MouseUpEvent {
            position: at,
            modifiers: Modifiers::none(),
            button: MouseButton::Left,
            click_count: count,
        });
        frame(&view, cx);
    }
    assert!(view_of(&view, cx).is_first());
    assert!(view.read_with(cx, |editor, _| editor.state.borrow().diagram.drag.is_none()));
}

#[gpui::test]
fn the_part_in_view_is_made_again_off_the_main_thread_and_stays_sharp(cx: &mut TestAppContext) {
    let (view, cx) = open(SOURCE, cx);
    settle(&view, cx);
    let start = start_of(SOURCE);
    let zooms = |view: &Entity<Editor>, cx: &mut VisualTestContext| {
        view.read_with(cx, |editor, _| editor.state.borrow().diagram.zooms)
    };
    assert_eq!(zooms(&view, cx), 0, "the first size needs no second picture");
    view.update(cx, |editor, cx| editor.diagram_zoom(start, 6., None, cx));
    paint(&view, cx);
    assert_eq!(zooms(&view, cx), 0, "the job runs in the background");
    view.read_with(cx, |editor, _| {
        let state = editor.state.borrow();
        let block = state.diagram.blocks.values().next().unwrap();
        assert!(block.zoomed.is_none() && block.zooming.is_some());
    });
    cx.run_until_parked();
    paint(&view, cx);
    assert_eq!(zooms(&view, cx), 1);
    view.read_with(cx, |editor, _| {
        let state = editor.state.borrow();
        let block = state.diagram.blocks.values().next().unwrap();
        let zoomed = block.zoomed.as_ref().unwrap();
        assert_eq!(zoomed.view, block.view);
        let picture = block.result.as_ref().unwrap().as_ref().unwrap();
        let geometry = Geometry::new(picture, state.diagram.settings.unwrap().width);
        let image = zoomed.image.as_ref().unwrap();
        let scale = state.diagram.settings.unwrap().device_scale;
        let made = image.size(0);
        assert_eq!(made.width.0, (f32::from(geometry.room.width) * scale).ceil() as i32);
        assert_eq!(made.height.0, (f32::from(geometry.room.height) * scale).ceil() as i32);
        // At six times the size the picture holds the lines of the diagram: its pixels are not all clear.
        assert!(image.as_bytes(0).unwrap().chunks(4).any(|pixel| pixel[3] > 0));
    });
    for _ in 0..10 {
        paint(&view, cx);
        cx.run_until_parked();
    }
    assert_eq!(zooms(&view, cx), 1, "a frame with no change makes nothing");
    assert_eq!(count(&view, cx), 1, "the diagram itself is not made again");
    view.update(cx, |editor, cx| editor.diagram_zoom(start, 2., None, cx));
    settle(&view, cx);
    assert_eq!(zooms(&view, cx), 2);
    view.update(cx, |editor, cx| editor.diagram_change(start, Change::First, cx));
    settle(&view, cx);
    assert_eq!(zooms(&view, cx), 2, "the first size is the picture the diagram already has");
    assert_eq!(count(&view, cx), 1);
}

#[gpui::test]
fn a_zoomed_view_is_painted_and_survives_edits_and_theme_changes(cx: &mut TestAppContext) {
    let (view, cx) = open(SOURCE, cx);
    settle(&view, cx);
    let start = start_of(SOURCE);
    view.update(cx, |editor, cx| editor.diagram_zoom(start, 5., None, cx));
    settle(&view, cx);
    let zoom = view_of(&view, cx);
    // An edit above moves the block; the view moves with it.
    view.update(cx, |editor, cx| {
        let changed = editor.buffer.replace_range(0..0, "x");
        editor.after_edit(changed, cx);
    });
    settle(&view, cx);
    assert_eq!(view_of(&view, cx), zoom);
    // A theme switch makes the picture again; the zoom stays, and the part in view follows.
    cx.update(|_, cx| set_theme_mode(ThemeMode::Light, cx));
    settle(&view, cx);
    assert_eq!(view_of(&view, cx), zoom);
    view.read_with(cx, |editor, _| {
        let state = editor.state.borrow();
        let block = state.diagram.blocks.values().next().unwrap();
        assert_eq!(block.zoomed.as_ref().map(|zoomed| zoomed.view), Some(zoom));
    });
}

#[test]
fn the_views_of_dropped_blocks_come_back_with_their_fences() {
    let source = "```mermaid\ngraph TD\n```";
    let mut buffer = Buffer::new(source.into());
    let syntax = olivin_markdown::syntax::syntax(source);
    let mut state = State::default();
    state.advance(&buffer);
    let scan = |state: &mut State| {
        state.begin();
        for (index, line) in syntax.lines.iter().enumerate().filter(|(_, l)| l.kind == LineKind::Fence) {
            state.fence(&syntax, source, index, line);
        }
        state.end(&[]);
    };
    scan(&mut state);
    let view = View { zoom: 2., shift: point(px(3.), px(4.)) };
    state.blocks.get_mut(&0).unwrap().view = view;
    buffer.insert("a");
    buffer.insert("b");
    state.advance(&buffer);
    assert!(state.blocks.is_empty());
    scan(&mut state);
    assert_eq!(state.blocks.get(&0).unwrap().view, view);
    assert!(state.kept.is_empty());
}

#[test]
fn zooming_keeps_the_point_under_the_pointer_and_the_picture_in_its_room() {
    let picture = render(plain_settings(), "graph TD; A-->B;").unwrap();
    let geometry = Geometry::new(&picture, px(700.));
    let first = View::default();
    assert_eq!(first.origin(&geometry).y, PAD);
    assert!((first.origin(&geometry).x - (px(700.) - geometry.fitted.width) / 2.).abs() < px(0.01));
    let anchor = point(px(300.), px(40.));
    let zoomed = first.zoomed(&geometry, 5., anchor);
    let world = |view: View| {
        let origin = view.origin(&geometry);
        point((anchor.x - origin.x) / view.zoom, (anchor.y - origin.y) / view.zoom)
    };
    // It is larger than the room only in height here, so only that axis can keep its point.
    assert!((world(first).y - world(zoomed).y).abs() < px(0.5), "{zoomed:?}");
    assert_eq!(zoomed.shift.x, px(0.));
    let big = first.zoomed(&geometry, 1000., anchor);
    assert!(big.zoom <= ZOOM.1 && big.zoom > 100.);
    assert!(first.zoomed(&geometry, 1e-9, anchor).zoom >= ZOOM.0);
    // However far it is moved, the picture keeps covering its room.
    let moved = View { zoom: 4., shift: point(px(1e6), px(-1e6)) }.clamped(&geometry);
    let origin = moved.origin(&geometry);
    assert_eq!(moved.shift.x, px(0.), "narrower than the room, it stays in the middle");
    assert!(origin.y <= px(0.) && origin.y >= geometry.room.height - geometry.fitted.height * 4. - px(0.01));
    assert_eq!(zoomed.zoomed(&geometry, 1. / 5., anchor), first);
}

#[gpui::test]
fn the_diagram_at_a_place_is_a_picture_in_the_colours_of_the_theme(cx: &mut TestAppContext) {
    let (view, cx) = open(LINKED, cx);
    let inside = LINKED.find("A[Site]").unwrap();
    assert!(view.read_with(cx, |editor, _| editor.drawn_at(inside)).is_none(), "not drawn yet");
    cx.update(|_, cx| set_theme_mode(ThemeMode::Dark, cx));
    settle(&view, cx);
    let at = |offset: usize, view: &Entity<Editor>, cx: &mut VisualTestContext| {
        view.read_with(cx, |editor, _| editor.drawn_at(offset))
    };
    let dark = at(inside, &view, cx).unwrap().svg;
    assert!(dark.starts_with("<svg") && dark.contains("Site"), "{dark}");
    assert!(dark.contains("<a ") && dark.contains("https://example.com"));
    assert!(usvg::Tree::from_str(&dark, &usvg::Options::default()).is_ok());
    // The fences count as the diagram, the text around it does not.
    assert!(at(start_of(LINKED), &view, cx).is_some());
    assert!(at(LINKED.rfind("```").unwrap() + 3, &view, cx).is_some());
    assert!(at(0, &view, cx).is_none());
    assert!(at(LINKED.find("After").unwrap(), &view, cx).is_none());
    assert!(at(LINKED.len() + 100, &view, cx).is_none());
    cx.update(|_, cx| set_theme_mode(ThemeMode::Light, cx));
    settle(&view, cx);
    let light = at(inside, &view, cx).unwrap().svg;
    assert_ne!(dark, light, "the picture follows the theme");
    assert_eq!(count(&view, cx), 2);
}

#[gpui::test]
fn a_diagram_with_an_error_or_in_another_language_is_no_picture(cx: &mut TestAppContext) {
    let source = SOURCE.replace("A-->B;", "A--");
    let (view, cx) = open(&source, cx);
    settle(&view, cx);
    assert!(view.read_with(cx, |editor, _| editor.drawn_at(source.find("A--").unwrap())).is_none());
    assert!(rooms_of(&view, cx).is_empty());
    view.update(cx, |editor, cx| editor.set_text("```rust\nfn main() {}\n```".into(), cx));
    settle(&view, cx);
    assert!(view.read_with(cx, |editor, _| editor.drawn_at(10)).is_none());
}

#[gpui::test]
fn source_mode_has_no_room_over_the_code(cx: &mut TestAppContext) {
    let (view, cx) = open(LINKED, cx);
    settle(&view, cx);
    assert_eq!(rooms_of(&view, cx).len(), 1);
    view.update(cx, |editor, cx| editor.set_mode(Mode::Source, cx));
    frame(&view, cx);
    assert!(rooms_of(&view, cx).is_empty());
    view.update(cx, |editor, cx| editor.set_mode(Mode::LivePreview, cx));
    go(&view, cx, LINKED.find("A[Site]").unwrap());
    assert!(rooms_of(&view, cx).is_empty(), "the code shows while the caret is in it");
}

#[gpui::test]
fn d1fix_a_drag_from_a_link_moves_the_diagram_and_a_click_opens_it(cx: &mut TestAppContext) {
    let (view, cx, log) = linked(Mode::Reading, cx);
    assert_eq!(rooms_of(&view, cx)[0].links[0].2, Some("A tip".into()), "the tooltip of the link");
    let start = start_of(LINKED);
    view.update(cx, |editor, cx| editor.diagram_zoom(start, 3., None, cx));
    frame(&view, cx);
    let room = rooms_of(&view, cx).remove(0);
    let (area, target, _) = room.links[0].clone();
    let at = room.bounds.origin + area.center();
    let before = view_of(&view, cx);
    cx.simulate_mouse_down(at, MouseButton::Left, Modifiers::none());
    frame(&view, cx);
    cx.simulate_mouse_move(at + point(px(40.), px(30.)), Some(MouseButton::Left), Modifiers::none());
    frame(&view, cx);
    cx.simulate_mouse_up(at + point(px(40.), px(30.)), MouseButton::Left, Modifiers::none());
    frame(&view, cx);
    assert!(log.borrow().is_empty(), "a drag opens nothing: {:?}", log.borrow());
    assert_ne!(view_of(&view, cx).shift, before.shift);
    let at = centre_of(&target, &view, cx);
    cx.simulate_click(at, Modifiers::none());
    frame(&view, cx);
    // Zoomed, another link may be the first one in the room.
    only(&log, &event_of(&target, start..start + room.length));
}
