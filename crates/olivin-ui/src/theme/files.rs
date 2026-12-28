use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;

use gpui::{Global, Hsla, Rgba, rgb};
use serde::Deserialize;

use super::roles;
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

/// A theme file that could not be read. Settings names it, so a broken file is
/// not a silence, while the theme the app had keeps working.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThemeFault {
    /// The file name, as Settings shows it.
    pub file: String,
    /// The line of the file, counted from 1.
    pub line: usize,
    /// What is wrong, in words.
    pub fault: String,
}

impl std::fmt::Display for ThemeFault {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        if self.line == 0 {
            // Not a line of a file: a fault of the folder itself.
            return write!(formatter, "{}: {}", self.file, self.fault);
        }
        write!(formatter, "{}:{}: {}", self.file, self.line, self.fault)
    }
}

/// The built-in themes and the custom ones read from the `themes` folder.
#[derive(Clone, Default)]
pub struct ThemeCatalog {
    folder: Option<PathBuf>,
    custom: BTreeMap<String, Theme>,
    faults: Vec<ThemeFault>,
}

impl Global for ThemeCatalog {}

impl ThemeCatalog {
    /// Reads the app's custom theme folder. An absent folder is normal.
    pub fn load(folder: &Path) -> Self {
        let mut catalog = Self { folder: Some(folder.to_path_buf()), ..Self::default() };
        catalog.refresh();
        catalog
    }

    /// Reads the folder again, as after a change of a file in it. A theme that
    /// no longer parses keeps the colours it last had; the fault is kept for
    /// Settings.
    pub fn refresh(&mut self) {
        self.faults.clear();
        let Some(folder) = self.folder.clone() else { return };
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(error) => {
                if error.kind() != ErrorKind::NotFound {
                    eprintln!("Themes in {}: {error}", folder.display());
                }
                // The folder is gone: so are the themes that came from it.
                self.custom.clear();
                return;
            }
        };
        let mut read = BTreeMap::new();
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
                self.faults.push(ThemeFault {
                    file: path.display().to_string(),
                    line: 1,
                    fault: "the file name is not valid UTF-8".to_owned(),
                });
                continue;
            };
            if name == "system" {
                self.faults.push(ThemeFault {
                    file: file_name(&path),
                    line: 1,
                    fault: "the name 'system' is reserved".to_owned(),
                });
                continue;
            }
            if BUILTINS.iter().any(|&(builtin, _)| builtin == name) {
                continue;
            }
            let theme = fs::read_to_string(&path)
                .map_err(|error| ThemeFault { file: file_name(&path), line: 1, fault: error.to_string() })
                .and_then(|json| parse(&json).map_err(|fault| ThemeFault { file: file_name(&path), ..fault }));
            match theme {
                Ok(theme) => {
                    read.insert(name.to_owned(), theme);
                }
                Err(fault) => {
                    // Keep the last good colours of this file.
                    if let Some(theme) = self.custom.get(name) {
                        read.insert(name.to_owned(), theme.clone());
                    }
                    self.faults.push(fault);
                }
            }
        }
        self.custom = read;
    }

    /// The folder the custom themes come from, if the app set one.
    pub fn folder(&self) -> Option<&Path> {
        self.folder.as_deref()
    }

    /// The files that could not be read, in the order they were found.
    pub fn faults(&self) -> &[ThemeFault] {
        &self.faults
    }

    /// Keeps a fault that is not in a file, such as a theme that could not be
    /// written, so Settings shows it beside the files it could not read.
    pub fn note_fault(&mut self, file: String, fault: String) {
        self.faults.push(ThemeFault { file, line: 0, fault });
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

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(|| path.display().to_string(), |name| name.to_string_lossy().into_owned())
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

/// The theme of a file. So much of it is wrong on its own that the error says
/// where the file went wrong: Settings shows that line.
fn parse(json: &str) -> Result<Theme, ThemeFault> {
    let file: ThemeFile = serde_json::from_str(json).map_err(|error| ThemeFault {
        file: String::new(),
        line: error.line(),
        fault: error.to_string(),
    })?;
    let fault =
        |key: &str, message: String| ThemeFault { file: String::new(), line: line_of(json, key), fault: message };
    let optional = |value: &str, key: &str| -> Result<Option<Hsla>, ThemeFault> {
        resolve(value, &file.vars).map_err(|error| fault(key, error))
    };
    let required = |value: &str, key: &str| -> Result<Hsla, ThemeFault> {
        optional(value, key)?.ok_or_else(|| fault(key, format!("empty color for '{key}'")))
    };
    // Validate even the roles we do not use. Some text roles allow a default.
    for (name, value) in &file.vars {
        required(value, name)?;
    }
    for (name, value) in &file.colors {
        optional(value, name)?;
    }
    required(&file.export.card_bg, "export.cardBg")?;
    required(&file.export.info_bg, "export.infoBg")?;
    let page = required(&file.export.page_bg, "export.pageBg")?;
    let mut theme = if page.l > 0.5 { Theme::light() } else { Theme::dark() };
    let role_value = |role: &str| -> Result<&str, ThemeFault> {
        file.colors.get(role).map(String::as_str).ok_or_else(|| fault("colors", format!("missing color role '{role}'")))
    };
    let text = optional(role_value("text")?, "text")?.unwrap_or(theme.text);
    let color = |role: &str| -> Result<Hsla, ThemeFault> { Ok(optional(role_value(role)?, role)?.unwrap_or(text)) };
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
    // The roles the file sets win over the colours the theme derives; the ones
    // it leaves out, or leaves empty, are derived as before.
    for (name, value) in &file.colors {
        let Some(role) = roles::find(name) else { continue };
        if let Some(color) = optional(value, name)? {
            role.set(&mut theme, color);
        }
    }
    Ok(theme.derived())
}

/// The line of `key` in the file, counted from 1; the first line if it is not
/// there at all.
fn line_of(json: &str, key: &str) -> usize {
    let needle = format!("\"{key}\"");
    json.lines().position(|line| line.contains(&needle)).map_or(1, |line| line + 1)
}

fn resolve<'a>(mut value: &'a str, vars: &'a BTreeMap<String, String>) -> Result<Option<Hsla>, String> {
    // More references than variables must revisit a variable: no recursion needed.
    for _ in 0..=vars.len() {
        if value.is_empty() {
            return Ok(None);
        }
        if let Some(hex) = value.strip_prefix('#') {
            let digits = hex.len();
            if (digits == 6 || digits == 8)
                && hex.bytes().all(|byte| byte.is_ascii_hexdigit())
                && let Ok(value) = u32::from_str_radix(hex, 16)
            {
                let mut color: Rgba = rgb(value >> if digits == 8 { 8 } else { 0 }).into();
                if digits == 8 {
                    // `#rrggbbaa`: a theme file writes the alpha of a colour it
                    // must keep, such as the clear border of a code block.
                    color.a = (value & 0xff) as f32 / 255.;
                }
                return Ok(Some(color.into()));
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
