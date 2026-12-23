use std::cell::Cell;

use async_channel::Sender;
use gpui::{Bounds, Context, Pixels, Window};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::{NewWindowResponse, PageLoadEvent, Rect, WebViewBuilder};

use crate::events::{NativeMessage, listen};
use crate::{BLANK, Native, NativeView, WebView, WebViewEvent, allows_navigation};

pub(crate) fn build(address: &str, window: &Window, cx: &mut Context<WebView>) -> Result<Native, String> {
    let (send, receive) = async_channel::unbounded();
    let title = send.clone();
    let popup = send.clone();
    let started = Cell::new(false);
    let initial_blank = Cell::new(address.is_empty());
    let view = WebViewBuilder::new()
        .with_visible(false)
        .with_focused(false)
        .with_bounds(Rect::default())
        .with_devtools(false)
        .with_navigation_handler(|address| allows_navigation(&address))
        .with_download_started_handler(|_, _| false)
        .with_new_window_req_handler(move |address, _| {
            if allows_navigation(&address) {
                let _ = popup.try_send(NativeMessage::Open(address));
            }
            NewWindowResponse::Deny
        })
        .with_document_title_changed_handler(move |text| {
            let _ = title.try_send(NativeMessage::Event(WebViewEvent::Title(text)));
        })
        .with_on_page_load_handler(move |event, address| {
            // The blank document behind an empty address is not a user navigation.
            if initial_blank.get() {
                if address == BLANK && matches!(event, PageLoadEvent::Started) {
                    return;
                }
                initial_blank.set(false);
            }
            let send_event = |event| {
                let _ = send.try_send(NativeMessage::Event(event));
            };
            match event {
                PageLoadEvent::Started if allows_navigation(&address) => {
                    started.set(true);
                    send_event(WebViewEvent::Loading(true));
                }
                // WebView2 can report completion for a cancelled navigation too.
                PageLoadEvent::Finished if started.replace(false) => {
                    if allows_navigation(&address) {
                        send_event(WebViewEvent::Address(address));
                    }
                    send_event(WebViewEvent::Loading(false));
                }
                _ => {}
            }
        })
        .with_url(if address.is_empty() { BLANK } else { address })
        .build_as_child(window)
        .map_err(|error| format!("Cannot open the native web view: {error}"))?;
    Ok((Box::new(Child(view)), listen(receive, cx)))
}

struct Child(wry::WebView);

impl NativeView for Child {
    fn set_bounds(&self, bounds: Bounds<Pixels>) -> bool {
        self.0
            .set_bounds(Rect {
                position: LogicalPosition::new(f64::from(bounds.origin.x), f64::from(bounds.origin.y)).into(),
                size: LogicalSize::new(f64::from(bounds.size.width), f64::from(bounds.size.height)).into(),
            })
            .is_ok()
    }

    fn set_visible(&self, visible: bool) -> bool {
        self.0.set_visible(visible).is_ok()
    }

    fn focus(&self) {
        let _ = self.0.focus();
    }

    fn focus_parent(&self) {
        let _ = self.0.focus_parent();
    }

    fn load(&self, address: &str) {
        let _ = self.0.load_url(address);
    }

    fn evaluate(&self, script: &str) {
        let _ = self.0.evaluate_script(script);
    }

    fn run(&self, script: &str, answer: Sender<String>) {
        // When the script cannot be queued, the callback and with it `answer` is dropped: the task ends with `Err`.
        let _ = self.0.evaluate_script_with_callback(script, move |json| {
            let _ = answer.try_send(json);
        });
    }
}
