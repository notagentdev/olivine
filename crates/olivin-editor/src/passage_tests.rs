use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    AnyView, Bounds, Entity, Modifiers, Pixels, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase,
    VisualTestContext, point, px, size,
};
use olivin_core::Link;

use crate::{Editor, EditorEvent, Embed, Mention, Mode, init};

const WIDTH: f32 = 800.;
const HEIGHT: f32 = 600.;
const NOTE: &str = "before\n![[Note#Part]]\nnext";
const EMBED: usize = "before\n".len();

fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    paint(&view, cx);
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
}

fn focus(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    let handle = view.read_with(cx, |view, _| view.focus_handle.clone());
    cx.update(|window, _| window.focus(&handle));
    paint(view, cx);
}

fn set_embed(view: &Entity<Editor>, cx: &mut VisualTestContext, text: &str) -> Link {
    let link = view.update(cx, |editor, cx| {
        let link = editor.embeds().remove(0);
        editor.set_embeds(vec![(link.clone(), Embed::Note { name: "Note".into(), text: text.into() })], cx);
        link
    });
    paint(view, cx);
    paint(view, cx);
    link
}

fn source(view: &Entity<Editor>, cx: &mut TestAppContext) -> String {
    view.read_with(cx, |editor, _| editor.text().into())
}

fn caret(view: &Entity<Editor>, cx: &mut TestAppContext) -> usize {
    view.read_with(cx, |editor, _| editor.buffer.cursor())
}

fn embed(view: &Entity<Editor>, cx: &mut TestAppContext) -> (Bounds<Pixels>, Entity<Editor>) {
    view.read_with(cx, |editor, _| editor.embed_passage(EMBED)).unwrap()
}

fn events(view: &Entity<Editor>, cx: &mut TestAppContext) -> Rc<RefCell<Vec<EditorEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|app| app.subscribe(view, move |_, event, _| sink.borrow_mut().push(event.clone())).detach());
    log
}

fn click(bounds: Bounds<Pixels>, x: f32, cx: &mut VisualTestContext) {
    cx.simulate_click(point(bounds.left() + px(x), bounds.top() + px(5.)), Modifiers::none());
}

fn key(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    paint(view, cx);
}

fn wheel(view: &Entity<Editor>, cx: &mut VisualTestContext, dy: f32) {
    cx.simulate_event(ScrollWheelEvent {
        position: point(px(200.), px(220.)),
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    paint(view, cx);
    paint(view, cx);
}

#[gpui::test]
fn an_embedded_note_inherits_tab_width_and_reshapes_when_it_changes(cx: &mut TestAppContext) {
    let (host, cx) = open(NOTE, cx);
    host.update(cx, |editor, cx| editor.set_tab_width(2, cx));
    set_embed(&host, cx, "\ttext");
    let (_, child) = embed(&host, cx);
    let width = |cx: &mut TestAppContext| {
        child.read_with(cx, |editor, _| {
            let layout = editor.layout.borrow();
            layout.caret(1).x - layout.caret(0).x
        })
    };
    let before = width(cx);
    assert!(before > px(0.));
    assert_eq!(child.read_with(cx, |editor, _| editor.tab_width()), 2);
    host.update(cx, |editor, cx| editor.set_tab_width(8, cx));
    paint(&host, cx);
    assert_eq!(child.read_with(cx, |editor, _| editor.tab_width()), 8);
    assert!((width(cx) - before * 4.).abs() < px(0.05));
}

#[gpui::test]
fn removing_a_focused_passage_returns_typing_to_the_note(cx: &mut TestAppContext) {
    let (host, cx) = open(NOTE, cx);
    focus(&host, cx);
    set_embed(&host, cx, "# Head\nbody");
    let (bounds, child) = embed(&host, cx);
    click(bounds, 110., cx);
    paint(&host, cx);
    cx.update(|window, app| {
        window.dispatch_action(Box::new(crate::layout::fold::ToggleFold), app);
        window.dispatch_action(Box::new(crate::layout::fold::FoldMore), app);
    });
    assert!(child.read_with(cx, |v, _| v.folds().is_empty()));
    host.update(cx, |v, cx| v.set_embeds(Vec::new(), cx));
    paint(&host, cx);
    cx.simulate_input("X");
    assert_eq!(source(&host, cx), format!("X{NOTE}"));
    assert_eq!(source(&child, cx), "# Head\nbody");
}

#[gpui::test]
fn editing_a_repeated_embed_updates_both_live_copies_once(cx: &mut TestAppContext) {
    let note = format!("{NOTE}\n![[Note#Part]]");
    let (host, cx) = open(&note, cx);
    let link = set_embed(&host, cx, "body");
    let (bounds, first) = embed(&host, cx);
    let (_, second) = host.read_with(cx, |v, _| v.embed_passage(NOTE.len() + 1)).unwrap();
    let log = events(&host, cx);
    click(bounds, 110., cx);
    paint(&host, cx);
    cx.simulate_input("!");
    paint(&host, cx);
    assert_eq!(source(&first, cx), "body!");
    assert_eq!(source(&second, cx), "body!");
    assert_eq!(source(&host, cx), note);
    let edits =
        log.borrow().iter().filter(|e| matches!(e, EditorEvent::EmbedEdited { .. })).cloned().collect::<Vec<_>>();
    assert_eq!(edits, [EditorEvent::EmbedEdited { link, text: "body!".into() }]);
}

#[gpui::test]
fn embed_input_undo_escape_and_save_stay_with_the_focused_buffer(cx: &mut TestAppContext) {
    let (host, cx) = open(NOTE, cx);
    focus(&host, cx);
    cx.simulate_input("X");
    let note = source(&host, cx);
    host.update(cx, |editor, cx| editor.move_to(1, cx));
    let link = set_embed(&host, cx, "body");
    let (bounds, child) = host.read_with(cx, |editor, _| editor.embed_passage(EMBED + 1)).unwrap();
    let log = events(&host, cx);
    click(bounds, 110., cx);
    paint(&host, cx);
    assert_eq!(caret(&child, cx), 4, "the click puts the caret at the end of the body");
    key(&host, cx, "right right");
    cx.simulate_input("!");
    assert_eq!(source(&child, cx), "body!");
    assert_eq!(source(&host, cx), note);
    assert_eq!(caret(&host, cx), 1);
    assert!(
        matches!(log.borrow().as_slice(), [EditorEvent::EmbedEdited { link: edited, text }] if edited == &link && text == "body!")
    );
    key(&host, cx, "secondary-s");
    assert!(matches!(log.borrow().last(), Some(EditorEvent::SaveRequested)));
    key(&host, cx, "secondary-z");
    assert_eq!(source(&child, cx), "body");
    assert_eq!(source(&host, cx), note);
    key(&host, cx, "escape");
    cx.simulate_input("Y");
    assert_eq!(source(&host, cx), format!("XY{NOTE}"));
    key(&host, cx, "secondary-z");
    assert_eq!(source(&host, cx), note);
}

#[gpui::test]
fn embeds_grow_and_echoes_keep_the_caret_and_undo(cx: &mut TestAppContext) {
    let (host, cx) = open(NOTE, cx);
    set_embed(&host, cx, "body");
    let (before, child) = embed(&host, cx);
    let next_y = |cx: &mut TestAppContext| host.read_with(cx, |editor, _| editor.layout.borrow().caret(NOTE.len()).y);
    let next_before = next_y(cx);
    click(before, 110., cx);
    paint(&host, cx);
    key(&host, cx, "enter");
    paint(&host, cx);
    let (after, _) = embed(&host, cx);
    let line = child.read_with(cx, |editor, _| editor.layout.borrow().line_height());
    assert!((f32::from(after.size.height - before.size.height - line)).abs() < 0.01);
    assert_eq!(next_y(cx) - next_before, after.size.height - before.size.height);
    assert_eq!(source(&child, cx), "body\n");
    set_embed(&host, cx, "body\n");
    assert_eq!(caret(&child, cx), 5);
    key(&host, cx, "secondary-z");
    assert_eq!(source(&child, cx), "body");
    set_embed(&host, cx, "é");
    assert_eq!(source(&child, cx), "é");
    assert_eq!(caret(&child, cx), "é".len());
    cx.simulate_input("!");
    assert_eq!(source(&child, cx), "é!");
}

#[gpui::test]
fn embedded_source_markup_and_nested_embed_link(cx: &mut TestAppContext) {
    let (host, cx) = open(NOTE, cx);
    set_embed(&host, cx, "![[Nested]]\n**bold**");
    let (_, child) = embed(&host, cx);
    let drawn = |line, cx: &mut TestAppContext| {
        child.read_with(cx, |editor, _| editor.layout.borrow().paragraph_text(line).map(str::to_owned))
    };
    assert_eq!(drawn(0, cx).as_deref(), Some("Nested"));
    assert_eq!(drawn(1, cx).as_deref(), Some("bold"));
    assert!(child.read_with(cx, |editor, _| editor.embed_passage(0).is_none()));
    host.update(cx, |editor, cx| editor.set_mode(Mode::Source, cx));
    paint(&host, cx);
    assert_eq!(drawn(1, cx).as_deref(), Some("**bold**"));
    assert_eq!(drawn(0, cx).as_deref(), Some("![[Nested]]"));
    click(embed(&host, cx).0, 200., cx);
    paint(&host, cx);
    cx.simulate_input("!");
    assert!(source(&child, cx).starts_with("![[Nested]]!"));
}

#[gpui::test]
fn links_in_passages_report_their_source(cx: &mut TestAppContext) {
    let (host, cx) = open(NOTE, cx);
    let embed_link = set_embed(&host, cx, "[[Other]]");
    let log = events(&host, cx);
    let (bounds, _) = embed(&host, cx);
    cx.simulate_click(point(bounds.left() + px(8.), bounds.top() + px(5.)), Modifiers::secondary_key());
    assert!(log.borrow().iter().any(|e| matches!(e, EditorEvent::OpenLinkFrom { link, from: crate::PassageSource::Embed(source) } if link.target == "Other" && source == &embed_link)), "{:?}", log.borrow());
    assert!(!log.borrow().iter().any(|e| matches!(e, EditorEvent::OpenLink(_))));
    log.borrow_mut().clear();
    set_mentions(&host, cx, mentions(1, "[[Other]]"));
    let bounds = rows(&host, cx).into_iter().find(|(group, _, _)| !group).unwrap().2;
    cx.simulate_click(point(bounds.left() + px(18.), bounds.top() + px(5.)), Modifiers::secondary_key());
    assert!(log.borrow().iter().any(|e| matches!(e, EditorEvent::OpenLinkFrom { link, from: crate::PassageSource::Mention(id) } if link.target == "Other" && id == "0")), "{:?}", log.borrow());
    assert!(!log.borrow().iter().any(|e| matches!(e, EditorEvent::OpenLink(_))));
}

#[gpui::test]
fn a_focused_embed_expands_and_a_click_in_the_note_collapses_it(cx: &mut TestAppContext) {
    let (host, cx) = open(NOTE, cx);
    set_embed(&host, cx, &"body\n".repeat(100));
    let (body, _) = embed(&host, cx);
    click(body, 110., cx);
    paint(&host, cx);
    assert!(embed(&host, cx).0.size.height > px(400.));
    let top = host.read_with(cx, |editor, _| editor.text_origin(editor.column.get()));
    cx.simulate_click(top + point(px(8.), px(5.)), Modifiers::none());
    paint(&host, cx);
    assert_eq!(embed(&host, cx).0.size.height, body.size.height);
}

fn mentions(count: usize, text: &str) -> Vec<Mention> {
    (0..count)
        .map(|i| Mention {
            id: i.to_string(),
            source: if i < 2 { "Alpha" } else { "Beta" }.into(),
            crumbs: vec!["Parent".into(), "Child".into()],
            text: text.into(),
        })
        .collect()
}

fn rows(host: &Entity<Editor>, cx: &mut TestAppContext) -> Vec<(bool, String, Bounds<Pixels>)> {
    host.read_with(cx, |editor, _| {
        editor.mention_rows().into_iter().map(|(group, id, rect)| (group, id.to_owned(), rect)).collect()
    })
}

fn live(host: &Entity<Editor>, cx: &mut TestAppContext, id: &str) -> Option<Entity<Editor>> {
    host.read_with(cx, |editor, _| editor.live_mentions().find(|(name, _)| *name == id).map(|(_, view)| view.clone()))
}

fn set_mentions(host: &Entity<Editor>, cx: &mut VisualTestContext, mentions: Vec<Mention>) {
    host.update(cx, |editor, cx| editor.set_mentions(mentions, cx));
    paint(host, cx);
    paint(host, cx);
}

#[gpui::test]
fn changing_note_settings_updates_live_embeds_and_mentions(cx: &mut TestAppContext) {
    let (host, cx) = open(NOTE, cx);
    set_embed(&host, cx, "text");
    set_mentions(&host, cx, mentions(1, "text"));
    let children = [embed(&host, cx).1, live(&host, cx, "0").unwrap()];
    host.update(cx, |editor, cx| {
        editor.set_tab_width(2, cx);
        editor.set_code_font(Some("Test Mono".into()), cx);
        editor.set_strict_line_breaks(true, cx);
        editor.set_html_paste(Some(Rc::new(|| Some("<b>paste</b>".into()))), cx);
    });
    for child in children {
        child.read_with(cx, |editor, _| {
            assert_eq!(editor.code_font.as_ref().map(|font| font.as_ref()), Some("Test Mono"));
            assert_eq!(editor.tab_width, 2);
            assert!(editor.strict_line_breaks);
            assert_eq!(editor.html_paste.as_ref().unwrap()().as_deref(), Some("<b>paste</b>"));
        });
    }
}

#[gpui::test]
fn linked_mentions_are_grouped_editable_foldable_and_outside_note_text(cx: &mut TestAppContext) {
    let (host, cx) = open("Note body", cx);
    let height = |cx: &mut TestAppContext| host.read_with(cx, |editor, _| editor.content_height().unwrap_or_default());
    let note_height = height(cx);
    assert_eq!(note_height, host.read_with(cx, |editor, _| editor.layout.borrow().height()));
    assert!(rows(&host, cx).is_empty());
    let initial = mentions(4, "body");
    set_mentions(&host, cx, initial.clone());
    let all = rows(&host, cx);
    let expected = [(true, "0"), (false, "0"), (false, "1"), (true, "2"), (false, "2"), (false, "3")];
    assert!(all.iter().map(|(group, id, _)| (*group, id.as_str())).eq(expected));
    let text_top = host.read_with(cx, |editor, _| editor.text_origin(editor.column.get()).y);
    assert!(all[0].2.top() > text_top + note_height);
    assert!(all.windows(2).all(|pair| pair[0].2.bottom() <= pair[1].2.top()));
    let full_height = height(cx);
    let log = events(&host, cx);
    click(all[2].2, 110., cx);
    paint(&host, cx);
    cx.simulate_input("!");
    assert!(
        matches!(log.borrow().as_slice(), [EditorEvent::MentionEdited { id, text }] if id == "1" && text == "body!")
    );
    let child = live(&host, cx, "1").unwrap();
    let mut echoed = initial;
    echoed[1].text.push('!');
    set_mentions(&host, cx, echoed.clone());
    assert_eq!(caret(&child, cx), 5);
    key(&host, cx, "secondary-z");
    assert_eq!(source(&child, cx), "body");
    set_mentions(&host, cx, echoed);
    assert_eq!(source(&child, cx), "body!");
    cx.simulate_click(point(all[0].2.left() + px(40.), all[0].2.top() + px(14.)), Modifiers::none());
    assert!(matches!(log.borrow().last(), Some(EditorEvent::OpenMention(id)) if id == "0"));
    click(all[0].2, 10., cx);
    paint(&host, cx);
    assert!(height(cx) < full_height);
    assert!(live(&host, cx, "1").is_none());
    assert_eq!(rows(&host, cx).len(), 4);
    click(all[0].2, 10., cx);
    paint(&host, cx);
    assert_eq!(rows(&host, cx).len(), 6);
    focus(&host, cx);
    key(&host, cx, "secondary-a");
    cx.simulate_input("Replaced");
    assert_eq!(source(&host, cx), "Replaced");
    assert_eq!(source(&live(&host, cx, "1").unwrap(), cx), "body!");
    set_mentions(&host, cx, vec![]);
    assert!(rows(&host, cx).is_empty());
    assert_eq!(height(cx), host.read_with(cx, |editor, _| editor.layout.borrow().height()));
}

#[gpui::test]
fn only_visible_mentions_and_the_focused_one_are_kept(cx: &mut TestAppContext) {
    let (host, cx) = open("Note", cx);
    set_mentions(&host, cx, mentions(500, "one\ntwo\nthree\nfour\nfive"));
    let ids = |cx: &mut TestAppContext| {
        host.read_with(cx, |editor, _| {
            editor.live_mentions().map(|(id, _)| id.parse::<usize>().unwrap()).collect::<Vec<_>>()
        })
    };
    let visible_count = |cx: &mut TestAppContext| {
        rows(&host, cx)
            .iter()
            .filter(|(group, _, body)| !group && body.top() < px(HEIGHT) && body.bottom() > px(0.))
            .count()
    };
    let first = ids(cx);
    assert_eq!(first.len(), visible_count(cx));
    assert!(first.contains(&0) && first.len() < 8);
    click(rows(&host, cx)[1].2, 110., cx);
    paint(&host, cx);
    wheel(&host, cx, -1_000_000.);
    let last = ids(cx);
    assert_eq!(last.len(), visible_count(cx) + 1);
    assert!(last.contains(&0) && last.contains(&499) && !last.contains(&1));
    cx.simulate_input("!");
    assert!(source(&live(&host, cx, "0").unwrap(), cx).starts_with("one!"));
    key(&host, cx, "escape");
    assert_eq!(ids(cx).len(), visible_count(cx));
    assert!(!ids(cx).contains(&0));
}

#[gpui::test]
fn single_line_fields_do_not_host_passages(cx: &mut TestAppContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::single_line("![[Note]]".into(), "", cx));
    cx.simulate_resize(size(px(WIDTH), px(HEIGHT)));
    set_embed(&view, cx, "body");
    set_mentions(&view, cx, mentions(4, "body"));
    assert!(rows(&view, cx).is_empty());
    assert!(view.read_with(cx, |editor, _| editor.embed_passage(0).is_none()));
}

#[gpui::test]
#[ignore = "a benchmark, not a test"]
fn visible_mention_frame_cost(cx: &mut TestAppContext) {
    let text = (0..100).map(|i| format!("Paragraph {i}\n")).collect::<String>();
    let (host, cx) = open(&text, cx);
    let mut times = Vec::new();
    for count in [10, 500] {
        set_mentions(&host, cx, mentions(count, "one\ntwo\nthree\nfour\nfive"));
        host.update(cx, |editor, _| editor.scroll.set(px(0.)));
        wheel(&host, cx, -2200.);
        let visible = host.read_with(cx, |editor, _| editor.live_mentions().count());
        assert!((1..8).contains(&visible));
        let mut frames = [Duration::ZERO; 61];
        for elapsed in &mut frames {
            let start = Instant::now();
            paint(&host, cx);
            *elapsed = start.elapsed();
        }
        frames.sort_unstable();
        let median = frames[frames.len() / 2];
        println!("{count} mentions, {visible} live: median frame {median:?}");
        times.push(median);
    }
    let ratio = times[1].as_secs_f64() / times[0].as_secs_f64();
    println!("500 / 10 visible mentions frame cost: {ratio:.2}x");
    assert!(ratio < 2.0);
}

#[gpui::test]
fn nested_note_clicks_and_edits_reach_the_source_of_the_inner_passage(cx: &mut TestAppContext) {
    let (host, cx) = open(NOTE, cx);
    let log = events(&host, cx);
    set_embed(&host, cx, "![[Other]]");
    let (_, child) = embed(&host, cx);
    let origin = olivin_core::VaultPath::new("folder/Note.md").unwrap();
    child.update(cx, |editor, cx| {
        let link = editor.embeds().remove(0);
        let note = Embed::Note { name: "Other".into(), text: "inner".into() };
        editor.set_passage_embeds(origin.clone(), vec![(link, note)], cx);
    });
    for _ in 0..3 {
        paint(&host, cx);
    }
    let (area, inner) = child.read_with(cx, |editor, _| editor.embed_passage(0)).unwrap();
    click(area, 105., cx);
    paint(&host, cx);
    cx.simulate_input("!");
    cx.run_until_parked();
    assert_eq!(source(&inner, cx), "inner!");
    assert_eq!(source(&child, cx), "![[Other]]");
    assert_eq!(source(&host, cx), NOTE);
    assert!(log.borrow().iter().any(|e| matches!(e, EditorEvent::NestedEmbedEdited { from, link, text }
        if *from == origin && link.target == "Other" && text == "inner!")));
    host.update(cx, |editor, cx| editor.set_mode(Mode::Reading, cx));
    paint(&host, cx);
    click(area, 105., cx);
    cx.simulate_input("?");
    assert_eq!(source(&inner, cx), "inner!");
}
