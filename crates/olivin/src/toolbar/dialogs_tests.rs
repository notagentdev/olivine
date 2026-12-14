use super::*;
use crate::workspace::toolbar::{Button, Config};
use olivin_ui::IconName;

#[gpui::test]
fn image_dimensions_require_a_positive_width_before_applying(cx: &mut TestAppContext) {
    let config = Config { layout: vec![Button::new("toolbar:link", IconName::Link)], ..Default::default() };
    let (setup, cx) = setup_from(cx, &[("a.md", "東京")], &["a.md"], Some(json!({"editing_toolbar":config})));
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-0");
    click_on(cx, "toolbar-Image");
    for (field, input) in [("URL", "photo.png"), ("Height", "30"), ("Width", "0"), ("Width", "20")] {
        click_on(cx, &format!("toolbar-field-{field}"));
        press(cx, "secondary-a");
        cx.simulate_input(input);
        repaint(cx);
        if field == "Width" {
            assert_eq!(text(cx, &setup.workspace).unwrap(), "東京");
            click_on(cx, "toolbar-apply");
        }
    }
    assert_eq!(text(cx, &setup.workspace).unwrap(), "![東京|20x30](photo.png)");
}

#[gpui::test]
fn invalid_link_keeps_the_dialog_open_until_cancel(cx: &mut TestAppContext) {
    let config = Config { layout: vec![Button::new("toolbar:link", IconName::Link)], ..Default::default() };
    let (setup, cx) = setup_from(cx, &[("a.md", "東京")], &["a.md"], Some(json!({"editing_toolbar":config})));
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-0");
    click_on(cx, "toolbar-field-URL");
    press(cx, "secondary-a backspace");
    click_on(cx, "toolbar-apply");
    click_on(cx, "toolbar-cancel");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "東京");
    press(cx, "secondary-a");
    cx.simulate_input("new");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "new");
}

#[gpui::test]
fn collapsed_warning_quotes_each_selected_line(cx: &mut TestAppContext) {
    let config = Config { layout: vec![Button::new("toolbar:callout", IconName::Info)], ..Default::default() };
    let (setup, cx) = setup_from(cx, &[("a.md", "one\n二")], &["a.md"], Some(json!({"editing_toolbar":config})));
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-0");
    click_on(cx, "toolbar-kind-warning");
    click_on(cx, "toolbar-fold");
    click_on(cx, "toolbar-fold");
    click_on(cx, "toolbar-apply");
    let note = text(cx, &setup.workspace).unwrap();
    assert!(note.starts_with("> [!warning]-") && note.ends_with("> one\n> 二"), "{note:?}");
}

#[gpui::test]
fn a_link_with_spaces_and_a_quoted_title_is_inserted_as_one_undo_step(cx: &mut TestAppContext) {
    let config = Config { layout: vec![Button::new("toolbar:link", IconName::Link)], ..Default::default() };
    let (setup, cx) = setup_from(cx, &[("a.md", "東京")], &["a.md"], Some(json!({"editing_toolbar":config})));
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-0");
    for (field, input) in [("URL", "My file.md"), ("Title", "A \"quote\"")] {
        click_on(cx, &format!("toolbar-field-{field}"));
        press(cx, "secondary-a");
        cx.simulate_input(input);
        repaint(cx);
    }
    click_on(cx, "toolbar-apply");
    assert_eq!(text(cx, &setup.workspace).unwrap(), r#"[東京](My%20file.md "A \"quote\"")"#);
    press(cx, "secondary-z");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "東京");
}
