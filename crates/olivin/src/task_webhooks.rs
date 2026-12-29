//! Task, time and Pomodoro events: told to the agent API and sent to the webhooks of the user (F51, X05), in the form
//! of TaskNotes' webhooks. Also the credential store all task integrations keep their secrets in.
use std::{
    collections::{BTreeMap, HashMap, VecDeque},
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, Ordering},
    },
    time::Duration,
};

use chrono::{DateTime, SecondsFormat, Utc};
use gpui::{
    App, Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, Global, KeyDownEvent, SharedString,
    WeakEntity, Window, div, prelude::*, px,
};
use olivin_agent_api::Event;
use olivin_core::VaultPath;
use olivin_editor::{Editor, EditorEvent};
use olivin_tasks::{TaskNote, notes, time};
use reqwest::{Client, header};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

use super::{Workspace, api::task_json};

/// The credential store of the system; a test keeps its secrets in memory.
#[derive(Clone, Debug)]
pub(crate) enum Secrets {
    System,
    Memory(Arc<Mutex<HashMap<String, String>>>),
}

impl Default for Secrets {
    fn default() -> Self {
        if cfg!(test) { Self::Memory(Arc::default()) } else { Self::System }
    }
}

impl Global for Secrets {}

const STORE_ERROR: &str = "Credential store unavailable";

impl Secrets {
    pub fn of(cx: &mut App) -> Self {
        cx.default_global::<Self>().clone()
    }

    fn entry(account: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new("olivin-tasks", account).map_err(|_| STORE_ERROR.into())
    }

    /// `None` when nothing is kept under `account`.
    pub fn get(&self, account: &str) -> Result<Option<String>, String> {
        match self {
            Self::Memory(map) => Ok(map.lock().map_err(|_| STORE_ERROR)?.get(account).cloned()),
            Self::System => match Self::entry(account)?.get_password() {
                Ok(secret) => Ok(Some(secret)),
                Err(keyring::Error::NoEntry) => Ok(None),
                Err(_) => Err(STORE_ERROR.into()),
            },
        }
    }

    /// Keeps `secret`; an empty one removes the entry.
    pub fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        match self {
            Self::Memory(map) => {
                let mut map = map.lock().map_err(|_| STORE_ERROR)?;
                if secret.is_empty() {
                    map.remove(account);
                } else {
                    map.insert(account.into(), secret.into());
                }
                Ok(())
            }
            Self::System if secret.is_empty() => match Self::entry(account)?.delete_credential() {
                Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
                Err(_) => Err(STORE_ERROR.into()),
            },
            Self::System => Self::entry(account)?.set_password(secret).map_err(|_| STORE_ERROR.into()),
        }
    }
}

/// One webhook as the settings keep it. The signing secret is in the credential store under `webhook:<id>`.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct Webhook {
    pub id: String,
    pub url: String,
    /// Event names, separated by commas; empty: every event.
    pub events: String,
    /// Own headers, `Name: value`, separated by semicolons.
    pub headers: String,
    /// A JSON file of the vault with a body template per event.
    pub transform: String,
    pub active: bool,
    /// Whether the `X-TaskNotes-` headers are left out (for receivers that refuse them).
    pub plain: bool,
}

impl Webhook {
    pub fn takes(&self, event: &str) -> bool {
        let mut names = self.events.split([',', ' ']).filter(|s| !s.is_empty()).peekable();
        names.peek().is_none() || names.any(|n| n == event || n == "*")
    }
}

#[derive(Clone, Debug, Serialize)]
pub(crate) struct Delivery {
    pub id: String,
    pub webhook: String,
    pub event: String,
    pub time: String,
    pub attempts: u32,
    /// The HTTP status of the last attempt; `None` when there was no answer.
    pub status: Option<u16>,
    pub response: String,
    pub success: bool,
}

pub(crate) struct Webhooks {
    pub deliveries: VecDeque<Delivery>,
    /// Deliveries of a webhook that failed in the end, since the last that arrived.
    failures: BTreeMap<String, u32>,
    pub delays: [Duration; 3],
    pending: Vec<(String, Arc<AtomicBool>)>,
}

impl Default for Webhooks {
    fn default() -> Self {
        Self {
            deliveries: VecDeque::new(),
            failures: BTreeMap::new(),
            delays: [1, 2, 4].map(Duration::from_secs),
            pending: Vec::new(),
        }
    }
}

impl Webhooks {
    fn cancel_pending(&mut self, id: &str) {
        self.pending.retain(|(target, pending)| {
            if target == id {
                pending.store(true, Ordering::SeqCst);
            }
            target != id
        });
        self.failures.remove(id);
    }
}

impl Drop for Webhooks {
    fn drop(&mut self) {
        for (_, pending) in &self.pending {
            pending.store(true, Ordering::SeqCst);
        }
    }
}

/// HMAC-SHA256 as lower-case hex (RFC 2104).
pub(crate) fn signature(secret: &str, body: &str) -> String {
    use std::fmt::Write as _;
    let mut key = [0u8; 64];
    let digest = Sha256::digest(secret.as_bytes());
    let source: &[u8] = if secret.len() > 64 { &digest } else { secret.as_bytes() };
    for (to, from) in key.iter_mut().zip(source) {
        *to = *from;
    }
    let pass = |pad: u8, data: &[u8]| {
        let mut hash = Sha256::new();
        hash.update(key.map(|b| b ^ pad));
        hash.update(data);
        hash.finalize()
    };
    let inner = pass(0x36, body.as_bytes());
    pass(0x5c, &inner).iter().fold(String::new(), |mut out, byte| {
        let _ = write!(out, "{byte:02x}");
        out
    })
}

/// `${a.b}` of the strings of `template`, filled from `payload`; a name that is not there stays.
fn fill(template: &Value, payload: &Value) -> Value {
    match template {
        Value::String(text) => {
            let mut out = String::new();
            let mut rest = text.as_str();
            while let Some((before, after)) = rest.split_once("${") {
                out.push_str(before);
                let Some((name, tail)) = after.split_once('}') else {
                    out.push_str("${");
                    rest = after;
                    continue;
                };
                match name.split('.').try_fold(payload, |v, key| v.get(key)) {
                    Some(Value::String(found)) => out.push_str(found),
                    Some(found) => out.push_str(&found.to_string()),
                    None => {
                        out.push_str("${");
                        out.push_str(name);
                        out.push('}');
                    }
                }
                rest = tail;
            }
            out.push_str(rest);
            out.into()
        }
        Value::Array(items) => items.iter().map(|v| fill(v, payload)).collect(),
        Value::Object(map) => map.iter().map(|(k, v)| (k.clone(), fill(v, payload))).collect::<Map<_, _>>().into(),
        other => other.clone(),
    }
}

/// The body for `event`: the template of the event or `default`, else the payload as it is.
pub(crate) fn transformed(payload: &Value, template: Option<&str>) -> String {
    let event = payload.get("event").and_then(Value::as_str).unwrap_or_default();
    let template = template.and_then(|t| serde_json::from_str::<Value>(t).ok());
    let chosen = template.as_ref().and_then(|t| t.get(event).or_else(|| t.get("default")));
    chosen.map_or_else(|| payload.to_string(), |t| fill(t, payload).to_string())
}

struct Sending {
    hook: Webhook,
    event: String,
    id: String,
    body: String,
    delays: [Duration; 3],
    cancelled: Arc<AtomicBool>,
}

impl Sending {
    async fn attempt(&self, client: &Client, secret: &str) -> (Option<u16>, String) {
        let mut request = client.post(&self.hook.url).header(header::CONTENT_TYPE, "application/json");
        if !self.hook.plain {
            request = request.header("X-TaskNotes-Event", &self.event).header("X-TaskNotes-Delivery-ID", &self.id);
            if !secret.is_empty() {
                request = request.header("X-TaskNotes-Signature", signature(secret, &self.body));
            }
        }
        for line in self.hook.headers.split([';', '\n']) {
            let Some((name, value)) = line.split_once(':') else { continue };
            let name = header::HeaderName::from_bytes(name.trim().as_bytes());
            let value = header::HeaderValue::from_str(value.trim());
            if let (Ok(name), Ok(value)) = (name, value) {
                request = request.header(name, value);
            }
        }
        match request.body(self.body.clone()).send().await {
            Ok(response) => {
                let status = response.status().as_u16();
                (Some(status), response.text().await.unwrap_or_default())
            }
            // The error of the client can hold the address with its secrets: only its kind is kept.
            Err(e) if e.is_timeout() => (None, "No answer in time".into()),
            Err(_) => (None, "Cannot connect".into()),
        }
    }

    async fn run(self, secret: String) -> Delivery {
        let mut delivery = Delivery {
            id: self.id.clone(),
            webhook: self.hook.id.clone(),
            event: self.event.clone(),
            time: Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true),
            attempts: 0,
            status: None,
            response: String::new(),
            success: false,
        };
        let client = Client::builder()
            .read_timeout(Duration::from_secs(30))
            .redirect_policy(reqwest::redirect::Policy::none())
            .build();
        let Ok(client) = client else {
            delivery.response = "Cannot start the client".into();
            return delivery;
        };
        let waits = [Duration::ZERO].into_iter().chain(self.delays);
        for wait in waits {
            if !wait.is_zero() {
                tokio::time::sleep(wait).await;
            }
            if self.cancelled.load(Ordering::SeqCst) {
                break;
            }
            delivery.attempts += 1;
            (delivery.status, delivery.response) = self.attempt(&client, &secret).await;
            delivery.success = delivery.status.is_some_and(|s| (200..300).contains(&s));
            if delivery.success {
                break;
            }
        }
        delivery
    }
}

fn now_text() -> String {
    Utc::now().to_rfc3339_opts(SecondsFormat::Millis, true)
}

/// What happened between two states of a task note: the event names with their data.
pub(crate) fn changes(
    path: &VaultPath,
    before: Option<&TaskNote>,
    after: Option<&TaskNote>,
) -> Vec<(&'static str, Value)> {
    let task = |note| Value::from(task_json(path, note));
    let (before, after) = match (before, after) {
        (None, Some(new)) => return vec![("task.created", json!({"task": task(new)}))],
        (Some(old), None) => return vec![("task.deleted", json!({"task": task(old)}))],
        (Some(old), Some(new)) if old != new => (old, new),
        _ => return vec![],
    };
    let data = json!({"task": task(after)});
    let mut out = vec![("task.updated", data.clone())];
    let done = |n: &TaskNote| notes::statuses().iter().any(|s| s.completed && s.value == n.status);
    if done(after) && !done(before) {
        out.push(("task.completed", data.clone()));
    }
    if after.archived != before.archived {
        out.push((if after.archived { "task.archived" } else { "task.unarchived" }, data.clone()));
    }
    for (kind, old, new) in [
        ("task.instance_completed", &before.complete_instances, &after.complete_instances),
        ("task.instance_skipped", &before.skipped_instances, &after.skipped_instances),
    ] {
        for date in new.iter().filter(|d| !old.contains(d)) {
            out.push((kind, json!({"task": task(after), "date": date})));
        }
    }
    let running = |n: &TaskNote| n.time_entries.iter().find(|e| e.end.is_none()).map(|e| e.start.clone());
    let (was, is) = (running(before), running(after));
    if was != is {
        if was.is_some() {
            out.push(("time.stopped", data.clone()));
        }
        if is.is_some() {
            out.push(("time.started", data));
        }
    }
    out
}

/// TaskNotes' name of an event of the API.
fn webhook_name(kind: &str) -> &str {
    match kind {
        "task.instance_completed" => "recurring.instance.completed",
        "task.instance_skipped" => "recurring.instance.skipped",
        other => other,
    }
}

impl Workspace {
    pub(super) fn announce_task_changes(&mut self, before: Vec<(VaultPath, Option<TaskNote>)>, cx: &mut Context<Self>) {
        for (path, old) in before {
            let new = self.tasks.index.notes.get(&path).cloned();
            for (kind, data) in changes(&path, old.as_ref(), new.as_ref()) {
                self.announce(kind, vec![path.to_string()], data, cx);
            }
        }
    }

    pub(in crate::workspace) fn announce_reminders(
        &mut self,
        delivery: &time::Delivery,
        now: DateTime<Utc>,
        cx: &mut Context<Self>,
    ) {
        self.notify_reminders(delivery, cx);
        for notice in &delivery.notices {
            let missed = (now - notice.at).num_minutes() >= 1;
            let data = json!({"path": notice.task, "reminder": notice.reminder, "at": notice.at.to_rfc3339(),
                "missed": missed});
            self.send_webhooks("reminder.triggered", &data, cx);
        }
    }

    /// Tells an event to the subscribers of the agent API and to the webhooks that take it.
    pub(super) fn announce(&mut self, kind: &'static str, paths: Vec<String>, data: Value, cx: &mut Context<Self>) {
        let extra = data.as_object().cloned().unwrap_or_default();
        self.emit_agent_event(&Event { kind, paths, extra });
        self.send_webhooks(webhook_name(kind), &data, cx);
    }

    pub(crate) fn webhooks(&self) -> Vec<Webhook> {
        self.settings
            .as_ref()
            .and_then(|(_, s)| serde_json::from_value(s.task_notes.get("webhooks")?.clone()).ok())
            .unwrap_or_default()
    }

    fn send_webhooks(&mut self, event: &str, data: &Value, cx: &mut Context<Self>) {
        for hook in self.webhooks().into_iter().filter(|h| h.active && h.takes(event)) {
            self.deliver(hook, event, data, cx);
        }
    }

    /// Sends one event to one webhook, off the main thread, and keeps how it went.
    pub(crate) fn deliver(&mut self, hook: Webhook, event: &str, data: &Value, cx: &mut Context<Self>) {
        let vault = self.session.vault().root();
        let name = vault.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let payload = json!({"event": event, "timestamp": now_text(),
            "vault": {"name": name, "path": vault.to_string_lossy()}, "data": data});
        let template = VaultPath::new(&hook.transform).and_then(|p| self.task_source(&p, cx));
        let body = transformed(&payload, template.as_deref());
        let cancelled = Arc::new(AtomicBool::new(false));
        self.tasks.webhooks.pending.push((hook.id.clone(), cancelled.clone()));
        let send = Sending {
            id: uuid_like(),
            event: event.into(),
            body,
            delays: self.tasks.webhooks.delays,
            hook,
            cancelled: cancelled.clone(),
        };
        let original_hook = send.hook.clone();
        let secrets = Secrets::of(cx);
        let work = cx.background_spawn(async move {
            let secret = secrets.get(&format!("webhook:{}", send.hook.id)).ok().flatten().unwrap_or_default();
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok()?;
            Some(runtime.block_on(send.run(secret)))
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| {
                this.tasks.webhooks.pending.retain(|(_, pending)| !Arc::ptr_eq(pending, &cancelled));
                if let Some(delivery) = result
                    && !cancelled.load(Ordering::SeqCst)
                    && this.webhooks().contains(&original_hook)
                {
                    this.delivered(delivery, cx);
                }
            });
        })
        .detach();
    }

    fn delivered(&mut self, delivery: Delivery, cx: &mut Context<Self>) {
        let id = delivery.webhook.clone();
        let success = delivery.success;
        let state = &mut self.tasks.webhooks;
        state.deliveries.push_back(delivery);
        // TaskNotes keeps the last hundred.
        while state.deliveries.len() > 100 {
            state.deliveries.pop_front();
        }
        if success {
            state.failures.remove(&id);
            return;
        }
        let failures = state.failures.entry(id.clone()).or_default();
        *failures += 1;
        if *failures <= 10 {
            return;
        }
        state.failures.remove(&id);
        let mut hooks = self.webhooks();
        let Some(hook) = hooks.iter_mut().find(|h| h.id == id && h.active) else { return };
        hook.active = false;
        self.tasks.webhooks.cancel_pending(&id);
        if let Some((_, settings)) = &mut self.settings
            && let Ok(value) = serde_json::to_value(&hooks)
        {
            settings.task_notes.insert("webhooks".into(), value);
            self.save_settings(cx);
        }
        self.report("Webhook switched off after failed deliveries".to_owned(), cx);
    }
}

/// A random id in the form of a UUID.
fn uuid_like() -> String {
    let n = fastrand::u128(..);
    format!(
        "{:08x}-{:04x}-4{:03x}-a{:03x}-{:012x}",
        (n >> 96) as u32,
        (n >> 80) as u16,
        (n >> 64) as u16 & 0xfff,
        (n >> 48) as u16 & 0xfff,
        n as u64 & 0xffff_ffff_ffff
    )
}

/// The dialog of the webhooks: only here is one made or its address changed.
pub(crate) struct Dialog {
    workspace: WeakEntity<Workspace>,
    focus: FocusHandle,
    rows: Vec<Row>,
}

struct Row {
    hook: Webhook,
    url: Entity<Editor>,
    events: Entity<Editor>,
    headers: Entity<Editor>,
    transform: Entity<Editor>,
    secret: Entity<Editor>,
}

impl EventEmitter<DismissEvent> for Dialog {}

impl Focusable for Dialog {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Dialog {
    fn new(workspace: WeakEntity<Workspace>, hooks: Vec<Webhook>, cx: &mut Context<Self>) -> Self {
        let mut dialog = Self { workspace, focus: cx.focus_handle(), rows: vec![] };
        for hook in hooks {
            dialog.push_row(hook, cx);
        }
        dialog
    }

    fn push_row(&mut self, hook: Webhook, cx: &mut Context<Self>) {
        let field = |text: &str, hint: &'static str, cx: &mut Context<Self>| {
            let text = text.to_owned();
            let editor = cx.new(|cx| Editor::single_line(text, hint, cx));
            cx.subscribe(&editor, |this: &mut Self, _, event, cx| {
                if matches!(event, EditorEvent::Changed) {
                    this.save(cx);
                }
            })
            .detach();
            editor
        };
        let url = field(&hook.url, "https://address", cx);
        let events = field(&hook.events, "Events, separated by commas; empty: all", cx);
        let headers = field(&hook.headers, "Name: value; Name: value", cx);
        let transform = field(&hook.transform, "Body template: a .json file of the vault", cx);
        let secret = cx.new(|cx| Editor::password("Signing secret (kept when empty)", cx));
        self.rows.push(Row { hook, url, events, headers, transform, secret });
    }

    /// The rows as they are now go into the settings; typed secrets into the credential store.
    fn save(&mut self, cx: &mut Context<Self>) {
        let mut hooks = vec![];
        for row in &mut self.rows {
            let text = |e: &Entity<Editor>| e.read(cx).text().trim().to_owned();
            row.hook.url = text(&row.url);
            row.hook.events = text(&row.events);
            row.hook.headers = text(&row.headers);
            row.hook.transform = text(&row.transform);
            hooks.push(row.hook.clone());
        }
        let Ok(value) = serde_json::to_value(&hooks) else { return };
        let _ = self.workspace.update(cx, |w, cx| {
            for old in w.webhooks() {
                if !hooks.contains(&old) {
                    w.tasks.webhooks.cancel_pending(&old.id);
                }
            }
            w.set_task_setting("webhooks", value, cx);
        });
    }

    fn keep_secret(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(row) = self.rows.get(index) else { return };
        let secret = row.secret.read(cx).text().trim().to_owned();
        if secret.is_empty() {
            return;
        }
        if let Err(e) = Secrets::of(cx).set(&format!("webhook:{}", row.hook.id), &secret) {
            let _ = self.workspace.update(cx, |w, cx| w.report(e, cx));
            return;
        }
        let _ = self.workspace.update(cx, |w, _| w.tasks.webhooks.cancel_pending(&row.hook.id));
        let empty = cx.new(|cx| Editor::password("Secret kept", cx));
        if let Some(row) = self.rows.get_mut(index) {
            row.secret = empty;
        }
    }

    fn button(
        id: String,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let colors = olivin_ui::theme(cx).clone();
        let selector = id.clone();
        div()
            .id(SharedString::from(id))
            .debug_selector(move || selector.clone())
            .flex_none()
            .px(px(8.))
            .py(px(2.))
            .rounded(olivin_ui::RADIUS_S)
            .bg(colors.control)
            .hover(|s| s.bg(colors.control_hover))
            .cursor_pointer()
            .child(label.into())
            .on_click(cx.listener(move |this, _, window, cx| {
                let rows = this.rows.len();
                click(this, cx);
                // Removing the focused editor must leave Escape routed to the dialog.
                if this.rows.len() < rows {
                    window.focus(&this.focus);
                }
                cx.notify();
            }))
    }
}

impl Render for Dialog {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = olivin_ui::theme(cx).clone();
        let line = || div().flex().flex_wrap().items_center().gap(px(6.));
        let field = |editor: &Entity<Editor>, id: String, border| {
            div()
                .debug_selector(move || id.clone())
                .w_full()
                .h(px(26.))
                .px(px(6.))
                .border_1()
                .border_color(border)
                .child(editor.clone())
        };
        let mut body = div()
            .id("webhooks")
            .w(px(560.))
            .max_h(px(560.))
            .overflow_y_scroll()
            .bg(colors.background)
            .text_color(colors.text)
            .text_size(olivin_ui::FONT_UI_SMALL)
            .border_1()
            .border_color(colors.border)
            .rounded(olivin_ui::RADIUS_S)
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(6.))
            .child(
                line()
                    .child("Webhooks")
                    .child(Self::button("hook-add".into(), "Add webhook", cx, |this, cx| {
                        let hook = Webhook { id: uuid_like(), active: true, ..Default::default() };
                        this.push_row(hook, cx);
                        this.save(cx);
                    }))
                    .child(Self::button("hook-close".into(), "Close", cx, |_, cx| cx.emit(DismissEvent))),
            );
        for i in 0..self.rows.len() {
            let Some(row) = self.rows.get(i) else { continue };
            let (active, plain) = (row.hook.active, row.hook.plain);
            let fields = [
                (&row.url, "url"),
                (&row.events, "events"),
                (&row.headers, "headers"),
                (&row.transform, "transform"),
                (&row.secret, "secret"),
            ];
            body =
                body.child(
                    div().pt(px(8.)).flex().flex_col().gap(px(4.)).children(
                        fields.into_iter().map(|(e, name)| field(e, format!("hook-{i}-{name}"), colors.border)),
                    ),
                );
            let mark = |on: bool| if on { "[x]" } else { "[ ]" };
            body = body.child(
                line()
                    .child(Self::button(
                        format!("hook-{i}-active"),
                        format!("{} On", mark(active)),
                        cx,
                        move |this, cx| {
                            if let Some(row) = this.rows.get_mut(i) {
                                row.hook.active = !row.hook.active;
                            }
                            this.save(cx);
                        },
                    ))
                    .child(Self::button(
                        format!("hook-{i}-plain"),
                        format!("{} Without X-TaskNotes headers", mark(plain)),
                        cx,
                        move |this, cx| {
                            if let Some(row) = this.rows.get_mut(i) {
                                row.hook.plain = !row.hook.plain;
                            }
                            this.save(cx);
                        },
                    ))
                    .child(Self::button(format!("hook-{i}-keep"), "Keep secret", cx, move |this, cx| {
                        this.keep_secret(i, cx)
                    }))
                    .child(Self::button(format!("hook-{i}-test"), "Test", cx, move |this, cx| {
                        this.keep_secret(i, cx);
                        this.save(cx);
                        let Some(hook) = this.rows.get(i).map(|r| r.hook.clone()) else { return };
                        let _ = this.workspace.update(cx, |w, cx| {
                            w.deliver(hook, "webhook.test", &json!({"message": "Test from Olivine"}), cx)
                        });
                    }))
                    .child(Self::button(format!("hook-{i}-remove"), "Remove", cx, move |this, cx| {
                        if i < this.rows.len() {
                            let row = this.rows.remove(i);
                            if let Err(e) = Secrets::of(cx).set(&format!("webhook:{}", row.hook.id), "") {
                                let _ = this.workspace.update(cx, |w, cx| w.report(e, cx));
                            }
                        }
                        this.save(cx);
                    })),
            );
        }
        body = body.child(div().pt(px(8.)).child("Deliveries"));
        if let Some(workspace) = self.workspace.upgrade() {
            for d in workspace.read(cx).tasks.webhooks.deliveries.iter().rev() {
                let status = d.status.map_or_else(|| "no answer".into(), |s| s.to_string());
                body = body.child(
                    div()
                        .text_color(colors.text_muted)
                        .child(format!("{} · {} · {status} · {} tries · {}", d.time, d.event, d.attempts, d.response)),
                );
            }
        }
        div()
            .absolute()
            .inset_0()
            .flex()
            .justify_center()
            .items_start()
            .pt(px(60.))
            .occlude()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|_, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    cx.emit(DismissEvent);
                    cx.stop_propagation();
                }
            }))
            .child(body)
    }
}

impl Workspace {
    pub(crate) fn show_webhooks(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (workspace, hooks) = (cx.weak_entity(), self.webhooks());
        let view = cx.new(|cx| Dialog::new(workspace, hooks, cx));
        cx.subscribe_in(&view, window, |this, _, _: &DismissEvent, window, cx| {
            this.tasks.dialog = None;
            this.focus_active(window, cx);
            cx.notify();
        })
        .detach();
        window.focus(&view.focus_handle(cx));
        self.tasks.dialog = Some(view.into());
        cx.notify();
    }
}

#[cfg(test)]
#[path = "task_webhooks_tests.rs"]
mod tests;
