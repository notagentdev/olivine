use std::sync::atomic::AtomicUsize;

use super::*;

/// A server on the loopback that answers every connection with `answer`, and counts them.
fn server(answer: &'static [u8], keep: bool) -> (u16, Arc<AtomicUsize>) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    let reached: Arc<AtomicUsize> = Arc::default();
    let count = reached.clone();
    thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            count.fetch_add(1, Ordering::SeqCst);
            thread::spawn(move || {
                let mut buffer = [0; 1024];
                let _ = stream.read(&mut buffer);
                let _ = stream.write_all(answer);
                if keep {
                    let _ = stream.read(&mut buffer);
                }
            });
        }
    });
    (port, reached)
}

fn blocker(rules: &[&str]) -> Arc<Blocker> {
    let blocker = Blocker::default();
    let own: Vec<String> = rules.iter().map(|rule| (*rule).to_owned()).collect();
    blocker.set_rules(Vec::new(), &own);
    blocker.set_enabled(true);
    blocker.show_page(1, "https://news.test/");
    Arc::new(blocker)
}

fn send(proxy: &Proxy, request: &str) -> TcpStream {
    let mut stream = TcpStream::connect((Ipv4Addr::LOCALHOST, proxy.port())).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    stream.write_all(request.as_bytes()).unwrap();
    stream
}

fn all(mut stream: TcpStream) -> Vec<u8> {
    let mut read = Vec::new();
    stream.read_to_end(&mut read).unwrap();
    read
}

#[test]
fn a_blocked_host_is_refused_and_never_reached() {
    let (port, reached) = server(b"never", false);
    let proxy = Proxy::start(blocker(&["||127.0.0.1^"]), Upstreams::default()).unwrap();
    for request in [
        format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\n\r\n"),
        format!("GET http://127.0.0.1:{port}/a HTTP/1.1\r\n\r\n"),
    ] {
        assert!(all(send(&proxy, &request)).starts_with(b"HTTP/1.1 403"));
    }
    assert_eq!(reached.load(Ordering::SeqCst), 0);
}

#[test]
fn a_plain_request_is_judged_by_its_path_and_an_allowed_one_gets_the_bytes_unchanged() {
    let answer = b"HTTP/1.1 200 OK\r\nX-Odd:  kept \r\n\r\n\x00\x01body";
    let (port, _) = server(answer, false);
    let proxy = Proxy::start(blocker(&["/banner."]), Upstreams::default()).unwrap();
    let request =
        |path: &str| format!("GET http://127.0.0.1:{port}{path} HTTP/1.1\r\nReferer: https://news.test/\r\n\r\n");
    assert!(all(send(&proxy, &request("/banner.png"))).starts_with(b"HTTP/1.1 403"));
    assert_eq!(all(send(&proxy, &request("/photo.png"))), answer);
}

#[test]
fn a_tunnel_passes_the_bytes_of_both_ways() {
    let (port, _) = server(b"pong", false);
    let proxy = Proxy::start(blocker(&[]), Upstreams::default()).unwrap();
    let mut stream = send(&proxy, &format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\n\r\n"));
    let mut established = [0; 39];
    stream.read_exact(&mut established).unwrap();
    assert!(established.starts_with(b"HTTP/1.1 200"));
    stream.write_all(b"ping").unwrap();
    assert_eq!(all(stream), b"pong");
}

#[test]
fn a_broken_connection_and_a_stop_while_bytes_run_end_the_client() {
    let proxy = Proxy::start(blocker(&[]), Upstreams::default()).unwrap();
    // Nothing listens on the port: the client hears that.
    let free = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap().local_addr().unwrap().port();
    assert!(all(send(&proxy, &format!("CONNECT 127.0.0.1:{free} HTTP/1.1\r\n\r\n"))).starts_with(b"HTTP/1.1 502"));

    let (port, _) = server(b"first", true);
    let mut stream = send(&proxy, &format!("CONNECT 127.0.0.1:{port} HTTP/1.1\r\n\r\n"));
    let mut established = [0; 39];
    stream.read_exact(&mut established).unwrap();
    stream.write_all(b"go").unwrap();
    let mut first = [0; 5];
    stream.read_exact(&mut first).unwrap();
    drop(proxy);
    assert!(all(stream).is_empty());
}

#[test]
fn the_proxy_of_the_system_is_used_and_its_exceptions_are_not() {
    let (upstream, reached) = server(b"HTTP/1.1 200 OK\r\n\r\nvia", false);
    let upstreams = Upstreams {
        http: Some(Upstream::Http { host: "127.0.0.1".into(), port: upstream }),
        https: None,
        bypass: vec!["*.direct.test".into()],
    };
    assert!(upstreams.for_host("a.direct.test", false).is_none());
    assert!(upstreams.for_host("localhost", false).is_none());
    let proxy = Proxy::start(blocker(&[]), upstreams).unwrap();
    let answer = all(send(&proxy, "GET http://far.test/x HTTP/1.1\r\n\r\n"));
    assert!(answer.ends_with(b"via"));
    assert_eq!(reached.load(Ordering::SeqCst), 1);
}
