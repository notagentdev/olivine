use super::*;
use crate::workspace::toolbar::{Bar, Button, Config};
use olivin_ui::IconName;

#[gpui::test]
fn a_fixed_bar_uses_its_own_layout_when_independent(cx: &mut TestAppContext) {
    let bold = Button::new("editor:toggle-bold", IconName::Bold);
    let fixed = Bar { enabled: true, layout: Some(vec![bold]), ..Default::default() };
    let config = Config { independent: true, fixed, ..Default::default() };
    let (setup, cx) = setup_from(cx, &[("a.md", "one")], &["a.md"], Some(json!({"editing_toolbar":config})));
    press(cx, "secondary-a");
    bounds(cx, "toolbar-top-1");
    assert!(cx.debug_bounds("toolbar-fixed-1").is_none());
    click_on(cx, "toolbar-fixed-0");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "**one**");
}
