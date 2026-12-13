use super::settings_toolbar_tests::toolbar_click;
use super::*;

#[gpui::test]
fn layout_clear_requires_confirmation_and_additions_follow_the_selected_menu(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "Layout");
    toolbar_click(cx, "copy-Clear");
    bounds(cx, "settings-toolbar-item-None-0");
    toolbar_click(cx, "copy-Clear");
    assert_eq!(saved(&setup)["editing_toolbar"]["layout"], json!([]));
    for key in ["submenu", "divider", "main", "divider"] {
        toolbar_click(cx, key);
    }
    let items = &saved(&setup)["editing_toolbar"]["layout"];
    assert_eq!(items[0]["menu"][0]["id"], "divider");
    assert_eq!(items[1]["id"], "divider");
    toolbar_click(cx, "delete-None-0");
    assert_eq!(saved(&setup)["editing_toolbar"]["layout"], json!([items[1]]));
}
