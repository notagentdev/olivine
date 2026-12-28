//! Safely creates the TaskNotes mdbase type file after user confirmation.

use std::{
    fs,
    path::{Component, Path},
};

use olivin_core::VaultPath;
use olivin_vault::Vault;

const MAX_FILE_SIZE: u64 = 1024 * 1024;

/// Creates `path` only when it does not already exist.
///
/// Returns `Ok(true)` when the file was created and `Ok(false)` when an
/// existing regular file has exactly the requested bytes. Existing different
/// content, symlinks, unsafe ancestors, and oversized files are refused.
/// The destination is never overwritten or replaced.
pub(super) fn create(vault: &Vault, path: &VaultPath, text: &str) -> Result<bool, String> {
    if !needed(vault, path, text)? {
        return Ok(false);
    }
    vault
        .create_new(path, text)
        .map(|_| true)
        .map_err(|error| format!("Could not create the TaskNotes type file: {error}"))
}

/// Check the destination both when presenting the preview and when applying it.
pub(super) fn needed(vault: &Vault, path: &VaultPath, text: &str) -> Result<bool, String> {
    let Some(parent) = path.parent() else {
        return Err("TaskNotes type path must be task.md inside a subfolder".into());
    };
    if path.file_name() != "task.md" {
        return Err("TaskNotes type path must be task.md inside a subfolder".into());
    }
    if text.len() as u64 > MAX_FILE_SIZE {
        return Err("TaskNotes type document is larger than 1 MiB".into());
    }

    let destination = path.to_fs(vault.root());
    check_ancestors(vault.root(), &parent)?;

    match fs::symlink_metadata(&destination) {
        Ok(metadata) => {
            if metadata.file_type().is_symlink() {
                return Err("TaskNotes type destination is a symlink".into());
            }
            if !metadata.is_file() {
                return Err("TaskNotes type destination is not a regular file".into());
            }
            if metadata.len() > MAX_FILE_SIZE {
                return Err("TaskNotes type document is larger than 1 MiB".into());
            }
            let existing = fs::read(&destination)
                .map_err(|error| format!("Could not read the TaskNotes type destination: {error}"))?;
            if existing == text.as_bytes() {
                return Ok(false);
            }
            return Err("TaskNotes type destination already exists".into());
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!("Could not inspect the TaskNotes type destination: {error}"));
        }
    }

    Ok(true)
}

/// Checks every existing ancestor of a relative vault path. Symlinks and
/// non-folders are refused before the destination is created.
fn check_ancestors(root: &Path, path: &VaultPath) -> Result<(), String> {
    let absolute = path.to_fs(root);
    let relative = absolute.strip_prefix(root).map_err(|_| "TaskNotes type path leaves the vault".to_owned())?;
    let mut current = root.to_path_buf();
    for component in relative.components() {
        let Component::Normal(segment) = component else {
            return Err("TaskNotes type path is not inside the vault".into());
        };
        current.push(segment);
        match fs::symlink_metadata(&current) {
            Ok(metadata) => {
                if metadata.file_type().is_symlink() {
                    return Err("TaskNotes type path contains a symlink".into());
                }
                if !metadata.is_dir() {
                    return Err("TaskNotes type path contains a non-folder ancestor".into());
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                // The remaining ancestors do not exist yet. create_new will
                // create the missing directories after this check.
                return Ok(());
            }
            Err(error) => return Err(format!("Could not inspect the TaskNotes type path: {error}")),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    fn fixture() -> (tempfile::TempDir, Vault, VaultPath) {
        let directory = tempfile::tempdir().unwrap();
        let vault = Vault::open(directory.path()).unwrap();
        fs::create_dir(directory.path().join("types")).unwrap();
        let path = VaultPath::new("types/task.md").unwrap();
        (directory, vault, path)
    }

    #[test]
    fn creates_a_nested_type_file() {
        let (_directory, vault, path) = fixture();

        assert!(create(&vault, &path, "kind: mdbase.type\n").unwrap());
        assert_eq!(fs::read_to_string(directory_path(&vault).join("types/task.md")).unwrap(), "kind: mdbase.type\n");
    }

    #[test]
    fn identical_existing_file_is_idempotent() {
        let (_directory, vault, path) = fixture();
        assert!(create(&vault, &path, "kind: mdbase.type\n").unwrap());

        assert!(!create(&vault, &path, "kind: mdbase.type\n").unwrap());
    }

    #[test]
    fn different_existing_file_is_a_conflict() {
        let (_directory, vault, path) = fixture();
        assert!(create(&vault, &path, "kind: mdbase.type\n").unwrap());

        assert!(create(&vault, &path, "other: value\n").is_err());
        assert_eq!(fs::read_to_string(directory_path(&vault).join("types/task.md")).unwrap(), "kind: mdbase.type\n");
    }

    #[cfg(unix)]
    #[test]
    fn symlink_ancestor_is_refused() {
        use std::os::unix::fs::symlink;

        let (directory, vault, _path) = fixture();
        symlink(directory.path().join("types"), directory.path().join("linked")).unwrap();
        let path = VaultPath::new("linked/task.md").unwrap();

        assert!(create(&vault, &path, "kind: mdbase.type\n").is_err());
    }

    #[test]
    fn symlink_destination_is_refused() {
        let (directory, vault, _path) = fixture();
        let target = directory.path().join("outside.md");
        fs::write(&target, "kind: mdbase.type\n").unwrap();
        let path = VaultPath::new("types/task.md").unwrap();
        let fs_path = directory_path(&vault).join("types/task.md");
        #[cfg(unix)]
        std::os::unix::fs::symlink(&target, &fs_path).unwrap();
        #[cfg(windows)]
        std::os::windows::fs::symlink_file(&target, &fs_path).unwrap();

        assert!(create(&vault, &path, "kind: mdbase.type\n").is_err());
    }

    #[test]
    fn disallowed_path_is_refused() {
        let (_directory, vault, _path) = fixture();
        let path = VaultPath::new("task.md").unwrap();

        assert!(create(&vault, &path, "kind: mdbase.type\n").is_err());
    }

    fn directory_path(vault: &Vault) -> &Path {
        vault.root()
    }
}
