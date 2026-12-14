use super::*;
use crate::ui_tests::active_path;

#[gpui::test]
fn disabling_fuzzy_search_requires_a_contiguous_match_in_an_open_task(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "- [x] abc"), ("b.md", "- [ ] alphabetic")]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        w.settings.as_mut().unwrap().1.tasks.insert("fuzzy".into(), false.into());
    });
    command(cx, "tasks:quick-search");
    cx.simulate_input("abc");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert!(ws.read_with(cx, |w, _| w.tasks.dialog.is_some()));
    cx.simulate_keystrokes("secondary-a");
    cx.simulate_input("PHAB");
    repaint(cx);
    cx.simulate_keystrokes("up enter");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("b.md"));
}

#[gpui::test]
fn escape_returns_typing_to_the_active_note(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "")]);
    let (root, cx) = start(cx, &f, Launch { open: vec!["a.md".into()], ..opening(&f) });
    let ws = workspace(cx, &root);
    command(cx, "tasks:quick-search");
    cx.simulate_keystrokes("escape");
    repaint(cx);
    cx.simulate_input("春");
    assert_eq!(crate::ui_tests::text(cx, &ws).as_deref(), Some("春"));
}

#[gpui::test]
fn no_hits_keep_search_open_and_a_narrower_list_clamps_the_selection(cx: &mut TestAppContext) {
    let f = Fixture::new(&[("a.md", "- [ ] Read\n- [ ] Write"), ("章.md", "- [ ] 翻訳")]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    command(cx, "tasks:quick-search");
    cx.simulate_input("zzzzz");
    repaint(cx);
    cx.simulate_keystrokes("down enter");
    repaint(cx);
    assert!(ws.read_with(cx, |ws, _| ws.tasks.dialog.is_some()));
    cx.simulate_keystrokes("secondary-a backspace down down");
    repaint(cx);
    cx.simulate_input("翻訳");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("章.md"));
}
