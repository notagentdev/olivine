//! Several windows at once: closing and quitting with text that cannot be saved, one settings
//! file for all of them, and the translucency each one draws with.

use super::*;
use crate::root::{Launch, Root};
use crate::ui_tests::{Fixture, click, opening, path, repaint, start, status, workspace};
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

fn on_disk(file: &std::path::Path) -> serde_json::Value {
    serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap()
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

#[gpui::test]
fn two_windows_keep_each_others_settings(cx: &mut TestAppContext) {
    let (one, two) = (Fixture::new(&[]), Fixture::new(&[]));
    let (root, cx) = start(cx, &one, opening(&one));
    let first = workspace(cx, &root);
    let file = one.dir.path().join("settings.json");
    first.update(cx, |w, cx| w.set_settings_file(file.clone(), cx));
    let (_, second) = open_second(cx, opening(&two));
    let second = workspace(cx, &second);
    second.update(cx, |w, cx| w.set_settings_file(file.clone(), cx));
    let width = second.read_with(cx, |w, _| w.sidebar_width);
    first.update(cx, |w, cx| {
        w.sidebar_width = 400.;
        w.toggle_editor_mode(cx);
    });
    repaint(cx);
    let changed = first.read_with(cx, |w, _| w.editor_mode);
    assert_eq!(second.read_with(cx, |w, _| w.editor_mode), changed, "the other window took the mode over");
    assert_eq!(second.read_with(cx, |w, _| w.sidebar_width), width, "the dock of the other window stayed");
    second.update(cx, |w, cx| {
        w.links_width += 10.;
        w.save_settings(cx)
    });
    assert_eq!(settings::load_from(&file).editor_mode, changed, "the second window put the old mode back");
    assert_eq!(on_disk(&file)["sidebar_width"], 400., "the second window put its old width back");
}

#[gpui::test]
fn an_unknown_key_in_the_settings_file_survives_a_save(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let file = fixture.dir.path().join("settings.json");
    std::fs::write(&file, r#"{"from_a_newer_version": {"x": 1}, "font_size": 17}"#).unwrap();
    ws.update(cx, |w, cx| w.set_settings_file(file.clone(), cx));
    ws.update(cx, |w, cx| w.toggle_editor_mode(cx));
    let saved = on_disk(&file);
    assert_eq!(saved["from_a_newer_version"], serde_json::json!({"x": 1}));
    assert_eq!(saved["font_size"], 17);
    assert!(saved.get("editor_mode").is_some());
    let names: Vec<_> =
        std::fs::read_dir(fixture.dir.path()).unwrap().map(|entry| entry.unwrap().file_name()).collect();
    assert!(names.iter().all(|name| !name.to_string_lossy().ends_with(".tmp")), "{names:?}");
}

#[gpui::test]
fn a_hotkey_changed_in_one_window_works_after_a_save_in_the_other(cx: &mut TestAppContext) {
    let (one, two) = (Fixture::new(&[]), Fixture::new(&[("b.md", "b")]));
    let (root, cx) = start(cx, &one, opening(&one));
    let first = workspace(cx, &root);
    let file = one.dir.path().join("settings.json");
    first.update(cx, |w, cx| w.set_settings_file(file.clone(), cx));
    let (second, other) = open_second(cx, Launch { open: vec!["b.md".into()], ..opening(&two) });
    let other = workspace(cx, &other);
    other.update(cx, |w, cx| w.set_settings_file(file.clone(), cx));
    let hotkeys = crate::commands::Hotkeys::from([("command-palette:open".into(), Some("secondary-shift-y".into()))]);
    first.update_in(cx, |w, window, cx| w.settings_event(&SettingsEvent::Hotkeys(hotkeys.clone()), window, cx));
    repaint(cx);
    other.update(cx, |w, cx| {
        w.links_width += 10.;
        w.save_settings(cx)
    });
    assert_eq!(on_disk(&file)["hotkeys"]["command-palette:open"], "secondary-shift-y");
    assert_eq!(other.read_with(cx, |w, _| w.settings.as_ref().map(|(_, s)| s.hotkeys.clone())), Some(hotkeys));
    let mut cx_two = VisualTestContext::from_window(second, cx);
    cx_two.simulate_keystrokes("secondary-shift-y");
    repaint(&mut cx_two);
    assert!(cx_two.read(|app| other.read(app).palette_for_test().is_some()), "the new key opens the palette");
}

#[gpui::test]
fn a_broken_settings_file_is_kept(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let file = fixture.dir.path().join("settings.json");
    std::fs::write(&file, "{\"hotkeys\": {").unwrap();
    ws.update(cx, |w, cx| w.set_settings_file(file.clone(), cx));
    ws.update(cx, |w, cx| w.toggle_editor_mode(cx));
    let kept = fixture.dir.path().join("settings.json.broken-1");
    assert_eq!(std::fs::read_to_string(&kept).unwrap(), "{\"hotkeys\": {");
    assert!(on_disk(&file).get("editor_mode").is_some());
    let status = status(cx, &ws).unwrap();
    assert!(status.contains("settings.json.broken-1"), "{status}");
}

#[gpui::test]
fn a_second_window_keeps_the_first_translucent(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    let file = fixture.dir.path().join("settings.json");
    std::fs::write(&file, r#"{"translucent_window": true}"#).unwrap();
    ws.update(cx, |w, cx| w.set_settings_file(file, cx));
    let (second, _) = open_second(cx, Launch::default());
    let drawn = |cx: &mut VisualTestContext| {
        cx.update(|window, _| window.refresh());
        cx.run_until_parked();
        cx.read(|app| app.global::<crate::Translucent>().0)
    };
    assert!(drawn(cx), "the picker of the new window switched the first one off");
    assert_eq!(cx.read(|app| ws.read(app).chrome_colors_for_test(app))[0].a, crate::TRANSLUCENT_ALPHA);
    assert!(!drawn(&mut VisualTestContext::from_window(second, cx)), "the picker draws opaque");
}
