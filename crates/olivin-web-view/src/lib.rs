//! A web page inside a gpui window: a native web view placed where its element is laid out.
//! Contract: `docs/contracts.md`, "Stage 6: Bases and the web viewer".

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use async_channel::Sender;
use gpui::{Bounds, Context, EventEmitter, IntoElement, Pixels, Render, RenderImage, Task, Window};
use serde_json::Value;

pub mod adblock;
#[cfg(feature = "test-support")]
mod answering;
pub mod article;
pub mod automation;
mod html_drop;
pub use html_drop::{HtmlDrop, HtmlDropEvent};
#[cfg(any(test, target_os = "macos", target_os = "windows"))]
mod events;
#[cfg(any(target_os = "macos", target_os = "windows"))]
mod native;
#[cfg(not(any(target_os = "macos", target_os = "windows")))]
#[path = "unsupported.rs"]
mod native;
mod page;
pub mod proxy;
mod widget;

use adblock::{Blocker, Stopped};
use page::{NativeHost, Page};
pub use widget::WidgetFrame;

const BLANK: &str = "about:blank";
const SOURCE: &str = "({url: location.href, html: document.documentElement.outerHTML})";
// Capture just the selected ranges. Resolve relative link and image targets against
// the source document before converting the detached fragment to Markdown.
const SELECTION_FRAGMENT: &str = r#"(() => {
    const selection = window.getSelection();
    if (!selection || selection.isCollapsed) return {text: '', html: ''};
    const root = document.createElement('div');
    for (let i = 0; i < selection.rangeCount; i++) {
        root.append(selection.getRangeAt(i).cloneContents());
    }
    for (const link of root.querySelectorAll('a[href]')) {
        if (['http:', 'https:', 'mailto:'].includes(link.protocol)) link.href = link.href;
        else link.removeAttribute('href');
    }
    for (const image of root.querySelectorAll('img[src]')) {
        try {
            const url = new URL(image.getAttribute('src'), document.baseURI);
            if (['http:', 'https:'].includes(url.protocol)) image.src = url.href;
            else image.removeAttribute('src');
        } catch { image.removeAttribute('src'); }
    }
    return {text: selection.toString(), html: root.innerHTML};
})()"#;

const SELECTION: &str = "({url: location.href, text: window.getSelection ? window.getSelection().toString() : ''})";
#[cfg(feature = "test-support")]
mod stand_in;

/// The HTML of a page, and its address as the page has it.
#[derive(Debug, PartialEq, Eq)]
pub struct PageSource {
    pub address: String,
    pub html: String,
}

/// Changes reported by the native page.
#[derive(Debug, PartialEq, Eq)]
pub enum WebViewEvent {
    Address(String),
    Title(String),
    Loading(bool),
    /// A rule stopped a request of the page.
    Stopped,
    /// The page offers a file. `path` is where the web view would put it; with `by_view` it does, and the owner only
    /// watches. Without, the owner loads it.
    Download {
        address: String,
        path: PathBuf,
        by_view: bool,
    },
    /// The end of a file the web view writes.
    DownloadDone {
        address: String,
        path: Option<PathBuf>,
        success: bool,
    },
}

/// A cookie of the pages, for a request the app sends for one of them.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
}

/// Reads the cookies of the pages. Call it where nothing of gpui is borrowed: the system may run its loop meanwhile.
pub type CookieReader = Box<dyn FnOnce() -> Vec<Cookie>>;

impl EventEmitter<WebViewEvent> for WebView {}

pub(crate) trait NativeView {
    fn set_bounds(&self, bounds: Bounds<Pixels>) -> bool;
    fn set_visible(&self, visible: bool) -> bool;
    /// What the native view shows now; `None` where the system has no way to tell.
    fn picture(&self) -> Option<Arc<RenderImage>> {
        None
    }
    fn focus(&self);
    fn focus_parent(&self);
    fn load(&self, address: &str);
    fn evaluate(&self, script: &str);
    /// The shell of a widget may load one more frame: the one it makes for the widget it is about to open.
    fn allow_frame(&self) {}
    /// Runs `script` and sends the JSON of its value. Dropping `answer` unsent means the page ended.
    fn run(&self, script: &str, answer: Sender<String>);
    fn cookie_reader(&self, _address: &str) -> CookieReader {
        Box::new(Vec::new)
    }
}

type Native = (Box<dyn NativeView>, Task<()>);

/// A page backed by a native window child, or a stand-in if no child can be built.
pub struct WebView {
    host: Result<Rc<RefCell<NativeHost>>, String>,
    address: String,
    title: Option<String>,
    loading: bool,
    shown: bool,
    blocker: Option<Arc<Blocker>>,
    stopped: Stopped,
}

impl WebView {
    /// Never fails. When the native child is missing, [`Self::unavailable`] explains why.
    pub fn new(address: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let address = approved_address(address).unwrap_or_default();
        let native = if cfg!(any(test, feature = "test-support")) {
            Err("No native web view in a test window.".to_owned())
        } else {
            native::build(&address, window, cx)
        };
        let id = cx.entity_id().as_u64();
        cx.on_release(move |this, cx| {
            if let Some(blocker) = &this.blocker {
                blocker.close_page(id);
            }
            page::cover(false, false, this.host.as_ref().ok(), cx);
        })
        .detach();
        let mut view = Self::with_native(address, native);
        view.blocker = adblock::blocker(cx);
        view.show_page(cx);
        view
    }

    /// Tells the proxy which page this view is on.
    fn show_page(&self, cx: &Context<Self>) {
        if let Some(blocker) = &self.blocker {
            blocker.show_page(cx.entity_id().as_u64(), &self.address);
        }
    }

    /// How many requests the rules stopped on this page.
    pub fn stopped(&self) -> usize {
        self.stopped.len()
    }

    /// What the script of the page at `page` asks about a request or about what to hide.
    fn guard(&mut self, page: &str, message: &str, cx: &mut Context<Self>) {
        let Some(blocker) = &self.blocker else { return };
        let (script, stopped) = adblock::answer(blocker, page, message);
        if let Some(script) = script {
            self.evaluate(&script);
        }
        if stopped.is_some_and(|address| self.stopped.insert(address)) {
            cx.emit(WebViewEvent::Stopped);
            cx.notify();
        }
    }

    /// Goes `steps` pages forward in this view's list of pages, back when negative.
    pub fn go(&mut self, steps: isize, _cx: &mut Context<Self>) {
        self.evaluate(&format!("history.go({steps});"));
    }

    /// The cookies of the pages, for a file the app loads itself.
    pub fn cookie_reader(&self, address: &str) -> CookieReader {
        match &self.host {
            Ok(host) => host.borrow().native().cookie_reader(address),
            Err(_) => Box::new(Vec::new),
        }
    }

    fn with_native(address: String, native: Result<Native, String>) -> Self {
        Self {
            host: native.map(|(view, events)| Rc::new(RefCell::new(NativeHost::new(view, events)))),
            address,
            title: None,
            loading: false,
            shown: false,
            blocker: None,
            stopped: Stopped::default(),
        }
    }

    /// Requests an allowed address. The requested address is available even without a native page.
    pub fn load(&mut self, address: &str, cx: &mut Context<Self>) {
        let Some(address) = approved_address(address) else { return };
        if address != self.address {
            self.address = address;
            self.show_page(cx);
            cx.notify();
        }
        if let Ok(host) = &self.host {
            host.borrow().native().load(&self.address);
        }
    }

    pub fn back(&mut self, _cx: &mut Context<Self>) {
        self.evaluate("history.back();");
    }

    pub fn forward(&mut self, _cx: &mut Context<Self>) {
        self.evaluate("history.forward();");
    }

    pub fn reload(&mut self, _cx: &mut Context<Self>) {
        self.evaluate("location.reload();");
    }

    /// Gives the visible native page the keyboard. Does nothing while the page is hidden or unavailable.
    pub fn focus(&mut self, _cx: &mut Context<Self>) {
        if self.shown
            && let Ok(host) = &self.host
        {
            host.borrow().focus();
        }
    }

    pub fn address(&self) -> &str {
        &self.address
    }

    pub fn title(&self) -> Option<&str> {
        self.title.as_deref()
    }

    pub fn loading(&self) -> bool {
        self.loading
    }

    /// Allows the native child to show when the element is painted in an unclipped area.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if page::set_shown(&mut self.shown, shown, self.host.as_ref().ok()) {
            cx.notify();
        }
    }

    /// `placed`: a tab shows the page. `covered`: something of the app lies over the content, and the native child, which
    /// is above all of gpui, gives way to a picture of itself.
    pub fn set_placed(&mut self, placed: bool, covered: bool, cx: &mut Context<Self>) {
        page::cover(placed, covered, self.host.as_ref().ok(), cx);
        self.set_shown(placed && !covered, cx);
    }

    /// The owner's last visibility request, not the visibility of the native child.
    pub fn shown(&self) -> bool {
        self.shown
    }

    pub fn unavailable(&self) -> Option<&str> {
        self.host.as_ref().err().map(String::as_str)
    }

    /// Runs `script` in the page and gives its value. A text `url` in the value of the same origin as the address
    /// becomes the address: a page changes its address by script without a load, but never to another origin.
    pub fn run(&mut self, script: &str, cx: &mut Context<Self>) -> Task<Result<Value, String>> {
        let host = match &self.host {
            Ok(host) => host,
            Err(reason) => return Task::ready(Err(reason.clone())),
        };
        let (send, receive) = async_channel::bounded(1);
        host.borrow().native().run(script, send);
        cx.spawn(async move |this, cx| {
            let json = receive.recv().await.map_err(|_| "The page ended before it answered.".to_owned())?;
            let value: Value = serde_json::from_str(&json).map_err(|_| "The script gave no value.".to_owned())?;
            if let Some(url) = value.get("url").and_then(Value::as_str) {
                let url = url.to_owned();
                this.update(cx, |page, cx| {
                    if url != page.address && same_origin(&url, &page.address) {
                        page.address.clone_from(&url);
                        cx.emit(WebViewEvent::Address(url));
                        cx.notify();
                    }
                })
                .map_err(|_| "The page ended before it answered.".to_owned())?;
            }
            Ok(value)
        })
    }

    /// What the page holds now: its address as the page has it, and the HTML of its document.
    pub fn source(&mut self, cx: &mut Context<Self>) -> Task<Result<PageSource, String>> {
        let answer = self.run(SOURCE, cx);
        cx.spawn(async move |_, _| {
            let value = answer.await?;
            let Some(html) = value.get("html").and_then(Value::as_str) else {
                return Err("The page gave no HTML.".to_owned());
            };
            let address = value.get("url").and_then(Value::as_str).unwrap_or_default().to_owned();
            Ok(PageSource { address, html: html.to_owned() })
        })
    }

    /// The selected text and its HTML at the start of a drag.
    pub fn selection_fragment(&mut self, cx: &mut Context<Self>) -> Task<Result<(String, String), String>> {
        let answer = self.run(SELECTION_FRAGMENT, cx);
        cx.spawn(async move |_, _| {
            let value = answer.await?;
            let field = |key: &str| value.get(key).and_then(Value::as_str).unwrap_or_default().to_owned();
            Ok((field("text"), field("html")))
        })
    }

    /// The words the user chose on the page, empty when nothing is chosen.
    pub fn selection(&mut self, cx: &mut Context<Self>) -> Task<Result<String, String>> {
        let answer = self.run(SELECTION, cx);
        cx.spawn(async move |_, _| {
            let value = answer.await?;
            Ok(value.get("text").and_then(Value::as_str).unwrap_or_default().to_owned())
        })
    }

    fn evaluate(&self, script: &str) {
        if let Ok(host) = &self.host {
            host.borrow().native().evaluate(script);
        }
    }
}

impl Render for WebView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Page::new(self, cx)
    }
}

/// Trims the input, prefixes an address without a scheme, and rejects empty input.
pub fn normalize_address(text: &str) -> Option<String> {
    let text = text.trim();
    if text.is_empty() {
        None
    } else if text.contains("://") || text.starts_with("about:") {
        Some(text.to_owned())
    } else {
        Some(format!("https://{text}"))
    }
}

fn allows_navigation(address: &str) -> bool {
    address == BLANK
        || address
            .split_once("://")
            .is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("https") || scheme.eq_ignore_ascii_case("http"))
}

/// A page can lie about its address; only the load tells another origin. Opaque origins (`about:blank`) never match.
fn same_origin(a: &str, b: &str) -> bool {
    match (url::Url::parse(a), url::Url::parse(b)) {
        (Ok(a), Ok(b)) => a.origin().is_tuple() && a.origin() == b.origin(),
        _ => false,
    }
}

fn approved_address(text: &str) -> Option<String> {
    normalize_address(text).filter(|address| allows_navigation(address))
}

#[cfg(test)]
mod article_tests;
#[cfg(test)]
mod web_view_tests;
#[cfg(test)]
mod widget_tests;
