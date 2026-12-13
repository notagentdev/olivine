use super::*;
use crate::workspace::toolbar::{Button, Config};
use olivin_ui::IconName;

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
