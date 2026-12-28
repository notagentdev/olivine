//! The mdbase metadata of TaskNotes (X01–X02): the vault file `mdbase.yaml`, the version of the generated
//! metadata, its upgrade with a copy kept first, the recovery of an upgrade that stopped, and the collection
//! check with a repair the user confirms. Behaviour: `docs/features/tasks.md`, X01 and X02.
//!
//! No disk and no clock: functions take text and return plans (a list of copies and writes) that the host
//! performs; a stamp for the folder of the copies is the caller's clock.
//!
//! What this crate knows, and what it does not: `docs/features/tasks.md` names the file `mdbase.yaml` with
//! `settings.timezone` (N03), the folder `.tasknotes/migrations` for the copies an upgrade keeps, the versions
//! `0.2` and `0.3` of the generated metadata, and the collection check that wants a file-created time or an
//! explicit status. The layout inside the generated metadata and the field changes from `0.2` to `0.3` are in the
//! TaskNotes documentation (`P/integrations` §mdbase, `guides/backup-recovery` §mdbase metadata upgrades), which
//! this repository does not copy and no sample file here shows. So the version field's name is the caller's
//! ([`Keys`]), the field changes are the caller's ([`Change`]), and nothing else is written by this crate: an
//! upgrade never invents a field. YAML is read and written whole, with every key the crate does not know kept as
//! it is; text that is not one plain mapping is refused rather than rewritten.

use olivin_core::VaultPath;
use saphyr::{LoadableYamlNode, Scalar, Yaml, YamlEmitter};
use serde_json::{Map, Value, json};

/// The vault file of the settings that TaskNotes reads (N03).
pub const CONFIG: &str = "mdbase.yaml";

/// The folder of the generated metadata and the settings of the plugin.
pub const METADATA: &str = ".tasknotes";

/// The folder of the copies that an upgrade keeps (X01, X02). A folder of one upgrade is `BACKUPS/<stamp>`.
pub const BACKUPS: &str = ".tasknotes/migrations";

/// The generated metadata before the upgrade (X01).
pub const PREVIOUS: &str = "0.2";

/// The generated metadata after the upgrade (X01).
pub const CURRENT: &str = "0.3";

/// The keys of one YAML mapping, in the order of the file (see `serde_json` with `preserve_order`).
pub type Properties = Map<String, Value>;

/// The names of the fields of the generated metadata. Only the field that holds the version is certain to exist
/// (X01 names the version, not its key), so the name is the caller's; see the module documentation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    pub version: String,
}

impl Default for Keys {
    fn default() -> Self {
        Self { version: "version".into() }
    }
}

impl Keys {
    pub fn new(version: impl Into<String>) -> Self {
        Self { version: version.into() }
    }
}

/// One file as it is on disk: a path in the vault and its whole text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Document {
    pub path: VaultPath,
    pub text: String,
}

/// One operation of a plan, in order. A copy keeps the bytes of a file that a later write changes; a write
/// replaces a file with text this crate made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Step {
    Copy { from: VaultPath, to: VaultPath },
    Write { to: VaultPath, text: String },
}

/// What the host performs, in order. Empty when there is nothing to do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub steps: Vec<Step>,
}

impl Plan {
    pub fn is_empty(&self) -> bool {
        self.steps.is_empty()
    }
}

/// Why an upgrade was not planned. The host shows this and writes nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// The text is not one plain YAML mapping, so the crate would lose data by writing it back.
    NotYaml { path: VaultPath },
    /// The document has no version field at all.
    MissingVersion { path: VaultPath },
    /// The document is of a version this upgrade does not know, e.g. one made by a newer TaskNotes.
    UnknownVersion { path: VaultPath, version: String },
    /// The stamp cannot name a folder in the vault.
    InvalidStamp { stamp: String },
}

/// The mapping of `text`: the whole document of `mdbase.yaml` or of one generated metadata file. `None` when the
/// text is not exactly one YAML mapping (a sequence, a scalar, or a second document), because writing such text
/// back would not be lossless.
pub fn properties(text: &str) -> Option<Properties> {
    let mut documents = Yaml::load_from_str(text).ok()?.into_iter();
    let Some(document) = documents.next() else { return Some(Properties::new()) };
    if documents.any(|other| !matches!(other, Yaml::Value(Scalar::Null))) {
        return None;
    }
    match value(&document)? {
        Value::Object(map) => Some(map),
        Value::Null => Some(Properties::new()),
        _ => None,
    }
}

/// `properties` as YAML text with a closing newline, or `None` if the YAML emitter fails.
pub fn emit(properties: Properties) -> Option<String> {
    let text = Value::Object(properties).to_string();
    let documents = Yaml::load_from_str(&text).ok()?;
    let mut out = String::new();
    YamlEmitter::new(&mut out).dump(documents.first()?).ok()?;
    Some(format!("{}\n", out.strip_prefix("---\n").unwrap_or(&out).trim_end()))
}

/// The version of one generated metadata document (X01). The default key accepts `spec_version` and the
/// legacy `version` alias; conflicting or non-scalar aliases return `None`. Known patch-zero versions are
/// returned in their short form. Custom keys read only the named field.
pub fn version(text: &str, keys: &Keys) -> Option<String> {
    read_version(&properties(text)?, keys).ok().flatten()
}

fn canonical_version(version: &str) -> &str {
    match version {
        "0.2.0" => PREVIOUS,
        "0.3.0" => CURRENT,
        other => other,
    }
}

fn read_version(properties: &Properties, keys: &Keys) -> Result<Option<String>, String> {
    let mut found: Option<String> = None;
    let names = if keys.version == "version" { vec!["version", "spec_version"] } else { vec![keys.version.as_str()] };
    for name in names {
        if let Some(value) = properties.get(name) {
            let raw = scalar(value).ok_or_else(|| format!("invalid {name}: {value}"))?;
            let normalized = canonical_version(&raw).to_owned();
            if found.as_ref().is_some_and(|previous| previous != &normalized) {
                return Err(format!("conflicting version fields: {} and {raw}", found.as_deref().unwrap_or_default()));
            }
            found = Some(normalized);
        }
    }
    Ok(found)
}

fn set_version(properties: &mut Properties, version: &str, keys: &Keys) {
    if keys.version == "version" && properties.contains_key("spec_version") {
        properties.insert("spec_version".into(), json!(version));
        if !properties.contains_key("version") {
            return;
        }
    }
    properties.insert(keys.version.clone(), json!(version));
}

/// The setting at `path`, e.g. `["settings", "timezone"]`.
pub fn get<'a>(properties: &'a Properties, path: &[&str]) -> Option<&'a Value> {
    let mut segments = path.iter();
    let mut value = properties.get(*segments.next()?)?;
    for key in segments {
        value = value.get(*key)?;
    }
    Some(value)
}

/// Put `value` at `path`, making the mappings in between; `None` removes the field. A field that is not a mapping
/// where a mapping is needed is replaced: the value the caller gives wins over a broken one.
pub fn set(properties: &mut Properties, path: &[&str], value: Option<Value>) {
    set_in(properties, path, value);
}

fn set_in(properties: &mut Properties, path: &[&str], value: Option<Value>) {
    let Some((head, rest)) = path.split_first() else { return };
    if rest.is_empty() {
        match value {
            Some(value) => properties.insert((*head).to_owned(), value),
            None => properties.remove(*head),
        };
        return;
    }
    let field = properties.entry((*head).to_owned()).or_insert_with(|| Value::Object(Properties::new()));
    if !field.is_object() {
        *field = Value::Object(Properties::new());
    }
    if let Some(child) = field.as_object_mut() {
        set_in(child, rest, value);
    }
}

/// `mdbase.yaml`, the vault file of the settings that TaskNotes reads (N03). Every key it holds is kept, known
/// or not; this crate reads and writes `settings.timezone` and leaves the rest to the caller.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Config {
    properties: Properties,
}

impl Config {
    /// `None` when the text is not one plain mapping: the file is then never rewritten.
    pub fn parse(text: &str) -> Option<Self> {
        Some(Self { properties: properties(text)? })
    }

    /// The file as it should be written, or `None` if the YAML emitter fails.
    pub fn text(&self) -> Option<String> {
        emit(self.properties.clone())
    }

    /// The setting at `path`, e.g. `["settings", "timezone"]`.
    pub fn get(&self, path: &[&str]) -> Option<&Value> {
        get(&self.properties, path)
    }

    /// Set the setting at `path`, or remove it with `None`.
    pub fn set(&mut self, path: &[&str], value: Option<Value>) {
        set(&mut self.properties, path, value);
    }

    /// The vault time zone of the file (N03): `settings.timezone`, an IANA name. `crate::time::zone` weighs it
    /// against the user's own preference and the device.
    pub fn timezone(&self) -> Option<&str> {
        self.get(&["settings", "timezone"])?.as_str()
    }

    pub fn set_timezone(&mut self, zone: &str) {
        self.set(&["settings", "timezone"], Some(json!(zone)));
    }
}

/// One change that an upgrade makes to every generated document, given by the caller because the difference
/// between metadata `0.2` and `0.3` is documented upstream and not in this repository. `None` removes the field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub path: Vec<String>,
    pub value: Option<Value>,
}

/// Everything that an upgrade of the generated metadata touches, and the copies it keeps first (X02): the custom
/// Bases, then the notes, templates and settings, then the metadata itself.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Upgrade {
    /// The generated metadata files, in the order the host lists them.
    pub documents: Vec<Document>,
    /// The custom Bases, copied aside before anything else is updated (X02).
    pub bases: Vec<VaultPath>,
    /// Notes, templates and settings that the user chose to keep before the update (X02).
    pub backups: Vec<VaultPath>,
    /// The folder name of this upgrade inside [`BACKUPS`], e.g. `2026-12-13T101500`, from the caller's clock.
    pub stamp: String,
    /// The field changes of the upgrade, from the caller.
    pub changes: Vec<Change>,
}

/// The plan of an upgrade: a copy of every file it touches, in the order of [`Upgrade`], then the rewritten
/// metadata. Nothing is written for a document that already carries [`CURRENT`], so an upgrade that ran twice
/// does nothing the second time.
pub fn upgrade(upgrade: &Upgrade, keys: &Keys) -> Result<Plan, Refusal> {
    let mut copies: Vec<VaultPath> = upgrade.bases.iter().chain(upgrade.backups.iter()).cloned().collect();
    let mut writes: Vec<Document> = Vec::new();
    for document in &upgrade.documents {
        let mut properties =
            properties(&document.text).ok_or_else(|| Refusal::NotYaml { path: document.path.clone() })?;
        let found = read_version(&properties, keys)
            .map_err(|version| Refusal::UnknownVersion { path: document.path.clone(), version })?
            .ok_or_else(|| Refusal::MissingVersion { path: document.path.clone() })?;
        if found == CURRENT {
            continue;
        }
        if found != PREVIOUS {
            return Err(Refusal::UnknownVersion { path: document.path.clone(), version: found });
        }
        for change in &upgrade.changes {
            let path: Vec<&str> = change.path.iter().map(String::as_str).collect();
            set(&mut properties, &path, change.value.clone());
        }
        set_version(&mut properties, CURRENT, keys);
        let text = emit(properties).ok_or_else(|| Refusal::NotYaml { path: document.path.clone() })?;
        copies.push(document.path.clone());
        writes.push(Document { path: document.path.clone(), text });
    }
    let mut plan = Plan::default();
    for path in copies {
        let to =
            backup_path(&path, &upgrade.stamp).ok_or_else(|| Refusal::InvalidStamp { stamp: upgrade.stamp.clone() })?;
        plan.steps.push(Step::Copy { from: path, to });
    }
    for document in writes {
        plan.steps.push(Step::Write { to: document.path, text: document.text });
    }
    Ok(plan)
}

/// Where the copy of `path` is kept by the upgrade named `stamp`: `BACKUPS/<stamp>/<path>`. `None` when the stamp
/// cannot name a folder of the vault.
pub fn backup_path(path: &VaultPath, stamp: &str) -> Option<VaultPath> {
    if stamp.is_empty() || stamp.starts_with('.') || stamp.contains(['/', '\\']) {
        return None;
    }
    VaultPath::new(&format!("{BACKUPS}/{stamp}/{path}"))
}

/// What is left of an upgrade that stopped, judged from the files as they are now and the copies it kept.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Recovery {
    /// Every document already carries the version the upgrade writes: it either finished or never began.
    Finished,
    /// The upgrade stopped part way: writing these copies back returns every document to what it was before.
    Restore(Plan),
}

/// The recovery of an upgrade (X02). `documents` are the files the upgrade writes as they are now; `copies` are
/// the texts of [`BACKUPS`]/`<stamp>` together with the path they came from. Any document that does not carry
/// `target` means the upgrade stopped, and every copy goes back: a half-upgraded collection is not left behind.
pub fn recover(documents: &[Document], copies: &[Document], target: &str, keys: &Keys) -> Recovery {
    let stopped =
        documents.iter().any(|document| version(&document.text, keys).as_deref() != Some(canonical_version(target)));
    if !stopped {
        return Recovery::Finished;
    }
    Recovery::Restore(Plan {
        steps: copies.iter().map(|copy| Step::Write { to: copy.path.clone(), text: copy.text.clone() }).collect(),
    })
}

/// One file of the collection that a task view shows, with what the metadata says about it (X01).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    pub path: VaultPath,
    /// The file-created time, when the metadata has one.
    pub created: Option<String>,
    /// The status, when the note has one.
    pub status: Option<String>,
}

/// What the user confirms for one invalid record (X01): the creation time of the file, or a status of the
/// configured set. This crate never chooses either.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Repair {
    Created(String),
    Status(String),
}

impl Repair {
    pub fn value(&self) -> &str {
        match self {
            Self::Created(value) | Self::Status(value) => value,
        }
    }
}

/// The records the collection check reports, in the order it was given them: those with neither a file-created
/// time nor a status. A value of spaces counts as missing.
pub fn invalids(records: &[Record]) -> Vec<&Record> {
    records.iter().filter(|record| missing(&record.created) && missing(&record.status)).collect()
}

/// The repairs offered for one invalid record, in the order the check offers them: the file's creation time when
/// the host knows it, then each status of the configured set. Empty when there is nothing to offer; the user's
/// confirmation is what turns one into a [`Record`].
pub fn repairs(record: &Record, created: Option<&str>, statuses: &[&str]) -> Vec<Repair> {
    if !(missing(&record.created) && missing(&record.status)) {
        return Vec::new();
    }
    created
        .filter(|value| !value.trim().is_empty())
        .map(|value| Repair::Created(value.to_owned()))
        .into_iter()
        .chain(
            statuses
                .iter()
                .filter(|status| !status.trim().is_empty())
                .map(|status| Repair::Status((*status).to_owned())),
        )
        .collect()
}

/// The record with the confirmed repair applied. The other field is untouched.
pub fn repair(record: &Record, repair: &Repair) -> Record {
    let mut repaired = record.clone();
    match repair {
        Repair::Created(value) => repaired.created = Some(value.clone()),
        Repair::Status(value) => repaired.status = Some(value.clone()),
    }
    repaired
}

fn missing(value: &Option<String>) -> bool {
    value.as_deref().is_none_or(|text| text.trim().is_empty())
}

fn scalar(value: &Value) -> Option<String> {
    match value {
        Value::String(text) => Some(text.clone()),
        Value::Number(_) | Value::Bool(_) => Some(value.to_string()),
        _ => None,
    }
}

fn value(node: &Yaml<'_>) -> Option<Value> {
    Some(match node {
        Yaml::Value(Scalar::String(text)) => json!(text),
        Yaml::Value(Scalar::Integer(number)) => json!(number),
        Yaml::Value(Scalar::FloatingPoint(number)) if number.0.is_finite() => json!(number.0),
        Yaml::Value(Scalar::Boolean(flag)) => json!(flag),
        Yaml::Value(Scalar::Null) => Value::Null,
        Yaml::Sequence(items) => Value::Array(items.iter().map(value).collect::<Option<_>>()?),
        Yaml::Mapping(map) => Value::Object(
            map.iter().map(|(key, item)| Some((key.as_str()?.to_owned(), value(item)?))).collect::<Option<_>>()?,
        ),
        _ => return None,
    })
}

#[cfg(test)]
mod version_tests {
    use super::*;

    fn document(text: &str) -> Document {
        Document { path: VaultPath::new("metadata.yaml").unwrap(), text: text.into() }
    }

    fn plan(text: &str, keys: &Keys) -> Result<Plan, Refusal> {
        upgrade(&Upgrade { documents: vec![document(text)], stamp: "2026-01-01".into(), ..Upgrade::default() }, keys)
    }

    #[test]
    fn accepts_legacy_generated_and_agreeing_versions() {
        let keys = Keys::default();
        for (text, expected) in [
            ("version: 0.2", PREVIOUS),
            ("version: '0.2.0'", PREVIOUS),
            ("spec_version: '0.3.0'", CURRENT),
            ("version: '0.3'\nspec_version: '0.3.0'", CURRENT),
            ("version: '0.2.0'\nspec_version: '0.2'", PREVIOUS),
        ] {
            assert_eq!(version(text, &keys).as_deref(), Some(expected));
        }
        assert!(plan("spec_version: '0.3.0'\nfields: {}", &keys).unwrap().is_empty());
    }

    #[test]
    fn rejects_invalid_and_conflicting_aliases() {
        let keys = Keys::default();
        for text in [
            "version: '0.2'\nspec_version: '0.3.0'",
            "version: '0.2'\nspec_version: null",
            "version: ['0.2']",
            "spec_version: nonsense",
            "spec_version: true",
        ] {
            assert!(matches!(plan(text, &keys), Err(Refusal::UnknownVersion { .. })), "{text}");
        }
        assert!(matches!(plan("fields: {}", &keys), Err(Refusal::MissingVersion { .. })));
    }

    #[test]
    fn upgrade_round_trip_preserves_keys_and_aliases() {
        let keys = Keys::default();
        for text in [
            "version: '0.2.0'\nextra:\n  keep: yes",
            "spec_version: '0.2.0'\nextra:\n  keep: yes",
            "version: '0.2'\nspec_version: '0.2.0'\nextra:\n  keep: yes",
        ] {
            let original = properties(text).unwrap();
            let result = plan(text, &keys).unwrap();
            assert_eq!(result.steps.len(), 2);
            assert!(matches!(result.steps.first(), Some(Step::Copy { .. })));
            let Some(Step::Write { text: output, .. }) = result.steps.last() else { panic!("missing write") };
            let rewritten = properties(output).unwrap();
            assert_eq!(rewritten.get("extra"), original.get("extra"));
            for name in ["version", "spec_version"] {
                assert_eq!(rewritten.contains_key(name), original.contains_key(name));
                if original.contains_key(name) {
                    assert_eq!(rewritten.get(name), Some(&json!(CURRENT)));
                }
            }
            assert!(plan(output, &keys).unwrap().is_empty());
            assert_eq!(recover(&[document(output)], &[], "0.3.0", &keys), Recovery::Finished);
        }
    }

    #[test]
    fn custom_version_key_ignores_default_aliases() {
        let keys = Keys::new("revision");
        let text = "revision: '0.2.0'\nversion: '0.3'\nspec_version: broken\nother: value";
        assert_eq!(version(text, &keys).as_deref(), Some(PREVIOUS));
        let result = plan(text, &keys).unwrap();
        let Some(Step::Write { text: output, .. }) = result.steps.last() else { panic!("missing write") };
        let rewritten = properties(output).unwrap();
        assert_eq!(rewritten.get("revision"), Some(&json!(CURRENT)));
        assert_eq!(rewritten.get("version"), Some(&json!("0.3")));
        assert_eq!(rewritten.get("spec_version"), Some(&json!("broken")));
    }
}
