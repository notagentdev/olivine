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
fn an_opted_in_rewrite_row_sends_only_when_clicked(cx: &mut TestAppContext) {
    let mut config = Config::default();
    config.following.enabled = true;
    config.ai.enabled = true;
    config.ai.consent = true;
    config.ai.rewrite_enabled = true;
    config.ai.endpoint = "https://writing.example.com/v1".into();
    config.ai.model = "small".into();
    let (setup, cx) = setup_from(cx, &[("a.md", "one two")], &["a.md"], Some(json!({"editing_toolbar":config})));
    let offline =
        setup.workspace.update(cx, |workspace, _| workspace.assistant_offline_for_test(vec![Ok("better".into())]));
    press(cx, "secondary-a");

    bounds(cx, "toolbar-rewrite-improve");
    assert!(offline.lock().expect("the fake service").asks.is_empty());
    click_on(cx, "toolbar-rewrite-improve");
    assert_eq!(offline.lock().expect("the fake service").asks.len(), 1, "the explicit action sends the selection");
    bounds(cx, "assistant-result");
}

#[gpui::test]
fn rewrite_row_disappears_when_selection_or_focus_changes(cx: &mut TestAppContext) {
    let mut config = Config::default();
    config.following.enabled = true;
    config.ai.enabled = true;
    config.ai.consent = true;
    config.ai.rewrite_enabled = true;
    config.ai.endpoint = "https://writing.example.com/v1".into();
    let (setup, cx) = setup_from(cx, &[("a.md", "one two")], &["a.md"], Some(json!({"editing_toolbar":config})));
    let offline = setup.workspace.update(cx, |workspace, _| workspace.assistant_offline_for_test(vec![]));
    press(cx, "secondary-a");
    bounds(cx, "toolbar-rewrite-improve");
    press(cx, "right");
    assert!(cx.debug_bounds("toolbar-rewrite-improve").is_none());
    press(cx, "secondary-a");
    bounds(cx, "toolbar-rewrite-improve");
    open_settings(cx, &setup);
    assert!(cx.debug_bounds("toolbar-rewrite-improve").is_none());
    assert!(offline.lock().expect("the fake service").asks.is_empty());
}

#[gpui::test]
fn the_rewrite_row_stays_hidden_when_it_is_not_opted_in(cx: &mut TestAppContext) {
    let mut config = Config::default();
    config.following.enabled = true;
    config.ai.enabled = true;
    config.ai.consent = true;
    let (_setup, cx) = setup_from(cx, &[("a.md", "one two")], &["a.md"], Some(json!({"editing_toolbar":config})));
    press(cx, "secondary-a");

    assert!(cx.debug_bounds("toolbar-rewrite-improve").is_none());
}

#[gpui::test]
fn the_rewrite_row_requires_a_selection_that_meets_the_minimum(cx: &mut TestAppContext) {
    let mut config = Config::default();
    config.following.enabled = true;
    config.ai.enabled = true;
    config.ai.consent = true;
    config.ai.rewrite_enabled = true;
    config.ai.rewrite_min_length = 8;
    let (_setup, cx) = setup_from(cx, &[("a.md", "one two")], &["a.md"], Some(json!({"editing_toolbar":config})));

    assert!(cx.debug_bounds("toolbar-rewrite-improve").is_none());
    press(cx, "secondary-a");
    assert!(cx.debug_bounds("toolbar-rewrite-improve").is_none());
}

#[test]
fn ai_actions_are_valid_layout_buttons_but_unknown_actions_are_not() {
    let mut config = Config::default();
    config.layout =
        crate::workspace::toolbar::ai::ACTIONS.iter().map(|action| Button::new(&action.id(), IconName::Wand)).collect();
    assert!(Config::parse(json!(config)).is_some());
    config.layout.push(Button::new("ai:unknown", IconName::Wand));
    assert!(Config::parse(json!(config)).is_none());
}

#[gpui::test]
fn disabling_and_reenabling_ai_preserves_the_user_toolbar_layout(cx: &mut TestAppContext) {
    let mut config = Config::default();
    config.ai.enabled = true;
    config.following.enabled = true;
    config.fixed.enabled = true;
    config.layout = vec![Button::new("editor:toggle-bold", IconName::Bold), Button::new("ai:improve", IconName::Wand)];
    let original = config.layout.clone();
    let (setup, cx) = setup_from(cx, &[("a.md", "one two")], &["a.md"], Some(json!({"editing_toolbar":config})));
    let mut menu_counts = Vec::new();
    for enabled in [false, true] {
        open_settings(cx, &setup);
        section(cx, "editing-toolbar");
        super::settings_toolbar_tests::toolbar_click(cx, "AI");
        super::settings_toolbar_tests::toolbar_click(cx, "ai-enabled");
        click_on(cx, "settings-close");
        press(cx, "secondary-a");
        bounds(cx, "toolbar-top-0");
        bounds(cx, "toolbar-fixed-0");
        bounds(cx, "toolbar-following-0");
        let saved_toolbar = &saved(&setup)["editing_toolbar"];
        assert_eq!(saved_toolbar["layout"], json!(original));
        assert_eq!(saved_toolbar["ai"]["enabled"], enabled);
        let first = bounds(cx, "toolbar-top-0");
        let second = first.center() + point(first.size.width, px(0.));
        cx.simulate_mouse_down(second, gpui::MouseButton::Left, Modifiers::none());
        cx.simulate_mouse_up(second, gpui::MouseButton::Left, Modifiers::none());
        repaint(cx);
        assert_eq!(setup.workspace.read_with(cx, |ws, _| ws.assistant_state_for_test()).is_some(), enabled);
        if enabled {
            bounds(cx, "toolbar-following-1");
            bounds(cx, "toolbar-fixed-1");
            press(cx, "escape");
        }
        let position = bounds(cx, "toolbar-top-0").center() + point(px(100.), px(180.));
        cx.simulate_mouse_down(position, gpui::MouseButton::Right, Modifiers::none());
        cx.simulate_mouse_up(position, gpui::MouseButton::Right, Modifiers::none());
        repaint(cx);
        bounds(cx, "toolbar-menu");
        menu_counts.push(
            (0..40)
                .filter(|index| cx.debug_bounds(crate::ui_tests::selector(&format!("toolbar-menu-{index}"))).is_some())
                .count(),
        );
        press(cx, "escape");
    }
    assert_eq!(menu_counts.last().copied(), menu_counts.first().map(|count| count + 1));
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
