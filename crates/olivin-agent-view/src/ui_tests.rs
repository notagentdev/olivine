use std::cell::{Cell, RefCell};
use std::rc::Rc;

use async_channel::{Receiver, Sender};
use gpui::{AnyView, Entity, Focusable, Modifiers, TestAppContext, VisualTestContext, point, px, size};
use olivin_agents::{AgentKind, Attached, Change, Conversation, Event, Request, Session, TurnEnd};
use olivin_core::VaultPath;
use serde_json::Value;

use super::{AgentView, AgentViewEvent, Host};

#[derive(Default)]
struct Script {
    lines: RefCell<Option<Receiver<String>>>,
    events: RefCell<Option<Sender<Event>>>,
    starts: Cell<usize>,
    resume: RefCell<Option<String>>,
    written: RefCell<Vec<String>>,
}

struct Ui<'a> {
    view: Entity<AgentView>,
    cx: &'a mut VisualTestContext,
    script: Rc<Script>,
    emitted: Rc<RefCell<Vec<(AgentViewEvent, usize)>>>,
}

fn open(cx: &mut TestAppContext) -> Ui<'_> {
    cx.update(|app| {
        olivin_ui::init(app);
        olivin_editor::init(app);
    });
    let script = Rc::new(Script::default());
    let shared = script.clone();
    let host = Host {
        folder: "/vault".into(),
        agents: vec![(AgentKind::ClaudeCode, "/bin/claude".into())],
        start: Rc::new(move |kind, options| {
            assert!(options.folder.ends_with("vault"));
            let (session, lines) = Session::script(kind);
            let (sender, events) = async_channel::unbounded();
            *shared.lines.borrow_mut() = Some(lines);
            *shared.events.borrow_mut() = Some(sender);
            shared.starts.set(shared.starts.get() + 1);
            *shared.resume.borrow_mut() = options.resume;
            Ok((session, events))
        }),
    };
    let (view, cx) =
        cx.add_window_view(|window, cx| AgentView::new(Conversation::new(AgentKind::ClaudeCode), host, window, cx));
    cx.simulate_resize(size(px(440.), px(800.)));
    let emitted = Rc::new(RefCell::new(Vec::new()));
    let sink = emitted.clone();
    let seen = script.clone();
    cx.update(|_, app| {
        app.subscribe(&view, move |_, event: &AgentViewEvent, _| {
            // How many lines had gone out when the event came: `BeforeSend` must come first.
            let count = seen.written.borrow().len() + seen.lines.borrow().as_ref().map_or(0, |lines| lines.len());
            sink.borrow_mut().push((event.clone(), count));
        })
        .detach()
    });
    let mut ui = Ui { view, cx, script, emitted };
    ui.paint();
    ui
}

impl Ui<'_> {
    fn paint(&mut self) {
        self.cx.run_until_parked();
        self.cx.draw(point(px(0.), px(0.)), size(px(440.), px(800.)), |_, _| AnyView::from(self.view.clone()));
        self.cx.update(|window, _| window.refresh());
    }

    fn click(&mut self, key: &'static str) {
        let at = self.cx.debug_bounds(key).unwrap_or_else(|| panic!("missing {key}")).center();
        self.cx.simulate_mouse_move(at, None, Modifiers::none());
        self.cx.simulate_click(at, Modifiers::none());
        self.paint();
    }

    fn focus_input(&mut self) {
        let view = self.view.clone();
        self.cx.update(|window, app| {
            let handle = view.read(app).input.focus_handle(app);
            window.focus(&handle);
        });
        self.paint();
    }

    fn type_text(&mut self, text: &str) {
        self.cx.simulate_input(text);
        self.paint();
    }

    fn keys(&mut self, keys: &str) {
        self.cx.simulate_keystrokes(keys);
        self.paint();
    }

    fn send(&mut self, text: &str) {
        self.focus_input();
        self.type_text(text);
        self.keys("enter");
    }

    /// Every line written to the program so far, parsed.
    fn lines(&mut self) -> Vec<Value> {
        if let Some(lines) = self.script.lines.borrow().as_ref() {
            while let Ok(line) = lines.try_recv() {
                self.script.written.borrow_mut().push(line);
            }
        }
        self.script.written.borrow().iter().map(|line| serde_json::from_str(line).expect("json")).collect()
    }

    fn user_texts(&mut self) -> Vec<String> {
        self.lines()
            .into_iter()
            .filter(|line| line["type"] == "user")
            .map(|line| line["message"]["content"][0]["text"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    fn responses(&mut self) -> Vec<Value> {
        self.lines()
            .into_iter()
            .filter(|line| line["type"] == "control_response")
            .map(|line| line["response"].clone())
            .collect()
    }

    fn push(&mut self, event: Event) {
        self.script.events.borrow().as_ref().expect("a session").try_send(event).expect("send");
        self.paint();
    }

    /// A line as the program writes it, through the session's translation.
    fn program(&mut self, line: &str) {
        let events = self.cx.update(|_, app| self.view.read(app).session.as_ref().expect("session").read_line(line));
        for event in events {
            self.push(event);
        }
    }

    fn input_text(&mut self) -> String {
        self.cx.update(|_, app| self.view.read(app).input.read(app).text().to_owned())
    }

    fn read<R>(&mut self, read: impl FnOnce(&AgentView) -> R) -> R {
        self.cx.update(|_, app| read(self.view.read(app)))
    }
}

fn change_request(id: &str) -> Event {
    Event::Asks(Request {
        id: id.into(),
        step: Some("toolu_1".into()),
        ask: olivin_agents::Ask::Change(Change {
            path: "/vault/Soundings.md".into(),
            before: Some("# Soundings\n\nOne line.\n".into()),
            after: "# Soundings\n\nOne line.\nTwo lines.\n".into(),
        }),
    })
}

#[gpui::test]
fn enter_sends_and_shift_enter_does_not(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.focus_input();
    ui.type_text("hello");
    ui.keys("shift-enter");
    assert!(ui.user_texts().is_empty(), "shift-enter sends nothing");
    assert_eq!(ui.input_text(), "hello\n");
    ui.type_text("there");
    ui.keys("enter");
    assert_eq!(ui.user_texts(), ["hello\nthere"]);
    assert_eq!(ui.input_text(), "");
    assert_eq!(ui.script.starts.get(), 1);
    let first =
        ui.emitted.borrow().iter().find(|(event, _)| *event == AgentViewEvent::BeforeSend).map(|(_, count)| *count);
    assert_eq!(first, Some(0), "BeforeSend comes before the message goes out");
}

#[gpui::test]
fn text_streams_into_the_card(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Which notes?");
    ui.push(Event::Text("Two notes ".into()));
    ui.push(Event::Text("carry it.".into()));
    assert_eq!(ui.read(|view| view.conversation.turns[0].text.clone()), "Two notes carry it.");
    let reader = ui.read(|view| view.readers.first().cloned().flatten()).expect("a reader");
    assert_eq!(ui.cx.update(|_, app| reader.read(app).text().to_owned()), "Two notes carry it.");
    ui.push(Event::TurnEnded(TurnEnd::Done));
    assert!(!ui.read(|view| view.conversation.running()));
    assert_eq!(ui.script.starts.get(), 1);
}

#[gpui::test]
fn allow_and_deny_answer_once(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Edit it");
    ui.push(change_request("r1"));
    ui.click("agent-allow");
    let responses = ui.responses();
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0]["request_id"], "r1");
    assert_eq!(responses[0]["response"]["behavior"], "allow");
    assert!(ui.read(|view| view.conversation.turns[0].requests.is_empty()));
    ui.push(change_request("r2"));
    ui.click("agent-deny");
    let responses = ui.responses();
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[1]["request_id"], "r2");
    assert_eq!(responses[1]["response"]["behavior"], "deny");
    assert!(ui.read(|view| view.conversation.turns[0].requests.is_empty()));
}

#[gpui::test]
fn no_key_allows(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Edit it");
    ui.push(change_request("r1"));
    ui.focus_input();
    for keys in ["enter", "space", "y", "secondary-enter", "tab", "shift-enter"] {
        ui.keys(keys);
    }
    assert!(ui.responses().is_empty(), "no key answers a request");
    assert_eq!(ui.read(|view| view.conversation.turns[0].requests.len()), 1);
}

#[gpui::test]
fn view_shows_the_diff(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Edit it");
    ui.push(change_request("r1"));
    assert!(ui.cx.debug_bounds("agent-request-detail").is_none());
    ui.click("agent-view-request");
    assert_eq!(ui.read(|view| view.viewing.clone()), Some("r1".to_owned()));
    assert!(ui.cx.debug_bounds("agent-request-detail").is_some(), "the diff is drawn in the bar");
    assert!(ui.responses().is_empty(), "View answers nothing");
}

#[gpui::test]
fn a_finished_turn_shows_its_diff_and_undo(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Edit it");
    ui.push(Event::StepDone {
        id: "toolu_1".into(),
        ok: true,
        change: Some(Change { path: "/vault/Soundings.md".into(), before: Some("a\n".into()), after: "a\nb\n".into() }),
    });
    ui.push(Event::TurnEnded(TurnEnd::Done));
    ui.click("agent-diff-0");
    assert!(ui.read(|view| view.open_diff.contains(&0)));
    ui.click("agent-undo-0");
    assert!(ui.emitted.borrow().iter().any(|(event, _)| *event == AgentViewEvent::Undo { turn: 0 }));
    assert!(ui.read(|view| view.conversation.turns[0].undone));
}

#[gpui::test]
fn a_question_is_answered(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Ask me");
    ui.program(
        r#"{"type":"control_request","request_id":"q1","request":{"subtype":"can_use_tool","tool_name":"AskUserQuestion","input":{"questions":[{"question":"Do you want tea or coffee?","header":"Drink","options":[{"label":"Tea","description":"Tea"},{"label":"Coffee","description":"Coffee"}],"multiSelect":false}]},"tool_use_id":"toolu_9"}}"#,
    );
    ui.click("agent-option-0-0");
    ui.click("agent-option-0-1");
    ui.click("agent-answer-send");
    let responses = ui.responses();
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0]["request_id"], "q1");
    assert_eq!(responses[0]["response"]["updatedInput"]["answers"]["Do you want tea or coffee?"], "Coffee");
    assert!(ui.read(|view| view.conversation.turns[0].requests.is_empty()));
}

#[gpui::test]
fn escape_stops_a_running_turn(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Count to 400");
    ui.focus_input();
    ui.keys("escape");
    assert!(ui.lines().iter().any(|line| line["request"]["subtype"] == "interrupt"));
    ui.push(Event::TurnEnded(TurnEnd::Stopped));
    assert_eq!(ui.script.starts.get(), 1, "the process stays");
    ui.send("Next");
    assert_eq!(ui.user_texts(), ["Count to 400", "Next"]);
    assert_eq!(ui.script.starts.get(), 1);
}

#[gpui::test]
fn a_second_message_waits_and_goes_out(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("one");
    ui.send("two");
    assert_eq!(ui.user_texts(), ["one"]);
    assert_eq!(ui.read(|view| view.conversation.queue.len()), 1);
    ui.push(Event::TurnEnded(TurnEnd::Done));
    assert_eq!(ui.user_texts(), ["one", "two"]);
    assert!(ui.read(|view| view.conversation.queue.is_empty()));
}

#[gpui::test]
fn a_chip_is_taken_away(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    let view = ui.view.clone();
    let note = Attached::Note(VaultPath::new("Manuscript/Soundings.md").expect("path"));
    ui.cx.update(|_, app| view.update(app, |view, cx| view.attach(vec![note], cx)));
    ui.paint();
    ui.click("agent-chip-remove-0");
    assert!(ui.read(|view| view.attached.is_empty()));
    ui.send("hi");
    assert_eq!(ui.user_texts(), ["hi"]);
}

#[gpui::test]
fn a_chip_goes_along(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    let view = ui.view.clone();
    let note = Attached::Note(VaultPath::new("Manuscript/Soundings.md").expect("path"));
    ui.cx.update(|_, app| view.update(app, |view, cx| view.attach(vec![note], cx)));
    ui.send("hi");
    let texts = ui.user_texts();
    assert!(texts[0].starts_with("<olivine-context>\nOpen note: Manuscript/Soundings.md"), "{texts:?}");
    assert_eq!(ui.read(|view| view.conversation.turns[0].attached.clone()), ["Soundings"]);
}

#[gpui::test]
fn closing_denies_open_requests_and_ends_the_session(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Edit it");
    ui.push(change_request("r1"));
    let view = ui.view.clone();
    ui.cx.update(|_, app| view.update(app, |view, cx| view.close(cx)));
    ui.paint();
    let responses = ui.responses();
    assert_eq!(responses.len(), 1);
    assert_eq!(responses[0]["response"]["behavior"], "deny");
    assert!(ui.read(|view| view.session.is_none()));
    assert!(!ui.read(|view| view.conversation.running()));
}

#[gpui::test]
fn the_rights_menu_changes_the_rights_without_a_restart(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("one");
    ui.click("agent-rights");
    ui.click("agent-rights-1");
    assert_eq!(ui.read(|view| view.conversation.rights), olivin_agents::Rights::EditFreely);
    assert!(ui.lines().iter().any(|line| line["request"]["mode"] == "acceptEdits"));
    assert_eq!(ui.script.starts.get(), 1);
}

#[gpui::test]
fn a_process_that_ended_is_started_again_with_resume(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("one");
    ui.push(Event::Started { session: "s1".into() });
    ui.push(Event::TurnEnded(TurnEnd::Done));
    ui.push(Event::Exited { message: Some("gone".into()) });
    assert!(ui.read(|view| view.session.is_none()));
    ui.send("two");
    assert_eq!(ui.script.starts.get(), 2);
    assert_eq!(ui.script.resume.borrow().as_deref(), Some("s1"));
    assert_eq!(ui.user_texts(), ["two"], "the new process got the message");
}
