use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::Path;
use std::sync::LazyLock;

use gpui::{Global, Hsla, Rgba, rgb};
use serde::Deserialize;

use super::{Theme, ThemeMode};

// Order of the choices in Settings.
const BUILTINS: [(&str, &str); 12] = [
    ("dark", include_str!("../../assets/themes/dark.json")),
    ("light", include_str!("../../assets/themes/light.json")),
    ("one-dark", include_str!("../../assets/themes/one-dark.json")),
    ("one-light", include_str!("../../assets/themes/one-light.json")),
    ("tokyo-night", include_str!("../../assets/themes/tokyo-night.json")),
    ("dracula", include_str!("../../assets/themes/dracula.json")),
    ("alucard", include_str!("../../assets/themes/alucard.json")),
    ("anysphere", include_str!("../../assets/themes/anysphere.json")),
    ("nord-midnight", include_str!("../../assets/themes/nord-midnight.json")),
    ("nord-light", include_str!("../../assets/themes/nord-light.json")),
    ("poimandres-dark", include_str!("../../assets/themes/poimandres-dark.json")),
    ("poimandres-light", include_str!("../../assets/themes/poimandres-light.json")),
];

static BUILTIN_THEMES: LazyLock<Vec<(&str, Theme)>> = LazyLock::new(|| {
    BUILTINS
        .iter()
        .filter_map(|&(name, json)| match parse(json) {
            Ok(theme) => Some((name, theme)),
            Err(error) => {
                eprintln!("Built-in theme {name}: {error}");
                None
            }
        })
        .collect()
});

/// The built-in themes and a snapshot of the custom themes loaded at startup.
#[derive(Default)]
pub struct ThemeCatalog {
    custom: BTreeMap<String, Theme>,
}

impl Global for ThemeCatalog {}

impl ThemeCatalog {
    /// Reads the app's custom theme folder. An absent folder is normal.
    pub fn load(folder: &Path) -> Self {
        let mut catalog = Self::default();
        let entries = match fs::read_dir(folder) {
            Ok(entries) => entries,
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    eprintln!("Themes in {}: {error}", folder.display());
                }
                return catalog;
            }
        };
        for entry in entries {
            let path = match entry {
                Ok(entry) => entry.path(),
                Err(error) => {
                    eprintln!("Themes in {}: {error}", folder.display());
                    continue;
                }
            };
            if path.extension().and_then(|extension| extension.to_str()) != Some("json") {
                continue;
            }
            let Some(name) = path.file_stem().and_then(|name| name.to_str()) else {
                eprintln!("Theme {}: the file name is not valid UTF-8", path.display());
                continue;
            };
            if name == "system" {
                eprintln!("Theme {}: the name 'system' is reserved", path.display());
                continue;
            }
            if BUILTINS.iter().any(|&(builtin, _)| builtin == name) {
                continue;
            }
            match fs::read_to_string(&path).map_err(|error| error.to_string()).and_then(|json| parse(&json)) {
                Ok(theme) => {
                    catalog.custom.insert(name.to_owned(), theme);
                }
                Err(error) => eprintln!("Theme {}: {error}", path.display()),
            }
        }
        catalog
    }

    /// Built-in names first, then custom file stems in alphabetical order.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        BUILTIN_THEMES.iter().map(|(name, _)| *name).chain(self.custom.keys().map(String::as_str))
    }

    pub fn get(&self, name: &str) -> Option<&Theme> {
        BUILTIN_THEMES
            .iter()
            .find(|(builtin, _)| *builtin == name)
            .map(|(_, theme)| theme)
            .or_else(|| self.custom.get(name))
    }

    /// The mode for a setting; an unknown name means the built-in dark theme.
    pub fn mode(&self, name: &str) -> ThemeMode {
        self.find_mode(name).unwrap_or(ThemeMode::Dark)
    }

    pub(super) fn find_mode(&self, name: &str) -> Option<ThemeMode> {
        match name {
            "system" => Some(ThemeMode::System),
            "dark" => Some(ThemeMode::Dark),
            "light" => Some(ThemeMode::Light),
            _ => self.get(name).map(|_| ThemeMode::Named(name.to_owned())),
        }
    }
}

#[derive(Deserialize)]
struct ThemeFile {
    #[serde(rename = "name")]
    _name: String,
    vars: BTreeMap<String, String>,
    colors: BTreeMap<String, String>,
    export: Export,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Export {
    page_bg: String,
    card_bg: String,
    info_bg: String,
}

fn parse(json: &str) -> Result<Theme, String> {
    let file: ThemeFile = serde_json::from_str(json).map_err(|error| error.to_string())?;
    let resolve = |value| resolve(value, &file.vars);
    let required = |value, role: &str| resolve(value)?.ok_or_else(|| format!("empty color for '{role}'"));
    // Validate even roles we do not use. Some ignored text roles allow a default.
    for (name, value) in &file.vars {
        required(value, name)?;
    }
    for value in file.colors.values() {
        resolve(value)?;
    }
    required(&file.export.card_bg, "export.cardBg")?;
    required(&file.export.info_bg, "export.infoBg")?;
    let page = required(&file.export.page_bg, "export.pageBg")?;
    let mut theme = if page.l > 0.5 { Theme::light() } else { Theme::dark() };
    let role_value = |role: &str| file.colors.get(role).ok_or_else(|| format!("missing color role '{role}'"));
    let color = |role| required(role_value(role)?, role);
    let text = resolve(role_value("text")?)?.unwrap_or(theme.text);
    let accent = color("accent")?;
    let surface_hover = blend(page, text, 0.09);
    theme.background = page;
    theme.tab_strip = page;
    theme.surface = blend(page, text, 0.05);
    theme.surface_hover = surface_hover;
    theme.control = surface_hover;
    theme.badge = surface_hover;
    theme.border = blend(page, text, 0.12);
    theme.control_hover = blend(page, text, 0.14);
    theme.text = text;
    theme.text_muted = color("muted")?;
    theme.text_faint = color("dim")?;
    theme.accent = accent;
    theme.accent_text = accent;
    theme.accent_hover = blend(accent, text, 0.15);
    theme.on_accent = page;
    theme.selection = accent.opacity(0.4);
    theme.error = color("error")?;
    theme.warning = color("warning")?;
    theme.success = color("success")?;
    theme.graph_node = theme.text_muted;
    theme.graph_node_unresolved = theme.text_faint;
    theme.graph_node_focused = accent;
    theme.graph_edge_highlight = accent;
    theme.graph_text = text;
    theme.graph_edge = blend(page, text, 0.17);
    theme.canvas_dot = if page.l > 0.5 { blend(page, text, 0.28) } else { theme.border };
    theme.canvas_card_border = blend(page, text, 0.30);
    Ok(theme)
}

fn resolve<'a>(mut value: &'a str, vars: &'a BTreeMap<String, String>) -> Result<Option<Hsla>, String> {
    // More references than variables must revisit a variable: no recursion needed.
    for _ in 0..=vars.len() {
        if value.is_empty() {
            return Ok(None);
        }
        if let Some(hex) = value.strip_prefix('#') {
            if hex.len() == 6
                && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
                && let Ok(value) = u32::from_str_radix(hex, 16)
            {
                return Ok(Some(rgb(value).into()));
            }
            return Err(format!("invalid hex color '{value}'"));
        }
        value = vars.get(value).ok_or_else(|| format!("unknown color variable '{value}'"))?;
    }
    Err(format!("cyclic color variable '{value}'"))
}

fn blend(base: Hsla, over: Hsla, alpha: f32) -> Hsla {
    let (base, over) = (Rgba::from(base), Rgba::from(over));
    let mix = |a, b| a * (1.0 - alpha) + b * alpha;
    Rgba { r: mix(base.r, over.r), g: mix(base.g, over.g), b: mix(base.b, over.b), a: 1.0 }.into()
}

#[cfg(test)]
mod tests;
