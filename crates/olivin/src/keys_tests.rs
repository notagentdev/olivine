use super::*;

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
