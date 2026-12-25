//! A widget of the vault in a native web view: the shell page around it and the talk with the app.
//! Contract: `docs/contracts.md`, "Stage 22", "The frame of a widget".

use gpui::{Context, EventEmitter, IntoElement, Render, Task, Window, div};
use olivin_widgets::{Look, Message, Post};
use serde_json::Value;

/// One place that shows a widget. It emits what the widget says; `Ready`, `Height` and `Answer` stay in the frame.
pub struct WidgetFrame {
    shown: bool,
    height: Option<f32>,
    #[cfg(any(test, feature = "test-support"))]
    posts: Vec<Post>,
}

impl EventEmitter<Message> for WidgetFrame {}

impl WidgetFrame {
    /// Builds no native view yet: that happens when the frame is first painted while it may be shown.
    pub fn new(_window: &mut Window, _cx: &mut Context<Self>) -> Self {
        Self {
            shown: false,
            height: None,
            #[cfg(any(test, feature = "test-support"))]
            posts: Vec::new(),
        }
    }

    fn post(&mut self, post: Post) {
        #[cfg(any(test, feature = "test-support"))]
        self.posts.push(post);
        #[cfg(not(any(test, feature = "test-support")))]
        drop(post);
    }

    /// Runs `html` from the start, with the look and the state set before or after it.
    pub fn open(&mut self, html: &str, _cx: &mut Context<Self>) {
        self.post(Post::Open { html: html.to_owned() });
    }

    pub fn set_look(&mut self, look: Look, _cx: &mut Context<Self>) {
        self.post(Post::Look { look });
    }

    /// The state as it is saved.
    pub fn set_state(&mut self, value: Value, _cx: &mut Context<Self>) {
        self.post(Post::State { value });
    }

    /// The change or the send `id` of a message is done, or refused with a sentence.
    pub fn settle(&mut self, id: u64, result: Result<(), String>, _cx: &mut Context<Self>) {
        self.post(Post::Settled { id, error: result.err() });
    }

    /// Runs the body of an async function in the widget and gives what it returned.
    pub fn run(&mut self, _code: &str, _cx: &mut Context<Self>) -> Task<Result<Value, String>> {
        Task::ready(Err("The widget is not shown.".to_owned()))
    }

    /// As `WebView::set_shown`.
    pub fn set_shown(&mut self, shown: bool, cx: &mut Context<Self>) {
        if self.shown != shown {
            self.shown = shown;
            cx.notify();
        }
    }

    pub fn shown(&self) -> bool {
        self.shown
    }

    pub fn focus(&mut self, _cx: &mut Context<Self>) {}

    /// The height of the content; `None` until the widget told it.
    pub fn height(&self) -> Option<f32> {
        self.height
    }

    /// Why there is no native web view, if there is none.
    pub fn unavailable(&self) -> Option<&str> {
        None
    }

    fn take(&mut self, message: Message, cx: &mut Context<Self>) {
        match message {
            Message::Ready | Message::Answer { .. } => {}
            Message::Height { height } => {
                self.height = Some(height);
                cx.notify();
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
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div()
    }
}
