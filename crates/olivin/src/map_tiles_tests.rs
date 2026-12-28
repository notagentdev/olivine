use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::sync::{Arc, Mutex};
use std::time::Instant;

use gpui::{TestAppContext, VisualTestContext, px, size};
use reqwest::header::HeaderValue;

use super::*;
use crate::root::Launch;
use crate::ui_tests::{Fixture, click, opening, repaint, start};

/// A server on the loopback that answers as long as the test runs and notes what was asked.
fn serve(answer: impl Fn(&str, &str) -> Vec<u8> + Send + 'static) -> (String, Arc<Mutex<Vec<String>>>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let asked = Arc::new(Mutex::new(Vec::new()));
    let (log, root) = (asked.clone(), base.clone());
    std::thread::spawn(move || {
        for socket in listener.incoming() {
            let Ok(mut socket) = socket else { break };
            let mut read = BufReader::new(&socket);
            let mut first = String::new();
            let _ = read.read_line(&mut first);
            let mut line = String::new();
            while read.read_line(&mut line).unwrap_or_default() > 2 {
                line.clear();
            }
            let target = first.split_whitespace().nth(1).unwrap_or_default().to_owned();
            log.lock().unwrap().push(target.clone());
            let body = answer(&root, &target);
            let _ = write!(socket, "HTTP/1.1 200 OK\r\nConnection: close\r\nCache-Control: max-age=60\r\n\r\n");
            let _ = socket.write_all(&body);
        }
    });
    (base, asked)
}

fn png() -> Vec<u8> {
    include_bytes!("../../../assets/app-icon/png/olivin-16.png").to_vec()
}

fn wait(cx: &mut VisualTestContext, mut done: impl FnMut() -> bool) {
    let started = Instant::now();
    while !done() {
        assert!(started.elapsed() < Duration::from_secs(20), "timed out");
        std::thread::sleep(Duration::from_millis(10));
        cx.run_until_parked();
        repaint(cx);
    }
}

fn folders(dir: &std::path::Path) -> Folders {
    Folders {
        cache: Some(dir.join("cache")),
        data: Some(dir.join("data")),
        hosts: Limits::in_folder_for_test(dir.join("pictures")),
    }
}

#[gpui::test]
fn map_tiles_are_asked_for_only_after_the_consent_and_kept(cx: &mut TestAppContext) {
    let (server, asked) = serve(|root, target| match target {
        "/tiles.json" => format!(r#"{{"tiles": ["{root}/t/{{z}}/{{x}}/{{y}}.png"], "tileSize": 256}}"#).into_bytes(),
        _ => png(),
    });
    let base = format!(
        "views:\n  - type: map\n    coordinates: note.at\n    mapTiles: [\"{server}/tiles.json\"]\n    defaultZoom: 3\n"
    );
    let fixture = Fixture::new(&[("R.base", &base), ("P.md", "---\nat: 48.85, 2.35\n---\n")]);
    let own = tempfile::tempdir().unwrap();
    cx.update(|app| app.set_global(MapStore { folders: folders(own.path()), ..MapStore::default() }));
    let launch = Launch { open: vec!["R.base".into()], ..opening(&fixture) };
    let (_, cx) = start(cx, &fixture, launch);
    cx.simulate_resize(size(px(1200.), px(800.)));
    repaint(cx);
    cx.run_until_parked();
    repaint(cx);
    std::thread::sleep(Duration::from_millis(100));
    assert!(asked.lock().unwrap().is_empty(), "no request before the consent");

    click(cx, "base-map-consent");
    wait(cx, || asked.lock().unwrap().iter().any(|target| target.starts_with("/t/3/")));
    wait(cx, || std::fs::read_dir(own.path().join("cache")).is_ok_and(|files| files.count() > 1));
    let consent = std::fs::read_to_string(own.path().join("data").join(CONSENT)).unwrap();
    assert!(consent.contains(&fixture.root.file_name().unwrap().to_string_lossy().into_owned()));
    // A kept answer is read from the disk.
    let before = asked.lock().unwrap().len();
    assert!(load(&folders(own.path()), &format!("{server}/tiles.json")).is_ok());
    assert_eq!(asked.lock().unwrap().len(), before);
}

#[test]
fn map_tiles_are_kept_as_long_as_the_server_allows() {
    let headers = |name: reqwest::header::HeaderName, value: &str| {
        HeaderMap::from_iter([(name, HeaderValue::from_str(value).unwrap())])
    };
    assert_eq!(keep_for(&headers(CACHE_CONTROL, "public, max-age=120")), Some(120));
    assert_eq!(keep_for(&headers(CACHE_CONTROL, "no-store")), None);
    assert_eq!(keep_for(&headers(CACHE_CONTROL, "max-age=0")), None);
    assert_eq!(keep_for(&headers(EXPIRES, "Thu, 01 Jan 1970 00:00:00 GMT")), None);
    assert_eq!(keep_for(&HeaderMap::new()), Some(UNSAID));
    let dir = tempfile::tempdir().unwrap();
    keep(dir.path(), "a", 60, b"tile");
    keep(dir.path(), "b", 0, b"old");
    assert_eq!(kept(dir.path(), "a"), Some(b"tile".to_vec()));
    assert_eq!(kept(dir.path(), "b"), None);
}

#[test]
fn map_tiles_from_local_hosts_are_refused() {
    let folders = Folders { cache: None, data: None, hosts: Limits::default() };
    assert!(load(&folders, "http://127.0.0.1/1/2/3").unwrap_err().contains("private"));
    assert!(load(&folders, "file:///etc/passwd").is_err());
}
