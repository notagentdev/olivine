//! The proxy of the app on the loopback: the web view sends its connections here, and one to a host that a rule blocks
//! ends before it leaves. It sees the host of a `CONNECT` and the address of a plain request, passes every byte on
//! unchanged and stores nothing. A proxy the user set for the system is used for the way out.

use std::collections::HashMap;
use std::io::{self, Read, Write};
use std::net::{Ipv4Addr, Shutdown, SocketAddr, TcpListener, TcpStream, ToSocketAddrs};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use url::Url;

use crate::adblock::Blocker;

/// The longest head of a request: no browser sends more.
const HEAD: usize = 256 * 1024;
const CONNECT_TIME: Duration = Duration::from_secs(30);
const REFUSED: &[u8] = b"HTTP/1.1 403 Blocked by a rule\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
const UNREACHED: &[u8] = b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";

/// The proxy of the system a connection goes out through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Upstream {
    Http { host: String, port: u16 },
    Socks { host: String, port: u16 },
}

/// The proxies of the system: one for plain requests, one for tunnels, and the hosts reached without them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Upstreams {
    pub http: Option<Upstream>,
    pub https: Option<Upstream>,
    pub bypass: Vec<String>,
}

impl Upstreams {
    fn for_host(&self, host: &str, tunnel: bool) -> Option<&Upstream> {
        let local = host == "localhost" || host.parse::<std::net::IpAddr>().is_ok_and(|ip| ip.is_loopback());
        let bypassed = self.bypass.iter().any(|entry| {
            let entry = entry.trim_start_matches("*.").trim_start_matches('.');
            host.strip_suffix(entry).is_some_and(|front| front.is_empty() || front.ends_with('.'))
        });
        if local || bypassed {
            return None;
        }
        if tunnel { self.https.as_ref() } else { self.http.as_ref() }
    }
}

/// The open sockets, so that a stop reaches the bytes that run.
#[derive(Default)]
struct Open {
    sockets: Mutex<HashMap<u64, TcpStream>>,
    next: Mutex<u64>,
    stopped: AtomicBool,
}

impl Open {
    fn keep(&self, socket: &TcpStream) -> io::Result<u64> {
        let mut next = self.next.lock().unwrap_or_else(PoisonError::into_inner);
        *next += 1;
        let copy = socket.try_clone()?;
        self.sockets.lock().unwrap_or_else(PoisonError::into_inner).insert(*next, copy);
        if self.stopped.load(Ordering::SeqCst) {
            let _ = socket.shutdown(Shutdown::Both);
        }
        Ok(*next)
    }

    fn forget(&self, id: u64) {
        self.sockets.lock().unwrap_or_else(PoisonError::into_inner).remove(&id);
    }
}

pub struct Proxy {
    port: u16,
    open: Arc<Open>,
}

impl Proxy {
    /// Listens on a port of the loopback that the system picks.
    pub fn start(blocker: Arc<Blocker>, upstreams: Upstreams) -> io::Result<Self> {
        let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))?;
        let port = listener.local_addr()?.port();
        let open: Arc<Open> = Arc::default();
        let shared = open.clone();
        let upstreams = Arc::new(upstreams);
        thread::Builder::new().name("olivin-proxy".into()).spawn(move || {
            for client in listener.incoming() {
                if shared.stopped.load(Ordering::SeqCst) {
                    break;
                }
                let Ok(client) = client else { continue };
                let (blocker, upstreams, open) = (blocker.clone(), upstreams.clone(), shared.clone());
                let _ = thread::Builder::new().name("olivin-proxy-client".into()).spawn(move || {
                    let _ = serve(client, port, &blocker, &upstreams, &open);
                });
            }
        })?;
        Ok(Self { port, open })
    }

    pub fn port(&self) -> u16 {
        self.port
    }
}

impl Drop for Proxy {
    fn drop(&mut self) {
        self.open.stopped.store(true, Ordering::SeqCst);
        for socket in self.open.sockets.lock().unwrap_or_else(PoisonError::into_inner).values() {
            let _ = socket.shutdown(Shutdown::Both);
        }
        // Wakes the thread that waits for the next client.
        let _ = TcpStream::connect((Ipv4Addr::LOCALHOST, self.port));
    }
}

/// The head of a request, and what was read after it.
fn read_head(stream: &mut TcpStream) -> io::Result<(Vec<u8>, Vec<u8>)> {
    let mut read = Vec::new();
    let mut buffer = [0; 4096];
    loop {
        if let Some(end) = read.windows(4).position(|window| window == b"\r\n\r\n") {
            let rest = read.split_off(end + 4);
            return Ok((read, rest));
        }
        let length = stream.read(&mut buffer)?;
        if length == 0 || read.len() > HEAD {
            return Err(io::ErrorKind::InvalidData.into());
        }
        read.extend_from_slice(buffer.get(..length).unwrap_or_default());
    }
}

fn serve(mut client: TcpStream, own: u16, blocker: &Blocker, upstreams: &Upstreams, open: &Open) -> io::Result<()> {
    let id = open.keep(&client)?;
    let done = handle(&mut client, own, blocker, upstreams, open);
    open.forget(id);
    done
}

fn handle(client: &mut TcpStream, own: u16, blocker: &Blocker, upstreams: &Upstreams, open: &Open) -> io::Result<()> {
    let invalid = || io::Error::from(io::ErrorKind::InvalidData);
    let (head, rest) = read_head(client)?;
    let head = String::from_utf8(head).map_err(|_| invalid())?;
    let mut lines = head.split("\r\n");
    let mut first = lines.next().ok_or_else(invalid)?.split(' ');
    let (Some(method), Some(target), Some(version)) = (first.next(), first.next(), first.next()) else {
        return Err(invalid());
    };
    let tunnel = method == "CONNECT";
    let url =
        Url::parse(&if tunnel { format!("https://{target}") } else { target.to_owned() }).map_err(|_| invalid())?;
    let host = url.host_str().ok_or_else(invalid)?.trim_matches(['[', ']']).to_owned();
    let port = url.port_or_known_default().ok_or_else(invalid)?;
    let header = |name: &str| {
        head.split("\r\n").skip(1).find_map(|line| {
            let (key, value) = line.split_once(':')?;
            key.eq_ignore_ascii_case(name).then(|| value.trim())
        })
    };
    let refused = if tunnel {
        blocker.blocks_host(&host)
    } else {
        // A plain request shows its address, and most often the page that asks and what for.
        let kind = match header("sec-fetch-dest") {
            Some("script") => "script",
            Some("image") => "image",
            Some("style") => "stylesheet",
            Some("iframe" | "frame") => "subdocument",
            Some("document") => "document",
            Some("empty") => "xmlhttprequest",
            Some("font") => "font",
            Some("audio" | "video") => "media",
            _ => "other",
        };
        match header("referer") {
            Some(page) if kind != "document" => blocker.blocks(target, page, kind),
            _ => blocker.blocks_host(&host),
        }
    };
    if refused {
        return client.write_all(REFUSED);
    }
    // Never back into itself.
    let loops = port == own && (host == "localhost" || host.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_loopback()));
    let upstream = upstreams.for_host(&host, tunnel);
    let server = if loops { Err(invalid()) } else { reach(upstream, &host, port, tunnel) };
    let Ok(mut server) = server else {
        return client.write_all(UNREACHED);
    };
    let id = open.keep(&server)?;
    let passed = (|| {
        if tunnel {
            client.write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
        } else {
            let through_proxy = matches!(upstream, Some(Upstream::Http { .. }));
            let path = match url.query() {
                Some(query) => format!("{}?{query}", url.path()),
                None => url.path().to_owned(),
            };
            let line = format!("{method} {} {version}\r\n", if through_proxy { target } else { &path });
            server.write_all(line.as_bytes())?;
            let upgrade = header("upgrade").is_some();
            for line in lines.filter(|line| !line.is_empty()) {
                let name = line.split_once(':').map(|(name, _)| name.to_ascii_lowercase()).unwrap_or_default();
                // One request a connection: the next one is checked like this one.
                if name == "proxy-connection" || (name == "connection" && !upgrade) {
                    continue;
                }
                server.write_all(line.as_bytes())?;
                server.write_all(b"\r\n")?;
            }
            server.write_all(if upgrade { b"\r\n" } else { b"Connection: close\r\n\r\n" })?;
        }
        server.write_all(&rest)?;
        pipe(client, &server)
    })();
    open.forget(id);
    passed
}

/// Passes the bytes of both ways on until each side ends; a broken side ends both.
fn pipe(client: &mut TcpStream, server: &TcpStream) -> io::Result<()> {
    let mut up_from = client.try_clone()?;
    let mut up_to = server.try_clone()?;
    let up = thread::Builder::new().name("olivin-proxy-up".into()).spawn(move || copy(&mut up_from, &mut up_to))?;
    let mut down_from = server.try_clone()?;
    copy(&mut down_from, client);
    let _ = up.join();
    Ok(())
}

fn copy(from: &mut TcpStream, to: &mut TcpStream) {
    match io::copy(from, to) {
        Ok(_) => {
            let _ = to.shutdown(Shutdown::Write);
        }
        Err(_) => {
            let _ = to.shutdown(Shutdown::Both);
            let _ = from.shutdown(Shutdown::Both);
        }
    }
}

fn connect(host: &str, port: u16) -> io::Result<TcpStream> {
    let mut failed = io::Error::from(io::ErrorKind::NotFound);
    for address in (host, port).to_socket_addrs()? {
        match TcpStream::connect_timeout(&SocketAddr::from(address), CONNECT_TIME) {
            Ok(stream) => return Ok(stream),
            Err(error) => failed = error,
        }
    }
    Err(failed)
}

/// A connection to `host`, directly or through the proxy of the system.
fn reach(upstream: Option<&Upstream>, host: &str, port: u16, tunnel: bool) -> io::Result<TcpStream> {
    let refused = || io::Error::from(io::ErrorKind::ConnectionRefused);
    let bracketed = if host.contains(':') { format!("[{host}]") } else { host.to_owned() };
    match upstream {
        None => connect(host, port),
        Some(Upstream::Http { host: proxy, port: proxy_port }) => {
            let mut stream = connect(proxy, *proxy_port)?;
            if tunnel {
                write!(stream, "CONNECT {bracketed}:{port} HTTP/1.1\r\nHost: {bracketed}:{port}\r\n\r\n")?;
                let (answer, _) = read_head(&mut stream)?;
                if answer.split(|byte| *byte == b' ').nth(1) != Some(b"200") {
                    return Err(refused());
                }
            }
            Ok(stream)
        }
        Some(Upstream::Socks { host: proxy, port: proxy_port }) => {
            let mut stream = connect(proxy, *proxy_port)?;
            // SOCKS 5 without a password, with the name, so that the proxy resolves it.
            stream.write_all(&[5, 1, 0])?;
            let mut method = [0; 2];
            stream.read_exact(&mut method)?;
            let length = u8::try_from(host.len()).map_err(|_| refused())?;
            if method != [5, 0] {
                return Err(refused());
            }
            stream.write_all(&[5, 1, 0, 3, length])?;
            stream.write_all(host.as_bytes())?;
            stream.write_all(&port.to_be_bytes())?;
            let mut answer = [0; 4];
            stream.read_exact(&mut answer)?;
            let [_, status, _, kind] = answer;
            let bound = match kind {
                1 => 4,
                4 => 16,
                _ => {
                    let mut length = [0];
                    stream.read_exact(&mut length)?;
                    let [length] = length;
                    usize::from(length)
                }
            };
            stream.read_exact(&mut vec![0; bound + 2])?;
            if status != 0 {
                return Err(refused());
            }
            Ok(stream)
        }
    }
}

#[cfg(test)]
#[path = "proxy_tests.rs"]
mod tests;
