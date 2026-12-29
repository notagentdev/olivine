//! Puts the generated metadata back to the version an upgrade kept (X02): the newest prior copy under
//! `.tasknotes/migrations`, and never anything else. Behaviour: `docs/features/tasks.md`, X02.
//!
//! [`preview`] only reads. It looks for a stamp folder this app writes (`%Y-%m-%dT%H%M%S`, so the lexicographically
//! newest name is the most recent upgrade), takes the newest one that holds an Olivine-format copy of `mdbase.yaml`,
//! and checks the live document against it. [`Restore::apply`] repeats every check against the live disk and then
//! writes exactly one file.
//!
//! What is checked, all of it before the one write, so a refusal leaves the vault as it was:
//!
//! - the migration folder, the stamp and every file on the way to the copy are real: a symlink anywhere makes the
//!   path one this app does not own, and nothing is read through it;
//! - a stamp is the shape this app writes, so a folder of notes that happens to live under the migrations folder is
//!   ignored rather than guessed at;
//! - a stamp folder names its files once, so two spellings of `mdbase.yaml` are refused instead of picking one;
//! - the kept copy is one YAML mapping with the previous version (`0.2`) and is small enough to hold in memory;
//! - the live `mdbase.yaml` is either missing or the document this upgrade made from that copy: same version this
//!   app writes (`0.3`), same fields except the version. Anything else is unrelated content and is refused, so a
//!   copy is never put over a document it did not come from;
//! - the live document still holds the text the preview read, because the user may edit in between.
//!
//! Nothing under `.tasknotes/migrations` is ever written: the copies are the recovery copies of the upgrade and they
//! stay as they are. A custom Base, a note and a template are never touched, and a missing live document is created
//! with an exclusive call, so an existing file is never replaced by accident. Wording of a refusal is one line and
//! starts with `TaskNotes:`, like every message of this feature.

use std::path::Path;

use olivin_core::VaultPath;
use olivin_vault::{Vault, VaultError};

use super::task_backup_preview::{Looked, probe};
use super::task_mdbase_backup::{Kind, name_key};
use olivin_tasks::mdbase;

/// The largest file this restore holds in memory. A generated metadata document is far smaller; the bound keeps a
/// mistake in the caller from loading a whole vault into memory.
const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// One restore that is ready to perform: the kept copy, the version it holds, and what the live document was when
/// the preview was made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Restore {
    /// The kept copy under `.tasknotes/migrations`, read only.
    source: VaultPath,
    /// The version inside that copy, the one the upgrade moved away from.
    version: String,
    /// The generated metadata of the live vault, the one file this restore writes.
    live: VaultPath,
    /// The text of the live document when the preview was made, `None` when it was missing.
    now: Option<String>,
    /// The text that is put back, byte for byte the kept copy.
    text: String,
}

impl Restore {
    /// The kept copy this restore reads, under `.tasknotes/migrations`.
    pub(crate) fn source(&self) -> &VaultPath {
        &self.source
    }

    /// The version the kept copy holds: the one the live document goes back to.
    pub(crate) fn version(&self) -> &str {
        &self.version
    }

    /// One line for a preview dialog: what applying this restore does.
    pub(crate) fn summary(&self) -> String {
        if self.now.is_some() {
            format!(
                "TaskNotes: put {} back as {}, version {} in place of {}",
                self.source,
                self.live,
                self.version,
                mdbase::CURRENT
            )
        } else {
            format!("TaskNotes: create {} from {}, version {}", self.live, self.source, self.version)
        }
    }

    /// Writes the kept copy back, or writes nothing and says why. Every check of [`preview`] runs again first.
    pub(crate) fn apply(&self, vault: &Vault) -> Result<(), String> {
        let root = vault.root();
        let names = stamps(root)?;
        let stamp = names.first().ok_or_else(no_copy)?;
        let (source, _, _) = copy_of(root, stamp)?;
        if source != self.source {
            return Err("TaskNotes: the newest backup changed since the preview, so open it again".into());
        }
        let folder = self.source.parent().ok_or_else(no_copy)?;
        looked(root, &folder)?;
        named_once(root, &folder)?;
        let (text, version) = backed_up(root, &self.source)?;
        if text != self.text || version != self.version {
            return Err(changed(&self.source));
        }
        match looked(root, &self.live)?.kind {
            Kind::Folder => Err(format!("TaskNotes: {} is a folder, so nothing is put back", self.live)),
            Kind::Missing => match &self.now {
                None => vault.create_new(&self.live, &text).map_err(|error| not_written(&self.live, &error)),
                Some(_) => Err(appeared(&self.live)),
            },
            Kind::File => match &self.now {
                None => Err(appeared(&self.live)),
                Some(was) => {
                    if text_of(root, &self.live)? != *was {
                        Err(changed(&self.live))
                    } else {
                        vault.replace(&self.live, was, &text).map_err(|error| match error {
                            VaultError::Changed(_) => changed(&self.live),
                            other => not_written(&self.live, &other),
                        })
                    }
                }
            },
        }
    }
}

/// Finds the newest prior copy of the generated metadata and what putting it back would do, or says why it cannot.
/// This only reads.
pub(crate) fn preview(vault: &Vault) -> Result<Restore, String> {
    let root = vault.root();
    let names = stamps(root)?;
    // A newer incomplete or damaged backup is not evidence that an older one
    // belongs to the current upgrade, especially when the live file is missing.
    let stamp = names.first().ok_or_else(no_copy)?;
    let (source, text, version) = copy_of(root, stamp)?;

    let live = config_path()?;
    let now = match looked(root, &live)?.kind {
        Kind::Missing => None,
        Kind::Folder => return Err(format!("TaskNotes: {live} is a folder, so nothing is put back")),
        Kind::File => {
            let now = text_of(root, &live)?;
            let keys = mdbase::Keys::default();
            match mdbase::version(&now, &keys).as_deref() {
                Some(mdbase::CURRENT) => {}
                Some(mdbase::PREVIOUS) => {
                    return Err(format!(
                        "TaskNotes: {live} is already version {}, so there is nothing to put back",
                        mdbase::PREVIOUS
                    ));
                }
                Some(other) => {
                    return Err(format!(
                        "TaskNotes: {live} is version {other}, and this app puts back a file it upgraded from {} to {}",
                        mdbase::PREVIOUS,
                        mdbase::CURRENT
                    ));
                }
                None => {
                    return Err(format!(
                        "TaskNotes: {live} has no version field this app reads, so it is not the file the copy came from"
                    ));
                }
            }
            if !same_but_version(&text, &now) {
                return Err(format!("TaskNotes: {live} holds other content than {source}, so nothing is put back"));
            }
            Some(now)
        }
    };

    Ok(Restore { source, version, live, now, text })
}

/// The stamp folders under the migrations folder, newest first. Folders this app did not write, and folders that are
/// symlinks, are left out: the caller has to be able to trust the name of a folder.
fn stamps(root: &Path) -> Result<Vec<String>, String> {
    let backups = VaultPath::new(mdbase::BACKUPS).ok_or_else(no_copy)?;
    match looked(root, &backups)?.kind {
        Kind::Folder => {}
        Kind::File | Kind::Missing => return Err(no_copy()),
    }
    let entries = std::fs::read_dir(backups.to_fs(root)).map_err(|error| format!("TaskNotes: {backups}: {error}"))?;
    let mut names: Vec<String> = Vec::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("TaskNotes: {backups}: {error}"))?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        if !a_stamp(&name) {
            continue;
        }
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        if kind.is_dir() {
            names.push(name);
        }
    }
    names.sort_unstable();
    names.reverse();
    Ok(names)
}

/// Whether `name` is a stamp this app writes: `%Y-%m-%dT%H%M%S`, one folder name and no path. Names of that shape
/// sort in the order of time, so the greatest name is the most recent upgrade.
fn a_stamp(name: &str) -> bool {
    const FORMAT: &str = "%Y-%m-%dT%H%M%S";
    chrono::NaiveDateTime::parse_from_str(name, FORMAT).is_ok_and(|value| value.format(FORMAT).to_string() == name)
}

/// The kept copy of one stamp folder, with its text and version, or why that folder is not a backup this app wrote.
fn copy_of(root: &Path, stamp: &str) -> Result<(VaultPath, String, String), String> {
    let source = mdbase::backup_path(&config_path()?, stamp)
        .ok_or_else(|| format!("TaskNotes: {stamp} is not a stamp this app writes"))?;
    let folder = source.parent().ok_or_else(|| format!("TaskNotes: {source} has no folder"))?;
    match looked(root, &folder)?.kind {
        Kind::Folder => {}
        Kind::File => return Err(format!("TaskNotes: {folder} is a file, not a folder of a backup")),
        Kind::Missing => return Err(format!("TaskNotes: {folder} is not there")),
    }
    named_once(root, &folder)?;
    let (text, version) = backed_up(root, &source)?;
    Ok((source, text, version))
}

/// Whether the folder names each of its files once: two spellings of one name are refused, because a copy would
/// otherwise be put back into a file the user did not mean.
fn named_once(root: &Path, folder: &VaultPath) -> Result<(), String> {
    let entries = std::fs::read_dir(folder.to_fs(root)).map_err(|error| format!("TaskNotes: {folder}: {error}"))?;
    let mut seen = std::collections::BTreeSet::new();
    for entry in entries {
        let entry = entry.map_err(|error| format!("TaskNotes: {folder}: {error}"))?;
        let Ok(name) = entry.file_name().into_string() else {
            continue;
        };
        let folded = name_key(&name);
        if !seen.insert(folded) {
            return Err(format!("TaskNotes: {folder} names {name} more than once, so nothing is put back"));
        }
    }
    Ok(())
}

/// The text and version of a kept copy, or why it is not one this app wrote.
fn backed_up(root: &Path, source: &VaultPath) -> Result<(String, String), String> {
    match looked(root, source)?.kind {
        Kind::File => {}
        Kind::Folder => return Err(format!("TaskNotes: {source} is a folder")),
        Kind::Missing => return Err(format!("TaskNotes: {source} is not there")),
    }
    let text = text_of(root, source)?;
    if mdbase::properties(&text).is_none() {
        return Err(format!("TaskNotes: {source} is not one YAML mapping, so it is not a copy this app kept"));
    }
    let Some(version) = mdbase::version(&text, &mdbase::Keys::default()) else {
        return Err(format!("TaskNotes: {source} has no version field, so it is not a copy this app kept"));
    };
    if version != mdbase::PREVIOUS {
        return Err(format!(
            "TaskNotes: {source} is version {version}, and this app puts back only version {}",
            mdbase::PREVIOUS
        ));
    }
    Ok((text, version))
}

/// Whether `live` is the document the upgrade made from `copy`: the same fields, except the version.
fn same_but_version(copy: &str, live: &str) -> bool {
    // A user may have added comments after an upgrade. Only the exact bytes
    // generated by this version may be replaced during an explicit rollback.
    let Some(mut properties) = mdbase::properties(copy) else { return false };
    properties.insert(mdbase::Keys::default().version, serde_json::json!(mdbase::CURRENT));
    mdbase::emit(properties).as_deref() == Some(live)
}

/// What is at `path`, or why this restore may not go on: a symlink anywhere on the way is a path the vault does not
/// own, and nothing is read or written through it.
fn looked(root: &Path, path: &VaultPath) -> Result<Looked, String> {
    let found = probe(root, path).ok_or_else(|| format!("TaskNotes: cannot look at {path}"))?;
    if let Some(link) = &found.link {
        return if link == path {
            Err(format!("TaskNotes: {path} is a symlink"))
        } else {
            Err(format!("TaskNotes: {path} lies under {link}, a symlink"))
        };
    }
    Ok(found)
}

/// The text of `path`, or why this restore does not read it.
fn text_of(root: &Path, path: &VaultPath) -> Result<String, String> {
    use std::io::Read;
    let mut text = String::new();
    let file = std::fs::File::open(path.to_fs(root)).map_err(|error| format!("TaskNotes: {path}: {error}"))?;
    file.take(MAX_BYTES + 1).read_to_string(&mut text).map_err(|error| format!("TaskNotes: {path}: {error}"))?;
    if u64::try_from(text.len()).is_ok_and(|len| len > MAX_BYTES) {
        return Err(too_big(path));
    }
    Ok(text)
}

fn config_path() -> Result<VaultPath, String> {
    VaultPath::new(mdbase::CONFIG).ok_or_else(|| format!("TaskNotes: {} is not a vault path", mdbase::CONFIG))
}

fn no_copy() -> String {
    format!("TaskNotes: {} holds no copy this app kept, so there is nothing to put back", mdbase::BACKUPS)
}

fn changed(path: &VaultPath) -> String {
    format!("TaskNotes: {path} changed on disk since the preview, so nothing is put back")
}

fn appeared(path: &VaultPath) -> String {
    format!("TaskNotes: {path} is there again, so open the preview once more and nothing is put back")
}

fn too_big(path: &VaultPath) -> String {
    format!("TaskNotes: {path} is larger than {} MiB, too large to put back", MAX_BYTES / (1024 * 1024))
}

fn not_written(path: &VaultPath, error: &VaultError) -> String {
    match error {
        VaultError::AlreadyExists(_) => appeared(path),
        other => format!("TaskNotes: {path} could not be written: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use olivin_vault::Vault;
    use std::path::{Path, PathBuf};
    use tempfile::TempDir;

    const STAMP: &str = "2026-01-02T030405";
    const OLDER: &str = "2026-01-01T000000";
    const KEPT: &str = "version: 0.2\nfolder: Tasks\n";
    fn upgraded() -> String {
        let mut properties = mdbase::properties(KEPT).unwrap();
        properties.insert(mdbase::Keys::default().version, serde_json::json!(mdbase::CURRENT));
        mdbase::emit(properties).unwrap()
    }

    /// The file or folder of a vault path inside the folder of a test vault.
    fn place(dir: &Path, rel: &str) -> PathBuf {
        VaultPath::new(rel).unwrap().to_fs(dir)
    }

    /// A vault of a temporary folder, with the files `files` written into it.
    fn vault(files: &[(&str, &str)]) -> (TempDir, Vault) {
        let dir = tempfile::tempdir().expect("a temporary folder");
        for (rel, text) in files {
            let target = place(dir.path(), rel);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).expect("the folders of a file");
            }
            std::fs::write(&target, text).expect("a file");
        }
        let vault = Vault::open(dir.path()).expect("a vault");
        (dir, vault)
    }

    /// The kept copy of a stamp folder, as a vault path.
    fn kept(stamp: &str) -> String {
        format!("{}/{stamp}/{}", mdbase::BACKUPS, mdbase::CONFIG)
    }

    fn disk(dir: &TempDir, rel: &str) -> String {
        std::fs::read_to_string(place(dir.path(), rel)).expect("a file of the vault")
    }

    fn version(dir: &TempDir) -> Option<String> {
        mdbase::version(&disk(dir, mdbase::CONFIG), &mdbase::Keys::default())
    }

    #[test]
    fn a_stamp_that_is_not_a_date_is_ignored() {
        assert!(a_stamp(STAMP));
        assert!(!a_stamp("2026-13-02T030405"));
        assert!(!a_stamp("26-01-02T030405"));
        assert!(!a_stamp("2026-01-02T030405.extra"));
    }

    #[test]
    fn a_comment_added_to_the_upgraded_schema_is_preserved() {
        let changed = format!("{}# Local note\n", upgraded());
        let (dir, vault) = vault(&[(mdbase::CONFIG, &changed), (&kept(STAMP), KEPT)]);
        assert!(preview(&vault).is_err());
        assert_eq!(disk(&dir, mdbase::CONFIG), changed);
    }

    #[test]
    fn the_previous_metadata_comes_back() {
        let (dir, vault) = vault(&[(mdbase::CONFIG, &upgraded()), (&kept(STAMP), KEPT)]);

        let restore = preview(&vault).expect("a copy to put back");

        assert_eq!(restore.source().as_str(), kept(STAMP));
        assert_eq!(restore.version(), mdbase::PREVIOUS);
        assert!(restore.summary().contains("in place of 0.3"), "{}", restore.summary());

        restore.apply(&vault).expect("a performed restore");

        assert_eq!(disk(&dir, mdbase::CONFIG), KEPT);
        assert_eq!(version(&dir).as_deref(), Some(mdbase::PREVIOUS));
        assert_eq!(disk(&dir, &kept(STAMP)), KEPT, "the kept copy is still there, unchanged");
    }

    #[test]
    fn the_newest_stamp_is_the_one_put_back() {
        let older = "version: 0.2\nfolder: Old\n";
        let (dir, vault) = vault(&[(mdbase::CONFIG, &upgraded()), (&kept(OLDER), older), (&kept(STAMP), KEPT)]);

        let restore = preview(&vault).expect("a copy to put back");

        assert_eq!(restore.source().as_str(), kept(STAMP));
        restore.apply(&vault).expect("a performed restore");
        assert_eq!(disk(&dir, mdbase::CONFIG), KEPT);
    }

    #[test]
    fn interrupted_newer_backup_never_restores_an_older_copy_after_restart() {
        let base = format!("{}/{STAMP}/Bases/Custom.base", mdbase::BACKUPS);
        let (dir, vault) = vault(&[(&kept(OLDER), KEPT), (&base, "custom bytes\n")]);
        drop(vault);
        let reopened = Vault::open(dir.path()).unwrap();
        let error = preview(&reopened).expect_err("newest backup is incomplete");
        assert!(error.contains("mdbase.yaml is not there"), "{error}");
        assert!(!place(dir.path(), mdbase::CONFIG).exists());
        assert_eq!(disk(&dir, &kept(OLDER)), KEPT);
        assert_eq!(disk(&dir, &base), "custom bytes\n");
    }

    #[test]
    fn newer_backup_after_preview_requires_confirmation_again() {
        let (dir, vault) = vault(&[(mdbase::CONFIG, &upgraded()), (&kept(OLDER), KEPT)]);
        let restore = preview(&vault).unwrap();
        let newer = format!("# later backup\n{KEPT}");
        let path = place(dir.path(), &kept(STAMP));
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(&path, &newer).unwrap();
        assert!(restore.apply(&vault).unwrap_err().contains("newest backup changed"));
        assert_eq!(disk(&dir, mdbase::CONFIG), upgraded());
        assert_eq!(disk(&dir, &kept(STAMP)), newer);
    }

    #[test]
    fn a_live_document_that_is_not_the_upgrade_stops_the_restore() {
        let unrelated = "version: 0.3\nfolder: Other\n";
        let (dir, vault) = vault(&[(mdbase::CONFIG, unrelated), (&kept(STAMP), KEPT)]);

        let error = preview(&vault).expect_err("a document of other content");

        assert!(error.contains("holds other content"), "{error}");
        assert_eq!(disk(&dir, mdbase::CONFIG), unrelated);
    }

    #[test]
    fn a_live_document_already_previous_stops_the_restore() {
        let (dir, vault) = vault(&[(mdbase::CONFIG, KEPT), (&kept(STAMP), KEPT)]);

        let error = preview(&vault).expect_err("a document that was never upgraded");

        assert!(error.contains("is already version 0.2"), "{error}");
        assert_eq!(disk(&dir, mdbase::CONFIG), KEPT);
    }

    #[test]
    fn a_missing_metadata_file_is_created() {
        let (dir, vault) = vault(&[(&kept(STAMP), KEPT)]);

        let restore = preview(&vault).expect("a copy to put back");

        assert!(restore.summary().contains("create mdbase.yaml"), "{}", restore.summary());
        restore.apply(&vault).expect("a performed restore");
        assert_eq!(disk(&dir, mdbase::CONFIG), KEPT);
    }

    #[test]
    fn a_document_edited_after_the_preview_stops_the_restore() {
        let (dir, vault) = vault(&[(mdbase::CONFIG, &upgraded()), (&kept(STAMP), KEPT)]);
        let restore = preview(&vault).expect("a copy to put back");
        let edited = "version: 0.3\nfolder: Edited\n";
        std::fs::write(place(dir.path(), mdbase::CONFIG), edited).expect("an edited document");

        let error = restore.apply(&vault).expect_err("a document that changed");

        assert!(error.contains("changed on disk since the preview"), "{error}");
        assert_eq!(disk(&dir, mdbase::CONFIG), edited);
        assert_eq!(disk(&dir, &kept(STAMP)), KEPT, "the kept copy is still there, unchanged");
    }

    #[test]
    fn a_copy_of_the_current_version_is_not_a_copy_to_put_back() {
        let (dir, vault) = vault(&[(mdbase::CONFIG, &upgraded()), (&kept(STAMP), &upgraded())]);

        let error = preview(&vault).expect_err("a copy of the current version");

        assert!(error.contains("is version 0.3, and this app puts back only version 0.2"), "{error}");
        assert_eq!(disk(&dir, mdbase::CONFIG), upgraded());
    }

    #[test]
    fn an_unrelated_folder_is_ignored() {
        let other = format!("{}/notes/{}", mdbase::BACKUPS, mdbase::CONFIG);
        let (dir, vault) = vault(&[(mdbase::CONFIG, &upgraded()), (&other, KEPT)]);

        let error = preview(&vault).expect_err("no folder this app wrote");

        assert!(error.contains("holds no copy this app kept"), "{error}");
        assert_eq!(disk(&dir, mdbase::CONFIG), upgraded());
    }

    #[test]
    fn a_stamp_without_a_metadata_copy_says_so() {
        let base = format!("{}/{STAMP}/Bases/Custom.base", mdbase::BACKUPS);
        let (dir, vault) = vault(&[(mdbase::CONFIG, &upgraded()), (&base, "name: Custom\n")]);

        let error = preview(&vault).expect_err("a backup of another file only");

        assert!(error.contains("mdbase.yaml is not there"), "{error}");
        assert_eq!(disk(&dir, mdbase::CONFIG), upgraded());
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_copy_is_never_read() {
        let original = format!("{}/{STAMP}/elsewhere.yaml", mdbase::BACKUPS);
        let (dir, vault) = vault(&[(mdbase::CONFIG, &upgraded()), (&original, KEPT)]);
        std::os::unix::fs::symlink(place(dir.path(), &original), place(dir.path(), &kept(STAMP))).expect("a symlink");

        let error = preview(&vault).expect_err("a copy that is a symlink");

        assert!(error.contains("is a symlink"), "{error}");
        assert_eq!(disk(&dir, mdbase::CONFIG), upgraded());
    }
}
