use super::*;
use serde_json::json;

#[test]
fn imported_layout_rejects_missing_or_ambiguous_commands() {
    let mut recipe = Recipe::default();
    recipe.button.id = "custom:quote".into();
    recipe.button.name = "引用".into();
    let config = Config { layout: vec![recipe.button.clone()], custom: vec![recipe.clone()], ..Default::default() };
    let valid = json!(config);
    assert_eq!(json!(Config::parse(valid.clone()).unwrap()), valid);
    for commands in [json!([]), json!([recipe, recipe])] {
        let mut data = valid.clone();
        data["custom"] = commands;
        assert!(Config::parse(data).is_none());
    }
}

#[test]
fn invalid_colours_or_dimensions_reject_the_entire_import() {
    for (key, value) in
        [("fill", json!("#123")), ("ink", json!("#FFFFFFGG")), ("size", json!(33)), ("columns", json!(0))]
    {
        let mut data = json!(Config::default());
        data["following"][key] = value;
        assert!(Config::parse(data).is_none(), "{key}");
    }
}
