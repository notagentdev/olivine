//! The files a user adds to the TaskNotes metadata upgrade (X02): one vault-relative path per line, read as the
//! "chosen to keep" list of the preview in
//! [`crate::workspace::task_tab::commands::task_backup_preview::preflight`].
//!
//! Nothing here touches the disk or invents a name. [`selected`] reads the text of the editor, trims it and answers
//! the paths as [`VaultPath`], which already forbids `..` and normalizes `/` and `\`, so a nested note, template or
//! settings file stays inside the vault on every platform.
//!
//! What the preview copies on its own is not a choice: `mdbase.yaml` and every custom Base of the vault are copied
//! aside by the upgrade itself, so naming one of them again is refused rather than copied twice. A path inside the
//! folder of the copies is refused as well, because those files are the copies. The names Windows cannot hold are
//! refused too, so a vault that is synced between macOS and Windows keeps every file reachable: a drive prefix, a
//! `:` that names a second stream, a trailing dot or space, and the reserved device names. Two spellings of one file
//! that differ only in case are refused instead of being silently merged, because only one of them would be backed
//! up. The same path written twice is one path.
//!
//! Every reason is one line that starts with `TaskNotes: `, like every other refusal of the upgrade, so the dialog
//! can show it as it is. Presence, kind and symlinks are not checked here: the preview checks every path the plan
//! names and [`crate::workspace::task_tab::commands::task_backup_apply`] checks them again before it writes.

use super::task_mdbase_backup::name_key;
use olivin_core::VaultPath;
use olivin_tasks::mdbase;

/// The files the user chose to keep, in the order they wrote them, each once.
///
/// `text` is the content of the editor, one vault-relative path per line; blank lines are ignored. `bases` are the
/// custom Bases of the vault, which the upgrade copies aside already. Refuses with one line starting
/// `TaskNotes: ` when any line cannot name a file of this vault.
pub(super) fn selected(text: &str, bases: &[VaultPath]) -> Result<Vec<VaultPath>, String> {
    let mut chosen: Vec<VaultPath> = Vec::new();
    let mut names = std::collections::BTreeMap::new();
    let known: std::collections::BTreeSet<_> = bases.iter().map(|base| name_key(base.as_str())).collect();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        let path = one(line)?;
        let key = name_key(path.as_str());
        if known.contains(&key) {
            return Err(format!("TaskNotes: {path} is a custom Base, which the upgrade copies aside already"));
        }
        if let Some(earlier) = names.insert(key, path.clone()) {
            if path == earlier {
                continue;
            }
            return Err(format!("TaskNotes: {earlier} and {path} may name the same file. Choose one spelling."));
        }
        chosen.push(path);
    }
    Ok(chosen)
}

/// One line of the editor as a path of this vault, or the reason it is not one.
fn one(line: &str) -> Result<VaultPath, String> {
    if line.starts_with('/') || line.starts_with('\\') {
        return Err(format!(
            "TaskNotes: {line} starts at the root of the computer, not inside this vault, so write a path like Tasks/a.md"
        ));
    }
    for segment in line.split(['/', '\\']) {
        match segment {
            "" | "." => {}
            ".." => return Err(format!("TaskNotes: {line} goes out of the vault, so it cannot be chosen")),
            segment => {
                if drive(segment) {
                    return Err(format!("TaskNotes: {line} names a drive of the computer, not a path in this vault"));
                }
                if segment.contains(':') {
                    return Err(format!(
                        "TaskNotes: {segment} holds a colon, which Windows reads as a second stream of the same file"
                    ));
                }
                if segment.ends_with('.') || segment.ends_with(' ') {
                    return Err(format!(
                        "TaskNotes: {segment} ends with a dot or a space, which Windows drops from the name"
                    ));
                }
                if segment.chars().any(|c| c.is_control() || matches!(c, '<' | '>' | '"' | '|' | '?' | '*')) {
                    return Err(format!("TaskNotes: {segment} contains a character that Windows cannot use in a name"));
                }
                if device(segment) {
                    return Err(format!(
                        "TaskNotes: {segment} is a name Windows keeps for a device, so it cannot be a file"
                    ));
                }
            }
        }
    }
    let Some(path) = VaultPath::new(line) else {
        return Err(format!("TaskNotes: {line} does not name a file of this vault"));
    };
    if path.as_str().eq_ignore_ascii_case(mdbase::CONFIG) {
        return Err(format!(
            "TaskNotes: {} is the metadata file, which the upgrade copies aside already",
            mdbase::CONFIG
        ));
    }
    if inside(&path, mdbase::BACKUPS) {
        return Err(format!(
            "TaskNotes: {path} is inside the folder of the copies {}, so it cannot be chosen",
            mdbase::BACKUPS
        ));
    }
    Ok(path)
}

/// Whether `segment` starts with a drive letter and a colon, as `C:` and `C:folder` do.
fn drive(segment: &str) -> bool {
    let mut chars = segment.chars();
    matches!((chars.next(), chars.next()), (Some(letter), Some(':')) if letter.is_ascii_alphabetic())
}

/// Whether `segment` is a name Windows reserves for a device, with or without an extension, as `CON` and `nul.md`
/// are.
fn device(segment: &str) -> bool {
    let stem = segment.split('.').next().unwrap_or(segment);
    let stem = stem.trim_end().to_ascii_uppercase();
    if matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") {
        return true;
    }
    let rest = match stem.strip_prefix("COM").or_else(|| stem.strip_prefix("LPT")) {
        Some(rest) => rest,
        None => return false,
    };
    matches!(rest, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9")
}

/// Whether `path` is `folder` or below it, compared the way a case-insensitive file system compares names.
fn inside(path: &VaultPath, folder: &str) -> bool {
    let path = path.as_str().to_ascii_lowercase();
    let folder = folder.to_ascii_lowercase();
    path == folder || path.strip_prefix(folder.as_str()).is_some_and(|rest| rest.starts_with('/'))
}

#[cfg(test)]
mod tests {
    use super::*;

    const BASE: &str = "Bases/Tasks.base";

    fn path(relative: &str) -> VaultPath {
        VaultPath::new(relative).expect("a vault path")
    }

    fn bases() -> Vec<VaultPath> {
        vec![path(BASE)]
    }

    fn refused(text: &str) -> String {
        selected(text, &bases()).expect_err("a refusal")
    }

    #[test]
    fn blank_lines_are_ignored() {
        assert_eq!(selected("\n  \nTasks/a.md\n\t\n", &bases()), Ok(vec![path("Tasks/a.md")]));
    }

    #[test]
    fn the_same_path_written_twice_is_one_path() {
        assert_eq!(selected("Tasks/a.md\nTasks/a.md\nTasks//a.md\n", &bases()), Ok(vec![path("Tasks/a.md")]));
    }

    #[test]
    fn a_nested_path_keeps_its_folders() {
        let chosen = selected("Settings/task-templates/daily.md", &bases()).expect("one selection");
        assert_eq!(chosen, vec![path("Settings/task-templates/daily.md")]);
        assert_eq!(chosen.first().map(VaultPath::as_str), Some("Settings/task-templates/daily.md"));
    }

    #[test]
    fn a_dot_part_names_the_same_file() {
        assert_eq!(selected("Tasks/./a.md", &bases()), Ok(vec![path("Tasks/a.md")]));
    }

    #[test]
    fn a_path_from_the_root_of_the_computer_is_refused() {
        let reason = refused("/etc/passwd");
        assert!(reason.starts_with("TaskNotes: "), "{reason}");
        assert!(reason.contains("root of the computer"), "{reason}");
        assert!(refused("\\\\server\\share\\a.md").contains("root of the computer"));
    }

    #[test]
    fn a_drive_is_refused() {
        assert!(refused("C:\\Users\\a.md").contains("names a drive"));
        assert!(refused("d:notes/a.md").contains("names a drive"));
    }

    #[test]
    fn going_out_of_the_vault_is_refused() {
        assert!(refused("Tasks/../../secret.md").contains("goes out of the vault"));
        assert!(refused("..").contains("goes out of the vault"));
    }

    #[test]
    fn the_schema_and_the_custom_bases_are_copied_already() {
        assert!(refused("mdbase.yaml").contains("is the metadata file"));
        assert!(refused("MDBASE.yaml").contains("is the metadata file"));
        assert!(refused("bases/tasks.base").contains("is a custom Base"));
        assert!(refused("Bases/Tasks.base").contains("is a custom Base"));
    }

    #[test]
    fn a_path_inside_the_copies_is_refused() {
        let reason = refused(".tasknotes/migrations/2026-01-02T030405/mdbase.yaml");
        assert!(reason.contains("inside the folder of the copies"), "{reason}");
        assert!(refused(".tasknotes/Migrations").contains("inside the folder of the copies"));
    }

    #[test]
    fn two_cases_of_one_file_are_refused() {
        let reason = refused("Tasks/a.md\nTasks/A.md");
        assert!(reason.contains("may name the same file"), "{reason}");
    }

    #[test]
    fn equivalent_unicode_paths_are_refused_without_changing_original_names() {
        let decomposed = "Notes/Cafe\u{301}.md";
        assert!(refused(&format!("Notes/CAFÉ.md\n{decomposed}")).contains("same file"));
        assert!(selected("Cafe\u{301}.base", &[path("Café.base")]).is_err());
        assert_eq!(selected(decomposed, &[]).unwrap(), [path(decomposed)]);
        assert_eq!(selected("Cafe.md\nCafé.md", &[]).unwrap().len(), 2);
    }

    #[test]
    fn names_windows_cannot_hold_are_refused() {
        assert!(refused("Tasks/a.md:hidden").contains("second stream"));
        assert!(refused("Tasks/CON").contains("name Windows keeps for a device"));
        assert!(refused("Tasks/nul.md").contains("name Windows keeps for a device"));
        assert!(refused("Tasks/com1.txt").contains("name Windows keeps for a device"));
        assert!(refused("Tasks/LPT9").contains("name Windows keeps for a device"));
        assert!(refused("Tasks/a.md.").contains("ends with a dot or a space"));
        assert!(refused("Tasks /a.md").contains("ends with a dot or a space"));
        assert_eq!(selected("Tasks/console.md", &bases()), Ok(vec![path("Tasks/console.md")]));
    }

    #[test]
    fn a_line_without_a_name_is_refused() {
        assert!(refused("./").contains("does not name a file"));
    }
}
