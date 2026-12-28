//! The folder the custom themes live in: showing it, and writing a new theme
//! file out of the theme on screen.
//!
//! A theme file is read by `olivin_ui::ThemeCatalog`; this is only the desk
//! around it: where it is, and a copy of what is on screen to start from.

use std::fs::{self, OpenOptions};
use std::io::Write as _;
use std::path::{Path, PathBuf};

use gpui::{App, BorrowAppContext as _, Hsla, Rgba};
use olivin_ui::{Theme, ThemeCatalog, ThemeMode, theme_catalog};

/// The folder the custom themes come from, if the app set one.
pub(crate) fn themes_folder(cx: &App) -> Option<PathBuf> {
    theme_catalog(cx).folder().map(Path::to_path_buf)
}

/// Shows the `themes` folder in the file manager of the desktop. A test window
/// has none, and gpui does nothing there.
pub(crate) fn open_themes_folder(cx: &App) {
    if let Some(folder) = themes_folder(cx) {
        cx.reveal_path(&folder);
    }
}

/// Writes the theme on screen out as a new theme file, named after `base`, and
/// makes it the theme: a new one to change. When the file cannot be written,
/// the fault goes where Settings shows the faults of the theme files.
pub(crate) fn new_theme_from(base: &str, theme: &Theme, cx: &mut App) -> Result<String, String> {
    let Some(folder) = themes_folder(cx) else {
        let error = "there is no themes folder yet".to_owned();
        report_fault(cx, &error);
        return Err(error);
    };
    let name = copy_name(base, &folder);
    if let Err(error) = write_theme(&name, theme, &folder) {
        report_fault(cx, &error);
        return Err(error);
    }
    olivin_ui::reload_themes(cx);
    olivin_ui::set_theme_mode(ThemeMode::Named(name.clone()), cx);
    Ok(name)
}

/// Shows a fault of the folder itself in Settings, beside the files that could
/// not be read, so that a theme that could not be made is not a silence.
pub(crate) fn report_fault(cx: &mut App, fault: &str) {
    let folder =
        themes_folder(cx).map(|folder| folder.display().to_string()).unwrap_or_else(|| "themes folder".to_owned());
    cx.update_global::<ThemeCatalog, _>(|catalog, _| catalog.note_fault(folder, fault.to_owned()));
    cx.refresh_windows();
}

/// The name a copy of `base` takes in `folder`: `dark copy`, then
/// `dark copy 2`, and so on, so a theme is never overwritten.
pub(crate) fn copy_name(base: &str, folder: &Path) -> String {
    let base = format!("{} copy", base.trim());
    let mut name = base.clone();
    let mut count = 2;
    while is_taken(&name, folder) {
        name = format!("{base} {count}");
        count += 1;
    }
    name
}

/// Whether `name` already has a theme file in `folder`, under the file name
/// `write_theme` would give it: a name that is not a file name yet takes the
/// same dashes `write_theme` writes.
fn is_taken(name: &str, folder: &Path) -> bool {
    file_stem(name).is_ok_and(|stem| folder.join(format!("{stem}.json")).exists())
}

/// Writes a theme file named `name` into `folder`, with the colours of
/// `theme`, and says which file it is. It never replaces a file: a name that
/// is already there is an error, so no theme of the user is lost.
pub(crate) fn write_theme(name: &str, theme: &Theme, folder: &Path) -> Result<PathBuf, String> {
    let json = theme_file(name, theme)?;
    fs::create_dir_all(folder).map_err(|error| format!("cannot make {}: {error}", folder.display()))?;
    let path = folder.join(format!("{}.json", file_stem(name)?));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    file.write_all(json.as_bytes()).map_err(|error| format!("cannot write {}: {error}", path.display()))?;
    Ok(path)
}

/// The JSON of a theme file that looks exactly like `theme`: every role of a
/// file, and the three background colours the theme is blended from.
pub(crate) fn theme_file(name: &str, theme: &Theme) -> Result<String, String> {
    let mut colors = serde_json::Map::new();
    for (role, color) in theme.file_colors() {
        colors.insert(role.to_owned(), serde_json::Value::from(hex(color)));
    }
    let file = serde_json::json!({
        "name": name,
        "vars": serde_json::Map::new(),
        "colors": colors,
        "export": {
            "pageBg": hex(theme.background),
            "cardBg": hex(theme.surface),
            "infoBg": hex(theme.surface_hover),
        },
    });
    serde_json::to_string_pretty(&file).map_err(|error| format!("cannot write the theme as JSON: {error}"))
}

/// A name that can be a file name, on every system: the separators and the
/// characters Windows refuses become dashes.
fn file_stem(name: &str) -> Result<String, String> {
    let stem: String = name
        .trim()
        .chars()
        .map(|character| match character {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '-',
            control if control.is_control() => '-',
            character => character,
        })
        .collect();
    let stem = stem.trim().to_owned();
    if stem.is_empty() || stem.chars().all(|character| character == '-') {
        return Err("the theme needs a name".to_owned());
    }
    Ok(stem)
}

/// `#rrggbb`, as the theme files write a colour, rounded so that writing and
/// reading a theme gives back the colour it had. A colour that is not opaque
/// is `#rrggbbaa`; dropping the alpha would turn the clear border of a code
/// block into a black one.
fn hex(color: Hsla) -> String {
    let color = Rgba::from(color);
    let channel = |value: f32| (value.clamp(0., 1.) * 255.).round() as u32;
    let (r, g, b, a) = (channel(color.r), channel(color.g), channel(color.b), channel(color.a));
    if a == 255 { format!("#{r:02x}{g:02x}{b:02x}") } else { format!("#{r:02x}{g:02x}{b:02x}{a:02x}") }
}

#[cfg(test)]
#[path = "theme_files_tests.rs"]
mod tests;
