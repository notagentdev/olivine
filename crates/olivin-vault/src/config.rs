//! What a vault keeps about itself, in `<vault>/.olivin/config.json`.

use olivin_core::VaultPath;
use serde_json::{Map, Value, json};

use crate::error::VaultError;
use crate::vault::{Vault, atomic_write};

#[derive(Clone, Debug, Default, PartialEq)]
pub enum AttachmentPlace {
    #[default]
    VaultRoot,
    Folder(VaultPath),
    SameFolder,
    Subfolder(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub enum NewNotePlace {
    #[default]
    VaultRoot,
    SameFolder,
    Folder(VaultPath),
}

#[derive(Clone, Debug, PartialEq)]
pub struct DailyNotes {
    pub format: String,
    pub folder: Option<VaultPath>,
    pub template: Option<VaultPath>,
    pub open_at_start: bool,
}

impl Default for DailyNotes {
    fn default() -> Self {
        Self { format: "YYYY-MM-DD".into(), folder: None, template: None, open_at_start: false }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct UniqueNotes {
    pub format: String,
    pub folder: Option<VaultPath>,
    pub template: Option<VaultPath>,
}

impl Default for UniqueNotes {
    fn default() -> Self {
        Self { format: "YYYYMMDDHHmm".into(), folder: None, template: None }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Templates {
    pub folder: Option<VaultPath>,
    pub date_format: String,
    pub time_format: String,
}

impl Default for Templates {
    fn default() -> Self {
        Self { folder: None, date_format: "YYYY-MM-DD".into(), time_format: "HH:mm".into() }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Recovery {
    pub on: bool,
    pub every_minutes: u32,
    pub keep_days: u32,
}

impl Default for Recovery {
    fn default() -> Self {
        Self { on: true, every_minutes: 5, keep_days: 7 }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct GitSync {
    /// Whether this vault uses Git at all.
    pub on: bool,
    pub auto_minutes: u32,
    pub pull_on_open: bool,
    /// Whether init, update and commit and sync go through the submodules too.
    pub submodules: bool,
    pub message: String,
}

impl Default for GitSync {
    fn default() -> Self {
        Self {
            on: false,
            auto_minutes: 0,
            pull_on_open: false,
            submodules: false,
            message: "Notes {{date}} {{time}}".into(),
        }
    }
}

/// The settings of one vault. Keys this version does not know are kept in `rest`
/// and written back by `save`, so a newer version's settings survive.
#[derive(Clone, Debug, Default)]
pub struct VaultConfig {
    pub attachments: AttachmentPlace,
    pub new_notes: NewNotePlace,
    pub daily: DailyNotes,
    pub templates: Templates,
    pub recovery: Recovery,
    pub git: GitSync,
    pub unique: UniqueNotes,
    /// Folders and files the user keeps out of search, suggestions and the graph: paths from the vault root.
    pub excluded: Vec<String>,
    rest: Value,
}

impl PartialEq for VaultConfig {
    fn eq(&self, other: &Self) -> bool {
        self.attachments == other.attachments
            && self.new_notes == other.new_notes
            && self.daily == other.daily
            && self.templates == other.templates
            && self.recovery == other.recovery
            && self.git == other.git
            && self.unique == other.unique
            && self.excluded == other.excluded
    }
}

impl VaultConfig {
    /// Reads the file. A missing or broken file, or a broken value in it, is the
    /// default for what is missing or broken.
    pub fn load(vault: &Vault) -> Self {
        Self::read(vault).ok().flatten().unwrap_or_default()
    }

    /// Reads the file: `None` when there is none or it is empty, an error when it is no JSON object.
    pub fn read(vault: &Vault) -> Result<Option<Self>, VaultError> {
        let bytes = match std::fs::read(file(vault)) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        if bytes.trim_ascii().is_empty() {
            return Ok(None);
        }
        match serde_json::from_slice::<Value>(&bytes) {
            Ok(json) if json.is_object() => Ok(Some(Self::from_json(json))),
            _ => Err(std::io::Error::other(".olivin/config.json is not valid JSON").into()),
        }
    }

    fn from_json(json: Value) -> Self {
        let section = |name: &str| json.get(name).cloned().unwrap_or_default();
        let (attachments, new_notes, daily, templates) =
            (section("attachments"), section("new_notes"), section("daily"), section("templates"));
        let (recovery, unique, git) = (section("recovery"), section("unique"), section("git"));
        let default = Self::default();
        Self {
            attachments: place(&attachments, "vault", &["folder", "same-folder", "subfolder"])
                .and_then(|place| match place {
                    "folder" => path(&attachments, "folder").map(AttachmentPlace::Folder),
                    "same-folder" => Some(AttachmentPlace::SameFolder),
                    "subfolder" => text(&attachments, "folder").map(AttachmentPlace::Subfolder),
                    _ => Some(AttachmentPlace::VaultRoot),
                })
                .unwrap_or(default.attachments),
            new_notes: place(&new_notes, "vault", &["same-folder", "folder"])
                .and_then(|place| match place {
                    "folder" => path(&new_notes, "folder").map(NewNotePlace::Folder),
                    "same-folder" => Some(NewNotePlace::SameFolder),
                    _ => Some(NewNotePlace::VaultRoot),
                })
                .unwrap_or(default.new_notes),
            daily: DailyNotes {
                format: text(&daily, "format").unwrap_or(default.daily.format),
                folder: path(&daily, "folder"),
                template: path(&daily, "template"),
                open_at_start: daily.get("open_at_start").and_then(Value::as_bool).unwrap_or_default(),
            },
            templates: Templates {
                folder: path(&templates, "folder"),
                date_format: text(&templates, "date_format").unwrap_or(default.templates.date_format),
                time_format: text(&templates, "time_format").unwrap_or(default.templates.time_format),
            },
            recovery: Recovery {
                on: recovery.get("on").and_then(Value::as_bool).unwrap_or(default.recovery.on),
                every_minutes: positive(&recovery, "every_minutes").unwrap_or(default.recovery.every_minutes),
                keep_days: positive(&recovery, "keep_days").unwrap_or(default.recovery.keep_days),
            },
            git: GitSync {
                on: git.get("on").and_then(Value::as_bool).unwrap_or(default.git.on),
                auto_minutes: number(&git, "auto_minutes").unwrap_or(default.git.auto_minutes),
                pull_on_open: git.get("pull_on_open").and_then(Value::as_bool).unwrap_or_default(),
                submodules: git.get("submodules").and_then(Value::as_bool).unwrap_or_default(),
                message: text(&git, "message").unwrap_or(default.git.message),
            },
            unique: UniqueNotes {
                format: text(&unique, "format").unwrap_or(default.unique.format),
                folder: path(&unique, "folder"),
                template: path(&unique, "template"),
            },
            excluded: excluded(&json),
            rest: json,
        }
    }

    /// Writes the file whole (creating `.olivin/`), with the unknown keys it was read with.
    pub fn save(&self, vault: &Vault) -> Result<(), VaultError> {
        write(&self.to_json(), vault)
    }

    /// Writes only what differs from `before` into the file as it is now, and gives the result: Git or a sync service
    /// may have brought other settings since `before` was read. A broken file is not written over.
    pub fn save_changes(&self, before: &Self, vault: &Vault) -> Result<Self, VaultError> {
        let (old, new) = (before.to_json(), self.to_json());
        let mut json = Self::read(vault)?.map_or_else(|| old.clone(), |config| config.to_json());
        for name in old.keys().chain(new.keys()) {
            match (old.get(name), new.get(name), json.get_mut(name)) {
                (Some(Value::Object(old)), Some(Value::Object(new)), Some(Value::Object(json))) => {
                    for key in old.keys().chain(new.keys()) {
                        put_change(old, new, json, key);
                    }
                }
                _ => put_change(&old, &new, &mut json, name),
            }
        }
        write(&json, vault)?;
        Ok(Self::from_json(Value::Object(json)))
    }

    /// The file: what this struct knows, and the unknown keys it was read with.
    fn to_json(&self) -> Map<String, Value> {
        let mut json = self.rest.as_object().cloned().unwrap_or_default();
        let mut set = |section: &str, values: Vec<(&str, Option<Value>)>| {
            let mut object = json.get(section).and_then(Value::as_object).cloned().unwrap_or_default();
            for (key, value) in values {
                match value {
                    Some(value) => object.insert(key.into(), value),
                    None => object.remove(key),
                };
            }
            json.insert(section.into(), Value::Object(object));
        };
        let (place, folder) = match &self.attachments {
            AttachmentPlace::VaultRoot => ("vault", None),
            AttachmentPlace::Folder(folder) => ("folder", Some(json!(folder.as_str()))),
            AttachmentPlace::SameFolder => ("same-folder", None),
            AttachmentPlace::Subfolder(name) => ("subfolder", Some(json!(name))),
        };
        set("attachments", vec![("place", Some(json!(place))), ("folder", folder)]);
        let (place, folder) = match &self.new_notes {
            NewNotePlace::VaultRoot => ("vault", None),
            NewNotePlace::SameFolder => ("same-folder", None),
            NewNotePlace::Folder(folder) => ("folder", Some(json!(folder.as_str()))),
        };
        set("new_notes", vec![("place", Some(json!(place))), ("folder", folder)]);
        let optional = |path: &Option<VaultPath>| path.as_ref().map(|path| json!(path.as_str()));
        set(
            "daily",
            vec![
                ("format", Some(json!(self.daily.format))),
                ("folder", optional(&self.daily.folder)),
                ("template", optional(&self.daily.template)),
                ("open_at_start", Some(json!(self.daily.open_at_start))),
            ],
        );
        set(
            "templates",
            vec![
                ("folder", optional(&self.templates.folder)),
                ("date_format", Some(json!(self.templates.date_format))),
                ("time_format", Some(json!(self.templates.time_format))),
            ],
        );
        set(
            "recovery",
            vec![
                ("on", Some(json!(self.recovery.on))),
                ("every_minutes", Some(json!(self.recovery.every_minutes))),
                ("keep_days", Some(json!(self.recovery.keep_days))),
            ],
        );
        set(
            "git",
            vec![
                ("on", Some(json!(self.git.on))),
                ("auto_minutes", Some(json!(self.git.auto_minutes))),
                ("pull_on_open", Some(json!(self.git.pull_on_open))),
                ("submodules", Some(json!(self.git.submodules))),
                ("message", Some(json!(self.git.message))),
            ],
        );
        set(
            "unique",
            vec![
                ("format", Some(json!(self.unique.format))),
                ("folder", optional(&self.unique.folder)),
                ("template", optional(&self.unique.template)),
            ],
        );
        if self.excluded.is_empty() {
            json.remove("excluded");
        } else {
            json.insert("excluded".into(), json!(self.excluded));
        }
        json
    }

    /// Whether `path` is one of the entries of `excluded` or lies below one.
    pub fn is_excluded(&self, path: &VaultPath) -> bool {
        let path = path.as_str().to_lowercase();
        self.excluded.iter().any(|entry| {
            let entry = entry.to_lowercase();
            path.strip_prefix(entry.as_str()).is_some_and(|below| below.starts_with('/') || below.is_empty())
        })
    }
}

/// Gives `json` the value `key` has in `new`, or takes it away, when it is another one than in `old`.
fn put_change(old: &Map<String, Value>, new: &Map<String, Value>, json: &mut Map<String, Value>, key: &str) {
    match new.get(key) {
        now if now == old.get(key) => {}
        Some(value) => {
            json.insert(key.to_owned(), value.clone());
        }
        None => {
            json.remove(key);
        }
    }
}

fn write(json: &Map<String, Value>, vault: &Vault) -> Result<(), VaultError> {
    let bytes = serde_json::to_vec_pretty(json).map_err(std::io::Error::other)?;
    Ok(atomic_write(&file(vault), &bytes)?)
}

fn file(vault: &Vault) -> std::path::PathBuf {
    vault.root().join(".olivin").join("config.json")
}

/// The entries of `excluded`: `/` separators, nothing at the ends, no empty entry, no repeat.
fn excluded(json: &Value) -> Vec<String> {
    let Some(entries) = json.get("excluded").and_then(Value::as_array) else {
        return Vec::new();
    };
    let mut out: Vec<String> = Vec::new();
    for entry in entries.iter().filter_map(Value::as_str) {
        let entry = entry.replace('\\', "/");
        let entry = entry.trim_matches(|c: char| c == '/' || c.is_whitespace());
        if !entry.is_empty() && !out.iter().any(|kept| kept == entry) {
            out.push(entry.to_string());
        }
    }
    out
}

fn number(section: &Value, key: &str) -> Option<u32> {
    section.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok())
}

fn positive(section: &Value, key: &str) -> Option<u32> {
    section.get(key).and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0)
}

fn text(section: &Value, key: &str) -> Option<String> {
    section.get(key).and_then(Value::as_str).filter(|text| !text.is_empty()).map(str::to_string)
}

fn path(section: &Value, key: &str) -> Option<VaultPath> {
    text(section, key).and_then(|text| VaultPath::new(&text))
}

/// The `place` of a section if it is `default` (also when missing) or one of `others`.
fn place<'a>(section: &'a Value, default: &'a str, others: &[&str]) -> Option<&'a str> {
    match section.get("place") {
        None => Some(default),
        Some(value) => value.as_str().filter(|place| *place == default || others.contains(place)),
    }
}
