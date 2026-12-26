use std::cell::{Cell, RefCell};
use std::rc::Rc;

use gpui::{Entity, TestAppContext, VisualTestContext, div, point, prelude::*, px, size};
use olivin_widgets::{Look, Message, Op, Post, Reply};
use serde_json::json;

use super::*;
use crate::web_view_tests::{Call, Calls, Fake};

fn frame(cx: &mut VisualTestContext) {
    cx.update(|window, cx| window.draw(cx).clear());
}

/// A frame of 150 by 70 at (30, 20 + top) in a box of 100 by 80 at (20, 20) that clips it.
struct Holder {
    frame: Entity<WidgetFrame>,
    top: f32,
}

impl Render for Holder {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().relative().child(
            div().absolute().left(px(20.0)).top(px(20.0)).w(px(100.0)).h(px(80.0)).overflow_hidden().child(
                div().absolute().left(px(10.0)).top(px(self.top)).w(px(150.0)).h(px(70.0)).child(self.frame.clone()),
            ),
        )
    }
}

/// A frame whose native view is a fake that records its calls; `built` counts how often it was made.
fn holder(cx: &mut TestAppContext, top: f32) -> (Entity<Holder>, Calls, Rc<Cell<u32>>, &mut VisualTestContext) {
    let calls = Calls::default();
    let built = Rc::new(Cell::new(0));
    let (holder, cx) = cx.add_window_view(|_, cx| {
        let (calls, built) = (calls.clone(), built.clone());
        let frame = cx.new(|_| {
            WidgetFrame::with_build(
                Some(Box::new(move |_, _| {
                    built.set(built.get() + 1);
                    Ok((Box::new(Fake(calls, Rc::default(), Rc::default())), Task::ready(())))
                })),
                None,
            )
        });
        Holder { frame, top }
    });
    (holder, calls, built, cx)
}

fn widget(holder: &Entity<Holder>, cx: &mut VisualTestContext) -> Entity<WidgetFrame> {
    cx.update(|_, cx| holder.read(cx).frame.clone())
}

fn update<R>(
    frame: &Entity<WidgetFrame>,
    cx: &mut VisualTestContext,
    f: impl FnOnce(&mut WidgetFrame, &mut Context<WidgetFrame>) -> R,
) -> R {
    cx.update(|_, cx| frame.update(cx, f))
}

fn posts(frame: &Entity<WidgetFrame>, cx: &mut VisualTestContext) -> Vec<Post> {
    cx.update(|_, cx| frame.read(cx).posts().to_vec())
}

fn places(frame: &Entity<WidgetFrame>, cx: &mut VisualTestContext) -> Vec<Post> {
    posts(frame, cx).into_iter().filter(|post| matches!(post, Post::Place { .. })).collect()
}

#[gpui::test]
fn the_native_view_is_made_at_the_first_paint_that_may_be_shown(cx: &mut TestAppContext) {
    let (holder, calls, built, cx) = holder(cx, 200.0);
    let widget = widget(&holder, cx);
    frame(cx);
    assert_eq!(built.get(), 0, "not shown");
    update(&widget, cx, |frame, cx| frame.set_shown(true, cx));
    frame(cx);
    assert_eq!(built.get(), 0, "clipped away");
    cx.update(|_, cx| {
        holder.update(cx, |holder, cx| {
            holder.top = 10.0;
            cx.notify();
        })
    });
    frame(cx);
    frame(cx);
    assert_eq!(built.get(), 1);
    let seen = Bounds::new(point(px(30.0), px(30.0)), size(px(90.0), px(70.0)));
    assert_eq!(calls.borrow().as_slice(), [Call::Bounds(seen), Call::Visible(true)]);
    assert_eq!(cx.update(|_, cx| widget.read(cx).unavailable().map(str::to_owned)), None);
}

/// A fake that can tell what it shows.
struct Pictured(Fake);

impl NativeView for Pictured {
    fn set_bounds(&self, bounds: Bounds<Pixels>) -> bool {
        self.0.set_bounds(bounds)
    }
    fn set_visible(&self, visible: bool) -> bool {
        self.0.set_visible(visible)
    }
    fn picture(&self) -> Option<Arc<RenderImage>> {
        Some(Arc::new(RenderImage::new(vec![image::Frame::new(image::RgbaImage::new(1, 1))])))
    }
    fn focus(&self) {
        self.0.focus();
    }
    fn focus_parent(&self) {
        self.0.focus_parent();
    }
    fn load(&self, address: &str) {
        self.0.load(address);
    }
    fn evaluate(&self, script: &str) {
        self.0.evaluate(script);
    }
    fn run(&self, script: &str, answer: Sender<String>) {
        self.0.run(script, answer);
    }
}

#[gpui::test]
fn a_picture_stands_in_while_something_covers_the_widget(cx: &mut TestAppContext) {
    let calls = Calls::default();
    let shared = calls.clone();
    let (_, cx) = cx.add_window_view(|_, cx| {
        let fake = Pictured(Fake(shared, Rc::default(), Rc::default()));
        let frame = cx
            .new(|_| WidgetFrame::with_build(Some(Box::new(move |_, _| Ok((Box::new(fake), Task::ready(()))))), None));
        Holder { frame, top: 10.0 }
    });
    let holder = cx.update(|window, _| window.root::<Holder>().flatten()).expect("the holder");
    let widget = widget(&holder, cx);
    let place = |cx: &mut VisualTestContext, placed, covered| {
        update(&widget, cx, |frame, cx| frame.set_placed(placed, covered, cx));
        frame(cx);
    };
    let pictured =
        |cx: &mut VisualTestContext| cx.update(|_, cx| widget.read(cx).host().expect("a host").borrow().has_picture());
    let visible =
        || calls.borrow().iter().rev().find_map(|call| if let Call::Visible(on) = call { Some(*on) } else { None });
    let host = |cx: &mut VisualTestContext| cx.update(|_, cx| Rc::downgrade(widget.read(cx).host().expect("a host")));

    place(cx, true, false);
    assert_eq!(visible(), Some(true));
    place(cx, true, true);
    assert!(pictured(cx));
    assert_eq!(visible(), Some(true), "the native view stays until the picture is on the screen");
    page::hide_unwanted(&host(cx));
    assert_eq!(visible(), Some(false));

    place(cx, true, false);
    assert_eq!(visible(), Some(true));
    assert!(!pictured(cx));
    page::hide_unwanted(&host(cx));
    assert_eq!(visible(), Some(true), "wanted again");

    // Another tab comes to the front while a menu is open.
    place(cx, true, true);
    place(cx, false, true);
    assert_eq!(visible(), Some(false));
    assert!(!pictured(cx));
}

#[gpui::test]
fn the_place_says_where_the_whole_widget_lies_while_it_is_clipped(cx: &mut TestAppContext) {
    let (holder, calls, _, cx) = holder(cx, -20.0);
    let widget = widget(&holder, cx);
    update(&widget, cx, |frame, cx| frame.set_shown(true, cx));
    frame(cx);
    // Clipped at the top: the whole begins 20 above the part that is seen.
    let seen = Bounds::new(point(px(30.0), px(20.0)), size(px(90.0), px(50.0)));
    assert_eq!(calls.borrow().first(), Some(&Call::Bounds(seen)));
    assert_eq!(places(&widget, cx), [Post::Place { x: 0.0, y: -20.0, width: 150.0, height: 70.0 }]);
    frame(cx);
    assert_eq!(places(&widget, cx).len(), 1, "no post when nothing changed");

    // Clipped at the bottom: the whole begins where the part that is seen begins.
    cx.update(|_, cx| {
        holder.update(cx, |holder, cx| {
            holder.top = 50.0;
            cx.notify();
        })
    });
    frame(cx);
    let seen = Bounds::new(point(px(30.0), px(70.0)), size(px(90.0), px(30.0)));
    assert!(calls.borrow().contains(&Call::Bounds(seen)));
    assert_eq!(places(&widget, cx).last(), Some(&Post::Place { x: 0.0, y: 0.0, width: 150.0, height: 70.0 }));

    // Before the shell listens nothing reaches it; at `Ready` the place goes with the rest.
    assert!(!calls.borrow().iter().any(|call| matches!(call, Call::Script(_))));
    update(&widget, cx, |frame, cx| frame.receive(Message::Ready, cx));
    let scripts: Vec<String> = calls
        .borrow()
        .iter()
        .filter_map(|call| if let Call::Script(script) = call { Some(script.clone()) } else { None })
        .collect();
    assert_eq!(scripts, [olivin_widgets::script(&Post::Place { x: 0.0, y: 0.0, width: 150.0, height: 70.0 })]);
}

#[gpui::test]
fn after_ready_the_look_comes_before_the_state_and_the_widget(cx: &mut TestAppContext) {
    let (frame, cx) = cx.add_window_view(WidgetFrame::new);
    let look = Look { dark: true, accent: "#0a0".into(), ..Look::default() };
    update(&frame, cx, |frame, cx| {
        frame.open("<p>one</p>", cx);
        frame.set_state(json!({"n": 1}), cx);
        frame.set_look(look.clone(), cx);
        frame.open("<p>one</p>", cx);
    });
    let before = vec![
        Post::Open { html: "<p>one</p>".into() },
        Post::State { value: json!({"n": 1}) },
        Post::Look { look: look.clone() },
    ];
    assert_eq!(posts(&frame, cx), before, "the same HTML again posts nothing");
    update(&frame, cx, |frame, cx| frame.receive(Message::Ready, cx));
    let after = [
        Post::Look { look: look.clone() },
        Post::State { value: json!({"n": 1}) },
        Post::Open { html: "<p>one</p>".into() },
    ];
    assert_eq!(posts(&frame, cx).get(3..), Some(&after[..]));
    update(&frame, cx, |frame, cx| frame.open("<p>two</p>", cx));
    assert_eq!(posts(&frame, cx).last(), Some(&Post::Open { html: "<p>two</p>".into() }));
    assert_eq!(
        cx.update(|_, cx| frame.read(cx).unavailable().map(str::to_owned)).as_deref(),
        Some("No native web view in a test window.")
    );
}

#[gpui::test]
fn messages_of_the_page_are_kept_or_emitted(cx: &mut TestAppContext) {
    let (frame, cx) = cx.add_window_view(WidgetFrame::new);
    let events = Rc::new(RefCell::new(Vec::new()));
    let _subscription = cx.update(|_, cx| {
        let events = events.clone();
        cx.subscribe(&frame, move |_, message: &Message, _| events.borrow_mut().push(message.clone()))
    });
    let change = Message::Change { id: 1, ops: vec![Op::Delete { delete: vec!["a".into()] }] };
    let send = Message::Send { id: 2, value: json!({"a": 1}) };
    let error = Message::Error { text: "boom".into() };
    let wheel = Message::Wheel { dx: 0.0, dy: 4.0 };
    for message in [Message::Ready, change.clone(), send.clone(), error.clone(), wheel.clone()] {
        update(&frame, cx, |frame, cx| frame.receive(message, cx));
    }
    assert_eq!(*events.borrow(), [change, send, error, wheel]);

    update(&frame, cx, |frame, cx| frame.receive(Message::Height { height: 120.0 }, cx));
    update(&frame, cx, |frame, cx| frame.receive(Message::Height { height: f32::NAN }, cx));
    assert_eq!(cx.update(|_, cx| frame.read(cx).height()), Some(120.0));

    let task = update(&frame, cx, |frame, cx| frame.run("return 1", cx));
    assert_eq!(posts(&frame, cx).last(), Some(&Post::Run { id: 1, code: "return 1".into() }));
    update(&frame, cx, |frame, cx| frame.receive(Message::Answer { id: 1, value: Some(json!(7)), error: None }, cx));
    assert_eq!(cx.executor().block_test(task), Ok(json!(7)));
    let task = update(&frame, cx, |frame, cx| frame.run("throw 1", cx));
    update(&frame, cx, |frame, cx| frame.receive(Message::Answer { id: 2, value: None, error: Some("1".into()) }, cx));
    assert_eq!(cx.executor().block_test(task), Err("1".to_owned()));
    let task = update(&frame, cx, |frame, cx| frame.run("return 1", cx));
    update(&frame, cx, |frame, cx| frame.open("<p>other</p>", cx));
    assert_eq!(cx.executor().block_test(task), Err("The widget ended before it answered.".to_owned()));
    assert_eq!(events.borrow().len(), 4, "Ready, Height and Answer stay in the frame");

    update(&frame, cx, |frame, cx| frame.settle(1, Err("No".into()), cx));
    assert_eq!(posts(&frame, cx).last(), Some(&Post::Settled { id: 1, error: Some("No".into()) }));
}

#[gpui::test]
fn a_fetched_answer_or_refusal_is_posted_as_given(cx: &mut TestAppContext) {
    let (frame, cx) = cx.add_window_view(WidgetFrame::new);
    let reply =
        Reply { url: "https://a.b/".into(), status: 404, headers: vec![("x".into(), "y".into())], body: "AQI=".into() };
    update(&frame, cx, |frame, cx| frame.fetched(1, Ok(reply.clone()), cx));
    assert_eq!(posts(&frame, cx).last(), Some(&Post::Fetched { id: 1, reply: Some(reply), error: None }));
    update(&frame, cx, |frame, cx| frame.fetched(2, Err("No".into()), cx));
    assert_eq!(posts(&frame, cx).last(), Some(&Post::Fetched { id: 2, reply: None, error: Some("No".into()) }));
}

#[test]
fn every_message_in_json() {
    let cases = [
        (r#"{"kind":"ready"}"#, Message::Ready),
        (
            r#"{"kind":"change","id":1,"ops":[{"set":["a","b"],"to":[1]},{"delete":["c"]}]}"#,
            Message::Change {
                id: 1,
                ops: vec![
                    Op::Set { set: vec!["a".into(), "b".into()], to: json!([1]) },
                    Op::Delete { delete: vec!["c".into()] },
                ],
            },
        ),
        (r#"{"kind":"send","id":2,"value":{"a":1}}"#, Message::Send { id: 2, value: json!({"a": 1}) }),
        (r#"{"kind":"error","text":"x"}"#, Message::Error { text: "x".into() }),
        (r#"{"kind":"height","height":12.5}"#, Message::Height { height: 12.5 }),
        (r#"{"kind":"wheel","dx":1,"dy":-2}"#, Message::Wheel { dx: 1.0, dy: -2.0 }),
        (r#"{"kind":"answer","id":3,"value":5}"#, Message::Answer { id: 3, value: Some(json!(5)), error: None }),
        (r#"{"kind":"answer","id":4,"error":"e"}"#, Message::Answer { id: 4, value: None, error: Some("e".into()) }),
    ];
    for (text, message) in cases {
        assert_eq!(olivin_widgets::message(text), Some(message), "{text}");
    }
}
