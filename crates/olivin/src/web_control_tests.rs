//! Headless tests of the web methods of the agent API, with pages whose scripts a function answers.

use std::cell::RefCell;
use std::collections::VecDeque;
use std::rc::Rc;
use std::time::Duration;

use gpui::{AppContext, Entity, TestAppContext, VisualTestContext};
use olivin_agent_api::{Answered, ApiError, ErrorCode, Otherwise, Profile, local_call, new_token};
use olivin_web_view::WebView;
use serde_json::{Map, Value, json};

use super::super::super::{TabKind, Workspace};
use crate::ui_tests::{Fixture, opening, repaint, start, workspace};

const URL: &str = "https://example.com/";

type Scripts = Rc<RefCell<Vec<String>>>;
type Replies = Rc<RefCell<VecDeque<Value>>>;

fn profile(allow: &[&str]) -> Profile {
    Profile {
        name: "test".to_owned(),
        token: new_token().unwrap(),
        allow: allow.iter().map(|rule| (*rule).to_owned()).collect(),
        ask: Vec::new(),
        deny: Vec::new(),
        otherwise: Otherwise::Deny,
    }
}

fn args(pairs: &[(&str, Value)]) -> Map<String, Value> {
    pairs.iter().map(|(key, value)| ((*key).to_owned(), value.clone())).collect()
}

fn setup(cx: &mut TestAppContext, links: bool) -> (Fixture, Entity<Workspace>, &mut VisualTestContext) {
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    ws.update(cx, |ws, cx| {
        ws.set_settings_file(fixture.dir.path().join("settings.json"), cx);
        ws.settings.as_mut().unwrap().1.web_viewer_links = links;
    });
    repaint(cx);
    (fixture, ws, cx)
}

/// A web tab at `URL` whose scripts get the replies in order; `null` drops the script, with none left it waits.
fn page(cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> (Scripts, Replies) {
    let scripts = Scripts::default();
    let replies = Replies::default();
    let (seen, queue) = (scripts.clone(), replies.clone());
    ws.update_in(cx, |ws, window, cx| {
        ws.push_web(URL, window, cx);
        let page = cx.new(|_| {
            WebView::answering(URL, move |script, answer| {
                seen.borrow_mut().push(script.to_owned());
                match queue.borrow_mut().pop_front() {
                    Some(Value::Null) => None,
                    Some(reply) => {
                        answer.try_send(reply.to_string()).unwrap();
                        None
                    }
                    None => Some(answer),
                }
            })
        });
        let web = ws
            .tabs
            .iter_mut()
            .rev()
            .find_map(|tab| match &mut tab.kind {
                TabKind::Web(web) => Some(web),
                _ => None,
            })
            .unwrap();
        web.page = page;
        web.connect(cx);
    });
    repaint(cx);
    (scripts, replies)
}

fn send(
    cx: &mut VisualTestContext,
    ws: &Entity<Workspace>,
    profile: &Profile,
    method: &str,
    params: Map<String, Value>,
) -> Answered {
    let (call, answered) = local_call(profile, method, params).unwrap();
    ws.update_in(cx, |ws, window, cx| ws.handle_agent_call(call, window, cx));
    answered
}

fn call(
    cx: &mut VisualTestContext,
    ws: &Entity<Workspace>,
    method: &str,
    params: &[(&str, Value)],
) -> Result<Value, ApiError> {
    let answered = send(cx, ws, &profile(&["*"]), method, args(params));
    cx.run_until_parked();
    answered.take().expect("the call is answered")
}

fn ok(value: Value) -> Value {
    json!({ "url": URL, "ok": true, "error": null, "value": value })
}

fn snapshot_reply() -> Value {
    ok(json!({
        "title": "Example",
        "loading": false,
        "text": "",
        "entries": [{ "selector": "#go", "role": "button", "name": "Go", "level": 0 }],
        "more": false,
    }))
}

fn code(result: Result<Value, ApiError>) -> ErrorCode {
    result.unwrap_err().code
}

#[test]
fn upload_read_limits_and_rejects_internal_paths() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("file.bin"), [0, 1, 255]).unwrap();
    assert_eq!(super::read_upload(dir.path(), "file.bin").unwrap(), ("file.bin".to_owned(), vec![0, 1, 255]));
    std::fs::write(dir.path().join("large"), vec![0; 1024 * 1024 + 1]).unwrap();
    assert!(super::read_upload(dir.path(), "large").is_err());
    assert!(super::read_upload(dir.path(), ".olivin/secret").is_err());
    assert!(super::read_upload(dir.path(), "../secret").is_err());
    assert!(super::read_upload(dir.path(), ".").is_err());
}

#[cfg(unix)]
#[test]
fn upload_read_rejects_symlinks() {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("file"), b"secret").unwrap();
    std::os::unix::fs::symlink("file", dir.path().join("link")).unwrap();
    assert!(super::read_upload(dir.path(), "link").is_err());
}

#[gpui::test]
fn downloads_are_synchronous_site_scoped_and_do_not_run_scripts(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, true);
    let (scripts, _) = page(cx, &ws);
    let site = profile(&["web.downloads(https://example.com/**)"]);
    let params = args(&[("url", json!(URL))]);
    let expected = json!({"downloads": []});
    let answered = send(cx, &ws, &site, "web.downloads", params.clone());
    assert_eq!(answered.take().unwrap().unwrap(), expected);
    assert!(scripts.borrow().is_empty());

    let other = args(&[("url", json!("https://other.example/"))]);
    assert_eq!(local_call(&site, "web.downloads", other).unwrap_err().code, ErrorCode::PermissionDenied);
    assert_eq!(local_call(&profile(&["*"]), "web.downloads", params).unwrap_err().code, ErrorCode::PermissionDenied);

    let missing = "https://example.com/not-open";
    let answered = send(cx, &ws, &site, "web.downloads", args(&[("url", json!(missing))]));
    assert_eq!(answered.take().unwrap().unwrap_err().code, ErrorCode::NotFound);
    assert!(scripts.borrow().is_empty());
}

#[gpui::test]
fn cancel_download_is_synchronous_and_separately_scoped(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, true);
    let (scripts, _) = page(cx, &ws);
    let site = profile(&["web.cancelDownload(https://example.com/**)"]);
    let params = args(&[("url", json!(URL)), ("id", json!("unknown"))]);
    let answered = send(cx, &ws, &site, "web.cancelDownload", params.clone());
    assert_eq!(answered.take().unwrap().unwrap_err().code, ErrorCode::NotFound);
    let id = ws.update(cx, |ws, _| {
        use super::super::super::web_downloads::{Download, State};
        let page = ws
            .tabs
            .iter()
            .find_map(|tab| match &tab.kind {
                TabKind::Web(web) => Some(web.page.entity_id()),
                _ => None,
            })
            .expect("open web page");
        let mut transfer = Download::synthetic(State::Running);
        transfer.origin = Some((page, URL.to_owned()));
        let id = transfer.id.clone();
        ws.web.downloads.push(transfer);
        id
    });
    let known = args(&[("url", json!(URL)), ("id", json!(id))]);
    for expected in [true, false] {
        let reply = send(cx, &ws, &site, "web.cancelDownload", known.clone());
        assert_eq!(reply.take().unwrap().unwrap(), json!({"requested": expected}));
    }
    assert!(scripts.borrow().is_empty());

    let read_only = profile(&["web.downloads(https://example.com/**)"]);
    assert_eq!(
        local_call(&read_only, "web.cancelDownload", params.clone()).unwrap_err().code,
        ErrorCode::PermissionDenied
    );
    assert_eq!(
        local_call(&profile(&["*"]), "web.cancelDownload", params.clone()).unwrap_err().code,
        ErrorCode::PermissionDenied
    );
    assert_eq!(
        local_call(&site, "web.downloads", args(&[("url", json!(URL))])).unwrap_err().code,
        ErrorCode::PermissionDenied
    );
    let other = args(&[("url", json!("https://other.example/")), ("id", json!("unknown"))]);
    assert_eq!(local_call(&site, "web.cancelDownload", other).unwrap_err().code, ErrorCode::PermissionDenied);
    let missing = args(&[("url", json!("https://example.com/not-open")), ("id", json!("unknown"))]);
    let answered = send(cx, &ws, &site, "web.cancelDownload", missing);
    assert_eq!(answered.take().unwrap().unwrap_err().code, ErrorCode::NotFound);
    let empty = args(&[("url", json!(URL)), ("id", json!(" "))]);
    let answered = send(cx, &ws, &site, "web.cancelDownload", empty);
    assert_eq!(answered.take().unwrap().unwrap_err().code, ErrorCode::InvalidParams);
    assert!(scripts.borrow().is_empty());
}

#[gpui::test]
fn cancel_download_respects_the_web_viewer_setting(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, false);
    let site = profile(&["web.cancelDownload(https://example.com/**)"]);
    let params = args(&[("url", json!(URL)), ("id", json!("unknown"))]);
    let answered = send(cx, &ws, &site, "web.cancelDownload", params);
    assert_eq!(answered.take().unwrap().unwrap_err().code, ErrorCode::Failed);
}

#[gpui::test]
fn downloads_respect_the_web_viewer_setting(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, false);
    let site = profile(&["web.downloads(https://example.com/**)"]);
    let answered = send(cx, &ws, &site, "web.downloads", args(&[("url", json!(URL))]));
    assert_eq!(answered.take().unwrap().unwrap_err().code, ErrorCode::Failed);
}

#[gpui::test]
fn calls_reach_the_page_and_its_refs(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, true);
    let (scripts, replies) = page(cx, &ws);
    replies.borrow_mut().push_back(snapshot_reply());
    assert_eq!(
        call(cx, &ws, "web.snapshot", &[("url", json!(URL))]).unwrap(),
        json!({ "url": URL, "title": "Example", "loading": false, "text": "- button \"Go\" [ref=e1]", "cut": false, "next": null })
    );
    assert!(scripts.borrow().last().unwrap().contains("if (url !== \"https://example.com/\")"));

    replies.borrow_mut().push_back(ok(Value::Null));
    assert_eq!(call(cx, &ws, "web.click", &[("url", json!(URL)), ("ref", json!("e1"))]).unwrap(), json!({}));
    assert!(scripts.borrow().last().unwrap().contains("document.querySelector(\"#go\")"));

    replies.borrow_mut().push_back(ok(json!("Go")));
    let get = [("url", json!(URL)), ("ref", json!("e1")), ("what", json!("text"))];
    assert_eq!(call(cx, &ws, "web.get", &get).unwrap(), json!({ "value": "Go" }));
    let bogus = [("url", json!(URL)), ("ref", json!("e1")), ("what", json!("html"))];
    assert_eq!(code(call(cx, &ws, "web.get", &bogus)), ErrorCode::InvalidParams);
    assert_eq!(code(call(cx, &ws, "web.click", &[("url", json!(URL)), ("ref", json!("e2"))])), ErrorCode::NotFound);

    replies.borrow_mut().push_back(json!({ "url": URL, "ok": false, "error": "no_option", "value": null }));
    let select = [("url", json!(URL)), ("ref", json!("e1")), ("values", json!(["x"]))];
    assert_eq!(code(call(cx, &ws, "web.select", &select)), ErrorCode::NotFound);

    // `wait` looks again every 100 ms until the page says yes.
    let count = scripts.borrow().len();
    replies.borrow_mut().extend([ok(json!(false)), ok(json!(false)), ok(json!(true))]);
    let answered =
        send(cx, &ws, &profile(&["*"]), "web.wait", args(&[("url", json!(URL)), ("selector", json!("#done"))]));
    cx.run_until_parked();
    assert!(answered.take().is_none());
    for _ in 0..2 {
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
    }
    assert_eq!(answered.take().unwrap().unwrap(), json!({}));
    assert_eq!(scripts.borrow().len(), count + 3);

    // `wait` gives up after its timeout.
    replies.borrow_mut().extend([ok(json!(false)), ok(json!(false)), ok(json!(false)), ok(json!(false))]);
    let answered = send(cx, &ws, &profile(&["*"]), "web.wait", args(&[("url", json!(URL)), ("timeout", json!(300))]));
    for _ in 0..3 {
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
    }
    let error = answered.take().unwrap().unwrap_err();
    assert_eq!((error.code, error.message.as_str()), (ErrorCode::Failed, "not there after 300 ms"));
}

#[gpui::test]
fn the_address_decides_permission_and_conflict(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, true);
    let (_scripts, replies) = page(cx, &ws);
    let site = profile(&["web.snapshot(https://example.com/**)"]);
    let other = local_call(&site, "web.snapshot", args(&[("url", json!("https://other.example/"))])).unwrap_err();
    assert_eq!(other.code, ErrorCode::PermissionDenied);

    replies.borrow_mut().push_back(snapshot_reply());
    let answered = send(cx, &ws, &site, "web.snapshot", args(&[("url", json!(URL))]));
    cx.run_until_parked();
    assert!(answered.take().unwrap().is_ok());

    let moved = "https://moved.example/";
    replies.borrow_mut().push_back(json!({ "url": moved, "ok": false, "error": "conflict", "value": null }));
    let error = call(cx, &ws, "web.click", &[("url", json!(URL)), ("ref", json!("e1"))]).unwrap_err();
    assert_eq!((error.code, error.message.as_str()), (ErrorCode::Conflict, "the page is at https://moved.example/"));
    // A page cannot name an address of another origin: the tab stays where the load put it.
    let tabs = call(cx, &ws, "workspace.tabs", &[]).unwrap();
    let urls: Vec<&Value> = tabs.as_array().unwrap().iter().map(|tab| &tab["url"]).collect();
    assert!(urls.contains(&&json!(URL)) && !urls.contains(&&json!(moved)), "{urls:?}");
    // The refs belong to their address; another address finds the active web tab and no ref.
    assert_eq!(code(call(cx, &ws, "web.click", &[("url", json!(moved)), ("ref", json!("e1"))])), ErrorCode::NotFound);
}

#[gpui::test]
fn no_tab_setting_off_stand_in_and_limits(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, false);
    let error = call(cx, &ws, "web.snapshot", &[("url", json!(URL))]).unwrap_err();
    assert_eq!(
        (error.code, error.message.as_str()),
        (ErrorCode::Failed, "web pages in the app are off (the setting web_viewer_links)")
    );
    ws.update(cx, |ws, _| ws.settings.as_mut().unwrap().1.web_viewer_links = true);
    assert_eq!(code(call(cx, &ws, "web.snapshot", &[("url", json!(URL))])), ErrorCode::NotFound);

    ws.update_in(cx, |ws, window, cx| ws.push_web(URL, window, cx));
    repaint(cx);
    let error = call(cx, &ws, "web.snapshot", &[("url", json!(URL))]).unwrap_err();
    assert_eq!((error.code, error.message.as_str()), (ErrorCode::Failed, "No native web view in a test window."));

    // A page that never answers: the call ends after 10 seconds.
    page(cx, &ws);
    let answered = send(cx, &ws, &profile(&["*"]), "web.snapshot", args(&[("url", json!(URL))]));
    cx.run_until_parked();
    cx.executor().advance_clock(Duration::from_millis(9_900));
    cx.run_until_parked();
    assert!(answered.take().is_none());
    cx.executor().advance_clock(Duration::from_millis(200));
    cx.run_until_parked();
    let error = answered.take().unwrap().unwrap_err();
    assert_eq!((error.code, error.message.as_str()), (ErrorCode::Failed, "the page gave no answer in 10 seconds"));

    // A page that ends while a script waits: the call ends at once.
    let answered = send(cx, &ws, &profile(&["*"]), "web.snapshot", args(&[("url", json!(URL))]));
    cx.run_until_parked();
    assert!(answered.take().is_none());
    ws.update_in(cx, |ws, window, cx| {
        let index = ws.active.unwrap();
        ws.close_tab(index, window, cx);
    });
    cx.run_until_parked();
    let error = answered.take().unwrap().unwrap_err();
    assert_eq!(error.code, ErrorCode::Failed);
}

fn wait_for(cx: &mut VisualTestContext, ws: &Entity<Workspace>, url: &str, timeout: u64) -> Answered {
    let answered =
        send(cx, ws, &profile(&["*"]), "web.wait", args(&[("url", json!(url)), ("timeout", json!(timeout))]));
    cx.run_until_parked();
    answered
}

fn tick(cx: &mut VisualTestContext, times: usize) {
    for _ in 0..times {
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
    }
}

fn conflict(at: &str) -> Value {
    json!({ "url": at, "ok": false, "error": "conflict", "value": null })
}

#[gpui::test]
fn wait_asks_again_until_the_page_is_there(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, true);
    let (_scripts, replies) = page(cx, &ws);
    let before = "https://before.example/";

    // Right after `web.open`: a dropped script, then the page before, then the new page.
    replies.borrow_mut().extend([Value::Null, conflict(before), ok(json!(true))]);
    let answered = wait_for(cx, &ws, URL, 1_000);
    assert!(answered.take().is_none());
    tick(cx, 2);
    assert_eq!(answered.take().unwrap().unwrap(), json!({}));

    // Still at another address when the time is over: that address is the error.
    replies.borrow_mut().extend([conflict(before), conflict(before), conflict(before), conflict(before)]);
    let answered = wait_for(cx, &ws, URL, 300);
    tick(cx, 3);
    let error = answered.take().unwrap().unwrap_err();
    assert_eq!((error.code, error.message.as_str()), (ErrorCode::Conflict, "the page is at https://before.example/"));

    // The same address in another spelling ends at once; the url of the call is never normalized.
    replies.borrow_mut().push_back(conflict(URL));
    let answered = wait_for(cx, &ws, "https://example.com", 5_000);
    let error = answered.take().unwrap().unwrap_err();
    assert_eq!((error.code, error.message.as_str()), (ErrorCode::Conflict, "the page is at https://example.com/"));

    // A closed tab ends the wait at once.
    let answered = wait_for(cx, &ws, URL, 5_000);
    assert!(answered.take().is_none());
    ws.update_in(cx, |ws, window, cx| {
        let index = ws.active.unwrap();
        ws.close_tab(index, window, cx);
    });
    cx.run_until_parked();
    let error = answered.take().unwrap().unwrap_err();
    assert_eq!((error.code, error.message.as_str()), (ErrorCode::Failed, "the tab of the page was closed"));
}

#[gpui::test]
fn sensitive_page_actions_require_individual_site_grants(cx: &mut TestAppContext) {
    let (_fixture, ws, cx) = setup(cx, true);
    let (scripts, replies) = page(cx, &ws);
    for (name, extra, result) in [
        ("web.eval", Some(("script", json!("1 + 1"))), json!(2)),
        ("web.cookies", None, json!({"names":["pref"]})),
        ("web.deleteCookie", Some(("name", json!("pref"))), json!({"visible":false})),
        ("web.screenshot", None, json!({"mime":"image/png","width":1,"height":1,"data":"iVBORw=="})),
    ] {
        let mut params = args(&[("url", json!(URL))]);
        if let Some((key, value)) = extra {
            params.insert(key.to_owned(), value);
        }
        assert_eq!(
            local_call(&profile(&["*", "web.*"]), name, params.clone()).unwrap_err().code,
            ErrorCode::PermissionDenied
        );
        let scoped = profile(&[&format!("{name}(https://example.com/**)")]);
        replies.borrow_mut().push_back(ok(result.clone()));
        let answer = send(cx, &ws, &scoped, name, params.clone());
        cx.run_until_parked();
        assert_eq!(answer.take().unwrap().unwrap(), json!({"value":result}));
        let body = scripts.borrow_mut().pop().unwrap();
        assert!(body.contains("if (url !== \"https://example.com/\")"));
        params.insert("url".into(), json!("https://other.example/"));
        assert_eq!(local_call(&scoped, name, params).unwrap_err().code, ErrorCode::PermissionDenied);
    }
    assert!(olivin_web_view::automation::delete_cookie_script(URL, "name; Domain=example.com").is_none());
}

#[gpui::test]
fn upload_reads_only_the_authorized_file_for_the_current_ref(cx: &mut TestAppContext) {
    let (fixture, ws, cx) = setup(cx, true);
    std::fs::write(fixture.root.join("report.txt"), b"report").unwrap();
    let (scripts, replies) = page(cx, &ws);
    replies.borrow_mut().push_back(ok(json!({
        "title":"Example","loading":false,"text":"","more":false,
        "entries":[{"selector":"#attachment","role":"textbox","name":"Attach","level":0}],
    })));
    call(cx, &ws, "web.snapshot", &[("url", json!(URL))]).unwrap();
    let grant = profile(&["web.upload(https://example.com/**)", "files.read(report.txt)"]);
    let mut params = args(&[("url", json!(URL)), ("path", json!("report.txt")), ("ref", json!("e1"))]);
    replies.borrow_mut().push_back(ok(json!({})));
    let answer = send(cx, &ws, &grant, "web.upload", params.clone());
    cx.run_until_parked();
    assert_eq!(answer.take().unwrap().unwrap(), json!({}));
    let script = scripts.borrow_mut().pop().unwrap();
    assert!(script.contains("report.txt") && script.contains("DataTransfer") && script.contains("#attachment"));
    let count = scripts.borrow().len();
    params.insert("ref".into(), json!("e2"));
    let answer = send(cx, &ws, &grant, "web.upload", params);
    cx.run_until_parked();
    assert_eq!(answer.take().unwrap().unwrap_err().code, ErrorCode::NotFound);
    assert_eq!(scripts.borrow().len(), count);
}
