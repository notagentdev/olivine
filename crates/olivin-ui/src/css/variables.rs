//! The CSS variables of Obsidian and the values a snippet writes with them:
//! `var()`, `calc()` and `color-mix()`, on top of the colours of the theme on
//! screen. `docs/contracts.md`, "Themes: … CSS snippets".
//!
//! A snippet says `--background-primary` the way Obsidian's documentation
//! names it, and gets the colour Olivine draws with: the variables of Obsidian
//! are filled from the theme before the file may change them in `:root`,
//! `body`, `.theme-dark` or `.theme-light`.

use std::collections::BTreeMap;

use gpui::{Hsla, Rgba};

use super::colour;
use super::length::{self, Length};
use super::parse::Sheet;
use crate::theme::{Appearance, Theme};

/// The variables a snippet may read and write.
pub type Variables = BTreeMap<String, String>;

/// The value of a colour as a snippet writes it: `#rrggbb`, or `#rrggbbaa`
/// where it is not opaque.
pub fn text(colour: Hsla) -> String {
    let rgba = Rgba::from(colour);
    let byte = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
    match byte(rgba.a) {
        255 => format!("#{:02x}{:02x}{:02x}", byte(rgba.r), byte(rgba.g), byte(rgba.b)),
        alpha => format!("#{:02x}{:02x}{:02x}{:02x}", byte(rgba.r), byte(rgba.g), byte(rgba.b), alpha),
    }
}

/// The variables of Obsidian's developer documentation, from the theme on
/// screen: a snippet that names none of them still reads the app's colours.
pub fn obsidian(theme: &Theme) -> Variables {
    let mut variables = Variables::new();
    let colours: [(&str, Hsla); 34] = [
        ("--background-primary", theme.background),
        ("--background-primary-alt", theme.surface),
        ("--background-secondary", theme.tab_strip),
        ("--background-secondary-alt", theme.surface_hover),
        ("--background-modifier-border", theme.border),
        ("--background-modifier-hover", theme.control_hover),
        ("--background-modifier-form-field", theme.control),
        ("--background-modifier-success", theme.success),
        ("--background-modifier-error", theme.error),
        ("--text-normal", theme.text),
        ("--text-muted", theme.text_muted),
        ("--text-faint", theme.text_faint),
        ("--text-accent", theme.accent),
        ("--text-accent-hover", theme.accent_hover),
        ("--text-on-accent", theme.accent_text),
        ("--text-error", theme.error),
        ("--text-warning", theme.warning),
        ("--text-success", theme.success),
        ("--text-selection", theme.selection),
        ("--text-highlight-bg", theme.highlight),
        ("--text-title-h1", theme.markdown.heading),
        ("--text-title-h2", theme.markdown.heading),
        ("--text-title-h3", theme.markdown.heading),
        ("--text-title-h4", theme.markdown.heading),
        ("--text-title-h5", theme.markdown.heading),
        ("--text-title-h6", theme.markdown.heading),
        ("--tag-color", theme.markdown.link),
        ("--tag-background", theme.surface),
        ("--link-color", theme.markdown.link),
        ("--link-color-hover", theme.accent_hover),
        ("--link-external-color", theme.markdown.link_url),
        ("--code-background", theme.markdown.code_block),
        ("--code-normal", theme.markdown.code),
        ("--hr-color", theme.markdown.hr),
    ];
    for (name, colour) in colours {
        variables.insert(name.to_owned(), text(colour));
    }
    variables.insert("--quote-color".to_owned(), text(theme.markdown.quote));
    variables.insert("--list-marker-color".to_owned(), text(theme.markdown.list_bullet));
    // The sizes and the spacing Obsidian's own stylesheet gives a note.
    let defaults = [
        ("--font-text-size", "16px"),
        ("--h1-size", "1.8em"),
        ("--h2-size", "1.5em"),
        ("--h3-size", "1.25em"),
        ("--h4-size", "1.1em"),
        ("--h5-size", "1em"),
        ("--h6-size", "0.9em"),
        ("--p-spacing", "1em"),
        ("--heading-spacing", "1.4em"),
        ("--line-height-normal", "1.5"),
        ("--border-width", "1px"),
        ("--radius-s", "4px"),
        ("--radius-m", "8px"),
        ("--radius-l", "12px"),
    ];
    for (name, value) in defaults {
        variables.insert(name.to_owned(), value.to_owned());
    }
    variables
}

/// The variables of a snippet: those of Obsidian, then the `--…` declarations
/// of its scene selectors, `:root`, `body`, `.theme-dark` and `.theme-light`.
pub fn collect(sheet: &Sheet, theme: &Theme) -> Variables {
    let dark = theme.appearance == Appearance::Dark;
    let mut variables = obsidian(theme);
    for rule in sheet.rules(false) {
        if !rule.selectors.iter().any(|selector| scene(selector, dark)) {
            continue;
        }
        for (name, value) in rule.declarations.iter() {
            if name.starts_with("--") {
                variables.insert(name.to_owned(), value.to_owned());
            }
        }
    }
    variables
}

/// Whether a selector names the whole document, which is where a snippet sets
/// its variables. `.theme-dark` counts only on a dark theme, and the other way
/// around.
pub fn scene(selector: &str, dark: bool) -> bool {
    let lower = selector.trim().to_ascii_lowercase();
    // The document is one element: `body.x`, never `body p`.
    if lower.split_whitespace().count() != 1 {
        return false;
    }
    let (tag, classes) = match lower.split_once('.') {
        Some((tag, rest)) => (tag, rest.split('.').collect::<Vec<_>>()),
        None => (lower.as_str(), Vec::new()),
    };
    if !matches!(tag, "" | "*" | "html" | "body" | ":root") {
        return false;
    }
    let mut wants_dark = false;
    let mut wants_light = false;
    for class in classes {
        match class {
            "theme-dark" => wants_dark = true,
            "theme-light" => wants_light = true,
            "markdown-preview-view" | "markdown-source-view" | "markdown-rendered" | "markdown-embed" => {}
            _ => return false,
        }
    }
    wanted(wants_dark, wants_light, dark)
}

fn wanted(dark_class: bool, light_class: bool, dark: bool) -> bool {
    if dark_class && !dark {
        return false;
    }
    if light_class && dark {
        return false;
    }
    true
}

/// The value with every `var()` replaced, `var(--name, fallback)` included.
pub fn expand(value: &str, variables: &Variables) -> String {
    let mut value = value.trim().to_owned();
    // A variable that names a variable: eight rounds is far more than a
    // stylesheet of a note needs, and it cannot loop.
    for _ in 0..8 {
        let next = replace_vars(&value, variables);
        if next == value {
            break;
        }
        value = next;
    }
    value
}

fn replace_vars(value: &str, variables: &Variables) -> String {
    let lower = value.to_ascii_lowercase();
    let mut out = String::new();
    let mut at = 0usize;
    while let Some(found) = lower.get(at..).and_then(|rest| rest.find("var(")) {
        let start = at.saturating_add(found);
        let Some(head) = value.get(at..start) else { break };
        out.push_str(head);
        let open = start.saturating_add(4);
        let Some(close) = closing(value, open) else {
            at = value.len();
            break;
        };
        let Some(inner) = value.get(open..close) else { break };
        let (name, fallback) = match inner.split_once(',') {
            Some((name, fallback)) => (name.trim(), Some(fallback.trim())),
            None => (inner.trim(), None),
        };
        match variables.get(name).map(String::as_str).or(fallback) {
            Some(found) => out.push_str(found),
            // Nothing holds it: the words stay as they were written, which
            // also stops a loop from running.
            None => {
                out.push_str("var(");
                out.push_str(name);
                out.push(')');
            }
        }
        at = close.saturating_add(1);
    }
    out.push_str(value.get(at..).unwrap_or_default());
    out
}

/// The index of the `)` that closes the bracket at `from`.
fn closing(value: &str, from: usize) -> Option<usize> {
    let mut depth = 1usize;
    for (at, ch) in value.char_indices().skip(from) {
        match ch {
            '(' => depth = depth.saturating_add(1),
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    return Some(at);
                }
            }
            _ => {}
        }
    }
    None
}

/// The parts of a comma-separated list, inside a function or a string aside.
fn commas(value: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0usize;
    let mut quote: Option<char> = None;
    let mut start = 0usize;
    for (at, ch) in value.char_indices() {
        match quote {
            Some(open) => {
                if ch == open {
                    quote = None;
                }
            }
            None => match ch {
                '"' | '\'' => quote = Some(ch),
                '(' => depth = depth.saturating_add(1),
                ')' => depth = depth.saturating_sub(1),
                ',' if depth == 0 => {
                    if let Some(part) = value.get(start..at) {
                        parts.push(part);
                    }
                    start = at.saturating_add(1);
                }
                _ => {}
            },
        }
    }
    if let Some(part) = value.get(start..) {
        parts.push(part);
    }
    parts
}

/// A colour a snippet writes: a colour, `color-mix()`, or a variable that
/// holds one.
pub fn colour_of(value: &str, variables: &Variables) -> Option<Hsla> {
    let value = expand(value, variables);
    if value.to_ascii_lowercase().starts_with("color-mix(") {
        return colour_mix(&value, variables);
    }
    colour::colour(&value)
}

/// `color-mix(in srgb, a 40%, b)`, as CSS Color 5 defines it.
pub fn colour_mix(value: &str, variables: &Variables) -> Option<Hsla> {
    let body = value.get("color-mix(".len()..)?.strip_suffix(')')?;
    let mut parts = commas(body).into_iter();
    let space = parts.next()?.trim().to_ascii_lowercase();
    // Only sRGB is mixed here: any other space is a counterpart Olivine has
    // not, and the rule is reported as one it cannot draw.
    if space.split_whitespace().collect::<Vec<_>>().join(" ") != "in srgb" {
        return None;
    }
    let (one, one_share) = weight(parts.next()?, variables)?;
    let (other, other_share) = weight(parts.next()?, variables)?;
    if parts.next().is_some() {
        return None;
    }
    let share = match (one_share, other_share) {
        (Some(one), Some(other)) if one + other > 0. => one / (one + other),
        (Some(one), _) => one,
        (None, Some(other)) => 1. - other,
        (None, None) => 0.5,
    };
    Some(colour::mix(one, share, other))
}

/// A colour of `color-mix()` with the share of it, `40%`.
fn weight(value: &str, variables: &Variables) -> Option<(Hsla, Option<f32>)> {
    let mut found = None;
    let mut share = None;
    for part in length::split_outside_parens(value) {
        if let Some(percent) = part.trim().strip_suffix('%') {
            share = percent.trim().parse::<f32>().ok().map(|number| (number / 100.).clamp(0., 1.));
        } else if let Some(colour) = colour_of(part, variables) {
            found = Some(colour);
        } else {
            return None;
        }
    }
    Some((found?, share))
}

/// A length a snippet writes: one, a variable that holds one, or `calc()`.
pub fn length_of(value: &str, variables: &Variables, font: f32, root: f32, whole: f32) -> Option<Length> {
    let value = expand(value, variables);
    if value.get(..5).is_some_and(|head| head.eq_ignore_ascii_case("calc(")) {
        return length::calc(&value, font, root, whole);
    }
    length::length(&value)
}

/// A number a snippet writes: `0.5`, `50%`.
pub fn number_of(value: &str, variables: &Variables) -> Option<f32> {
    let value = expand(value, variables);
    let value = value.trim();
    match value.strip_suffix('%') {
        Some(percent) => percent.trim().parse::<f32>().ok().map(|number| number / 100.),
        None => value.parse::<f32>().ok().filter(|number| number.is_finite()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::css::parse;

    fn dark() -> Theme {
        Theme::dark()
    }

    #[test]
    fn a_snippet_reads_the_colours_of_the_theme_on_screen() {
        let variables = collect(&parse::parse(""), &dark());
        assert_eq!(variables.get("--background-primary"), Some(&text(dark().background)));
        assert_eq!(variables.get("--text-normal"), Some(&text(dark().text)));
        assert_eq!(colour_of("var(--text-normal)", &variables), Some(dark().text));
        assert_eq!(colour_of("var(--text-title-h1)", &variables), Some(dark().markdown.heading));
    }

    #[test]
    fn root_body_and_the_theme_classes_set_the_variables() {
        let sheet = parse::parse(
            ":root { --my-colour: #112233; }\nbody { --my-size: 12px; }\n.theme-light { --my-colour: #ffffff; }\n.theme-dark { --my-other: #101010; }",
        );
        let on_dark = collect(&sheet, &dark());
        assert_eq!(
            on_dark.get("--my-colour").map(String::as_str),
            Some("#112233"),
            "a light rule on a dark theme is not read"
        );
        assert_eq!(on_dark.get("--my-other").map(String::as_str), Some("#101010"));
        assert_eq!(on_dark.get("--my-size").map(String::as_str), Some("12px"));

        let light = Theme::light();
        assert_eq!(light.appearance, Appearance::Light);
        let on_light = collect(&sheet, &light);
        assert_eq!(on_light.get("--my-colour").map(String::as_str), Some("#ffffff"));
        assert_eq!(on_light.get("--my-other"), None);
    }

    #[test]
    fn only_the_document_is_a_scene() {
        assert!(scene(":root", true));
        assert!(scene("body", true));
        assert!(scene("body.theme-dark", true));
        assert!(!scene("body.theme-light", true));
        assert!(!scene(".theme-dark", false));
        assert!(scene("html", false));
        assert!(!scene("body p", true), "a paragraph is not the document");
        assert!(!scene("h1", true));
        assert!(!scene(".markdown-preview-view h1", true));
    }

    #[test]
    fn a_variable_may_name_a_variable_and_a_fallback_is_read() {
        let mut variables = Variables::new();
        variables.insert("--one".into(), "var(--two, #123456)".into());
        variables.insert("--two".into(), "#654321".into());
        assert_eq!(expand("var(--one)", &variables), "#654321");
        assert_eq!(expand("var(--missing, #abcdef)", &variables), "#abcdef");
        assert_eq!(expand("1px solid var(--two)", &variables), "1px solid #654321");
        assert_eq!(expand("var(--loop)", &variables), "var(--loop)", "a loop stops");
    }

    #[test]
    fn a_length_may_be_a_calc() {
        let variables = Variables::new();
        assert_eq!(length_of("2px", &variables, 16., 16., 0.), Some(Length::Px(2.)));
        assert_eq!(length_of("1.5em", &variables, 20., 16., 0.), Some(Length::Em(1.5)));
        assert_eq!(length_of("calc(100% - 2px)", &variables, 16., 16., 700.), Some(Length::Px(698.)));
        assert_eq!(number_of("50%", &variables), Some(0.5));
        assert_eq!(number_of("0.25", &variables), Some(0.25));
    }

    #[test]
    fn two_colours_mix_in_srgb() {
        let variables = Variables::new();
        let mixed = colour_of("color-mix(in srgb, #000000 50%, #ffffff)", &variables).expect("the mix");
        let rgba = Rgba::from(mixed);
        assert!((rgba.r - 0.5).abs() < 0.02 && (rgba.g - 0.5).abs() < 0.02, "{rgba:?}");
        let quarter = colour_of("color-mix(in srgb, white 25%, black)", &variables).expect("the mix");
        assert!(Rgba::from(quarter).r < 0.3);
        assert_eq!(colour_of("color-mix(in oklab, white, black)", &variables), None, "only sRGB is mixed");
    }

    #[test]
    fn a_colour_of_a_css_name_or_a_function_is_read() {
        let variables = Variables::new();
        assert!(colour_of("red", &variables).is_some());
        let half = colour_of("rgb(0 0 0 / 50%)", &variables).expect("the colour");
        assert!((Rgba::from(half).a - 0.5).abs() < 0.01);
        assert_eq!(colour_of("not-a-colour", &variables), None);
    }
}
