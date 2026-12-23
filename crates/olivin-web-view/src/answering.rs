//! A page for the tests of other crates: its scripts are answered by a function, without a native view.

use std::cell::RefCell;

use async_channel::Sender;
use gpui::{Bounds, Pixels, Task};

use crate::{NativeView, WebView, approved_address};

type Answer = Box<dyn Fn(&str, Sender<String>) -> Option<Sender<String>>>;

/// A sender the function gives back keeps its script waiting until the page is dropped.
struct Answering(Answer, RefCell<Vec<Sender<String>>>);

impl NativeView for Answering {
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
        if let Some(waiting) = (self.0)(script, answer) {
            self.1.borrow_mut().push(waiting);
        }
    }
}

impl WebView {
    /// A page at `address` whose scripts `answer` gets with their sender: it sends the JSON of a value, drops the
    /// sender (the page dropped the script), or gives it back to keep the script waiting.
    pub fn answering(address: &str, answer: impl Fn(&str, Sender<String>) -> Option<Sender<String>> + 'static) -> Self {
        let native = Answering(Box::new(answer), RefCell::default());
        Self::with_native(approved_address(address).unwrap_or_default(), Ok((Box::new(native), Task::ready(()))))
    }
}
