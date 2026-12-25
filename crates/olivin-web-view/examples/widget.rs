//! A widget in a real native web view, checked in a window that is never shown:
//! `cargo run -p olivin-web-view --example widget`. One line per check; exit code 1 when one failed. It ends by itself
//! within 30 seconds.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    App, Application, AsyncApp, Bounds, Context, Entity, IntoElement, Render, Window, WindowBounds, WindowHandle,
    WindowOptions, div, prelude::*, px, size,
};
use olivin_ui::{Assets, init};
use olivin_web_view::WidgetFrame;
use olivin_widgets::{Alert, DEFAULT_STATE, GUIDE, Look, Message, Op, Reply, States};
use serde_json::{Value, json};

const REFUSED: &str = "Refused by the proof";
const NO_INTERNET: &str = "The internet is not allowed for this widget";

/// A widget that probes its frame: what runs before it, what goes wrong in it.
const PROBE: &str = r#"<!doctype html>
<script>window.early = typeof olivine;</script>
<p>Probe</p>
<script>
  console.error("probe console error");
  new Image().src = "https://example.invalid/pic.png";
  try { const x = new XMLHttpRequest(); x.open("GET", "https://example.invalid/xhr"); x.send(); } catch (_) {}
  setTimeout(() => { throw new Error("probe uncaught error"); }, 0);
</script>
<script>let probeSyntax = ;</script>
"#;

/// A widget that counts with a timer: it must go on while nobody sees it.
const COUNTER: &str = r#"<!doctype html>
<p>Counter</p>
<script>window.ticks = 0; setInterval(() => { window.ticks += 1; }, 100);</script>
"#;

/// Scripts in front of the doctype, where a careless reader sees only a comment, and a frame in the frame.
const HOSTILE: &str = r#"<!--><script>window.first = typeof olivine;</script><!-- --><!doctype html>
<p>Hostile</p>
<script>
  window.nested = "nothing";
  addEventListener("message", (event) => { if (event.data === "nested") window.nested = "ran"; });
</script>
<iframe srcdoc="<script>parent.postMessage('nested', '*')</script>"></iframe>
"#;

/// The answers of the proof to `fetch`; no request leaves the computer. `None`: it is never answered.
fn answer(url: &str) -> Option<Result<Reply, String>> {
    let reply = |url: &str, status: u16, body: &str| {
        let headers = vec![("Content-Type".to_owned(), "application/json".to_owned())];
        Ok(Reply { url: url.to_owned(), status, headers, body: body.to_owned() })
    };
    match url {
        "https://proof.test/json" => Some(reply("https://proof.test/final", 200, "eyJhIjoxfQ==")),
        "https://proof.test/bytes" => Some(reply(url, 404, "AAEC//4=")),
        "https://proof.test/empty" => Some(reply(url, 204, "")),
        "https://proof.test/refused" => Some(Err(NO_INTERNET.to_owned())),
        "https://proof.test/slow" => None,
        _ => Some(Err(format!("The proof does not answer {url}"))),
    }
}

/// The app around the frame: it keeps the state, settles changes and sends, and refuses a change of `refuse`.
struct Proof {
    frame: Entity<WidgetFrame>,
    /// Never painted, only started.
    quiet: Entity<WidgetFrame>,
    states: States,
    messages: Rc<RefCell<Vec<Message>>>,
}

impl Proof {
    fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let frame = cx.new(|cx| {
            let mut frame = WidgetFrame::new(window, cx);
            frame.set_look(look("#3366cc"), cx);
            frame.set_state(json!({}), cx);
            frame.open(guide_example(), cx);
            frame.set_shown(true, cx);
            frame
        });
        let quiet = cx.new(|cx| {
            let mut frame = WidgetFrame::new(window, cx);
            frame.set_look(look("#3366cc"), cx);
            frame.set_state(json!({}), cx);
            frame.open(COUNTER, cx);
            frame.start(window, cx);
            frame
        });
        for frame in [&frame, &quiet] {
            cx.subscribe(frame, Self::hear).detach();
        }
        Self { frame, quiet, states: States::default(), messages: Rc::default() }
    }

    fn hear(&mut self, frame: Entity<WidgetFrame>, message: &Message, cx: &mut Context<Self>) {
        self.messages.borrow_mut().push(message.clone());
        match message {
            Message::Change { id, ops } => {
                let refused = ops.iter().any(|op| match op {
                    Op::Set { set: path, .. } | Op::Delete { delete: path } => path.iter().any(|key| key == "refuse"),
                });
                let result = if refused { Err(REFUSED.to_owned()) } else { self.states.change(DEFAULT_STATE, ops) };
                let state = self.states.get(DEFAULT_STATE);
                frame.update(cx, |frame, cx| {
                    if result.is_ok() {
                        frame.set_state(state, cx);
                    }
                    frame.settle(*id, result, cx);
                });
            }
            Message::Send { id, .. } => frame.update(cx, |frame, cx| frame.settle(*id, Ok(()), cx)),
            Message::Alert { id, alert } => {
                let result = if alert.key.as_deref() == Some("refuse") { Err(REFUSED.to_owned()) } else { Ok(()) };
                frame.update(cx, |frame, cx| frame.settle(*id, result, cx));
            }
            Message::Background { id, on } => {
                let result = if *on { Ok(()) } else { Err(REFUSED.to_owned()) };
                frame.update(cx, |frame, cx| frame.settle(*id, result, cx));
            }
            Message::Fetch { id, request } => {
                if let Some(result) = answer(&request.url) {
                    frame.update(cx, |frame, cx| frame.fetched(*id, result, cx));
                }
            }
            _ => {}
        }
    }
}

impl Render for Proof {
    fn render(&mut self, _window: &mut Window, _cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.frame.clone())
    }
}

fn look(accent: &str) -> Look {
    Look {
        dark: true,
        background: "#1e1e1e".into(),
        surface: "#252526".into(),
        control: "#333333".into(),
        border: "#3c3c3c".into(),
        text: "#dddddd".into(),
        text_muted: "#999999".into(),
        accent: accent.into(),
        error: "#f14c4c".into(),
        font: "Inter".into(),
    }
}

/// The example at the end of the guide for agents.
fn guide_example() -> &'static str {
    GUIDE.split_once("```html\n").and_then(|(_, rest)| rest.split_once("```")).map_or("", |(html, _)| html)
}

struct Checks {
    handle: WindowHandle<Proof>,
    failed: bool,
}

impl Checks {
    fn check(&mut self, name: &str, ok: bool, detail: impl std::fmt::Debug) {
        if ok {
            println!("ok    {name}");
        } else {
            self.failed = true;
            println!("FAIL  {name}: {detail:?}");
        }
    }

    fn frame(&self, cx: &mut AsyncApp) -> Option<Entity<WidgetFrame>> {
        self.handle.update(cx, |proof, _, _| proof.frame.clone()).ok()
    }

    fn update(&self, cx: &mut AsyncApp, f: impl FnOnce(&mut WidgetFrame, &mut Context<WidgetFrame>)) {
        if let Some(frame) = self.frame(cx) {
            let _ = frame.update(cx, f);
        }
    }

    fn height(&self, cx: &mut AsyncApp) -> Option<f32> {
        self.handle.update(cx, |proof, _, cx| proof.frame.read(cx).height()).ok().flatten()
    }

    fn messages(&self, cx: &mut AsyncApp) -> Vec<Message> {
        self.handle.update(cx, |proof, _, _| proof.messages.borrow().clone()).unwrap_or_default()
    }

    fn errors(&self, cx: &mut AsyncApp) -> Vec<String> {
        let errors = self.messages(cx).into_iter().filter_map(|message| match message {
            Message::Error { text } => Some(text),
            _ => None,
        });
        errors.collect()
    }

    /// Runs `code` in the widget; gives up after three seconds.
    async fn run(&self, code: &str, cx: &mut AsyncApp) -> Result<Value, String> {
        self.run_in(false, code, cx).await
    }

    /// As `run`, in the frame that was only started when `quiet`.
    async fn run_in(&self, quiet: bool, code: &str, cx: &mut AsyncApp) -> Result<Value, String> {
        let answer: Rc<RefCell<Option<Result<Value, String>>>> = Rc::default();
        let task = self.handle.update(cx, |proof, _, cx| {
            let frame = if quiet { &proof.quiet } else { &proof.frame };
            frame.update(cx, |frame, cx| frame.run(code, cx))
        });
        let Ok(task) = task else { return Err("The window is gone.".to_owned()) };
        let into = answer.clone();
        cx.spawn(async move |_| *into.borrow_mut() = Some(task.await)).detach();
        let deadline = Instant::now() + Duration::from_secs(3);
        while Instant::now() < deadline {
            if let Some(answer) = answer.borrow_mut().take() {
                return answer;
            }
            pause(cx, 20).await;
        }
        Err("No answer within three seconds.".to_owned())
    }

    /// Waits up to `seconds` for `done`.
    async fn until(&self, cx: &mut AsyncApp, seconds: u64, done: impl Fn(&Self, &mut AsyncApp) -> bool) -> bool {
        let deadline = Instant::now() + Duration::from_secs(seconds);
        while Instant::now() < deadline {
            if done(self, cx) {
                return true;
            }
            pause(cx, 50).await;
        }
        done(self, cx)
    }
}

async fn pause(cx: &mut AsyncApp, ms: u64) {
    cx.background_executor().timer(Duration::from_millis(ms)).await;
}

async fn prove(checks: &mut Checks, cx: &mut AsyncApp) {
    let running = checks.until(cx, 10, |checks, cx| checks.height(cx).is_some()).await;
    checks.check("the hidden web view runs the widget (it told its height)", running, "no message from the page");
    if !running {
        return;
    }

    let mode = checks.run("return document.compatMode", cx).await;
    checks.check("the widget runs in standards mode", mode == Ok(json!("CSS1Compat")), &mode);

    let drawn = checks
        .run("return [typeof olivine, Object.isFrozen(olivine), document.querySelectorAll('input').length]", cx)
        .await;
    let quiet = checks.errors(cx);
    checks.check(
        "the guide's example drew from olivine.state.watch at once, without an error",
        drawn == Ok(json!(["object", true, 2])) && quiet.is_empty(),
        (&drawn, &quiet),
    );

    let ticked = checks
        .run("document.querySelector('input').click(); await new Promise((r) => setTimeout(r, 300)); return olivine.state.value", cx)
        .await;
    let ops = checks.messages(cx).into_iter().find_map(|message| match message {
        Message::Change { ops, .. } => Some(ops),
        _ => None,
    });
    let saved = checks.handle.update(cx, |proof, _, _| proof.states.get(DEFAULT_STATE)).ok();
    checks.check(
        "a change comes out as ops and is saved",
        ticked == Ok(json!({"done:passport": true}))
            && ops == Some(vec![Op::Set { set: vec!["done:passport".into()], to: json!(true) }])
            && saved == Some(json!({"done:passport": true})),
        (&ticked, &ops, &saved),
    );
    let settled = checks.run("await olivine.state.change((draft) => { draft.count = 1; }); return 'settled'", cx).await;
    checks.check("the promise of a change is fulfilled when it is settled", settled == Ok(json!("settled")), &settled);

    let refused = checks
        .run(
            "try { await olivine.state.change((draft) => { draft.refuse = true; }); return 'kept'; } \
             catch (error) { return [error.message, 'refuse' in olivine.state.value]; }",
            cx,
        )
        .await;
    checks.check("a refused change is rejected and taken back", refused == Ok(json!([REFUSED, false])), &refused);

    let watching =
        checks.run("window.seen = []; olivine.state.watch((state) => seen.push(state.outside)); return 1", cx).await;
    checks.update(cx, |frame, cx| frame.set_state(json!({"outside": 42}), cx));
    pause(cx, 300).await;
    let seen = checks.run("return seen", cx).await;
    checks.check(
        "a state from outside reaches watch",
        watching.is_ok()
            && seen.as_ref().is_ok_and(|seen| seen.as_array().is_some_and(|seen| seen.contains(&json!(42)))),
        &seen,
    );

    let marked = checks.run("window.marker = 'kept'; return 1", cx).await;
    checks.update(cx, |frame, cx| frame.set_look(look("#123456"), cx));
    pause(cx, 300).await;
    let looked = checks
        .run(
            "return [window.marker, getComputedStyle(document.documentElement).getPropertyValue('--accent').trim()]",
            cx,
        )
        .await;
    checks.check(
        "a look changes a CSS variable without a reload",
        marked.is_ok() && looked == Ok(json!(["kept", "#123456"])),
        &looked,
    );

    checks.update(cx, |frame, cx| frame.open(PROBE, cx));
    let early = checks.run("await new Promise((r) => setTimeout(r, 200)); return window.early", cx).await;
    checks.check("olivine is there before the widget's first script", early == Ok(json!("object")), &early);

    let wanted = [
        "probe console error",
        "probe uncaught error",
        "example.invalid/pic.png",
        "example.invalid/xhr",
        "SyntaxError",
    ];
    let all = checks
        .until(cx, 3, |checks, cx| {
            let errors = checks.errors(cx);
            wanted.iter().all(|want| errors.iter().any(|error| error.contains(want)))
        })
        .await;
    checks.check(
        "an uncaught error, console.error, a blocked picture, a blocked XMLHttpRequest and a syntax error come out as errors",
        all,
        checks.errors(cx),
    );

    let moved = checks
        .run(
            "window.marker = 'kept'; setTimeout(() => { location.href = 'https://example.invalid/'; }, 0); return 1",
            cx,
        )
        .await;
    pause(cx, 800).await;
    let stayed = checks.run("return [window.marker, location.href]", cx).await;
    checks.check(
        "location = \"https://example.invalid/\" loads nothing",
        moved.is_ok() && stayed == Ok(json!(["kept", "about:srcdoc"])),
        &stayed,
    );

    let opened = checks.run("return window.open('https://example.invalid/') === null", cx).await;
    checks.check("window.open loads nothing", opened == Ok(json!(true)), &opened);

    let parent =
        checks.run("try { return parent.document.title + ' was read'; } catch (error) { return 'blocked'; }", cx).await;
    checks.check("the parent document cannot be read", parent == Ok(json!("blocked")), &parent);

    let storage = checks.run("try { return localStorage.length; } catch (error) { return 'throws'; }", cx).await;
    checks.check(
        "localStorage throws or is empty",
        storage == Ok(json!("throws")) || storage == Ok(json!(0)),
        &storage,
    );

    checks.update(cx, |frame, cx| frame.open(HOSTILE, cx));
    let hostile = checks
        .run(
            "await new Promise((r) => setTimeout(r, 600)); return [window.first, typeof RTCPeerConnection, window.nested]",
            cx,
        )
        .await;
    checks.check(
        "nothing runs before the bridge, no WebRTC, no frame in the frame",
        hostile == Ok(json!(["object", "undefined", "nothing"])),
        &hostile,
    );

    prove_fetch(checks, cx).await;
    prove_alerts(checks, cx).await;
    prove_background(checks, cx).await;

    let value = checks.run("return 6 * 7", cx).await;
    let error = checks.run("throw new Error('boom')", cx).await;
    checks.check(
        "run returns a value and an error",
        value == Ok(json!(42)) && error.as_ref().is_err_and(|error| error.contains("boom")),
        (&value, &error),
    );

    let grown = checks
        .run("const tall = document.createElement('div'); tall.id = 'tall'; tall.style.height = '900px'; document.body.append(tall); return 1", cx)
        .await;
    let grew =
        grown.is_ok() && checks.until(cx, 3, |checks, cx| checks.height(cx).is_some_and(|height| height > 900.0)).await;
    let taller = checks.height(cx);
    let shrunk = checks.run("document.getElementById('tall').remove(); return 1", cx).await;
    let shrank = shrunk.is_ok()
        && checks.until(cx, 3, |checks, cx| checks.height(cx).is_some_and(|height| height < 300.0)).await;
    checks.check("the height grows and shrinks", grew && shrank, (taller, checks.height(cx)));
}

/// `fetch` of the page: the request comes out as a message, the answer of the app becomes a `Response`.
async fn prove_fetch(checks: &mut Checks, cx: &mut AsyncApp) {
    checks.update(cx, |frame, cx| frame.open("<!doctype html><p>Fetch</p>", cx));
    let url = "https://proof.test";

    let json = checks
        .run(
            "const r = await fetch('https://proof.test/json', { method: 'POST', headers: { 'x-test': '1' }, body: 'hello' }); \
             return [r.ok, r.status, r.headers.get('content-type'), await r.json(), r.url];",
            cx,
        )
        .await;
    let request = checks.messages(cx).into_iter().find_map(|message| match message {
        Message::Fetch { request, .. } if request.url == format!("{url}/json") => Some(request),
        _ => None,
    });
    checks.check(
        "fetch comes out as a message with method, headers and body, and its answer as a Response",
        json == Ok(json!([true, 200, "application/json", {"a": 1}, "https://proof.test/final"]))
            && request.as_ref().is_some_and(|request| {
                request.method == "POST"
                    && request.headers.iter().any(|(name, value)| name == "x-test" && value == "1")
                    && request.body.as_deref() == Some("aGVsbG8=")
            }),
        (&json, &request),
    );

    let bytes = checks
        .run(
            "const r = await fetch(new URL('https://proof.test/bytes')); const blob = await r.blob(); \
             return [r.ok, r.status, [...new Uint8Array(await blob.arrayBuffer())]];",
            cx,
        )
        .await;
    checks.check(
        "a status of 404 is an answer, and blob() has the right bytes",
        bytes == Ok(json!([false, 404, [0, 1, 2, 255, 254]])),
        &bytes,
    );

    let bodiless = checks
        .run(
            "const a = await fetch(new Request('https://proof.test/empty')); \
             const b = await fetch('https://proof.test/json', { method: 'HEAD' }); \
             return [a.status, await a.text(), b.status, await b.text()];",
            cx,
        )
        .await;
    checks.check(
        "a 204 and a HEAD make a Response without a body",
        bodiless == Ok(json!([204, "", 200, ""])),
        &bodiless,
    );

    let refused = checks
        .run(
            "try { await fetch('https://proof.test/refused'); return 'answered'; } \
             catch (error) { return [error instanceof TypeError, error.message]; }",
            cx,
        )
        .await;
    checks.check(
        "a refusal rejects with a TypeError and the sentence",
        refused == Ok(json!([true, NO_INTERNET])),
        &refused,
    );

    let aborted = checks
        .run(
            "const c = new AbortController(); const p = fetch('https://proof.test/slow', { signal: c.signal }); \
             c.abort(new Error('stop')); \
             const late = await p.then(() => 'answered', (error) => error.message); \
             const early = await fetch('https://proof.test/json', { signal: AbortSignal.abort(new Error('early')) }) \
               .then(() => 'answered', (error) => error.message); \
             return [late, early];",
            cx,
        )
        .await;
    checks.check("signal rejects with its reason", aborted == Ok(json!(["stop", "early"])), &aborted);

    let large = checks
        .run(
            "return await fetch('https://proof.test/json', { method: 'POST', body: 'x'.repeat(600 * 1024) }) \
               .then(() => 'answered', (error) => error.message);",
            cx,
        )
        .await;
    checks.check(
        "a body over 512 KB is refused before it is posted",
        large.as_ref().is_ok_and(|text| text.as_str().is_some_and(|text| text.contains("512 KB"))),
        &large,
    );

    let data = checks.run("return await (await fetch('data:text/plain,hi')).text();", cx).await;
    checks.check("a data: address goes to the browser's own fetch", data == Ok(json!("hi")), &data);

    let _ = checks
        .run("fetch('https://proof.test/refused'); await new Promise((r) => setTimeout(r, 300)); return 1", cx)
        .await;
    let told = checks.errors(cx).iter().filter(|error| error.contains(NO_INTERNET)).count();
    let fetches = checks.messages(cx).iter().filter(|message| matches!(message, Message::Fetch { .. })).count();
    checks.check("a refusal the widget does not catch is told once, with the sentence", told == 1, checks.errors(cx));
    checks.check("no data: or blocked request was handed to the app", fetches == 7, fetches);
}

/// `olivine.alert` and `olivine.background`: each comes out as a message, its promise follows `settle`.
async fn prove_alerts(checks: &mut Checks, cx: &mut AsyncApp) {
    checks.update(cx, |frame, cx| frame.open("<!doctype html><p>Alerts</p>", cx));
    let seen = checks.messages(cx).len();
    let calls = checks
        .run(
            "const settle = (promise) => promise.then(() => 'fulfilled', (error) => [error.constructor.name, error.message]); \
             return [Object.isFrozen(olivine), typeof olivine.alert, typeof olivine.background, \
               await settle(olivine.alert('Plain')), \
               await settle(olivine.alert({ title: 'T', text: 'Above', key: 'k' })), \
               await settle(olivine.alert({ text: 'No', key: 'refuse' })), \
               await settle(olivine.alert({ title: 'Only a title' })), \
               await settle(olivine.alert('')), \
               await settle(olivine.alert(42)), \
               await settle(olivine.background()), \
               await settle(olivine.background(true)), \
               await settle(olivine.background(false))];",
            cx,
        )
        .await;
    let expected = json!([
        true,
        "function",
        "function",
        "fulfilled",
        "fulfilled",
        ["Error", REFUSED],
        ["TypeError", "olivine.alert needs a text or {title, text, key} with a text"],
        ["TypeError", "olivine.alert needs a text or {title, text, key} with a text"],
        ["TypeError", "olivine.alert needs a text or {title, text, key} with a text"],
        "fulfilled",
        "fulfilled",
        ["Error", REFUSED]
    ]);
    checks.check(
        "both calls settle with their answers; a call without a text is a TypeError",
        calls == Ok(expected),
        &calls,
    );
    let later: Vec<Message> = checks.messages(cx).into_iter().skip(seen).collect();
    let alert = |title: Option<&str>, text: &str, key: Option<&str>| Alert {
        title: title.map(str::to_owned),
        text: text.to_owned(),
        key: key.map(str::to_owned),
    };
    let sent: Vec<(bool, Option<Alert>)> = later
        .iter()
        .filter_map(|message| match message {
            Message::Alert { alert, .. } => Some((false, Some(alert.clone()))),
            Message::Background { on, .. } => Some((*on, None)),
            _ => None,
        })
        .collect();
    checks.check(
        "an alert and a background request come out as messages, a call without a text does not",
        sent == [
            (false, Some(alert(None, "Plain", None))),
            (false, Some(alert(Some("T"), "Above", Some("k")))),
            (false, Some(alert(None, "No", Some("refuse")))),
            (true, None),
            (true, None),
            (false, None),
        ],
        &sent,
    );
}

/// A widget runs without being painted, and goes on with its timers when it is not shown.
async fn prove_background(checks: &mut Checks, cx: &mut AsyncApp) {
    let started = checks.run_in(true, "return window.ticks > 0 ? 'counting' : 'no tick yet'", cx).await;
    let painted = checks.handle.update(cx, |proof, _, cx| proof.quiet.read(cx).shown()).ok();
    checks.check(
        "a frame that was only started, never painted, runs its widget",
        started.is_ok() && painted == Some(false),
        (&started, &painted),
    );

    checks.update(cx, |frame, cx| frame.open(COUNTER, cx));
    let shown = checks.until(cx, 3, |checks, cx| checks.height(cx).is_some()).await;
    let before = (checks.run("return window.ticks", cx).await, checks.run_in(true, "return window.ticks", cx).await);
    checks.update(cx, |frame, cx| frame.set_shown(false, cx));
    pause(cx, 5000).await;
    let after = (checks.run("return window.ticks", cx).await, checks.run_in(true, "return window.ticks", cx).await);
    let gained = |before: &Result<Value, String>, after: &Result<Value, String>| match (before, after) {
        (Ok(before), Ok(after)) => after.as_i64().unwrap_or(0) - before.as_i64().unwrap_or(0),
        _ => -1,
    };
    let (hidden, quiet) = (gained(&before.0, &after.0), gained(&before.1, &after.1));
    checks.check(
        "a widget goes on with its timers for 5 seconds after set_shown(false), painted or not",
        shown && hidden >= 2 && quiet >= 2,
        (hidden, quiet, &before, &after),
    );
}

fn main() {
    std::thread::spawn(|| {
        std::thread::sleep(Duration::from_secs(30));
        println!("FAIL  the proof did not end within 30 seconds");
        std::process::exit(1);
    });
    Application::new().with_assets(Assets).run(|cx: &mut App| {
        init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(480.0), px(640.0)), cx))),
            show: false,
            focus: false,
            ..Default::default()
        };
        match cx.open_window(options, |window, cx| cx.new(|cx| Proof::new(window, cx))) {
            Ok(handle) => cx
                .spawn(async move |cx| {
                    let mut checks = Checks { handle, failed: false };
                    prove(&mut checks, cx).await;
                    std::process::exit(i32::from(checks.failed));
                })
                .detach(),
            Err(error) => {
                println!("FAIL  cannot open the window: {error}");
                std::process::exit(1);
            }
        }
    });
}
