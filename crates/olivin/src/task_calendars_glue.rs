//! The calendars of the accounts in the window: when they are synced, what tasks and time blocks become events, what
//! the calendar view shows and changes, and the dialog of the accounts.
use std::{
    collections::{BTreeMap, BTreeSet},
    path::PathBuf,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
};

use chrono::{DateTime, NaiveDate, NaiveDateTime, TimeDelta, TimeZone, Utc};
use gpui::{
    Context, DismissEvent, Entity, EventEmitter, FocusHandle, Focusable, KeyDownEvent, SharedString, WeakEntity,
    Window, div, prelude::*, px,
};
use olivin_editor::{Editor, EditorEvent};
use olivin_task_view::calendar::{RemoteCalendar, RemoteChange};
use olivin_tasks::ics;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use super::super::Workspace;
use super::*;

#[derive(Default)]
pub(crate) struct CalendarState {
    stored: Stored,
    /// The settings file the stored part was read for.
    loaded: Option<PathBuf>,
    pub events: BTreeMap<(Provider, String), Vec<RemoteEvent>>,
    /// The last error, by account or calendar name.
    pub errors: BTreeMap<String, String>,
    running: bool,
    export_after_sync: bool,
    last: Option<DateTime<Utc>>,
    active: bool,
    /// Tasks or blocks changed since the events were compared with them.
    pub changed: bool,
    /// Changes of the calendar view made while a sync runs.
    waiting: Vec<Queued>,
    cancel: Option<Arc<AtomicBool>>,
}

pub(super) struct Synced {
    pub stored: Stored,
    pub events: BTreeMap<(Provider, String), Vec<RemoteEvent>>,
    pub errors: BTreeMap<String, String>,
}

/// How far around today events are asked for.
fn window_of(now: DateTime<Utc>) -> (DateTime<Utc>, DateTime<Utc>) {
    (now - TimeDelta::days(366), now + TimeDelta::days(2 * 366))
}

impl Synced {
    /// A disconnected or replaced account cannot contribute data from a previous sync.
    /// Keep a second account connected while the first one was refreshing.
    fn keep_current_accounts(&mut self, current: &CalendarState) -> bool {
        let mut refresh = false;
        for provider in Provider::ALL {
            let active = current.stored.accounts.get(&provider);
            let fetched = self.stored.accounts.get_mut(&provider);
            if let (Some(active), Some(fetched)) = (active, fetched)
                && active.connected == fetched.connected
            {
                fetched.name.clone_from(&active.name);
                for calendar in &mut fetched.calendars {
                    if let Some(selected) = active.calendars.iter().find(|c| c.id == calendar.id) {
                        refresh |= calendar.chosen != selected.chosen;
                        calendar.chosen = selected.chosen;
                    }
                }
                self.events
                    .retain(|(p, id), _| *p != provider || fetched.calendars.iter().any(|c| c.chosen && c.id == *id));
                continue;
            }
            self.stored.accounts.remove(&provider);
            self.stored.links.retain(|_, link| link.provider != provider);
            self.stored.queue.retain(|q| q.provider != provider);
            self.events.retain(|(p, _), _| *p != provider);
            self.errors.retain(|name, _| !name.starts_with(provider.name()));
            if let Some(account) = active {
                refresh = true;
                self.stored.accounts.insert(provider, account.clone());
                self.stored.links.extend(
                    current
                        .stored
                        .links
                        .iter()
                        .filter(|(_, l)| l.provider == provider)
                        .map(|(key, value)| (key.clone(), value.clone())),
                );
                self.stored.queue.extend(current.stored.queue.iter().filter(|q| q.provider == provider).cloned());
                self.events.extend(
                    current
                        .events
                        .iter()
                        .filter(|((p, _), _)| *p == provider)
                        .map(|(key, events)| (key.clone(), events.clone())),
                );
            }
        }
        refresh
    }
}

/// Flushes the queue and reads calendars and events of every account. One calendar that fails does not stop the others.
pub(super) async fn sync_all(
    mut stored: Stored,
    mut events: BTreeMap<(Provider, String), Vec<RemoteEvent>>,
    services: Services,
    ids: BTreeMap<Provider, String>,
    secrets: Secrets,
    now: DateTime<Utc>,
) -> Synced {
    let mut errors = BTreeMap::new();
    let providers: Vec<Provider> = stored.accounts.keys().copied().collect();
    for provider in providers {
        let id = ids.get(&provider).cloned().unwrap_or_default();
        let session = Session::open(provider, services.of(provider).clone(), id, secrets.clone());
        let mut session = match session {
            Ok(session) => session,
            Err(e) => {
                errors.insert(provider.name().into(), e.text());
                continue;
            }
        };
        for problem in stored.flush(&mut session).await {
            errors.insert(provider.name().into(), problem);
        }
        let listed = session.calendars().await;
        let Some(account) = stored.accounts.get_mut(&provider) else { continue };
        match listed {
            Ok(mut calendars) => {
                for calendar in &mut calendars {
                    // Chosen as before; a new account starts with its primary calendar.
                    let known = account.calendars.iter().find(|c| c.id == calendar.id);
                    calendar.chosen = known.map_or(account.calendars.is_empty() && calendar.primary, |c| c.chosen);
                }
                account.calendars = calendars;
            }
            Err(e) => {
                errors.insert(provider.name().into(), e.text());
                if matches!(e, Error::SignIn(_) | Error::Offline(_)) {
                    continue;
                }
            }
        }
        events.retain(|(p, c), _| *p != provider || account.calendars.iter().any(|a| a.chosen && a.id == *c));
        let (from, to) = window_of(now);
        for calendar in account.calendars.clone().iter().filter(|c| c.chosen) {
            match session.events(&calendar.id, from, to).await {
                Ok(list) => {
                    events.insert((provider, calendar.id.clone()), list);
                    account.refreshed = Some(now);
                }
                Err(e) => {
                    errors.insert(format!("{}: {}", provider.name(), calendar.name), e.text());
                }
            }
        }
    }
    Synced { stored, events, errors }
}

/// The key of an event in the calendar view.
fn uid(provider: Provider, calendar: &str, event: &str) -> String {
    format!("remote:{}\u{1f}{calendar}\u{1f}{event}", provider.key())
}

fn parse_uid(uid: &str) -> Option<(Provider, &str, &str)> {
    let mut parts = uid.strip_prefix("remote:")?.split('\u{1f}');
    let provider = parts.next()?;
    let provider = Provider::ALL.into_iter().find(|p| p.key() == provider)?;
    Some((provider, parts.next()?, parts.next()?))
}

/// `provider:calendar`, as the settings name a target.
fn parse_target(target: &str) -> Option<(Provider, String)> {
    let (provider, calendar) = target.split_once(':')?;
    let provider = Provider::ALL.into_iter().find(|p| p.key() == provider)?;
    (!calendar.is_empty()).then(|| (provider, calendar.to_owned()))
}

/// The time of a task's date: a day is the whole day and free, a time is busy for the estimate or an hour.
fn task_event(title: &str, date: &str, estimate: Option<u32>, zone: chrono_tz::Tz) -> Option<EventData> {
    let mut data = EventData { title: title.into(), ..Default::default() };
    if date.len() == 10 {
        let day: NaiveDate = date.parse().ok()?;
        data.start = midnight(day);
        data.end = midnight(day.succ_opt()?);
        (data.all_day, data.free) = (true, true);
    } else {
        let at = NaiveDateTime::parse_from_str(date.get(..16)?, "%Y-%m-%dT%H:%M").ok()?;
        data.start = zone.from_local_datetime(&at).earliest()?.to_utc();
        data.end = data.start + TimeDelta::minutes(i64::from(estimate.filter(|n| *n > 0).unwrap_or(60)));
    }
    Some(data)
}

impl Workspace {
    pub(crate) fn calendar_setting_text(&self, key: &str) -> &str {
        self.settings.as_ref().and_then(|(_, s)| s.task_notes.get(key)?.as_str()).unwrap_or_default().trim()
    }

    fn calendar_switch(&self, key: &str) -> bool {
        self.settings.as_ref().and_then(|(_, s)| s.task_notes.get(key)?.as_bool()).unwrap_or(false)
    }

    pub(crate) fn set_task_setting(&mut self, key: &str, value: Value, cx: &mut Context<Self>) {
        let Some((_, settings)) = &mut self.settings else { return };
        if settings.task_notes.get(key) == Some(&value) {
            return;
        }
        settings.task_notes.insert(key.into(), value);
        self.save_settings(cx);
        self.tasks.calendars.changed = true;
    }

    fn client_ids(&self) -> BTreeMap<Provider, String> {
        Provider::ALL
            .into_iter()
            .map(|p| (p, self.calendar_setting_text(&format!("{}_client_id", p.key())).to_owned()))
            .collect()
    }

    /// Where the accounts, links and queue of this vault are kept: beside the settings, never in the vault.
    fn calendar_file(&self) -> Option<PathBuf> {
        let (settings, _) = self.settings.as_ref()?;
        let hash = Sha256::digest(self.session.vault().root().to_string_lossy().as_bytes());
        let name: String = hash.iter().take(8).map(|b| format!("{b:02x}")).collect();
        Some(settings.with_file_name(format!("calendars-{name}.json")))
    }

    pub(crate) fn load_calendars(&mut self) {
        let Some(file) = self.calendar_file() else { return };
        if self.tasks.calendars.loaded.as_ref() == Some(&file) {
            return;
        }
        self.tasks.calendars.stored =
            std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        self.tasks.calendars.loaded = Some(file);
        self.tasks.calendars.changed = true;
    }

    fn save_calendars(&mut self, cx: &mut Context<Self>) {
        let Some(file) = self.tasks.calendars.loaded.clone() else { return };
        let text = serde_json::to_vec_pretty(&self.tasks.calendars.stored);
        // Written beside and renamed, so a crash leaves the old queue.
        let part = file.with_extension("json.part");
        let written = text.map_err(std::io::Error::other).and_then(|t| std::fs::write(&part, t));
        if let Err(e) = written.and_then(|()| std::fs::rename(&part, &file)) {
            self.report(format!("Cannot keep the calendar queue: {e}"), cx);
        }
    }

    pub(crate) fn accounts(&self) -> &BTreeMap<Provider, Account> {
        &self.tasks.calendars.stored.accounts
    }

    /// The target of task events: the setting, else the primary calendar of the first account.
    fn task_target(&self) -> Option<(Provider, String)> {
        let target = self.calendar_setting_text("export_calendar");
        if !target.is_empty() {
            let (provider, id) = parse_target(target)?;
            let account = self.accounts().get(&provider)?;
            return account.calendars.iter().any(|c| c.id == id && c.writable).then_some((provider, id));
        }
        self.accounts()
            .iter()
            .find_map(|(p, a)| Some((*p, a.calendars.iter().find(|c| c.primary && c.writable)?.id.clone())))
    }

    fn wanted_task_events(&self) -> Option<BTreeMap<String, Wanted>> {
        let (provider, calendar) = self.task_target()?;
        let reminders = self.calendar_setting_text("export_reminders");
        let reminders: Option<Vec<u32>> =
            (!reminders.is_empty()).then(|| reminders.split(',').filter_map(|m| m.trim().parse().ok()).collect());
        let done = olivin_tasks::notes::statuses();
        let mut out = BTreeMap::new();
        for (path, note) in &self.tasks.index.notes {
            if note.archived || done.iter().any(|s| s.completed && s.value == note.status) {
                continue;
            }
            let Some(date) = note.scheduled.as_ref().or(note.due.as_ref()) else { continue };
            let Some(mut data) = task_event(&note.title, date, note.time_estimate, self.tasks.zone) else { continue };
            data.reminders = reminders.clone();
            let want = Wanted { provider, calendar: calendar.clone(), data, source: path.to_string() };
            out.insert(format!("task:{path}"), want);
        }
        Some(out)
    }

    /// Queues what tasks and time blocks ask of their events. `export`: tasks are sent although they are not sent by
    /// themselves.
    pub(crate) fn reconcile_calendars(&mut self, export: bool) {
        if export || self.calendar_switch("export_auto") {
            if let Some(wanted) = self.wanted_task_events() {
                // A completed task keeps its event; a deleted or archived one loses it.
                let done = olivin_tasks::notes::statuses();
                let index = &self.tasks.index.notes;
                let kept = |link: &Link| {
                    olivin_core::VaultPath::new(&link.source)
                        .and_then(|p| index.get(&p))
                        .is_some_and(|n| !n.archived && done.iter().any(|s| s.completed && s.value == n.status))
                };
                self.tasks.calendars.stored.reconcile("task:", &wanted, |link| !kept(link));
            }
        }
        // Blocks go to Google only.
        if !self.blocks_on() || !self.calendar_switch("blocks_sync") {
            return;
        }
        let provider = Provider::Google;
        let Some(account) = self.accounts().get(&provider) else { return };
        let setting = self.calendar_setting_text("blocks_calendar");
        let target = if setting.is_empty() {
            account.calendars.iter().find(|c| c.primary && c.writable)
        } else {
            let Some((Provider::Google, id)) = parse_target(setting) else { return };
            account.calendars.iter().find(|c| c.id == id && c.writable)
        };
        let Some(calendar) = target.map(|c| c.id.clone()) else { return };
        let mut wanted = BTreeMap::new();
        for (path, blocks) in &self.tasks.blocks {
            for block in blocks {
                let data = EventData {
                    title: block.title.clone(),
                    description: block.description.clone().unwrap_or_default(),
                    start: block.start,
                    end: block.end,
                    ..Default::default()
                };
                let want = Wanted { provider, calendar: calendar.clone(), data, source: path.to_string() };
                wanted.insert(format!("block:{}", block.id), want);
            }
        }
        let root = self.session.vault().root();
        // A daily note that is missing says nothing about its blocks.
        self.tasks.calendars.stored.reconcile("block:", &wanted, |link| {
            olivin_core::VaultPath::new(&link.source).is_some_and(|p| p.to_fs(root).is_file())
        });
    }

    pub(crate) fn export_to_calendar(&mut self, cx: &mut Context<Self>) {
        self.load_calendars();
        if self.task_target().is_none() {
            return self.report("Sign in and choose a calendar first", cx);
        }
        if self.tasks.calendars.running {
            self.tasks.calendars.export_after_sync = true;
            return;
        }
        self.reconcile_calendars(true);
        self.save_calendars(cx);
        self.sync_calendars(cx);
    }

    /// Every second: send what changed, and read the calendars when it is time or the window gets the focus.
    pub(crate) fn calendar_tick(&mut self, cx: &mut Context<Self>) {
        self.load_calendars();
        if self.accounts().is_empty() || self.tasks.calendars.running {
            return;
        }
        let queued = self.tasks.calendars.stored.queue.len();
        let changed = std::mem::take(&mut self.tasks.calendars.changed);
        if changed {
            self.reconcile_calendars(false);
            self.save_calendars(cx);
        }
        let now = Utc::now();
        let minutes = self.calendar_setting_text("cal_minutes").parse::<i64>().ok().filter(|n| *n > 0).unwrap_or(15);
        let active = self.window.update(cx, |_, window, _| window.is_window_active()).unwrap_or(false);
        let focused = active && !std::mem::replace(&mut self.tasks.calendars.active, active);
        self.tasks.calendars.active = active;
        let since = self.tasks.calendars.last.map(|last| (now - last).num_seconds());
        let due = since.is_none_or(|s| s >= minutes.saturating_mul(60));
        // What could not be sent is tried again each minute.
        let retry = queued > 0 && since.is_some_and(|s| s >= 60);
        if due || focused || retry || self.tasks.calendars.stored.queue.len() > queued {
            self.sync_calendars(cx);
        }
    }

    pub(crate) fn sync_calendars(&mut self, cx: &mut Context<Self>) {
        self.load_calendars();
        if self.tasks.calendars.running || self.accounts().is_empty() {
            return;
        }
        let now = Utc::now();
        self.tasks.calendars.running = true;
        self.tasks.calendars.last = Some(now);
        let stored = self.tasks.calendars.stored.clone();
        let events = self.tasks.calendars.events.clone();
        let services = cx.default_global::<Services>().clone();
        let (ids, secrets) = (self.client_ids(), Secrets::of(cx));
        let work = cx.background_spawn(async move {
            Some(runtime().ok()?.block_on(sync_all(stored, events, services, ids, secrets, now)))
        });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| this.calendars_synced(result, cx));
        })
        .detach();
    }

    fn calendars_synced(&mut self, result: Option<Synced>, cx: &mut Context<Self>) {
        self.tasks.calendars.running = false;
        let Some(mut synced) = result else { return self.report("Cannot start the calendar client", cx) };
        let refresh = synced.keep_current_accounts(&self.tasks.calendars);
        let export = std::mem::take(&mut self.tasks.calendars.export_after_sync);
        let waiting = std::mem::take(&mut self.tasks.calendars.waiting);
        let more = !waiting.is_empty();
        synced.stored.queue.extend(waiting);
        for (name, error) in &synced.errors {
            if self.tasks.calendars.errors.get(name) != Some(error) {
                self.report(format!("{name}: {error}"), cx);
            }
        }
        self.tasks.calendars.stored = synced.stored;
        self.tasks.calendars.events = synced.events;
        self.tasks.calendars.errors = synced.errors;
        self.tasks.calendars.changed = true;
        if export {
            self.reconcile_calendars(true);
        }
        if more || refresh || export {
            self.tasks.calendars.last = None;
        }
        self.save_calendars(cx);
        self.refresh_task_tabs(cx);
        cx.notify();
    }

    /// The events of the chosen calendars for the calendar view, without those that are tasks or blocks themselves.
    pub(crate) fn remote_feeds(&self) -> Vec<ics::Event> {
        let linked: BTreeSet<&str> = self.tasks.calendars.stored.links.values().map(|l| l.id.as_str()).collect();
        let mut out = vec![];
        for ((provider, calendar), events) in &self.tasks.calendars.events {
            for event in events.iter().filter(|e| !linked.contains(e.id.as_str())) {
                let data = &event.data;
                out.push(ics::Event {
                    uid: uid(*provider, calendar, &event.id),
                    instance: None,
                    title: data.title.clone(),
                    description: data.description.clone(),
                    location: data.location.clone(),
                    url: event.url.clone(),
                    start: data.start,
                    end: data.end,
                    all_day: data.all_day,
                });
            }
        }
        out
    }

    /// The calendars events can be made in, and the keys of the events that can be changed (with whether each is one of
    /// a series).
    pub(crate) fn remote_editing(&self) -> (Vec<RemoteCalendar>, BTreeMap<String, bool>) {
        let mut calendars = vec![];
        let mut events = BTreeMap::new();
        for (provider, account) in self.accounts() {
            for c in account.calendars.iter().filter(|c| c.chosen && c.writable) {
                let key = format!("{}:{}", provider.key(), c.id);
                calendars.push(RemoteCalendar { key, name: format!("{} ({})", c.name, provider.name()) });
                for event in self.tasks.calendars.events.get(&(*provider, c.id.clone())).into_iter().flatten() {
                    events.insert(uid(*provider, &c.id, &event.id), event.series.is_some());
                }
            }
        }
        (calendars, events)
    }

    /// One change of the calendar view: queued, shown at once, and sent.
    pub(crate) fn remote_change(&mut self, change: &RemoteChange, cx: &mut Context<Self>) {
        self.load_calendars();
        let queued = match change {
            RemoteChange::Create { calendar, title, start, end, all_day } => {
                let Some((provider, calendar)) = parse_target(calendar) else { return };
                let data = EventData {
                    title: title.clone(),
                    start: *start,
                    end: *end,
                    all_day: *all_day,
                    ..Default::default()
                };
                let pending = RemoteEvent { data: data.clone(), ..Default::default() };
                self.tasks.calendars.events.entry((provider, calendar.clone())).or_default().push(pending);
                let (link, id, etag) = (String::new(), String::new(), String::new());
                Queued { provider, calendar, link, id, etag, op: Op::Create(data) }
            }
            RemoteChange::Update { uid, title, start, end } => {
                let Some((provider, calendar, id)) = parse_uid(uid) else { return };
                let events = self.tasks.calendars.events.get_mut(&(provider, calendar.to_owned()));
                let Some(event) = events.into_iter().flatten().find(|e| e.id == id) else {
                    return self.report("The event changed; refresh and try again", cx);
                };
                if let Some(title) = title {
                    event.data.title.clone_from(title);
                }
                (event.data.start, event.data.end) = (*start, *end);
                let (link, id, etag) = (String::new(), id.to_owned(), event.etag.clone());
                Queued { provider, calendar: calendar.into(), link, id, etag, op: Op::Update(event.data.clone()) }
            }
            RemoteChange::Delete { uid, series } => {
                let Some((provider, calendar, id)) = parse_uid(uid) else { return };
                let Some(events) = self.tasks.calendars.events.get_mut(&(provider, calendar.to_owned())) else {
                    return;
                };
                let Some(event) = events.iter().find(|e| e.id == id).cloned() else { return };
                // The whole series is the series' own id, whatever ETag its events have.
                let (target, etag) = match &event.series {
                    Some(master) if *series => (master.clone(), String::new()),
                    _ => (event.id.clone(), event.etag.clone()),
                };
                events.retain(|e| e.id != event.id && !(*series && event.series.is_some() && e.series == event.series));
                let link = String::new();
                Queued { provider, calendar: calendar.into(), link, id: target, etag, op: Op::Delete }
            }
        };
        if self.tasks.calendars.running {
            self.tasks.calendars.waiting.push(queued);
        } else {
            self.tasks.calendars.stored.queue.push(queued);
            self.save_calendars(cx);
            self.sync_calendars(cx);
        }
        self.refresh_task_tabs(cx);
    }

    /// What `tasks.calendars` answers.
    pub(crate) fn calendar_overview(&self) -> Value {
        let of = |provider: Provider| match self.accounts().get(&provider) {
            None => json!({"connected": false}),
            Some(a) => json!({"connected": true, "account": a.name, "connectedAt": a.connected,
                "lastRefresh": a.refreshed,
                "calendars": a.calendars.iter().map(|c| json!({"id": c.id, "name": c.name, "primary": c.primary,
                    "writable": c.writable, "selected": c.chosen})).collect::<Vec<_>>()}),
        };
        let subscriptions: Vec<Value> = self
            .calendar_setting_text("subscriptions")
            .split(';')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .map(|s| json!({"url": s}))
            .collect();
        json!({"google": of(Provider::Google), "microsoft": of(Provider::Microsoft), "subscriptions": subscriptions,
            "errors": self.tasks.calendars.errors})
    }

    /// What `tasks.events` answers.
    pub(crate) fn calendar_events_json(&self, from: Option<NaiveDate>, to: Option<NaiveDate>) -> Value {
        let zone = self.tasks.zone;
        let mut events = vec![];
        let mut sources: BTreeMap<&str, usize> = BTreeMap::new();
        let remote = self.remote_feeds();
        for event in self.tasks.feeds.iter().chain(&remote) {
            if !super::super::api::in_range(event, from, to, zone) {
                continue;
            }
            let source = parse_uid(&event.uid).map_or("subscription", |(p, _, _)| p.key());
            *sources.entry(source).or_default() += 1;
            events.push(json!({"id": event.uid, "title": event.title, "start": event.start, "end": event.end,
                "allDay": event.all_day, "location": event.location, "description": event.description,
                "url": event.url, "provider": source}));
        }
        json!({"total": events.len(), "events": events, "sources": sources})
    }

    /// Opens the browser for the sign-in and takes the account when it comes back.
    pub(crate) fn calendar_sign_in(&mut self, provider: Provider, cx: &mut Context<Self>) {
        self.load_calendars();
        if let Some(cancel) = self.tasks.calendars.cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.tasks.calendars.cancel = Some(cancel.clone());
        let id = self.client_ids().remove(&provider).unwrap_or_default();
        let endpoints = cx.default_global::<Services>().of(provider).clone();
        let secrets = Secrets::of(cx);
        enum Step {
            Open(String),
            Done(Result<(), String>),
        }
        let (send, steps) = async_channel::unbounded();
        let spawned = std::thread::Builder::new().name("olivin-sign-in".into()).spawn(move || {
            let result = secrets.get(&provider.secret_entry()).and_then(|secret| {
                let client = OAuthClient { id, secret: secret.unwrap_or_default() };
                let tokens = sign_in(provider, &endpoints, &client, &cancel, |url| {
                    drop(send.send_blocking(Step::Open(url)));
                })?;
                save_tokens(&secrets, provider, &tokens)
            });
            drop(send.send_blocking(Step::Done(result)));
        });
        if spawned.is_err() {
            return self.report("Cannot start the sign-in", cx);
        }
        cx.spawn(async move |this, cx| {
            while let Ok(step) = steps.recv().await {
                let alive = this.update(cx, |this, cx| match step {
                    Step::Open(url) => cx.open_url(&url),
                    Step::Done(Ok(())) => this.signed_in(provider, cx),
                    Step::Done(Err(e)) => this.report(format!("{}: {e}", provider.name()), cx),
                });
                if alive.is_err() {
                    break;
                }
            }
        })
        .detach();
    }

    pub(crate) fn signed_in(&mut self, provider: Provider, cx: &mut Context<Self>) {
        self.load_calendars();
        let account = self.tasks.calendars.stored.accounts.entry(provider).or_default();
        account.connected = Some(Utc::now());
        self.save_calendars(cx);
        self.report(format!("Signed in to {}", provider.name()), cx);
        let endpoints = cx.default_global::<Services>().of(provider).clone();
        let id = self.client_ids().remove(&provider).unwrap_or_default();
        let secrets = Secrets::of(cx);
        let work = cx.background_spawn(async move {
            let mut session = Session::open(provider, endpoints, id, secrets).ok()?;
            runtime().ok()?.block_on(session.account()).ok()
        });
        cx.spawn(async move |this, cx| {
            let name = work.await;
            let _ = this.update(cx, |this, cx| {
                if let (Some(name), Some(account)) = (name, this.tasks.calendars.stored.accounts.get_mut(&provider)) {
                    account.name = name;
                    this.save_calendars(cx);
                }
                this.sync_calendars(cx);
                cx.notify();
            });
        })
        .detach();
    }

    /// Revokes the token where the provider can, and drops everything of the account. `forget`: the client too.
    pub(crate) fn calendar_disconnect(&mut self, provider: Provider, forget: bool, cx: &mut Context<Self>) {
        self.load_calendars();
        if let Some(cancel) = self.tasks.calendars.cancel.take() {
            cancel.store(true, Ordering::Release);
        }
        let endpoints = cx.default_global::<Services>().of(provider).clone();
        let id = self.client_ids().remove(&provider).unwrap_or_default();
        let secrets = Secrets::of(cx);
        let work = cx.background_spawn(async move {
            let session = Session::open(provider, endpoints.clone(), id, secrets.clone()).ok();
            let revoked = match &session {
                Some(session) => runtime().is_ok_and(|r| r.block_on(session.revoke())),
                None => false,
            };
            let mut gone = secrets.set(&provider.tokens_entry(), "");
            if forget {
                gone = gone.and(secrets.set(&provider.secret_entry(), ""));
            }
            gone.map(|()| revoked || endpoints.revoke.is_none() || session.is_none())
        });
        let state = &mut self.tasks.calendars;
        state.stored.accounts.remove(&provider);
        state.export_after_sync = false;
        state.stored.links.retain(|_, l| l.provider != provider);
        state.stored.queue.retain(|q| q.provider != provider);
        state.waiting.retain(|q| q.provider != provider);
        state.events.retain(|(p, _), _| *p != provider);
        state.errors.retain(|name, _| !name.starts_with(provider.name()));
        if forget {
            self.set_task_setting(&format!("{}_client_id", provider.key()), "".into(), cx);
        }
        self.save_calendars(cx);
        self.refresh_task_tabs(cx);
        cx.spawn(async move |this, cx| {
            let result = work.await;
            let _ = this.update(cx, |this, cx| match result {
                Ok(true) => this.report(format!("{} disconnected", provider.name()), cx),
                Ok(false) => this
                    .report(format!("{} disconnected here; the token could not be revoked there", provider.name()), cx),
                Err(e) => this.report(e, cx),
            });
        })
        .detach();
    }

    pub(crate) fn choose_calendar(&mut self, provider: Provider, id: &str, cx: &mut Context<Self>) {
        let Some(account) = self.tasks.calendars.stored.accounts.get_mut(&provider) else { return };
        let Some(calendar) = account.calendars.iter_mut().find(|c| c.id == id) else { return };
        calendar.chosen = !calendar.chosen;
        if !calendar.chosen {
            self.tasks.calendars.events.remove(&(provider, id.to_owned()));
        }
        self.tasks.calendars.last = None;
        self.save_calendars(cx);
        self.refresh_task_tabs(cx);
    }

    pub(crate) fn show_calendar_accounts(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.load_calendars();
        let workspace = cx.weak_entity();
        let view = cx.new(|cx| Accounts::new(workspace, self, cx));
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

/// The dialog of the accounts: client, sign-in, calendars, and what goes where.
pub(crate) struct Accounts {
    workspace: WeakEntity<Workspace>,
    focus: FocusHandle,
    ids: BTreeMap<Provider, Entity<Editor>>,
    secrets: BTreeMap<Provider, Entity<Editor>>,
    reminders: Entity<Editor>,
    minutes: Entity<Editor>,
}

impl EventEmitter<DismissEvent> for Accounts {}

impl Focusable for Accounts {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Accounts {
    fn new(workspace: WeakEntity<Workspace>, state: &Workspace, cx: &mut Context<Self>) -> Self {
        let field = |key: String, hint: &'static str, cx: &mut Context<Self>| {
            let text = state.calendar_setting_text(&key).to_owned();
            let editor = cx.new(|cx| Editor::single_line(text, hint, cx));
            cx.subscribe(&editor, move |this: &mut Self, editor, event, cx| {
                if matches!(event, EditorEvent::Changed) {
                    let value = editor.read(cx).text().trim().to_owned();
                    let _ = this.workspace.update(cx, |w, cx| w.set_task_setting(&key, value.into(), cx));
                }
            })
            .detach();
            editor
        };
        let ids = Provider::ALL
            .into_iter()
            .map(|p| (p, field(format!("{}_client_id", p.key()), "Client id of your app", cx)))
            .collect();
        let reminders = field("export_reminders".into(), "Calendar default; or minutes: 10,60", cx);
        let minutes = field("cal_minutes".into(), "15", cx);
        let secrets = Provider::ALL
            .into_iter()
            .map(|p| (p, cx.new(|cx| Editor::password("Client secret (kept when empty)", cx))))
            .collect();
        Self { workspace, focus: cx.focus_handle(), ids, secrets, reminders, minutes }
    }

    /// Puts a typed secret into the store and empties the field.
    fn keep_secret(&mut self, provider: Provider, cx: &mut Context<Self>) {
        let Some(field) = self.secrets.get(&provider) else { return };
        let secret = field.read(cx).text().trim().to_owned();
        if secret.is_empty() {
            return;
        }
        if let Err(e) = Secrets::of(cx).set(&provider.secret_entry(), &secret) {
            let _ = self.workspace.update(cx, |w, cx| w.report(e, cx));
            return;
        }
        let empty = cx.new(|cx| Editor::password("Client secret kept", cx));
        self.secrets.insert(provider, empty);
        cx.notify();
    }

    fn button(
        &self,
        id: impl Into<String>,
        label: impl Into<SharedString>,
        cx: &mut Context<Self>,
        click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> impl IntoElement {
        let id: String = id.into();
        let colors = olivin_ui::theme(cx).clone();
        div()
            .id(SharedString::from(id.clone()))
            .debug_selector(move || id.clone())
            .flex_none()
            .px(px(8.))
            .py(px(2.))
            .rounded(olivin_ui::RADIUS_S)
            .bg(colors.control)
            .hover(|s| s.bg(colors.control_hover))
            .cursor_pointer()
            .child(label.into())
            .on_click(cx.listener(move |this, _, _, cx| {
                click(this, cx);
                cx.notify();
            }))
    }
}

impl Render for Accounts {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = olivin_ui::theme(cx).clone();
        let line = || div().flex().flex_wrap().items_center().gap(px(6.));
        let field = |editor: &Entity<Editor>, id: String| {
            div()
                .debug_selector(move || id.clone())
                .flex_1()
                .min_w(px(200.))
                .h(px(26.))
                .px(px(6.))
                .border_1()
                .border_color(colors.border)
                .child(editor.clone())
        };
        let mut body = div()
            .id("calendar-accounts")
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
            .gap(px(8.))
            .child(
                line()
                    .child("Calendar accounts")
                    .child(self.button("cal-close", "Close", cx, |_, cx| cx.emit(DismissEvent))),
            );
        let Some(workspace) = self.workspace.upgrade() else { return div() };
        let (accounts, errors, export, blocks, auto, sync_blocks) = {
            let w = workspace.read(cx);
            (
                w.accounts().clone(),
                w.tasks.calendars.errors.clone(),
                w.calendar_setting_text("export_calendar").to_owned(),
                w.calendar_setting_text("blocks_calendar").to_owned(),
                w.calendar_switch("export_auto"),
                w.calendar_switch("blocks_sync"),
            )
        };
        let time = |at: Option<DateTime<Utc>>| {
            at.map_or_else(|| "never".into(), |t| t.with_timezone(&chrono::Local).format("%F %H:%M").to_string())
        };
        for provider in Provider::ALL {
            let key = provider.key();
            body = body.child(div().pt(px(6.)).child(provider.name()));
            if let (Some(id), Some(secret)) = (self.ids.get(&provider), self.secrets.get(&provider)) {
                body = body
                    .child(line().child(field(id, format!("cal-{key}-id"))))
                    .child(line().child(field(secret, format!("cal-{key}-secret"))));
            }
            let mut actions = line().child(self.button(format!("cal-{key}-signin"), "Sign in", cx, move |this, cx| {
                this.keep_secret(provider, cx);
                let _ = this.workspace.update(cx, |w, cx| w.calendar_sign_in(provider, cx));
            }));
            if accounts.contains_key(&provider) {
                actions = actions
                    .child(self.button(format!("cal-{key}-refresh"), "Refresh", cx, |this, cx| {
                        let _ = this.workspace.update(cx, |w, cx| w.sync_calendars(cx));
                    }))
                    .child(self.button(format!("cal-{key}-disconnect"), "Disconnect", cx, move |this, cx| {
                        let _ = this.workspace.update(cx, |w, cx| w.calendar_disconnect(provider, false, cx));
                    }));
            }
            actions = actions.child(self.button(format!("cal-{key}-forget"), "Forget client", cx, move |this, cx| {
                let _ = this.workspace.update(cx, |w, cx| w.calendar_disconnect(provider, true, cx));
                // Keep the subscription which saves the next client id.
                for field in [this.ids.get(&provider), this.secrets.get(&provider)].into_iter().flatten() {
                    field.update(cx, |editor, cx| editor.set_text(String::new(), cx));
                }
            }));
            body = body.child(actions);
            let Some(account) = accounts.get(&provider) else { continue };
            body = body.child(div().text_color(colors.text_muted).child(format!(
                "{} · connected {} · last refreshed {}",
                account.name,
                time(account.connected),
                time(account.refreshed)
            )));
            for calendar in &account.calendars {
                let id = calendar.id.clone();
                let target = format!("{key}:{id}");
                let mark = if calendar.chosen { "[x]" } else { "[ ]" };
                let mut row = line().child(self.button(
                    format!("cal-choose-{key}-{id}"),
                    format!("{mark} {}", calendar.name),
                    cx,
                    move |this, cx| {
                        let _ = this.workspace.update(cx, |w, cx| w.choose_calendar(provider, &id, cx));
                    },
                ));
                if calendar.writable {
                    let chosen = target.clone();
                    let label = if export == target { "Tasks go here ✓" } else { "Tasks go here" };
                    row = row.child(self.button(format!("cal-tasks-{target}"), label, cx, move |this, cx| {
                        let chosen = chosen.clone();
                        let _ =
                            this.workspace.update(cx, |w, cx| w.set_task_setting("export_calendar", chosen.into(), cx));
                    }));
                    if provider == Provider::Google {
                        let chosen = target.clone();
                        let label = if blocks == target { "Time blocks go here ✓" } else { "Time blocks go here" };
                        row = row.child(self.button(format!("cal-blocks-{target}"), label, cx, move |this, cx| {
                            let chosen = chosen.clone();
                            let _ = this
                                .workspace
                                .update(cx, |w, cx| w.set_task_setting("blocks_calendar", chosen.into(), cx));
                        }));
                    }
                }
                body = body.child(row);
            }
        }
        for (name, error) in errors {
            body = body.child(div().text_color(colors.text_muted).child(format!("{name}: {error}")));
        }
        let switch = |on: bool, label: &str| format!("{} {label}", if on { "[x]" } else { "[ ]" });
        body = body
            .child(self.button("cal-export-auto", switch(auto, "Send tasks by themselves"), cx, move |this, cx| {
                let _ = this.workspace.update(cx, |w, cx| w.set_task_setting("export_auto", (!auto).into(), cx));
            }))
            .child(self.button(
                "cal-blocks-sync",
                switch(sync_blocks, "Send time blocks to Google"),
                cx,
                move |this, cx| {
                    let _ =
                        this.workspace.update(cx, |w, cx| w.set_task_setting("blocks_sync", (!sync_blocks).into(), cx));
                },
            ))
            .child(self.button("cal-export-now", "Send tasks now", cx, |this, cx| {
                let _ = this.workspace.update(cx, |w, cx| w.export_to_calendar(cx));
            }))
            .child(line().child("Reminders").child(field(&self.reminders, "cal-reminders".into())))
            .child(line().child("Refresh every (minutes)").child(field(&self.minutes, "cal-minutes".into())));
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn late_calendar_sync_drops_disconnected_data_and_keeps_new_accounts() {
        let old = Provider::Google;
        let new = Provider::Microsoft;
        let mut current = CalendarState::default();
        current.stored.accounts.insert(new, Account { name: "new".into(), ..Default::default() });
        let mut stale = Synced { stored: Stored::default(), events: BTreeMap::new(), errors: BTreeMap::new() };
        stale.stored.accounts.insert(old, Account::default());
        stale.stored.links.insert("task:n".into(), Link { provider: old, ..Default::default() });
        stale.stored.queue.push(Queued {
            provider: old,
            calendar: "c".into(),
            link: "task:n".into(),
            id: "e".into(),
            etag: "v".into(),
            op: Op::Delete,
        });
        stale.events.insert((old, "c".into()), vec![RemoteEvent::default()]);
        stale.errors.insert(old.name().into(), "stale".into());
        assert!(stale.keep_current_accounts(&current));
        assert_eq!(stale.stored.accounts.len(), 1);
        assert_eq!(stale.stored.accounts[&new].name, "new");
        assert!(stale.stored.links.is_empty());
        assert!(stale.stored.queue.is_empty());
        assert!(stale.events.is_empty());
        assert!(stale.errors.is_empty());
    }

    #[test]
    fn calendar_export_marks_a_day_free_and_a_timed_task_busy() {
        let day = task_event("Day", "2026-03-07", None, chrono_tz::UTC).unwrap();
        let timed = task_event("Call", "2026-03-07T10:00", Some(35), chrono_tz::UTC).unwrap();
        assert_eq!(day.end - day.start, TimeDelta::days(1));
        assert_eq!(timed.end - timed.start, TimeDelta::minutes(35));
        assert_eq!(event_body(Provider::Google, &day)["transparency"], "transparent");
        assert_eq!(event_body(Provider::Microsoft, &day)["showAs"], "free");
        assert_eq!(event_body(Provider::Google, &timed)["transparency"], "opaque");
        assert_eq!(event_body(Provider::Microsoft, &timed)["showAs"], "busy");
    }
}
