use super::*;

#[test]
fn every_native_menu_item_dispatches_the_action_advertised_by_its_title() {
    for menu in keys::menus() {
        for item in menu.items {
            if let gpui::MenuItem::Action { name, action, .. } = item {
                assert!(
                    crate::commands::all()
                        .iter()
                        .any(|cmd| cmd.title == name.as_ref() && action.partial_eq((cmd.action)().as_ref())),
                    "{name}"
                );
            }
        }
    }
}

#[gpui::test]
fn applying_the_same_remap_twice_does_not_restore_the_old_binding(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    let hotkeys = BTreeMap::from([("file:new-note".into(), Some("secondary-shift-u".into()))]);
    for _ in 0..2 {
        cx.update(|_, app| keys::apply_hotkeys(&hotkeys, app));
    }
    press(cx, "secondary-n");
    assert!(titles(cx, &setup.workspace).is_empty());
    press(cx, "secondary-shift-u");
    assert_eq!(titles(cx, &setup.workspace), ["Untitled"]);
}

#[gpui::test]
fn unbinding_new_note_keeps_editor_shortcuts(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "one")], &["a.md"]);
    cx.update(|_, app| keys::apply_hotkeys(&BTreeMap::from([("file:new-note".into(), None)]), app));
    press(cx, "secondary-n secondary-a");
    cx.simulate_input("春");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "春");
    press(cx, "secondary-z");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "one");
    assert_eq!(titles(cx, &setup.workspace), ["a"]);
}
