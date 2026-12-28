//! A page that answers its HTML and its words, for the tests of the app: no native view.

use std::cell::RefCell;
use std::rc::Rc;

use async_channel::Sender;
use gpui::{Bounds, Context, Pixels, Task};
use serde_json::json;

use crate::{NativeHost, NativeView, SELECTION, SELECTION_FRAGMENT, SOURCE, WebView};

/// The page of the test: what the scripts that read it get.
struct StandIn {
    address: String,
    html: String,
    words: String,
    /// The scripts a native page would not answer at once.
    waiting: RefCell<Vec<Sender<String>>>,
}

impl NativeView for StandIn {
    fn set_bounds(&self, _bounds: Bounds<Pixels>) -> bool {
        true
    }

    fn set_visible(&self, _visible: bool) -> bool {
        true
    }

    fn focus(&self) {}

    fn focus_parent(&self) {}

    fn load(&self, _address: &str) {}

    fn evaluate(&self, _script: &str) {}

    fn run(&self, script: &str, answer: Sender<String>) {
        let value = if script == SOURCE {
            json!({ "url": self.address, "html": self.html })
        } else if script == SELECTION_FRAGMENT {
            json!({ "text": self.words, "html": if self.words.is_empty() { "" } else { self.html.as_str() } })
        } else if script == SELECTION {
            json!({ "url": self.address, "text": self.words })
        } else {
            serde_json::Value::Null
        };
        if answer.try_send(value.to_string()).is_err() {
            self.waiting.borrow_mut().push(answer);
        }
    }
}

impl WebView {
    /// What the script of the page would send.
    pub fn guard_for_test(&mut self, message: &str, cx: &mut Context<Self>) {
        let page = self.address.clone();
        self.guard(&page, message, cx);
    }

    /// Puts a page in place of the native child that answers `html` as its source and `words` as its selection, so a
    /// test of another crate reads the page the reader view and the saving work on.
    pub fn stand_in_for_test(&mut self, html: &str, words: &str, cx: &mut Context<Self>) {
        let page = StandIn {
            address: self.address.clone(),
            html: html.to_owned(),
            words: words.to_owned(),
            waiting: RefCell::default(),
        };
        self.host = Ok(Rc::new(RefCell::new(NativeHost::new(Box::new(page), Task::ready(())))));
        cx.notify();
    }
}
