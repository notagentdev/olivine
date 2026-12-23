//! A page for the tests of other crates: its scripts are answered by a function, without a native view.

use std::cell::RefCell;

use async_channel::Sender;
use gpui::{Bounds, Pixels, Task};

use crate::{NativeView, WebView, approved_address};

type Answer = Box<dyn Fn(&str) -> Option<String>>;

/// `None` from the function keeps a script waiting until the page is dropped.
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
        match (self.0)(script) {
            Some(json) => {
                let _ = answer.try_send(json);
            }
            None => self.1.borrow_mut().push(answer),
        }
    }
}

impl WebView {
    /// A page at `address` whose scripts `answer` answers with the JSON of their value.
    pub fn answering(address: &str, answer: impl Fn(&str) -> Option<String> + 'static) -> Self {
        let native = Answering(Box::new(answer), RefCell::default());
        Self::with_native(approved_address(address).unwrap_or_default(), Ok((Box::new(native), Task::ready(()))))
    }
}
