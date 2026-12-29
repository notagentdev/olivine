use super::super::http::{Request, Response, Server};
use super::*;
use crate::ui_tests::{Fixture, opening, start, status, workspace};
use gpui::{Modifiers, TestAppContext, VisualTestContext};

#[test]
fn changing_hooks_cancels_pending_deliveries_and_failure_counts() {
    let mut state = Webhooks::default();
    let pending = Arc::new(AtomicBool::new(false));
    state.pending.push(("same-id".into(), pending.clone()));
    let other = Arc::new(AtomicBool::new(false));
    state.pending.push(("other".into(), other.clone()));
    state.failures.insert("other".into(), 5);
    state.failures.insert("same-id".into(), 10);
    state.cancel_pending("same-id");
    assert!(pending.load(Ordering::SeqCst));
    assert_eq!(state.pending.len(), 1);
    assert!(!state.failures.contains_key("same-id"));
    assert_eq!(state.failures.get("other"), Some(&5));
    assert!(!other.load(Ordering::SeqCst));
    drop(state);
    assert!(other.load(Ordering::SeqCst));
}

/// A receiver on the loopback that answers `status` and keeps what it got.
fn receiver(status: u16) -> (Server, Arc<Mutex<Vec<Request>>>, String) {
    let (send, requests) = async_channel::unbounded();
    let server = Server::start(0, send).unwrap();
    let seen = Arc::new(Mutex::new(vec![]));
    let kept = seen.clone();
    std::thread::spawn(move || {
        while let Ok((request, reply)) = requests.recv_blocking() {
            kept.lock().unwrap().push(request);
            let body = "taken".to_owned();
            drop(reply.send(Response { status, content_type: "text/plain", body, origin: None }));
        }
    });
    let url = format!("http://127.0.0.1:{}/hook", server.port);
    (server, seen, url)
}

fn setup(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, &mut VisualTestContext) {
    let f = Fixture::new(&[]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        w.tasks.webhooks.delays = [1, 1, 1].map(Duration::from_millis);
    });
    (f, ws, cx)
}

fn press(cx: &mut VisualTestContext, id: &'static str) {
    cx.run_until_parked();
    let bounds = cx.debug_bounds(id).unwrap_or_else(|| panic!("{id} is not shown"));
    cx.simulate_click(bounds.center(), Modifiers::none());
    cx.run_until_parked();
}

#[test]
fn webhook_signature_is_hmac_sha256() {
    // RFC 4231, test case 2.
    assert_eq!(
        signature("Jefe", "what do ya want for nothing?"),
        "5bdcc146bf60754e6a042426089575c75a003f089d2739839dec58b964ec3843"
    );
}

#[test]
fn webhook_templates_and_event_lists() {
    let payload = json!({"event": "task.created", "data": {"task": {"title": "Plan", "n": 2}}});
    let template = r#"{"task.created": {"text": "New: ${data.task.title} ${data.task.n} ${data.none}"}}"#;
    assert_eq!(transformed(&payload, Some(template)), r#"{"text":"New: Plan 2 ${data.none}"}"#);
    assert_eq!(transformed(&payload, None), payload.to_string());
    let hook = Webhook { events: "task.created, time.started".into(), ..Default::default() };
    assert!(hook.takes("time.started") && !hook.takes("task.deleted"));
    assert!(Webhook::default().takes("task.deleted"));
}

#[test]
fn webhook_events_name_what_happened_to_a_task() {
    let path = VaultPath::new("a.md").unwrap();
    let old = TaskNote { title: "A".into(), status: "open".into(), ..Default::default() };
    let done = TaskNote { status: "done".into(), archived: true, ..old.clone() };
    let kinds = |a, b| changes(&path, a, b).into_iter().map(|(k, _)| k).collect::<Vec<_>>();
    assert_eq!(kinds(None, Some(&old)), ["task.created"]);
    assert_eq!(kinds(Some(&old), Some(&done)), ["task.updated", "task.completed", "task.archived"]);
    assert_eq!(kinds(Some(&old), None), ["task.deleted"]);
    assert!(kinds(Some(&old), Some(&old)).is_empty());
}

#[gpui::test]
fn webhook_dialog_adds_tests_and_removes_with_a_signed_request(cx: &mut TestAppContext) {
    let (_server, seen, url) = receiver(200);
    let (f, ws, cx) = setup(cx);
    ws.update_in(cx, |w, window, cx| w.show_webhooks(window, cx));
    press(cx, "hook-add");
    press(cx, "hook-0-url");
    cx.simulate_input(&url);
    press(cx, "hook-0-events");
    cx.simulate_input("task.created");
    press(cx, "hook-0-headers");
    cx.simulate_input("X-Mine: yes");
    press(cx, "hook-0-secret");
    cx.simulate_input("sign-secret-42");
    press(cx, "hook-0-keep");
    press(cx, "hook-0-test");
    ws.update(cx, |w, _| assert_eq!(w.tasks.webhooks.deliveries.len(), 1));
    {
        let seen = seen.lock().unwrap();
        let request = seen.last().unwrap();
        let body = String::from_utf8_lossy(&request.body);
        assert_eq!(request.header("x-tasknotes-event"), Some("webhook.test"));
        assert_eq!(request.header("x-mine"), Some("yes"));
        assert_eq!(request.header("x-tasknotes-signature"), Some(signature("sign-secret-42", &body).as_str()));
        assert!(!body.contains("sign-secret-42"));
    }
    let settings = std::fs::read_to_string(f.dir.path().join("settings.json")).unwrap();
    assert!(settings.contains(&url) && !settings.contains("sign-secret-42"), "{settings}");
    press(cx, "hook-0-plain");
    press(cx, "hook-0-test");
    assert_eq!(seen.lock().unwrap().last().unwrap().header("x-tasknotes-signature"), None);
    press(cx, "hook-0-active");
    ws.update(cx, |w, _| assert!(!w.webhooks()[0].active));
    let id = ws.update(cx, |w, _| w.webhooks()[0].id.clone());
    press(cx, "hook-0-remove");
    ws.update(cx, |w, _| assert!(w.webhooks().is_empty()));
    let kept = cx.update(|_, cx| Secrets::of(cx).get(&format!("webhook:{id}"))).unwrap();
    assert_eq!(kept, None);
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(ws.read_with(cx, |w, _| w.tasks.dialog.is_none()));
}

#[gpui::test]
fn webhook_is_tried_four_times_and_switched_off_after_ten_failures(cx: &mut TestAppContext) {
    let (_server, seen, url) = receiver(500);
    let (_f, ws, cx) = setup(cx);
    let hook = Webhook { id: "h".into(), url, active: true, ..Default::default() };
    ws.update(cx, |w, cx| w.set_task_setting("webhooks", serde_json::to_value([&hook]).unwrap(), cx));
    for n in 1..=11 {
        ws.update(cx, |w, cx| w.deliver(hook.clone(), "task.created", &json!({}), cx));
        cx.run_until_parked();
        ws.update(cx, |w, _| assert_eq!(w.webhooks()[0].active, n <= 10, "after {n}"));
    }
    assert_eq!(seen.lock().unwrap().len(), 44);
    ws.update(cx, |w, _| {
        let last = w.tasks.webhooks.deliveries.back().unwrap();
        assert_eq!((last.attempts, last.status, last.success), (4, Some(500), false));
        assert_eq!(last.response, "taken");
    });
    assert!(status(cx, &ws).unwrap().contains("switched off"));
}
