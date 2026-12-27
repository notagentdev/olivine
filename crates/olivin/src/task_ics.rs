//! Calendar subscriptions never write to their source. Only replace our own previous export.
use super::Workspace;
use chrono::{Datelike, Utc};
use gpui::{AppContext, Context, Window};
use olivin_core::VaultPath;
use olivin_task_view::calendar::CalendarEvent;
use olivin_tasks::{ics, notes};
use olivin_vault::{Date, VaultError, daily_note_path};
use std::time::Duration;

async fn fetch(url: &str) -> Option<String> {
    let url = reqwest::Url::parse(url).ok()?;
    if !matches!(url.scheme(), "http" | "https") || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    let client = reqwest::Client::builder()
        .read_timeout(Duration::from_secs(20))
        .redirect_policy(reqwest::redirect::Policy::none())
        .build()
        .ok()?;
    let mut request = client.get(url.clone());
    // Credentials stay on this device and are bound to one exact HTTPS endpoint.
    if url.scheme() == "https" && std::env::var("OLIVIN_ICS_URL").as_deref() == Ok(url.as_str()) {
        request = request
            .basic_auth(std::env::var("OLIVIN_ICS_USER").ok()?, Some(std::env::var("OLIVIN_ICS_PASSWORD").ok()?));
    }
    let mut response = request.send().await.ok()?;
    if !response.status().is_success() {
        return None;
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await.ok()? {
        bytes.extend_from_slice(&chunk);
    }
    String::from_utf8(bytes).ok()
}

#[test]
fn subscriptions_reject_malformed_urls_local_schemes_and_embedded_credentials() {
    let runtime = tokio::runtime::Builder::new_current_thread().build().unwrap();
    for url in ["not a url", "file:///calendar.ics", "https://user:pass@example.org/tasks.ics"] {
        assert_eq!(runtime.block_on(fetch(url)), None);
    }
}

#[test]
fn a_calendar_of_more_than_16_mb_is_read() {
    use std::io::{Read, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/tasks.ics", listener.local_addr().unwrap());
    let length = 17 * 1024 * 1024;
    let server = std::thread::spawn(move || {
        let (mut socket, _) = listener.accept().unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            let mut byte = [0];
            socket.read_exact(&mut byte).unwrap();
            request.extend(byte);
        }
        let _ = write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {length}\r\n\r\n");
        let _ = socket.write_all(&vec![b' '; length]);
    });
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    assert_eq!(runtime.block_on(fetch(&url)).map(|text| text.len()), Some(length));
    server.join().unwrap();
}

fn expand(template: &str, event: &ics::Event, subscription: &str) -> String {
    event
        .variables(subscription)
        .into_iter()
        .fold(template.to_owned(), |text, (key, value)| text.replace(&format!("{{{{{key}}}}}"), &value))
}

impl Workspace {
    fn calendar_setting(&self, key: &str) -> &str {
        self.settings.as_ref().and_then(|(_, s)| s.task_notes.get(key)).and_then(|v| v.as_str()).unwrap_or_default()
    }
    pub(super) fn refresh_feeds(&mut self, cx: &mut Context<Self>) {
        let source = self.calendar_setting("subscriptions").to_owned();
        self.tasks.feed_generation = self.tasks.feed_generation.wrapping_add(1);
        let generation = self.tasks.feed_generation;
        if source.is_empty() {
            self.tasks.feeds.clear();
            self.refresh_task_tabs(cx);
            return;
        }
        let zone = self.tasks.zone;
        let root = self.session.vault().root().to_owned();
        let work = cx.background_spawn(async move {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().ok();
            let vault = olivin_vault::Vault::open(root).ok();
            let mut failed = 0;
            let mut events = vec![];
            let today = Utc::now().with_timezone(&zone).date_naive();
            for source in source.split(';').map(str::trim).filter(|s| !s.is_empty()) {
                let text = if ics::Source::url(source, None).is_some() {
                    runtime.as_ref().and_then(|rt| rt.block_on(fetch(source)))
                } else {
                    VaultPath::new(source).and_then(|path| vault.as_ref()?.read(&path).ok())
                };
                if let Some(text) = text.filter(|s| s.contains("BEGIN:VCALENDAR")) {
                    events.extend(ics::parse(&text, today, zone));
                } else {
                    failed += 1;
                }
            }
            (events, failed)
        });
        cx.spawn(async move |this, cx| {
            let (events, failed) = work.await;
            let _ = this.update(cx, |this, cx| {
                if this.tasks.feed_generation != generation {
                    return;
                }
                this.tasks.feeds = events;
                this.refresh_task_tabs(cx);
                if failed > 0 {
                    this.report(format!("Could not load {failed} calendar subscriptions"), cx);
                }
            });
        })
        .detach();
    }
    pub(super) fn export_tasks(&mut self, manual: bool, cx: &mut Context<Self>) {
        let now = Utc::now();
        let Some(path) = VaultPath::new(self.calendar_setting("export_path")).filter(|p| p.extension() == Some("ics"))
        else {
            if manual {
                self.report("Set an .ics export path in Task notes", cx);
            }
            return;
        };
        let flags = self.calendar_setting("export_exclude");
        let settings = ics::Export {
            path: Some(path.clone()),
            interval_minutes: self.calendar_setting("export_minutes").parse().ok(),
            exclude_archived: flags.contains("archived"),
            exclude_completed: flags.contains("completed"),
            require_due: flags.contains("missing due"),
            require_scheduled: flags.contains("missing scheduled"),
        };
        let last = *self.tasks.last_export.get_or_insert(now);
        if !manual && settings.next(last).is_none_or(|next| next > now) {
            return;
        }
        self.tasks.last_export = Some(now);
        let text = ics::export(
            self.tasks.index.notes.iter().map(|(p, n)| (p.as_str(), n)),
            &settings,
            &notes::statuses(),
            now,
        );
        let vault = self.session.vault();
        let result = match vault.read(&path) {
            Ok(old) if old.lines().take(4).any(|line| line == "PRODID:-//Olivine//Tasks//EN") => {
                vault.replace(&path, &old, &text)
            }
            Ok(_) => return self.report(format!("Refusing to overwrite another calendar: {path}"), cx),
            Err(VaultError::Io(error)) if error.kind() == std::io::ErrorKind::NotFound => {
                vault.create_new(&path, &text)
            }
            Err(error) => Err(error),
        };
        match result {
            Ok(()) if manual => {
                self.wrote_file(&path, &text, cx);
                self.report(format!("Exported {path}"), cx)
            }
            Ok(()) => self.wrote_file(&path, &text, cx),
            Err(error) => self.report(format!("{path}: {error}"), cx),
        }
    }
    pub(super) fn calendar_event(&mut self, event: &CalendarEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            CalendarEvent::Refresh => self.refresh_feeds(cx),
            CalendarEvent::Daily { day, create } => {
                let date = Date { year: day.year(), month: day.month() as u8, day: day.day() as u8 };
                let Some(path) = daily_note_path(&self.session.config().daily, date) else { return };
                if !path.to_fs(self.session.vault().root()).exists() {
                    if !create {
                        return;
                    }
                    match self.session.create_new(&path, "") {
                        Ok(change) => {
                            self.wrote_file(&path, "", cx);
                            self.changed(change, cx);
                        }
                        Err(e) => return self.report(format!("{path}: {e}"), cx),
                    }
                }
                self.open_path(&path, window, cx);
            }
            CalendarEvent::Meeting { event, series } => {
                let folder = VaultPath::new(self.calendar_setting("meeting_folder"));
                let render = |s: &str| expand(s, event, self.calendar_setting("subscriptions"));
                let name = match self.calendar_setting("meeting_name") {
                    "" => event.title.clone(),
                    s => render(s),
                }
                .replace(['/', '\\', ':', '*', '?', '"', '<', '>', '|'], "-");
                let body = if let Some(path) = VaultPath::new(self.calendar_setting("meeting_template")) {
                    match self.session.vault().read(&path) {
                        Ok(text) => render(&text),
                        Err(e) => return self.report(format!("{path}: {e}"), cx),
                    }
                } else {
                    render(
                        "# {{icsEventTitle}}\n\n{{icsEventStart}} · {{icsEventLocation}}\n\n{{icsEventDescription}}\n\n{{icsEventUrl}}\n",
                    )
                };
                let id = serde_json::Value::String(event.id(*series));
                let content = format!("---\nicsEventId: [{id}]\ntags: [ics_event]\n---\n{body}");
                match self.session.create_numbered(folder.as_ref(), &name, "md", &content) {
                    Ok((path, change)) => {
                        self.wrote_file(&path, &content, cx);
                        self.changed(change, cx);
                        self.open_path(&path, window, cx);
                    }
                    Err(e) => self.report(format!("Cannot create meeting note: {e}"), cx),
                }
            }
            CalendarEvent::Block { previous, block } => {
                if let Err(e) = self.write_block(previous.as_ref(), block.clone(), cx) {
                    self.report(e, cx)
                }
            }
            CalendarEvent::Undo { redo } => self.undo_blocks(*redo, cx),
            CalendarEvent::Remote(change) => self.remote_change(change, cx),
        }
    }
}
