//! Several windows at once: closing and quitting with text that cannot be saved, one settings
//! file for all of them, and the translucency each one draws with.

use super::*;
use crate::root::{Launch, Root};
use crate::ui_tests::{Fixture, click, opening, path, repaint, start, workspace};
use gpui::{AnyWindowHandle, TestAppContext, VisualTestContext};

/// Opens a second window on `launch` and returns it with its root.
fn open_second(cx: &mut VisualTestContext, launch: Launch) -> (AnyWindowHandle, Entity<Root>) {
    let known = cx.read(|app| app.windows());
    cx.update(|_, app| crate::root::open_window(launch, app));
    repaint(cx);
    cx.read(|app| {
        let window = app.windows().into_iter().find(|window| !known.contains(window)).unwrap();
        (window, window.downcast::<Root>().unwrap().entity(app).unwrap())
    })
}

/// Types into the active note, then turns the file into a folder, so that no save can write it.
fn unsaveable(cx: &mut VisualTestContext, fixture: &Fixture, name: &str) {
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("unsaved");
    repaint(cx);
    let file = fixture.root.join(name);
    std::fs::remove_file(&file).unwrap();
    std::fs::create_dir(file).unwrap();
}

fn question(cx: &TestAppContext, ws: &Entity<Workspace>) -> Option<(&'static str, String, usize)> {
    cx.read(|app| ws.read(app).close_question_for_test(app))
}

#[gpui::test]
fn a_window_with_an_unsaved_note_asks_and_cancel_keeps_it_open(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "original")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    unsaveable(cx, &fixture, "a.md");
    assert!(!cx.simulate_close(), "the window closed and dropped the text");
    repaint(cx);
    let (title, detail, marked) = question(cx, &ws).expect("the window asks");
    assert_eq!(title, "Close the window without saving?");
    assert!(detail.starts_with("cannot save a.md: "), "{detail}");
    assert_eq!(marked, 0, "Cancel is the default");
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(question(cx, &ws).is_none());
    assert_eq!(cx.read(|app| app.windows().len()), 1);
    assert!(cx.read(|app| ws.read(app).tabs.iter().any(|tab| tab.save.dirty)), "the text is still there");

    // The close button of the own title bar asks the same; a click on Cancel keeps the window.
    cx.update(Root::close_window);
    repaint(cx);
    assert!(question(cx, &ws).is_some());
    click(cx, "close-question-row-0");
    repaint(cx);
    assert!(question(cx, &ws).is_none());
    assert_eq!(cx.read(|app| app.windows().len()), 1);
}

#[gpui::test]
fn close_without_saving_closes_the_window_and_counts_the_other_files(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("b.md", "two")]);
    let launch = Launch { open: vec!["a.md".into(), "b.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    ws.update_in(cx, |w, window, cx| w.open_path(&path("a.md"), window, cx));
    repaint(cx);
    unsaveable(cx, &fixture, "a.md");
    ws.update_in(cx, |w, window, cx| w.open_path(&path("b.md"), window, cx));
    repaint(cx);
    unsaveable(cx, &fixture, "b.md");
    assert!(!cx.simulate_close());
    repaint(cx);
    let (_, detail, _) = question(cx, &ws).expect("the window asks");
    assert!(detail.starts_with("cannot save a.md: "), "{detail}");
    assert!(detail.ends_with(", and 1 more file is not saved"), "{detail}");
    cx.simulate_keystrokes("down enter");
    cx.run_until_parked();
    assert_eq!(cx.read(|app| app.windows().len()), 0, "the user chose to close without saving");
}

#[gpui::test]
fn a_clean_window_closes_at_once(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "original")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("saved");
    repaint(cx);
    assert!(cx.simulate_close());
    assert!(question(cx, &ws).is_none());
    assert_eq!(std::fs::read_to_string(fixture.root.join("a.md")).unwrap(), "saved");
}

#[gpui::test]
fn quit_stops_at_the_unsaved_window_and_goes_on_after_close_without_saving(cx: &mut TestAppContext) {
    let (clean, dirty) = (Fixture::new(&[("a.md", "a")]), Fixture::new(&[("b.md", "b")]));
    let (_root, cx) = start(cx, &clean, opening(&clean));
    let (second, other) = open_second(cx, Launch { open: vec!["b.md".into()], ..opening(&dirty) });
    let other = workspace(cx, &other);
    let mut cx_two = VisualTestContext::from_window(second, cx);
    unsaveable(&mut cx_two, &dirty, "b.md");
    let quits = crate::keys::QUITS.with(std::cell::Cell::get);
    cx.dispatch_action(keys::Quit);
    repaint(cx);
    assert_eq!(crate::keys::QUITS.with(std::cell::Cell::get), quits, "quitting dropped the text");
    let (title, detail, _) = question(cx, &other).expect("the unsaved window asks");
    assert_eq!(title, "Quit without saving?");
    assert!(detail.starts_with("cannot save b.md: "), "{detail}");
    assert!(cx.read(|app| app.active_window() == Some(second)), "the asking window is in front");
    cx_two.simulate_keystrokes("down enter");
    cx_two.run_until_parked();
    assert_eq!(crate::keys::QUITS.with(std::cell::Cell::get), quits + 1);
    assert_eq!(cx.read(|app| app.windows().len()), 1, "the unsaved window closed, the clean one is left");
}
