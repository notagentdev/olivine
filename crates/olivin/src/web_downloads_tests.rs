//! Downloads from a server on the loopback.

use std::io::Read;
use std::net::{Ipv4Addr, TcpListener};
use std::sync::mpsc;
use std::time::Instant;

use super::*;

/// Answers one request with `head` and `body`, and gives the head of the request. With `hold`, the connection then
/// stays open until the sender is dropped.
fn serve(head: String, body: &'static [u8], hold: Option<mpsc::Receiver<()>>) -> (String, mpsc::Receiver<String>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = format!("http://127.0.0.1:{}/file", listener.local_addr().unwrap().port());
    let (send, received) = mpsc::channel();
    std::thread::spawn(move || {
        let (mut stream, _) = listener.accept().unwrap();
        let mut buffer = [0; 4096];
        let length = stream.read(&mut buffer).unwrap();
        // Not every test reads the request.
        let _ = send.send(String::from_utf8_lossy(&buffer[..length]).into_owned());
        stream.write_all(head.as_bytes()).unwrap();
        stream.write_all(body).unwrap();
        stream.flush().unwrap();
        if let Some(hold) = hold {
            let _ = hold.recv();
        }
    });
    (address, received)
}

fn ok(length: usize) -> String {
    format!("HTTP/1.1 200 OK\r\nContent-Length: {length}\r\nConnection: close\r\n\r\n")
}

fn request(address: String) -> Request {
    let cookie = Cookie {
        name: "session".into(),
        value: "7".into(),
        domain: "127.0.0.1".into(),
        path: "/".into(),
        secure: false,
    };
    Request { address, page: "http://page.test/a".into(), agent: "Agent".into(), cookies: vec![cookie] }
}

fn wait(done: impl Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(start.elapsed() < Duration::from_secs(10), "timed out");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_file_is_loaded_with_the_cookies_of_the_page_and_ends() {
    let folder = tempfile::tempdir().unwrap();
    let (address, head) = serve(ok(5), b"hello", None);
    let download = Download::start(request(address), folder.path(), "a.txt");
    wait(|| !download.running());
    assert_eq!(download.state(), State::Done);
    assert_eq!(fs::read(&download.path).unwrap(), b"hello");
    assert_eq!(download.progress(), "5 B, done");
    let head = head.recv().unwrap().to_lowercase();
    assert!(head.contains("cookie: session=7"), "{head}");
    assert!(head.contains("user-agent: agent"), "{head}");
}

#[test]
fn a_running_download_shows_how_far_it_is_and_a_stop_takes_the_part_away() {
    let folder = tempfile::tempdir().unwrap();
    let (_hold, held) = mpsc::channel();
    let (address, _) = serve(ok(2000), b"part", Some(held));
    let download = Download::start(request(address), folder.path(), "a.txt");
    wait(|| download.progress() == "4 B of 2.0 KB");
    download.stop();
    wait(|| !download.running());
    assert_eq!(download.state(), State::Stopped);
    assert!(!download.path.exists());
}

#[test]
fn a_taken_name_is_never_written_over() {
    let folder = tempfile::tempdir().unwrap();
    fs::write(folder.path().join("a.txt"), "mine").unwrap();
    let (address, _) = serve(ok(3), b"new", None);
    let download = Download::start(request(address), folder.path(), "../a.txt");
    wait(|| !download.running());
    assert_eq!(download.name, "a (1).txt");
    assert_eq!(fs::read(folder.path().join("a.txt")).unwrap(), b"mine");
    assert_eq!(fs::read(folder.path().join("a (1).txt")).unwrap(), b"new");
}

#[test]
fn a_refused_file_says_why_and_leaves_nothing() {
    let folder = tempfile::tempdir().unwrap();
    let (address, _) = serve("HTTP/1.1 404 No\r\nContent-Length: 0\r\n\r\n".into(), b"", None);
    let download = Download::start(request(address), folder.path(), "a.txt");
    wait(|| !download.running());
    assert_eq!(download.progress(), "The server answered 404");
    assert!(!download.path.exists());
}

#[test]
fn cookies_go_only_where_they_belong() {
    let cookie = |name: &str, domain: &str, path: &str, secure| Cookie {
        name: name.into(),
        value: "1".into(),
        domain: domain.into(),
        path: path.into(),
        secure,
    };
    let cookies = [
        cookie("wide", ".site.test", "/", false),
        cookie("host", "site.test", "/", false),
        cookie("deep", "site.test", "/files", false),
        cookie("safe", "site.test", "/", true),
    ];
    let header = |url: &str| cookie_header(&cookies, &Url::parse(url).unwrap());
    assert_eq!(header("http://site.test/filesx"), "wide=1; host=1");
    assert_eq!(header("https://site.test/files/a"), "wide=1; host=1; deep=1; safe=1");
    assert_eq!(header("http://cdn.site.test/"), "wide=1");
    assert_eq!(header("https://cdn.site.test/files/a"), "wide=1");
    let folder = [cookie("folder", "site.test", "/files/", false)];
    assert_eq!(cookie_header(&folder, &Url::parse("https://site.test/files").unwrap()), "");
    assert_eq!(cookie_header(&folder, &Url::parse("https://site.test/files/a").unwrap()), "folder=1");
    assert_eq!(header("http://othersite.test/"), "");
}

#[test]
fn a_size_reads_well() {
    assert_eq!(size(999), "999 B");
    assert_eq!(size(1_500_000), "1.5 MB");
}
