//! A headless test of the way into the settings that a person sees: the gear in
//! the foot of the sidebar.

use gpui::TestAppContext;

use crate::root::Launch;
use crate::ui_tests::{Fixture, bounds, click, opening, repaint, start, workspace};

#[gpui::test]
fn a_click_on_the_settings_gear_opens_the_dialog_and_a_second_closes_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "x")]);
    let launch = Launch { open: vec!["a.md".to_owned()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let ws = workspace(cx, &root);
    repaint(cx);

    let gear = bounds(cx, "Settings");
    let close = bounds(cx, "Close vault");
    assert_eq!(gear.center().y, close.center().y, "both foot buttons stand in one row");
    assert_eq!(gear.size.width, close.size.width, "and are the same size");

    let shown = |cx: &TestAppContext| cx.read(|app| ws.read(app).settings_view_for_test().is_some());
    assert!(!shown(cx), "the settings start closed");

    click(cx, "Settings");
    repaint(cx);
    assert!(shown(cx), "the gear opens the settings");

    click(cx, "Settings");
    repaint(cx);
    assert!(!shown(cx), "a second click closes them");

    click(cx, "Close vault");
    repaint(cx);
    cx.read(|app| assert!(root.read(app).workspace_for_test().is_none(), "Close vault still closes the vault"));
}
