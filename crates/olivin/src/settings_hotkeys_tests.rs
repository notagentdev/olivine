use super::*;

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
