//! Fetch and reconcile off the UI thread. Local writes are committed together after the requests; what the server
//! accepted is remembered also when they are not.
use super::super::TabWrite;
use super::{Workspace, index};
use chrono::Utc;
use gpui::{Context, Entity, EventEmitter, Focusable, KeyDownEvent, Window, div, prelude::*, px};
use olivin_core::VaultPath;
use olivin_editor::Editor;
use olivin_tasks::{
    TaskNote,
    caldav::{self, Action, Item, Link, State},
    notes,
};
use olivin_vault::{Trash, Vault, VaultError};
use reqwest::{Client, Method, RequestBuilder, Response, Url, header};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeMap, BTreeSet},
    time::Duration,
};

#[derive(Clone, PartialEq)]
struct Account {
    url: Url,
    user: String,
}

impl Account {
    fn new(url: &str, user: &str) -> Result<Self, String> {
        let invalid = "Set a CalDAV user and HTTPS calendar collection in Task notes";
        let mut url = Url::parse(url).map_err(|_| invalid)?;
        if user.is_empty()
            || user.contains(':')
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
            || !(url.scheme() == "https" || url.scheme() == "http" && url.host_str() == Some("localhost"))
        {
            return Err(invalid.into());
        }
        if !url.path().ends_with('/') {
            url.path_segments_mut().map_err(|_| invalid)?.push("");
        }
        Ok(Self { url, user: user.into() })
    }

    fn entry(&self) -> Result<keyring::Entry, String> {
        let account = format!("{}@{}", self.user, self.url.host_str().ok_or("Missing CalDAV host")?);
        keyring::Entry::new("olivin-caldav", &account).map_err(|_| "Credential store unavailable".into())
    }

    // Both REPORT and the vault state file contain untrusted hrefs.
    fn member(&self, href: &str) -> Result<Url, String> {
        let invalid = "Invalid CalDAV resource URL";
        let url = self.url.join(href).map_err(|_| invalid)?;
        let name = url.as_str().strip_prefix(self.url.as_str()).ok_or(invalid)?;
        if name.is_empty()
            || name.contains(['/', '?', '#'])
            || ["%2f", "%5c"].iter().any(|s| name.to_ascii_lowercase().contains(s))
        {
            return Err(invalid.into());
        }
        Ok(url)
    }
}

struct Dav<'a> {
    account: &'a Account,
    password: &'a str,
    client: Client,
}

/// Why one step of a sync failed. `item`: only that item is concerned, the sync goes on with the others.
struct Failure {
    item: bool,
    message: String,
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self { item: false, message }
    }
}

impl From<&str> for Failure {
    fn from(message: &str) -> Self {
        message.to_owned().into()
    }
}

impl From<Failure> for String {
    fn from(failure: Failure) -> Self {
        failure.message
    }
}

async fn send(request: RequestBuilder) -> Result<Response, Failure> {
    let response = request.send().await.map_err(|_| "CalDAV network error")?;
    let status = response.status();
    if !status.is_success() {
        // The server refused this request for its item, not for the login, the connection or its load.
        let item = status.is_client_error() && !matches!(status.as_u16(), 401 | 403 | 407 | 408 | 429);
        return Err(Failure { item, message: format!("CalDAV HTTP {status}") });
    }
    Ok(response)
}

impl Dav<'_> {
    fn request(&self, method: Method, url: Url) -> RequestBuilder {
        self.client.request(method, url).basic_auth(&self.account.user, Some(self.password))
    }

    async fn listing(&self) -> Result<BTreeMap<String, Item>, String> {
        let method = Method::from_bytes(b"REPORT").map_err(|_| "Invalid method")?;
        let mut response = send(
            self.request(method, self.account.url.clone())
                .header("Depth", "1")
                .header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
                .body(caldav::QUERY),
        )
        .await?;
        if response.status().as_u16() != 207 {
            return Err(format!("Unexpected CalDAV HTTP {}", response.status()));
        }
        let mut bytes = vec![];
        while let Some(chunk) = response.chunk().await.map_err(|_| "Could not read CalDAV response")? {
            if bytes.len() + chunk.len() > 16 * 1024 * 1024 {
                return Err("CalDAV response too large".into());
            }
            bytes.extend_from_slice(&chunk);
        }
        let mut items = BTreeMap::new();
        for (href, item) in caldav::report(std::str::from_utf8(&bytes).map_err(|_| "Invalid CalDAV encoding")?)? {
            let url = self.account.member(&href)?;
            if items.insert(url.path().to_owned(), item).is_some() {
                return Err("Duplicate CalDAV resource".into());
            }
        }
        Ok(items)
    }

    async fn push(
        &self,
        previous: Option<&Link>,
        old: Option<&Item>,
        fields: &str,
    ) -> Result<(String, String), Failure> {
        let uid = format!("{:032x}@olivin", fastrand::u128(..));
        let url = self.account.member(&previous.map_or_else(|| format!("{uid}.ics"), |l| l.href.clone()))?;
        let body = caldav::calendar(&uid, old.map(|item| item.data.as_str()), fields, Utc::now());
        let put = self
            .request(Method::PUT, url.clone())
            .header(header::CONTENT_TYPE, "text/calendar; charset=utf-8")
            .body(body);
        let mut result = send(match previous {
            Some(link) => put.header(header::IF_MATCH, &link.etag),
            None => put.header(header::IF_NONE_MATCH, "*"),
        })
        .await?;
        if !result.headers().contains_key(header::ETAG) {
            result = send(self.request(Method::HEAD, url.clone())).await?;
        }
        let etag = result.headers().get(header::ETAG).and_then(|v| v.to_str().ok()).ok_or("Missing CalDAV ETag")?;
        Ok((url.path().to_owned(), etag.into()))
    }
}

#[derive(Serialize, Deserialize)]
struct File {
    collection: String,
    user: String,
    notes: State,
}

struct Write {
    path: VaultPath,
    before: Option<String>,
    after: String,
}

/// The result of the requests of one sync.
struct Synced {
    /// The note writes and the whole new state, committed together.
    writes: Vec<Write>,
    /// The state with only what the server accepted (pushes, deletes), for when `writes` are not committed.
    accepted: Option<Write>,
    /// One line per item that was left as it is.
    skipped: Vec<String>,
    /// What ended the requests early.
    error: Option<String>,
}

impl Synced {
    /// Commits `writes`; when that fails, or the sync failed or was `refused`, only `accepted`.
    fn finish(&self, vault: &Vault, refused: Option<String>) -> Result<(), String> {
        let Some(error) = self.error.clone().or(refused).or_else(|| commit(vault, &self.writes).err()) else {
            return Ok(());
        };
        if let Some(state) = &self.accepted {
            commit(vault, std::slice::from_ref(state)).map_err(|e| format!("{error}; {e}"))?;
        }
        Err(error)
    }

    /// The report line of the skipped items, after `line`.
    fn report(&self, line: String) -> String {
        if self.skipped.is_empty() { line } else { format!("{line}; skipped {}", self.skipped.join("; ")) }
    }
}

fn existing(vault: &Vault, path: &VaultPath) -> Result<Option<String>, String> {
    match vault.read(path) {
        Ok(text) => Ok(Some(text)),
        Err(VaultError::Io(e)) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(_) => Err(format!("Cannot read {path}")),
    }
}

fn commit(vault: &Vault, writes: &[Write]) -> Result<(), String> {
    for (i, w) in writes.iter().enumerate() {
        let result = match &w.before {
            Some(before) => vault.replace(&w.path, before, &w.after),
            None => vault.create_new(&w.path, &w.after),
        };
        if result.is_err() {
            let mut failed = false;
            for previous in writes.iter().take(i).rev() {
                failed |= match &previous.before {
                    Some(before) => vault.replace(&previous.path, &previous.after, before).is_err(),
                    None => {
                        vault.read(&previous.path).ok().as_ref() != Some(&previous.after)
                            || vault.delete_as(&previous.path, Trash::Permanent).is_err()
                    }
                };
            }
            return Err(if failed {
                "CalDAV save and rollback failed".into()
            } else {
                format!("Cannot save {}", w.path)
            });
        }
    }
    Ok(())
}

struct Sync {
    account: Account,
    vault: Vault,
    notes: BTreeMap<VaultPath, TaskNote>,
    identifier: notes::Identifier,
    fields: notes::FieldMap,
    folder: Option<VaultPath>,
    zone: chrono_tz::Tz,
}

fn hash(task: &TaskNote) -> Result<String, String> {
    use std::fmt::Write as _;
    let mut hash = String::with_capacity(64);
    for byte in Sha256::digest(caldav::fields(task)?) {
        let _ = write!(hash, "{byte:02x}");
    }
    Ok(hash)
}

impl Sync {
    fn identify(&self, task: &mut TaskNote) {
        match &self.identifier {
            notes::Identifier::Tag(tag) => {
                if !task.tags.contains(tag) {
                    task.tags.push(tag.clone());
                }
            }
            notes::Identifier::Property { key, value } => {
                task.extra.insert(key.clone(), value.clone().into());
            }
        }
    }

    fn new_path(&self, title: &str, writes: &[Write]) -> Result<VaultPath, String> {
        let title = title.replace(|c: char| c.is_control() || r#"/\:*?"<>|"#.contains(c), "-");
        let stem = title.trim_matches([' ', '.']);
        let stem = if stem.is_empty() { "Task" } else { stem };
        for i in 0..=u32::MAX {
            let name = if i == 0 { format!("{stem}.md") } else { format!("{stem} {i}.md") };
            let path = self
                .folder
                .as_ref()
                .map_or_else(|| VaultPath::new(&name), |folder| folder.join(&name))
                .ok_or("Invalid task path")?;
            if !writes.iter().any(|w| w.path == path)
                && !path.to_fs(self.vault.root()).try_exists().map_err(|_| "Cannot check task path")?
            {
                return Ok(path);
            }
        }
        Err("Cannot choose task path".into())
    }

    fn stage(
        &self,
        writes: &mut Vec<Write>,
        path: Option<&VaultPath>,
        task: &TaskNote,
        copy: Option<&VaultPath>,
    ) -> Result<VaultPath, String> {
        let target = match path {
            Some(p) => p.clone(),
            None => self.new_path(&task.title, writes)?,
        };
        let source = path.or(copy);
        let mut text = match source {
            Some(p) => self.vault.read(p).map_err(|_| "Cannot read task note")?,
            None => "---\n---\n".into(),
        };
        let before = path.map(|_| text.clone());
        let range = index::front(&text).ok_or("Task note changed")?;
        let original = text.get(range.clone()).ok_or("Task note changed")?;
        if let Some(p) = source {
            let mut current = notes::read(original, &self.fields);
            if current.title.is_empty() {
                current.title = p.stem().into();
            }
            if Some(&current) != self.notes.get(p) {
                return Err("Task note changed; retry sync".into());
            }
        }
        let yaml = notes::write_named(task, &target, &self.fields, original);
        if !self.identifier.matches(&yaml)? {
            return Err("Cannot encode task note".into());
        }
        text.replace_range(range, &yaml);
        writes.push(Write { path: target.clone(), before, after: text });
        Ok(target)
    }

    /// Whether `task` at `to` is the synced note of `link`, that was at `from`: its fields are the synced ones, or
    /// they are apart from a title that came from the file name.
    fn same(from: &VaultPath, link: &Link, to: &VaultPath, task: &TaskNote) -> bool {
        let synced = |t: &TaskNote| hash(t).is_ok_and(|h| h == link.hash);
        synced(task) || task.title == to.stem() && synced(&TaskNote { title: from.stem().into(), ..task.clone() })
    }

    async fn act(
        &self,
        action: Action,
        dav: &Dav<'_>,
        remote: &BTreeMap<String, Item>,
        state: &mut State,
        accepted: &mut State,
        writes: &mut Vec<Write>,
    ) -> Result<(), Failure> {
        let note = |p: &VaultPath| self.notes.get(p).cloned().ok_or("Missing task note");
        // An item the server holds that cannot be read concerns that item only.
        let read = |data: &str, task| {
            caldav::read(data, task, self.zone).map_err(|message| Failure { item: true, message: message.into() })
        };
        match action {
            Action::Pull { href, path, conflict } => {
                let item = remote.get(&href).ok_or("Missing CalDAV item")?;
                let mut task = path.as_ref().map(note).transpose()?.unwrap_or_default();
                if conflict {
                    task.title.push_str(" (conflict)");
                    self.stage(writes, None, &task, path.as_ref())?;
                }
                task = read(&item.data, task)?;
                self.identify(&mut task);
                let p = self.stage(writes, path.as_ref(), &task, None)?;
                state.insert(p, Link { href, etag: item.etag.clone(), hash: hash(&task)? });
            }
            Action::Archive(p) => {
                let mut task = note(&p)?;
                task.archived = true;
                self.stage(writes, Some(&p), &task, None)?;
                state.remove(&p);
            }
            Action::Push(p) => {
                let link = state.get(&p).cloned();
                let old = link.as_ref().and_then(|l| remote.get(&l.href));
                if let Some(item) = old {
                    read(&item.data, TaskNote::default())?;
                }
                let task = note(&p)?;
                let (href, etag) = dav.push(link.as_ref(), old, &caldav::fields(&task)?).await?;
                let link = Link { href, etag, hash: hash(&task)? };
                accepted.insert(p.clone(), link.clone());
                state.insert(p, link);
            }
            Action::Delete(p) => {
                let link = state.get(&p).ok_or("Missing CalDAV link")?;
                let url = self.account.member(&link.href)?;
                send(dav.request(Method::DELETE, url).header(header::IF_MATCH, &link.etag)).await?;
                state.remove(&p);
                accepted.remove(&p);
            }
            Action::Forget(p) => {
                state.remove(&p);
                accepted.remove(&p);
            }
        }
        Ok(())
    }

    async fn run(&self, password: &str) -> Result<Synced, String> {
        let path = VaultPath::new(".olivin/caldav.json").ok_or("Invalid state path")?;
        let before = existing(&self.vault, &path)?;
        let mut file =
            File { collection: self.account.url.to_string(), user: self.account.user.clone(), notes: State::new() };
        if let Some(text) = &before {
            let saved: File = serde_json::from_str(text).map_err(|_| "Invalid CalDAV state")?;
            if file.collection != saved.collection || file.user != saved.user {
                return Err("CalDAV state belongs to another account or collection".into());
            }
            file = saved;
        }
        let state = &mut file.notes;
        let mut seen = BTreeSet::new();
        for (p, link) in state.iter() {
            if self.account.member(&link.href)?.path() != link.href
                || !seen.insert(link.href.clone())
                || p.extension() != Some("md")
            {
                return Err("Invalid CalDAV link".into());
            }
            if !self.notes.contains_key(p) && existing(&self.vault, p)?.is_some() {
                return Err("Synced file is no longer a task; check Task notes settings".into());
            }
        }
        // A synced note that was renamed or moved keeps its link, when exactly one unlinked note is clearly it.
        let mut moves = vec![];
        for (from, link) in state.iter().filter(|(p, _)| !self.notes.contains_key(p)) {
            let mut found = self
                .notes
                .iter()
                .filter(|(to, t)| !t.archived && !state.contains_key(to) && Self::same(from, link, to, t));
            if let (Some((to, _)), None) = (found.next(), found.next()) {
                moves.push((from.clone(), to.clone()));
            }
        }
        for (from, to) in &moves {
            if moves.iter().filter(|(_, other)| other == to).count() == 1
                && let Some(link) = state.remove(from)
            {
                state.insert(to.clone(), link);
            }
        }
        let local = self
            .notes
            .iter()
            .filter(|(p, t)| !t.archived || state.contains_key(p))
            .map(|(p, t)| Ok((p.clone(), hash(t)?)))
            .collect::<Result<BTreeMap<_, _>, String>>()?;
        let client = Client::builder()
            .timeout(Duration::from_secs(20))
            .redirect_policy(reqwest::redirect::Policy::none())
            .build()
            .map_err(|_| "Cannot start CalDAV client")?;
        let dav = Dav { account: &self.account, password, client };
        let remote = dav.listing().await?;
        let mut writes = vec![];
        let mut accepted = state.clone();
        let mut skipped = vec![];
        let mut error = None;
        for action in caldav::plan(&local, &remote, state) {
            let name = match &action {
                Action::Pull { href, .. } => href.clone(),
                Action::Push(p) | Action::Archive(p) | Action::Delete(p) | Action::Forget(p) => p.to_string(),
            };
            let staged = writes.len();
            match self.act(action, &dav, &remote, state, &mut accepted, &mut writes).await {
                Ok(()) => {}
                Err(Failure { item: true, message }) => {
                    writes.truncate(staged);
                    skipped.push(format!("{name}: {message}"));
                }
                Err(failure) => {
                    error = Some(failure.message);
                    break;
                }
            }
        }
        let all = std::mem::take(state);
        let mut encode = |notes: State| {
            file.notes = notes;
            let after = serde_json::to_string_pretty(&file).map_err(|_| "Cannot encode CalDAV state")?;
            let write = Write { path: path.clone(), before: before.clone(), after };
            Ok::<_, String>((before.as_ref() != Some(&write.after)).then_some(write))
        };
        writes.extend(encode(all)?);
        let accepted = encode(accepted)?;
        Ok(Synced { writes, accepted, skipped, error })
    }
}

impl Workspace {
    fn dav_setting(&self, key: &str) -> &str {
        self.settings.as_ref().and_then(|(_, s)| s.task_notes.get(key)?.as_str()).unwrap_or_default()
    }

    fn dav_account(&self) -> Result<Account, String> {
        Account::new(self.dav_setting("caldav_url"), self.dav_setting("caldav_user"))
    }

    pub(super) fn caldav_password(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let account = match self.dav_account() {
            Ok(account) => account,
            Err(e) => return self.report(e, cx),
        };
        let dialog = cx.new(Password::new);
        cx.subscribe_in(&dialog, window, move |this, dialog, save: &bool, window, cx| {
            this.tasks.dialog = None;
            this.focus_active(window, cx);
            cx.notify();
            if !save {
                return;
            }
            let password = dialog.read(cx).field.read(cx).text().to_owned();
            if password.is_empty() {
                return this.report("CalDAV password cannot be empty", cx);
            }
            let account = account.clone();
            let work = cx.background_spawn(async move {
                account
                    .entry()
                    .and_then(|entry| entry.set_password(&password).map_err(|_| "Cannot save CalDAV password".into()))
            });
            cx.spawn(async move |this, cx| {
                let result = work.await;
                let _ = this.update(cx, |this, cx| match result {
                    Ok(()) => this.report("CalDAV password saved", cx),
                    Err(e) => this.report(e, cx),
                });
            })
            .detach();
        })
        .detach();
        window.focus(&dialog.read(cx).field.focus_handle(cx));
        self.tasks.dialog = Some(dialog.into());
        cx.notify();
    }

    pub(super) fn sync_caldav(&mut self, manual: bool, cx: &mut Context<Self>) {
        if self.tasks.caldav_running {
            return;
        }
        let now = Utc::now();
        if !manual {
            let Some(minutes) = self.dav_setting("caldav_minutes").parse::<u32>().ok().filter(|n| *n > 0) else {
                self.tasks.last_caldav = None;
                return;
            };
            if (now - *self.tasks.last_caldav.get_or_insert(now)).num_minutes() < i64::from(minutes) {
                return;
            }
        }
        self.tasks.last_caldav = Some(now);
        let account = match self.dav_account() {
            Ok(a) => a,
            Err(e) => return self.report(e, cx),
        };
        let Ok(vault) = Vault::open(self.session.vault().root()) else {
            return self.report("Cannot open vault for CalDAV", cx);
        };
        let sync = Sync {
            account,
            vault,
            notes: self.tasks.index.notes.clone(),
            identifier: self.tasks.index.identifier.clone(),
            fields: self.tasks.index.fields.clone(),
            folder: VaultPath::new(self.dav_setting("folder")),
            zone: self.tasks.zone,
        };
        self.tasks.caldav_running = true;
        let work = cx.background_spawn(async move {
            let password = sync.account.entry()?.get_password().map_err(|_| "Set the CalDAV password first")?;
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .map_err(|_| "Cannot start CalDAV")?;
            let synced = runtime.block_on(sync.run(&password))?;
            Ok::<_, String>((sync, synced))
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.tasks.caldav_running = false;
                let (sync, synced) = match result {
                    Ok(pair) => pair,
                    Err(e) => return this.report(e, cx),
                };
                let refused = (this.dav_account().as_ref() != Ok(&sync.account)
                    || sync.notes != this.tasks.index.notes
                    || synced
                        .writes
                        .iter()
                        .any(|w| w.path.extension() == Some("md") && this.task_source(&w.path, cx) != w.before))
                .then(|| "Tasks changed; retry CalDAV sync".to_owned());
                if let Err(e) = synced.finish(&sync.vault, refused) {
                    return this.report(synced.report(e), cx);
                }
                if manual || !synced.skipped.is_empty() {
                    this.report(synced.report("CalDAV sync complete".into()), cx);
                }
                for write in synced.writes {
                    if write.path.extension() == Some("md") {
                        this.disk_event(&write.path, cx);
                        this.saved_document(write.path, write.after, TabWrite::Written, cx);
                    } else {
                        this.wrote_file(&write.path, &write.after, cx);
                    }
                }
            });
        })
        .detach();
    }
}

struct Password {
    field: Entity<Editor>,
}

impl Password {
    fn new(cx: &mut Context<Self>) -> Self {
        Self { field: cx.new(|cx| Editor::password("CalDAV password", cx)) }
    }
}

impl EventEmitter<bool> for Password {}

impl Render for Password {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = olivin_ui::theme(cx);
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .pt(px(80.))
            .occlude()
            .capture_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => cx.emit(false),
                    "enter" => cx.emit(true),
                    _ => return,
                }
                cx.stop_propagation();
            }))
            .child(
                div()
                    .w(px(400.))
                    .h_auto()
                    .flex_none()
                    .bg(colors.background)
                    .text_color(colors.text)
                    .p_3()
                    .rounded_lg()
                    .child("CalDAV password · Enter to save, Esc to cancel")
                    .child(self.field.clone()),
            )
    }
}

#[cfg(test)]
#[path = "task_caldav_tests.rs"]
mod tests;
