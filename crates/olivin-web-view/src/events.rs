use async_channel::Receiver;
use gpui::{Context, Task};

use crate::{WebView, WebViewEvent, allows_navigation};

pub(crate) enum NativeMessage {
    Event(WebViewEvent),
    Open(String),
}

/// The callbacks know only about the channel. The task runs updates on the gpui thread.
pub(crate) fn listen(receive: Receiver<NativeMessage>, cx: &mut Context<WebView>) -> Task<()> {
    cx.spawn(async move |this, cx| {
        while let Ok(message) = receive.recv().await {
            if this.update(cx, |page, cx| page.receive(message, cx)).is_err() {
                break;
            }
        }
    })
}

impl WebView {
    fn receive(&mut self, message: NativeMessage, cx: &mut Context<Self>) {
        let event = match message {
            NativeMessage::Event(event) => event,
            NativeMessage::Open(address) => {
                if allows_navigation(&address) {
                    self.load(&address, cx);
                }
                return;
            }
        };
        match &event {
            WebViewEvent::Address(address) if allows_navigation(address) => self.address.clone_from(address),
            WebViewEvent::Title(title) if !self.address.is_empty() && self.title() != Some(title) => {
                self.title = Some(title.clone());
            }
            WebViewEvent::Loading(loading) if *loading != self.loading => self.loading = *loading,
            _ => return,
        }
        cx.emit(event);
        cx.notify();
    }
}
