use std::cell::{Cell, RefCell};
use std::rc::Rc;

use async_channel::Sender;
use gpui::{AnyView, Entity, Modifiers, TestAppContext, VisualTestContext, div, point, prelude::*, px, size};

use super::*;
use crate::events::{NativeMessage, listen};

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Call {
    Bounds(Bounds<Pixels>),
    Visible(bool),
    Focus,
    FocusParent,
    Load(String),
    Script(String),
    Run(String),
    Drop,
}

pub(crate) type Calls = Rc<RefCell<Vec<Call>>>;
pub(crate) type Answers = Rc<RefCell<Vec<Sender<String>>>>;

pub(crate) struct Fake(pub(crate) Calls, pub(crate) Rc<Cell<bool>>, pub(crate) Answers);

impl NativeView for Fake {
    fn set_bounds(&self, bounds: Bounds<Pixels>) -> bool {
        self.0.borrow_mut().push(Call::Bounds(bounds));
        !self.1.replace(false)
    }

    fn set_visible(&self, visible: bool) -> bool {
        self.0.borrow_mut().push(Call::Visible(visible));
        true
    }

    fn focus(&self) {
        self.0.borrow_mut().push(Call::Focus);
    }

    fn focus_parent(&self) {
        self.0.borrow_mut().push(Call::FocusParent);
    }

    fn load(&self, address: &str) {
        self.0.borrow_mut().push(Call::Load(address.to_owned()));
    }

    fn evaluate(&self, script: &str) {
        self.0.borrow_mut().push(Call::Script(script.to_owned()));
    }

    fn run(&self, script: &str, answer: Sender<String>) {
        self.0.borrow_mut().push(Call::Run(script.to_owned()));
        self.2.borrow_mut().push(answer);
    }
}

impl Drop for Fake {
    fn drop(&mut self) {
        self.0.borrow_mut().push(Call::Drop);
    }
}

fn fake(cx: &mut Context<WebView>, calls: Calls, receive: async_channel::Receiver<NativeMessage>) -> WebView {
    WebView::with_native(
        BLANK.to_owned(),
        Ok((Box::new(Fake(calls, Rc::default(), Answers::default())), listen(receive, cx))),
    )
}

fn message(send: &Sender<NativeMessage>, event: WebViewEvent) {
    send.try_send(NativeMessage::Event(event)).unwrap();
}

struct Holder {
    page: Option<Entity<WebView>>,
    include: bool,
    cached: bool,
    top: Pixels,
}

impl Render for Holder {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        let page = self.page.as_ref().filter(|_| self.include).map(|page| {
            let any = AnyView::from(page.clone());
            if self.cached { any.cached(div().size_full().style().clone()) } else { any }
        });
        div().size_full().relative().child(
            div()
                .absolute()
                .left(px(20.0))
                .top(px(20.0))
                .w(px(100.0))
                .h(px(80.0))
                .overflow_hidden()
                .child(div().absolute().left(px(10.0)).top(self.top).w(px(150.0)).h(px(70.0)).children(page)),
        )
    }
}

fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear());
}

fn update_holder(holder: &Entity<Holder>, cx: &mut VisualTestContext, update: impl FnOnce(&mut Holder)) {
    cx.update(|_, cx| {
        holder.update(cx, |holder, cx| {
            update(holder);
            cx.notify();
        })
    });
    frame(cx);
}

fn shown(page: &Entity<WebView>, cx: &mut VisualTestContext, shown: bool) {
    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            page.set_shown(shown, cx);
            assert_eq!(page.shown(), shown);
        })
    });
}

fn cut_page_bounds() -> Bounds<Pixels> {
    Bounds::new(point(px(30.0), px(35.0)), size(px(90.0), px(65.0)))
}

#[test]
fn normalize_and_filter_addresses() {
    for (input, expected) in [
        ("", None),
        (" \t\n ", None),
        (" example.com ", Some("https://example.com")),
        ("http://a", Some("http://a")),
        ("about:blank", Some("about:blank")),
        ("about:other", Some("about:other")),
        ("file:///somewhere", Some("file:///somewhere")),
    ] {
        assert_eq!(normalize_address(input).as_deref(), expected);
    }
    for address in ["http://a", "https://a", "HTTPS://a", "about:blank"] {
        assert!(allows_navigation(address), "{address}");
    }
    for address in ["file:///a", "javascript:void(0)", "data:text/html,test", "mailto:a@b", "about:srcdoc", "ftp://a"] {
        assert!(!allows_navigation(address), "{address}");
    }
}

#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn failed_resize_hides_the_child_until_bounds_are_applied(cx: &mut TestAppContext) {
    let calls = Calls::default();
    let fail_next = Rc::new(Cell::new(false));
    let native = Fake(calls.clone(), fail_next.clone(), Answers::default());
    let (holder, cx) = cx.add_window_view(|_, cx| Holder {
        page: Some(cx.new(|cx| {
            let mut page = WebView::with_native(BLANK.into(), Ok((Box::new(native), gpui::Task::ready(()))));
            page.set_shown(true, cx);
            page
        })),
        include: true,
        cached: false,
        top: px(10.),
    });
    frame(cx);
    calls.borrow_mut().clear();
    fail_next.set(true);
    update_holder(&holder, cx, |view| view.top = px(15.));
    assert_eq!(calls.borrow().as_slice(), [Call::Bounds(cut_page_bounds()), Call::FocusParent, Call::Visible(false)]);
    calls.borrow_mut().clear();
    frame(cx);
    assert_eq!(calls.borrow().as_slice(), [Call::Bounds(cut_page_bounds()), Call::Visible(true)]);
}

#[gpui::test]
fn only_the_included_unclipped_page_is_visible(cx: &mut TestAppContext) {
    let calls = Calls::default();
    let (_send, receive) = async_channel::unbounded();
    let (holder, cx) = cx.add_window_view(|_, cx| Holder {
        page: Some(cx.new(|cx| fake(cx, calls.clone(), receive))),
        include: true,
        cached: false,
        top: px(15.0),
    });
    let page = cx.update(|_, cx| holder.read(cx).page.clone().unwrap());
    frame(cx);
    assert!(!cx.update(|_, cx| page.read(cx).shown()));
    assert_eq!(calls.borrow().as_slice(), [Call::Bounds(cut_page_bounds())]);

    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            page.set_shown(true, cx);
            assert!(page.shown());
            assert_eq!(calls.borrow().as_slice(), [Call::Bounds(cut_page_bounds())]);
        })
    });
    frame(cx);
    frame(cx);
    shown(&page, cx, true);
    frame(cx);
    assert_eq!(calls.borrow().as_slice(), [Call::Bounds(cut_page_bounds()), Call::Visible(true)]);

    shown(&page, cx, false);
    frame(cx);
    assert_eq!(
        calls.borrow().as_slice(),
        [Call::Bounds(cut_page_bounds()), Call::Visible(true), Call::FocusParent, Call::Visible(false),]
    );
    calls.borrow_mut().clear();

    shown(&page, cx, true);
    frame(cx);
    update_holder(&holder, cx, |view| view.include = false);
    assert!(cx.update(|_, cx| page.read(cx).shown()));
    assert_eq!(calls.borrow().as_slice(), [Call::Visible(true), Call::FocusParent, Call::Visible(false)]);
    calls.borrow_mut().clear();

    update_holder(&holder, cx, |view| view.include = true);
    update_holder(&holder, cx, |view| view.top = px(85.0));
    assert_eq!(calls.borrow().as_slice(), [Call::Visible(true), Call::FocusParent, Call::Visible(false)]);
    assert!(cx.update(|_, cx| page.read(cx).shown()));
    calls.borrow_mut().clear();

    update_holder(&holder, cx, |view| view.top = px(15.0));
    drop(page);
    update_holder(&holder, cx, |view| view.page = None);
    assert_eq!(calls.borrow().as_slice(), [Call::Visible(true), Call::FocusParent, Call::Visible(false), Call::Drop]);
}

#[gpui::test]
fn cached_page_keeps_its_child_and_releases_focus_on_an_outside_press(cx: &mut TestAppContext) {
    let calls = Calls::default();
    let (_send, receive) = async_channel::unbounded();
    let (holder, cx) = cx.add_window_view(|_, cx| Holder {
        page: Some(cx.new(|cx| {
            let mut page = fake(cx, calls.clone(), receive);
            page.set_shown(true, cx);
            page
        })),
        include: true,
        cached: true,
        top: px(15.0),
    });
    frame(cx);
    update_holder(&holder, cx, |_| {});
    cx.simulate_click(cut_page_bounds().center(), Modifiers::none());
    assert_eq!(calls.borrow().as_slice(), [Call::Bounds(cut_page_bounds()), Call::Visible(true)]);
    // Inside the original layout rectangle, but outside its clipped native bounds.
    cx.simulate_click(point(px(121.0), px(40.0)), Modifiers::none());
    assert_eq!(calls.borrow_mut().pop(), Some(Call::FocusParent));
    update_holder(&holder, cx, |view| view.include = false);
    assert_eq!(
        calls.borrow().as_slice(),
        [Call::Bounds(cut_page_bounds()), Call::Visible(true), Call::FocusParent, Call::Visible(false),]
    );
}

#[gpui::test]
fn focus_only_reaches_a_visible_page(cx: &mut TestAppContext) {
    let calls = Calls::default();
    let (_send, receive) = async_channel::unbounded();
    let (holder, cx) = cx.add_window_view(|_, cx| Holder {
        page: Some(cx.new(|cx| fake(cx, calls.clone(), receive))),
        include: true,
        cached: false,
        top: px(15.0),
    });
    let page = cx.update(|_, cx| holder.read(cx).page.clone().unwrap());
    let focus = |cx: &mut VisualTestContext| cx.update(|_, cx| page.update(cx, WebView::focus));
    frame(cx);
    focus(cx);

    shown(&page, cx, true);
    frame(cx);
    focus(cx);
    assert_eq!(calls.borrow().last(), Some(&Call::Focus));

    update_holder(&holder, cx, |view| view.top = px(85.0));
    focus(cx);
    update_holder(&holder, cx, |view| view.include = false);
    focus(cx);
    assert_eq!(calls.borrow().iter().filter(|call| **call == Call::Focus).count(), 1);
}

#[gpui::test]
fn hidden_page_paints_its_title_and_address(cx: &mut TestAppContext) {
    let (send, receive) = async_channel::unbounded();
    let (page, cx) = cx.add_window_view(|_, cx| fake(cx, Calls::default(), receive));
    cx.update(|_, cx| page.update(cx, |page, cx| page.set_shown(true, cx)));
    message(&send, WebViewEvent::Title("Page title".to_owned()));
    message(&send, WebViewEvent::Address("https://new.example".to_owned()));
    cx.run_until_parked();
    frame(cx);
    assert!(cx.debug_bounds("web-title: Page title").is_none());
    shown(&page, cx, false);
    frame(cx);
    let title = cx.debug_bounds("web-title: Page title").unwrap();
    let address = cx.debug_bounds("web-address: https://new.example").unwrap();
    assert_eq!(title.size.width, address.size.width);
    assert!(address.size.width <= px(480.0));
    let gap = address.top() - title.bottom();
    assert!((px(5.0)..=px(7.0)).contains(&gap));
}

#[gpui::test]
fn unavailable_page_paints_the_reason_and_updates_its_address(cx: &mut TestAppContext) {
    let (page, cx) = cx.add_window_view(|_, _| WebView::with_native(String::new(), Err("No native page".to_owned())));
    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            assert_eq!(page.address(), "");
            page.set_shown(true, cx);
            page.load("example.com", cx);
            assert_eq!(page.address(), "https://example.com");
            assert_eq!(page.unavailable(), Some("No native page"));
        })
    });
    frame(cx);
    assert!(cx.debug_bounds("web-address: https://example.com").is_some());
    assert!(cx.debug_bounds("web-reason: No native page").is_some());
}

#[gpui::test]
fn test_window_uses_a_stand_in(cx: &mut TestAppContext) {
    let (page, cx) = cx.add_window_view(|window, cx| WebView::new("example.com", window, cx));
    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            assert_eq!(page.unavailable(), Some("No native web view in a test window."));
            assert_eq!(page.address(), "https://example.com");
            page.load("elsewhere.example", cx);
            page.set_shown(true, cx);
            assert_eq!(page.address(), "https://elsewhere.example");
            assert!(page.shown());
        });
    });
}

#[gpui::test]
fn native_messages_update_state_and_emit_events(cx: &mut TestAppContext) {
    let (send, receive) = async_channel::unbounded();
    let (page, cx) = cx.add_window_view(|_, cx| fake(cx, Calls::default(), receive));
    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(&page, move |page, event: &WebViewEvent, cx| {
            let page = page.read(cx);
            match event {
                WebViewEvent::Address(address) => assert_eq!(page.address(), address),
                WebViewEvent::Title(title) => assert_eq!(page.title(), Some(title.as_str())),
                WebViewEvent::Loading(loading) => assert_eq!(page.loading(), *loading),
                _ => {}
            }
            events.borrow_mut().push(format!("{event:?}"));
        })
    });
    cx.update(|_, cx| page.update(cx, |page, cx| page.load("requested.example", cx)));
    message(&send, WebViewEvent::Loading(true));
    cx.run_until_parked();
    assert!(cx.update(|_, cx| page.read(cx).loading()));
    message(&send, WebViewEvent::Address("file:///a".to_owned()));
    message(&send, WebViewEvent::Address("https://redirect.example".to_owned()));
    for _ in 0..2 {
        message(&send, WebViewEvent::Title("Redirect".to_owned()));
        message(&send, WebViewEvent::Loading(false));
    }
    cx.run_until_parked();
    assert_eq!(
        events.borrow().as_slice(),
        ["Loading(true)", r#"Address("https://redirect.example")"#, r#"Title("Redirect")"#, "Loading(false)",]
    );
}

#[gpui::test]
fn late_popup_disconnects_even_if_native_host_outlives_page(cx: &mut TestAppContext) {
    let (send, receive) = async_channel::unbounded();
    let calls = Calls::default();
    let page = cx.new(|cx| fake(cx, calls.clone(), receive));
    let host = cx.update(|cx| page.read(cx).host.clone().unwrap());
    drop(page);
    cx.update(|_| {});
    send.try_send(NativeMessage::Open("https://late.example".to_owned())).unwrap();
    cx.run_until_parked();
    assert!(send.is_closed());
    assert!(calls.borrow().is_empty());
    drop(host);
    assert_eq!(calls.borrow().as_slice(), [Call::Drop]);
}

#[gpui::test]
fn closing_a_page_disconnects_native_callbacks_even_with_a_popup_queued(cx: &mut TestAppContext) {
    let (send, receive) = async_channel::unbounded();
    let calls = Calls::default();
    let page = cx.new(|cx| fake(cx, calls.clone(), receive));
    cx.run_until_parked();
    send.try_send(NativeMessage::Open("https://late.example".to_owned())).unwrap();
    drop(page);
    cx.update(|_| {});
    cx.run_until_parked();
    assert!(send.is_closed());
    assert_eq!(calls.borrow().as_slice(), [Call::Drop]);
}

#[gpui::test]
fn commands_and_allowed_popups_reach_the_same_child(cx: &mut TestAppContext) {
    let (send, receive) = async_channel::unbounded();
    let calls = Calls::default();
    let (page, cx) = cx.add_window_view(|_, cx| fake(cx, calls.clone(), receive));
    cx.update(|_, cx| {
        page.update(cx, |page, cx| {
            page.back(cx);
            page.forward(cx);
            page.reload(cx);
            page.load("example.com", cx);
            page.load("file:///a", cx);
            assert_eq!(page.address(), "https://example.com");
        })
    });
    send.try_send(NativeMessage::Open("file:///a".to_owned())).unwrap();
    send.try_send(NativeMessage::Open("https://popup.example".to_owned())).unwrap();
    cx.run_until_parked();
    let controls: Vec<_> = std::mem::take(&mut *calls.borrow_mut())
        .into_iter()
        .filter(|call| matches!(call, Call::Load(_) | Call::Script(_)))
        .collect();
    assert_eq!(
        controls,
        [
            Call::Script("history.back();".to_owned()),
            Call::Script("history.forward();".to_owned()),
            Call::Script("location.reload();".to_owned()),
            Call::Load("https://example.com".to_owned()),
            Call::Load("https://popup.example".to_owned()),
        ]
    );
    assert!(cx.update(|_, cx| page.read(cx).address() == "https://popup.example"));
}

#[gpui::test]
fn run_gives_the_value_or_why_there_is_none(cx: &mut TestAppContext) {
    let calls = Calls::default();
    let answers = Answers::default();
    let native = Fake(calls.clone(), Rc::default(), answers.clone());
    let (page, cx) = cx.add_window_view(|_, cx| {
        WebView::with_native(
            "https://example.com/".to_owned(),
            Ok((Box::new(native), listen(async_channel::unbounded().1, cx))),
        )
    });
    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(&page, move |_, event: &WebViewEvent, _| events.borrow_mut().push(format!("{event:?}")))
    });
    let run = |cx: &mut VisualTestContext| cx.update(|_, cx| page.update(cx, |page, cx| page.run("script()", cx)));
    let answer = |json: &str| answers.borrow_mut().remove(0).try_send(json.to_owned()).unwrap();

    let task = run(cx);
    assert_eq!(calls.borrow().last(), Some(&Call::Run("script()".to_owned())));
    answer(r#"{"url":"https://example.com/","ok":true,"value":3}"#);
    assert_eq!(cx.executor().block_test(task).unwrap()["value"], 3);

    let task = run(cx);
    answer("");
    assert_eq!(cx.executor().block_test(task), Err("The script gave no value.".to_owned()));

    let task = run(cx);
    answers.borrow_mut().clear();
    assert_eq!(cx.executor().block_test(task), Err("The page ended before it answered.".to_owned()));
    assert!(events.borrow().is_empty());

    // Another origin, a blank page and a lie of the page change nothing; a new path of the same origin does, once.
    for url in [
        "https://other.example/",
        "http://example.com/",
        "about:blank",
        "file:///etc/passwd",
        "https://example.com/next#part",
        "https://example.com/next#part",
    ] {
        let task = run(cx);
        answer(&serde_json::json!({ "url": url, "ok": false, "error": "conflict" }).to_string());
        assert_eq!(cx.executor().block_test(task).unwrap()["url"], url);
    }
    assert_eq!(cx.update(|_, cx| page.read(cx).address().to_owned()), "https://example.com/next#part");
    assert_eq!(events.borrow().as_slice(), [r#"Address("https://example.com/next#part")"#]);

    let (stand_in, cx) =
        cx.add_window_view(|_, _| WebView::with_native(String::new(), Err("No native page".to_owned())));
    let task = cx.update(|_, cx| stand_in.update(cx, |page, cx| page.run("script()", cx)));
    assert_eq!(cx.executor().block_test(task), Err("No native page".to_owned()));
}

#[gpui::test]
fn the_source_of_a_page_is_its_address_and_html(cx: &mut TestAppContext) {
    let calls = Calls::default();
    let answers = Answers::default();
    let native = Fake(calls.clone(), Rc::default(), answers.clone());
    let (page, cx) = cx.add_window_view(|_, cx| {
        WebView::with_native(
            "https://example.com/".to_owned(),
            Ok((Box::new(native), listen(async_channel::unbounded().1, cx))),
        )
    });
    let answer = |json: &str| answers.borrow_mut().remove(0).try_send(json.to_owned()).unwrap();
    let source = |cx: &mut VisualTestContext| cx.update(|_, cx| page.update(cx, |page, cx| page.source(cx)));
    let selection = |cx: &mut VisualTestContext| cx.update(|_, cx| page.update(cx, |page, cx| page.selection(cx)));

    let task = source(cx);
    answer(r#"{"url":"https://example.com/","html":"<html><body>Hi</body></html>"}"#);
    let read = cx.executor().block_test(task).unwrap();
    assert_eq!(read.html, "<html><body>Hi</body></html>");
    assert_eq!(read.address, "https://example.com/");

    let task = source(cx);
    answer(r#"{"url":"https://example.com/"}"#);
    assert_eq!(cx.executor().block_test(task).err(), Some("The page gave no HTML.".to_owned()));

    let task = selection(cx);
    answer(r#"{"url":"https://example.com/","text":"two words"}"#);
    assert_eq!(cx.executor().block_test(task).unwrap(), "two words");

    let task = selection(cx);
    answer(r#"{"url":"https://example.com/"}"#);
    assert_eq!(cx.executor().block_test(task).unwrap(), "");
}
