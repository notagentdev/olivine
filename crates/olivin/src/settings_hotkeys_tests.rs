use super::*;

#[gpui::test]
fn resetting_a_conflict_clears_the_warning_on_both_commands(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"hotkeys":{"file:new-whiteboard":"secondary-n"}})));
    let view = open_settings(cx, &setup);
    section(cx, "hotkeys");
    click_on(cx, "settings-hotkey-file:new-whiteboard-reset");
    for id in ["file:new-whiteboard", "file:new-note"] {
        assert!(!row(cx, &view, id).1);
    }
    assert!(saved(&setup)["hotkeys"].get("file:new-whiteboard").is_none());
}

#[gpui::test]
fn a_conflict_with_a_filtered_out_command_stays_visible(cx: &mut TestAppContext) {
    let (setup, cx) = setup_from(cx, &[], &[], Some(json!({"hotkeys":{"file:new-whiteboard":"secondary-n"}})));
    let view = open_settings(cx, &setup);
    section(cx, "hotkeys");
    click_on(cx, "settings-field-filter");
    cx.simulate_input(" WHITEBOARD ");
    repaint(cx);
    assert!(rows(cx, &view).iter().all(|r| r.0 != "file:new-note"));
    assert!(row(cx, &view, "file:new-whiteboard").1);
}
