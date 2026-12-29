//! Performs an upgrade of the generated metadata on disk (X02): the copies an upgrade keeps, then the rewrites it
//! planned. Behaviour: `docs/features/tasks.md`, X02.
//!
//! The steps come from [`super::task_mdbase_backup::prepare`], which has already checked the plan against what the
//! caller found at every path the plan names. This module does the same check again, against the live disk, because
//! the preview and the upgrade are two calls of the host and the user may edit a note in between:
//!
//! - the source of a copy is a file, is not a symlink and does not lie under one, and is small enough to be kept in
//!   memory as a whole;
//! - the destination of a copy is free, so a kept copy is never overwritten, not even by an older set of copies of
//!   the same upgrade;
//! - a rewritten file is a file, is not a symlink and does not lie under one, and still holds the text the plan was
//!   made from;
//! - every copy comes before every rewrite, and no file is rewritten twice.
//!
//! Every one of those checks runs before the first write, so a refusal leaves the vault exactly as it was. When the
//! checks pass, the copies are written first, one exclusive call each: from the first copy on the vault holds the
//! recovery copies of this upgrade, and a rewrite that fails afterwards fails closed with those copies in place,
//! which is what makes the change undoable by hand. Wording of a refusal is one line for the status bar and starts
//! with `TaskNotes:`, like every message of this feature.

use sha2::{Digest, Sha256};
use std::{io::Read, path::Path};

use olivin_core::VaultPath;
use olivin_vault::{Vault, VaultError};

use super::task_backup_preview::{Looked, probe};
use super::task_mdbase_backup::{Kind, Prepared, Task};

/// The largest file this upgrade copies or rewrites. A generated metadata document, a custom Base, a note or a
/// template is far smaller; the bound keeps a mistake in the caller from loading a whole vault into memory.
const MAX_BYTES: u64 = 16 * 1024 * 1024;

/// Keep a fingerprint per reviewed source, even when the preview spans many large files.
pub(crate) struct Snapshot(Vec<ReviewedFile>);

#[derive(PartialEq)]
struct ReviewedFile {
    path: VaultPath,
    digest: [u8; 32],
    modified: Option<std::time::SystemTime>,
    readonly: bool,
}

impl ReviewedFile {
    fn read(root: &Path, path: &VaultPath) -> Result<Self, String> {
        a_file(root, path)?;
        small(root, path)?;
        let failed = |error| format!("TaskNotes: {path}: {error}");
        let file = std::fs::File::open(path.to_fs(root)).map_err(failed)?;
        let metadata = file.metadata().map_err(failed)?;
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1).read_to_end(&mut bytes).map_err(failed)?;
        if too_large(bytes.len()) {
            return Err(too_big(path));
        }
        Ok(Self {
            path: path.clone(),
            digest: Sha256::digest(&bytes).into(),
            modified: metadata.modified().ok(),
            readonly: metadata.permissions().readonly(),
        })
    }
}

impl Snapshot {
    pub(crate) fn capture(root: &Path, prepared: &Prepared) -> Result<Self, String> {
        let mut files = Vec::new();
        for task in prepared.tasks() {
            if let Task::Copy { from, .. } = task {
                files.push(ReviewedFile::read(root, from)?);
            }
        }
        Ok(Self(files))
    }

    pub(crate) fn check(&self, root: &Path) -> Result<(), String> {
        for file in &self.0 {
            if ReviewedFile::read(root, &file.path)? != *file {
                return Err(changed(&file.path));
            }
        }
        Ok(())
    }
}

/// Performs `prepared` on `vault`, or writes nothing and says why.
pub(crate) fn apply(vault: &Vault, prepared: &Prepared) -> Result<(), String> {
    check(vault, prepared)?;
    copy(vault, prepared)?;
    rewrite(vault, prepared)
}

/// The read-only pass over the live disk: every source, every free destination and the current text of every file to
/// rewrite, all of it before the first write.
fn check(vault: &Vault, prepared: &Prepared) -> Result<(), String> {
    let root = vault.root();
    if prepared.tasks().is_empty() {
        return Err("TaskNotes: the upgrade has no step to perform".to_owned());
    }
    let mut rewritten = false;
    for task in prepared.tasks() {
        match task {
            Task::Copy { from, to } => {
                if rewritten {
                    return Err(format!("TaskNotes: {from} would be copied after a file was rewritten"));
                }
                a_file(root, from)?;
                small(root, from)?;
                free(root, to)?;
            }
            Task::Rewrite { to, expected, text } => {
                if rewritten || to.as_str() != olivin_tasks::mdbase::CONFIG {
                    return Err("Only one metadata file can be upgraded at a time.".to_owned());
                }
                if too_large(text.len()) {
                    return Err(too_big(to));
                }
                a_file(vault.root(), to)?;
                small(vault.root(), to)?;
                let current = vault.read(to).map_err(|error| failed(to, &error))?;
                if current != *expected {
                    return Err(changed(to));
                }
                rewritten = true;
            }
        }
    }
    Ok(())
}

/// Writes every copy, in plan order, each into a file that is not there yet.
fn copy(vault: &Vault, prepared: &Prepared) -> Result<(), String> {
    for task in prepared.tasks() {
        let Task::Copy { from, to } = task else {
            continue;
        };
        a_file(vault.root(), from)?;
        small(vault.root(), from)?;
        free(vault.root(), to)?;
        let bytes = vault.read_bytes(from).map_err(|error| failed(from, &error))?;
        if too_large(bytes.len()) {
            return Err(too_big(from));
        }
        vault.create_new_bytes(to, &bytes).map_err(|error| not_copied(to, &error))?;
    }
    Ok(())
}

/// Rewrites every metadata document that is still the one the plan was made from.
fn rewrite(vault: &Vault, prepared: &Prepared) -> Result<(), String> {
    for task in prepared.tasks() {
        let Task::Rewrite { to, expected, text } = task else {
            continue;
        };
        a_file(vault.root(), to)?;
        small(vault.root(), to)?;
        let current = vault.read(to).map_err(|error| failed(to, &error))?;
        if current != *expected {
            return Err(changed(to));
        }
        let backup = olivin_tasks::mdbase::backup_path(to, prepared.stamp())
            .ok_or_else(|| "The backup location is invalid.".to_owned())?;
        a_file(vault.root(), &backup)?;
        small(vault.root(), &backup)?;
        if vault.read(&backup).map_err(|error| failed(&backup, &error))? != *expected {
            return Err(changed(&backup));
        }
        a_file(vault.root(), to)?;
        vault.replace(to, expected, text).map_err(|error| match error {
            VaultError::Changed(_) => changed(to),
            other => failed(to, &other),
        })?;
    }
    Ok(())
}

/// What is at `path`, or why the upgrade may not go on: a symlink anywhere on the way is a path the vault does not own
/// and nothing is read or written through it.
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

/// Whether `path` is a file an upgrade may copy or rewrite.
fn a_file(root: &Path, path: &VaultPath) -> Result<(), String> {
    match looked(root, path)?.kind {
        Kind::File => Ok(()),
        Kind::Folder => Err(format!("TaskNotes: {path} is a folder")),
        Kind::Missing => Err(format!("TaskNotes: {path} is not there")),
    }
}

/// Whether `path` is free, so a kept copy lands in a new file and never on an older copy.
fn free(root: &Path, path: &VaultPath) -> Result<(), String> {
    match looked(root, path)?.kind {
        Kind::Missing => Ok(()),
        Kind::File | Kind::Folder => Err(format!("TaskNotes: the copy of {path} is already there")),
    }
}

/// Whether `path` is small enough to be read into memory as one buffer.
fn small(root: &Path, path: &VaultPath) -> Result<(), String> {
    let size = std::fs::symlink_metadata(path.to_fs(root))
        .map(|metadata| metadata.len())
        .map_err(|error| format!("TaskNotes: {path}: {error}"))?;
    if size > MAX_BYTES {
        return Err(too_big(path));
    }
    Ok(())
}

/// Whether a buffer of `len` bytes is more than an upgrade keeps in memory.
fn too_large(len: usize) -> bool {
    u64::try_from(len).is_ok_and(|len| len > MAX_BYTES)
}

fn too_big(path: &VaultPath) -> String {
    format!("TaskNotes: {path} is larger than {} MiB, too large to copy or rewrite", MAX_BYTES / (1024 * 1024))
}

fn changed(path: &VaultPath) -> String {
    format!("TaskNotes: {path} changed on disk since the preview, so nothing is rewritten")
}

fn failed(path: &VaultPath, error: &VaultError) -> String {
    format!("TaskNotes: {path}: {error}")
}

fn not_copied(to: &VaultPath, error: &VaultError) -> String {
    match error {
        VaultError::AlreadyExists(_) => format!("TaskNotes: the copy of {to} is already there"),
        other => format!("TaskNotes: {to} could not be copied: {other}"),
    }
}

#[cfg(test)]
mod tests {
    use super::super::task_backup_preview::probe;
    use super::super::task_mdbase_backup::{self, Prepared, Seen};
    use super::*;
    use olivin_core::VaultPath;
    use olivin_tasks::mdbase;
    use olivin_vault::Vault;
    use std::path::{Path, PathBuf};
    use tempfile::TempDir;

    const STAMP: &str = "2026-01-02T030405";

    fn path(rel: &str) -> VaultPath {
        VaultPath::new(rel).expect("a vault path")
    }

    /// The file or folder of a vault path inside the folder of a test vault.
    fn place(dir: &Path, rel: &str) -> PathBuf {
        path(rel).to_fs(dir)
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

    /// Every path the plan names, each once: what a caller has to look at before it calls `prepare`.
    fn named(plan: &mdbase::Plan) -> Vec<VaultPath> {
        let mut paths: Vec<VaultPath> = Vec::new();
        for step in &plan.steps {
            let mut add = |path: &VaultPath| {
                if !paths.contains(path) {
                    paths.push(path.clone());
                }
            };
            match step {
                mdbase::Step::Copy { from, to } => {
                    add(from);
                    add(to);
                }
                mdbase::Step::Write { to, .. } => add(to),
            }
        }
        paths
    }

    /// The upgrade this vault and these Bases would perform, prepared from the live disk as the host does.
    fn prepared_for(vault: &Vault, bases: &[VaultPath]) -> Prepared {
        let config = vault.read(&path(mdbase::CONFIG)).expect("the generated metadata");
        let documents = [mdbase::Document { path: path(mdbase::CONFIG), text: config }];
        let upgrade = mdbase::Upgrade {
            documents: documents.to_vec(),
            bases: bases.to_vec(),
            backups: Vec::new(),
            stamp: STAMP.to_owned(),
            changes: Vec::new(),
        };
        let plan = mdbase::upgrade(&upgrade, &mdbase::Keys::default()).expect("a plan of this vault");
        let mut seen = Vec::new();
        let mut links = Vec::new();
        for planned in named(&plan) {
            let found = probe(vault.root(), &planned).expect("a path that can be looked at");
            if let Some(link) = &found.link {
                links.push(link.clone());
            }
            seen.push(Seen { path: planned, kind: found.kind });
        }
        let request = task_mdbase_backup::Request {
            plan: &plan,
            documents: &documents,
            bases,
            backups: &[],
            stamp: STAMP,
            seen: &seen,
            links: &links,
        };
        task_mdbase_backup::prepare(&request).expect("a prepared upgrade")
    }

    fn kept(dir: &TempDir, rel: &str) -> String {
        std::fs::read_to_string(place(dir.path(), rel)).expect("a kept copy")
    }

    fn version(dir: &TempDir) -> Option<String> {
        let text = std::fs::read_to_string(place(dir.path(), mdbase::CONFIG)).expect("the generated metadata");
        mdbase::version(&text, &mdbase::Keys::default())
    }

    #[test]
    fn the_upgrade_keeps_bytes_then_bumps_the_version() {
        let (dir, vault) = vault(&[("mdbase.yaml", "version: 0.2\n"), ("Bases/Custom.base", "name: Custom\n")]);
        let bases = [path("Bases/Custom.base")];
        let prepared = prepared_for(&vault, &bases);

        apply(&vault, &prepared).expect("a performed upgrade");

        let folder = format!("{}/{STAMP}", mdbase::BACKUPS);
        assert_eq!(kept(&dir, &format!("{folder}/{}", mdbase::CONFIG)), "version: 0.2\n");
        assert_eq!(kept(&dir, &format!("{folder}/Bases/Custom.base")), "name: Custom\n");
        assert_eq!(version(&dir).as_deref(), Some(mdbase::CURRENT));
    }

    #[test]
    fn a_document_edited_after_the_preview_stops_the_upgrade() {
        let (dir, vault) = vault(&[("mdbase.yaml", "version: 0.2\n")]);
        let prepared = prepared_for(&vault, &[]);
        let edited = "version: 0.2\nfolder: Tasks\n";
        std::fs::write(place(dir.path(), mdbase::CONFIG), edited).expect("an edited document");

        let error = apply(&vault, &prepared).expect_err("a document that changed");

        assert!(error.contains("changed on disk since the preview"), "{error}");
        assert_eq!(kept(&dir, mdbase::CONFIG), edited);
        assert!(!place(dir.path(), mdbase::BACKUPS).exists(), "nothing is kept before every check passes");
    }

    #[test]
    fn a_run_whose_copies_are_there_stops_and_keeps_them() {
        let (dir, vault) = vault(&[("mdbase.yaml", "version: 0.2\n")]);
        let prepared = prepared_for(&vault, &[]);
        apply(&vault, &prepared).expect("a performed upgrade");
        let copy = format!("{}/{STAMP}/{}", mdbase::BACKUPS, mdbase::CONFIG);

        let error = apply(&vault, &prepared).expect_err("copies that are already there");

        assert_eq!(error, format!("TaskNotes: the copy of {copy} is already there"));
        assert_eq!(kept(&dir, &copy), "version: 0.2\n");
        assert_eq!(version(&dir).as_deref(), Some(mdbase::CURRENT));
    }

    #[test]
    fn a_source_that_is_gone_stops_the_upgrade() {
        let (dir, vault) = vault(&[("mdbase.yaml", "version: 0.2\n"), ("Bases/Custom.base", "name: Custom\n")]);
        let bases = [path("Bases/Custom.base")];
        let prepared = prepared_for(&vault, &bases);
        std::fs::remove_file(place(dir.path(), "Bases/Custom.base")).expect("a removed Base");

        let error = apply(&vault, &prepared).expect_err("a source that is gone");

        assert!(error.contains("Bases/Custom.base is not there"), "{error}");
        assert!(!place(dir.path(), mdbase::BACKUPS).exists(), "nothing is kept before every check passes");
    }

    #[test]
    fn a_file_too_large_to_keep_stops_the_upgrade() {
        let padding = "x".repeat(usize::try_from(MAX_BYTES).expect("a bound that fits a machine") + 1);
        let (dir, vault) = vault(&[("mdbase.yaml", &format!("version: 0.2\npadding: {padding}\n"))]);
        let prepared = prepared_for(&vault, &[]);

        let error = apply(&vault, &prepared).expect_err("a file that is too large");

        assert!(error.contains("larger than 16 MiB"), "{error}");
        assert!(!place(dir.path(), mdbase::BACKUPS).exists(), "nothing is kept before every check passes");
    }

    #[cfg(unix)]
    #[test]
    fn a_symlink_on_the_way_stops_the_upgrade() {
        let (dir, vault) = vault(&[("mdbase.yaml", "version: 0.2\n"), ("Bases/Custom.base", "name: Custom\n")]);
        let bases = [path("Bases/Custom.base")];
        let prepared = prepared_for(&vault, &bases);
        let base = place(dir.path(), "Bases/Custom.base");
        std::fs::remove_file(&base).expect("a removed Base");
        std::os::unix::fs::symlink(place(dir.path(), mdbase::CONFIG), &base).expect("a symlink");

        let error = apply(&vault, &prepared).expect_err("a symlinked Base");

        assert!(error.contains("Bases/Custom.base is a symlink"), "{error}");
        assert!(!place(dir.path(), mdbase::BACKUPS).exists(), "nothing is kept before every check passes");
    }
}
