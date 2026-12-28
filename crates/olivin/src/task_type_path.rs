//! Where the task notes of a vault are generated (X01): the folder that the `types_folder` setting of
//! `mdbase.yaml` names, below the root of the document, `_types` when the settings name none.
//!
//! No disk, no drawing, no writes: [`type_folder`] takes the text of `mdbase.yaml` as the host read it, or `None` when
//! the vault holds no such file, and answers the folder the generated `task.md` files go in as a [`VaultPath`], which
//! already refuses an absolute path and `..`. The setting is read where mdbase 0.3 keeps it, in
//! `settings.types_folder`; a file that holds it only at the top level is read as the older form, and a file that
//! names two different folders is refused rather than guessed at.
//!
//! The name has to hold on every platform a vault may be shared between: no drive and no leading separator, no
//! colon, no character Windows cannot use, no dot or space at the end, no edge space and no device name, because each
//! of those is another folder on one of the three platforms. The folders the vault keeps for itself are refused too,
//! `mdbase.yaml` and the metadata folder `.tasknotes` that holds the copies an upgrade keeps, so no note is generated
//! into the settings of the plugin. Everything else is a folder of the vault, nested folders included.

use olivin_core::VaultPath;
use olivin_tasks::mdbase;

/// The folder of the generated task notes when `mdbase.yaml` names none, as TaskNotes writes it.
const DEFAULT: &str = "_types";

/// The setting that names the folder, in the `settings` mapping of the file.
const KEY: &str = "types_folder";

/// The folder below the root of the document where the task notes of the vault are generated.
pub(super) fn type_folder(config: Option<&str>) -> Result<VaultPath, String> {
    let Some(text) = config else { return folder(DEFAULT) };
    let Some(config) = mdbase::Config::parse(text) else {
        return Err("mdbase.yaml is not one YAML mapping, so its types folder is not read".to_owned());
    };
    if let Some(settings) = config.get(&["settings"]).filter(|value| !value.is_null() && !value.is_object()) {
        return Err(format!(
            "mdbase.yaml holds settings as {settings}, not as the mapping that holds the types folder"
        ));
    }
    match (config.get(&["settings", KEY]), config.get(&[KEY])) {
        (Some(nested), Some(top)) if nested != top => Err(format!(
            "mdbase.yaml names its types folder twice, {nested} under settings and {top} at the top, and a file that \
             disagrees with itself is not read"
        )),
        (Some(setting), _) | (None, Some(setting)) => folder(setting.as_str().ok_or_else(|| {
            format!("mdbase.yaml names its types folder as {setting}, and a folder is written as text like {DEFAULT:?}")
        })?),
        (None, None) => folder(DEFAULT),
    }
}

/// `name` as the folder it names in the vault, or why it cannot name one.
fn folder(name: &str) -> Result<VaultPath, String> {
    if name.trim().is_empty() {
        return Err("mdbase.yaml names an empty types folder, and the task notes need a folder like _types".to_owned());
    }
    let mut letters = name.chars();
    let drive = matches!((letters.next(), letters.next()), (Some(letter), Some(':')) if letter.is_ascii_alphabetic());
    if name.starts_with(['/', '\\']) || drive {
        return Err(format!(
            "the types folder {name:?} begins outside the vault, and the task notes are generated inside it"
        ));
    }
    let mut path: Option<VaultPath> = None;
    for segment in name.split(['/', '\\']) {
        if segment.is_empty() || segment == "." {
            return Err(format!(
                "the types folder {name:?} has an empty folder name, as a leading, a trailing or a doubled slash has"
            ));
        }
        if segment == ".." {
            return Err(format!("the types folder {name:?} goes out of the vault, and the task notes stay inside it"));
        }
        check_name(segment)?;
        path = Some(
            match path {
                None => VaultPath::new(segment),
                Some(parent) => parent.join(segment),
            }
            .ok_or_else(|| format!("Invalid types folder {name:?}"))?,
        );
    }
    let Some(path) = path else {
        return Err(format!("the types folder {name:?} does not name a folder of this vault"));
    };
    if inside(path.as_str(), mdbase::CONFIG) {
        return Err(format!(
            "the types folder {path} is {} or inside it, the vault file that holds the settings themselves",
            mdbase::CONFIG
        ));
    }
    if inside(path.as_str(), mdbase::METADATA) {
        return Err(format!(
            "the types folder {path} is {} or inside it, where TaskNotes keeps its metadata and the copies of its \
             migrations",
            mdbase::METADATA
        ));
    }
    Ok(path)
}

/// Check one folder name against what every platform a vault may be shared between can hold.
fn check_name(segment: &str) -> Result<(), String> {
    for character in segment.chars() {
        if character == ':' {
            return Err(format!(
                "the folder name {segment:?} holds a colon, which Windows reads as a drive or as a second stream of the \
                 same file"
            ));
        }
        if character.is_control() || matches!(character, '<' | '>' | '"' | '|' | '?' | '*') {
            return Err(format!("the folder name {segment:?} holds {character:?}, which Windows cannot use in a name"));
        }
    }
    if segment.starts_with(' ') {
        return Err(format!(
            "the folder name {segment:?} starts with a space, which is a different name than it shows"
        ));
    }
    if segment.ends_with(' ') {
        return Err(format!("the folder name {segment:?} ends with a space, which Windows drops from the name"));
    }
    if segment.ends_with('.') {
        return Err(format!("the folder name {segment:?} ends with a dot, which Windows drops from the name"));
    }
    if device(segment) {
        return Err(format!(
            "the folder name {segment:?} is a name Windows keeps for a device, so it cannot be a folder"
        ));
    }
    Ok(())
}

/// Whether `segment` is a name Windows reserves for a device, with or without an extension, as `CON` and `nul.md`
/// are.
fn device(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment);
    let stem = stem.to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let rest = match stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")) {
        Some(rest) => rest,
        None => return false,
    };
    matches!(rest, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
}

/// Whether `path` is `name` or below it, compared as a file system that ignores case compares names.
fn inside(path: &str, name: &str) -> bool {
    let path = path.to_ascii_lowercase();
    let name = name.to_ascii_lowercase();
    path == name || path.strip_prefix(name.as_str()).is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(text: &str) -> VaultPath {
        VaultPath::new(text).unwrap()
    }

    fn refused(config: &str) -> String {
        match type_folder(Some(config)) {
            Ok(path) => panic!("{config:?} was read as {path:?} instead of refused"),
            Err(reason) => reason,
        }
    }

    #[test]
    fn the_default_folder_is_used_when_no_file_names_one() {
        assert_eq!(type_folder(None), Ok(path("_types")));
        assert_eq!(type_folder(Some("")), Ok(path("_types")));
        assert_eq!(type_folder(Some("settings:\n")), Ok(path("_types")));
        assert_eq!(type_folder(Some("settings: {}\n")), Ok(path("_types")));
        assert_eq!(type_folder(Some("settings:\n  timezone: Europe/Berlin\n")), Ok(path("_types")));
        assert_eq!(type_folder(Some("version: 0.3\n")), Ok(path("_types")));
    }

    #[test]
    fn the_nested_setting_names_the_folder() {
        assert_eq!(type_folder(Some("settings:\n  types_folder: Types\n")), Ok(path("Types")));
        assert_eq!(type_folder(Some("settings:\n  types_folder: Tasks/types\n")), Ok(path("Tasks/types")));
        assert_eq!(type_folder(Some("settings:\n  types_folder: 'Notes\\Types'\n")), Ok(path("Notes/Types")));
        assert_eq!(type_folder(Some("settings:\n  types_folder: \"a.b/c d\"\n")), Ok(path("a.b/c d")));
        assert_eq!(type_folder(Some("settings:\n  types_folder: _types\n")), Ok(path("_types")));
        assert_eq!(
            type_folder(Some("settings:\n  timezone: UTC\n  types_folder: Ünïcode/tasks\n")),
            Ok(path("Ünïcode/tasks"))
        );
    }

    #[test]
    fn a_top_level_setting_is_read_as_the_older_form() {
        assert_eq!(type_folder(Some("types_folder: Types\n")), Ok(path("Types")));
        assert_eq!(type_folder(Some("version: 0.3\ntypes_folder: _notes\n")), Ok(path("_notes")));
        assert_eq!(type_folder(Some("settings:\n  timezone: UTC\ntypes_folder: Types\n")), Ok(path("Types")));
    }

    #[test]
    fn a_file_that_names_two_different_folders_is_refused() {
        let same = "settings:\n  types_folder: Types\ntypes_folder: Types\n";
        assert_eq!(type_folder(Some(same)), Ok(path("Types")));
        let twice = "settings:\n  types_folder: Types\ntypes_folder: Notes\n";
        let reason = refused(twice);
        assert!(reason.contains("twice"), "{reason}");
        assert!(reason.contains("\"Types\"") && reason.contains("\"Notes\""), "{reason}");
    }

    #[test]
    fn a_setting_that_is_not_text_is_refused() {
        for config in [
            "settings:\n  types_folder: 3\n",
            "settings:\n  types_folder: true\n",
            "settings:\n  types_folder: [Types]\n",
            "settings:\n  types_folder: {folder: Types}\n",
            "settings:\n  types_folder:\n",
            "types_folder: 3\n",
            "types_folder: false\n",
        ] {
            let reason = refused(config);
            assert!(reason.contains("names its types folder as"), "{config:?}: {reason}");
        }
    }

    #[test]
    fn a_settings_mapping_that_is_not_a_mapping_is_refused() {
        for config in ["settings: 3\n", "settings: [a]\n", "settings: just text\n", "settings: true\n"] {
            let reason = refused(config);
            assert!(reason.contains("holds settings as"), "{config:?}: {reason}");
        }
    }

    #[test]
    fn text_that_is_not_one_yaml_mapping_is_refused() {
        for config in ["- Types\n- Notes\n", "just text\n", "a: 1\n---\nb: 2\n", "[unclosed\n", "key: 'x\n"] {
            let reason = refused(config);
            assert!(reason.contains("not one YAML mapping"), "{config:?}: {reason}");
        }
    }

    #[test]
    fn a_folder_that_begins_outside_the_vault_is_refused() {
        for config in [
            "types_folder: /Types\n",
            "types_folder: \\\\server\\share\n",
            "types_folder: 'C:\\Types'\n",
            "types_folder: 'C:Types'\n",
        ] {
            let reason = refused(config);
            assert!(reason.contains("begins outside the vault"), "{config:?}: {reason}");
        }
    }

    #[test]
    fn a_folder_stays_inside_the_vault() {
        for config in [
            "types_folder: ..\n",
            "types_folder: ../Types\n",
            "types_folder: Types/../Other\n",
            "types_folder: .\n",
            "types_folder: ./Types\n",
            "types_folder: Types/.\n",
            "types_folder: Types//Sub\n",
            "types_folder: Types/\n",
        ] {
            let reason = refused(config);
            assert!(
                reason.contains("goes out of the vault") || reason.contains("has an empty folder name"),
                "{config:?}: {reason}"
            );
        }
    }

    #[test]
    fn a_name_windows_reads_as_another_folder_is_refused() {
        for config in [
            "types_folder: 'Ty:pes'\n",
            "types_folder: 'Ty*pes'\n",
            "types_folder: 'Ty<pes'\n",
            "types_folder: 'Ty\"pes'\n",
            "types_folder: 'Ty|pes'\n",
            "types_folder: 'Ty?pes'\n",
            "types_folder: 'Ty>pes'\n",
            "types_folder: \"Ty\\tpes\"\n",
            "types_folder: Types.\n",
            "types_folder: 'Types '\n",
            "types_folder: ' Types'\n",
            "types_folder: 'Types/Sub. '\n",
        ] {
            let reason = refused(config);
            assert!(
                reason.contains("cannot use in a name")
                    || reason.contains("ends with a dot")
                    || reason.contains("ends with a space")
                    || reason.contains("starts with a space")
                    || reason.contains("holds a colon"),
                "{config:?}: {reason}"
            );
        }
    }

    #[test]
    fn a_device_name_is_refused() {
        for config in [
            "types_folder: CON\n",
            "types_folder: nul\n",
            "types_folder: Com1\n",
            "types_folder: LPT9\n",
            "types_folder: aux.md\n",
            "types_folder: 'NUL.txt'\n",
            "types_folder: Types/PRN\n",
        ] {
            let reason = refused(config);
            assert!(reason.contains("a name Windows keeps for a device"), "{config:?}: {reason}");
        }
    }

    #[test]
    fn an_ordinary_folder_name_with_those_letters_is_read() {
        for name in ["console", "com10", "lpt0", "Types-2024", "Types.tasks", "nula", ".types"] {
            let config = format!("settings:\n  types_folder: \"{name}\"\n");
            assert_eq!(type_folder(Some(config.as_str())), Ok(path(name)), "{name:?} is a folder of the vault");
        }
    }

    #[test]
    fn an_empty_setting_is_refused() {
        for config in [
            "types_folder: \"\"\n",
            "types_folder: ''\n",
            "types_folder: ' '\n",
            "types_folder: '  '\n",
            "types_folder: \" \\t \"\n",
        ] {
            let reason = refused(config);
            assert!(reason.contains("empty types folder"), "{config:?}: {reason}");
        }
    }

    #[test]
    fn the_vault_files_and_folders_are_not_a_types_folder() {
        for config in [
            "types_folder: mdbase.yaml\n",
            "types_folder: MDBASE.YAML\n",
            "types_folder: mdbase.yaml/Types\n",
            "types_folder: .tasknotes\n",
            "types_folder: .TaskNotes\n",
            "types_folder: .tasknotes/migrations\n",
            "types_folder: .tasknotes/migrations/2024-01-01T00-00-00\n",
            "types_folder: .tasknotes/other\n",
        ] {
            let reason = refused(config);
            assert!(
                reason.contains("holds the settings themselves")
                    || reason.contains("where TaskNotes keeps its metadata"),
                "{config:?}: {reason}"
            );
        }
        assert_eq!(type_folder(Some("types_folder: tasknotes/types\n")), Ok(path("tasknotes/types")));
        assert_eq!(type_folder(Some("types_folder: mdbase.yaml.md\n")), Ok(path("mdbase.yaml.md")));
    }

    #[test]
    fn the_answer_is_a_folder_of_the_vault() {
        let answer = type_folder(Some("settings:\n  types_folder: Tasks/types\n"));
        assert_eq!(answer, Ok(path("Tasks/types")));
        match answer {
            Ok(types) => assert_eq!(types.as_str(), "Tasks/types"),
            Err(reason) => panic!("the types folder is refused: {reason}"),
        }
    }
}
