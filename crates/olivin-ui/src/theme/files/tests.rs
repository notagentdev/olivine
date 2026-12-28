use std::time::{SystemTime, UNIX_EPOCH};

use super::*;
use crate::{Appearance, Hue, contrast};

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

const ROLES: &str = r##"{
    "name": "Roles",
    "vars": {},
    "colors": { "text": "", "muted": "#999999", "dim": "#777777", "accent": "#8888FF",
        "error": "#D80000", "warning": "#FFD800", "success": "#00D800",
        "mdHeading": "#112233", "mdLink": "", "mdListBullet": "#445566",
        "syntaxKeyword": "#778899", "syntaxType": "#AABBCC",
        "hueRed": "#010203", "canvas2": "#040506", "graphEdge": "#070809" },
    "export": { "pageBg": "#18242C", "cardBg": "#18242C", "infoBg": "#18242C" }
}"##;

fn assert_blend(actual: Hsla, page: Hsla, over: Hsla, ratio: f32) {
    let (actual, page, over) = (Rgba::from(actual), Rgba::from(page), Rgba::from(over));
    for (result, under, to) in [(actual.r, page.r, over.r), (actual.g, page.g, over.g), (actual.b, page.b, over.b)] {
        let expected = under + ratio * (to - under);
        assert!((result - expected).abs() < 1e-6, "{result} != {expected} for {ratio}");
    }
    assert_eq!(actual.a, 1.0);
}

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
    let text = Theme::dark().text;
    assert_eq!(dark.background, page.into());
    assert_eq!(dark.tab_strip, dark.background);
    assert_eq!(dark.accent, rgb(0x8a8bbe).into());
    assert_eq!(dark.text, text);
    for (color, ratio) in
        [(dark.surface, 0.05), (dark.surface_hover, 0.09), (dark.border, 0.12), (dark.control_hover, 0.14)]
    {
        assert_blend(color, page.into(), text, ratio);
    }
    assert_eq!(dark.selection, dark.accent.opacity(0.4));
    assert_eq!(dark.graph_node, rgb(0x808080).into());
    assert_eq!(dark.graph_node_unresolved, rgb(0x666666).into());
    assert_eq!(dark.graph_node_focused, dark.accent);
    assert_eq!(dark.graph_edge_highlight, dark.accent);
    assert_eq!(dark.graph_text, dark.text);
    assert_eq!(dark.canvas_dot, dark.border);
    assert_blend(dark.graph_edge, page.into(), text, 0.17);
    assert_blend(dark.canvas_card_border, page.into(), text, 0.30);
}

#[test]
fn nord_light_inherits_the_light_base() {
    let catalog = ThemeCatalog::default();
    let nord = catalog.get("nord-light").expect("built-in nord-light");
    assert_eq!(nord.appearance, Appearance::Light);
    assert_eq!(nord.graph_node, rgb(0x4c566a).into());
    assert_eq!(nord.text, rgb(0x2e3440).into());
    assert_blend(nord.canvas_dot, rgb(0xeceff4).into(), rgb(0x2e3440).into(), 0.28);
}

#[test]
fn builtin_themes_keep_the_hues_and_the_highlights_of_their_base() {
    let catalog = ThemeCatalog::default();
    for name in NAMES {
        let theme = catalog.get(name).expect("built-in theme");
        let base = if theme.background.l > 0.5 { Theme::light() } else { Theme::dark() };
        assert_eq!(theme.palette, base.palette, "{name}");
        assert_eq!(theme.canvas_colors, base.canvas_colors, "{name}");
        assert_eq!(theme.graph_node_tag, base.graph_node_tag, "{name}");
        assert_eq!(theme.graph_node_attachment, base.graph_node_attachment, "{name}");
    }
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
        assert!(parse(&CUSTOM.replace(from, to)).expect_err("failed to parse").fault.contains(error));
    }
}

#[test]
fn a_file_may_keep_the_alpha_of_a_colour() {
    let json = ROLES.replace("\"mdHeading\": \"#112233\"", "\"mdHeading\": \"#11223380\"");
    let theme = parse(&json).expect("a theme file with an eighth bit");
    let heading = Rgba::from(theme.markdown.heading);
    let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
    let channels = [channel(heading.r), channel(heading.g), channel(heading.b), channel(heading.a)];
    // The colour is kept, to the one step of eight bits the format has.
    for (actual, expected) in channels.iter().zip([0x11, 0x22, 0x33, 0x80]) {
        assert!(actual.abs_diff(expected) <= 1, "{channels:?} is not #11223380");
    }
    // The other roles, and the backgrounds, still take six digits.
    assert_eq!(theme.markdown.list_bullet, rgb(0x445566).into());
    assert_eq!(theme.background, rgb(0x18242C).into());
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
    assert_eq!(ThemeCatalog::load(&folder.join("missing")).names().collect::<Vec<_>>(), NAMES);
    let file = folder.join("not-a-folder");
    fs::write(&file, CUSTOM).unwrap();
    assert_eq!(ThemeCatalog::load(&file).names().collect::<Vec<_>>(), NAMES);
    let catalog = ThemeCatalog::load(&folder);
    fs::remove_dir_all(&folder).expect("remove temporary themes");
    assert_eq!(catalog.names().collect::<Vec<_>>(), NAMES.into_iter().chain(["another", "mine"]).collect::<Vec<_>>());
    assert_eq!(catalog.get("dark").expect("built-in dark").background, rgb(0x18181e).into());
    assert_eq!(catalog.get("mine").expect("custom theme").background, rgb(0x18242c).into());
    assert_eq!(catalog.mode("mine"), ThemeMode::Named("mine".into()));
}

#[test]
fn the_markdown_and_code_roles_of_a_file_colour_the_note() {
    let theme = parse(ROLES).expect("theme with roles");
    assert_eq!(theme.markdown.heading, rgb(0x112233).into());
    assert_eq!(theme.markdown.list_bullet, rgb(0x445566).into());
    assert_eq!(theme.syntax.keyword, rgb(0x778899).into());
    assert_eq!(theme.syntax.type_name, rgb(0xaabbcc).into());
    // A role the file leaves empty is derived, and reads on the page.
    assert_eq!(theme.markdown.link, theme.readable(theme.accent_text));
    assert_eq!(theme.syntax.function, theme.readable(theme.hue(Hue::Yellow)));
    // The optional roles, and the ones the file leaves out.
    assert_eq!(theme.hue(Hue::Red), rgb(0x010203).into());
    assert_eq!(theme.canvas_color(2), Some(rgb(0x040506).into()));
    assert_eq!(theme.graph_edge, rgb(0x070809).into());
    assert_eq!(theme.graph_node_tag, Theme::dark().graph_node_tag);
    // A new accent keeps what the file chose, and follows for the rest.
    let other = theme.with_accent(Hue::Blue);
    assert_eq!(other.markdown.list_bullet, theme.markdown.list_bullet);
    assert_eq!(other.syntax.keyword, theme.syntax.keyword);
    assert_ne!(other.markdown.link, theme.markdown.link);
    assert_ne!(other.markdown.quote_border, theme.markdown.quote_border);
}

#[test]
fn derived_text_reads_on_the_page() {
    for theme in [Theme::dark(), Theme::light(), parse(CUSTOM).expect("theme without roles")] {
        let page = theme.background;
        let markdown = [
            ("mdHeading", theme.markdown.heading),
            ("mdLink", theme.markdown.link),
            ("mdLinkUrl", theme.markdown.link_url),
            ("mdCode", theme.markdown.code),
            ("mdCodeBlock", theme.markdown.code_block),
            ("mdQuote", theme.markdown.quote),
        ];
        let syntax = [
            ("syntaxComment", theme.syntax.comment),
            ("syntaxKeyword", theme.syntax.keyword),
            ("syntaxFunction", theme.syntax.function),
            ("syntaxVariable", theme.syntax.variable),
            ("syntaxString", theme.syntax.string),
            ("syntaxNumber", theme.syntax.number),
            ("syntaxType", theme.syntax.type_name),
            ("syntaxOperator", theme.syntax.operator),
            ("syntaxPunctuation", theme.syntax.punctuation),
        ];
        for (role, colour) in markdown.into_iter().chain(syntax) {
            assert!(contrast(colour, page) >= 4.5, "{role} reads only {:.2}", contrast(colour, page));
        }
    }
}

#[test]
fn a_broken_file_keeps_the_last_good_theme_and_says_where_it_broke() {
    let folder = temporary_folder("faults");
    fs::write(folder.join("mine.json"), CUSTOM).expect("temporary theme file");
    let mut catalog = ThemeCatalog::load(&folder);
    assert_eq!(catalog.get("mine").expect("custom theme").background, rgb(0x18242c).into());
    assert!(catalog.faults().is_empty());
    assert_eq!(catalog.folder(), Some(folder.as_path()));
    fs::write(folder.join("mine.json"), CUSTOM.replace("\"#D80000\"", "\"#0x1100\"")).expect("broken file");
    catalog.refresh();
    assert_eq!(catalog.get("mine").expect("last good theme").background, rgb(0x18242c).into());
    let fault = catalog.faults().first().expect("a fault");
    assert_eq!(fault.file, "mine.json");
    assert_eq!(fault.line, 5, "{fault}");
    assert!(fault.fault.contains("invalid hex color"), "{fault}");
    assert!(fault.to_string().starts_with("mine.json:5: "), "{fault}");
    // A fixed file is read again, and its fault goes away.
    fs::write(folder.join("mine.json"), CUSTOM.replace("#18242C", "#101820")).expect("fixed file");
    catalog.refresh();
    assert!(catalog.faults().is_empty());
    assert_eq!(catalog.get("mine").expect("custom theme").background, rgb(0x101820).into());
    // A file gone from the folder takes its theme with it.
    fs::remove_file(folder.join("mine.json")).expect("remove the theme file");
    catalog.refresh();
    assert!(catalog.get("mine").is_none());
    fs::remove_dir_all(&folder).expect("remove temporary themes");
}

fn temporary_folder(name: &str) -> std::path::PathBuf {
    let age = SystemTime::now().duration_since(UNIX_EPOCH).expect("current time");
    let folder = std::env::temp_dir().join(format!("olivin-themes-{name}-{}-{}", std::process::id(), age.as_nanos()));
    fs::create_dir_all(&folder).expect("temporary theme folder");
    folder
}
