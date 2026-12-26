//! A widget of the vault in a native web view: the shell page around it and the talk with the app.
//! Contract: `docs/contracts.md`, "Stage 22", "The frame of a widget".

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};

use async_channel::Sender;
use gpui::{Bounds, Context, EventEmitter, IntoElement, Pixels, Render, Task, Window};
use olivin_widgets::{Look, Message, Post, Reply, script};
use serde_json::Value;

use crate::page::{self, NativeHost, Page};
use crate::{Native, native};

pub(crate) type Build = Box<dyn FnOnce(&mut Window, &mut Context<WidgetFrame>) -> Result<Native, String>>;
type Answer = Result<Value, String>;

const ENDED: &str = "The widget ended before it answered.";

/// One place that shows a widget. It emits what the widget says; `Ready`, `Height` and `Answer` stay in the frame.
pub struct WidgetFrame {
    /// How to make the native view, until it is made.
    build: Option<Build>,
    host: Option<Rc<RefCell<NativeHost>>>,
    unavailable: Option<String>,
    /// The shell listens.
    ready: bool,
    shown: bool,
    height: Option<f32>,
    html: Option<String>,
    look: Option<Look>,
    state: Option<Value>,
    place: Option<Post>,
    runs: HashMap<u64, Sender<Answer>>,
    next_run: u64,
    #[cfg(any(test, feature = "test-support"))]
    posts: Vec<Post>,
}

impl EventEmitter<Message> for WidgetFrame {}

impl WidgetFrame {
    /// Builds no native view yet: that happens when the frame is first painted while it may be shown.
    pub fn new(_window: &mut Window, cx: &mut Context<Self>) -> Self {
        cx.on_release(|this, cx| page::cover(false, false, this.host.as_ref(), cx)).detach();
        if cfg!(any(test, feature = "test-support")) {
            Self::with_build(None, Some("No native web view in a test window.".to_owned()))
        } else {
            Self::with_build(Some(Box::new(native::build_widget)), None)
        }
    }

    pub(crate) fn with_build(build: Option<Build>, unavailable: Option<String>) -> Self {
        Self {
            build,
            host: None,
            unavailable,
            ready: false,
            shown: false,
            height: None,
            html: None,
            look: None,
            state: None,
            place: None,
            runs: HashMap::new(),
            next_run: 0,
            #[cfg(any(test, feature = "test-support"))]
            posts: Vec::new(),
        }
    }

    /// Hands `post` to the shell once it listens. Before that, what it needs is posted again at `Ready`.
    fn post(&mut self, post: Post) {
        if self.ready
            && let Some(host) = &self.host
        {
            let host = host.borrow();
            if matches!(post, Post::Open { .. }) {
                host.native().allow_frame();
            }
            host.native().evaluate(&script(&post));
        }
        #[cfg(any(test, feature = "test-support"))]
        self.posts.push(post);
    }

    /// Runs `html` from the start, with the look and the state set before or after it. The same HTML again does
    /// nothing.
    pub fn open(&mut self, html: &str, _cx: &mut Context<Self>) {
        if self.html.as_deref() == Some(html) {
            return;
        }
        self.html = Some(html.to_owned());
        // The page that was asked runs no more.
        self.runs.clear();
        self.post(Post::Open { html: html.to_owned() });
    }

    pub fn set_look(&mut self, look: Look, _cx: &mut Context<Self>) {
        self.look = Some(look.clone());
        self.post(Post::Look { look });
    }

    /// The state as it is saved.
    pub fn set_state(&mut self, value: Value, _cx: &mut Context<Self>) {
        self.state = Some(value.clone());
        self.post(Post::State { value });
    }

    /// The change or the send `id` of a message is done, or refused with a sentence.
    pub fn settle(&mut self, id: u64, result: Result<(), String>, _cx: &mut Context<Self>) {
        self.post(Post::Settled { id, error: result.err() });
    }

    /// The request `id` of the page has its answer, or a sentence why not.
    pub fn fetched(&mut self, id: u64, result: Result<Reply, String>, _cx: &mut Context<Self>) {
        let (reply, error) = match result {
            Ok(reply) => (Some(reply), None),
            Err(error) => (None, Some(error)),
        };
        self.post(Post::Fetched { id, reply, error });
    }

    /// Runs the body of an async function in the widget and gives what it returned.
    pub fn run(&mut self, code: &str, cx: &mut Context<Self>) -> Task<Result<Value, String>> {
        if self.host.is_none() && !cfg!(any(test, feature = "test-support")) {
            return Task::ready(Err("The widget is not shown.".to_owned()));
        }
        self.next_run += 1;
        let id = self.next_run;
        let (send, receive) = async_channel::bounded(1);
        self.runs.insert(id, send);
        self.post(Post::Run { id, code: code.to_owned() });
        cx.background_executor().spawn(async move { receive.recv().await.unwrap_or_else(|_| Err(ENDED.to_owned())) })
    }

    /// As `WebView::set_shown`.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if page::set_shown(&mut self.shown, shown, self.host.as_ref()) {
            cx.notify();
        }
    }

    /// As `WebView::set_placed`.
    pub fn set_placed(&mut self, placed: bool, covered: bool, cx: &mut Context<Self>) {
        page::cover(placed, covered, self.host.as_ref(), cx);
        self.set_shown(placed && !covered, cx);
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    /// Makes the native view now, hidden, when there is none: the widget runs without having been painted.
    pub fn start(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.host.is_none() && self.build_native(window, cx).strong_count() > 0 {
            let place = Bounds::new(gpui::Point::default(), gpui::size(gpui::px(400.), gpui::px(300.)));
            self.set_place(place, place);
        }
    }

    /// Gives the visible widget the keyboard.
    pub fn focus(&mut self, _cx: &mut Context<Self>) {
        if self.shown
            && let Some(host) = &self.host
        {
            host.borrow().focus();
        }
    }

    /// The height of the content; `None` until the widget told it.
    pub fn height(&self) -> Option<f32> {
        self.height
    }

    /// Why there is no native web view, if there is none.
    pub fn unavailable(&self) -> Option<&str> {
        self.unavailable.as_deref()
    }

    pub(crate) fn host(&self) -> Option<&Rc<RefCell<NativeHost>>> {
        self.host.as_ref()
    }

    /// Makes the native view the first time it is asked; gives the host, or none when there is none.
    pub(crate) fn build_native(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Weak<RefCell<NativeHost>> {
        if let Some(build) = self.build.take() {
            match build(window, cx) {
                Ok((view, events)) => self.host = Some(Rc::new(RefCell::new(NativeHost::new(view, events)))),
                Err(reason) => {
                    self.unavailable = Some(reason);
                    cx.notify();
                }
            }
        }
        self.host.as_ref().map(Rc::downgrade).unwrap_or_default()
    }

    /// The native view covers `clipped`; the shell moves the whole widget inside it. Posts only a change.
    pub(crate) fn set_place(&mut self, whole: Bounds<Pixels>, clipped: Bounds<Pixels>) {
        let place = Post::Place {
            x: f32::from(whole.origin.x - clipped.origin.x),
            y: f32::from(whole.origin.y - clipped.origin.y),
            width: f32::from(whole.size.width),
            height: f32::from(whole.size.height),
        };
        if self.place.as_ref() != Some(&place) {
            self.place = Some(place.clone());
            self.post(place);
        }
    }

    /// A message of the native view, as text.
    pub(crate) fn receive_text(&mut self, text: String, cx: &mut Context<Self>) {
        if let Some(message) = olivin_widgets::message(&text) {
            self.take(message, cx);
        }
    }

    fn take(&mut self, message: Message, cx: &mut Context<Self>) {
        match message {
            Message::Ready => {
                self.ready = true;
                self.runs.clear();
                // The look first: the widget is never shown without it.
                let posts = [
                    self.look.clone().map(|look| Post::Look { look }),
                    self.state.clone().map(|value| Post::State { value }),
                    self.place.clone(),
                    self.html.clone().map(|html| Post::Open { html }),
                ];
                for post in posts.into_iter().flatten() {
                    self.post(post);
                }
            }
            Message::Answer { id, value, error } => {
                if let Some(send) = self.runs.remove(&id) {
                    let _ = send.try_send(error.map_or_else(|| Ok(value.unwrap_or(Value::Null)), Err));
                }
            }
            Message::Height { height } => {
                if height.is_finite() && height >= 0.0 && self.height != Some(height) {
                    self.height = Some(height);
                    cx.notify();
                }
            }
            message => cx.emit(message),
        }
    }

    /// Everything the app gave the page, in order, also while no page is there.
    #[cfg(any(test, feature = "test-support"))]
    pub fn posts(&self) -> &[Post] {
        &self.posts
    }

    /// A message as from the page.
    #[cfg(any(test, feature = "test-support"))]
    pub fn receive(&mut self, message: Message, cx: &mut Context<Self>) {
        self.take(message, cx);
    }
}

impl Render for WidgetFrame {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        Page::widget(self, cx.weak_entity(), cx)
    }
}
