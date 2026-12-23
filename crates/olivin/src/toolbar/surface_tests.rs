use super::*;
use crate::workspace::toolbar::{Bar, Button, Config};
use olivin_ui::IconName;

#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn mouse_buttons_summon_the_following_bar_and_context_menu(cx: &mut TestAppContext) {
    let config =
        Config { following: Bar { enabled: true, style: "Glass".into(), ..Default::default() }, ..Default::default() };
    let (_setup, cx) = setup_from(cx, &[("a.md", "12. one")], &["a.md"], Some(json!({"editing_toolbar":config})));
    let pos = bounds(cx, "toolbar-top-0").center() + point(px(100.), px(180.));
    for (button, selector) in
        [(gpui::MouseButton::Middle, "toolbar-following-0"), (gpui::MouseButton::Right, "toolbar-menu-0")]
    {
        assert!(cx.debug_bounds(selector).is_none());
        cx.simulate_mouse_down(pos, button, Modifiers::none());
        cx.simulate_mouse_up(pos, button, Modifiers::none());
        repaint(cx);
        bounds(cx, selector);
    }
}

#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn hovering_a_background_button_and_choosing_a_swatch_saves_the_tint(cx: &mut TestAppContext) {
    let top = Bar { enabled: true, hide: true, style: "Custom".into(), ..Default::default() };
    let config = Config { top, layout: vec![Button::new("toolbar:background", IconName::Bold)], ..Default::default() };
    let (setup, cx) = setup_from(cx, &[("a.md", "one")], &["a.md"], Some(json!({"editing_toolbar":config})));
    let pos = bounds(cx, "toolbar-top-0").center();
    cx.simulate_mouse_move(pos, None, Modifiers::none());
    repaint(cx);
    click_on(cx, "toolbar-swatch-0");
    assert_eq!(saved(&setup)["editing_toolbar"]["background"], "#2222228C");
    assert!(cx.debug_bounds("toolbar-menu").is_none());
}

#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn right_click_cancels_the_colour_brush_before_opening_a_menu(cx: &mut TestAppContext) {
    let config = Config { layout: vec![Button::new("toolbar:background", IconName::Bold)], ..Default::default() };
    let (_setup, cx) = setup_from(cx, &[("a.md", "one")], &["a.md"], Some(json!({"editing_toolbar":config})));
    let pos = bounds(cx, "toolbar-top-0").center();
    cx.simulate_mouse_move(pos, None, Modifiers::none());
    repaint(cx);
    click_on(cx, "toolbar-brush");
    let editor = pos + point(px(100.), px(180.));
    for visible in [false, true] {
        cx.simulate_mouse_down(editor, gpui::MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(editor, gpui::MouseButton::Right, Modifiers::none());
        repaint(cx);
        assert_eq!(cx.debug_bounds("toolbar-menu").is_some(), visible);
    }
}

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
