//! The internet for widgets: the rules of a request against a small server on this computer, and the question in a real
//! window on a vault in a temporary folder.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use gpui::{TestAppContext, VisualTestContext, px, size};
use olivin_vault::Trash;
use olivin_widgets::{Message, Post};
use serde_json::{Value, json};

use super::super::TabKind;
use super::*;
use crate::root::{Launch, Root};
use crate::ui_tests::{Fixture, click, opening, path, repaint, start, workspace};

const BITCOIN: &str = "Widgets/Bitcoin.widget";
const HTML: &str = "<!doctype html><p>Bitcoin</p>";

struct Server {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
    stopped: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Server {
    /// Answers every connection on a thread of its own with `handler(target, socket)`.
    fn serve(handler: impl Fn(&str, TcpStream) + Send + Sync + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stopped = Arc::new(AtomicBool::new(false));
        let (log, stop, handler) = (requests.clone(), stopped.clone(), Arc::new(handler));
        let worker = thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((socket, _)) => {
                        let (log, handler) = (log.clone(), handler.clone());
                        thread::spawn(move || {
                            socket.set_nonblocking(false).unwrap();
                            socket.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                            let mut read = BufReader::new(&socket);
                            let mut request = String::new();
                            loop {
                                let mut line = String::new();
                                if read.read_line(&mut line).unwrap_or_default() == 0 || line == "\r\n" {
                                    break;
                                }
                                request.push_str(&line);
                            }
                            if let Some(target) = request.split_whitespace().nth(1).map(str::to_owned) {
                                log.lock().unwrap().push(request.to_ascii_lowercase());
                                handler(&target, socket);
                            }
                        });
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                        thread::sleep(Duration::from_millis(2))
                    }
                    Err(error) => panic!("{error}"),
                }
            }
        });
        Self { base, requests, stopped, worker: Some(worker) }
    }

    fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    fn port(&self) -> &str {
        self.base.rsplit(':').next().unwrap()
    }

    fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
    }

    /// The request for `target`, in lower case.
    fn request(&self, target: &str) -> String {
        let start = format!(" {target} ");
        self.requests.lock().unwrap().iter().find(|request| request.contains(&start)).cloned().unwrap_or_default()
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Relaxed);
        if let Some(worker) = self.worker.take() {
            worker.join().unwrap();
        }
    }
}

fn response(mut socket: TcpStream, status: &str, headers: &str, body: &[u8]) {
    let _ = write!(socket, "HTTP/1.1 {status}\r\nConnection: close\r\n{headers}\r\n");
    let _ = socket.write_all(body);
}

fn ok(socket: TcpStream) {
    response(socket, "200 OK", "Content-Length: 2\r\n", b"42");
}

/// A server that answers once `open` is set.
fn held(open: Arc<AtomicBool>) -> Server {
    Server::serve(move |_, socket| {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !open.load(Ordering::Relaxed) && Instant::now() < deadline {
            thread::sleep(Duration::from_millis(2));
        }
        ok(socket);
    })
}

fn request(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&str>) -> Request {
    Request {
        url: url.to_owned(),
        method: method.to_owned(),
        headers: headers.iter().map(|(name, value)| ((*name).to_owned(), (*value).to_owned())).collect(),
        body: body.map(|body| STANDARD.encode(body.as_bytes())),
    }
}

fn get(rules: &Rules, url: &str, headers: &[(&str, &str)]) -> Result<Reply, String> {
    let (_keep, gone) = async_channel::bounded(1);
    run(rules, request("GET", url, headers, None), gone)
}

fn loopback() -> Rules {
    Rules { loopback: true, ..Rules::default() }
}

fn wait_until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out");
        thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn addresses_that_are_not_https_hold_a_password_or_are_local_are_refused_before_a_request() {
    let rules = Rules {
        loopback: false,
        names: vec![
            ("evil.test".into(), "10.1.2.3".parse().unwrap()),
            ("evil6.test".into(), "fd00::1".parse().unwrap()),
        ],
        ..Rules::default()
    };
    let refused = |url: &str| get(&rules, url, &[]).unwrap_err();
    assert!(refused("http://example.org/").contains("https:"));
    assert!(refused("ftp://example.org/").contains("https:"));
    assert!(refused("https://user:secret@example.org/").contains("name and password"));
    assert!(refused("https://user@example.org/").contains("name and password"));
    for url in [
        "https://localhost/",
        "https://LOCALHOST./",
        "https://a.localhost/",
        "https://127.0.0.1/",
        "https://0.0.0.0/",
        "https://10.1.2.3/",
        "https://172.16.0.1/",
        "https://192.168.1.1/",
        "https://169.254.169.254/",
        "https://100.64.0.1/",
        "https://[::1]/",
        "https://[::]/",
        "https://[fc00::1]/",
        "https://[fe80::1]/",
        "https://[::ffff:10.0.0.1]/",
        "https://evil.test/",
        "https://evil6.test/",
    ] {
        assert_eq!(refused(url), LOCAL, "{url}");
    }
    assert!(refused("not an address").contains("not a valid address"));
}

#[test]
fn a_name_connects_to_exactly_the_address_it_was_checked_with() {
    let server = Server::serve(|_, socket| ok(socket));
    let rules =
        Rules { loopback: true, names: vec![("api.test".into(), "127.0.0.1".parse().unwrap())], ..Rules::default() };
    // `api.test` is in no name server: the request reaches the server only through the checked address.
    let reply = get(&rules, &format!("http://api.test:{}/named", server.port()), &[]).unwrap();
    assert_eq!(reply.status, 200);
    assert!(server.request("/named").contains(&format!("\r\nhost: api.test:{}\r\n", server.port())));
}

#[test]
fn headers_are_left_out_both_ways_and_a_404_is_an_answer() {
    let server = Server::serve(|target, socket| match target {
        "/missing" => response(socket, "404 Not Found", "Content-Length: 4\r\n", b"gone"),
        _ => response(socket, "200 OK", "Set-Cookie: s=1\r\nX-Answer: 1\r\nContent-Length: 2\r\n", b"ok"),
    });
    let rules = loopback();
    let sent = [
        ("Host", "evil.example"),
        ("Cookie", "a=1"),
        ("Content-Length", "99"),
        ("Connection", "upgrade"),
        ("Proxy-Authorization", "secret"),
        ("X-Keep", "yes"),
    ];
    let reply = get(&rules, &server.url("/headers"), &sent).unwrap();
    let seen = server.request("/headers");
    assert!(seen.contains("\r\nx-keep: yes\r\n"), "{seen}");
    for left_out in ["evil.example", "cookie:", "content-length: 99", "connection: upgrade", "proxy-authorization"] {
        assert!(!seen.contains(left_out), "{left_out} in {seen}");
    }
    assert_eq!(reply.status, 200);
    assert_eq!(reply.url, server.url("/headers"));
    assert_eq!(reply.body, STANDARD.encode(b"ok"));
    assert!(reply.headers.contains(&("x-answer".into(), "1".into())));
    assert!(!reply.headers.iter().any(|(name, _)| name == "set-cookie"));

    let missing = get(&rules, &server.url("/missing"), &[]).unwrap();
    assert_eq!((missing.status, missing.body), (404, STANDARD.encode(b"gone")));

    let (_keep, gone) = async_channel::bounded(1);
    let posted = run(&rules, request("post", &server.url("/post"), &[], Some("hello")), gone).unwrap();
    assert_eq!(posted.status, 200);
    let seen = server.request("/post");
    assert!(seen.starts_with("post /post ") && seen.contains("\r\ncontent-length: 5\r\n"), "{seen}");
}

#[test]
fn redirects_are_checked_again_lose_authorization_to_another_host_and_end_after_five() {
    let server = Server::serve(|target, socket| {
        let port = socket.local_addr().unwrap().port();
        let location = match target {
            "/private" => "https://10.1.2.3/x".to_owned(),
            "/localhost" => format!("http://localhost:{port}/x"),
            "/away" => format!("http://other.test:{port}/landed"),
            "/stay" => "/kept".to_owned(),
            "/loop" => "/loop".to_owned(),
            _ => return ok(socket),
        };
        response(socket, "302 Found", &format!("Location: {location}\r\nContent-Length: 0\r\n"), b"");
    });
    let rules =
        Rules { loopback: true, names: vec![("other.test".into(), "127.0.0.1".parse().unwrap())], ..Rules::default() };
    assert_eq!(get(&rules, &server.url("/private"), &[]).unwrap_err(), LOCAL);
    assert_eq!(get(&rules, &server.url("/localhost"), &[]).unwrap_err(), LOCAL);

    let token = [("Authorization", "Bearer t")];
    let away = get(&rules, &server.url("/away"), &token).unwrap();
    assert_eq!(away.url, format!("http://other.test:{}/landed", server.port()));
    assert!(server.request("/away").contains("authorization: bearer t"));
    assert!(!server.request("/landed").contains("authorization"));
    get(&rules, &server.url("/stay"), &token).unwrap();
    assert!(server.request("/kept").contains("authorization: bearer t"));

    assert_eq!(get(&rules, &server.url("/loop"), &[]).unwrap_err(), "Too many redirects");
    assert_eq!(server.requests.lock().unwrap().iter().filter(|request| request.starts_with("get /loop ")).count(), 6);
}

#[test]
fn an_answer_of_more_than_10_mb_arrives_whole() {
    const LONG: usize = 11 * 1024 * 1024;
    let server = Server::serve(|target, mut socket| match target {
        "/said" => response(socket, "200 OK", &format!("Content-Length: {LONG}\r\n"), &vec![b'a'; LONG]),
        _ => {
            let _ = write!(socket, "HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n{LONG:x}\r\n");
            let _ = socket.write_all(&vec![b'a'; LONG]);
            let _ = socket.write_all(b"\r\n0\r\n\r\n");
        }
    });
    for target in ["/said", "/chunked"] {
        assert_eq!(get(&loopback(), &server.url(target), &[]).unwrap().body.len(), LONG.div_ceil(3) * 4, "{target}");
    }
}

#[test]
fn a_slow_server_may_go_on_sending_and_a_silent_one_ends_the_request() {
    let server = Server::serve(|target, mut socket| {
        let _ = socket.write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: 8\r\n\r\n");
        for _ in 0..if target == "/slow" { 8 } else { 1 } {
            let _ = socket.write_all(b"a");
            thread::sleep(Duration::from_millis(150));
        }
        thread::sleep(Duration::from_millis(if target == "/slow" { 0 } else { 900 }));
    });
    let rules = Rules { silence: Duration::from_millis(600), ..loopback() };
    assert_eq!(get(&rules, &server.url("/slow"), &[]).unwrap().body, STANDARD.encode("aaaaaaaa"));
    assert_eq!(get(&rules, &server.url("/silent"), &[]).unwrap_err(), "The server gave no answer");
}

fn open<'a>(cx: &'a mut TestAppContext, fixture: &Fixture) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let launch = Launch { open: vec![BITCOIN.into()], ..opening(fixture) };
    let (root, cx) = start(cx, fixture, launch);
    cx.simulate_resize(size(px(1200.), px(800.)));
    repaint(cx);
    let ws = workspace(cx, &root);
    ws.update(cx, |ws, _| ws.widgets.net.rules.loopback = true);
    (ws, cx)
}

fn tab_frame(cx: &VisualTestContext, ws: &Entity<Workspace>) -> Entity<WidgetFrame> {
    cx.read(|app| {
        let ws = ws.read(app);
        match &ws.tabs.get(ws.active.unwrap()).unwrap().kind {
            TabKind::Widget(tab) => tab.frame.clone(),
            _ => panic!("the active tab is no widget"),
        }
    })
}

fn frame(cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> Entity<WidgetFrame> {
    let frame = cx.update(|window, app| {
        ws.update(app, |ws, cx| ws.widget_frame(&path(BITCOIN), olivin_widgets::DEFAULT_STATE, window, cx))
    });
    repaint(cx);
    frame
}

fn fetch(cx: &mut VisualTestContext, frame: &Entity<WidgetFrame>, id: u64, url: &str) {
    frame.update(cx, |frame, cx| frame.receive(Message::Fetch { id, request: request("GET", url, &[], None) }, cx));
    repaint(cx);
}

/// What the page got for its requests, in order: the status or the sentence.
fn fetched(cx: &VisualTestContext, frame: &Entity<WidgetFrame>) -> Vec<(u64, Result<u16, String>)> {
    cx.read(|app| {
        frame
            .read(app)
            .posts()
            .iter()
            .filter_map(|post| match post {
                Post::Fetched { id, reply: Some(reply), .. } => Some((*id, Ok(reply.status))),
                Post::Fetched { id, error: Some(error), .. } => Some((*id, Err(error.clone()))),
                _ => None,
            })
            .collect()
    })
}

fn question(cx: &VisualTestContext, ws: &Entity<Workspace>, at: &str) -> Option<String> {
    cx.read(|app| ws.read(app).widgets.net.question(&path(at)))
}

fn answers(fixture: &Fixture) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(fixture.dir.path().join("widget-internet.json")).ok()?).ok()
}

/// Whether any file of the vault holds `needle`.
fn in_vault(folder: &std::path::Path, needle: &str) -> bool {
    fs::read_dir(folder).unwrap().flatten().any(|entry| {
        let path = entry.path();
        if path.is_dir() {
            in_vault(&path, needle)
        } else {
            fs::read_to_string(&path).unwrap_or_default().contains(needle)
        }
    })
}

#[gpui::test]
fn the_first_request_asks_once_and_allow_by_mouse_sends_what_waited(cx: &mut TestAppContext) {
    let server = Server::serve(|_, socket| ok(socket));
    let fixture = Fixture::new(&[(BITCOIN, HTML)]);
    let (ws, cx) = open(cx, &fixture);
    let (tab, other, gone) = (tab_frame(cx, &ws), frame(cx, &ws), frame(cx, &ws));
    fetch(cx, &tab, 1, &server.url("/a"));
    fetch(cx, &other, 2, &server.url("/b"));
    fetch(cx, &gone, 3, &server.url("/c"));
    assert_eq!(question(cx, &ws, BITCOIN).as_deref(), Some("Bitcoin wants to use the internet (127.0.0.1)"));
    crate::ui_tests::bounds(cx, "widget-question");
    assert!(fetched(cx, &tab).is_empty() && fetched(cx, &other).is_empty());
    assert_eq!(server.count(), 0);
    drop(gone);
    repaint(cx);

    click(cx, "widget-allow");
    wait_until(|| {
        repaint(cx);
        fetched(cx, &tab).len() == 1 && fetched(cx, &other).len() == 1
    });
    assert_eq!(fetched(cx, &tab), [(1, Ok(200))]);
    assert_eq!(fetched(cx, &other), [(2, Ok(200))]);
    assert_eq!(server.count(), 2, "the request of a frame that is gone is not sent");
    assert_eq!(question(cx, &ws, BITCOIN), None);

    fetch(cx, &tab, 4, &server.url("/d"));
    assert_eq!(question(cx, &ws, BITCOIN), None, "the next request asks nothing");
    wait_until(|| {
        repaint(cx);
        fetched(cx, &tab).len() == 2
    });
    assert_eq!(server.count(), 3);
    assert_eq!(answers(&fixture), Some(json!({BITCOIN: true})));
}

#[gpui::test]
fn dont_allow_refuses_what_waited_and_the_answer_is_kept_outside_the_vault(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(BITCOIN, HTML)]);
    {
        let (ws, window) = open(cx, &fixture);
        let tab = tab_frame(window, &ws);
        fetch(window, &tab, 1, "https://api.coinbase.com/v2/prices/BTC-USD/spot");
        fetch(window, &tab, 2, "https://api.coinbase.com/v2/time");
        assert_eq!(
            question(window, &ws, BITCOIN).as_deref(),
            Some("Bitcoin wants to use the internet (api.coinbase.com)"),
            "the host of the first request"
        );
        click(window, "widget-deny");
        let refused = Err(REFUSED.to_owned());
        assert_eq!(fetched(window, &tab), [(1, refused.clone()), (2, refused)]);
        assert_eq!(question(window, &ws, BITCOIN), None);
        window.update(Root::close_window);
    }
    assert_eq!(answers(&fixture), Some(json!({BITCOIN: false})));
    assert!(!in_vault(&fixture.root, "Bitcoin.widget\": false"));

    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    fetch(cx, &tab, 7, "https://api.coinbase.com/v2/time");
    assert_eq!(fetched(cx, &tab), [(7, Err(REFUSED.to_owned()))]);
    assert_eq!(question(cx, &ws, BITCOIN), None);
}

#[gpui::test]
fn rename_a_folder_that_moves_and_delete_take_the_answer_along(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(BITCOIN, HTML), ("Other/a.md", "")]);
    fs::write(
        fixture.dir.path().join("widget-internet.json"),
        json!({BITCOIN: true, "Other/x.widget": false}).to_string(),
    )
    .unwrap();
    let (ws, cx) = open(cx, &fixture);
    assert!(cx.read(|app| ws.read(app).widgets.net.allowed(&path(BITCOIN))));
    let relocate = |cx: &mut VisualTestContext, from: &str, to: &str| {
        cx.update(|_, app| ws.update(app, |ws, cx| ws.relocate_result(&path(from), &path(to), "move", cx))).unwrap();
        repaint(cx);
    };
    relocate(cx, BITCOIN, "Widgets/Coin.widget");
    assert_eq!(answers(&fixture), Some(json!({"Widgets/Coin.widget": true, "Other/x.widget": false})));
    relocate(cx, "Widgets", "Apps");
    assert_eq!(answers(&fixture), Some(json!({"Apps/Coin.widget": true, "Other/x.widget": false})));
    cx.update(|window, app| ws.update(app, |ws, cx| ws.delete_with_result(&path("Apps"), Trash::Vault, window, cx)))
        .unwrap();
    repaint(cx);
    assert_eq!(answers(&fixture), Some(json!({"Other/x.widget": false})));
}

#[gpui::test]
fn a_file_that_cannot_be_read_is_no_answer_and_is_written_over_with_a_notice(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[(BITCOIN, HTML)]);
    fs::write(fixture.dir.path().join("widget-internet.json"), "{not json").unwrap();
    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    fetch(cx, &tab, 1, "https://api.coinbase.com/");
    assert!(question(cx, &ws, BITCOIN).is_some());
    click(cx, "widget-deny");
    assert_eq!(answers(&fixture), Some(json!({BITCOIN: false})));
    let status = cx.read(|app| ws.read(app).status.clone()).unwrap_or_default();
    assert!(status.contains("could not be read"), "{status}");
}

#[gpui::test]
fn the_menu_allows_and_blocks_and_blocking_ends_nothing_that_runs(cx: &mut TestAppContext) {
    let open_now = Arc::new(AtomicBool::new(false));
    let server = held(open_now.clone());
    let fixture = Fixture::new(&[(BITCOIN, HTML)]);
    let (ws, cx) = open(cx, &fixture);
    let tab = tab_frame(cx, &ws);
    let menu = |cx: &mut VisualTestContext| {
        click(cx, "widget-menu");
        repaint(cx);
        click(cx, "widget-menu-internet");
        repaint(cx);
    };
    menu(cx);
    assert_eq!(answers(&fixture), Some(json!({BITCOIN: true})));
    fetch(cx, &tab, 1, &server.url("/a"));
    assert_eq!(question(cx, &ws, BITCOIN), None);
    wait_until(|| server.count() == 1);

    menu(cx);
    assert_eq!(answers(&fixture), Some(json!({BITCOIN: false})));
    open_now.store(true, Ordering::Relaxed);
    wait_until(|| {
        repaint(cx);
        !fetched(cx, &tab).is_empty()
    });
    assert_eq!(fetched(cx, &tab), [(1, Ok(200))], "the request that ran was not ended");
    fetch(cx, &tab, 2, &server.url("/b"));
    assert_eq!(fetched(cx, &tab).last(), Some(&(2, Err(REFUSED.to_owned()))));
    assert_eq!(server.count(), 1);
}

#[gpui::test]
fn the_seventh_request_waits_and_a_frame_that_goes_ends_its_requests(cx: &mut TestAppContext) {
    let open_now = Arc::new(AtomicBool::new(false));
    let server = held(open_now.clone());
    let fixture = Fixture::new(&[(BITCOIN, HTML)]);
    let (ws, cx) = open(cx, &fixture);
    ws.update(cx, |ws, cx| ws.set_widget_internet(&path(BITCOIN), true, cx));
    let tab = tab_frame(cx, &ws);
    for id in 1..=7 {
        fetch(cx, &tab, id, &server.url(&format!("/{id}")));
    }
    wait_until(|| server.count() == 6);
    thread::sleep(Duration::from_millis(100));
    repaint(cx);
    assert_eq!(server.count(), 6);
    assert_eq!(cx.read(|app| ws.read(app).widgets.net.running()), 6);
    open_now.store(true, Ordering::Relaxed);
    wait_until(|| {
        repaint(cx);
        fetched(cx, &tab).len() == 7
    });
    assert_eq!(server.count(), 7);
    assert!(fetched(cx, &tab).iter().all(|(_, result)| *result == Ok(200)));

    open_now.store(false, Ordering::Relaxed);
    let other = frame(cx, &ws);
    fetch(cx, &other, 1, &server.url("/held"));
    wait_until(|| server.count() == 8);
    assert_eq!(cx.read(|app| ws.read(app).widgets.net.running()), 1);
    drop(other);
    repaint(cx);
    assert_eq!(cx.read(|app| ws.read(app).widgets.net.running()), 0);
    open_now.store(true, Ordering::Relaxed);
}
