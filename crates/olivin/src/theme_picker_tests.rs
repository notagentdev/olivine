//! The theme picker on a real window: the list, the preview it sends as the mark
//! moves, and the two ways out, enter to keep and escape to put back.

use std::{cell::RefCell, rc::Rc};

use gpui::{AnyView, Entity, TestAppContext, VisualTestContext, point, px, size};
use olivin_ui::{ThemeMode, init};

use super::*;
use crate::switcher;

const WIDTH: f32 = 900.;
const HEIGHT: f32 = 700.;

fn paint(view: &Entity<ThemePicker>, cx: &mut VisualTestContext) {
    cx.draw(point(px(0.), px(0.)), size(px(WIDTH), px(HEIGHT)), |_, _| AnyView::from(view.clone()));
    cx.update(|window, _| window.refresh());
}

/// A picker on a window with its list filled, and every event it says written
/// down.
fn open(
    cx: &mut TestAppContext,
    origin: ThemeMode,
) -> (Entity<ThemePicker>, Rc<RefCell<Vec<ThemePickerEvent>>>, &mut VisualTestContext) {
    cx.update(|cx| {
        init(cx);
        switcher::init(cx);
    });
    let (view, cx) = cx.add_window_view(move |_, cx| ThemePicker::new(origin, cx));
    let said = Rc::new(RefCell::new(Vec::new()));
    cx.update(|_, app| {
        let said = said.clone();
        app.subscribe(&view, move |_, event: &ThemePickerEvent, _| said.borrow_mut().push(event.clone())).detach();
    });
    paint(&view, cx);
    focus(&view, cx);
    (view, said, cx)
}

fn focus(view: &Entity<ThemePicker>, cx: &mut VisualTestContext) {
    cx.update(|window, app| {
        let handle = view.read(app).focus_handle(app);
        handle.focus(window);
    });
}

fn last(cx: &mut VisualTestContext, said: &Rc<RefCell<Vec<ThemePickerEvent>>>) -> Option<ThemePickerEvent> {
    cx.update(|_, _| {});
    said.borrow().last().cloned()
}

/// The theme of the row `index` of the whole list.
fn mode_at(cx: &mut VisualTestContext, index: usize) -> Option<ThemeMode> {
    cx.update(|_, app| rows("", app).get(index).map(|row| row.mode.clone()))
}

#[gpui::test]
fn the_mark_previews_the_theme_under_it_and_enter_keeps_it(cx: &mut TestAppContext) {
    let (view, said, cx) = open(cx, ThemeMode::System);
    let second = mode_at(cx, 1).expect("a second theme");

    cx.simulate_keystrokes("down");
    paint(&view, cx);
    assert_eq!(last(cx, &said), Some(ThemePickerEvent::Preview(second.clone())));

    cx.simulate_keystrokes("enter");
    paint(&view, cx);
    assert_eq!(last(cx, &said), Some(ThemePickerEvent::Keep(second)));
}

#[gpui::test]
fn escape_leaves_with_the_theme_it_started_on(cx: &mut TestAppContext) {
    let origin = ThemeMode::Named("dracula".into());
    let (view, said, cx) = open(cx, origin.clone());
    cx.simulate_keystrokes("down");
    paint(&view, cx);
    assert!(matches!(last(cx, &said), Some(ThemePickerEvent::Preview(_))), "{:?}", said.borrow());

    cx.simulate_keystrokes("escape");
    paint(&view, cx);
    assert_eq!(last(cx, &said), Some(ThemePickerEvent::Dismiss));
    // What the workspace puts back when it takes the picker away.
    assert_eq!(view.read_with(cx, |picker, _| picker.origin()), origin);
    assert!(
        !said.borrow().iter().any(|event| matches!(event, ThemePickerEvent::Keep(_))),
        "escape keeps nothing: {:?}",
        said.borrow()
    );
}

#[gpui::test]
fn the_filter_leaves_the_theme_names_it_matches(cx: &mut TestAppContext) {
    cx.update(|cx| init(cx));

    let titles = |cx: &mut TestAppContext, query: &str| {
        cx.update(|app| rows(query, app).into_iter().map(|row| row.title).collect::<Vec<_>>())
    };

    assert_eq!(titles(cx, "").first().map(String::as_str), Some("System"));
    assert_eq!(titles(cx, "tok"), ["tokyo-night"]);
    let dark = titles(cx, "dark");
    for name in ["dark", "one-dark", "poimandres-dark"] {
        assert!(dark.iter().any(|title| title == name), "{name} in {dark:?}");
    }
    assert!(titles(cx, "zzz").is_empty());
}

#[gpui::test]
fn typing_in_the_field_filters_the_list(cx: &mut TestAppContext) {
    let (view, said, cx) = open(cx, ThemeMode::System);
    cx.simulate_input("tok");
    paint(&view, cx);
    let queries: Vec<String> = said
        .borrow()
        .iter()
        .filter_map(|event| match event {
            ThemePickerEvent::Query(query) => Some(query.clone()),
            _ => None,
        })
        .collect();
    assert!(queries.iter().any(|query| query == "tok"), "{queries:?}");

    // What the workspace does with that: the rows are the match.
    let all = cx.update(|_, app| rows("tok", app));
    view.update(cx, |picker, cx| picker.set_rows(all, cx));
    paint(&view, cx);
    assert_eq!(view.read_with(cx, |picker, _| picker.rows_for_test().len()), 1);
}

// The picker in the app: the command, the keys, and every way out putting back
// the theme that was there.

use std::path::{Path, PathBuf};

use gpui::{Hsla, Modifiers};
use olivin_ui::theme;
use serde_json::Value;

use crate::root::Launch;
use crate::ui_tests::{Fixture, opening, repaint, start, text, workspace};
use crate::workspace::Workspace;

struct App {
    /// Held so the temporary vault lives as long as the window.
    _fixture: Fixture,
    file: PathBuf,
    workspace: Entity<Workspace>,
}

/// The app on a vault in a temporary folder, its settings in a temporary file.
fn app<'a>(cx: &'a mut TestAppContext) -> (App, &'a mut VisualTestContext) {
    let fixture = Fixture::new(&[("one.md", "one")]);
    let launch = Launch { open: vec!["one.md".into()], ..opening(&fixture) };
    let file = fixture.dir.path().join("settings.json");
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file.clone(), cx));
    // Start on a theme whose look differs from the first of the list (`dark`), so
    // a preview is seen at once.
    cx.update(|_, cx| olivin_ui::set_theme_mode(ThemeMode::Named("light".into()), cx));
    repaint(cx);
    (App { _fixture: fixture, file, workspace }, cx)
}

/// Runs the command that opens the picker, as the ribbon and the palette do.
fn change_theme(cx: &mut VisualTestContext) {
    let action = crate::commands::find("app:change-theme").expect("the command").action;
    cx.update(|window, app| window.dispatch_action(action(), app));
    repaint(cx);
}

fn picker_shown(cx: &VisualTestContext, app: &App) -> bool {
    cx.read(|cx| app.workspace.read(cx).theme_picker_for_test().is_some())
}

fn saved(file: &Path) -> Value {
    let text = std::fs::read_to_string(file).expect("the settings file");
    serde_json::from_str(&text).expect("settings json")
}

fn accent(cx: &VisualTestContext) -> Hsla {
    cx.read(|app| theme(app).accent)
}

#[gpui::test]
fn the_command_opens_the_picker_and_the_arrow_keys_show_the_theme(cx: &mut TestAppContext) {
    let (app, cx) = app(cx);
    let before = accent(cx);
    let first = cx.read(|app| theme_catalog(app).names().next().map(str::to_owned)).expect("a theme");

    change_theme(cx);
    assert!(picker_shown(cx, &app), "the command opens the picker");
    cx.simulate_keystrokes("down");
    repaint(cx);
    let shown = accent(cx);
    let wanted = cx.read(|app| theme_catalog(app).get(&first).map(|theme| theme.accent)).expect("the theme");
    assert_ne!(shown, before, "the arrow keys show the theme under the mark");
    assert_eq!(shown, wanted, "the theme under the mark is the first of the list");
}

#[gpui::test]
fn escape_puts_back_the_theme_that_was_on_screen(cx: &mut TestAppContext) {
    let (app, cx) = app(cx);
    let before = (accent(cx), cx.read(olivin_ui::theme_mode));
    change_theme(cx);
    cx.simulate_keystrokes("down");
    repaint(cx);
    assert_ne!(accent(cx), before.0, "the preview is on screen");

    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert_eq!((accent(cx), cx.read(olivin_ui::theme_mode)), before);
    assert!(!picker_shown(cx, &app), "the picker is gone");
}

#[gpui::test]
fn enter_keeps_the_theme_and_the_settings_file_has_it(cx: &mut TestAppContext) {
    let (app, cx) = app(cx);
    change_theme(cx);
    cx.simulate_keystrokes("down");
    repaint(cx);
    cx.simulate_keystrokes("down");
    repaint(cx);
    let shown = accent(cx);

    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(accent(cx), shown, "enter keeps what it showed");
    assert!(!picker_shown(cx, &app), "and closes the picker");
    let kept = saved(&app.file)["theme"].as_str().map(str::to_owned).expect("a theme in the file");
    assert_eq!(kept, cx.read(olivin_ui::theme_mode).as_str(), "the settings file has the theme");
}

#[gpui::test]
fn a_click_outside_puts_the_theme_back(cx: &mut TestAppContext) {
    let (app, cx) = app(cx);
    let before = accent(cx);
    change_theme(cx);
    cx.simulate_keystrokes("down");
    repaint(cx);
    assert_ne!(accent(cx), before);

    // The scrim around the picker: a click there is the way out without a choice.
    cx.simulate_click(point(px(6.), px(6.)), Modifiers::default());
    repaint(cx);
    assert_eq!(accent(cx), before, "a click outside puts the theme back");
    assert!(!picker_shown(cx, &app));
}

#[gpui::test]
fn escape_gives_the_keys_back_to_the_note(cx: &mut TestAppContext) {
    let (app, cx) = app(cx);
    change_theme(cx);
    cx.simulate_keystrokes("down");
    repaint(cx);
    cx.simulate_keystrokes("escape");
    repaint(cx);

    // The picker was the only thing open: the keys belong to the note again.
    cx.simulate_keystrokes("two");
    repaint(cx);
    assert!(text(cx, &app.workspace).is_some_and(|text| text.contains("two")), "the note takes the keys back");
}

#[gpui::test]
fn another_dialog_puts_the_theme_back(cx: &mut TestAppContext) {
    let (app, cx) = app(cx);
    let before = accent(cx);
    change_theme(cx);
    cx.simulate_keystrokes("down");
    repaint(cx);
    assert_ne!(accent(cx), before, "a theme is only shown");

    // The command palette opens over the picker: the preview is not kept.
    let action = crate::commands::find("command-palette:open").expect("the palette command").action;
    cx.update(|window, app| window.dispatch_action(action(), app));
    repaint(cx);
    assert_eq!(accent(cx), before, "another dialog puts the theme back");
    assert!(!picker_shown(cx, &app), "the picker is gone");
}

#[gpui::test]
fn the_command_again_puts_the_theme_back(cx: &mut TestAppContext) {
    let (app, cx) = app(cx);
    let before = accent(cx);
    change_theme(cx);
    cx.simulate_keystrokes("down");
    repaint(cx);
    change_theme(cx);
    assert_eq!(accent(cx), before);
    assert!(!picker_shown(cx, &app));
}
