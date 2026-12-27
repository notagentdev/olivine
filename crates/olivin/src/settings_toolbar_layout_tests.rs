use super::settings_toolbar_tests::{toolbar_click, toolbar_input};
use super::*;

#[gpui::test]
fn a_searched_command_can_be_added_once_per_list_and_renamed(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    for key in ["Layout", "copy-Clear", "copy-Clear"] {
        toolbar_click(cx, key);
    }
    toolbar_input(cx, "Search", "file:new-note");
    for key in ["add-file:new-note", "add-file:new-note", "item-None-0"] {
        toolbar_click(cx, key);
    }
    let before = saved(&setup);
    toolbar_input(cx, "Icon", "missing");
    toolbar_click(cx, "rename");
    assert_eq!(saved(&setup), before);
    toolbar_input(cx, "Icon", "search");
    toolbar_click(cx, "icons/search.svg");
    toolbar_input(cx, "Name", "新規");
    toolbar_click(cx, "rename");
    let data = &saved(&setup)["editing_toolbar"]["layout"];
    assert_eq!(data.as_array().unwrap().len(), 1);
    assert_eq!(data[0]["id"], "file:new-note");
    assert_eq!(data[0]["name"], "新規");
    assert_eq!(data[0]["icon"], "icons/search.svg");
}

#[gpui::test]
fn copying_an_independent_layout_requires_confirmation_and_preserves_source(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    for key in ["independent", "Layout", "Fixed", "copy-Clear", "copy-Clear", "divider", "Following", "copy-Fixed"] {
        toolbar_click(cx, key);
    }
    let before = saved(&setup);
    assert!(before["editing_toolbar"]["following"]["layout"].is_null());
    toolbar_click(cx, "copy-Fixed");
    let data = &saved(&setup)["editing_toolbar"];
    assert_eq!(data["following"]["layout"], before["editing_toolbar"]["fixed"]["layout"]);
    assert_eq!(data["fixed"], before["editing_toolbar"]["fixed"]);
}

#[gpui::test]
fn renaming_and_removing_a_recipe_updates_deployed_buttons(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "Commands");
    for (key, value) in [("ID", "wrap"), ("Name", "Braces"), ("Before", "{"), ("After", "}")] {
        toolbar_input(cx, key, value);
    }
    for key in ["After-Tab", "Clipboard", "Next line", "save", "deploy-custom:wrap", "edit-custom:wrap"] {
        toolbar_click(cx, key);
    }
    let initial = saved(&setup);
    let recipe = &initial["editing_toolbar"]["custom"][0];
    assert_eq!(recipe["clipboard"], true);
    assert_eq!(recipe["next"], true);
    assert_eq!(recipe["before"], "{");
    assert_eq!(recipe["after"], "}\t");
    toolbar_input(cx, "ID", "not valid!");
    toolbar_click(cx, "save");
    assert_eq!(saved(&setup), initial);
    toolbar_input(cx, "ID", "new");
    toolbar_click(cx, "save");
    let data = saved(&setup);
    let layout = data["editing_toolbar"]["layout"].as_array().unwrap();
    assert_eq!(layout.last().unwrap()["id"], "custom:new");
    toolbar_click(cx, "remove-custom:new");
    let data = saved(&setup);
    assert_eq!(data["editing_toolbar"]["custom"], json!([]));
    assert_eq!(data["editing_toolbar"]["layout"].as_array().unwrap().len() + 1, layout.len());
}

#[gpui::test]
fn regex_examples_save_the_condition_and_options(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "Commands");
    toolbar_input(cx, "ID", "highlight");
    toolbar_input(cx, "Name", "Mark");
    for key in ["Regex", "Ignore case", "Multiline", "Global", "example-Highlight", "save"] {
        toolbar_click(cx, key);
    }
    let recipe = &saved(&setup)["editing_toolbar"]["custom"][0];
    assert_eq!(recipe["condition"], "important");
    assert_eq!(recipe["regex"], true);
    assert_eq!(recipe["insensitive"], true);
    assert_eq!(recipe["multiline"], true);
    assert_eq!(recipe["global"], false);
}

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
    for key in ["submenu", "main", "inside-None-0", "divider", "main", "divider"] {
        toolbar_click(cx, key);
    }
    let items = &saved(&setup)["editing_toolbar"]["layout"];
    assert_eq!(items[0]["menu"][0]["id"], "divider");
    assert_eq!(items[1]["id"], "divider");
    toolbar_click(cx, "delete-None-0");
    assert_eq!(saved(&setup)["editing_toolbar"]["layout"], json!([items[1]]));
}

#[gpui::test]
fn the_icon_picker_offers_every_icon(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    for key in ["Layout", "copy-Clear", "copy-Clear"] {
        toolbar_click(cx, key);
    }
    toolbar_input(cx, "Search", "file:new-note");
    for key in ["add-file:new-note", "item-None-0"] {
        toolbar_click(cx, key);
    }
    toolbar_click(cx, "Icon");
    press(cx, "secondary-a backspace");
    repaint(cx);
    let last = olivin_ui::IconName::ALL.last().unwrap().path();
    toolbar_click(cx, last);
    toolbar_click(cx, "rename");
    assert_eq!(saved(&setup)["editing_toolbar"]["layout"][0]["icon"], last);
}

#[gpui::test]
fn every_command_can_be_added_to_the_toolbar(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    toolbar_click(cx, "Layout");
    for command in crate::commands::all() {
        bounds(cx, &format!("settings-toolbar-add-{}", command.id));
    }
}

#[gpui::test]
fn the_example_of_the_bar_shows_every_button(cx: &mut TestAppContext) {
    let (setup, cx) = setup(cx, &[], &[]);
    open_settings(cx, &setup);
    section(cx, "editing-toolbar");
    for key in ["Layout", "copy-Clear", "copy-Clear"] {
        toolbar_click(cx, key);
    }
    for _ in 0..12 {
        toolbar_click(cx, "divider");
    }
    toolbar_click(cx, "Appearance");
    bounds(cx, "settings-toolbar-example-11");
}
