//! The user's settings, one small JSON file beside the vault list.

use std::io;
use std::path::{Path, PathBuf};

use olivin_ui::ThemeMode;

/// The settings file: `<config dir>/olivin/settings.json`.
pub(crate) fn path() -> PathBuf {
    dirs::config_dir().map_or_else(|| PathBuf::from("settings.json"), |dir| dir.join("olivin").join("settings.json"))
}

/// The theme mode in `file`, or the system's when the file is missing, broken
/// or holds a name no version of the app knows.
pub(crate) fn load_from(file: &Path) -> ThemeMode {
    let text = std::fs::read_to_string(file).unwrap_or_default();
    serde_json::from_str::<serde_json::Value>(&text)
        .ok()
        .as_ref()
        .and_then(|json| json.get("theme"))
        .and_then(|theme| theme.as_str())
        .and_then(ThemeMode::from_name)
        .unwrap_or_default()
}

/// Writes `mode` to `file`, creating the folder around it when it is not there.
pub(crate) fn save_to(file: &Path, mode: ThemeMode) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder)?;
    }
    std::fs::write(file, format!("{{\n  \"theme\": \"{}\"\n}}\n", mode.as_str()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_saved_mode_reads_back() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let file = dir.path().join("olivin").join("settings.json");
        save_to(&file, ThemeMode::Light).expect("the settings are written");
        assert_eq!(load_from(&file), ThemeMode::Light);
        save_to(&file, ThemeMode::System).expect("the settings are written");
        assert_eq!(load_from(&file), ThemeMode::System);
    }

    #[test]
    fn a_missing_folder_is_created_on_save() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let file = dir.path().join("one").join("two").join("settings.json");
        assert!(!dir.path().join("one").exists());
        save_to(&file, ThemeMode::Dark).expect("the settings are written");
        assert_eq!(load_from(&file), ThemeMode::Dark);
    }

    #[test]
    fn a_broken_or_missing_file_is_the_system_mode() {
        let dir = tempfile::tempdir().expect("a temporary directory");
        let missing = dir.path().join("settings.json");
        assert_eq!(load_from(&missing), ThemeMode::System);
        std::fs::write(&missing, "{ not json").expect("the file is written");
        assert_eq!(load_from(&missing), ThemeMode::System);
        std::fs::write(&missing, "{\"theme\": \"sepia\"}").expect("the file is written");
        assert_eq!(load_from(&missing), ThemeMode::System);
    }
}
