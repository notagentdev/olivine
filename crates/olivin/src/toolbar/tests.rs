use super::*;
use olivin_ui::IconName;
use serde_json::json;

#[gpui::test]
fn toolbar_regex_targets_the_current_line_or_matching_selection_only(cx: &mut gpui::TestAppContext) {
    let view = cx.new(|cx| Editor::new("foo\nλ foo foo\nfoo".into(), cx));
    view.update(cx, |editor, cx| {
        let mut recipe = Recipe {
            regex: true,
            before: "foo".into(),
            after: "bar".into(),
            condition: "λ".into(),
            ..Default::default()
        };
        editor.move_to(6, cx);
        recipe.run(editor, cx);
        assert_eq!(editor.text(), "foo\nλ bar bar\nfoo");
        editor.select_all(cx);
        recipe.condition = "absent".into();
        recipe.run(editor, cx);
        assert_eq!(editor.text(), "foo\nλ bar bar\nfoo");
        recipe.condition = "λ".into();
        recipe.run(editor, cx);
        assert_eq!(editor.text(), "bar\nλ bar bar\nbar");
    });
}

#[gpui::test]
fn toolbar_clipboard_recipe_inserts_only_when_writable_and_text_is_available(cx: &mut gpui::TestAppContext) {
    let view = cx.new(|cx| Editor::new(String::new(), cx));
    view.update(cx, |editor, cx| {
        let recipe = Recipe { clipboard: true, before: "[".into(), after: "]".into(), ..Default::default() };
        recipe.run(editor, cx);
        assert!(editor.text().is_empty());
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("東京".into()));
        recipe.run(editor, cx);
        assert_eq!(editor.text(), "[東京]");
        editor.set_mode(Mode::Reading, cx);
        recipe.run(editor, cx);
        assert_eq!(editor.text(), "[東京]");
    });
}

#[gpui::test]
fn toolbar_wrap_obeys_each_recipe_caret_policy(cx: &mut gpui::TestAppContext) {
    for (next, columns, expected) in [(false, 0, 1..3), (false, 1, 2..2), (true, 0, 5..5)] {
        let view = cx.new(|cx| Editor::new("ab\ncd".into(), cx));
        view.update(cx, |editor, cx| {
            let recipe = Recipe { before: "[".into(), after: "]".into(), next, columns, ..Default::default() };
            recipe.run(editor, cx);
            assert_eq!(editor.text(), "[ab]\ncd");
            assert_eq!(editor.selection(), expected);
        });
    }
}

#[test]
fn toolbar_config_round_trips_and_rejects_bad_fields_and_nested_menus() {
    let config = Config::default();
    assert!(config.enabled && config.top.enabled && !config.fixed.enabled && !config.following.enabled);
    assert_eq!(Config::parse(json!(config)).as_ref(), Some(&config));
    for (key, value) in [("columns", 0), ("size", 33)] {
        let mut bad = json!(config);
        bad["following"][key] = json!(value);
        assert_eq!(Config::parse(bad), None);
    }
    let menu = Button::menu("Inner", IconName::Edit, vec![]);
    let mut bad = config;
    bad.layout.push(Button::menu("Outer", IconName::Edit, vec![menu]));
    assert_eq!(Config::parse(json!(bad)), None);
}

#[test]
fn toolbar_regex_preview_respects_condition_captures_flags_and_scope() {
    let mut r = Recipe {
        regex: true,
        before: "^(foo)".into(),
        after: "<$1>".into(),
        condition: "ok".into(),
        insensitive: true,
        multiline: true,
        ..Default::default()
    };
    assert_eq!(r.preview("foo"), None);
    assert_eq!(r.preview("FOO\nfoo ok").as_deref(), Some("<FOO>\n<foo> ok"));
    r.global = false;
    assert_eq!(r.preview("FOO\nfoo ok").as_deref(), Some("<FOO>\nfoo ok"));
    r.before = "[".into();
    assert_eq!(r.preview("ok"), None);
}
