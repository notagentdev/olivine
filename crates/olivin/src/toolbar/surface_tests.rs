use super::*;
use crate::workspace::toolbar::{Bar, Button, Config};
use olivin_ui::IconName;

#[gpui::test]
fn status_menu_toggles_each_bar_without_disabling_the_toolbar(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[("a.md", "one")], &["a.md"]);
    for (index, bar) in [(1, "top"), (2, "following"), (3, "fixed")] {
        for enabled in [false, true] {
            click_on(cx, "toolbar-status");
            click_on(cx, &format!("toolbar-menu-{index}"));
            let config = &saved(&setup)["editing_toolbar"];
            assert_eq!(config[bar]["enabled"], if bar == "top" { enabled } else { !enabled }, "{bar}");
            assert_eq!(config["enabled"], true);
        }
    }
}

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
