use super::*;
use gpui::Rgba;
use olivin_ui::ThemeCatalog;

fn folder() -> tempfile::TempDir {
    tempfile::tempdir().expect("temporary folder")
}

/// The eight bits a channel a theme file keeps, alpha included, so that a
/// colour that is not opaque cannot pass for one that is.
fn channels(color: Hsla) -> [u32; 4] {
    let color = Rgba::from(color);
    let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
    [channel(color.r), channel(color.g), channel(color.b), channel(color.a)]
}

#[test]
fn a_copy_of_a_theme_looks_like_it() {
    for original in [Theme::dark(), Theme::light()] {
        let temp = folder();
        let path = write_theme("copy", &original, temp.path()).expect("a theme file");
        assert_eq!(path.file_name().and_then(|name| name.to_str()), Some("copy.json"));
        let catalog = ThemeCatalog::load(temp.path());
        assert_eq!(catalog.faults(), &[] as &[olivin_ui::ThemeFault]);
        let copy = catalog.get("copy").expect("the new theme is read");
        // A theme file writes eight bits a channel, alpha included, so the two
        // agree to that.
        for (role, color) in original.file_colors() {
            assert_eq!(copy.role(role).map(channels), Some(channels(color)), "{role}");
        }
        assert_eq!(channels(copy.background), channels(original.background));
        assert_eq!(channels(copy.text), channels(original.text));
        assert_eq!(channels(copy.accent), channels(original.accent));
        assert_eq!(channels(copy.syntax.string), channels(original.syntax.string));
        assert_eq!(channels(copy.markdown.code_block_border), channels(original.markdown.code_block_border));
    }
}

/// Writes a theme and reads it back, then compares every colour of the two: a
/// file has to keep the whole look of a theme, not the roles someone
/// remembered to write out.
#[test]
fn a_file_keeps_the_whole_look_of_a_theme() {
    macro_rules! same {
        ($original:expr, $copy:expr, $($field:ident),+ $(,)?) => {
            $( assert_eq!(channels($copy.$field), channels($original.$field), stringify!($field)); )+
        };
    }
    for original in [Theme::dark(), Theme::light()] {
        let temp = folder();
        write_theme("whole", &original, temp.path()).expect("a theme file");
        let catalog = ThemeCatalog::load(temp.path());
        let copy = catalog.get("whole").expect("the theme is read");
        assert_eq!(copy.appearance, original.appearance);
        assert_eq!(channels(copy.background), channels(original.background), "background");
        same!(
            original,
            copy,
            surface,
            surface_hover,
            tab_strip,
            control,
            control_hover,
            badge,
            border,
            text,
            text_muted,
            text_faint,
            accent,
            accent_hover,
            accent_text,
            on_accent,
            selection,
            highlight,
            error,
            warning,
            success,
            scrim,
            shadow,
            graph_node,
            graph_node_unresolved,
            graph_node_tag,
            graph_node_attachment,
            graph_node_focused,
            graph_edge,
            graph_edge_highlight,
            graph_text,
            canvas_dot,
            canvas_card_border,
        );
        assert_eq!(copy.palette.map(channels), original.palette.map(channels), "the eight hues");
        assert_eq!(copy.canvas_colors.map(channels), original.canvas_colors.map(channels), "the six cards");
        same!(
            original.markdown,
            copy.markdown,
            heading,
            link,
            link_url,
            code,
            code_block,
            code_block_border,
            quote,
            quote_border,
            hr,
            list_bullet
        );
        same!(
            original.syntax,
            copy.syntax,
            comment,
            keyword,
            function,
            variable,
            string,
            number,
            type_name,
            operator,
            punctuation
        );
    }
}

/// A theme file saved while the app runs: `#7f7f7f` is the accent of `live`.
fn live_theme(accent: &str) -> String {
    serde_json::json!({
        "name": "live",
        "vars": {},
        "colors": {
            "text": "#e0e0e0",
            "muted": "#a0a0a0",
            "dim": "#707070",
            "accent": accent,
            "error": "#d04040",
            "warning": "#d0a040",
            "success": "#40a060",
        },
        "export": { "pageBg": "#101010", "cardBg": "#181818", "infoBg": "#202020" },
    })
    .to_string()
}

#[gpui::test]
fn a_theme_file_saved_while_the_app_runs_shows_in_its_window(cx: &mut gpui::TestAppContext) {
    use crate::ui_tests::{Fixture, opening, start};
    let fixture = Fixture::new(&[("one.md", "one")]);
    let (_root, cx) = start(cx, &fixture, opening(&fixture));
    let folder = fixture.dir.path().join("themes");
    fs::create_dir_all(&folder).expect("the themes folder");
    let file = folder.join("live.json");
    fs::write(&file, live_theme("#101010")).expect("a theme file");
    cx.update(|_, cx| {
        cx.set_global(ThemeCatalog::load(&folder));
        olivin_ui::set_theme_mode(ThemeMode::Named("live".to_owned()), cx);
    });
    assert_eq!(cx.read(|app| channels(olivin_ui::theme(app).accent)), [0x10, 0x10, 0x10, 255], "the theme is on");
    // A save of the file while the app runs, and nothing else.
    fs::write(&file, live_theme("#305070")).expect("the same theme, another accent");
    let mut accent = [0u32; 4];
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(20));
        cx.executor().advance_clock(std::time::Duration::from_millis(60));
        cx.run_until_parked();
        accent = cx.read(|app| channels(olivin_ui::theme(app).accent));
        if accent == [0x30, 0x50, 0x70, 255] {
            break;
        }
    }
    assert_eq!(accent, [0x30, 0x50, 0x70, 255], "the saved accent shows without anyone asking for a reload");
}

#[test]
fn an_invalid_theme_can_be_fixed_and_reloaded() {
    let temp = folder();
    let file = temp.path().join("live.json");
    fs::write(&file, "{ invalid").expect("invalid theme");
    let mut catalog = ThemeCatalog::load(temp.path());
    assert!(!catalog.faults().is_empty());
    fs::write(&file, live_theme("#305070")).expect("fixed theme");
    catalog.refresh();
    assert!(catalog.faults().is_empty());
    assert_eq!(catalog.get("live").map(|theme| channels(theme.accent)), Some([0x30, 0x50, 0x70, 255]));
}

#[test]
fn a_clear_colour_stays_clear_in_the_file() {
    let temp = folder();
    let original = Theme::dark();
    assert_eq!(channels(original.markdown.code_block_border)[3], 0, "the border of a code block is clear");
    let path = write_theme("clear", &original, temp.path()).expect("a theme file");
    let json = fs::read_to_string(&path).expect("the file on disk");
    assert!(json.contains("\"mdCodeBlockBorder\": \"#00000000\""), "{json}");
    let copy = ThemeCatalog::load(temp.path()).get("clear").map(|theme| theme.markdown.code_block_border);
    assert_eq!(copy.map(channels).map(|channels| channels[3]), Some(0));
}

#[test]
fn a_name_that_cannot_be_a_file_name_gets_one() {
    assert_eq!(file_stem("a/b:c?").ok(), Some("a-b-c-".to_owned()));
    assert_eq!(file_stem(" Mine ").ok(), Some("Mine".to_owned()));
    assert!(file_stem("   ").is_err());
    assert!(file_stem("///").is_err());
}

#[test]
fn a_second_copy_takes_the_next_name() {
    let temp = folder();
    assert_eq!(copy_name("dark", temp.path()), "dark copy");
    write_theme("dark copy", &Theme::dark(), temp.path()).expect("a theme file");
    assert_eq!(copy_name("dark", temp.path()), "dark copy 2");
    assert_eq!(copy_name(" nord-light ", temp.path()), "nord-light copy");
}

#[test]
fn a_name_with_a_colon_still_finds_its_own_file() {
    let temp = folder();
    // The file is `Solarized- Dark copy.json`, so the next copy has to look for
    // that name and not for `Solarized: Dark copy.json`.
    let base = "Solarized: Dark";
    let first = copy_name(base, temp.path());
    assert_eq!(first, "Solarized: Dark copy");
    write_theme(&first, &Theme::dark(), temp.path()).expect("a theme file");
    assert_eq!(copy_name(base, temp.path()), "Solarized: Dark copy 2");
    let second = copy_name(base, temp.path());
    write_theme(&second, &Theme::light(), temp.path()).expect("a second theme file");
    let catalog = ThemeCatalog::load(temp.path());
    assert_eq!(catalog.faults(), &[] as &[olivin_ui::ThemeFault]);
    assert_eq!(catalog.names().filter(|name| name.ends_with("copy 2")).count(), 1);
}

#[test]
fn no_theme_file_is_ever_overwritten() {
    let temp = folder();
    let first = Theme::dark();
    let path = write_theme("mine", &first, temp.path()).expect("a theme file");
    let written = fs::read_to_string(&path).expect("the file on disk");
    let again = write_theme("mine", &Theme::light(), temp.path());
    assert!(again.is_err(), "a name that is taken is refused");
    assert_eq!(fs::read_to_string(&path).expect("the file on disk"), written, "the theme the user had is kept");
}

#[test]
fn the_file_says_the_name_and_the_three_backgrounds() {
    let theme = Theme::dark();
    let json: serde_json::Value =
        serde_json::from_str(&theme_file("mine", &theme).expect("the file")).expect("valid JSON");
    assert_eq!(json["name"], "mine");
    assert!(json["vars"].as_object().is_some_and(serde_json::Map::is_empty));
    assert_eq!(json["colors"]["accent"], hex(theme.accent));
    assert_eq!(json["colors"]["mdHeading"], hex(theme.markdown.heading));
    assert_eq!(json["colors"]["syntaxString"], hex(theme.syntax.string));
    assert_eq!(json["export"]["pageBg"], hex(theme.background));
}
