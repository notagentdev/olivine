//! Fold commands, visible geometry and caret movement through a real headless window.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Instant;

use gpui::{AnyView, AppContext, Entity, Modifiers, Pixels, Point, TestAppContext, VisualTestContext, point, px, size};
use olivin_core::Edit;
use olivin_ui::IconName;

use crate::{Editor, EditorEvent, Mode, format::commands, init};

const HEADINGS: &str = "# A\nalpha\n## B\nbeta\n# C";
const LIST: &str = "- Parent\n  - Child\n    - Grandchild\n- Sibling";

fn open<'a>(source: &str, cx: &'a mut TestAppContext) -> (Entity<Editor>, &'a mut VisualTestContext) {
    cx.update(init);
    let (view, cx) = cx.add_window_view(|_, cx| Editor::new(source.to_owned(), cx));
    cx.simulate_resize(size(px(800.), px(600.)));
    let focus = view.read_with(cx, |editor, _| editor.focus_handle.clone());
    cx.update(|window, _| window.focus(&focus));
    paint(&view, cx);
    (view, cx)
}

fn paint(view: &Entity<Editor>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(800.), px(600.)), |_, _| AnyView::from(view.clone()));
}

fn press(view: &Entity<Editor>, cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    paint(view, cx);
}

fn command(view: &Entity<Editor>, cx: &mut VisualTestContext, id: &str) {
    let cmd = commands().iter().find(|command| command.id == id).unwrap();
    assert!(cmd.key.is_none());
    cx.update(|window, app| window.dispatch_action((cmd.action)(), app));
    paint(view, cx);
}

fn set(view: &Entity<Editor>, cx: &mut VisualTestContext, offsets: &[usize]) {
    view.update(cx, |v, cx| v.set_folds(offsets, cx));
    paint(view, cx);
}

fn folds(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Vec<usize> {
    view.read_with(cx, |v, _| v.folds())
}

fn height(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Pixels {
    view.read_with(cx, |v, _| v.layout.borrow().height())
}

fn move_to(view: &Entity<Editor>, cx: &mut VisualTestContext, offset: usize) {
    view.update(cx, |v, cx| v.move_to(offset, cx));
    paint(view, cx);
}

fn cursor(view: &Entity<Editor>, cx: &mut VisualTestContext) -> usize {
    view.read_with(cx, |v, _| v.cursor())
}

fn events(view: &Entity<Editor>, cx: &mut VisualTestContext) -> Rc<RefCell<Vec<EditorEvent>>> {
    let log = Rc::new(RefCell::new(Vec::new()));
    let sink = log.clone();
    cx.update(|_, app| app.subscribe(view, move |_, event, _| sink.borrow_mut().push(event.clone())).detach());
    log
}

fn affordances(
    view: &Entity<Editor>,
    cx: &mut VisualTestContext,
    offset: usize,
) -> (Option<Point<Pixels>>, Option<Point<Pixels>>, Option<IconName>) {
    view.read_with(cx, |v, _| {
        let origin = v.text_origin(v.column.get());
        let (arrow, chip, icon) = v.layout.borrow().fold_affordances(offset);
        (arrow.map(|p| p + origin), chip.map(|p| p + origin), icon)
    })
}

fn click(view: &Entity<Editor>, cx: &mut VisualTestContext, at: Point<Pixels>) {
    cx.simulate_click(at, Modifiers::none());
    paint(view, cx);
}

#[gpui::test]
fn disabled_fold_kinds_open_and_have_no_markers_or_commands(cx: &mut TestAppContext) {
    let note = format!("{LIST}\n\n{HEADINGS}");
    let (view, cx) = open(&note, cx);
    let heading = note.find("# A").unwrap();
    let log = events(&view, cx);
    set(&view, cx, &[0, heading]);
    for (offset, heading_option) in [(heading, true), (0, false)] {
        view.update(cx, |editor, cx| {
            let mut options = editor.options();
            if heading_option {
                options.fold_headings = false;
            } else {
                options.fold_indent = false;
            }
            editor.set_options(options, cx);
        });
        paint(&view, cx);
        assert!(!folds(&view, cx).contains(&offset));
        assert_eq!(
            log.borrow().iter().filter(|event| matches!(event, EditorEvent::FoldsChanged)).count(),
            if heading_option { 1 } else { 2 }
        );
        let arrow = affordances(&view, cx, offset).0.unwrap();
        cx.simulate_mouse_move(arrow, None, Modifiers::none());
        paint(&view, cx);
        assert_eq!(affordances(&view, cx, offset).2, None);
        click(&view, cx, arrow);
        move_to(&view, cx, offset);
        command(&view, cx, "editor:toggle-fold");
        assert!(!folds(&view, cx).contains(&offset));
    }
    set(&view, cx, &[0, heading]);
    assert!(folds(&view, cx).is_empty());
    command(&view, cx, "editor:fold-all");
    assert!(folds(&view, cx).is_empty());
    assert_eq!(log.borrow().iter().filter(|event| matches!(event, EditorEvent::FoldsChanged)).count(), 2);
}

#[gpui::test]
fn heading_scopes_shrink_and_restore_height(cx: &mut TestAppContext) {
    let (view, cx) = open(HEADINGS, cx);
    let b = HEADINGS.find("## B").unwrap();
    let c = HEADINGS.find("# C").unwrap();
    let heights = |cx: &mut VisualTestContext| view.read_with(cx, |v, _| v.layout.borrow().paragraph_heights());
    let full = height(&view, cx);
    let original = heights(cx);
    set(&view, cx, &[b]);
    assert_eq!(full - height(&view, cx), original[3]);
    assert_eq!(heights(cx).len(), 4);
    set(&view, cx, &[0, b]);
    assert_eq!(heights(cx), vec![original[0], original[4]]);
    assert_eq!(folds(&view, cx), [0, b]);
    press(&view, cx, "down");
    assert_eq!(cursor(&view, cx), c);
    press(&view, cx, "up");
    assert_eq!(cursor(&view, cx), 0);
    let target = view.read_with(cx, |v, _| {
        let origin = v.text_origin(v.column.get());
        let caret = v.layout.borrow().caret(c);
        origin + caret + point(px(0.), px(3.))
    });
    click(&view, cx, target);
    assert_eq!(cursor(&view, cx), c);
    command(&view, cx, "editor:unfold-all");
    assert_eq!(height(&view, cx), full);
    assert_eq!(heights(cx), original);
}

#[gpui::test]
fn the_arrow_and_chip_take_clicks_and_only_foldable_rows_have_arrows(cx: &mut TestAppContext) {
    let note = format!("{LIST}\n\n{HEADINGS}");
    let (view, cx) = open(&note, cx);
    let head = note.find("# A").unwrap();
    let sibling = note.find("- Sibling").unwrap();
    let last = note.find("# C").unwrap();
    for (offset, foldable) in [(0, true), (head, true), (sibling, false), (last, false)] {
        let (arrow, _, icon) = affordances(&view, cx, offset);
        assert_eq!(icon, None);
        let arrow = arrow.unwrap();
        cx.simulate_mouse_move(arrow, None, Modifiers::none());
        paint(&view, cx);
        assert_eq!(affordances(&view, cx, offset).2, foldable.then_some(IconName::ChevronDown));
        if foldable {
            click(&view, cx, arrow);
            let heights = view.read_with(cx, |v, _| v.layout.borrow().paragraph_heights());
            assert_eq!(heights.len(), note.lines().count() - if offset == 0 { 2 } else { 3 });
            cx.simulate_mouse_move(point(px(765.), px(555.)), None, Modifiers::none());
            paint(&view, cx);
            assert_eq!(affordances(&view, cx, offset).2, Some(IconName::ChevronRight));
            let chip = affordances(&view, cx, offset).1.unwrap();
            click(&view, cx, chip);
            assert!(folds(&view, cx).is_empty());
            let arrow = affordances(&view, cx, offset).0.unwrap();
            cx.simulate_mouse_move(arrow, None, Modifiers::none());
            click(&view, cx, arrow);
            click(&view, cx, arrow);
            assert!(folds(&view, cx).is_empty());
        } else {
            click(&view, cx, arrow);
            assert!(folds(&view, cx).is_empty());
        }
        cx.simulate_mouse_move(point(px(765.), px(555.)), None, Modifiers::none());
        paint(&view, cx);
    }
}

#[gpui::test]
fn persistence_validates_offsets_and_commands_emit_once(cx: &mut TestAppContext) {
    let note = format!("{HEADINGS}\n{LIST}");
    let (view, cx) = open(&note, cx);
    let b = note.find("## B").unwrap();
    let c = note.find("# C").unwrap();
    let parent = note.find("- Parent").unwrap();
    let child = note.find("  - Child").unwrap();
    let leaf = note.find("    - Grandchild").unwrap();
    let log = events(&view, cx);
    set(&view, cx, &[child, 1, b, parent, leaf, parent, usize::MAX]);
    assert_eq!(folds(&view, cx), [b, parent, child]);
    assert!(log.borrow().is_empty());
    command(&view, cx, "editor:toggle-fold");
    assert_eq!(log.borrow().as_slice(), [EditorEvent::FoldsChanged]);
    command(&view, cx, "editor:fold-less");
    assert_eq!(folds(&view, cx), [b, parent, child]);
    command(&view, cx, "editor:unfold-all");
    move_to(&view, cx, leaf + 8);
    command(&view, cx, "editor:toggle-fold");
    command(&view, cx, "editor:fold-less");
    assert!(folds(&view, cx).is_empty());
    command(&view, cx, "editor:fold-more");
    assert_eq!(folds(&view, cx), [child]);
    assert_eq!(cursor(&view, cx), leaf - 1);
    command(&view, cx, "editor:fold-more");
    assert_eq!(folds(&view, cx), [parent, child]);
    command(&view, cx, "editor:fold-all");
    assert_eq!(folds(&view, cx), [0, b, c, parent, child]);
    command(&view, cx, "editor:unfold-all");
    set(&view, cx, &[parent]);
    view.update(cx, |v, cx| v.set_mode(Mode::Source, cx));
    paint(&view, cx);
    assert_eq!(folds(&view, cx), [parent]);
    let (arrow, chip, icon) = affordances(&view, cx, parent);
    assert_eq!(icon, Some(IconName::ChevronRight));
    click(&view, cx, chip.unwrap());
    assert!(folds(&view, cx).is_empty());
    click(&view, cx, arrow.unwrap());
    assert_eq!(folds(&view, cx), [parent]);
}

#[gpui::test]
fn ordinary_typing_below_a_fold_leaves_it_closed_and_reports_no_change(cx: &mut TestAppContext) {
    let source = "# Hidden\nbody\n# Last\nplain";
    let (view, cx) = open(source, cx);
    move_to(&view, cx, source.len());
    set(&view, cx, &[0]);
    let log = events(&view, cx);
    cx.simulate_input("ly");
    paint(&view, cx);
    assert!(view.read_with(cx, |v, _| v.text().ends_with("plainly")));
    assert_eq!(folds(&view, cx), [0]);
    assert!(!log.borrow().contains(&EditorEvent::FoldsChanged));
}

#[gpui::test]
fn fold_more_on_an_ordinary_line_leaves_the_caret_alone(cx: &mut TestAppContext) {
    let (view, cx) = open("plain\nbody", cx);
    move_to(&view, cx, 3);
    command(&view, cx, "editor:fold-more");
    assert!(folds(&view, cx).is_empty());
    assert_eq!(cursor(&view, cx), 3);
}

#[gpui::test]
fn folds_follow_edits_above_and_on_the_heading(cx: &mut TestAppContext) {
    let note = format!("prefix\n{HEADINGS}");
    let (view, cx) = open(&note, cx);
    set(&view, cx, &[7]);
    let log = events(&view, cx);
    move_to(&view, cx, 6);
    cx.simulate_input("x");
    paint(&view, cx);
    assert_eq!(folds(&view, cx), [8]);
    assert_eq!(log.borrow().iter().filter(|e| **e == EditorEvent::FoldsChanged).count(), 1);
    move_to(&view, cx, 11);
    cx.simulate_input("y");
    paint(&view, cx);
    assert_eq!(folds(&view, cx), [8]);
    assert_eq!(log.borrow().iter().filter(|e| **e == EditorEvent::FoldsChanged).count(), 1);
    press(&view, cx, "secondary-z");
    assert_eq!(folds(&view, cx), [8]);
    press(&view, cx, "secondary-z");
    assert_eq!(folds(&view, cx), [7]);
    press(&view, cx, "secondary-shift-z");
    assert_eq!(folds(&view, cx), [8]);
}

#[gpui::test]
fn reloading_a_note_keeps_unchanged_folds_and_only_reports_moved_or_removed_ones(cx: &mut TestAppContext) {
    let (view, cx) = open(HEADINGS, cx);
    set(&view, cx, &[0]);
    let log = events(&view, cx);
    let appended = format!("{HEADINGS}\nmore💡");
    view.update(cx, |v, cx| v.set_text(appended.clone(), cx));
    assert_eq!(folds(&view, cx), [0]);
    assert!(log.borrow().is_empty());

    let prefix = "# Before\n";
    let prefixed = format!("{prefix}{appended}");
    let c = prefixed.find("# C").unwrap();
    view.update(cx, |v, cx| v.set_text(prefixed.clone(), cx));
    assert_eq!(folds(&view, cx), [prefix.len()]);
    assert_eq!(log.take(), [EditorEvent::FoldsChanged]);
    view.update(cx, |v, cx| v.set_text(appended, cx));
    assert_eq!(folds(&view, cx), [0]);
    assert_eq!(log.take(), [EditorEvent::FoldsChanged]);

    view.update(cx, |v, cx| v.set_text(prefixed.clone(), cx));
    assert_eq!(log.take(), [EditorEvent::FoldsChanged]);
    set(&view, cx, &[prefix.len(), c]);
    let changed = prefixed.replace("beta", "Beta");
    view.update(cx, |v, cx| v.set_text(changed.clone(), cx));
    assert_eq!(folds(&view, cx), [c]);
    assert_eq!(log.take(), [EditorEvent::FoldsChanged]);
    view.update(cx, |v, cx| v.set_text(changed.clone(), cx));
    assert_eq!(folds(&view, cx), [c]);
    assert!(log.borrow().is_empty());

    view.update(cx, |v, cx| v.set_text(changed.replace("# C", "# Cd"), cx));
    assert!(folds(&view, cx).is_empty());
    assert_eq!(log.take(), [EditorEvent::FoldsChanged]);
}

#[gpui::test]
fn find_host_edits_and_undo_inside_a_fold_reveal_it(cx: &mut TestAppContext) {
    let (view, cx) = open(HEADINGS, cx);
    set(&view, cx, &[0]);
    press(&view, cx, "secondary-f");
    cx.simulate_input("beta");
    paint(&view, cx);
    assert!(folds(&view, cx).is_empty());
    assert_eq!(view.read_with(cx, |v, _| v.selection()), 15..19);
    press(&view, cx, "escape");
    move_to(&view, cx, 0);
    set(&view, cx, &[0]);
    view.update(cx, |v, cx| assert!(v.edit(&Edit { range: 15..16, text: "B".into() }, cx)));
    assert!(folds(&view, cx).is_empty());
    set(&view, cx, &[0]);
    press(&view, cx, "secondary-z");
    assert!(folds(&view, cx).is_empty());
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), HEADINGS);
    set(&view, cx, &[0]);
    move_to(&view, cx, 16);
    assert!(folds(&view, cx).is_empty());
    set(&view, cx, &[0]);
    view.update(cx, |v, cx| v.set_text("another note".into(), cx));
    assert!(folds(&view, cx).is_empty());
}

#[gpui::test]
fn selection_across_folds_includes_hidden_text_and_undo_is_one_step(cx: &mut TestAppContext) {
    let (view, cx) = open(HEADINGS, cx);
    set(&view, cx, &[0]);
    press(&view, cx, "secondary-a secondary-c");
    assert_eq!(folds(&view, cx), [0]);
    assert_eq!(cx.read_from_clipboard().and_then(|item| item.text()).unwrap(), HEADINGS);
    move_to(&view, cx, 0);
    press(&view, cx, "shift-down backspace");
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), "# C");
    press(&view, cx, "secondary-z");
    assert_eq!(view.read_with(cx, |v, _| v.text().to_owned()), HEADINGS);
}

#[gpui::test]
fn movement_past_the_last_visible_line_and_into_hidden_end(cx: &mut TestAppContext) {
    let (view, cx) = open("# A\nbody", cx);
    set(&view, cx, &[0]);
    press(&view, cx, "shift-down");
    assert_eq!(view.read_with(cx, |v, _| v.selection()), 0..8);
    assert!(folds(&view, cx).is_empty());
    move_to(&view, cx, 0);
    set(&view, cx, &[0]);
    press(&view, cx, "secondary-end");
    assert_eq!(cursor(&view, cx), 8);
    assert!(folds(&view, cx).is_empty());
    view.update(cx, |v, cx| v.set_text(HEADINGS.into(), cx));
    set(&view, cx, &[0]);
    press(&view, cx, "pagedown");
    assert!(cursor(&view, cx) >= HEADINGS.find("# C").unwrap());
    assert_eq!(folds(&view, cx), [0]);
    press(&view, cx, "pageup");
    assert!(cursor(&view, cx) < HEADINGS.find("alpha").unwrap());
}

#[gpui::test]
#[ignore = "a benchmark, not a test"]
fn typing_at_the_end_of_a_folded_big_note_is_fast(cx: &mut TestAppContext) {
    let note = crate::ui_tests::bench_note();
    assert_eq!(note.len(), 303_890);
    let (view, cx) = open(&note, cx);
    let headings: Vec<_> = note.match_indices("# A heading").map(|(offset, _)| offset).collect();
    let title = cx.new(|cx| Editor::single_line_heading("Big note".into(), cx));
    let lead = crate::HostView { view: title.into(), height: px(40.), fit: None };
    for (offsets, lead) in
        [(&[][..], None), (headings.as_slice(), None), (&[][..], Some(lead.clone())), (headings.as_slice(), Some(lead))]
    {
        let has_lead = lead.is_some();
        view.update(cx, |v, cx| {
            v.set_lead(lead, cx);
            v.set_text(note.clone(), cx);
        });
        set(&view, cx, offsets);
        assert_eq!(folds(&view, cx), offsets);
        move_to(&view, cx, note.len());
        crate::timing::take();
        let start = Instant::now();
        cx.simulate_input("x");
        paint(&view, cx);
        let elapsed = start.elapsed();
        let stages = crate::timing::take();
        println!(
            "editor: one character typed at the end of {} bytes with lead={has_lead}, {} headings folded took {elapsed:?} ({:?} in layout syntax)",
            note.len(),
            offsets.len(),
            crate::timing::of(&stages, "syntax")
        );
        assert_eq!(view.read_with(cx, |v, _| v.text().len()), note.len() + 1);
    }
}
