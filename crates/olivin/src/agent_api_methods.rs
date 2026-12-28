//! The 34 host methods of the agent API, and their shared path, text and access rules.
//! Contract: `docs/contracts.md`, "olivin (the app): the host of the agent API".

use std::collections::{BTreeMap, BTreeSet, HashMap};

use gpui::{App, Context, Window};
use olivin_agent_api::{API_VERSION, ApiError, Call, Decision, ErrorCode};
use olivin_bases::Files as _;
use olivin_bases::expr::Value as BaseValue;
use olivin_bases::model::BaseFile;
use olivin_bases::query;
use olivin_canvas::CanvasDoc;
use olivin_core::{Edit, FileKind, NodeKind, VaultPath};
use olivin_index::{GraphOptions, SearchOptions, SearchResult, Stop};
use olivin_markdown::{PropertyValue, Style};
use olivin_ui::{theme_catalog, theme_mode};
use olivin_vault::{Entry, VaultError};
use serde_json::{Map, Number, Value, json};

use super::agent_api::tab_kind_name;
use super::{Tab, TabKind, Target, Workspace, base_records, base_tab, below};
use crate::session::name_is_free;
use crate::settings_view::SettingsEvent;
use crate::{Change, SessionError, commands, keys, settings};

const DEFAULT_SEARCH_LIMIT: usize = 50;
const DEFAULT_FILE_LIMIT: usize = 20;

fn not_found(what: impl std::fmt::Display) -> ApiError {
    ApiError::new(ErrorCode::NotFound, format!("{what} not found"))
}

fn hidden_or_denied(call: &Call, method: &str, path: &str) -> ApiError {
    if call.may_read(path) {
        call.refusal(method, Some(path))
    } else {
        ApiError::new(ErrorCode::PermissionDenied, "a file is not open to this profile")
    }
}

fn req_path(call: &Call, name: &str) -> Result<VaultPath, ApiError> {
    let raw =
        call.text(name).ok_or_else(|| ApiError::new(ErrorCode::InvalidParams, format!("missing param: {name}")))?;
    VaultPath::new(raw).ok_or_else(|| ApiError::new(ErrorCode::InvalidParams, format!("invalid vault path: {raw}")))
}

fn req_text<'a>(call: &'a Call, name: &str) -> Result<&'a str, ApiError> {
    call.text(name).ok_or_else(|| ApiError::new(ErrorCode::InvalidParams, format!("missing param: {name}")))
}

fn opt_limit(call: &Call, default: usize) -> Result<usize, ApiError> {
    let Some(raw) = call.integer("limit") else {
        return Ok(default);
    };
    if raw < 0 {
        return Err(ApiError::new(ErrorCode::InvalidParams, "limit must not be negative"));
    }
    Ok(usize::try_from(raw).unwrap_or(usize::MAX))
}

fn entry_kind(entry: &Entry) -> &'static str {
    if entry.is_dir {
        return "folder";
    }
    if base_tab::is_base(&entry.path) {
        return "base";
    }
    match entry.path.kind() {
        FileKind::Note => "note",
        FileKind::Canvas => "canvas",
        FileKind::Other => "file",
    }
}

fn node_kind_name(kind: NodeKind) -> &'static str {
    match kind {
        NodeKind::Note => "note",
        NodeKind::Canvas => "canvas",
        NodeKind::Attachment => "attachment",
        NodeKind::Unresolved => "unresolved",
        NodeKind::Tag => "tag",
    }
}

fn moved_below(path: &VaultPath, from: &VaultPath, to: &VaultPath) -> VaultPath {
    let rest = path.as_str().strip_prefix(from.as_str()).unwrap_or_default();
    VaultPath::new(&format!("{}{rest}", to.as_str())).unwrap_or_else(|| to.clone())
}

fn apply_edit(text: &str, edit: &Edit) -> Result<String, ApiError> {
    let before =
        text.get(..edit.range.start).ok_or_else(|| ApiError::new(ErrorCode::Failed, "edit range out of bounds"))?;
    let after =
        text.get(edit.range.end..).ok_or_else(|| ApiError::new(ErrorCode::Failed, "edit range out of bounds"))?;
    let mut out = String::with_capacity(before.len() + edit.text.len() + after.len());
    out.push_str(before);
    out.push_str(&edit.text);
    out.push_str(after);
    Ok(out)
}

fn number_to_json(n: f64) -> Value {
    if !n.is_finite() {
        return Value::String(n.to_string());
    }
    if n == 0.0 {
        return Value::Number(Number::from(0));
    }
    if n.fract() == 0.0 && n >= i64::MIN as f64 && n <= i64::MAX as f64 {
        return Value::Number(Number::from(n as i64));
    }
    Number::from_f64(n).map_or_else(|| Value::String(n.to_string()), Value::Number)
}

fn property_to_json(value: PropertyValue) -> Value {
    match value {
        PropertyValue::Text(s) | PropertyValue::Date(s) | PropertyValue::DateTime(s) | PropertyValue::Other(s) => {
            Value::String(s)
        }
        PropertyValue::Number(n) => number_to_json(n),
        PropertyValue::Checkbox(b) => Value::Bool(b),
        PropertyValue::List(items) => Value::Array(items.into_iter().map(Value::String).collect()),
    }
}

fn json_to_property(value: &Value) -> Result<PropertyValue, ApiError> {
    match value {
        Value::String(s) => Ok(PropertyValue::Text(s.clone())),
        Value::Bool(b) => Ok(PropertyValue::Checkbox(*b)),
        Value::Number(n) => n
            .as_f64()
            .filter(|f| f.is_finite())
            .map(PropertyValue::Number)
            .ok_or_else(|| ApiError::new(ErrorCode::InvalidParams, "property number must be finite")),
        Value::Array(items) => {
            let mut texts = Vec::with_capacity(items.len());
            for item in items {
                let Some(text) = item.as_str() else {
                    return Err(ApiError::new(
                        ErrorCode::InvalidParams,
                        "property list value must contain only strings",
                    ));
                };
                texts.push(text.to_owned());
            }
            Ok(PropertyValue::List(texts))
        }
        Value::Null | Value::Object(_) => Err(ApiError::new(
            ErrorCode::InvalidParams,
            "property value must be text, number, boolean or a list of texts",
        )),
    }
}

fn base_value_to_json(value: &BaseValue) -> Value {
    match value {
        BaseValue::Null => Value::Null,
        BaseValue::Bool(b) => Value::Bool(*b),
        BaseValue::Number(n) => number_to_json(*n),
        BaseValue::Text(s) | BaseValue::Html(s) | BaseValue::Image(s) | BaseValue::Icon(s) | BaseValue::Error(s) => {
            Value::String(s.clone())
        }
        BaseValue::Date(_) | BaseValue::Duration(_) | BaseValue::Link(_) | BaseValue::Regex(_) => {
            Value::String(value.display())
        }
        BaseValue::List(items) => Value::Array(items.iter().map(base_value_to_json).collect()),
        BaseValue::Object(entries) => {
            let mut map = Map::new();
            for (k, v) in entries.iter() {
                map.insert(k.clone(), base_value_to_json(v));
            }
            Value::Object(map)
        }
        BaseValue::File(path) => Value::String(path.as_str().to_owned()),
        BaseValue::Url(url) => Value::String(url.address.clone()),
    }
}

fn prepend_text(current: &str, prefix: &str, is_note: bool) -> String {
    if is_note
        && let Some(run) = olivin_markdown::styles(current)
            .into_iter()
            .find(|run| run.style == Style::FrontMatter && run.range.start == 0)
        && let Some(front) = current.get(..run.range.end)
    {
        let tail = current.get(run.range.end..).unwrap_or_default();
        if let Some(body) = tail.strip_prefix("\r\n") {
            return format!("{front}\r\n{prefix}{body}");
        }
        if let Some(body) = tail.strip_prefix('\n') {
            return format!("{front}\n{prefix}{body}");
        }
        return format!("{front}\n{prefix}{tail}");
    }
    format!("{prefix}{current}")
}

fn settings_values_match(written: &Value, read_back: &Value) -> bool {
    match (written, read_back) {
        (Value::Number(a), Value::Number(b)) => a.as_f64() == b.as_f64(),
        _ => written == read_back,
    }
}

fn session_err(error: SessionError) -> ApiError {
    match error {
        SessionError::Vault(VaultError::AlreadyExists(path)) => {
            ApiError::new(ErrorCode::Exists, format!("{path} already exists"))
        }
        other => ApiError::new(ErrorCode::Failed, other.to_string()),
    }
}

impl Workspace {
    pub(super) fn exact_entry(&self, path: &VaultPath) -> Option<&Entry> {
        let entries = self.session.entries();
        let index = entries.binary_search_by(|entry| entry.path.as_str().cmp(path.as_str())).ok()?;
        entries.get(index)
    }

    fn exact_file(&self, path: &VaultPath) -> Result<&Entry, ApiError> {
        self.exact_entry(path).filter(|entry| !entry.is_dir).ok_or_else(|| not_found(path))
    }

    fn exact_dir(&self, path: &VaultPath) -> Result<&Entry, ApiError> {
        self.exact_entry(path).filter(|entry| entry.is_dir).ok_or_else(|| not_found(path))
    }

    fn exact_parent_exists(&self, path: &VaultPath) -> Result<(), ApiError> {
        match path.parent() {
            None => Ok(()),
            Some(parent) => self.exact_dir(&parent).map(|_| ()),
        }
    }

    fn require_read(&self, call: &Call, path: &VaultPath) -> Result<(), ApiError> {
        if call.may_read(path.as_str()) { Ok(()) } else { Err(call.refusal("files.read", Some(path.as_str()))) }
    }

    fn require_write(&self, call: &Call, path: &VaultPath) -> Result<(), ApiError> {
        if call.decide("files.write", Some(path.as_str())) == Decision::Allow {
            Ok(())
        } else {
            Err(call.refusal("files.write", Some(path.as_str())))
        }
    }

    /// Reads the current text of an existing file and whether it has unsaved changes.
    fn current_file_text(&self, path: &VaultPath, cx: &App) -> Result<(String, bool), ApiError> {
        let target = Target::File(path.clone());
        if let Some(index) = self.index_of(&target)
            && let Some(tab) = self.tabs.get(index)
            && let Some(document) = tab.document(cx)
        {
            let text = document.map_err(|error| ApiError::new(ErrorCode::Failed, error))?;
            return Ok((text, tab.save.dirty));
        }
        if let Some(memory) = self.note_memory(path, cx) {
            return Ok((memory.to_owned(), true));
        }
        let text =
            self.session.vault().read(path).map_err(|error| ApiError::new(ErrorCode::Failed, error.to_string()))?;
        Ok((text, false))
    }

    /// Writes `new_text` to an existing file, keeping any open tab in sync and saving it.
    fn save_current_text(&mut self, path: &VaultPath, new_text: &str, cx: &mut Context<Self>) -> Result<(), ApiError> {
        let target = Target::File(path.clone());
        if let Some(index) = self.index_of(&target)
            && let Some(tab) = self.tabs.get(index)
        {
            match &tab.kind {
                TabKind::Note(_) | TabKind::Canvas(_) | TabKind::Base(_) => {
                    match &tab.kind {
                        TabKind::Canvas(_) => {
                            CanvasDoc::from_json(new_text)
                                .map_err(|error| ApiError::new(ErrorCode::Failed, error.to_string()))?;
                        }
                        TabKind::Base(_) => {
                            super::base_tab::parse(new_text)
                                .map_err(|error| ApiError::new(ErrorCode::Failed, error))?;
                        }
                        _ => {}
                    }
                    let result = self
                        .write_tab(path, tab.save.base.as_deref(), new_text, cx)
                        .map_err(|error| ApiError::new(ErrorCode::Failed, format!("cannot save {path}: {error}")))?;
                    self.discard_passage(path, cx);
                    self.reload(index, path, new_text, cx);
                    self.update_save_state(&target, |save| save.saved(true));
                    self.saved_document(path.clone(), new_text.to_owned(), result, cx);
                    return Ok(());
                }
                TabKind::Kanban(view) => {
                    let view = view.clone();
                    let change = self.session.save_file(path, new_text).map_err(session_err)?;
                    self.wrote_file(path, new_text, cx);
                    self.set_save_base(&target, new_text);
                    self.update_save_state(&target, |save| save.saved(true));
                    self.reload_kanban(&view, path, new_text, cx);
                    self.changed(change, cx);
                    self.emit_file_event("file.changed", path);
                    return Ok(());
                }
                TabKind::File(_) => {
                    let change = self.session.save_file(path, new_text).map_err(session_err)?;
                    self.wrote_file(path, new_text, cx);
                    self.reload_file_tabs(path, cx);
                    self.changed(change, cx);
                    self.emit_file_event("file.changed", path);
                    return Ok(());
                }
                TabKind::Graph(_)
                | TabKind::Web(_)
                | TabKind::Widget(_)
                | TabKind::Terminal(_)
                | TabKind::Agent(_)
                | TabKind::Tasks(_)
                | TabKind::Git(_)
                | TabKind::Panel(_)
                | TabKind::Empty
                | TabKind::Parked => {}
            }
        }
        let change = self.session.save_file(path, new_text).map_err(session_err)?;
        self.wrote_file(path, new_text, cx);
        self.discard_passage(path, cx);
        self.changed(change, cx);
        self.emit_file_event("file.changed", path);
        Ok(())
    }

    pub(crate) fn current_settings(&self, cx: &App) -> settings::Settings {
        let mut current = self.settings.as_ref().map(|(_, s)| s.clone()).unwrap_or_default();
        current.theme = theme_mode(cx);
        current.accent = olivin_ui::accent(cx);
        current.link_format = self.link_format;
        current.update_links = self.session.update_links();
        current.use_wikilinks = self.use_wikilinks;
        current.font_size = self.font_size;
        current.interface_font.clone_from(&self.interface_font);
        current.text_font.clone_from(&self.text_font);
        current.monospace_font.clone_from(&self.monospace_font);
        current.all_file_types = self.session.all_file_types;
        current.properties_hidden = self.properties_hidden;
        current.strict_line_breaks = self.strict_line_breaks;
        current.convert_pasted_html = self.convert_pasted_html;
        current.vim_keys = self.vim_keys;
        current.indent_visual_width = self.indent_visual_width;
        current.inline_title = self.inline_title;
        current.editor_mode = self.editor_mode;
        current.set_editor_options(self.editor_options);
        current.sidebar_width = self.sidebar_width;
        current.links_width = self.links_width;
        current.right_tab = self.right_tab;
        current.hotkeys = keys::hotkeys(cx).clone();
        current
    }

    fn tab_json(&self, group_pos: usize, local_index: usize, tab_index: usize, tab: &Tab, cx: &App) -> Value {
        let url = match &tab.kind {
            TabKind::Web(web) => Some(web.page.read(cx).address().to_owned()),
            TabKind::Parked => match &tab.target {
                Target::Web(address) => Some(address.clone()),
                _ => None,
            },
            _ => None,
        };
        json!({
            "group": group_pos,
            "index": local_index,
            "kind": tab_kind_name(tab),
            "path": tab.path().map(VaultPath::as_str),
            "url": url,
            "title": tab.title(),
            "active": self.active == Some(tab_index),
            "pinned": tab.pinned,
            "unsaved": tab.save.dirty,
        })
    }

    // -------------------------------------------------------------------------
    // The 34 methods
    // -------------------------------------------------------------------------

    pub(super) fn api_app_info(&self) -> Result<Value, ApiError> {
        let vault = self.session.vault();
        Ok(json!({
            "name": "Olivine",
            "version": env!("CARGO_PKG_VERSION"),
            "api": API_VERSION,
            "vault": {
                "name": vault.name(),
                "root": olivin_core::plain_path(vault.root()).to_string_lossy(),
            },
        }))
    }

    pub(super) fn api_commands_list(&self, cx: &App) -> Result<Value, ApiError> {
        let hotkeys = keys::hotkeys(cx);
        let list: Vec<Value> = commands::all()
            .iter()
            .map(|command| {
                json!({
                    "id": command.id,
                    "title": command.title,
                    "key": commands::key_of(command, hotkeys),
                })
            })
            .collect();
        Ok(Value::Array(list))
    }

    pub(super) fn api_commands_run(
        &mut self,
        call: &Call,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, ApiError> {
        let id = req_text(call, "id")?;
        if commands::find(id).is_none() {
            return Err(not_found(id));
        }
        self.run_command(id, window, cx);
        Ok(json!({}))
    }

    pub(super) fn api_files_list(&self, call: &Call) -> Result<Value, ApiError> {
        let folder = match call.text("folder") {
            Some(raw) => {
                let path = VaultPath::new(raw)
                    .ok_or_else(|| ApiError::new(ErrorCode::InvalidParams, format!("invalid vault path: {raw}")))?;
                self.exact_dir(&path)?;
                Some(path)
            }
            None => None,
        };
        let ext = call.text("ext");
        let recursive = call.flag("recursive");
        let prefix = folder.as_ref().map(|f| format!("{}/", f.as_str()));

        let mut items = Vec::new();
        for entry in self.session.entries() {
            let in_scope = match (&folder, &prefix) {
                (Some(folder), Some(prefix)) => {
                    if recursive {
                        entry.path.as_str().starts_with(prefix.as_str())
                    } else {
                        entry.path.parent().as_ref() == Some(folder)
                    }
                }
                _ => recursive || entry.path.parent().is_none(),
            };
            if !in_scope || !call.may_read(entry.path.as_str()) {
                continue;
            }
            if let Some(ext) = ext
                && (entry.is_dir || !entry.path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)))
            {
                continue;
            }
            items.push(json!({
                "path": entry.path.as_str(),
                "kind": entry_kind(entry),
            }));
        }
        Ok(Value::Array(items))
    }

    pub(super) fn api_files_read(&self, call: &Call, cx: &App) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        self.exact_file(&path)?;
        let (text, unsaved) = self.current_file_text(&path, cx)?;
        Ok(json!({
            "path": path.as_str(),
            "text": text,
            "unsaved": unsaved,
        }))
    }

    pub(super) fn api_files_create(
        &mut self,
        call: &Call,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        let text = call.text("text").unwrap_or("");
        let open = call.flag("open");
        if open && call.decide("workspace.open", Some(path.as_str())) != Decision::Allow {
            return Err(call.refusal("workspace.open", Some(path.as_str())));
        }
        self.exact_parent_exists(&path)?;
        if self.exact_entry(&path).is_some() {
            return Err(ApiError::new(ErrorCode::Exists, format!("{path} already exists")));
        }
        let change = self.session.create_new(&path, text).map_err(session_err)?;
        self.wrote_file(&path, text, cx);
        self.changed(change, cx);
        self.emit_file_event("file.created", &path);
        if open {
            self.open_path(&path, window, cx);
        }
        Ok(json!({ "path": path.as_str() }))
    }

    pub(super) fn api_files_write(&mut self, call: &Call, cx: &mut Context<Self>) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        let text = req_text(call, "text")?;
        let force = call.flag("force");
        self.exact_file(&path)?;
        let target = Target::File(path.clone());
        let open_dirty = self.tabs.iter().any(|tab| !tab.parked() && tab.target == target && tab.save.dirty);
        let pending_dirty = self.open_editor(&path).is_none() && self.note_memory(&path, cx).is_some();
        if (open_dirty || pending_dirty) && !force {
            return Err(ApiError::new(ErrorCode::Conflict, format!("{path} has unsaved changes")));
        }
        self.save_current_text(&path, text, cx)?;
        Ok(json!({ "path": path.as_str() }))
    }

    pub(super) fn api_files_append(&mut self, call: &Call, cx: &mut Context<Self>) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        let text = req_text(call, "text")?;
        self.exact_file(&path)?;
        let (mut current, _) = self.current_file_text(&path, cx)?;
        if !current.is_empty() && !current.ends_with('\n') {
            current.push('\n');
        }
        current.push_str(text);
        self.save_current_text(&path, &current, cx)?;
        Ok(json!({ "path": path.as_str() }))
    }

    pub(super) fn api_files_prepend(&mut self, call: &Call, cx: &mut Context<Self>) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        let text = req_text(call, "text")?;
        self.exact_file(&path)?;
        let (current, _) = self.current_file_text(&path, cx)?;
        let updated = prepend_text(&current, text, path.kind() == FileKind::Note);
        self.save_current_text(&path, &updated, cx)?;
        Ok(json!({ "path": path.as_str() }))
    }

    pub(super) fn api_files_patch(&mut self, call: &Call, cx: &mut Context<Self>) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        let old = req_text(call, "old")?;
        let new = req_text(call, "new")?;
        let all = call.flag("all");
        if old.is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidParams, "old must not be empty"));
        }
        self.exact_file(&path)?;
        let (current, _) = self.current_file_text(&path, cx)?;
        let count = current.matches(old).count();
        if count == 0 {
            return Err(ApiError::new(ErrorCode::NotFound, format!("text not found in {path}")));
        }
        if count > 1 && !all {
            return Err(ApiError::new(ErrorCode::Failed, format!("text matched {count} times in {path}")));
        }
        let updated = if all { current.replace(old, new) } else { current.replacen(old, new, 1) };
        let replaced = if all { count } else { 1 };
        self.save_current_text(&path, &updated, cx)?;
        Ok(json!({ "path": path.as_str(), "replaced": replaced }))
    }

    pub(super) fn api_files_move(&mut self, call: &Call, cx: &mut Context<Self>) -> Result<Value, ApiError> {
        let from = req_path(call, "from")?;
        let to = req_path(call, "to")?;
        let from_is_dir = self.exact_entry(&from).ok_or_else(|| not_found(&from))?.is_dir;
        self.exact_parent_exists(&to)?;
        if self.exact_entry(&to).is_some() || to.to_fs(self.session.vault().root()).try_exists().unwrap_or(false) {
            return Err(ApiError::new(ErrorCode::Exists, format!("{to} already exists")));
        }
        if !name_is_free(to.file_name()) {
            return Err(ApiError::new(ErrorCode::Failed, format!("invalid target name: {}", to.file_name())));
        }
        if from_is_dir && to.as_str().starts_with(&format!("{}/", from.as_str())) {
            return Err(ApiError::new(ErrorCode::Failed, format!("{to} is inside {from}")));
        }
        if from_is_dir {
            for entry in self.session.entries() {
                if !entry.is_dir && below(&entry.path, &from) {
                    if call.decide("files.move", Some(entry.path.as_str())) != Decision::Allow {
                        return Err(hidden_or_denied(call, "files.move", entry.path.as_str()));
                    }
                    let dest = moved_below(&entry.path, &from, &to);
                    if call.decide("files.move", Some(dest.as_str())) != Decision::Allow {
                        return Err(if call.may_read(entry.path.as_str()) && call.may_read(dest.as_str()) {
                            call.refusal("files.move", Some(dest.as_str()))
                        } else {
                            ApiError::new(ErrorCode::PermissionDenied, "a file is not open to this profile")
                        });
                    }
                }
            }
        }
        self.relocate_result(&from, &to, "move", cx).map_err(|msg| ApiError::new(ErrorCode::Failed, msg))?;
        Ok(json!({ "path": to.as_str() }))
    }

    pub(super) fn api_files_delete(
        &mut self,
        call: &Call,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        let is_dir = self.exact_entry(&path).ok_or_else(|| not_found(&path))?.is_dir;
        if is_dir {
            for entry in self.session.entries() {
                if !entry.is_dir
                    && below(&entry.path, &path)
                    && call.decide("files.delete", Some(entry.path.as_str())) != Decision::Allow
                {
                    return Err(hidden_or_denied(call, "files.delete", entry.path.as_str()));
                }
            }
        }
        let trash = self.deleted_files();
        self.delete_with_result(&path, trash, window, cx).map_err(|msg| ApiError::new(ErrorCode::Failed, msg))?;
        Ok(json!({}))
    }

    pub(super) fn api_folders_create(&mut self, call: &Call, cx: &mut Context<Self>) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        self.exact_parent_exists(&path)?;
        if self.exact_entry(&path).is_some() || path.to_fs(self.session.vault().root()).try_exists().unwrap_or(false) {
            return Err(ApiError::new(ErrorCode::Exists, format!("{path} already exists")));
        }
        let name = path.file_name();
        if name != name.trim() {
            return Err(ApiError::new(ErrorCode::Failed, format!("invalid folder name: {name}")));
        }
        let parent = path.parent();
        let created = self.session.create_folder(parent.as_ref(), name).map_err(session_err)?;
        self.changed(Change { entries: true, graph: false, paths: vec![created.clone()] }, cx);
        self.emit_file_event("file.created", &created);
        Ok(json!({ "path": created.as_str() }))
    }

    /// Searches off the main thread, so a slow regular expression comes to its end.
    pub(super) fn api_search_query(&self, call: Call, cx: &mut Context<Self>) {
        let read = |call: &Call| {
            let limit = opt_limit(call, DEFAULT_SEARCH_LIMIT)?;
            Ok((req_text(call, "query")?.to_owned(), limit))
        };
        let (query, limit) = match read(&call) {
            Ok(read) => read,
            Err(error) => return call.reply(Err(error)),
        };
        let index = self.session.matching_index();
        cx.spawn(async move |_, cx| {
            let search = async move {
                index.search_until(&query, SearchOptions::default(), usize::MAX, &Stop::default()).results
            };
            let found = cx.background_executor().spawn(search).await;
            let answer = Self::search_answer(&call, found, limit);
            call.reply(Ok(answer));
        })
        .detach();
    }

    fn search_answer(call: &Call, found: Vec<SearchResult>, limit: usize) -> Value {
        let results = found
            .into_iter()
            .filter(|res| call.may_read(res.path.as_str()))
            .take(limit)
            .map(|res| {
                let lines: Vec<Value> = res
                    .lines
                    .into_iter()
                    .map(|hit| json!({ "line": u64::from(hit.line) + 1, "text": hit.text }))
                    .collect();
                json!({
                    "path": res.path.as_str(),
                    "count": res.count,
                    "name_match": res.name_match,
                    "lines": lines,
                })
            })
            .collect();
        Value::Array(results)
    }

    pub(super) fn api_search_files(&self, call: &Call) -> Result<Value, ApiError> {
        let query = req_text(call, "query")?;
        let limit = opt_limit(call, DEFAULT_FILE_LIMIT)?;
        let scan_limit = self.session.file_paths().len().max(limit);
        let results: Vec<Value> = self
            .session
            .find_files(query, scan_limit)
            .into_iter()
            .filter(|found| call.may_read(found.path.as_str()))
            .take(limit)
            .map(|found| json!({ "path": found.path.as_str() }))
            .collect();
        Ok(Value::Array(results))
    }

    pub(super) fn api_links_outgoing(&self, call: &Call) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        self.require_read(call, &path)?;
        self.exact_file(&path)?;
        let index = self.session.index();
        let links: Vec<Value> = index
            .links(&path)
            .iter()
            .map(|link| {
                let resolved = index
                    .resolve(&link.target, &path)
                    .filter(|target| call.may_read(target.as_str()))
                    .map(VaultPath::as_str);
                json!({
                    "target": link.target,
                    "heading": link.heading,
                    "path": resolved,
                })
            })
            .collect();
        Ok(Value::Array(links))
    }

    pub(super) fn api_links_backlinks(&self, call: &Call) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        self.require_read(call, &path)?;
        self.exact_file(&path)?;
        let backlinks: Vec<Value> = self
            .session
            .index()
            .backlinks(&path)
            .into_iter()
            .filter(|from| call.may_read(from.as_str()))
            .map(|from| json!({ "path": from.as_str() }))
            .collect();
        Ok(Value::Array(backlinks))
    }

    pub(super) fn api_links_unresolved(&self, call: &Call) -> Result<Value, ApiError> {
        let index = self.session.index();
        let mut grouped: BTreeMap<String, (String, BTreeSet<String>)> = BTreeMap::new();
        for entry in self.session.entries() {
            if entry.is_dir || entry.path.kind() != FileKind::Note || !call.may_read(entry.path.as_str()) {
                continue;
            }
            for link in index.links(&entry.path) {
                let target = link.target.trim();
                if target.is_empty() {
                    continue;
                }
                if index.resolve(target, &entry.path).is_none() {
                    let key = target.to_lowercase();
                    let bucket = grouped.entry(key).or_insert_with(|| (target.to_owned(), BTreeSet::new()));
                    bucket.1.insert(entry.path.as_str().to_owned());
                }
            }
        }
        let list: Vec<Value> = grouped
            .into_values()
            .map(|(target, from)| json!({ "target": target, "from": from.into_iter().collect::<Vec<_>>() }))
            .collect();
        Ok(Value::Array(list))
    }

    pub(super) fn api_tags_list(&self, call: &Call) -> Result<Value, ApiError> {
        let index = self.session.index();
        let mut tags = Vec::new();
        for tag in index.tags() {
            let notes = index.tagged(&tag.tag).into_iter().filter(|path| call.may_read(path.as_str())).count();
            if notes > 0 {
                tags.push(json!({ "tag": tag.tag, "notes": notes }));
            }
        }
        Ok(Value::Array(tags))
    }

    pub(super) fn api_tags_files(&self, call: &Call) -> Result<Value, ApiError> {
        let tag = req_text(call, "tag")?;
        let files: Vec<Value> = self
            .session
            .index()
            .tagged(tag)
            .into_iter()
            .filter(|path| call.may_read(path.as_str()))
            .map(|path| json!({ "path": path.as_str() }))
            .collect();
        Ok(Value::Array(files))
    }

    pub(super) fn api_properties_read(&self, call: &Call, cx: &App) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        self.require_read(call, &path)?;
        self.exact_file(&path)?;
        let (text, _) = self.current_file_text(&path, cx)?;
        let props: Vec<Value> = olivin_markdown::properties(&text)
            .into_iter()
            .map(|prop| json!({ "key": prop.key, "value": property_to_json(prop.value) }))
            .collect();
        Ok(Value::Array(props))
    }

    pub(super) fn api_properties_set(&mut self, call: &Call, cx: &mut Context<Self>) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        let name = req_text(call, "name")?;
        let raw_value =
            call.json("value").ok_or_else(|| ApiError::new(ErrorCode::InvalidParams, "missing param: value"))?;
        if name.trim().is_empty() {
            return Err(ApiError::new(ErrorCode::InvalidParams, "property name must not be empty"));
        }
        let prop_value = json_to_property(raw_value)?;
        self.require_write(call, &path)?;
        self.exact_file(&path)?;
        let (current, _) = self.current_file_text(&path, cx)?;
        let edit = olivin_markdown::set_property(&current, name, &prop_value);
        let updated = apply_edit(&current, &edit)?;
        self.save_current_text(&path, &updated, cx)?;
        Ok(json!({}))
    }

    pub(super) fn api_properties_remove(&mut self, call: &Call, cx: &mut Context<Self>) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        let name = req_text(call, "name")?;
        self.require_write(call, &path)?;
        self.exact_file(&path)?;
        let (current, _) = self.current_file_text(&path, cx)?;
        let edit = olivin_markdown::remove_property(&current, name)
            .ok_or_else(|| ApiError::new(ErrorCode::NotFound, format!("property {name} not found in {path}")))?;
        let updated = apply_edit(&current, &edit)?;
        self.save_current_text(&path, &updated, cx)?;
        Ok(json!({}))
    }

    pub(super) fn api_outline_read(&self, call: &Call, cx: &App) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        self.require_read(call, &path)?;
        self.exact_file(&path)?;
        let (text, unsaved) = self.current_file_text(&path, cx)?;
        let parsed_headings;
        let headings = if unsaved && path.kind() == FileKind::Note {
            parsed_headings = olivin_markdown::parse(&text).headings;
            parsed_headings.as_slice()
        } else {
            self.session.index().headings(&path)
        };
        let list: Vec<Value> = headings
            .iter()
            .map(|heading| {
                let line =
                    text.get(..heading.offset).map_or(1, |prefix| prefix.bytes().filter(|&b| b == b'\n').count() + 1);
                json!({
                    "level": heading.level,
                    "text": heading.text,
                    "line": line,
                })
            })
            .collect();
        Ok(Value::Array(list))
    }

    pub(super) fn api_graph_read(&self, call: &Call) -> Result<Value, ApiError> {
        let graph = self.session.index().graph(&GraphOptions::default());
        let allowed: Vec<bool> = graph
            .nodes
            .iter()
            .map(|node| match node.kind {
                NodeKind::Note | NodeKind::Canvas | NodeKind::Attachment => call.may_read(&node.id),
                NodeKind::Unresolved | NodeKind::Tag => true,
            })
            .collect();

        let mut degrees: HashMap<usize, u32> = HashMap::new();
        let mut kept_edges: Vec<(usize, usize)> = Vec::new();
        for edge in &graph.edges {
            let source = edge.source as usize;
            let target = edge.target as usize;
            if allowed.get(source).copied().unwrap_or(false) && allowed.get(target).copied().unwrap_or(false) {
                kept_edges.push((source, target));
                *degrees.entry(source).or_insert(0) += 1;
                *degrees.entry(target).or_insert(0) += 1;
            }
        }

        let mut nodes = Vec::new();
        let mut node_ids: HashMap<usize, &str> = HashMap::new();
        for (index, node) in graph.nodes.iter().enumerate() {
            if !allowed.get(index).copied().unwrap_or(false) {
                continue;
            }
            let degree = degrees.get(&index).copied().unwrap_or(0);
            if matches!(node.kind, NodeKind::Unresolved | NodeKind::Tag) && degree == 0 {
                continue;
            }
            node_ids.insert(index, node.id.as_str());
            nodes.push(json!({
                "id": node.id,
                "kind": node_kind_name(node.kind),
                "degree": degree,
            }));
        }

        let edges: Vec<Value> = kept_edges
            .into_iter()
            .filter_map(|(source, target)| {
                let a = node_ids.get(&source)?;
                let b = node_ids.get(&target)?;
                Some(json!([*a, *b]))
            })
            .collect();

        Ok(json!({
            "nodes": nodes,
            "edges": edges,
        }))
    }

    pub(super) fn api_bases_views(&self, call: &Call, cx: &App) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        self.require_read(call, &path)?;
        self.exact_file(&path)?;
        let (text, _) = self.current_file_text(&path, cx)?;
        let base = BaseFile::parse(&text).map_err(|error| ApiError::new(ErrorCode::Failed, error.to_string()))?;
        let views: Vec<Value> = base
            .views
            .iter()
            .map(|view| {
                json!({
                    "name": view.name,
                    "layout": view.kind.as_deref().unwrap_or("table"),
                })
            })
            .collect();
        Ok(Value::Array(views))
    }

    pub(super) fn api_bases_query(&self, call: &Call, cx: &App) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        self.require_read(call, &path)?;
        self.exact_file(&path)?;
        let (text, _) = self.current_file_text(&path, cx)?;
        let base = BaseFile::parse(&text).map_err(|error| ApiError::new(ErrorCode::Failed, error.to_string()))?;
        let view = match call.text("view") {
            Some(name) => {
                base.views.iter().find(|view| view.name.as_deref() == Some(name)).ok_or_else(|| not_found(name))?
            }
            None => base.views.first().ok_or_else(|| ApiError::new(ErrorCode::NotFound, "base has no views"))?,
        };
        let records = base_records::filtered_records(
            self.session.vault().root(),
            self.session.file_paths(),
            self.session.link_snapshot(),
            |file| self.note_memory(file, cx).map(str::to_owned),
            |candidate| call.may_read(candidate),
        );
        let result = query::run(&base, view, &[], &records, records.get(&path), olivin_vault::now(), "");
        let columns: Vec<Value> = result
            .columns
            .iter()
            .filter(|column| column.shown)
            .map(|column| Value::String(column.name.clone()))
            .collect();
        let rows: Vec<Value> = result
            .groups
            .iter()
            .flat_map(|group| &group.rows)
            .filter(|row| call.may_read(row.path.as_str()))
            .map(|row| {
                let values: Vec<Value> = row.cells.iter().map(base_value_to_json).collect();
                json!({
                    "path": row.path.as_str(),
                    "values": values,
                })
            })
            .collect();
        Ok(json!({
            "view": view.name,
            "columns": columns,
            "rows": rows,
        }))
    }

    pub(super) fn api_workspace_tabs(&self, call: &Call, cx: &App) -> Result<Value, ApiError> {
        let mut list = Vec::new();
        for (group_pos, group_id) in self.groups.ids().into_iter().enumerate() {
            for (local_index, tab_index) in self.tab_indexes(group_id).enumerate() {
                let Some(tab) = self.tabs.get(tab_index) else { continue };
                if let Some(path) = tab.path()
                    && !call.may_read(path.as_str())
                {
                    continue;
                }
                list.push(self.tab_json(group_pos, local_index, tab_index, tab, cx));
            }
        }
        Ok(Value::Array(list))
    }

    pub(super) fn api_workspace_active(&self, call: &Call, cx: &App) -> Result<Value, ApiError> {
        let Some(index) = self.active else { return Ok(Value::Null) };
        let Some(tab) = self.tabs.get(index) else { return Ok(Value::Null) };
        if let Some(path) = tab.path()
            && !call.may_read(path.as_str())
        {
            return Ok(json!({ "kind": tab_kind_name(tab) }));
        }
        let group_pos = self.groups.position(tab.group).unwrap_or(0);
        let local_index = self.tab_indexes(tab.group).position(|candidate| candidate == index).unwrap_or(0);
        let mut obj = self.tab_json(group_pos, local_index, index, tab, cx);
        if let TabKind::Note(editor) = &tab.kind
            && let Some(map) = obj.as_object_mut()
        {
            let editor = editor.read(cx);
            let cursor = editor.cursor();
            let sel = editor.selection();
            let sel_text = editor.text().get(sel.clone()).unwrap_or_default();
            map.insert("cursor".to_owned(), json!(cursor));
            map.insert(
                "selection".to_owned(),
                json!({
                    "start": sel.start,
                    "end": sel.end,
                    "text": sel_text,
                }),
            );
        }
        Ok(obj)
    }

    pub(super) fn api_workspace_open(
        &mut self,
        call: &Call,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, ApiError> {
        let path = req_path(call, "path")?;
        self.require_read(call, &path)?;
        self.exact_file(&path)?;
        if call.flag("new_tab") && self.tab_of(&Target::File(path.clone())).is_none() {
            self.new_tab(self.groups.focused(), window, cx);
        }
        self.open_path(&path, window, cx);
        Ok(json!({}))
    }

    pub(super) fn api_editor_insert(&mut self, call: &Call, cx: &mut Context<Self>) -> Result<Value, ApiError> {
        let text = req_text(call, "text")?;
        let Some(index) = self.active else {
            return Err(ApiError::new(ErrorCode::Failed, "no note is active"));
        };
        let Some(Tab { target: Target::File(path), kind: TabKind::Note(editor), .. }) = self.tabs.get(index) else {
            return Err(ApiError::new(ErrorCode::Failed, "active tab is not a note"));
        };
        let path = path.clone();
        let editor = editor.clone();
        if call.decide("files.write", Some(path.as_str())) != Decision::Allow {
            return Err(hidden_or_denied(call, "files.write", path.as_str()));
        }
        let before = editor.read(cx).text().to_owned();
        editor.update(cx, |editor, cx| editor.insert(text, cx));
        if editor.read(cx).text() != before {
            self.note_changed_before_event(index, &editor, cx);
        }
        Ok(json!({ "path": path.as_str() }))
    }

    pub(super) fn api_web_open(
        &mut self,
        call: &Call,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, ApiError> {
        let url = req_text(call, "url")?;
        if !self.web_links_enabled() {
            return Err(ApiError::new(
                ErrorCode::Failed,
                "web pages in the app are off (the setting web_viewer_links)",
            ));
        }
        if !self.open_web_link(url, window, cx) {
            return Err(ApiError::new(ErrorCode::Failed, format!("not an http or https address: {url}")));
        }
        Ok(json!({}))
    }

    pub(super) fn api_settings_get(&self, cx: &App) -> Result<Value, ApiError> {
        let mut settings = settings::to_json(&self.current_settings(cx));
        // An agent must not see which agents may start, nor turn one on (`agent_window.rs`).
        if let Some(map) = settings.as_object_mut() {
            map.remove(settings::AGENT_WINDOW);
        }
        Ok(settings)
    }

    pub(super) fn api_settings_set(
        &mut self,
        call: &Call,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<Value, ApiError> {
        let key = req_text(call, "key")?;
        let value =
            call.json("value").ok_or_else(|| ApiError::new(ErrorCode::InvalidParams, "missing param: value"))?;
        let mut obj = settings::to_json(&self.current_settings(cx));
        let Some(map) = obj.as_object_mut() else {
            return Err(ApiError::new(ErrorCode::Failed, "settings is not an object"));
        };
        if key == settings::AGENT_WINDOW || (key != "ribbon_hidden" && !map.contains_key(key)) {
            return Err(ApiError::new(ErrorCode::NotFound, format!("unknown setting: {key}")));
        }
        map.insert(key.to_owned(), value.clone());
        let next = settings::from_json(&obj, theme_catalog(cx));
        let roundtrip = settings::to_json(&next);
        // These settings use the file loader's fallback or bounds even when changed by the API.
        let valid = match key {
            "link_format" => value.is_string(),
            "window_frame" => value.is_string(),
            "properties_in_document" => value.is_string(),
            "font_size" => value.is_i64() || value.is_u64(),
            "indent_visual_width" => value.is_i64() || value.is_u64(),
            // Every supplied name must survive cleaning; the file orders them canonically.
            "ribbon_hidden" => value.as_array().is_some_and(|names| names.len() == next.ribbon_hidden.len()),
            _ => roundtrip.get(key).is_some_and(|kept| settings_values_match(value, kept)),
        };
        if !valid {
            return Err(ApiError::new(ErrorCode::InvalidParams, format!("invalid value for setting {key}")));
        }
        let event = match key {
            "theme" => SettingsEvent::Theme(next.theme),
            "editor_mode" => SettingsEvent::EditorMode(next.editor_mode),
            "deleted_files" => SettingsEvent::DeletedFiles(next.deleted_files),
            "mentions_in_note" => SettingsEvent::MentionsInNote(next.mentions_in_note),
            "page_preview" => SettingsEvent::PagePreview(next.page_preview),
            "load_web_pictures" => SettingsEvent::LoadWebPictures(next.load_web_pictures),
            "web_viewer_links" => SettingsEvent::WebViewerLinks(next.web_viewer_links),
            "web_history" => SettingsEvent::WebHistory(next.web_history),
            "web_history_clear_end" => SettingsEvent::WebHistoryAtEnd(next.web_history_clear_end),
            "web_save_pictures" => SettingsEvent::WebSavePictures(next.web_save_pictures),
            "web_save_folder" => SettingsEvent::WebSaveFolder(next.web_save_folder.clone()),
            "web_adblock" => SettingsEvent::WebAdblock(next.web_adblock),
            "web_adblock_lists" => SettingsEvent::WebAdblockLists(next.web_adblock_lists.clone()),
            "web_adblock_rules" => SettingsEvent::WebAdblockRules(next.web_adblock_rules.clone()),
            "web_adblock_allowed" => SettingsEvent::WebAdblockAllowed(next.web_adblock_allowed.clone()),
            "hotkeys" => SettingsEvent::Hotkeys(next.hotkeys),
            "readable_line_length"
            | "line_numbers"
            | "indentation_guides"
            | "pair_brackets"
            | "pair_markdown"
            | "fold_headings"
            | "fold_indent"
            | "smart_lists"
            | "indent_with_tabs" => SettingsEvent::EditorOptions(next.editor_options()),
            "confirm_delete" => SettingsEvent::ConfirmDelete(next.confirm_delete),
            "tab_header" => SettingsEvent::TabHeader(next.tab_header),
            "ribbon" => SettingsEvent::Ribbon(next.ribbon),
            "translucent_window" => SettingsEvent::TranslucentWindow(next.translucent_window),
            "startup_notice" => SettingsEvent::StartupNotice(next.startup_notice),
            "max_background_widgets" => SettingsEvent::MaxBackgroundWidgets(next.max_background_widgets),
            "mode_in_status" => SettingsEvent::ModeInStatus(next.mode_in_status),
            "inline_title" => SettingsEvent::InlineTitle(next.inline_title),
            "focus_new_tabs" => SettingsEvent::FocusNewTabs(next.focus_new_tabs),
            "ribbon_hidden" => {
                if let Some((_, settings)) = &mut self.settings {
                    settings.ribbon_hidden = next.ribbon_hidden;
                }
                self.save_settings(cx);
                cx.notify();
                return Ok(json!({}));
            }
            "link_format" => SettingsEvent::LinkFormat(next.link_format),
            "window_frame" => SettingsEvent::WindowFrame(next.window_frame),
            "update_links" => SettingsEvent::UpdateLinks(next.update_links),
            "use_wikilinks" => SettingsEvent::UseWikilinks(next.use_wikilinks),
            "font_size" => SettingsEvent::FontSize(next.font_size),
            "interface_font" => SettingsEvent::InterfaceFont(next.interface_font),
            "text_font" => SettingsEvent::TextFont(next.text_font),
            "monospace_font" => SettingsEvent::MonospaceFont(next.monospace_font),
            "all_file_types" => SettingsEvent::AllFileTypes(next.all_file_types),
            "properties_in_document" => SettingsEvent::PropertiesHidden(next.properties_hidden),
            "strict_line_breaks" => SettingsEvent::StrictLineBreaks(next.strict_line_breaks),
            "convert_pasted_html" => SettingsEvent::ConvertPastedHtml(next.convert_pasted_html),
            "vim_keys" => SettingsEvent::VimKeys(next.vim_keys),
            "indent_visual_width" => SettingsEvent::IndentVisualWidth(next.indent_visual_width),
            "accent" => SettingsEvent::Accent(next.accent),
            _ => return Err(ApiError::new(ErrorCode::Failed, format!("setting {key} cannot be changed"))),
        };
        self.settings_event(&event, window, cx);
        Ok(json!({}))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_tests::path;

    #[test]
    fn nested_base_values_keep_types_and_use_the_url_not_its_label() {
        let url = olivin_bases::expr::UrlValue {
            address: "https://example.org".into(),
            display: Some(BaseValue::Text("label".into()).into()),
        };
        let values = BaseValue::list([
            BaseValue::Bool(true),
            BaseValue::File(path("京都.md")),
            BaseValue::Url(url),
            BaseValue::Number(-0.),
            BaseValue::Number(1.25),
            BaseValue::Number(f64::INFINITY),
        ]);
        let object = BaseValue::Object(vec![("values".into(), values)].into());
        assert_eq!(
            base_value_to_json(&object),
            json!({"values": [true, "京都.md", "https://example.org", 0, 1.25, "inf"]})
        );
    }

    #[test]
    fn property_lists_round_trip_empty_and_repeated_unicode_strings() {
        let values = json!(["", "東京", "東京"]);
        assert_eq!(property_to_json(json_to_property(&values).unwrap()), values);
    }

    #[test]
    fn graph_nodes_distinguish_tags_from_attachments() {
        assert_eq!(node_kind_name(NodeKind::Tag), "tag");
        assert_eq!(node_kind_name(NodeKind::Attachment), "attachment");
    }

    #[test]
    fn prepend_keeps_front_matter_on_its_own_lines() {
        for (tail, expected) in [("\r\nBody", "\r\nIntro\nBody"), ("", "\nIntro\n")] {
            let front = "---\r\na: 1\r\n---";
            assert_eq!(prepend_text(&format!("{front}{tail}"), "Intro\n", true), format!("{front}{expected}"));
        }
    }

    #[test]
    fn session_errors_distinguish_collisions_from_other_failures() {
        assert_eq!(session_err(VaultError::AlreadyExists(path("a.md")).into()).code, ErrorCode::Exists);
        assert_eq!(session_err(std::io::Error::other("no space").into()).code, ErrorCode::Failed);
    }
}
