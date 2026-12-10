use std::time::{SystemTime, UNIX_EPOCH};

use super::*;
use crate::Appearance;

const NAMES: [&str; 12] = [
    "dark",
    "light",
    "one-dark",
    "one-light",
    "tokyo-night",
    "dracula",
    "alucard",
    "anysphere",
    "nord-midnight",
    "nord-light",
    "poimandres-dark",
    "poimandres-light",
];

const CUSTOM: &str = r##"{
    "name": "My Theme",
    "vars": { "page": "base", "base": "#18242C" },
    "colors": { "text": "", "muted": "#999999", "dim": "#777777", "accent": "#8888FF",
        "error": "#D80000", "warning": "#FFD800", "success": "#00D800" },
    "export": { "pageBg": "page", "cardBg": "page", "infoBg": "page" }
}"##;

#[test]
fn builtin_names_and_themes_are_available_in_order() {
    let catalog = ThemeCatalog::default();
    assert_eq!(catalog.names().collect::<Vec<_>>(), NAMES);
    for name in NAMES {
        assert!(catalog.get(name).is_some(), "{name}");
    }
}

#[test]
fn dark_uses_file_colors_and_mixes_them_in_rgb() {
    let catalog = ThemeCatalog::default();
    let dark = catalog.get("dark").expect("built-in dark");
    let page = rgb(0x18181e);
    let text = Rgba::from(Theme::dark().text);
    assert_eq!(dark.background, page.into());
    assert_eq!(dark.tab_strip, dark.background);
    assert_eq!(dark.accent, rgb(0x8a8bbe).into());
    assert_eq!(dark.text, Theme::dark().text);
    for (color, ratio) in
        [(dark.surface, 0.05), (dark.surface_hover, 0.09), (dark.border, 0.12), (dark.control_hover, 0.14)]
    {
        let actual = Rgba::from(color);
        for (result, under, over) in
            [(actual.r, page.r, text.r), (actual.g, page.g, text.g), (actual.b, page.b, text.b)]
        {
            let expected = under + ratio * (over - under);
            assert!((result - expected).abs() < 1e-6, "{result} != {expected} for {ratio}");
        }
        assert_eq!(actual.a, 1.0);
    }
    assert_eq!(dark.selection, dark.accent.opacity(0.4));
}

#[test]
fn nord_light_inherits_the_light_base() {
    let catalog = ThemeCatalog::default();
    let nord = catalog.get("nord-light").expect("built-in nord-light");
    assert_eq!(nord.appearance, Appearance::Light);
    assert_eq!(nord.graph_node, Theme::light().graph_node);
    assert_eq!(nord.text, rgb(0x2e3440).into());
}

#[test]
fn theme_files_resolve_aliases_and_reject_bad_colors() {
    let theme = parse(CUSTOM).expect("theme with chained aliases");
    assert_eq!(theme.background, rgb(0x18242c).into());
    assert_eq!(theme.text, Theme::dark().text);
    for (from, to, error) in [
        ("#18242C", "oops", "unknown color variable"),
        ("#18242C", "#0x1100", "invalid hex color"),
        ("#18242C", "page", "cyclic color variable"),
        (r#""infoBg": "page""#, r##""infoBg": "#1234""##, "invalid hex color"),
        (r#""pageBg": "page""#, r#""pageBg": """#, "empty color for 'export.pageBg'"),
        (r#""pageBg": "page", "#, "", "missing field `pageBg`"),
    ] {
        assert!(parse(&CUSTOM.replace(from, to)).expect_err("failed to parse").contains(error));
    }
}

#[test]
fn a_custom_folder_only_adds_valid_new_theme_names() {
    let age = SystemTime::now().duration_since(UNIX_EPOCH).expect("current time");
    let folder = std::env::temp_dir().join(format!("olivin-themes-{}-{}", std::process::id(), age.as_nanos()));
    fs::create_dir(&folder).expect("temporary theme folder");
    for (name, data) in [
        ("mine.json", CUSTOM),
        ("another.json", CUSTOM),
        ("invalid.json", "not JSON"),
        ("unknown-var.json", &CUSTOM.replace("#18242C", "missing")),
        ("empty-page.json", &CUSTOM.replace(r#""pageBg": "page""#, r#""pageBg": """#)),
        ("dark.json", CUSTOM),
        ("system.json", CUSTOM),
        ("unrelated.txt", CUSTOM),
    ] {
        fs::write(folder.join(name), data).expect("temporary theme file");
    }
    let catalog = ThemeCatalog::load(&folder);
    fs::remove_dir_all(&folder).expect("remove temporary themes");
    assert_eq!(catalog.names().collect::<Vec<_>>(), NAMES.into_iter().chain(["another", "mine"]).collect::<Vec<_>>());
    assert_eq!(catalog.get("dark").expect("built-in dark").background, rgb(0x18181e).into());
    assert_eq!(catalog.get("mine").expect("custom theme").background, rgb(0x18242c).into());
    assert_eq!(catalog.mode("mine"), ThemeMode::Named("mine".into()));
}
