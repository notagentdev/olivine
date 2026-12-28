//! Headless tests of the about dialog: what it shows, what it copies, and the
//! three ways out of it.

use gpui::{Entity, Menu, MenuItem, Modifiers, TestAppContext, VisualTestContext, point, px, size};

use super::{AboutDialog, copy_text, version_line};
use crate::root::Launch;
use crate::ui_tests::{Fixture, click, opening, repaint, start, text, workspace};
use crate::workspace::Workspace;

fn run(cx: &mut VisualTestContext, id: &str) {
    cx.update(|window, app| {
        let command = crate::commands::find(id).expect("a command");
        window.dispatch_action((command.action)(), app);
    });
    repaint(cx);
}

fn dialog(cx: &TestAppContext, workspace: &Entity<Workspace>) -> Option<Entity<AboutDialog>> {
    cx.read(|app| workspace.read(app).about.clone())
}

fn covered(cx: &TestAppContext, workspace: &Entity<Workspace>) -> bool {
    cx.read(|app| workspace.read(app).content_covered(app))
}

fn clipboard(cx: &TestAppContext) -> Option<String> {
    cx.update(|app| app.read_from_clipboard().and_then(|item| item.text()))
}

/// A launch that opens one note, so the keys have somewhere to go.
fn opened(fixture: &Fixture) -> Launch {
    Launch { open: vec!["a.md".to_owned()], ..opening(fixture) }
}

fn distance(a: gpui::Pixels, b: gpui::Pixels) -> f32 {
    (f32::from(a) - f32::from(b)).abs()
}

#[gpui::test]
fn the_command_shows_the_icon_the_name_the_version_and_the_tagline_centred(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "x")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);
    assert!(dialog(cx, &ws).is_none(), "the dialog starts closed");
    assert!(!covered(cx, &ws), "the dialog covers the content only while it is open");

    run(cx, "app:about");
    let panel = bounds_of(cx, "about");
    assert_eq!(panel.size.width, px(360.), "the panel is 360 wide");
    assert_eq!(bounds_of(cx, "app-icon").size, size(px(96.), px(96.)), "the icon is the picker's");
    let layer = bounds_of(cx, "about-layer");
    assert!(distance(panel.center().x, layer.center().x) < 1., "the panel is centred across");
    assert!(distance(panel.center().y, layer.center().y) < 1., "and down the window");
    assert!(covered(cx, &ws), "a native page must stay covered");

    let dialog = dialog(cx, &ws).expect("the dialog is open");
    let texts = cx.read(|app| dialog.read(app).texts_for_test());
    assert_eq!(texts, ["Olivine".to_owned(), version_line()]);
    assert_eq!(version_line(), format!("Version {}", env!("CARGO_PKG_VERSION")));
}

#[gpui::test]
fn copy_version_puts_the_name_the_version_the_system_and_its_architecture_on_the_clipboard(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "x")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);
    run(cx, "app:about");

    click(cx, "about-copy");
    let expected =
        format!("Olivine {} ({} {})", env!("CARGO_PKG_VERSION"), std::env::consts::OS, std::env::consts::ARCH);
    assert_eq!(clipboard(cx).as_deref(), Some(expected.as_str()));
    assert_eq!(copy_text(), expected);
    assert!(dialog(cx, &ws).is_some(), "copying keeps the dialog open");
}

#[gpui::test]
fn escape_the_close_button_and_a_click_outside_dismiss_it_and_a_click_inside_does_not(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "x")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);

    // A click on the panel itself hits no background.
    run(cx, "app:about");
    let centre = bounds_of(cx, "about").center();
    cx.simulate_click(centre, Modifiers::default());
    repaint(cx);
    assert!(dialog(cx, &ws).is_some(), "the panel keeps the click");

    // Escape.
    cx.simulate_keystrokes("escape");
    repaint(cx);
    assert!(dialog(cx, &ws).is_none(), "escape closes it");
    assert!(!covered(cx, &ws), "and uncovers the content");

    // The close button.
    run(cx, "app:about");
    click(cx, "about-close");
    assert!(dialog(cx, &ws).is_none(), "Close closes it");

    // A press on the scrim, away from the panel.
    run(cx, "app:about");
    cx.simulate_click(point(px(2.), px(2.)), Modifiers::default());
    repaint(cx);
    assert!(dialog(cx, &ws).is_none(), "a click outside closes it");
    assert!(!covered(cx, &ws));
}

#[gpui::test]
fn closing_the_dialog_gives_the_keys_back_to_the_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);

    cx.simulate_input("a");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some("a"), "the note takes the keys");

    run(cx, "app:about");
    cx.simulate_input("b");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some("a"), "the dialog swallows them while it is open");

    cx.simulate_keystrokes("escape");
    repaint(cx);
    cx.simulate_input("c");
    repaint(cx);
    assert_eq!(text(cx, &ws).as_deref(), Some("ac"), "the note takes them again once it is closed");
}

fn bounds_of(cx: &mut VisualTestContext, key: &str) -> gpui::Bounds<gpui::Pixels> {
    crate::ui_tests::bounds(cx, key)
}

/// The entries of a menu by name, a separator as `None`.
fn entries(menu: &Menu) -> Vec<Option<&str>> {
    menu.items
        .iter()
        .map(|item| match item {
            MenuItem::Action { name, .. } => Some(name.as_ref()),
            _ => None,
        })
        .collect()
}

fn entries_of<'a>(menus: &'a [Menu], name: &str) -> Vec<Option<&'a str>> {
    menus.iter().find(|menu| menu.name == name).map(entries).unwrap_or_default()
}

#[test]
fn the_application_menu_offers_about_then_settings_then_quit() {
    let menus = crate::keys::menus();
    let first = menus.first().expect("a first menu");
    assert_eq!(first.name.as_ref(), "Olivine", "the application menu comes first");
    assert_eq!(entries(first), [Some("About Olivine"), None, Some("Open settings"), None, Some("Quit Olivine")]);
}

#[test]
fn the_file_view_git_and_window_menus_have_their_entries() {
    let menus = crate::keys::menus();
    let names: Vec<&str> = menus.iter().map(|menu| menu.name.as_ref()).collect();
    assert_eq!(names, ["Olivine", "File", "View", "Git", "Web viewer", "Window"]);
    assert_eq!(entries_of(&menus, "Window"), [Some("New window"), None, Some("Minimize"), Some("Zoom")]);
    assert_eq!(
        entries_of(&menus, "File"),
        [
            Some("New note"),
            Some("New whiteboard"),
            Some("Open quick switcher"),
            Some("Search in all files"),
            None,
            Some("Close tab"),
            Some("Close vault"),
        ]
    );
    assert_eq!(
        entries_of(&menus, "View"),
        [
            Some("Command palette"),
            Some("Open graph"),
            Some("Toggle vault and note graph"),
            Some("Toggle links panel"),
            Some("Dock this note beside the document"),
            Some("Toggle theme"),
            Some("Toggle stacked tabs"),
            Some("Toggle Live Preview and Source mode"),
            Some("Terminal: Open"),
            None,
            Some("Go back"),
            Some("Go forward"),
        ]
    );
    assert_eq!(
        entries_of(&menus, "Web viewer"),
        [
            Some("Web viewer: Open"),
            None,
            Some("Web viewer: Reader view"),
            Some("Web viewer: Save page to vault"),
            Some("Web viewer: Save selection to vault"),
            None,
            Some("Web viewer: Go back"),
            Some("Web viewer: Go forward"),
            Some("Web viewer: Reload"),
            Some("Web viewer: History"),
            None,
            Some("Web viewer: Open in default browser"),
        ]
    );
    assert_eq!(
        entries_of(&menus, "Git"),
        [
            Some("Toggle Git"),
            None,
            Some("Git: Commit all"),
            Some("Git: Pull"),
            Some("Git: Push"),
            Some("Git: Commit and sync"),
            None,
            Some("Git: Show changes"),
            Some("Git: Initialize repository"),
            None,
            Some("Git settings"),
        ]
    );
}

/// The action of a menu entry, so a test can dispatch it like the menu bar does.
fn entry_action(menu: usize, entry: usize) -> Box<dyn gpui::Action> {
    let mut menus = crate::keys::menus();
    let item = menus.get_mut(menu).and_then(|menu| menu.items.get_mut(entry));
    let Some(MenuItem::Action { action, .. }) = item else { panic!("an action at menu {menu}, entry {entry}") };
    action.boxed_clone()
}

#[gpui::test]
fn the_about_entry_of_the_application_menu_opens_the_dialog(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "x")]);
    let (root, cx) = start(cx, &fixture, opened(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);
    assert!(dialog(cx, &ws).is_none(), "the dialog starts closed");

    let action = entry_action(0, 0);
    cx.update(|window, app| window.dispatch_action(action, app));
    repaint(cx);
    assert!(dialog(cx, &ws).is_some(), "the menu entry opens the dialog");
}
