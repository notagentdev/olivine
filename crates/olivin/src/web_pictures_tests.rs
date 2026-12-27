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

pub(crate) struct Server {
    base: String,
    requests: Arc<Mutex<Vec<String>>>,
    stopped: Arc<AtomicBool>,
    worker: Option<JoinHandle<()>>,
}

impl Server {
    pub(crate) fn page(html: &'static str) -> Self {
        Self::serve(move |_, socket| response(socket, "200 OK", "Content-Type: text/html\r\n", html.as_bytes()))
    }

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

    pub(crate) fn url(&self, path: &str) -> String {
        format!("{}{path}", self.base)
    }

    pub(crate) fn count(&self) -> usize {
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
    Limits::for_test(folder.to_path_buf(), 1024 * 1024, Duration::from_secs(10))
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
        "/ftp" => response(socket, "302 Found", "Location: ftp://example.org/p.png\r\n", b""),
        "/private" => response(socket, "302 Found", "Location: http://10.1.2.3/p.png\r\n", b""),
        "/svg" => response(
            socket,
            "200 OK",
            "",
            br#"<svg xmlns="http://www.w3.org/2000/svg"><image href="file:///secret"/></svg>"#,
        ),
        "/slow" => thread::sleep(Duration::from_millis(300)),
        _ => response(socket, "302 Found", "Location: /redirect\r\n", b""),
    });
    for (path, reason, timeout) in [
        ("/html", "not a supported picture", 2000),
        ("/missing", "404", 2000),
        ("/ftp", "HTTP and HTTPS", 2000),
        ("/private", "private", 2000),
        ("/svg", "must not link", 2000),
        ("/redirect", "Too many", 2000),
        ("/slow", "timed out", 50),
    ] {
        let limits = Limits::for_test(folder.clone(), 2048, Duration::from_millis(timeout));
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
fn a_picture_too_large_to_draw_is_kept_smaller() {
    let png = |image: image::RgbaImage| {
        let mut bytes = std::io::Cursor::new(Vec::new());
        image.write_to(&mut bytes, image::ImageFormat::Png).unwrap();
        bytes.into_inner()
    };
    let wide = png(image::RgbaImage::new(20_000, 10));
    let mut heavy = png(image::RgbaImage::new(4, 4));
    heavy.resize(21 * 1024 * 1024, 0);
    let heavy_size = heavy.len();
    // An animation of 40 frames of 1,000 by 1,000: 160 MB decoded.
    let mut gif = Vec::new();
    let mut encoder = image::codecs::gif::GifEncoder::new_with_speed(&mut gif, 30);
    for shade in 0..40_u8 {
        encoder.encode(&[shade * 6].repeat(3_000_000), 1000, 1000, image::ExtendedColorType::Rgb8).unwrap();
    }
    drop(encoder);
    let server = Server::serve(move |target, socket| match target {
        "/wide" => response(socket, "200 OK", "", &wide),
        "/heavy" => response(socket, "200 OK", "", &heavy),
        "/svg" => response(
            socket,
            "200 OK",
            "",
            br#"<svg xmlns="http://www.w3.org/2000/svg" width="9000" height="9000"><rect width="1" height="1"/></svg>"#,
        ),
        _ => response(socket, "200 OK", "", &gif),
    });
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("cache");
    let limits = Limits::in_folder_for_test(folder);
    let wide = image::ImageReader::open(picture(limits.load(&server.url("/wide")))).unwrap();
    assert_eq!(wide.with_guessed_format().unwrap().into_dimensions().unwrap(), (8192, 4));
    assert_eq!(fs::metadata(picture(limits.load(&server.url("/heavy")))).unwrap().len(), heavy_size as u64);
    let svg = fs::read(picture(limits.load(&server.url("/svg")))).unwrap();
    assert_eq!(usvg::Tree::from_data(&svg, &usvg::Options::default()).unwrap().size().width(), 4096.);
    let gif = fs::File::open(picture(limits.load(&server.url("/gif")))).unwrap();
    let frames =
        image::AnimationDecoder::into_frames(image::codecs::gif::GifDecoder::new(BufReader::new(gif)).unwrap());
    assert_eq!(frames.count(), 40, "every frame of an animation is there");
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
    let limits = Limits::for_test(folder.clone(), (PNG.len() * 2) as u64, Duration::from_secs(10));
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
    let pictures =
        fs::read_dir(&folder).unwrap().filter(|entry| entry.as_ref().unwrap().file_name() != "addresses.tsv");
    assert_eq!(pictures.count(), 2);
    assert_eq!(server.count(), 4);
}

#[test]
fn a_picture_larger_than_the_cache_is_kept_alone_and_a_slow_server_may_go_on_sending() {
    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("cache");
    let server = Server::serve(|target, mut socket| {
        if target == "/slow" {
            write!(socket, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n", PNG.len()).unwrap();
            for part in PNG.chunks(PNG.len().div_ceil(6)) {
                socket.write_all(part).unwrap();
                socket.flush().unwrap();
                thread::sleep(Duration::from_millis(100));
            }
        } else {
            png(socket);
        }
    });
    let limits = Limits::for_test(folder.clone(), 10, Duration::from_millis(400));
    let first = picture(limits.load(&server.url("/a")));
    assert!(first.is_file());
    let second = picture(limits.load(&server.url("/slow")));
    assert!(second.is_file() && !first.exists());
    assert_eq!(picture(limits.load(&server.url("/slow"))), second);
    assert_eq!(server.count(), 2, "it stays in the cache");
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

#[gpui::test]
fn the_buttons_of_a_web_picture_in_a_note_load_it_or_every_picture_of_its_host(cx: &mut TestAppContext) {
    let server = Server::serve(|_, socket| png(socket));
    let (first, second) = (server.url("/first"), server.url("/second"));
    let note = format!("![[{first}]]\n\n![[{second}]]\n\nnext");
    let fixture = Fixture::new(&[("a.md", &note)]);
    let cache = fixture.dir.path().join("cache");
    let file = fixture.dir.path().join("settings.json");
    cx.update(|cx| cx.set_global(Store::for_test(config(&cache))));
    let (root, cx) = start(cx, &fixture, Launch { open: vec!["a.md".into()], ..opening(&fixture) });
    let workspace = workspace(cx, &root);
    workspace.update(cx, |workspace, cx| workspace.set_settings_file(file.clone(), cx));
    let editor = cx.read(|cx| workspace.read(cx).note_for_test().cloned()).expect("the note");
    editor.update(cx, |editor, cx| editor.move_to_end(cx));
    repaint(cx);
    let buttons = cx.read(|cx| editor.read(cx).web_picture_buttons());
    let labels: Vec<_> = buttons.iter().map(|(label, _, always)| (label.as_str(), *always)).collect();
    assert_eq!(
        labels,
        [
            ("Load this picture", false),
            ("Always from 127.0.0.1", true),
            ("Load this picture", false),
            ("Always from 127.0.0.1", true)
        ]
    );
    assert_eq!(server.count(), 0, "nothing loads before a button is pressed");
    let at = |index: usize| buttons.get(index).map(|(_, bounds, _)| bounds.center()).expect("a button");
    cx.simulate_click(at(0), gpui::Modifiers::none());
    wait_until(|| {
        repaint(cx);
        delivered(cx, editor.entity_id()).len() == 1
    });
    assert_eq!(delivered(cx, editor.entity_id()).first().map(|(address, _)| address.clone()), Some(first.clone()));
    assert!(crate::settings::load_from(&file).web_picture_hosts.is_empty(), "one picture, not its host");

    // The first picture took the place of its box: the box of the second is the one with buttons now.
    let buttons = cx.read(|cx| editor.read(cx).web_picture_buttons());
    assert_eq!(buttons.len(), 2);
    let always = buttons.get(1).map(|(_, bounds, _)| bounds.center()).expect("Always from");
    cx.simulate_click(always, gpui::Modifiers::none());
    wait_until(|| {
        repaint(cx);
        delivered(cx, editor.entity_id()).len() == 2
    });
    assert_eq!(crate::settings::load_from(&file).web_picture_hosts, ["127.0.0.1"]);
    assert_eq!(server.count(), 2);
}
