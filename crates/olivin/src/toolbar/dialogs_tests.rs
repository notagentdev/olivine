use super::*;
use crate::workspace::toolbar::{Button, Config};
use olivin_ui::IconName;

#[gpui::test]
fn toolbar_tools_transform_the_selected_text_and_undo(cx: &mut TestAppContext) {
    let list = "- A\n  - B\n  - C";
    let table = "|  |  |\n| --- | --- |\n| A | B |\n|  | C |";
    for (id, before, after) in [
        ("symbols", "中文abc,你好!", "中文 abc，你好！"),
        ("blanks", "a\nb", "a\n\nb"),
        ("remove-blanks", "a\n\nb", "a\nb"),
        ("split", "a,b", "a\nb"),
        ("dedupe", "a\nb\na", "a\nb"),
        ("trim", " a \n b ", "a\nb"),
        ("compress", "a   b", "a b"),
        ("whitespace", "a \nb", "ab"),
        ("to-table", list, table),
        ("to-list", table, list),
        ("merge", "a\nb", "a b"),
        ("extract", "a[b]c[d]", "b\nd"),
    ] {
        let config =
            Config { layout: vec![Button::new(&format!("toolbar:{id}"), IconName::Edit)], ..Default::default() };
        let (setup, window) = setup_from(cx, &[("a.md", before)], &["a.md"], Some(json!({"editing_toolbar":config})));
        if !matches!(id, "blanks" | "extract" | "to-list") {
            press(window, "secondary-a");
        }
        click_on(window, "toolbar-top-0");
        if matches!(id, "merge" | "extract") {
            click_on(window, "toolbar-apply");
        }
        assert_eq!(text(window, &setup.workspace).as_deref(), Some(after), "{id}");
        press(window, "secondary-z");
        assert_eq!(text(window, &setup.workspace).as_deref(), Some(before), "undo {id}");
    }
}

#[gpui::test]
fn toolbar_wrap_dialog_inserts_a_prefix_on_each_line(cx: &mut TestAppContext) {
    let config = Config { layout: vec![Button::new("toolbar:wrap", IconName::Edit)], ..Default::default() };
    let (setup, cx) = setup_from(cx, &[("a.md", "one\ntwo")], &["a.md"], Some(json!({"editing_toolbar":config})));
    click_on(cx, "toolbar-top-0");
    cx.simulate_input("# ");
    press(cx, "secondary-enter");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "# one\n# two");
}

#[gpui::test]
fn toolbar_edits_the_existing_image_instead_of_nesting_a_link(cx: &mut TestAppContext) {
    let config = Config { layout: vec![Button::new("toolbar:link", IconName::Link)], ..Default::default() };
    let (setup, cx) =
        setup_from(cx, &[("a.md", "![東京|20x30](a.png)")], &["a.md"], Some(json!({"editing_toolbar":config})));
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-0");
    click_on(cx, "toolbar-New lines");
    click_on(cx, "toolbar-apply");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "\n![東京|20x30](a.png)\n");
}

#[gpui::test]
fn toolbar_numbering_can_be_cancelled_before_applying_defaults(cx: &mut TestAppContext) {
    let config = Config { layout: vec![Button::new("toolbar:number", IconName::Edit)], ..Default::default() };
    let (setup, cx) = setup_from(cx, &[("a.md", "one\n二")], &["a.md"], Some(json!({"editing_toolbar":config})));
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-0");
    press(cx, "escape");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "one\n二");
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-0");
    click_on(cx, "toolbar-apply");
    assert_eq!(text(cx, &setup.workspace).unwrap(), "1. one\n2. 二");
}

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
    for kind in ["bug", "question", "success", "warning"] {
        click_on(cx, &format!("toolbar-kind-{kind}"));
    }
    click_on(cx, "toolbar-field-Title");
    cx.simulate_input("Careful");
    repaint(cx);
    click_on(cx, "toolbar-fold");
    click_on(cx, "toolbar-fold");
    click_on(cx, "toolbar-apply");
    let note = text(cx, &setup.workspace).unwrap();
    assert!(note.starts_with("> [!warning]- Careful") && note.ends_with("> one\n> 二"), "{note:?}");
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

#[gpui::test]
fn fetching_a_link_title_only_contacts_the_page_on_click_and_can_be_undone(cx: &mut TestAppContext) {
    use crate::web_pictures_tests::Server;
    use crate::workspace::web_pictures::{Limits, Store};
    let server = Server::page("<head><title>東京 &amp; Paris</title></head>");
    let url = server.url("/title");
    let config = Config { layout: vec![Button::new("toolbar:link", IconName::Link)], ..Default::default() };
    let (setup, cx) = setup_from(cx, &[("a.md", "Label")], &["a.md"], Some(json!({"editing_toolbar":config})));
    let cache = tempfile::tempdir().unwrap();
    cx.update(|_, app| app.set_global(Store::for_test(Limits::in_folder_for_test(cache.path().into()))));
    press(cx, "secondary-a");
    click_on(cx, "toolbar-top-0");
    click_on(cx, "toolbar-field-URL");
    press(cx, "secondary-a");
    cx.simulate_input(&url);
    repaint(cx);
    assert_eq!(server.count(), 0);
    click_on(cx, "toolbar-fetch-title");
    repaint(cx);
    assert_eq!(server.count(), 1);
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("Label"));
    click_on(cx, "toolbar-apply");
    assert_eq!(text(cx, &setup.workspace).unwrap(), format!("[Label]({url} \"東京 & Paris\")"));
    assert_eq!(std::fs::read_dir(cache.path()).unwrap().count(), 0);
    press(cx, "secondary-z");
    assert_eq!(text(cx, &setup.workspace).as_deref(), Some("Label"));
}
