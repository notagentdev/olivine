use std::sync::{Arc, Mutex};

use super::super::http::{Request, Response, Server};
use super::*;
use crate::ui_tests::{Fixture, opening, start, status, workspace};
use gpui::{Entity, Modifiers, TestAppContext, VisualTestContext};
use olivin_task_view::calendar::RemoteChange;

use super::super::super::Workspace;

#[test]
fn pagination_rejects_cycles_and_invalid_links() {
    let first = Url::parse("https://calendar.example/api/events").unwrap();
    for provider in [Provider::Google, Provider::Microsoft] {
        let mut pages = Pages::new(provider, first.clone());
        pages.visit(&first).unwrap();
        let page = match provider {
            Provider::Google => json!({"nextPageToken": "second"}),
            Provider::Microsoft => json!({"@odata.nextLink": "https://calendar.example/api/events?page=second"}),
        };
        let second = pages.next(&page).unwrap().unwrap();
        pages.visit(&second).unwrap();
        assert!(pages.visit(&second).is_err());
        assert!(pages.next(&json!({})).unwrap().is_none());
        let key = if provider == Provider::Google { "nextPageToken" } else { "@odata.nextLink" };
        assert!(pages.next(&json!({(key): 42})).is_err());
        assert!(pages.next(&json!({(key): ""})).is_err());
    }
    let pages = Pages::new(Provider::Microsoft, first);
    assert!(pages.next(&json!({"@odata.nextLink": "not a URL"})).is_err());
    assert!(pages.next(&json!({"@odata.nextLink": "https://other.example/events"})).is_err());
}

const SECRET: &str = "client-secret-7f3a";
const ACCESS: &str = "access-token-91c2";
const REFRESH: &str = "refresh-token-55d0";

/// A provider on the loopback: `answer` gives status and body; every request is kept.
struct Fake {
    _server: Server,
    seen: Arc<Mutex<Vec<Request>>>,
    base: String,
}

impl Fake {
    fn new(answer: impl Fn(&Request) -> (u16, Value) + Send + 'static) -> Self {
        let (send, requests) = async_channel::unbounded();
        let server = Server::start(0, send).unwrap();
        let seen = Arc::new(Mutex::new(vec![]));
        let kept = seen.clone();
        std::thread::spawn(move || {
            while let Ok((request, reply)) = requests.recv_blocking() {
                let (status, body) = answer(&request);
                kept.lock().unwrap().push(request);
                let body = body.to_string();
                drop(reply.send(Response { status, content_type: "application/json", body, origin: None }));
            }
        });
        let base = format!("http://127.0.0.1:{}", server.port);
        Self { _server: server, seen, base }
    }

    fn endpoints(&self) -> Endpoints {
        Endpoints {
            auth: format!("{}/auth", self.base),
            token: format!("{}/token", self.base),
            revoke: Some(format!("{}/revoke", self.base)),
            api: format!("{}/api", self.base),
        }
    }

    fn lines(&self) -> Vec<String> {
        self.seen.lock().unwrap().iter().map(|r| format!("{} {}", r.method, r.path)).collect()
    }

    fn body(&self, method: &str) -> String {
        let seen = self.seen.lock().unwrap();
        let request = seen.iter().rev().find(|r| r.method == method).unwrap();
        String::from_utf8_lossy(&request.body).into_owned()
    }
}

fn token() -> Value {
    json!({"access_token": ACCESS, "refresh_token": REFRESH, "expires_in": 3600})
}

fn google(request: &Request) -> (u16, Value) {
    let event = json!({"id": "e1", "etag": "v1", "summary": "Review",
        "start": {"dateTime": "2026-03-06T13:00:00Z"}, "end": {"dateTime": "2026-03-06T14:00:00Z"}});
    match (request.method.as_str(), request.path.as_str()) {
        (_, "/token") => (200, token()),
        (_, "/revoke") => (200, json!({})),
        ("GET", "/api/calendars/primary") => (200, json!({"id": "me@example.com"})),
        ("GET", "/api/users/me/calendarList") => (
            200,
            json!({"items": [
            {"id": "main", "summary": "Main", "primary": true, "accessRole": "owner"},
            {"id": "broken", "summary": "Broken", "accessRole": "reader"}]}),
        ),
        ("GET", "/api/calendars/main/events") => (200, json!({"items": [event]})),
        ("GET", "/api/calendars/broken/events") => (500, json!({})),
        ("POST", _) => (
            200,
            json!({"id": "new1", "etag": "n1", "start": {"date": "2026-03-07"},
            "end": {"date": "2026-03-08"}}),
        ),
        ("PATCH", _) => (200, event),
        ("DELETE", _) => (204, json!({})),
        _ => (404, json!({})),
    }
}

fn session(fake: &Fake, secrets: &Secrets) -> Session {
    secrets.set(&Provider::Google.secret_entry(), SECRET).unwrap();
    let tokens = Tokens { access: ACCESS.into(), refresh: REFRESH.into(), expires: Utc::now() + TimeDelta::hours(1) };
    save_tokens(secrets, Provider::Google, &tokens).unwrap();
    Session::open(Provider::Google, fake.endpoints(), "client".into(), secrets.clone()).unwrap()
}

fn event(title: &str) -> EventData {
    let start = "2026-03-06T09:00:00Z".parse().unwrap();
    EventData { title: title.into(), start, end: start + TimeDelta::hours(1), ..Default::default() }
}

/// Plays the browser: follows the address with `answer` as the query of the redirect.
fn browser(url: &str, answer: impl Fn(&str) -> String) -> std::thread::JoinHandle<String> {
    let url = Url::parse(url).unwrap();
    let get = |name: &str| url.query_pairs().find(|(k, _)| k == name).map(|(_, v)| v.into_owned()).unwrap();
    assert_eq!(get("code_challenge_method"), "S256");
    let port = Url::parse(&get("redirect_uri")).unwrap().port().unwrap();
    let query = answer(&get("state"));
    std::thread::spawn(move || {
        use std::io::Read as _;
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(stream, "GET /?{query} HTTP/1.1\r\nHost: localhost\r\n\r\n").unwrap();
        let mut page = String::new();
        stream.read_to_string(&mut page).unwrap();
        page
    })
}

fn try_sign_in(fake: &Fake, answer: fn(&str) -> String) -> Result<Tokens, String> {
    let client = OAuthClient { id: "client".into(), secret: SECRET.into() };
    let cancel = AtomicBool::new(false);
    let mut page = None;
    let result = sign_in(Provider::Google, &fake.endpoints(), &client, &cancel, |url| {
        page = Some(browser(&url, answer));
    });
    let page = page.unwrap().join().unwrap();
    for secret in [SECRET, ACCESS, REFRESH] {
        assert!(!page.contains(secret));
        assert!(!result.as_ref().err().is_some_and(|e| e.contains(secret)));
    }
    result
}

#[test]
fn oauth_sign_in_takes_the_code_only_with_its_state() {
    let fake = Fake::new(google);
    let tokens = try_sign_in(&fake, |state| format!("state={state}&code=abc")).unwrap();
    assert_eq!((tokens.access.as_str(), tokens.refresh.as_str()), (ACCESS, REFRESH));
    let form = fake.body("POST");
    assert!(form.contains("code=abc") && form.contains("code_verifier="), "{form}");
    let wrong = try_sign_in(&fake, |_| "state=forged&code=abc".into());
    assert!(wrong.is_err_and(|e| e.contains("does not belong")));
    let refused = try_sign_in(&fake, |state| format!("state={state}&error=access_denied"));
    assert_eq!(refused.err().unwrap(), "The sign-in was refused: access_denied");
    assert_eq!(fake.lines(), ["POST /token"], "no token is asked for without a good answer");
}

#[test]
fn oauth_expired_token_is_renewed_and_a_revoked_one_is_dropped() {
    let fake = Fake::new(google);
    let secrets = Secrets::Memory(Arc::default());
    let mut s = session(&fake, &secrets);
    s.tokens.expires = Utc::now() - TimeDelta::hours(1);
    assert_eq!(runtime().unwrap().block_on(s.account()).unwrap(), "me@example.com");
    assert_eq!(fake.lines(), ["POST /token", "GET /api/calendars/primary"]);

    let gone = Fake::new(|r| match r.path.as_str() {
        "/token" => (400, json!({"error": "invalid_grant"})),
        _ => (401, json!({})),
    });
    let mut s = session(&gone, &secrets);
    let error = runtime().unwrap().block_on(s.calendars()).unwrap_err();
    assert!(matches!(&error, Error::SignIn(m) if m.contains("invalid_grant")), "{error:?}");
    for secret in [SECRET, ACCESS, REFRESH] {
        assert!(!error.text().contains(secret));
    }
    assert_eq!(secrets.get(&Provider::Google.tokens_entry()).unwrap(), None);
}

#[test]
fn calendar_error_is_named_and_the_others_are_read() {
    let fake = Fake::new(google);
    let secrets = Secrets::Memory(Arc::default());
    session(&fake, &secrets);
    let mut stored = Stored::default();
    let calendar = |id: &str| Calendar { id: id.into(), chosen: true, ..Default::default() };
    let account = Account { calendars: vec![calendar("main"), calendar("broken")], ..Default::default() };
    stored.accounts.insert(Provider::Google, account);
    let services = Services { google: fake.endpoints(), microsoft: fake.endpoints() };
    let now = Utc::now();
    let synced = runtime().unwrap().block_on(sync_calendars_of(stored, services, secrets, now));
    assert_eq!(synced.1, ["Google: Broken"]);
    assert_eq!(synced.0, 1);
}

/// The number of events and the names with errors after one sync.
async fn sync_calendars_of(
    stored: Stored,
    services: Services,
    secrets: Secrets,
    now: DateTime<Utc>,
) -> (usize, Vec<String>) {
    let synced = glue::sync_all(stored, BTreeMap::new(), services, BTreeMap::new(), secrets, now).await;
    (synced.events.values().map(Vec::len).sum(), synced.errors.into_keys().collect())
}

fn flush(stored: &mut Stored, fake: &Fake) -> Vec<String> {
    let mut s = session(fake, &Secrets::Memory(Arc::default()));
    runtime().unwrap().block_on(stored.flush(&mut s))
}

fn wanted(title: &str) -> BTreeMap<String, Wanted> {
    let want =
        Wanted { provider: Provider::Google, calendar: "main".into(), data: event(title), source: "a.md".into() };
    BTreeMap::from([("task:a.md".into(), want)])
}

#[test]
fn calendar_offline_change_waits_and_a_missing_note_deletes_nothing() {
    let down = Fake::new(|_| (503, json!({})));
    let mut stored = Stored::default();
    stored.reconcile("task:", &wanted("One"), |_| true);
    stored.reconcile("task:", &wanted("Two"), |_| true);
    assert_eq!(stored.queue.len(), 1, "a waiting change is replaced");
    assert_eq!(flush(&mut stored, &down).len(), 1);
    assert_eq!(stored.queue.len(), 1);
    let text = serde_json::to_string(&stored).unwrap();
    for secret in [SECRET, ACCESS, REFRESH] {
        assert!(!text.contains(secret));
    }

    let up = Fake::new(google);
    assert!(flush(&mut stored, &up).is_empty());
    assert!(stored.queue.is_empty());
    assert_eq!(stored.links["task:a.md"].id, "new1");
    assert!(up.body("POST").contains("Two"));

    stored.reconcile("task:", &BTreeMap::new(), |_| false);
    assert!(stored.queue.is_empty() && stored.links.len() == 1, "absence that is no fact");
    stored.reconcile("task:", &BTreeMap::new(), |_| true);
    assert!(flush(&mut stored, &up).is_empty());
    assert_eq!(up.lines().last().unwrap(), "DELETE /api/calendars/main/events/new1");
}

#[test]
fn calendar_change_on_both_sides_becomes_a_conflict_copy() {
    let fake = Fake::new(|r| if r.method == "PATCH" { (412, json!({})) } else { google(r) });
    let mut stored = Stored::default();
    stored.reconcile("task:", &wanted("One"), |_| true);
    assert!(flush(&mut stored, &fake).is_empty());
    stored.reconcile("task:", &wanted("Mine"), |_| true);
    let problems = flush(&mut stored, &fake);
    assert_eq!(problems.len(), 1);
    assert!(stored.queue.is_empty());
    assert!(fake.body("POST").contains("Mine (conflict)"));
}

#[test]
fn calendar_events_keep_their_times_at_both_providers() {
    let mut data = event("Call");
    data.reminders = Some(vec![10, 60]);
    let google = event_body(Provider::Google, &data);
    assert_eq!(google["reminders"]["overrides"][1]["minutes"], 60);
    assert_eq!(google["start"]["dateTime"], "2026-03-06T09:00:00Z");
    let microsoft = event_body(Provider::Microsoft, &data);
    assert_eq!(microsoft["reminderMinutesBeforeStart"], 60);
    for (provider, mut body) in [(Provider::Google, google), (Provider::Microsoft, microsoft)] {
        body["id"] = "x".into();
        let back = event_of(provider, &body).unwrap().data;
        assert_eq!((back.title.as_str(), back.start, back.end), ("Call", data.start, data.end));
    }
    data.all_day = true;
    assert_eq!(event_body(Provider::Google, &data)["start"]["date"], "2026-03-06");
}

fn setup<'a>(
    cx: &'a mut TestAppContext,
    fake: &Fake,
    files: &[(&str, &str)],
) -> (Fixture, Entity<Workspace>, &'a mut VisualTestContext) {
    let f = Fixture::new(files);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    let services = Services { google: fake.endpoints(), microsoft: fake.endpoints() };
    cx.update(|_, cx| cx.set_global(services));
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        let notes = &mut w.settings.as_mut().unwrap().1.task_notes;
        notes.insert("timezone".into(), "UTC".into());
    });
    (f, ws, cx)
}

fn until(cx: &mut VisualTestContext, done: impl Fn(&mut VisualTestContext) -> bool) {
    for _ in 0..1000 {
        cx.run_until_parked();
        if done(cx) {
            return;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    panic!("nothing happened");
}

fn press(cx: &mut VisualTestContext, id: &'static str) {
    cx.run_until_parked();
    let bounds = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} is not shown"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

/// Every file below `dir`, as one text.
fn all_text(dir: &std::path::Path) -> String {
    let mut out = String::new();
    for entry in std::fs::read_dir(dir).unwrap().flatten() {
        if entry.path().is_dir() {
            out.push_str(&all_text(&entry.path()));
        } else {
            out.push_str(&String::from_utf8_lossy(&std::fs::read(entry.path()).unwrap()));
        }
    }
    out
}

#[gpui::test]
fn calendar_dialog_signs_in_chooses_and_disconnects(cx: &mut TestAppContext) {
    let fake = Fake::new(google);
    let (f, ws, cx) = setup(cx, &fake, &[]);
    ws.update_in(cx, |w, window, cx| w.show_calendar_accounts(window, cx));
    press(cx, "cal-google-id");
    cx.simulate_input("client");
    press(cx, "cal-google-secret");
    cx.simulate_input(SECRET);
    press(cx, "cal-google-signin");
    until(cx, |cx| cx.opened_url().is_some());
    let page = browser(&cx.opened_url().unwrap(), |state| format!("state={state}&code=abc"));
    until(cx, |cx| ws.update(cx, |w, _| w.accounts().get(&Provider::Google).is_some_and(|a| a.refreshed.is_some())));
    page.join().unwrap();
    ws.update(cx, |w, _| {
        assert_eq!(w.accounts()[&Provider::Google].name, "me@example.com");
        assert_eq!(w.remote_feeds().len(), 1);
    });
    press(cx, "cal-choose-google-main");
    ws.update(cx, |w, _| assert!(w.remote_feeds().is_empty()));
    press(cx, "cal-choose-google-main");
    press(cx, "cal-tasks-google:main");
    press(cx, "cal-blocks-google:main");
    press(cx, "cal-export-auto");
    press(cx, "cal-blocks-sync");
    press(cx, "cal-google-refresh");
    ws.update(cx, |w, _| {
        assert_eq!(w.calendar_setting_text("export_calendar"), "google:main");
        assert_eq!(w.calendar_setting_text("blocks_calendar"), "google:main");
    });
    press(cx, "cal-google-disconnect");
    until(cx, |cx| status(cx, &ws).is_some_and(|s| s.contains("disconnected")));
    assert!(fake.lines().contains(&"POST /revoke".to_owned()));
    let secrets = cx.update(|_, cx| Secrets::of(cx));
    assert_eq!(secrets.get("google:tokens").unwrap(), None);
    press(cx, "cal-google-forget");
    until(cx, |_| secrets.get("google:secret").unwrap().is_none());
    ws.update(cx, |w, _| assert!(w.calendar_setting_text("google_client_id").is_empty()));
    press(cx, "cal-google-id");
    cx.simulate_input("replacement");
    cx.run_until_parked();
    ws.update(cx, |w, _| assert_eq!(w.calendar_setting_text("google_client_id"), "replacement"));
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |w, _| w.tasks.dialog.is_none()), "Escape dismisses the account dialog");
    let files = all_text(f.dir.path());
    for secret in [SECRET, ACCESS, REFRESH] {
        assert!(!files.contains(secret), "a secret is in a file");
    }
}

#[gpui::test]
fn calendar_tasks_become_events_and_view_changes_are_sent(cx: &mut TestAppContext) {
    let fake = Fake::new(google);
    let task = "---\ntitle: Plan\nstatus: open\nscheduled: 2026-03-07\ntags:\n  - task\n---\n";
    let (f, ws, cx) = setup(cx, &fake, &[("Plan.md", task)]);
    let secrets = cx.update(|_, cx| Secrets::of(cx));
    session(&fake, &secrets);
    ws.update(cx, |w, cx| {
        w.tasks_changed(&[], true, cx);
        w.signed_in(Provider::Google, cx);
    });
    until(cx, |cx| ws.update(cx, |w, _| w.accounts()[&Provider::Google].refreshed.is_some()));
    ws.update(cx, |w, cx| w.export_to_calendar(cx));
    until(cx, |_| fake.lines().contains(&"POST /api/calendars/main/events".to_owned()));
    assert!(fake.body("POST").contains("\"summary\":\"Plan\""));

    let data = event("Review");
    let id = "remote:google\u{1f}main\u{1f}e1".to_owned();
    let change =
        RemoteChange::Update { uid: id.clone(), title: Some("Retro".into()), start: data.start, end: data.end };
    ws.update(cx, |w, cx| w.remote_change(&change, cx));
    until(cx, |_| fake.lines().iter().any(|l| l == "PATCH /api/calendars/main/events/e1"));
    assert!(fake.body("PATCH").contains("Retro"));
    until(cx, |cx| ws.update(cx, |w, _| !w.remote_feeds().is_empty()));
    ws.update(cx, |w, cx| w.remote_change(&RemoteChange::Delete { uid: id, series: false }, cx));
    until(cx, |_| fake.lines().iter().any(|l| l == "DELETE /api/calendars/main/events/e1"));
    let files = all_text(f.dir.path());
    for secret in [SECRET, ACCESS, REFRESH] {
        assert!(!files.contains(secret), "a secret is in a file");
    }
}

#[gpui::test]
fn calendar_account_fields_survive_the_close_button(cx: &mut TestAppContext) {
    let fake = Fake::new(google);
    let (_fixture, ws, cx) = setup(cx, &fake, &[]);
    ws.update_in(cx, |w, window, cx| w.show_calendar_accounts(window, cx));
    for (field, value) in [("cal-reminders", "10,60"), ("cal-minutes", "30")] {
        press(cx, field);
        cx.simulate_keystrokes("secondary-a");
        cx.simulate_input(value);
        cx.run_until_parked();
    }
    press(cx, "cal-close");
    ws.read_with(cx, |w, _| {
        assert!(w.tasks.dialog.is_none());
        assert_eq!(w.calendar_setting_text("export_reminders"), "10,60");
        assert_eq!(w.calendar_setting_text("cal_minutes"), "30");
    });
}

#[gpui::test]
fn microsoft_calendar_sign_in_export_and_local_disconnect(cx: &mut TestAppContext) {
    let fake = Fake::new(|r| match (r.method.as_str(), r.path.as_str()) {
        ("POST", "/token") => (200, token()),
        ("GET", "/api/me") => (200, json!({"userPrincipalName": "local@example.test"})),
        ("GET", "/api/me/calendars") => (
            200,
            json!({"value": [
                {"id":"work", "name":"Work", "isDefaultCalendar":true, "canEdit":true}
            ]}),
        ),
        ("GET", "/api/me/calendars/work/calendarView") => (200, json!({"value": []})),
        ("POST", "/api/me/calendars/work/events") => {
            let mut answer: Value = serde_json::from_slice(&r.body).unwrap();
            answer["id"] = "remote-1".into();
            answer["@odata.etag"] = "v1".into();
            (201, answer)
        }
        _ => (404, json!({})),
    });
    let task = "---\ntitle: Plan\nstatus: open\nscheduled: 2026-03-07\ntags:\n  - task\n---\n";
    let (f, ws, cx) = setup(cx, &fake, &[("Plan.md", task)]);
    cx.update(|_, app| {
        let mut microsoft = fake.endpoints();
        microsoft.revoke = None;
        app.set_global(Services { google: fake.endpoints(), microsoft });
    });
    ws.update_in(cx, |w, window, cx| {
        w.tasks_changed(&[], true, cx);
        w.show_calendar_accounts(window, cx);
    });
    press(cx, "cal-microsoft-id");
    cx.simulate_input("desktop-client");
    press(cx, "cal-microsoft-signin");
    until(cx, |cx| cx.opened_url().is_some());
    let sign_in = cx.opened_url().unwrap();
    let page = browser(&sign_in, |state| format!("state={state}&code=abc"));
    until(cx, |cx| {
        ws.read_with(cx, |w, _| w.accounts().get(&Provider::Microsoft).is_some_and(|a| a.refreshed.is_some()))
    });
    page.join().unwrap();
    assert_eq!(ws.read_with(cx, |w, _| w.accounts()[&Provider::Microsoft].name.clone()), "local@example.test");
    assert!(!fake.body("POST").contains("client_secret"));
    press(cx, "cal-tasks-microsoft:work");
    press(cx, "cal-export-now");
    until(cx, |_| fake.lines().contains(&"POST /api/me/calendars/work/events".to_owned()));
    let sent: Value = serde_json::from_str(&fake.body("POST")).unwrap();
    assert_eq!(sent["subject"], "Plan");
    assert_eq!(sent["showAs"], "free");
    assert_eq!(sent["isAllDay"], true);
    press(cx, "cal-microsoft-disconnect");
    until(cx, |cx| status(cx, &ws).is_some_and(|s| s.contains("disconnected")));
    let secrets = cx.update(|_, app| Secrets::of(app));
    assert!(secrets.get("microsoft:tokens").unwrap().is_none());
    assert!(!fake.lines().contains(&"POST /revoke".to_owned()));
    ws.read_with(cx, |w, _| assert!(!w.accounts().contains_key(&Provider::Microsoft)));
    let files = all_text(f.dir.path());
    for secret in [ACCESS, REFRESH] {
        assert!(!files.contains(secret));
    }
}

#[gpui::test]
fn google_block_sync_keeps_the_event_when_the_daily_note_is_missing(cx: &mut TestAppContext) {
    let source =
        "---\ntimeblocks:\n  - id: a\n    title: Work\n    startTime: \"09:00\"\n    endTime: \"10:00\"\n---\n";
    let name = "2026-03-07.md";
    let fake = Fake::new(google);
    let (f, ws, cx) = setup(cx, &fake, &[(name, source)]);
    let secrets = cx.update(|_, app| Secrets::of(app));
    session(&fake, &secrets);
    ws.update(cx, |w, cx| {
        w.set_task_setting("timeblocks", true.into(), cx);
        w.set_task_setting("blocks_sync", true.into(), cx);
        w.set_task_setting("blocks_calendar", "google:main".into(), cx);
        w.tasks_changed(&[], true, cx);
        w.signed_in(Provider::Google, cx);
    });
    let refreshed =
        |cx: &VisualTestContext| ws.read_with(cx, |w, _| w.accounts().get(&Provider::Google).and_then(|a| a.refreshed));
    until(cx, |cx| refreshed(cx).is_some());
    let first = refreshed(cx);
    ws.update(cx, |w, cx| w.export_to_calendar(cx));
    until(cx, |cx| refreshed(cx) > first);
    assert!(fake.lines().contains(&"POST /api/calendars/main/events".to_owned()));
    let sent: Value = serde_json::from_str(&fake.body("POST")).unwrap();
    assert_eq!(sent["summary"], "Work");
    assert_eq!(sent["transparency"], "opaque");
    let last = refreshed(cx);
    std::fs::remove_file(f.root.join(name)).unwrap();
    let path = olivin_core::VaultPath::new(name).unwrap();
    ws.update(cx, |w, cx| {
        w.index_blocks(&path, None);
        w.export_to_calendar(cx);
    });
    until(cx, |cx| refreshed(cx) > last);
    assert!(!fake.lines().iter().any(|line| line.starts_with("DELETE ")));
}
