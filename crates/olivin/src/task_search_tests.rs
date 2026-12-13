use super::*;
use crate::ui_tests::active_path;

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
