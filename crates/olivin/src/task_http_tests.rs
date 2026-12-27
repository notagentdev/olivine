use std::io::{Read as _, Write as _};

use super::*;
use crate::ui_tests::{Fixture, disk, opening, start, workspace};
use gpui::{Entity, TestAppContext, VisualTestContext};

const TASK: &str =
    "---\ntitle: Plan\nstatus: open\ntags:\n  - task\nrecurrence: FREQ=DAILY\nscheduled: 2026-03-07\n---\n";

fn setup(cx: &mut TestAppContext) -> (Fixture, Entity<Workspace>, &mut VisualTestContext) {
    let f = Fixture::new(&[("Plan.md", TASK)]);
    let (root, cx) = start(cx, &f, opening(&f));
    let ws = workspace(cx, &root);
    ws.update(cx, |w, cx| {
        w.set_settings_file(f.dir.path().join("settings.json"), cx);
        let notes = &mut w.settings.as_mut().unwrap().1.task_notes;
        notes.insert("timezone".into(), "UTC".into());
        w.tasks_changed(&[], true, cx);
    });
    (f, ws, cx)
}

fn ask(
    ws: &Entity<Workspace>,
    cx: &mut VisualTestContext,
    method: &str,
    target: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> Response {
    let mut request = Request::new(method, target);
    request.headers = headers.iter().map(|(n, v)| (n.to_string(), v.to_string())).collect();
    request.body = body.as_bytes().to_vec();
    let response = ws.update_in(cx, |w, window, cx| w.http_answer(&request, window, cx));
    cx.run_until_parked();
    response
}

/// The body every route takes without complaint about its form.
const BODY: &str = r#"{"text":"Call","title":"New","date":"2026-03-07","conjunction":"and","children":[]}"#;

#[gpui::test]
fn methods_of_every_http_path_need_the_token_and_a_known_origin(cx: &mut TestAppContext) {
    let (_f, ws, cx) = setup(cx);
    ws.update(cx, |w, cx| w.copy_http_token(false, cx));
    let token = cx.read_from_clipboard().unwrap().text().unwrap();
    let bearer = format!("Bearer {token}");
    let authorized = [("authorization", bearer.as_str())];
    for (method, route) in ROUTES {
        let method = method.to_uppercase();
        let target = route.replace("{id}", "Plan.md");
        let without = ask(&ws, cx, &method, &target, &[], BODY);
        assert_eq!(without.status, 401, "{method} {target} without a token");
        let wrong = ask(&ws, cx, &method, &target, &[("authorization", "Bearer no")], BODY);
        assert_eq!(wrong.status, 401, "{method} {target} with a wrong token");
        let foreign = [("authorization", bearer.as_str()), ("origin", "https://evil.example")];
        let foreign = ask(&ws, cx, &method, &target, &foreign, BODY);
        assert_eq!(foreign.status, 403, "{method} {target} from a foreign page");
        assert_eq!(foreign.origin, None);
    }
    for (method, route) in ROUTES {
        // Delete last, so that the task is there for the others.
        if *method == "delete" {
            continue;
        }
        let method = method.to_uppercase();
        let target = route.replace("{id}", "Plan.md");
        let with = ask(&ws, cx, &method, &target, &authorized, BODY);
        assert_ne!(with.status, 401, "{method} {target}");
        assert_ne!(with.body.contains("No such route"), true, "{method} {target}");
        assert!(!with.body.contains(&token), "{method} {target} shows the token");
    }
    for target in ["/api/health", "/api/tasks", "/api/tasks/Plan.md", "/api/stats", "/api/calendars/events"] {
        let got = ask(&ws, cx, "GET", target, &authorized, "");
        assert_eq!(got.status, 200, "{target}: {}", got.body);
        assert!(got.body.contains("\"success\":true"), "{target}");
    }
    let made = ask(&ws, cx, "POST", "/api/tasks", &authorized, r#"{"title":"From the API"}"#);
    assert_eq!(made.status, 201, "{}", made.body);
    let hook = ask(&ws, cx, "POST", "/api/webhooks", &authorized, r#"{"url":"http://x"}"#);
    assert_eq!(hook.status, 403);
    ws.update(cx, |w, _| assert!(w.webhooks().is_empty()));
    let gone = ask(&ws, cx, "DELETE", "/api/tasks/Plan.md", &authorized, "");
    assert_eq!(gone.status, 200, "{}", gone.body);
}

#[gpui::test]
fn methods_of_the_http_server_answer_on_the_loopback_when_switched_on(cx: &mut TestAppContext) {
    let (f, ws, cx) = setup(cx);
    ws.update(cx, |w, cx| w.sync_http(cx));
    ws.update(cx, |w, _| assert_eq!(w.http_port(), None, "off by default"));
    ws.update(cx, |w, cx| {
        w.set_task_setting("http_port", "0".into(), cx);
        w.set_task_setting("http_api", true.into(), cx);
        w.set_task_setting("http_origins", "https://mine.example".into(), cx);
        w.sync_http(cx);
    });
    let port = ws.update(cx, |w, _| w.http_port()).unwrap();
    let token = cx.update(|_, cx| Secrets::of(cx).get(TOKEN)).unwrap().unwrap();
    assert!(!std::fs::read_to_string(f.dir.path().join("settings.json")).unwrap().contains(&token));
    assert!(!disk(&f, "Plan.md").contains(&token));
    let client = std::thread::spawn(move || {
        let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
        write!(
            stream,
            "GET /api/health HTTP/1.1\r\nOrigin: https://mine.example\r\nAuthorization: Bearer {token}\r\n\r\n"
        )
        .unwrap();
        let mut answer = String::new();
        stream.read_to_string(&mut answer).unwrap();
        answer
    });
    for _ in 0..1000 {
        cx.run_until_parked();
        if client.is_finished() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let answer = client.join().unwrap();
    assert!(answer.starts_with("HTTP/1.1 200 OK"), "{answer}");
    assert!(answer.contains("Access-Control-Allow-Origin: https://mine.example"));
    ws.update(cx, |w, cx| {
        w.set_task_setting("http_api", false.into(), cx);
        w.sync_http(cx);
        assert_eq!(w.http_port(), None);
    });
}

#[test]
fn methods_of_other_origins_are_refused() {
    for origin in ["http://localhost:3000", "http://127.0.0.1", "https://[::1]:8", "chrome-extension://abc"] {
        assert!(origin_allowed(origin, ""), "{origin}");
    }
    for origin in ["https://evil.example", "http://localhost.evil.example", "http://127.0.0.1@evil", "null"] {
        assert!(!origin_allowed(origin, ""), "{origin}");
    }
    assert!(origin_allowed("https://mine.example", "https://a.b, https://mine.example/"));
}
