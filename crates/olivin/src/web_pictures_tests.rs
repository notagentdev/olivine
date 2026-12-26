use std::fs::{self, File, FileTimes};
use std::io::{BufRead, BufReader, Write};
use std::net::{TcpListener, TcpStream};
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime};

use gpui::{EntityId, TestAppContext, VisualTestContext};
use olivin_editor::WebPicture;

use crate::root::Launch;
use crate::ui_tests::{Fixture, click, opening, repaint, start, workspace};
use crate::workspace::web_pictures::{Limits, Store};

const PNG: &[u8] = include_bytes!("../../../assets/app-icon/png/olivin-16.png");

struct Server {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
    stopped: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Server {
    fn serve(handler: impl Fn(&str, TcpStream) + Send + 'static) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let base = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        let requests = Arc::new(Mutex::new(Vec::new()));
        let stopped = Arc::new(AtomicBool::new(false));
        let (log, stop) = (requests.clone(), stopped.clone());
        let worker = thread::spawn(move || {
            while !stop.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((socket, _)) => {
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
                        if let Some(target) = request.split_whitespace().nth(1) {
                            log.lock().unwrap().push(request.clone());
                            handler(target, socket);
                        }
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

    fn count(&self) -> usize {
        self.requests.lock().unwrap().len()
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

fn png(socket: TcpStream) {
    response(socket, "200 OK", "Content-Type: text/html\r\n", PNG);
}

fn config(folder: &Path) -> Limits {
    Limits::for_test(folder.to_path_buf(), 1024 * 1024, 1024 * 1024, Duration::from_secs(10))
}

#[test]
fn allowed_hosts_and_schemes_are_checked_before_requesting() {
    let limits = Limits::default();
    for address in [
        "http://localhost/p",
        "http://LOCALHOST./p",
        "http://sub.localhost/p.png",
        "http://a.b.LOCALHOST./p.png",
        "http://127.0.0.1/p",
        "http://[::1]/p",
        "http://10.1.2.3/p",
        "http://192.168.0.1/p",
        "http://172.16.0.1/p",
        "http://169.254.1.1/p",
        "http://[::ffff:127.0.0.1]/p",
        "http://100.64.0.1/p.png",
        "http://100.127.255.255/p.png",
        "http://[::ffff:100.64.0.1]/p.png",
        "http://[fe80::1]/p",
        "http://[fc00::1]/p",
        "https://user:pass@example.org/p.png",
        "ftp://example.org/p.png",
        "file:///p.png",
    ] {
        assert!(limits.address(address).is_err(), "accepted {address}");
    }
    for address in [
        "https://example.org/p.png",
        "http://8.8.8.8/p.png",
        "http://100.63.255.255/p.png",
        "http://100.128.0.1/p.png",
        "http://notlocalhost/p.png",
        "http://localhost.example.org/p.png",
    ] {
        assert!(limits.address(address).is_ok(), "refused {address}");
    }
}

#[test]
fn bad_responses_give_short_reasons_and_keep_no_file() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("cache");
    let server = Server::serve(|target, socket| match target {
        "/html" => response(socket, "200 OK", "Content-Type: image/png\r\n", b"<p>Not a picture</p>"),
        "/missing" => response(socket, "404 Not Found", "", b""),
        "/big" => response(
            socket,
            "200 OK",
            "Transfer-Encoding: chunked\r\n",
            b"20\r\n12345678901234567890123456789012\r\n20\r\n12345678901234567890123456789012\r\n0\r\n\r\n",
        ),
        "/ftp" => response(socket, "302 Found", "Location: ftp://example.org/p.png\r\n", b""),
        "/private" => response(socket, "302 Found", "Location: http://10.1.2.3/p.png\r\n", b""),
        "/svg" => response(
            socket,
            "200 OK",
            "",
            br#"<svg xmlns="http://www.w3.org/2000/svg"><image href="file:///secret"/></svg>"#,
        ),
        "/large-svg" => response(
            socket,
            "200 OK",
            "",
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="9000" height="9000"><rect width="1" height="1"/></svg>"#,
        ),
        "/slow" => thread::sleep(Duration::from_millis(300)),
        _ => response(socket, "302 Found", "Location: /redirect\r\n", b""),
    });
    for (path, reason, cap, timeout) in [
        ("/html", "not a supported picture", 256, 2000),
        ("/missing", "404", 256, 2000),
        ("/big", "size limit", 48, 2000),
        ("/ftp", "HTTP and HTTPS", 256, 2000),
        ("/private", "private", 256, 2000),
        ("/svg", "must not link", 256, 2000),
        ("/large-svg", "too large to display", 256, 2000),
        ("/redirect", "Too many", 256, 2000),
        ("/slow", "timed out", 256, 50),
    ] {
        let limits = Limits::for_test(folder.clone(), cap, 2048, Duration::from_millis(timeout));
        let answer = limits.load(&server.url(path));
        assert!(
            matches!(&answer, WebPicture::Failed(message) if message.contains(reason) && message.lines().count() == 1),
            "{path}: {answer:?}"
        );
    }
    assert!(!folder.exists(), "invalid pictures never create the cache");
    assert_eq!(
        server.requests.lock().unwrap().iter().filter(|request| request.starts_with("GET /redirect ")).count(),
        6
    );
}

#[test]
fn a_small_animation_is_kept_but_an_oversized_canvas_is_not() {
    let mut gif = Vec::new();
    let mut encoder = image::codecs::gif::GifEncoder::new(&mut gif);
    for _ in 0..2 {
        encoder.encode(&[100, 150, 200], 1, 1, image::ExtendedColorType::Rgb8).unwrap();
    }
    drop(encoder);
    let mut large = gif.clone();
    large[6..10].copy_from_slice(&[255; 4]); // GIF logical canvas width and height.
    let server = Server::serve(move |target, socket| {
        response(socket, "200 OK", "", if target == "/gif" { &gif } else { &large });
    });
    let dir = tempfile::tempdir().unwrap();
    let limits = config(dir.path());
    assert!(matches!(limits.load(&server.url("/gif")), WebPicture::File(_)));
    assert!(
        matches!(limits.load(&server.url("/large")), WebPicture::Failed(ref reason) if reason.contains("too large to display"))
    );
}

fn picture(answer: WebPicture) -> std::path::PathBuf {
    match answer {
        WebPicture::File(path) => path,
        other => panic!("expected a picture, got {other:?}"),
    }
}

#[test]
fn cache_reuses_fresh_files_expires_old_files_and_evicts_the_oldest_use() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("cache");
    let server = Server::serve(|_, socket| png(socket));
    let limits = Limits::for_test(folder.clone(), 1024 * 1024, (PNG.len() * 2) as u64, Duration::from_secs(10));
    let a = server.url("/a");
    let file = picture(limits.load(&a));
    assert_eq!(file.parent(), Some(folder.as_path()));
    assert_eq!(fs::read(&file).unwrap(), PNG);
    assert_eq!(picture(limits.load(&a)), file);
    assert_eq!(server.count(), 1);
    let old = SystemTime::now() - Duration::from_secs(8 * 86400);
    File::options().write(true).open(&file).unwrap().set_times(FileTimes::new().set_modified(old)).unwrap();
    assert_eq!(picture(limits.load(&a)), file);
    assert_eq!(server.count(), 2);
    let other = picture(limits.load(&server.url("/b")));
    File::options().write(true).open(&file).unwrap().set_times(FileTimes::new().set_accessed(old)).unwrap();
    File::options()
        .write(true)
        .open(&other)
        .unwrap()
        .set_times(FileTimes::new().set_accessed(old + Duration::from_secs(1)))
        .unwrap();
    picture(limits.load(&a)); // a is less recent on disk, but was just used
    let newest = picture(limits.load(&server.url("/c")));
    assert!(file.is_file() && newest.is_file());
    assert!(!other.exists());
    assert_eq!(fs::read_dir(folder).unwrap().count(), 2);
    assert_eq!(server.count(), 4);
}

fn delivered(cx: &VisualTestContext, id: EntityId) -> Vec<(String, WebPicture)> {
    cx.read(|cx| cx.global::<Store>().delivered(id).to_vec())
}

fn wait_until(mut condition: impl FnMut() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !condition() {
        assert!(Instant::now() < deadline, "timed out waiting for the picture");
        thread::sleep(Duration::from_millis(2));
    }
}

#[gpui::test]
fn the_switch_loads_once_and_answers_both_shown_notes_without_blocking_a_frame(cx: &mut TestAppContext) {
    let (release, hold) = mpsc::channel();
    let server = Server::serve(move |_, socket| {
        let _ = hold.recv_timeout(Duration::from_secs(10));
        png(socket);
    });
    let address = server.url("/picture");
    let a = format!("![a]({address})\n\none");
    let b = format!("![[{address}|300]]\n\ntwo");
    let fixture = Fixture::new(&[("a.md", &a), ("b.md", &b)]);
    let cache = fixture.dir.path().join("cache");
    let file = fixture.dir.path().join("settings.json");
    cx.update(|cx| cx.set_global(Store::for_test(config(&cache))));
    let (root, cx) = start(cx, &fixture, Launch { open: vec!["a.md".into()], ..opening(&fixture) });
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file.clone(), cx));
    repaint(cx);
    let active = |cx: &VisualTestContext| cx.read(|cx| workspace.read(cx).note_for_test().unwrap().entity_id());
    let first = active(cx);
    assert!(delivered(cx, first).is_empty());
    assert_eq!(server.count(), 0, "off by default");
    assert!(!crate::settings::load_from(&file).load_web_pictures);

    cx.simulate_keystrokes("secondary-,");
    repaint(cx);
    click(cx, "settings-section-files");
    repaint(cx);
    crate::settings_view_tests::reveal(cx, "settings-web-pictures");
    click(cx, "settings-web-pictures");
    assert!(crate::settings::load_from(&file).load_web_pictures);
    cx.simulate_keystrokes("escape");
    wait_until(|| server.count() == 1);
    repaint(cx);
    assert!(delivered(cx, first).is_empty(), "the frame finished with the response still held");

    cx.update(|window, cx| window.dispatch_action(Box::new(crate::keys::SplitRight), cx));
    repaint(cx);
    click(cx, "row-1");
    let second = active(cx);
    assert_ne!(first, second);
    release.send(()).unwrap();
    wait_until(|| {
        repaint(cx);
        !delivered(cx, first).is_empty() && !delivered(cx, second).is_empty()
    });
    let answer = delivered(cx, first);
    assert_eq!(answer, delivered(cx, second));
    assert_eq!(answer.len(), 1);
    assert_eq!(answer[0].0, address);
    let path = picture(answer[0].1.clone());
    assert_eq!(path.parent(), Some(cache.as_path()));
    assert_eq!(fs::read(path).unwrap(), PNG);

    cx.simulate_keystrokes("secondary-w");
    repaint(cx);
    assert!(delivered(cx, second).is_empty(), "closed editor is no longer subscribed");
    click(cx, "row-1");
    repaint(cx);
    assert_eq!(delivered(cx, active(cx)), answer);
    let requests = server.requests.lock().unwrap();
    assert_eq!(requests.len(), 1);
    for request in requests.iter() {
        let request = request.to_ascii_lowercase();
        assert!(request.starts_with("get /picture ") && request.contains("\r\nuser-agent: olivine\r\n"));
        assert!(!request.contains("\r\ncookie:") && !request.contains("\r\nreferer:"));
    }
}
