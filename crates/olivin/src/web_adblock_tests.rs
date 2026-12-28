//! The lists, from a server on the loopback; the proxy settings of the systems.

use std::io::{Read, Write};
use std::net::{Ipv4Addr, TcpListener};

use super::*;

/// A server that answers each request with the next of `bodies`.
fn serve(bodies: &'static [(u16, &'static str)]) -> String {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = format!("http://127.0.0.1:{}/list.txt", listener.local_addr().unwrap().port());
    std::thread::spawn(move || {
        for (status, body) in bodies {
            let (mut stream, _) = listener.accept().unwrap();
            let _ = stream.read(&mut [0; 4096]).unwrap();
            let head = format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len());
            stream.write_all(head.as_bytes()).unwrap();
            stream.write_all(body.as_bytes()).unwrap();
        }
    });
    address
}

#[test]
fn a_list_is_loaded_once_until_it_expires_and_a_failure_keeps_the_old_state() {
    let folder = tempfile::tempdir().unwrap();
    let address = serve(&[(200, "! Expires: 2 days\n||ads.test^\n"), (500, ""), (200, "<html>sign in</html>")]);
    let now = SystemTime::now();
    let first = refresh(folder.path(), &address, now, false);
    assert!(first.fresh);
    assert!(first.said.ends_with("loaded now"), "{}", first.said);

    let day = Duration::from_secs(24 * 60 * 60);
    let again = refresh(folder.path(), &address, now + day, false);
    assert!(!again.fresh);
    assert_eq!(again.said, "2 lines");

    let expired = refresh(folder.path(), &address, now + 3 * day, false);
    assert_eq!(expired.text, first.text);
    assert_eq!(expired.said, "Not loaded: the server answered 500; the old state is kept");

    let page = refresh(folder.path(), &address, now, true);
    assert_eq!(page.text, first.text);
    assert!(page.said.contains("gave no list"), "{}", page.said);
}

#[test]
fn a_list_that_never_came_says_so() {
    let folder = tempfile::tempdir().unwrap();
    let loaded = refresh(folder.path(), &serve(&[(404, "")]), SystemTime::now(), false);
    assert!(loaded.text.is_none());
    assert!(loaded.said.ends_with("there is no old state"), "{}", loaded.said);
}

#[test]
fn the_proxy_of_macos_is_read() {
    let text = "<dictionary> {\n  ExceptionsList : <array> {\n    0 : *.local\n  }\n  HTTPEnable : 1\n  HTTPPort : 8080\n  HTTPProxy : proxy.test\n  HTTPSEnable : 0\n  SOCKSEnable : 1\n  SOCKSPort : 1080\n  SOCKSProxy : socks.test\n}\n";
    let upstreams = from_scutil(text).unwrap();
    assert_eq!(upstreams.http, Some(Upstream::Http { host: "proxy.test".into(), port: 8080 }));
    assert_eq!(upstreams.https, Some(Upstream::Socks { host: "socks.test".into(), port: 1080 }));
    assert_eq!(upstreams.bypass, ["*.local"]);
    assert_eq!(from_scutil("  ProxyAutoConfigEnable : 1\n"), Err(AUTOMATIC));
}

#[test]
fn the_proxy_of_windows_is_read() {
    let text = "    ProxyEnable    REG_DWORD    0x1\n    ProxyServer    REG_SZ    proxy.test:3128\n    ProxyOverride    REG_SZ    *.local;<local>\n";
    let upstreams = from_registry(text).unwrap();
    assert_eq!(upstreams.https, Some(Upstream::Http { host: "proxy.test".into(), port: 3128 }));
    assert_eq!(upstreams.bypass, ["*.local"]);
    assert_eq!(from_registry("    ProxyEnable    REG_DWORD    0x0\n"), Ok(Upstreams::default()));
    assert_eq!(from_registry("    AutoConfigURL    REG_SZ    http://x.test/pac\n"), Err(AUTOMATIC));
}
