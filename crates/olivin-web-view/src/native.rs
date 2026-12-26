use std::borrow::Cow;
use std::cell::Cell;
use std::rc::Rc;
#[cfg(target_os = "macos")]
use std::sync::Arc;

use async_channel::Sender;
use gpui::{Bounds, Context, Pixels, Window};
use wry::dpi::{LogicalPosition, LogicalSize};
use wry::http::{HeaderValue, Response, header::CONTENT_TYPE};
use wry::{BackgroundThrottlingPolicy, NewWindowResponse, PageLoadEvent, Rect, WebViewBuilder};

use crate::events::{NativeMessage, forward, listen};
use crate::{BLANK, Native, NativeView, WebView, WebViewEvent, WidgetFrame, allows_navigation};

/// The scheme the shell of a widget is served from: its address must be one the message handler can read.
const SCHEME: &str = "olivine-widget";
/// Where the shell stands. wry gives a custom scheme this address on Windows and the plain one elsewhere.
#[cfg(target_os = "windows")]
const SHELL: &str = "http://olivine-widget.shell/";
#[cfg(not(target_os = "windows"))]
const SHELL: &str = "olivine-widget://shell/";
/// The address of the widget's frame inside the shell.
const FRAME: &str = "about:srcdoc";

/// What every native view starts as: hidden, without the keyboard, without downloads.
fn hidden() -> WebViewBuilder<'static> {
    WebViewBuilder::new()
        .with_visible(false)
        .with_focused(false)
        .with_bounds(Rect::default())
        .with_devtools(false)
        .with_download_started_handler(|_, _| false)
}

pub(crate) fn build(address: &str, window: &Window, cx: &mut Context<WebView>) -> Result<Native, String> {
    let (send, receive) = async_channel::unbounded();
    let title = send.clone();
    let popup = send.clone();
    let started = Cell::new(false);
    let initial_blank = Cell::new(address.is_empty());
    let view = hidden()
        .with_navigation_handler(|address| allows_navigation(&address))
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
    Ok((Box::new(Child { view, frames: Rc::default() }), listen(receive, cx)))
}

/// The native view of a widget: the shell, loaded once, and a message handler that hears the shell only.
pub(crate) fn build_widget(window: &mut Window, cx: &mut Context<WidgetFrame>) -> Result<Native, String> {
    let (send, receive) = async_channel::unbounded::<String>();
    let loaded = Cell::new(false);
    let frames: Rc<Cell<u32>> = Rc::default();
    let allowed = frames.clone();
    let view = hidden()
        // A widget that runs in the background is a hidden view: its timers must go on.
        .with_background_throttling(BackgroundThrottlingPolicy::Disabled)
        .with_custom_protocol(SCHEME.to_owned(), |_, _| {
            let mut response = Response::new(Cow::Borrowed(olivin_widgets::shell().as_bytes()));
            response.headers_mut().insert(CONTENT_TYPE, HeaderValue::from_static("text/html; charset=utf-8"));
            response
        })
        // The shell once; then one document of a frame for every widget the shell opens, none for a frame a widget
        // makes itself: the bridge, which closes what the policy leaves open, is not in there.
        .with_navigation_handler(move |address| match allowed.get().checked_sub(1) {
            Some(left) if address == FRAME => {
                allowed.set(left);
                true
            }
            _ => address == SHELL && !loaded.replace(true),
        })
        .with_new_window_req_handler(|_, _| NewWindowResponse::Deny)
        .with_ipc_handler(move |request| {
            if request.uri().to_string().starts_with(SHELL) {
                let _ = send.try_send(request.into_body());
            }
        })
        .with_url(SHELL)
        .build_as_child(window)
        .map_err(|error| format!("Cannot open the native web view: {error}"))?;
    let events = forward(receive, cx, |frame: &mut WidgetFrame, text: String, cx| {
        if let Some(message) = olivin_widgets::message(&text) {
            frame.receive(message, cx);
        }
    });
    Ok((Box::new(Child { view, frames }), events))
}

struct Child {
    view: wry::WebView,
    /// How many frames the shell of a widget may still load.
    frames: Rc<Cell<u32>>,
}

impl NativeView for Child {
    fn set_bounds(&self, bounds: Bounds<Pixels>) -> bool {
        self.view
            .set_bounds(Rect {
                position: LogicalPosition::new(f64::from(bounds.origin.x), f64::from(bounds.origin.y)).into(),
                size: LogicalSize::new(f64::from(bounds.size.width), f64::from(bounds.size.height)).into(),
            })
            .is_ok()
    }

    fn set_visible(&self, visible: bool) -> bool {
        self.view.set_visible(visible).is_ok()
    }

    /// AppKit draws the view, with the page in it, into a bitmap: a few milliseconds.
    #[cfg(target_os = "macos")]
    fn picture(&self) -> Option<Arc<gpui::RenderImage>> {
        use wry::WebViewExtMacOS;
        let view = self.view.webview();
        let bounds = view.bounds();
        let bitmap = view.bitmapImageRepForCachingDisplayInRect(bounds)?;
        view.cacheDisplayInRect_toBitmapImageRep(bounds, &bitmap);
        let tiff = bitmap.TIFFRepresentation()?.to_vec();
        let mut pixels = image::load_from_memory_with_format(&tiff, image::ImageFormat::Tiff).ok()?.into_rgba8();
        // gpui wants blue first.
        pixels.pixels_mut().for_each(|image::Rgba([red, _, blue, _])| std::mem::swap(red, blue));
        Some(Arc::new(gpui::RenderImage::new(vec![image::Frame::new(pixels)])))
    }

    fn focus(&self) {
        let _ = self.view.focus();
    }

    fn focus_parent(&self) {
        let _ = self.view.focus_parent();
    }

    fn load(&self, address: &str) {
        let _ = self.view.load_url(address);
    }

    fn allow_frame(&self) {
        self.frames.set(self.frames.get().saturating_add(1));
    }

    fn evaluate(&self, script: &str) {
        let _ = self.view.evaluate_script(script);
    }

    fn run(&self, script: &str, answer: Sender<String>) {
        // When the script cannot be queued, the callback and with it `answer` is dropped: the task ends with `Err`.
        let _ = self.view.evaluate_script_with_callback(script, move |json| {
            let _ = answer.try_send(json);
        });
    }
}
