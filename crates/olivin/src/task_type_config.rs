//! The settings file a generated type is written beside (X01): one bounded, read-only read of `mdbase.yaml`.
//!
//! A type file generated from a preview is written only while the settings file still says what the preview was
//! made from, so this reads `mdbase.yaml` again just before the write and refuses anything it cannot read
//! exactly: a symbolic link, something that is not a regular file, more than [`MAX_BYTES`], text that is not
//! UTF-8, or text that is not one plain YAML mapping. The text comes back byte for byte, line endings included,
//! so the caller can compare it with what the preview saw.
//!
//! The version is checked here rather than by the caller: a type file is written for the metadata version this
//! build knows ([`mdbase::CURRENT`]). Both spellings of the version field are read, the new `spec_version` and
//! the legacy `version` of the plugin; `0.3` and `0.3.0` are the same version, an older or newer one is refused,
//! and two fields that disagree are refused rather than one of them believed. Nothing is upgraded here: an upgrade
//! is the user's action, with the copy and the report [`mdbase::upgrade`] makes.
//!
//! This module writes no file.

use std::io::ErrorKind;

use olivin_core::VaultPath;
use olivin_tasks::mdbase;
use olivin_vault::Vault;

/// The most of `mdbase.yaml` that is read: the file is a few lines of settings, so anything larger is not one and
/// is refused instead of loaded.
const MAX_BYTES: u64 = 1024 * 1024;

/// The version field of the type files written from the specification, beside the plugin's legacy [`mdbase::Keys`]
/// field.
const SPEC_VERSION: &str = "spec_version";

/// `mdbase.yaml` as it is on disk, or `None` when the vault has no such file.
///
/// Every other reason the file cannot be used as the ground of a generated type is an error, worded as the rest
/// of the collection check words its reasons.
pub(super) fn read(vault: &Vault) -> Result<Option<String>, String> {
    let Some(path) = VaultPath::new(mdbase::CONFIG) else {
        return Err(reason("is not a path of the vault"));
    };
    let file = path.to_fs(vault.root());
    let metadata = match std::fs::symlink_metadata(&file) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(unreadable(&error)),
    };
    if metadata.file_type().is_symlink() {
        return Err(reason("is a symbolic link"));
    }
    if !metadata.is_file() {
        return Err(reason("is not a file"));
    }
    if metadata.len() > MAX_BYTES {
        return Err(reason("is larger than 1 MiB"));
    }
    let bytes = vault.read_bytes(&path).map_err(|error| unreadable(&error))?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(reason("is larger than 1 MiB"));
    }
    let text = String::from_utf8(bytes).map_err(|_| reason("is not UTF-8"))?;
    accept(&text)?;
    Ok(Some(text))
}

/// The text of a settings file this build may write a type beside.
fn accept(text: &str) -> Result<(), String> {
    let properties = mdbase::properties(text).ok_or_else(|| reason("is not one YAML mapping"))?;
    let spec = declared(text, &properties, SPEC_VERSION)?;
    let legacy = declared(text, &properties, mdbase::Keys::default().version.as_str())?;
    if let (Some(spec), Some(legacy)) = (&spec, &legacy)
        && canonical(spec) != canonical(legacy)
    {
        return Err(reason(&format!("declares {SPEC_VERSION} {spec} and version {legacy}, which disagree")));
    }
    match spec.or(legacy) {
        Some(version) => same(&version),
        None => Err(reason("names no version")),
    }
}

/// The version under `key`, when the mapping has the field: a field that is present but is not a scalar is
/// refused, since reading it as absent would turn a malformed file into a missing one.
fn declared(text: &str, properties: &mdbase::Properties, key: &str) -> Result<Option<String>, String> {
    if !properties.contains_key(key) {
        return Ok(None);
    }
    match mdbase::version(text, &mdbase::Keys::new(key)) {
        Some(version) => Ok(Some(version)),
        None => Err(reason(&format!("has a {key} that is not a version"))),
    }
}

/// `version` is the version this build writes, or the reason it is not.
fn same(version: &str) -> Result<(), String> {
    if canonical(version) == canonical(mdbase::CURRENT) {
        return Ok(());
    }
    Err(reason(&format!("is version {version}, not {}", mdbase::CURRENT)))
}

/// `0.3.0` and `0.3` name the same version: the patch of a specification version does not matter to a type file.
fn canonical(version: &str) -> &str {
    let version = version.trim();
    version.strip_suffix(".0").unwrap_or(version)
}

/// Why the settings file is not usable, as one sentence.
fn reason(what: &str) -> String {
    format!("TaskNotes: {} {what}", mdbase::CONFIG)
}

/// Why the settings file could not be read at all.
fn unreadable(error: &impl std::fmt::Display) -> String {
    format!("TaskNotes: {} could not be read: {error}", mdbase::CONFIG)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A vault folder holding `mdbase.yaml` with `text`, when there is one, and the vault opened on it.
    fn vault(text: Option<&str>) -> (tempfile::TempDir, Vault) {
        let folder = tempfile::tempdir().expect("a temporary folder");
        if let Some(text) = text {
            std::fs::write(folder.path().join(mdbase::CONFIG), text).expect("the settings file");
        }
        let vault = Vault::open(folder.path()).expect("a vault");
        (folder, vault)
    }

    fn refused(text: &str) -> String {
        let (_folder, vault) = vault(Some(text));
        read(&vault).expect_err("a refused settings file")
    }

    #[test]
    fn a_missing_settings_file_is_the_only_none() {
        let (_folder, vault) = vault(None);
        assert_eq!(read(&vault), Ok(None));
    }

    #[test]
    fn the_settings_text_comes_back_byte_for_byte() {
        let text = "spec_version: \"0.3.0\"\r\nsettings:\r\n  timezone: Europe/Berlin\r\n";
        let (_folder, vault) = vault(Some(text));
        assert_eq!(read(&vault), Ok(Some(text.to_owned())));
    }

    #[test]
    fn the_legacy_version_field_is_read_too() {
        let text = "version: 0.3\nsettings:\n  timezone: Europe/Berlin\n";
        let (_folder, vault) = vault(Some(text));
        assert_eq!(read(&vault), Ok(Some(text.to_owned())));
    }

    #[test]
    fn an_older_or_newer_version_is_refused() {
        let older = refused("version: 0.2\n");
        assert!(older.contains("not 0.3"), "{older}");
        let newer = refused("spec_version: \"0.4\"\n");
        assert!(newer.contains("not 0.3"), "{newer}");
        let no_patch = refused("version: 0.2.9\n");
        assert!(no_patch.contains("not 0.3"), "{no_patch}");
    }

    #[test]
    fn two_version_fields_that_disagree_are_refused() {
        let error = refused("spec_version: \"0.3.0\"\nversion: 0.2\n");
        assert!(error.contains("disagree"), "{error}");
    }

    #[test]
    fn a_settings_file_without_a_version_is_refused() {
        let error = refused("settings:\n  timezone: Europe/Berlin\n");
        assert!(error.contains("names no version"), "{error}");
    }

    #[test]
    fn a_version_that_is_not_a_scalar_is_refused() {
        let error = refused("spec_version:\n  major: 0\n");
        assert!(error.contains("not a version"), "{error}");
    }

    #[test]
    fn text_that_is_not_one_mapping_is_refused() {
        let sequence = refused("- mdbase\n- tasknotes\n");
        assert!(sequence.contains("not one YAML mapping"), "{sequence}");
        let two = refused("spec_version: \"0.3.0\"\n---\nversion: 0.3\n");
        assert!(two.contains("not one YAML mapping"), "{two}");
    }

    #[test]
    fn text_that_is_not_utf8_is_refused() {
        let (folder, vault) = vault(None);
        std::fs::write(folder.path().join(mdbase::CONFIG), [0xff, 0xfe, 0x00, 0x01]).expect("the settings file");
        let error = read(&vault).expect_err("a refused settings file");
        assert!(error.contains("not UTF-8"), "{error}");
    }

    #[test]
    fn a_settings_file_over_one_mebibyte_is_refused_before_it_is_read() {
        let (folder, vault) = vault(None);
        let text = vec![b'#'; MAX_BYTES as usize + 1];
        std::fs::write(folder.path().join(mdbase::CONFIG), text).expect("the settings file");
        let error = read(&vault).expect_err("a refused settings file");
        assert!(error.contains("larger than 1 MiB"), "{error}");
    }

    #[test]
    fn a_folder_named_like_the_settings_file_is_refused() {
        let (folder, vault) = vault(None);
        std::fs::create_dir(folder.path().join(mdbase::CONFIG)).expect("the folder");
        let error = read(&vault).expect_err("a refused settings file");
        assert!(error.contains("not a file"), "{error}");
    }

    #[cfg(unix)]
    #[test]
    fn a_settings_file_that_is_a_symbolic_link_is_refused() {
        let (folder, vault) = vault(None);
        let target = folder.path().join("elsewhere.yaml");
        std::fs::write(&target, "spec_version: \"0.3.0\"\n").expect("the target file");
        std::os::unix::fs::symlink(&target, folder.path().join(mdbase::CONFIG)).expect("the link");
        let error = read(&vault).expect_err("a refused settings file");
        assert!(error.contains("symbolic link"), "{error}");
    }
}
