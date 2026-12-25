//! The internet for widgets: the one question to the user, what they answered, and the requests.
//! Contract: `docs/contracts.md`, "Stage 23". Look: `docs/design.md`, "The question for the internet".

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, Write as _};
use std::net::{IpAddr, SocketAddr};
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::task::Poll;
use std::time::Duration;

use async_channel::{Receiver, Sender};
use gpui::{Context, Div, Entity, EntityId, Stateful, WeakEntity, div, prelude::*, px};
use olivin_core::VaultPath;
use olivin_ui::{FONT_UI_SMALL, IconName, RADIUS_S, Theme, icon};
use olivin_web_view::WidgetFrame;
use olivin_widgets::{FETCH_MAX, Reply, Request};
use reqwest::header::{AUTHORIZATION, HeaderMap, HeaderName, HeaderValue, LOCATION, SET_COOKIE};
use reqwest::{Client, Method, StatusCode, Url, redirect::Policy};

use super::Workspace;
use crate::named;

pub(super) const REFUSED: &str = "The internet is not allowed for this widget";
/// The height of the question under the bar.
pub(super) const QUESTION: f32 = 36.;
const AT_ONCE: usize = 6;
const REDIRECTS: usize = 5;
const TIMEOUT: Duration = Duration::from_secs(30);
const START: &str = "The request cannot start";
const ENDED: &str = "The widget ended before the answer came";
const TOO_LARGE: &str = "The answer is larger than 10 MB";
const LOCAL: &str = "Addresses on this computer or in the local network are not allowed";
const BASE64: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";

/// What a request may reach. Tests let the loopback address through, also by `http:`, and give names their address.
#[derive(Clone, Default)]
pub(super) struct Rules {
    #[cfg(test)]
    pub(super) loopback: bool,
    #[cfg(test)]
    pub(super) names: Vec<(String, IpAddr)>,
}

#[derive(Default)]
pub(super) struct Net {
    /// What the user answered, by widget path; `None` until the file was read.
    answers: Option<BTreeMap<String, bool>>,
    /// The file held something that could not be read: writing over it comes with a notice.
    unreadable: bool,
    /// Requests that wait for the answer of the user or for a free place, in order.
    waiting: Vec<Waiting>,
    running: Vec<Running>,
    next: u64,
    pub(super) rules: Rules,
}

struct Waiting {
    path: VaultPath,
    frame: WeakEntity<WidgetFrame>,
    id: u64,
    request: Request,
}

struct Running {
    key: u64,
    path: VaultPath,
    frame: EntityId,
    /// Dropped, it ends the request.
    _cancel: Sender<()>,
}

impl Net {
    fn answer(&self, path: &VaultPath) -> Option<bool> {
        self.answers.as_ref()?.get(path.as_str()).copied()
    }

    pub(super) fn allowed(&self, path: &VaultPath) -> bool {
        self.answer(path) == Some(true)
    }

    /// The question for the widget `path` while a request of it waits for the answer of the user.
    pub(super) fn question(&self, path: &VaultPath) -> Option<String> {
        if self.answer(path).is_some() {
            return None;
        }
        let first = self.waiting.iter().find(|waiting| waiting.path == *path)?;
        let host = Url::parse(&first.request.url).ok().and_then(|url| url.host_str().map(str::to_owned));
        let name = path.stem();
        Some(match host {
            Some(host) => format!("{name} wants to use the internet ({host})"),
            None => format!("{name} wants to use the internet"),
        })
    }

    #[cfg(test)]
    pub(super) fn running(&self) -> usize {
        self.running.len()
    }
}

/// `<data folder>/olivin/widget-internet/<vault id>.json`, beside the versions; in tests beside the vault.
fn answers_file(root: &Path) -> Option<PathBuf> {
    if cfg!(test) {
        return Some(root.parent()?.join("widget-internet.json"));
    }
    let snapshots = super::recovery::snapshot_folder(root)?;
    let id = snapshots.file_name()?.to_str()?;
    Some(snapshots.parent()?.parent()?.join("widget-internet").join(format!("{id}.json")))
}

/// Writes `text` to `file` whole or not at all.
fn write_whole(file: &Path, text: &str) -> io::Result<()> {
    let folder = file.parent().ok_or(io::ErrorKind::NotFound)?;
    fs::create_dir_all(folder)?;
    let mut temporary = tempfile::NamedTempFile::new_in(folder)?;
    temporary.write_all(text.as_bytes())?;
    temporary.persist(file).map_err(|error| error.error)?;
    Ok(())
}

/// The row under the bar of a tab or of a widget in a note: the question and its two answers.
pub(super) fn question_row(
    key: &str,
    text: String,
    workspace: WeakEntity<Workspace>,
    path: &VaultPath,
    theme: &Theme,
) -> Stateful<Div> {
    let button = |name: &str, label: &'static str, allowed: bool| {
        let (workspace, path) = (workspace.clone(), path.clone());
        named(
            div().flex().flex_none().items_center().h(px(24.)).px(px(8.)).rounded(RADIUS_S).cursor_pointer(),
            format!("{key}-{name}"),
        )
        .on_click(move |_, _, cx| {
            let _ = workspace.update(cx, |ws, cx| ws.set_widget_internet(&path, allowed, cx));
        })
        .child(label)
    };
    named(
        div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
            .h(px(QUESTION))
            .px(px(8.))
            .bg(theme.surface)
            .border_b_1()
            .border_color(theme.border)
            .text_size(FONT_UI_SMALL),
        format!("{key}-question"),
    )
    .child(icon(IconName::Globe).flex_none().text_color(theme.accent_text))
    .child(
        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .text_ellipsis()
            .whitespace_nowrap()
            .text_color(theme.text)
            .child(text),
    )
    .child(button("deny", "Don't allow", false).text_color(theme.text_muted))
    .child(button("allow", "Allow", true).bg(theme.accent).text_color(theme.on_accent))
}

impl Workspace {
    /// Reads the answers of the user once.
    pub(super) fn load_widget_internet(&mut self) {
        if self.widgets.net.answers.is_some() {
            return;
        }
        let text = answers_file(self.session.vault().root()).map(fs::read_to_string);
        let read = match text {
            None => Ok(BTreeMap::new()),
            Some(Err(error)) if error.kind() == io::ErrorKind::NotFound => Ok(BTreeMap::new()),
            Some(Err(_)) => Err(()),
            Some(Ok(text)) => serde_json::from_str(&text).map_err(|_| ()),
        };
        self.widgets.net.unreadable = read.is_err();
        self.widgets.net.answers = Some(read.unwrap_or_default());
    }

    fn write_widget_internet(&mut self, cx: &mut Context<Self>) {
        let (Some(file), Some(answers)) = (answers_file(self.session.vault().root()), &self.widgets.net.answers) else {
            return;
        };
        let text = serde_json::to_string_pretty(answers).unwrap_or_default();
        match write_whole(&file, &text) {
            Err(error) => self.report(format!("cannot save {}: {error}", file.display()), cx),
            Ok(()) if std::mem::take(&mut self.widgets.net.unreadable) => self
                .report(format!("{} could not be read: the answers about the internet start anew", file.display()), cx),
            Ok(()) => {}
        }
    }

    /// The user allowed or refused the internet for the widget `path`: every request of it that waits goes on or is
    /// refused. Nothing that runs ends.
    pub(super) fn set_widget_internet(&mut self, path: &VaultPath, allowed: bool, cx: &mut Context<Self>) {
        self.load_widget_internet();
        if let Some(answers) = &mut self.widgets.net.answers {
            answers.insert(path.as_str().to_owned(), allowed);
        }
        self.write_widget_internet(cx);
        self.pump_widget_requests(cx);
    }

    /// `fetch` of the widget `path` in `frame`.
    pub(super) fn widget_fetch(
        &mut self,
        path: &VaultPath,
        frame: &Entity<WidgetFrame>,
        id: u64,
        request: &Request,
        cx: &mut Context<Self>,
    ) {
        self.load_widget_internet();
        if self.widgets.net.answer(path) == Some(false) {
            return frame.update(cx, |frame, cx| frame.fetched(id, Err(REFUSED.to_owned()), cx));
        }
        let waiting = Waiting { path: path.clone(), frame: frame.downgrade(), id, request: request.clone() };
        self.widgets.net.waiting.push(waiting);
        self.pump_widget_requests(cx);
    }

    /// The frame `id` is gone: its requests end.
    pub(super) fn widget_requests_end(&mut self, id: EntityId, cx: &mut Context<Self>) {
        self.widgets.net.running.retain(|running| running.frame != id);
        self.pump_widget_requests(cx);
    }

    /// Widgets moved: their answers and their requests go along.
    pub(super) fn widget_internet_moved(&mut self, moves: &[(VaultPath, VaultPath)], cx: &mut Context<Self>) {
        self.load_widget_internet();
        let net = &mut self.widgets.net;
        let mut changed = false;
        for (from, to) in moves.iter().filter(|(from, _)| olivin_widgets::is_widget(from)) {
            net.waiting
                .iter_mut()
                .filter(|waiting| waiting.path == *from)
                .for_each(|waiting| waiting.path = to.clone());
            net.running
                .iter_mut()
                .filter(|running| running.path == *from)
                .for_each(|running| running.path = to.clone());
            if let Some(answers) = &mut net.answers {
                changed |= match answers.remove(from.as_str()) {
                    Some(answer) => {
                        answers.insert(to.as_str().to_owned(), answer);
                        true
                    }
                    None => answers.remove(to.as_str()).is_some(),
                };
            }
        }
        if changed {
            self.write_widget_internet(cx);
        }
        self.pump_widget_requests(cx);
    }

    /// `path` was deleted, a widget or a folder: the answers of the widgets in it go.
    pub(super) fn widget_internet_deleted(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        self.load_widget_internet();
        let Some(answers) = &mut self.widgets.net.answers else { return };
        let before = answers.len();
        answers.retain(|key, _| {
            key.strip_prefix(path.as_str()).is_none_or(|rest| !(rest.is_empty() || rest.starts_with('/')))
        });
        if answers.len() != before {
            self.write_widget_internet(cx);
        }
    }

    /// Starts what may start, refuses what is refused, drops what nobody waits for, and shows the questions.
    pub(super) fn pump_widget_requests(&mut self, cx: &mut Context<Self>) {
        let net = &mut self.widgets.net;
        for waiting in std::mem::take(&mut net.waiting) {
            let Some(frame) = waiting.frame.upgrade() else { continue };
            match net.answer(&waiting.path) {
                Some(false) => frame.update(cx, |frame, cx| frame.fetched(waiting.id, Err(REFUSED.to_owned()), cx)),
                Some(true) if net.running.iter().filter(|running| running.path == waiting.path).count() < AT_ONCE => {
                    let key = net.next;
                    net.next += 1;
                    let (cancel, gone) = async_channel::bounded(1);
                    net.running.push(Running { key, path: waiting.path, frame: frame.entity_id(), _cancel: cancel });
                    let (send, receive) = async_channel::bounded(1);
                    let (rules, request) = (net.rules.clone(), waiting.request);
                    // Tokio's I/O never runs on GPUI's executors.
                    let _ = std::thread::Builder::new().name("olivin-widget-fetch".into()).spawn(move || {
                        let _ = send.send_blocking(run(&rules, request, gone));
                    });
                    let (frame, id) = (waiting.frame, waiting.id);
                    cx.spawn(async move |this, cx| {
                        let result = receive.recv().await.unwrap_or_else(|_| Err(START.to_owned()));
                        let _ = this.update(cx, |this, cx| {
                            this.widgets.net.running.retain(|running| running.key != key);
                            if let Some(frame) = frame.upgrade() {
                                frame.update(cx, |frame, cx| frame.fetched(id, result, cx));
                            }
                            this.pump_widget_requests(cx);
                        });
                    })
                    .detach();
                }
                _ => net.waiting.push(waiting),
            }
        }
        self.sync_widget_questions(cx);
        cx.notify();
    }
}

/// Does `request` on this thread; ends early when `gone` closes.
fn run(rules: &Rules, request: Request, gone: Receiver<()>) -> Result<Reply, String> {
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build().map_err(|_| START.to_owned())?;
    runtime.block_on(async {
        let mut work = pin!(tokio::time::timeout(TIMEOUT, fetch(rules, request)));
        let mut gone = pin!(gone.recv());
        std::future::poll_fn(|cx| {
            if let Poll::Ready(result) = work.as_mut().poll(cx) {
                return Poll::Ready(
                    result.unwrap_or_else(|_| Err("The answer did not come within 30 seconds".to_owned())),
                );
            }
            if gone.as_mut().poll(cx).is_ready() {
                return Poll::Ready(Err(ENDED.to_owned()));
            }
            Poll::Pending
        })
        .await
    })
}

async fn fetch(rules: &Rules, request: Request) -> Result<Reply, String> {
    let mut url = Url::parse(&request.url).map_err(|_| format!("{} is not a valid address", request.url))?;
    let mut method = Method::from_bytes(request.method.to_ascii_uppercase().as_bytes())
        .map_err(|_| format!("{} is not a valid method", request.method))?;
    let mut headers = HeaderMap::new();
    for (name, value) in &request.headers {
        let lower = name.to_ascii_lowercase();
        if matches!(lower.as_str(), "host" | "cookie" | "content-length" | "connection") || lower.starts_with("proxy-")
        {
            continue;
        }
        let (Ok(key), Ok(value)) = (HeaderName::from_bytes(name.as_bytes()), HeaderValue::from_str(value)) else {
            return Err(format!("{name} is not a valid header"));
        };
        headers.append(key, value);
    }
    let mut body = match &request.body {
        Some(text) => Some(decode(text).ok_or("The body of the request is not base64")?),
        None => None,
    };
    for hop in 0..=REDIRECTS {
        let address = rules.check(&url).await?;
        let mut client =
            Client::builder().no_proxy().referer(false).redirect_policy(Policy::none()).user_agent("Olivine");
        // Exactly the address that was checked: a second answer of the name server cannot lead elsewhere.
        if let Some(name) = url.domain() {
            client = client.resolve(name, address);
        }
        let client = client.build().map_err(|_| START.to_owned())?;
        let mut send = client.request(method.clone(), url.clone()).headers(headers.clone());
        if let Some(body) = &body {
            send = send.body(body.clone());
        }
        let host = url.host_str().unwrap_or_default().to_owned();
        let mut response = send.send().await.map_err(|_| format!("Cannot reach {host}"))?;
        let status = response.status();
        if matches!(
            status,
            StatusCode::MOVED_PERMANENTLY
                | StatusCode::FOUND
                | StatusCode::SEE_OTHER
                | StatusCode::TEMPORARY_REDIRECT
                | StatusCode::PERMANENT_REDIRECT
        ) {
            if hop == REDIRECTS {
                break;
            }
            let location = response.headers().get(LOCATION).and_then(|value| value.to_str().ok());
            let next = location.and_then(|location| url.join(location).ok()).ok_or("A redirect without an address")?;
            if next.host_str() != url.host_str() {
                headers.remove(AUTHORIZATION);
            }
            if status == StatusCode::SEE_OTHER
                || (matches!(status, StatusCode::MOVED_PERMANENTLY | StatusCode::FOUND) && method == Method::POST)
            {
                method = Method::GET;
                body = None;
            }
            url = next;
            continue;
        }
        if response.content_length().is_some_and(|length| length > FETCH_MAX as u64) {
            return Err(TOO_LARGE.to_owned());
        }
        let headers = response
            .headers()
            .iter()
            .filter(|(name, _)| **name != SET_COOKIE)
            .map(|(name, value)| (name.as_str().to_owned(), String::from_utf8_lossy(value.as_bytes()).into_owned()))
            .collect();
        let mut bytes = Vec::new();
        while let Some(chunk) = response.chunk().await.map_err(|_| "The answer broke off".to_owned())? {
            if chunk.len() > FETCH_MAX - bytes.len() {
                return Err(TOO_LARGE.to_owned());
            }
            bytes.extend_from_slice(&chunk);
        }
        return Ok(Reply { url: url.to_string(), status: status.as_u16(), headers, body: encode(&bytes) });
    }
    Err("Too many redirects".to_owned())
}

impl Rules {
    /// The one address `url` is fetched from, or why it is refused.
    async fn check(&self, url: &Url) -> Result<SocketAddr, String> {
        if url.scheme() != "https" && !(self.test_loopback() && url.scheme() == "http") {
            return Err("Only https: addresses are allowed".to_owned());
        }
        if !url.username().is_empty() || url.password().is_some() {
            return Err("An address with a name and password is not allowed".to_owned());
        }
        let host = url.host_str().ok_or("The address has no host")?;
        let name = host.trim_end_matches('.').to_ascii_lowercase();
        if name == "localhost" || name.ends_with(".localhost") {
            return Err(LOCAL.to_owned());
        }
        let port = url.port_or_known_default().unwrap_or(443);
        let addresses = match host.trim_matches(['[', ']']).parse::<IpAddr>() {
            Ok(ip) => vec![SocketAddr::new(ip, port)],
            Err(_) => self.lookup(&name, port).await?,
        };
        if addresses.iter().any(|address| self.local(address.ip())) {
            return Err(LOCAL.to_owned());
        }
        addresses.first().copied().ok_or_else(|| format!("Cannot find {host}"))
    }

    async fn lookup(&self, name: &str, port: u16) -> Result<Vec<SocketAddr>, String> {
        #[cfg(test)]
        if let Some((_, ip)) = self.names.iter().find(|(known, _)| known == name) {
            return Ok(vec![SocketAddr::new(*ip, port)]);
        }
        let found = tokio::net::lookup_host((name, port)).await.map_err(|_| format!("Cannot find {name}"))?;
        Ok(found.collect())
    }

    fn local(&self, ip: IpAddr) -> bool {
        let ip = ip.to_canonical();
        if self.test_loopback() && ip.is_loopback() {
            return false;
        }
        match ip {
            IpAddr::V4(ip) => {
                ip.is_loopback()
                    || ip.is_private()
                    || ip.is_link_local()
                    || ip.is_unspecified()
                    || ip.is_broadcast()
                    || matches!(ip.octets(), [100, 64..=127, ..])
            }
            IpAddr::V6(ip) => {
                ip.is_loopback() || ip.is_unique_local() || ip.is_unicast_link_local() || ip.is_unspecified()
            }
        }
    }

    #[cfg(test)]
    fn test_loopback(&self) -> bool {
        self.loopback
    }

    #[cfg(not(test))]
    fn test_loopback(&self) -> bool {
        false
    }
}

fn encode(bytes: &[u8]) -> String {
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let [a, b, c] = [0, 1, 2].map(|at| u32::from(chunk.get(at).copied().unwrap_or(0)));
        let triple = (a << 16) | (b << 8) | c;
        for (at, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            let sign = BASE64.get(((triple >> shift) & 63) as usize).map_or('=', |byte| char::from(*byte));
            text.push(if at <= chunk.len() { sign } else { '=' });
        }
    }
    text
}

fn decode(text: &str) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(text.len() / 4 * 3);
    let (mut bits, mut count) = (0_u32, 0_u32);
    for sign in text.bytes().filter(|sign| !sign.is_ascii_whitespace()).take_while(|sign| *sign != b'=') {
        bits = (bits << 6) | u32::try_from(BASE64.iter().position(|known| *known == sign)?).ok()?;
        count += 6;
        if count >= 8 {
            count -= 8;
            bytes.push((bits >> count) as u8);
            bits &= (1 << count) - 1;
        }
    }
    Some(bytes)
}

#[cfg(test)]
#[path = "widget_net_tests.rs"]
mod tests;
