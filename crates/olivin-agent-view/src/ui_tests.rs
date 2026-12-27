use std::cell::{Cell, RefCell};
use std::rc::Rc;

use async_channel::{Receiver, Sender};
use std::time::Duration;

use gpui::{
    AnyView, Bounds, Entity, EntityInputHandler, Focusable, Modifiers, Pixels, ScrollDelta, ScrollWheelEvent,
    TestAppContext, TouchPhase, VisualTestContext, point, px, size,
};
use olivin_agents::{AgentKind, Ask, Attached, Change, Conversation, Event, Model, Request, Session, TurnEnd};
use olivin_core::VaultPath;
use serde_json::{Value, json};

use super::{AgentView, AgentViewEvent, Host};

#[derive(Default)]
struct Script {
    lines: RefCell<Option<Receiver<String>>>,
    events: RefCell<Option<Sender<Event>>>,
    starts: Cell<usize>,
    resume: RefCell<Option<String>>,
    model: RefCell<Option<String>>,
    written: RefCell<Vec<String>>,
}

struct Ui<'a> {
    view: Entity<AgentView>,
    cx: &'a mut VisualTestContext,
    script: Rc<Script>,
    emitted: Rc<RefCell<Vec<(AgentViewEvent, usize)>>>,
    width: f32,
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
        data: std::env::temp_dir(),
        agents: vec![(AgentKind::ClaudeCode, "/bin/claude".into())],
        rights: None,
        models: Vec::new(),
        start: Rc::new(move |kind, options| {
            assert!(options.folder.ends_with("vault"));
            let (session, lines) = Session::script(kind);
            let (sender, events) = async_channel::unbounded();
            *shared.lines.borrow_mut() = Some(lines);
            *shared.events.borrow_mut() = Some(sender);
            shared.starts.set(shared.starts.get() + 1);
            *shared.resume.borrow_mut() = options.resume;
            *shared.model.borrow_mut() = options.model;
            Ok((session, events))
        }),
        find: Rc::new(|_, _| None),
        chosen: Vec::new(),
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
    let mut ui = Ui { view, cx, script, emitted, width: 440. };
    ui.paint();
    ui
}

impl Ui<'_> {
    fn paint(&mut self) {
        self.cx.run_until_parked();
        self.cx.draw(point(px(0.), px(0.)), size(px(self.width), px(800.)), |_, _| AnyView::from(self.view.clone()));
        self.cx.update(|window, _| window.refresh());
    }

    fn resize(&mut self, width: f32) {
        self.width = width;
        self.cx.simulate_resize(size(px(width), px(800.)));
        self.paint();
        // The first frame measures the width, the second lays the row out for it.
        self.paint();
    }

    fn click(&mut self, key: &str) {
        let at = self.cx.debug_bounds(key.to_owned().leak()).unwrap_or_else(|| panic!("missing {key}")).center();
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
            .filter_map(|line| line["message"]["content"].as_array()?.last()?["text"].as_str().map(str::to_owned))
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
            after: Some("# Soundings\n\nOne line.\nTwo lines.\n".into()),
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
fn a_step_that_changed_a_file_says_so_while_the_turn_runs(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Edit it");
    ui.push(Event::StepDone { id: "toolu_1".into(), ok: true, change: None });
    assert!(!ui.emitted.borrow().iter().any(|(event, _)| *event == AgentViewEvent::Edited));
    ui.push(Event::StepDone {
        id: "toolu_2".into(),
        ok: true,
        change: Some(Change { path: "/vault/New.md".into(), before: None, after: Some("x".into()) }),
    });
    assert!(ui.emitted.borrow().iter().any(|(event, _)| *event == AgentViewEvent::Edited));
    assert!(ui.read(|view| view.conversation.turns[0].end.is_none()), "the turn still runs");
}

#[gpui::test]
fn a_finished_turn_shows_its_diff_and_undo(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Edit it");
    ui.push(Event::StepDone {
        id: "toolu_1".into(),
        ok: true,
        change: Some(Change {
            path: "/vault/Soundings.md".into(),
            before: Some("a\n".into()),
            after: Some("a\nb\n".into()),
        }),
    });
    ui.push(Event::TurnEnded(TurnEnd::Done));
    ui.click("agent-diff-0");
    assert!(ui.read(|view| view.open_diff.contains(&0)));
    ui.click("agent-undo-0");
    assert!(ui.emitted.borrow().iter().any(|(event, _)| *event == AgentViewEvent::Undo { turn: 0 }));
    assert!(!ui.read(|view| view.conversation.turns[0].undone), "the app says whether it could undo");
    assert!(ui.cx.debug_bounds("agent-undo-0").is_some(), "the button stays until then");
    let view = ui.view.clone();
    ui.cx.update(|_, app| view.update(app, |view, cx| view.undone(0, cx)));
    ui.paint();
    assert!(ui.read(|view| view.conversation.turns[0].undone), "the row says Undone");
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
    assert!(ui.read(|view| view.chips().is_empty()));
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

fn height(ui: &mut Ui<'_>, key: &str) -> f32 {
    f32::from(ui.cx.debug_bounds(key.to_owned().leak()).unwrap_or_else(|| panic!("missing {key}")).size.height)
}

#[gpui::test]
fn the_answer_and_the_input_are_as_high_as_their_text(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Write");
    ui.push(Event::Text("# A heading\n\n| a | b |\n|---|---|\n| 1 | 2 |\n\n```\ncode\n```\n\nThe end.".into()));
    // The first frame lays the answer out; the second draws the box at that height.
    ui.paint();
    let reader = ui.read(|view| view.readers.first().cloned().flatten()).expect("a reader");
    let content = ui.cx.update(|_, app| reader.read(app).content_height().map(f32::from)).expect("laid out");
    assert!((height(&mut ui, "agent-reader-0") - content).abs() < 1., "the box is as high as the laid out text");

    ui.focus_input();
    ui.type_text("one");
    ui.keys("shift-enter");
    ui.type_text("two");
    ui.paint();
    let input = ui.read(|view| view.input.clone());
    let two = ui.cx.update(|_, app| input.read(app).content_height().map(f32::from)).expect("laid out");
    assert!((height(&mut ui, "agent-input-box") - two).abs() < 1.);
    for _ in 0..12 {
        ui.keys("shift-enter");
        ui.type_text("more");
    }
    ui.paint();
    let most = super::INPUT_LINES as f32 * super::ANSWER_LINE;
    assert!((height(&mut ui, "agent-input-box") - most).abs() < 1., "8 lines at most, then it scrolls");
}

fn ended_with_a_change(ui: &mut Ui<'_>) {
    ui.send("Edit it");
    ui.push(Event::StepDone {
        id: "toolu_1".into(),
        ok: true,
        change: Some(Change {
            path: "/vault/Soundings.md".into(),
            before: Some("a\n".into()),
            after: Some("a\nb\n".into()),
        }),
    });
    ui.push(Event::TurnEnded(TurnEnd::Done));
}

#[gpui::test]
fn counts_and_diffs_are_worked_out_once(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ended_with_a_change(&mut ui);
    let first = ui.read(|view| view.worked.get(&0).cloned()).expect("worked out");
    assert_eq!((first.added, first.removed), (1, 0));
    ui.click("agent-diff-0");
    ui.paint();
    let again = ui.read(|view| view.worked.get(&0).cloned()).expect("kept");
    assert!(Rc::ptr_eq(&first, &again), "not worked out again in the next frames");

    ui.send("Edit again");
    ui.push(change_request("r1"));
    let asked = ui.read(|view| view.asked.clone()).expect("the request's counts");
    assert_eq!(asked.0, "r1");
    ui.paint();
    let kept = ui.read(|view| view.asked.clone()).expect("kept");
    assert!(Rc::ptr_eq(&asked.1, &kept.1));
}

#[gpui::test]
fn a_chip_taken_away_stays_away_until_sent_and_a_note_goes_along_once(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    let view = ui.view.clone();
    let note = Attached::Note(VaultPath::new("Manuscript/Soundings.md").expect("path"));
    let other = Attached::Note(VaultPath::new("Journal.md").expect("path"));
    let attach = |ui: &mut Ui<'_>, part: &Attached| {
        let part = part.clone();
        ui.cx.update(|_, app| view.update(app, |view, cx| view.attach(vec![part], cx)));
        ui.paint();
    };
    attach(&mut ui, &note);
    ui.click("agent-chip-remove-0");
    attach(&mut ui, &other);
    assert_eq!(ui.read(|view| view.chips()), std::slice::from_ref(&other), "the chips follow the active tab");
    attach(&mut ui, &note);
    assert!(ui.read(|view| view.chips()).is_empty(), "a chip taken away stays away until the message is sent");
    ui.send("one");
    assert_eq!(ui.user_texts(), ["one"]);
    assert_eq!(ui.read(|view| view.chips()), std::slice::from_ref(&note), "after the message it comes back");
    ui.push(Event::TurnEnded(TurnEnd::Done));
    ui.send("two");
    assert!(ui.user_texts()[1].contains("Open note: Manuscript/Soundings.md"));
    assert!(ui.read(|view| view.chips()).is_empty(), "the note of the message before does not go along again");
    attach(&mut ui, &other);
    assert_eq!(ui.read(|view| view.chips()), [other]);
}

#[gpui::test]
fn a_widget_goes_along_again_only_with_new_errors(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    let view = ui.view.clone();
    let path = VaultPath::new("Widgets/Trip.widget").expect("path");
    let widget = |errors: &[&str]| Attached::Widget {
        path: path.clone(),
        errors: errors.iter().map(|error| (*error).to_owned()).collect(),
    };
    let attach = |ui: &mut Ui<'_>, part: &Attached| {
        let part = part.clone();
        ui.cx.update(|_, app| view.update(app, |view, cx| view.attach(vec![part], cx)));
        ui.paint();
    };
    attach(&mut ui, &widget(&[]));
    assert_eq!(ui.read(|view| view.chips()), [widget(&[])]);
    ui.send("one");
    assert!(ui.user_texts()[0].contains("Open widget: Widgets/Trip.widget"));
    assert!(ui.read(|view| view.chips()).is_empty(), "a widget without errors does not go along again");
    ui.push(Event::TurnEnded(TurnEnd::Done));
    attach(&mut ui, &widget(&["TypeError: trip is not defined"]));
    assert_eq!(ui.read(|view| view.chips()), [widget(&["TypeError: trip is not defined"])], "new errors go along");
    ui.send("two");
    assert!(ui.user_texts()[1].contains("Errors of the widget:\n- TypeError: trip is not defined"));
    assert!(ui.read(|view| view.chips()).is_empty(), "the same errors stay away");
    ui.push(Event::TurnEnded(TurnEnd::Done));
    attach(&mut ui, &widget(&["Error: a second one"]));
    assert_eq!(ui.read(|view| view.chips()).len(), 1, "other errors go along again");
}

#[gpui::test]
fn a_model_is_chosen_before_the_first_message(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    // The models the app kept from the program's last start.
    let view = ui.view.clone();
    ui.cx.update(|_, app| {
        view.update(app, |view, _| view.conversation.models = vec![Model { id: "opus".into(), name: "Opus".into() }])
    });
    ui.click("agent-model");
    ui.click("agent-model-0");
    assert_eq!(ui.read(|view| view.conversation.model.clone()).as_deref(), Some("opus"));
    assert_eq!(ui.script.starts.get(), 1, "the menu starts the program: it names its levels of thinking");
    let chosen = |line: &Value| line["request"]["subtype"] == "set_model" && line["request"]["model"] == "opus";
    assert!(ui.lines().iter().any(chosen), "it is told before the message");
    ui.send("hi");
    assert_eq!(ui.script.starts.get(), 1);
}

fn run_request(command: &str) -> Event {
    Event::Asks(Request { id: "r1".into(), step: None, ask: Ask::Run { command: command.into(), note: String::new() } })
}

#[gpui::test]
fn the_bar_says_how_many_lines_of_a_command_are_hidden(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Run it");
    ui.push(run_request("git status"));
    assert!(ui.cx.debug_bounds("agent-request-more").is_none());
    ui.push(Event::Withdrawn { id: "r1".into() });
    ui.push(run_request("cd notes\nrm -rf old\nls"));
    assert!(ui.cx.debug_bounds("agent-request-more").is_some());
}

#[gpui::test]
fn a_withdrawn_request_takes_the_bar_away(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Edit it");
    ui.push(change_request("r1"));
    assert!(ui.cx.debug_bounds("agent-allow").is_some());
    ui.push(Event::Withdrawn { id: "r1".into() });
    assert!(ui.read(|view| view.conversation.turns[0].requests.is_empty()));
    // gpui keeps the bounds of elements that are gone: a click where Allow stood must answer nothing.
    ui.click("agent-allow");
    assert!(ui.responses().is_empty(), "a withdrawn request is not answered");
}

#[gpui::test]
fn nothing_is_drawn_again_while_no_turn_runs(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    let drawn = Rc::new(Cell::new(0));
    let count = drawn.clone();
    let view = ui.view.clone();
    ui.cx.update(|_, app| app.observe(&view, move |_, _| count.set(count.get() + 1)).detach());
    ui.send("Count");
    ui.push(Event::TurnEnded(TurnEnd::Done));
    let ended = drawn.get();
    ui.cx.executor().advance_clock(Duration::from_secs(3));
    ui.cx.run_until_parked();
    assert_eq!(drawn.get(), ended, "no timer after the turn");
}

#[gpui::test]
fn in_a_tab_new_text_keeps_the_end_in_view_unless_scrolled_up(cx: &mut TestAppContext) {
    let ui = open(cx);
    let view = ui.view.clone();
    ui.cx.update(|_, app| view.update(app, |view, cx| view.set_tab(true, cx)));
    new_text_keeps_the_end_in_view_unless_scrolled_up(ui);
}

#[gpui::test]
fn in_the_panel_new_text_keeps_the_end_in_view_unless_scrolled_up(cx: &mut TestAppContext) {
    new_text_keeps_the_end_in_view_unless_scrolled_up(open(cx));
}

fn new_text_keeps_the_end_in_view_unless_scrolled_up(mut ui: Ui<'_>) {
    ui.send("Long");
    for _ in 0..60 {
        ui.push(Event::Text("A line of the answer.\n\n".into()));
    }
    ui.paint();
    let list = ui.read(|view| view.list.clone());
    let last = list.item_count() - 1;
    let end = list.bounds_for_item(last).expect("drawn").bottom();
    assert!(end <= list.viewport_bounds().bottom() + px(1.), "the end is in view");
    assert!(list.logical_scroll_top().item_ix > 0 || list.logical_scroll_top().offset_in_item > px(0.));

    // A card that grows past the end in one step still keeps the end in view.
    ui.push(Event::Text("A long piece of the answer.\n\n".repeat(20)));
    ui.paint();
    let end = list.bounds_for_item(last).expect("drawn").bottom();
    assert!((end - list.viewport_bounds().bottom()).abs() <= px(1.), "the end is in view: {end:?}");

    wheel(&mut ui, 100_000.);
    assert_eq!(list.logical_scroll_top().item_ix, 0, "scrolled to the top");
    ui.push(Event::Text("More.\n\n".into()));
    assert_eq!(list.logical_scroll_top().item_ix, 0, "scrolled up: it stays");
    assert_eq!(list.logical_scroll_top().offset_in_item, px(0.));

    wheel(&mut ui, -100_000.);
    ui.push(Event::Text("Again.\n\n".into()));
    ui.paint();
    let end = list.bounds_for_item(last).expect("drawn").bottom();
    assert!((end - list.viewport_bounds().bottom()).abs() <= px(1.), "back at the end it follows again");
}

/// Turns the wheel over the messages; a positive `dy` scrolls up.
fn wheel(ui: &mut Ui<'_>, dy: f32) {
    let at = ui.read(|view| view.list.viewport_bounds()).center();
    ui.cx.simulate_event(ScrollWheelEvent {
        position: at,
        delta: ScrollDelta::Pixels(point(px(0.), px(dy))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    ui.paint();
}

#[cfg(unix)]
#[test]
fn a_vault_behind_a_link_names_its_files_by_name() {
    let dir = std::env::temp_dir().join(format!("olivin-agent-view-link-{}", std::process::id()));
    let real = dir.join("real");
    std::fs::create_dir_all(real.join("Notes")).expect("dir");
    let link = dir.join("link");
    let _ = std::fs::remove_file(&link);
    std::os::unix::fs::symlink(&real, &link).expect("link");
    let real = real.canonicalize().expect("real");
    // The vault opened through the link, the program naming the real path, and the other way round.
    for (folder, file) in
        [(&link, real.join("Notes").join("Soundings.md")), (&real, link.join("Notes").join("Soundings.md"))]
    {
        let places = super::Places::new(folder);
        assert_eq!(super::name(&file, &places), "Soundings");
        assert_eq!(super::crumbs(&file, &places), "Notes / Soundings");
        assert_eq!(super::name(std::path::Path::new("/elsewhere/a.md"), &places), "/elsewhere/a.md");
    }
    let _ = std::fs::remove_dir_all(&dir);
}

#[gpui::test]
fn a_long_menu_is_320_high_at_most(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    let view = ui.view.clone();
    ui.cx.update(|_, app| {
        view.update(app, |view, _| {
            view.conversation.models =
                (0..40).map(|index| Model { id: format!("m{index}"), name: format!("Model {index}") }).collect();
        })
    });
    ui.click("agent-model");
    assert!(height(&mut ui, "agent-menu-list") <= super::MENU_HEIGHT + 0.5);
}

fn bounds(ui: &mut Ui<'_>, key: &str) -> Bounds<Pixels> {
    ui.cx.debug_bounds(key.to_owned().leak()).unwrap_or_else(|| panic!("missing {key}"))
}

const LONG_ANSWER: &str = "# A heading\n\nA paragraph that wraps over several lines because it is long, much longer than the card is \
wide, and it goes on.\n\n- one\n- two\n- three\n\n| a | b |\n|---|---|\n| 1 | 2 |\n| 3 | 4 |\n\n```\ncode\nmore code\n```\n\n\
Another paragraph that wraps over several lines because it is long, much longer than the card is wide. The last line.";

/// Two turns: a long answer, and a second message with its answer below it.
fn two_turns(ui: &mut Ui<'_>) {
    ui.send("Write");
    ui.push(Event::Text(LONG_ANSWER.into()));
    ui.push(Event::TurnEnded(TurnEnd::Done));
    ui.send("Again");
    ui.push(Event::Text("Short.".into()));
    ui.push(Event::TurnEnded(TurnEnd::Done));
    ui.paint();
}

#[gpui::test]
fn no_editor_covers_what_stands_beside_it(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    let view = ui.view.clone();
    ui.cx.update(|_, app| view.update(app, |view, cx| view.set_tab(true, cx)));
    two_turns(&mut ui);
    // Scrolled to the top, so that the first card and the message after it are on screen.
    wheel(&mut ui, 100_000.);
    let editor = bounds(&mut ui, "agent-reader-0-editor");
    let card = bounds(&mut ui, "agent-card-0");
    assert!(!editor.intersects(&bounds(&mut ui, "agent-card-head-0")), "the head row stays visible");
    assert!(editor.bottom() <= card.bottom() - px(12.) + px(0.5), "the room below the answer stays free");
    assert!(editor.left() >= card.left() + px(13.) - px(0.5) && editor.right() <= card.right() - px(13.) + px(0.5));
    let next = ui.read(|view| view.list.bounds_for_item(2)).expect("the next message is drawn");
    assert!(!editor.intersects(&next), "the next item stays free");

    ui.focus_input();
    ui.type_text("draft");
    let input = bounds(&mut ui, "agent-input-box-editor");
    for key in ["agent-kind", "agent-model", "agent-rights", "agent-send"] {
        assert!(!input.intersects(&bounds(&mut ui, key)), "the input covers {key}");
    }
}

#[gpui::test]
fn the_last_line_of_a_long_answer_lies_inside_its_card(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Write");
    // In pieces, as a program sends it.
    for piece in LONG_ANSWER.split_inclusive("\n\n") {
        ui.push(Event::Text(piece.into()));
    }
    ui.push(Event::TurnEnded(TurnEnd::Done));
    ui.paint();
    let reader = ui.read(|view| view.readers.first().cloned().flatten()).expect("a reader");
    let editor = bounds(&mut ui, "agent-reader-0-editor");
    let card = bounds(&mut ui, "agent-card-0");
    let len = LONG_ANSWER.encode_utf16().count();
    let last = ui
        .cx
        .update(|window, app| {
            reader.update(app, |reader, cx| reader.bounds_for_range(len - 1..len, editor, window, cx))
        })
        .expect("the last character");
    assert!(last.top() >= card.top(), "{last:?} {card:?}");
    assert!(
        last.bottom() <= card.bottom() - px(12.) + px(0.5),
        "the last line lies inside the card: {last:?} {card:?}"
    );
    assert!(last.bottom() >= editor.bottom() - px(1.), "and the box ends with it: {last:?} {editor:?}");
}

#[gpui::test]
fn messages_start_at_the_top_of_the_panel(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Short");
    ui.push(Event::Text("An answer.".into()));
    let list = ui.read(|view| view.list.clone());
    let first = list.bounds_for_item(0).expect("drawn");
    assert_eq!(first.top(), list.viewport_bounds().top());
}

#[gpui::test]
fn an_empty_input_is_one_line_high_and_its_placeholder_stays_above_the_row(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    assert!((height(&mut ui, "agent-input-box") - super::ANSWER_LINE).abs() < 0.5);
    let placeholder = bounds(&mut ui, "agent-placeholder");
    for key in ["agent-kind", "agent-model", "agent-rights", "agent-send"] {
        assert!(!placeholder.intersects(&bounds(&mut ui, key)), "the placeholder lies on {key}");
    }
}

/// The models of the conversation, as the app gives them.
fn models(ui: &mut Ui<'_>, count: usize) {
    let view = ui.view.clone();
    ui.cx.update(|_, app| {
        view.update(app, |view, _| {
            view.conversation.models =
                (0..count).map(|index| Model { id: format!("m{index}"), name: format!("Model {index}") }).collect();
        })
    });
    ui.paint();
}

#[gpui::test]
fn the_model_is_chosen_with_a_card_above_and_text_in_the_input(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    two_turns(&mut ui);
    models(&mut ui, 40);
    ui.focus_input();
    ui.type_text("draft");
    assert!(bounds(&mut ui, "agent-model").size.width > px(0.));
    ui.click("agent-model");
    assert_eq!(ui.read(|view| view.menu), Some(super::Menu::Model), "the click reaches the button");
    let menu = bounds(&mut ui, "agent-menu-list");
    assert!(menu.top() < bounds(&mut ui, "agent-composer").top(), "the menu lies over the cards");
    assert!(height(&mut ui, "agent-menu-list") <= super::MENU_HEIGHT + 0.5, "it scrolls at 320");
    // The first entry is "Default model", with the tick while no model is chosen.
    assert!(bounds(&mut ui, "agent-model-default").top() < bounds(&mut ui, "agent-model-0").top());
    let entry = bounds(&mut ui, "agent-model-2");
    assert!(entry.bottom() < bounds(&mut ui, "agent-composer").top(), "an entry over a card");
    ui.click("agent-model-2");
    assert_eq!(ui.read(|view| view.conversation.model.clone()).as_deref(), Some("m2"));
    assert_eq!(ui.read(|view| view.menu), None, "a choice closes the menu");
    assert_eq!(ui.read(|view| view.open_steps.len()), 0, "the card below the entry got no click");
    assert_eq!(ui.input_text(), "draft");
}

#[gpui::test]
fn a_menu_closes_on_a_press_elsewhere_and_on_escape(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("one");
    ui.push(Event::Text("An answer.".into()));
    ui.push(Event::TurnEnded(TurnEnd::Done));
    ui.click("agent-rights");
    assert_eq!(ui.read(|view| view.menu), Some(super::Menu::Rights));
    ui.click("agent-card-head-0");
    assert_eq!(ui.read(|view| view.menu), None, "a press elsewhere closes it");
    assert!(ui.read(|view| view.open_steps.is_empty()), "and does nothing else");

    ui.click("agent-rights");
    ui.click("agent-rights");
    assert_eq!(ui.read(|view| view.menu), None, "a press on its button closes it");

    ui.click("agent-model");
    ui.focus_input();
    ui.keys("escape");
    assert_eq!(ui.read(|view| view.menu), None, "Escape closes it");
}

#[gpui::test]
fn the_agent_is_a_menu_before_the_first_message(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    let view = ui.view.clone();
    let mut host = ui.read(|view| view.host.clone());
    host.agents.push((AgentKind::Codex, "/bin/codex".into()));
    host.models = vec![(AgentKind::Codex, vec![Model { id: "gpt".into(), name: "GPT".into() }])];
    ui.cx.update(|_, app| view.update(app, |view, cx| view.set_host(host, cx)));
    models(&mut ui, 2);
    ui.click("agent-model");
    ui.click("agent-model-1");
    assert_eq!(ui.read(|view| view.conversation.model.clone()).as_deref(), Some("m1"));

    ui.click("agent-kind");
    assert_eq!(ui.read(|view| view.menu), Some(super::Menu::Agent));
    ui.click("agent-agent-1");
    assert_eq!(ui.read(|view| view.conversation.kind), AgentKind::Codex);
    assert_eq!(ui.read(|view| view.conversation.models.clone()), [Model { id: "gpt".into(), name: "GPT".into() }]);
    assert_eq!(ui.read(|view| view.conversation.model.clone()), None, "the chosen model is reset");
    assert_eq!(ui.read(|view| view.menu), None);

    ui.send("hi");
    ui.click("agent-kind");
    assert_eq!(ui.read(|view| view.menu), None, "after the first message it is only a name");
    assert_eq!(ui.read(|view| view.conversation.kind), AgentKind::Codex);
}

fn set_turn(ui: &mut Ui<'_>, change: impl FnOnce(&mut olivin_agents::Turn)) {
    let view = ui.view.clone();
    ui.cx.update(|_, app| {
        view.update(app, |view, _| {
            if let Some(turn) = view.conversation.turns.last_mut() {
                change(turn);
            }
        })
    });
    ui.paint();
}

/// The state line lies below the answer and inside the card.
fn assert_state_line_below_the_answer(ui: &mut Ui<'_>, what: &str) {
    ui.paint();
    let line = bounds(ui, "agent-now-0");
    let answer = bounds(ui, "agent-reader-0");
    let card = bounds(ui, "agent-card-0");
    assert!(line.top() >= answer.bottom() - px(0.5), "{what}: {line:?} below {answer:?}");
    assert!(line.bottom() <= card.bottom() + px(0.5), "{what}: {line:?} inside {card:?}");
}

#[gpui::test]
fn the_state_line_is_the_last_line_of_a_running_card(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Work");
    ui.push(Event::Text("A first line of the answer.".into()));
    let states = [
        Event::Doing(olivin_agents::Doing::Waiting),
        Event::Doing(olivin_agents::Doing::Thinking),
        Event::Text(" More.".into()),
        Event::Doing(olivin_agents::Doing::Working),
        Event::Doing(olivin_agents::Doing::Compacting),
        Event::Doing(olivin_agents::Doing::Retry { attempt: 2, of: 5, reason: "Overloaded".into() }),
        Event::Step { id: "run".into(), step: olivin_agents::StepKind::Run("cargo test".into()) },
        change_request("r1"),
    ];
    for state in states {
        let what = format!("{state:?}");
        ui.push(state);
        assert_state_line_below_the_answer(&mut ui, &what);
    }
    set_turn(&mut ui, |turn| turn.heard = turn.heard.saturating_sub(45));
    assert_state_line_below_the_answer(&mut ui, "silent");
    ui.push(Event::TurnEnded(TurnEnd::Done));
    ui.paint();
    // Gone: the card ends 12 below the answer again.
    let answer = bounds(&mut ui, "agent-reader-0");
    let card = bounds(&mut ui, "agent-card-0");
    assert!((card.bottom() - answer.bottom() - px(13.)).abs() <= px(0.5), "{answer:?} {card:?}");
}

#[test]
fn the_state_line_says_what_happens_now() {
    let places = super::Places::new(std::path::Path::new("/vault"));
    let mut turn = olivin_agents::Turn { message: "Hi".into(), heard: 100, started: 90, ..Default::default() };
    let label = |turn: &olivin_agents::Turn| super::now_label(turn, "Codex", &places).map(|(words, _)| words);
    assert_eq!(label(&turn).as_deref(), Some("Waiting for Codex"));
    turn.doing = olivin_agents::Doing::Retry { attempt: 2, of: 0, reason: String::new() };
    assert_eq!(label(&turn).as_deref(), Some("Retry 2"));
    turn.doing = olivin_agents::Doing::Retry { attempt: 2, of: 5, reason: "Overloaded".into() };
    assert_eq!(super::now_label(&turn, "Codex", &places), Some(("Retry 2 of 5".into(), Some("Overloaded".into()))));
    turn.doing = olivin_agents::Doing::Compacting;
    assert_eq!(label(&turn).as_deref(), Some("Summarizing the conversation"));
    assert_eq!(super::silent(&turn, 119), None);
    assert_eq!(super::silent(&turn, 145), Some(45));
    turn.steps.push(olivin_agents::Step {
        id: "s".into(),
        step: olivin_agents::StepKind::Run("cargo test".into()),
        done: None,
        output: String::new(),
        pictures: Vec::new(),
    });
    assert_eq!(label(&turn).as_deref(), Some("Running cargo test"));
    assert_eq!(super::silent(&turn, 145), None, "a step runs: no silence");
    turn.end = Some(TurnEnd::Done);
    assert_eq!(label(&turn), None);
}

#[gpui::test]
fn after_20_s_without_a_sign_stop_is_offered(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Work");
    ui.push(Event::Text("An answer.".into()));
    set_turn(&mut ui, |turn| turn.heard = turn.heard.saturating_sub(45));
    ui.click("agent-now-stop-0");
    assert!(ui.lines().iter().any(|line| line["request"]["subtype"] == "interrupt"));
}

#[gpui::test]
fn a_running_turn_without_steps_has_no_head(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Work");
    ui.push(Event::Text("An answer.".into()));
    ui.paint();
    let card = bounds(&mut ui, "agent-card-0");
    let answer = bounds(&mut ui, "agent-reader-0");
    assert!(answer.top() - card.top() <= px(6.), "the answer starts the card: {answer:?} {card:?}");
}

#[gpui::test]
fn a_step_opens_to_its_command_and_output(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.send("Test");
    ui.push(Event::Step { id: "run".into(), step: olivin_agents::StepKind::Run("cargo test".into()) });
    ui.push(Event::Output { id: "run".into(), text: "running 1 test\ntest ok".into() });
    ui.click("agent-step-0-0");
    ui.paint();
    let detail = bounds(&mut ui, "agent-step-detail-0-0");
    let command = bounds(&mut ui, "agent-line-0-0-0");
    let last = bounds(&mut ui, "agent-line-0-0-2");
    assert!(command.top() >= detail.top() && last.bottom() <= detail.bottom() + px(0.5), "{detail:?}");
    assert!(last.top() > command.top());
    let shown = ui.read(|view| view.open_outputs.get(&(0, "run".to_owned())).map(|shown| shown.lines.clone()));
    let lines: Vec<String> = shown.expect("open").iter().map(|(line, _)| line.to_string()).collect();
    assert_eq!(lines, ["cargo test", "running 1 test", "test ok"]);

    // The output of the running step grows in place.
    ui.push(Event::Output { id: "run".into(), text: "running 1 test\ntest ok\ndone".into() });
    let shown = ui.read(|view| view.open_outputs.get(&(0, "run".to_owned())).map(|shown| shown.lines.len()));
    assert_eq!(shown, Some(4));

    // 10,000 lines of output: every line is there, 240 high at most, the end in view.
    let long: String = (0..10_000).map(|n| format!("line {n}\n")).collect();
    let count = long.lines().count();
    ui.push(Event::Output { id: "run".into(), text: long });
    ui.paint();
    let detail = bounds(&mut ui, "agent-step-detail-0-0");
    assert!(detail.size.height <= px(super::OUTPUT_HEIGHT + 8.5), "{detail:?}");
    let last = bounds(&mut ui, &format!("agent-line-0-0-{count}"));
    assert!(last.bottom() <= detail.bottom() + px(0.5) && last.top() >= detail.top(), "{last:?} {detail:?}");
    ui.click("agent-step-0-0");
    assert!(ui.read(|view| view.open_outputs.is_empty()), "a second click closes it");
}

/// The button whole inside the composer, every part of the row inside it, none on another.
fn check_row(ui: &mut Ui<'_>, width: f32) {
    let composer = bounds(ui, "agent-composer");
    let send = bounds(ui, "agent-send");
    assert!(composer.left() <= send.left() && send.right() <= composer.right() - px(12.) + px(0.5), "{width}");
    assert!((send.size.width - px(28.)).abs() < px(0.5), "{width}: the button is whole");
    let add = bounds(ui, "agent-add");
    assert!((add.size.width - px(super::ADD_WIDTH)).abs() < px(0.5), "{width}: the button Add is whole");
    let keys = ["agent-kind", "agent-model", "agent-rights", "agent-context", "agent-add", "agent-send"];
    let parts: Vec<_> = keys.iter().map(|key| bounds(ui, key)).collect();
    for (a, first) in parts.iter().enumerate() {
        assert!(first.left() >= composer.left() && first.right() <= composer.right(), "{width}: {}", keys[a]);
        for (b, second) in parts.iter().enumerate().skip(a + 1) {
            assert!(!first.intersects(second), "{width}: {} and {} overlap", keys[a], keys[b]);
        }
    }
}

#[gpui::test]
fn the_bottom_row_fits_at_every_width(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    let view = ui.view.clone();
    let mut host = ui.read(|view| view.host.clone());
    host.agents = AgentKind::ALL.into_iter().map(|kind| (kind, format!("/bin/{}", kind.id()).into())).collect();
    ui.cx.update(|_, app| {
        view.update(app, |view, cx| {
            view.set_host(host, cx);
            view.conversation.models = vec![Model { id: "flash".into(), name: "DeepSeek V4.1 Flash 1017".into() }];
            view.conversation.model = Some("flash".into());
            view.conversation.effort = Some("high".into());
            view.conversation.context = Some(38);
        })
    });
    let widths = [240., 280., 340., 440., 760.];
    for width in widths {
        ui.resize(width);
        for (index, kind) in AgentKind::ALL.into_iter().enumerate() {
            ui.click("agent-kind");
            ui.click(&format!("agent-agent-{index}"));
            assert_eq!(ui.read(|view| view.conversation.kind), kind);
            let view = ui.view.clone();
            ui.cx.update(|_, app| {
                view.update(app, |view, _| {
                    view.conversation.models =
                        vec![Model { id: "flash".into(), name: "DeepSeek V4.1 Flash 1017".into() }];
                    view.conversation.model = Some("flash".into());
                    view.conversation.effort = Some("high".into());
                    view.conversation.context = Some(38);
                })
            });
            ui.paint();
            check_row(&mut ui, width);
            if width >= 760. {
                assert!(ui.cx.debug_bounds("agent-model-level").is_some(), "{width}: the level stands behind the name");
            }
            for (key, menu) in [
                ("agent-kind", super::Menu::Agent),
                ("agent-model", super::Menu::Model),
                ("agent-rights", super::Menu::Rights),
            ] {
                ui.click(key);
                assert_eq!(ui.read(|view| view.menu), Some(menu), "{width}: {key} opens");
                let list = bounds(&mut ui, "agent-menu-list");
                assert!(list.left() >= px(0.) && list.right() <= px(width), "{width}: the menu stays in the window");
                ui.click(key);
                assert_eq!(ui.read(|view| view.menu), None);
            }
        }
    }
    // Claude Code's stop is `interrupt`.
    ui.click("agent-kind");
    ui.click("agent-agent-0");
    update(&mut ui, |view, _| view.conversation.context = Some(38));
    ui.send("Work");
    for width in widths {
        ui.resize(width);
        check_row(&mut ui, width);
        let before = ui.lines().iter().filter(|line| line["request"]["subtype"] == "interrupt").count();
        ui.click("agent-send");
        let after = ui.lines().iter().filter(|line| line["request"]["subtype"] == "interrupt").count();
        assert_eq!(after, before + 1, "{width}: a click on the button stops the turn");
    }
}

#[gpui::test]
fn the_approval_bar_and_the_changes_row_fit_at_every_width(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ended_with_a_change(&mut ui);
    ui.send("Edit again");
    ui.push(change_request("r1"));
    for width in [240., 280., 340., 440., 760.] {
        ui.resize(width);
        let card = bounds(&mut ui, "agent-card-0");
        for key in ["agent-undo-0", "agent-diff-0"] {
            let part = bounds(&mut ui, key);
            assert!(part.left() >= card.left() && part.right() <= card.right(), "{width}: {key} inside the card");
        }
        let composer = bounds(&mut ui, "agent-composer");
        for key in ["agent-view-request", "agent-deny", "agent-allow"] {
            let part = bounds(&mut ui, key);
            assert!(part.right() <= composer.right() + px(0.5) && part.left() >= composer.left(), "{width}: {key}");
        }
        assert!(!bounds(&mut ui, "agent-deny").intersects(&bounds(&mut ui, "agent-allow")), "{width}");
    }
}

fn update(ui: &mut Ui<'_>, change: impl FnOnce(&mut AgentView, &mut gpui::Context<AgentView>)) {
    let view = ui.view.clone();
    ui.cx.update(|_, app| view.update(app, change));
    ui.paint();
}

fn shown(ui: &mut Ui<'_>, key: &str) -> bool {
    ui.cx.debug_bounds(key.to_owned().leak()).is_some()
}

#[gpui::test]
fn a_waiting_message_is_sent_now_or_says_that_it_waits(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    assert!(!shown(&mut ui, "agent-steer-0"));
    ui.send("one");
    ui.send("two");
    ui.send("three");
    assert!(shown(&mut ui, "agent-steer-0"), "a waiting message has the button while a turn runs");
    ui.send("four");
    ui.click("agent-steer-2");
    assert_eq!(ui.user_texts(), ["one", "four"], "it goes out during the turn");
    assert_eq!(ui.read(|view| view.conversation.turns[0].steered.clone()), ["four"]);
    // The program takes no message now: it stays.
    update(&mut ui, |view, cx| view.steered(0, false, cx));
    assert_eq!(ui.read(|view| view.conversation.queue.len()), 2);
    assert!(shown(&mut ui, "agent-steer-refused"));
    assert!(ui.emitted.borrow().iter().filter(|(event, _)| *event == AgentViewEvent::BeforeSend).count() >= 2);
    // The program took it: it leaves the queue and stands under the message of the turn, in order.
    update(&mut ui, |view, cx| view.steered(1, true, cx));
    update(&mut ui, |view, cx| view.steered(0, true, cx));
    assert!(ui.read(|view| view.conversation.queue.is_empty()));
    assert_eq!(ui.read(|view| view.conversation.turns[0].steered.clone()), ["four", "three", "two"]);
    assert!(bounds(&mut ui, "agent-steered-0-0").top() > bounds(&mut ui, "agent-message-0").bottom());
    assert!(bounds(&mut ui, "agent-steered-0-1").top() > bounds(&mut ui, "agent-steered-0-0").bottom());
}

#[gpui::test]
fn the_thinking_level_is_chosen_in_the_model_menu(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    // Wide enough for the level beside the button `Add`.
    ui.resize(560.);
    models(&mut ui, 2);
    ui.click("agent-model");
    assert!(!shown(&mut ui, "agent-thinking"), "no levels: no section");
    ui.click("agent-model");
    ui.send("one");
    ui.push(Event::Efforts(vec!["low".into(), "medium".into(), "high".into()]));
    ui.click("agent-model");
    assert!(bounds(&mut ui, "agent-thinking").top() > bounds(&mut ui, "agent-model-1").bottom());
    assert!(bounds(&mut ui, "agent-effort-default").top() > bounds(&mut ui, "agent-thinking").top());
    ui.click("agent-effort-2");
    assert_eq!(ui.read(|view| view.conversation.effort.clone()).as_deref(), Some("high"));
    assert_eq!(ui.read(|view| view.menu), None);
    assert!(shown(&mut ui, "agent-model-level"));
    // Another model that has the level keeps it; one without it goes back to the program's choice.
    ui.click("agent-model");
    ui.click("agent-model-1");
    ui.push(Event::Efforts(vec!["low".into(), "high".into()]));
    assert_eq!(ui.read(|view| view.conversation.effort.clone()).as_deref(), Some("high"));
    ui.push(Event::Efforts(vec!["low".into()]));
    assert_eq!(ui.read(|view| view.conversation.effort.clone()), None);
    ui.click("agent-model");
    ui.click("agent-effort-0");
    assert_eq!(ui.read(|view| view.conversation.effort.clone()).as_deref(), Some("low"));
    ui.click("agent-model");
    ui.click("agent-effort-default");
    assert_eq!(ui.read(|view| view.conversation.effort.clone()), None);
}

/// The names in the list of commands, in its order.
fn command_names(ui: &mut Ui<'_>) -> Vec<String> {
    let view = ui.view.clone();
    ui.cx.update(|_, app| {
        let view = view.read(app);
        view.command_matches(app)
            .iter()
            .filter_map(|&at| view.conversation.commands.get(at).map(|command| command.name.clone()))
            .collect()
    })
}

/// The program names its commands, as in the answer to `initialize`.
fn commands(ui: &mut Ui<'_>) {
    update(ui, |view, cx| view.warm(cx));
    let commands: Vec<Value> = ["review", "compact", "context", "cost"]
        .into_iter()
        .map(|name| json!({"name": name, "description": format!("About {name}")}))
        .collect();
    let answer = json!({"type": "control_response", "response": {"subtype": "success", "request_id": "init",
        "response": {"models": [], "commands": commands}}});
    ui.program(&answer.to_string());
}

#[gpui::test]
fn the_list_of_commands_takes_up_down_tab_and_enter(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    ui.focus_input();
    ui.type_text("/");
    assert!(!shown(&mut ui, "agent-commands"), "no commands: no list");
    ui.keys("backspace");
    commands(&mut ui);
    ui.type_text("/co");
    assert!(bounds(&mut ui, "agent-commands").bottom() <= bounds(&mut ui, "agent-input-box").top());
    // Names that start with it, then those that hold it.
    assert_eq!(command_names(&mut ui), ["compact", "context", "cost"]);
    ui.type_text("n");
    assert_eq!(command_names(&mut ui), ["context"]);
    ui.keys("backspace");
    ui.keys("down");
    ui.keys("down");
    ui.keys("up");
    ui.keys("enter");
    assert_eq!(ui.input_text(), "/context ");
    assert!(command_names(&mut ui).is_empty(), "after the first space it is gone");
    assert!(ui.user_texts().is_empty(), "Enter on the list sends nothing");
    ui.keys("enter");
    assert_eq!(ui.user_texts(), ["/context"], "with the list closed, Enter sends");

    ui.push(Event::TurnEnded(TurnEnd::Done));
    ui.type_text("/r");
    ui.keys("up");
    ui.keys("tab");
    assert_eq!(ui.input_text(), "/review ");
    ui.keys("secondary-a");
    ui.keys("backspace");
    ui.type_text("/c");
    ui.click("agent-command-2");
    assert_eq!(ui.input_text(), "/cost ");
}

#[gpui::test]
fn escape_closes_the_list_and_does_not_stop_the_turn(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    commands(&mut ui);
    ui.send("Work");
    ui.type_text("/c");
    assert!(shown(&mut ui, "agent-commands"));
    ui.keys("escape");
    assert!(command_names(&mut ui).is_empty(), "the list is closed");
    assert!(!ui.lines().iter().any(|line| line["request"]["subtype"] == "interrupt"), "the turn runs on");
    assert!(ui.read(|view| view.conversation.running()));
    ui.keys("escape");
    assert!(ui.lines().iter().any(|line| line["request"]["subtype"] == "interrupt"), "the next one stops it");
}

#[gpui::test]
fn a_command_leaves_the_note_for_the_next_message(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    commands(&mut ui);
    let note = Attached::Note(VaultPath::new("Manuscript/Soundings.md").expect("path"));
    update(&mut ui, |view, cx| view.attach(vec![note.clone()], cx));
    ui.send("/review now");
    assert_eq!(ui.user_texts(), ["/review now"], "a command goes out as it is");
    assert_eq!(ui.read(|view| view.chips()), std::slice::from_ref(&note), "the chip stays");
    ui.push(Event::TurnEnded(TurnEnd::Done));
    ui.send("And this?");
    let texts = ui.user_texts();
    assert!(texts[1].starts_with("<olivine-context>\nOpen note: Manuscript/Soundings.md"), "{texts:?}");
}

#[gpui::test]
fn the_conversation_is_summarized_in_a_card_without_a_message(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    assert!(!ui.read(|view| view.can_compact()), "nothing to summarize yet");
    ui.send("one");
    assert!(!ui.read(|view| view.can_compact()), "not while a turn runs");
    update(&mut ui, |view, cx| view.compact(cx));
    assert_eq!(ui.read(|view| view.conversation.turns.len()), 1);
    ui.push(Event::TurnEnded(TurnEnd::Done));
    update(&mut ui, |view, cx| view.compact(cx));
    assert_eq!(ui.read(|view| view.conversation.turns.len()), 2);
    assert!(ui.read(|view| view.conversation.running()));
    assert!(!shown(&mut ui, "agent-message-1"), "no bubble above the card");
    assert_eq!(ui.script.starts.get(), 1, "the same process");
    ui.push(Event::Doing(olivin_agents::Doing::Waiting));
    let words = ui.read(|view| {
        super::now_label(&view.conversation.turns[1], "Claude Code", &view.folders).map(|(words, _)| words)
    });
    assert_eq!(words.as_deref(), Some("Summarizing the conversation"));
    assert!(shown(&mut ui, "agent-now-1"));
    ui.push(Event::TurnEnded(TurnEnd::Done));
    assert!(shown(&mut ui, "agent-summarized-1"), "Conversation summarized");
    assert!(!shown(&mut ui, "agent-card-head-1"));
}

/// A view whose app folder is `data` and whose vault is `vault`.
fn with_folders(ui: &mut Ui<'_>, data: &std::path::Path, vault: &std::path::Path) {
    let mut host = ui.read(|view| view.host.clone());
    host.data = data.to_path_buf();
    host.folder = vault.to_path_buf();
    host.start = {
        let start = host.start.clone();
        Rc::new(move |kind, mut options| {
            options.folder = "/vault".into();
            start(kind, options)
        })
    };
    update(ui, |view, cx| view.set_host(host, cx));
}

fn paste_picture(ui: &mut Ui<'_>, format: gpui::ImageFormat, bytes: Vec<u8>) {
    ui.focus_input();
    ui.cx.update(|_, app| {
        app.write_to_clipboard(gpui::ClipboardItem::new_image(&gpui::Image::from_bytes(format, bytes)))
    });
    ui.keys("secondary-v");
    ui.paint();
}

#[gpui::test]
fn a_pasted_picture_is_saved_and_goes_along(cx: &mut TestAppContext) {
    let data = tempfile::tempdir().expect("dir");
    let mut ui = open(cx);
    with_folders(&mut ui, data.path(), data.path());
    let png = picture_bytes(2, 2, image::ImageFormat::Png);
    paste_picture(&mut ui, gpui::ImageFormat::Png, png.clone());
    let chips = ui.read(|view| view.chips());
    let [Attached::Image(path)] = chips.as_slice() else { panic!("{chips:?}") };
    assert!(path.starts_with(data.path().join("pictures")));
    assert_eq!(std::fs::read(path).expect("written"), png, "a small PNG goes as it is");
    ui.paint();
    assert!(shown(&mut ui, "agent-chip-0"));
    assert!(shown(&mut ui, "agent-chip-picture-0"), "the picture itself, not a chip with its name");
    assert!(shown(&mut ui, "agent-chip-remove-0"), "with its cross");
    ui.type_text("What is it?");
    ui.keys("enter");
    assert_eq!(ui.user_texts(), ["What is it?"]);
    assert_eq!(ui.read(|view| view.conversation.turns[0].images.clone()), std::slice::from_ref(path));
    assert!(shown(&mut ui, "agent-picture-0-0"), "the picture under the bubble");
    assert!(ui.read(|view| view.chips().is_empty()));
    // A queued message keeps its picture and cannot be sent into the running turn.
    paste_picture(&mut ui, gpui::ImageFormat::Gif, picture_bytes(1, 1, image::ImageFormat::Gif));
    ui.type_text("And this?");
    ui.keys("enter");
    assert_eq!(ui.read(|view| view.conversation.queue[0].attached.len()), 1);
    assert!(!shown(&mut ui, "agent-steer-0"));
    assert!(shown(&mut ui, "agent-queued-picture-0-0"), "the picture of the waiting message");
    ui.push(Event::TurnEnded(TurnEnd::Done));
    assert_eq!(ui.read(|view| view.conversation.turns[1].images.len()), 1);
    assert_eq!(ui.user_texts(), ["What is it?", "And this?"]);
}

#[gpui::test]
fn a_picture_that_is_too_large_or_of_another_kind_gives_a_sentence(cx: &mut TestAppContext) {
    let data = tempfile::tempdir().expect("dir");
    let mut ui = open(cx);
    with_folders(&mut ui, data.path(), data.path());
    paste_picture(&mut ui, gpui::ImageFormat::Png, vec![0; 5 * 1024 * 1024 + 1]);
    assert!(ui.read(|view| view.chips().is_empty()));
    assert!(shown(&mut ui, "agent-attach-notice"));
    assert_eq!(notice(&mut ui), "Pasted image.png could not be read as a picture", "it names the file");
    paste_picture(&mut ui, gpui::ImageFormat::Bmp, vec![1]);
    assert!(ui.read(|view| view.chips().is_empty()));
    assert!(!data.path().join("pictures").exists(), "nothing was written");
}

#[gpui::test]
fn dropped_pictures_notes_and_folders_go_along(cx: &mut TestAppContext) {
    let vault = tempfile::tempdir().expect("dir");
    let outside = tempfile::tempdir().expect("dir");
    std::fs::create_dir(vault.path().join("Drafts")).expect("dir");
    std::fs::write(vault.path().join("Drafts/One.md"), "one").expect("write");
    std::fs::write(outside.path().join("photo.JPG"), picture_bytes(3, 2, image::ImageFormat::Jpeg)).expect("write");
    std::fs::write(outside.path().join("large.png"), vec![0; 5 * 1024 * 1024 + 1]).expect("write");
    std::fs::write(outside.path().join("other.txt"), "x").expect("write");
    let mut ui = open(cx);
    with_folders(&mut ui, outside.path(), vault.path());
    let paths = vec![
        outside.path().join("photo.JPG"),
        vault.path().join("Drafts/One.md"),
        vault.path().join("Drafts"),
        outside.path().join("large.png"),
        outside.path().join("other.txt"),
    ];
    // The input tells of a drop as the editor does.
    let input = ui.read(|view| view.input.clone());
    ui.cx.update(|_, app| input.update(app, |_, cx| cx.emit(olivin_editor::EditorEvent::Dropped(paths))));
    ui.paint();
    assert_eq!(
        ui.read(|view| view.chips()),
        [
            Attached::Image(outside.path().join("photo.JPG")),
            Attached::Note(VaultPath::new("Drafts/One.md").expect("path")),
            Attached::Folder(VaultPath::new("Drafts").expect("path")),
        ]
    );
    assert!(shown(&mut ui, "agent-attach-notice"), "the large picture and the other file give a sentence");
    let sentence = notice(&mut ui);
    assert!(sentence.contains("large.png") && sentence.contains("other.txt"), "{sentence}");
    ui.click("agent-chip-remove-0");
    assert_eq!(ui.read(|view| view.chips().len()), 2, "a chip of a drop is taken away");
}

#[test]
fn the_level_of_thinking_goes_first_when_the_row_gets_narrow() {
    let menus = [91., 183., 96.];
    assert_eq!(super::row_layout(700., menus, 33., true), (super::RowForm::Full, true, true));
    // Room for the names, not for the level as well.
    assert_eq!(super::row_layout(510., menus, 80., true), (super::RowForm::Full, true, false));
    assert!(!super::row_layout(240., menus, 33., true).2);
    assert_eq!(super::row_layout(700., menus, 0., true), (super::RowForm::Full, true, false), "no level chosen");
}

#[gpui::test]
fn the_process_starts_once_when_the_user_begins_to_write(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    assert_eq!(ui.script.starts.get(), 0);
    ui.focus_input();
    ui.type_text("/");
    assert_eq!(ui.script.starts.get(), 1);
    assert!(ui.lines().iter().all(|line| line["type"] != "user"), "no message goes out");
    ui.push(Event::Efforts(vec!["low".into(), "high".into()]));
    ui.push(Event::Commands(vec![olivin_agents::Command { name: "review".into(), description: "Reviews".into() }]));
    assert!(shown(&mut ui, "agent-command-0"), "the commands stand there before the first message");
    // It ends at once: the next keys do not start it again, the message does.
    ui.push(Event::Exited { message: None });
    ui.type_text("rev");
    assert_eq!(ui.script.starts.get(), 1);
    ui.keys("escape enter");
    assert_eq!(ui.script.starts.get(), 2);
}

#[gpui::test]
fn another_agent_ends_the_process_that_waited(cx: &mut TestAppContext) {
    let mut ui = open(cx);
    let mut host = ui.read(|view| view.host.clone());
    host.agents = vec![(AgentKind::ClaudeCode, "/bin/claude".into()), (AgentKind::Codex, "/bin/codex".into())];
    update(&mut ui, |view, cx| view.set_host(host, cx));
    ui.focus_input();
    ui.type_text("a");
    ui.push(Event::Started { session: "s".into() });
    let view = ui.view.clone();
    ui.cx.update(|_, app| view.update(app, |view, cx| view.set_agent(AgentKind::Codex, cx)));
    assert!(ui.read(|view| view.session.is_none() && view.conversation.session.is_none()));
    ui.type_text("b");
    assert_eq!(ui.script.starts.get(), 2);
}

#[gpui::test]
fn a_stop_while_a_picture_is_read_ends_the_turn_and_sends_nothing(cx: &mut TestAppContext) {
    let data = tempfile::tempdir().expect("dir");
    let mut ui = open(cx);
    with_folders(&mut ui, data.path(), data.path());
    paste_picture(&mut ui, gpui::ImageFormat::Png, picture_bytes(1, 1, image::ImageFormat::Png));
    let view = ui.view.clone();
    ui.cx.update(|_, app| {
        view.update(app, |view, cx| {
            let text = view.conversation.ask("Look".into(), view.chips()).expect("no turn runs");
            view.transmit(text, cx);
            view.stop(cx);
        })
    });
    ui.paint();
    assert_eq!(ui.read(|view| view.conversation.turns[0].end.clone()), Some(TurnEnd::Stopped));
    assert!(ui.user_texts().is_empty());
}

/// A black picture of `width` × `height` in `format`.
fn picture_bytes(width: u32, height: u32, format: image::ImageFormat) -> Vec<u8> {
    let mut bytes = Vec::new();
    image::DynamicImage::new_rgba8(width, height)
        .write_to(&mut std::io::Cursor::new(&mut bytes), format)
        .or_else(|_| {
            bytes.clear();
            image::DynamicImage::new_rgb8(width, height).write_to(&mut std::io::Cursor::new(&mut bytes), format)
        })
        .expect("encode");
    bytes
}

fn notice(ui: &mut Ui<'_>) -> String {
    ui.read(|view| view.notice.clone()).unwrap_or_default()
}

/// Files from outside dropped at the middle of `key`. The paths of a real drop cannot be made in a test: they are
/// given to the view as its drag move would.
fn drop_on(ui: &mut Ui<'_>, key: &str, paths: Vec<std::path::PathBuf>) {
    let at = bounds(ui, key).center();
    update(ui, |view, _| view.dragged = Some(paths));
    ui.cx.simulate_event(gpui::FileDropEvent::Entered { position: at, paths: gpui::ExternalPaths::default() });
    ui.paint();
    assert!(shown(ui, "agent-drop-hint"), "while files are over the view: Drop to attach");
    ui.cx.simulate_event(gpui::FileDropEvent::Submit { position: at });
    ui.paint();
    ui.paint();
}

#[gpui::test]
fn a_pasted_tiff_goes_as_png(cx: &mut TestAppContext) {
    let data = tempfile::tempdir().expect("dir");
    let mut ui = open(cx);
    with_folders(&mut ui, data.path(), data.path());
    paste_picture(&mut ui, gpui::ImageFormat::Tiff, picture_bytes(4, 3, image::ImageFormat::Tiff));
    let chips = ui.read(|view| view.chips());
    let [Attached::Image(path)] = chips.as_slice() else { panic!("{chips:?} {:?}", notice(&mut ui)) };
    assert!(path.starts_with(data.path().join("pictures")));
    assert_eq!(path.extension().and_then(|ext| ext.to_str()), Some("png"));
    assert_eq!(image::image_dimensions(path).expect("a picture"), (4, 3));
}

#[gpui::test]
fn files_dropped_on_the_list_and_on_the_input_go_along(cx: &mut TestAppContext) {
    let vault = tempfile::tempdir().expect("dir");
    let data = tempfile::tempdir().expect("dir");
    std::fs::write(vault.path().join("One.md"), "one").expect("write");
    std::fs::write(vault.path().join("photo.png"), picture_bytes(2, 2, image::ImageFormat::Png)).expect("write");
    let mut ui = open(cx);
    with_folders(&mut ui, data.path(), vault.path());
    ui.send("Hi");
    drop_on(&mut ui, "agent-message-0", vec![vault.path().join("photo.png")]);
    assert_eq!(ui.read(|view| view.chips()), [Attached::Image(vault.path().join("photo.png"))], "dropped on the list");
    assert!(ui.read(|view| view.dragged.is_none()), "the drag ended");
    drop_on(&mut ui, "agent-input-box", vec![vault.path().join("One.md")]);
    assert_eq!(ui.read(|view| view.chips().len()), 2, "dropped on the input: {:?}", ui.read(|view| view.chips()));
    // A press without a drag takes nothing.
    ui.click("agent-message-0");
    assert_eq!(ui.read(|view| view.chips().len()), 2);
}

#[test]
fn a_picture_file_of_more_than_200_megabytes_goes_along() {
    let data = tempfile::tempdir().expect("dir");
    let file = data.path().join("large.png");
    std::fs::write(&file, picture_bytes(3000, 30, image::ImageFormat::Png)).expect("write");
    // What follows the end of the picture is no part of it.
    std::fs::OpenOptions::new().write(true).open(&file).and_then(|f| f.set_len(201 * 1024 * 1024)).expect("size");
    let Attached::Image(sent) = super::dropped(&file, data.path(), data.path()).expect("goes along") else {
        panic!("a picture")
    };
    assert_eq!(image::image_dimensions(sent).expect("a picture"), (2000, 20));
}

#[test]
fn the_label_of_a_step_has_its_whole_first_line() {
    let places = super::Places::new(std::path::Path::new("/vault"));
    let command = format!("cargo test {} --lib", "-p olivin-editor ".repeat(20));
    let step = olivin_agents::StepKind::Run(format!("{command}\nsecond line"));
    assert_eq!(super::step_label(&step, &places, false), format!("Run {command}"));
}

#[gpui::test]
fn the_button_add_takes_pictures_notes_and_folders_and_makes_them_fit(cx: &mut TestAppContext) {
    let vault = tempfile::tempdir().expect("dir");
    let data = tempfile::tempdir().expect("dir");
    let outside = tempfile::tempdir().expect("dir");
    std::fs::create_dir(vault.path().join("Drafts")).expect("dir");
    std::fs::write(vault.path().join("Drafts/One.md"), "one").expect("write");
    std::fs::write(outside.path().join("wide.png"), picture_bytes(3000, 30, image::ImageFormat::Png)).expect("write");
    std::fs::write(outside.path().join("broken.png"), "no picture").expect("write");
    std::fs::write(outside.path().join("logo.svg"), "<svg/>").expect("write");
    let mut ui = open(cx);
    with_folders(&mut ui, data.path(), vault.path());
    let paths = vec![
        outside.path().join("wide.png"),
        vault.path().join("Drafts/One.md"),
        vault.path().join("Drafts"),
        outside.path().join("broken.png"),
        outside.path().join("logo.svg"),
    ];
    update(&mut ui, move |view, _| view.pick = Rc::new(move |_| gpui::Task::ready(paths.clone())));
    ui.click("agent-add");
    ui.paint();
    let chips = ui.read(|view| view.chips());
    let [Attached::Image(wide), Attached::Note(_), Attached::Folder(_)] = chips.as_slice() else { panic!("{chips:?}") };
    assert!(wide.starts_with(data.path().join("pictures")), "made smaller below the data folder: {wide:?}");
    assert_eq!(image::image_dimensions(wide).expect("a picture"), (2000, 20));
    let sentence = notice(&mut ui);
    assert!(sentence.contains("broken.png could not be read"), "{sentence}");
    assert!(sentence.contains("logo.svg is an SVG"), "{sentence}");
}

#[gpui::test]
fn a_step_shows_its_pictures_folded_and_not(cx: &mut TestAppContext) {
    let data = tempfile::tempdir().expect("dir");
    let shot = data.path().join("shot.png");
    std::fs::write(&shot, picture_bytes(30, 20, image::ImageFormat::Png)).expect("write");
    let mut ui = open(cx);
    ui.send("Look");
    ui.push(Event::Step { id: "s1".into(), step: olivin_agents::StepKind::Other("screenshot".into()) });
    ui.push(Event::Picture { id: "s1".into(), picture: olivin_agents::Picture::File(shot.clone()) });
    ui.paint();
    assert!(shown(&mut ui, "agent-step-picture-0-0-0"), "under the step of the running turn");
    let step = bounds(&mut ui, "agent-step-0-0");
    let picture = bounds(&mut ui, "agent-step-picture-0-0-0");
    assert!(picture.top() >= step.bottom() && picture.size.height <= px(122.), "{step:?} {picture:?}");
    ui.push(Event::TurnEnded(TurnEnd::Done));
    ui.paint();
    assert!(ui.read(|view| !view.open_steps.contains(&0)), "the steps are folded");
    // gpui keeps the bounds of elements that are gone: the picture stands right under the head now.
    let head = bounds(&mut ui, "agent-card-head-0");
    let picture = bounds(&mut ui, "agent-step-picture-0-0-0");
    assert!(picture.top() >= head.bottom() && picture.top() <= head.bottom() + px(8.), "{head:?} {picture:?}");
    ui.click("agent-card-head-0");
    let step = bounds(&mut ui, "agent-step-0-0");
    let picture = bounds(&mut ui, "agent-step-picture-0-0-0");
    assert!(picture.top() >= step.bottom(), "open again: under its step {step:?} {picture:?}");
}

#[gpui::test]
fn an_answer_draws_only_the_pictures_it_may_show(cx: &mut TestAppContext) {
    let vault = tempfile::tempdir().expect("dir");
    let data = tempfile::tempdir().expect("dir");
    let outside = tempfile::tempdir().expect("dir");
    std::fs::create_dir(vault.path().join("pics")).expect("dir");
    std::fs::write(vault.path().join("pics/tall.png"), picture_bytes(40, 300, image::ImageFormat::Png)).expect("write");
    std::fs::create_dir(data.path().join("pictures")).expect("dir");
    let made = data.path().join("pictures/made.png");
    std::fs::write(&made, picture_bytes(2, 2, image::ImageFormat::Png)).expect("write");
    let other = outside.path().join("other.png");
    std::fs::write(&other, picture_bytes(2, 2, image::ImageFormat::Png)).expect("write");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&other, vault.path().join("link.png")).expect("link");
    // Without the link (Windows) it is a file that is not there: refused as well. A `\` would be an escape in Markdown.
    let slashes = |path: &std::path::Path| path.display().to_string().replace('\\', "/");
    let lines = [
        "![](pics/tall.png)".to_owned(),
        format!("![]({})", slashes(&made)),
        format!("![]({})", slashes(&other)),
        "![](https://example.com/web.png)".to_owned(),
        "![](link.png)".to_owned(),
    ];
    let mut ui = open(cx);
    with_folders(&mut ui, data.path(), vault.path());
    ui.send("Show");
    ui.push(Event::Text(lines.join("\n\n")));
    let reader = ui.read(|view| view.readers.first().cloned().flatten()).expect("a reader");
    let links = ui.cx.update(|_, app| reader.read(app).embeds());
    assert_eq!(links.len(), lines.len() - 1, "the editor asks for every embed but the one of the web");
    let answered: Vec<String> = ui
        .cx
        .read(|app| ui.view.read(app).answer_embeds(links, app))
        .into_iter()
        .map(|(link, _)| link.target)
        .collect();
    assert_eq!(answered, ["pics/tall.png".to_owned(), slashes(&made)]);
    // The answer has the height of its picture once it is loaded.
    for _ in 0..4 {
        ui.paint();
    }
    let answer = bounds(&mut ui, "agent-reader-0");
    assert!(answer.size.height >= px(300.), "{answer:?}");

    // A click on it shows it large.
    ui.cx.simulate_click(answer.origin + gpui::point(px(10.), px(40.)), gpui::Modifiers::none());
    assert_eq!(ui.read(|view| view.large.clone()), Some(vault.path().join("pics/tall.png")));
}

#[gpui::test]
fn an_answer_finds_a_picture_by_its_name_alone(cx: &mut TestAppContext) {
    let vault = tempfile::tempdir().expect("dir");
    std::fs::create_dir(vault.path().join("pics")).expect("dir");
    let plot = vault.path().join("pics/plot.png");
    std::fs::write(&plot, picture_bytes(4, 4, image::ImageFormat::Png)).expect("write");
    let mut ui = open(cx);
    with_folders(&mut ui, vault.path(), vault.path());
    let found = plot.clone();
    ui.view.update(ui.cx, |view, _| {
        view.host.find = Rc::new(move |name, _| (name == "plot.png").then(|| found.clone()));
    });
    ui.send("Show");
    ui.push(Event::Text("![[plot.png]] ![[gone.png]]".into()));
    let reader = ui.read(|view| view.readers.first().cloned().flatten()).expect("a reader");
    let links = ui.cx.read(|app| reader.read(app).embeds());
    let answered = ui.cx.read(|app| ui.view.read(app).answer_embeds(links, app));
    assert!(matches!(answered.as_slice(), [(_, olivin_editor::Embed::Image(file))] if *file == plot));
}

#[gpui::test]
fn a_picture_is_shown_large_and_closed_by_escape_and_by_a_click(cx: &mut TestAppContext) {
    let data = tempfile::tempdir().expect("dir");
    let mut ui = open(cx);
    with_folders(&mut ui, data.path(), data.path());
    paste_picture(&mut ui, gpui::ImageFormat::Png, picture_bytes(20, 10, image::ImageFormat::Png));
    ui.send("This");
    ui.paint();
    ui.click("agent-picture-0-0");
    assert!(shown(&mut ui, "agent-large"));
    let large = bounds(&mut ui, "agent-large");
    assert!(large.size.width >= px(439.) && large.size.height >= px(799.), "over the whole view: {large:?}");
    ui.keys("escape");
    assert!(ui.read(|view| view.large.is_none()), "Escape closes it");
    assert!(ui.read(|view| view.conversation.running()), "and stops no turn");
    ui.click("agent-picture-0-0");
    assert!(ui.read(|view| view.large.is_some()));
    ui.click("agent-large");
    assert!(ui.read(|view| view.large.is_none()), "a click closes it");
    ui.click("agent-picture-0-0");
    ui.click("agent-large-close");
    assert!(ui.read(|view| view.large.is_none()));
}
