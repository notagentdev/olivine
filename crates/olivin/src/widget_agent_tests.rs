//! Headless tests of widgets and the agent window: asking for a widget, showing the one a turn made. Sessions are scripted.

use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;

use async_channel::{Receiver, Sender};
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext, px, size};
use olivin_agents::{Change, Event, Session, StepKind, TurnEnd};
use serde_json::{Value, json};

use super::super::panels::PanelKind;
use super::super::{TabKind, Target, Workspace};
use super::NO_AGENT;
use crate::root::Launch;
use crate::ui_tests::{Fixture, active_path, opening, repaint, start, status, titles, workspace};

/// What the scripted sessions saw.
#[derive(Default)]
pub(crate) struct Script {
    lines: RefCell<Option<Receiver<String>>>,
    events: RefCell<Option<Sender<Event>>>,
    pub(crate) starts: Cell<usize>,
}

impl Script {
    /// The messages the window wrote to the agent so far.
    pub(crate) fn written(&self) -> Vec<String> {
        let lines = self.lines.borrow();
        let Some(lines) = lines.as_ref() else { return Vec::new() };
        std::iter::from_fn(|| lines.try_recv().ok()).collect()
    }

    pub(crate) fn send(&self, event: Event) {
        self.events.borrow().as_ref().unwrap().try_send(event).unwrap();
    }
}

/// A window on the fixture's vault with `a.md` open, the agent settings `settings` and scripted sessions.
pub(crate) fn open<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    settings: Value,
) -> (Entity<Workspace>, &'a mut VisualTestContext, Rc<Script>) {
    let (root, cx) = start(cx, fixture, Launch { open: vec!["a.md".into()], ..opening(fixture) });
    let ws = workspace(cx, &root);
    let file = fixture.dir.path().join("settings.json");
    fs::write(&file, settings.to_string()).unwrap();
    let script = Rc::new(Script::default());
    let shared = script.clone();
    let history = fixture.dir.path().join("history");
    ws.update(cx, |ws, cx| {
        ws.set_agent_start_for_test(
            Rc::new(move |kind, _| {
                let (session, lines) = Session::script(kind);
                let (sender, events) = async_channel::unbounded();
                *shared.lines.borrow_mut() = Some(lines);
                *shared.events.borrow_mut() = Some(sender);
                shared.starts.set(shared.starts.get() + 1);
                Ok((session, events))
            }),
            Some(history),
        );
        ws.set_settings_file(file, cx);
    });
    cx.simulate_resize(size(px(1500.), px(900.)));
    repaint(cx);
    (ws, cx, script)
}

/// Claude Code is on.
pub(crate) fn on() -> Value {
    json!({"agent_window": {"claude-code": {"on": true, "program": ""}}})
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn ask(cx: &mut VisualTestContext, ws: &Entity<Workspace>, text: &str) {
    ws.update_in(cx, |ws, window, cx| ws.ask_agent(text, window, cx));
    repaint(cx);
}

/// The text of the message field of the first conversation, and where its caret is.
fn field(cx: &VisualTestContext, ws: &Entity<Workspace>) -> (String, usize) {
    cx.read(|app| {
        let input = ws.read(app).agent_views_for_test()[0].read(app).input().clone();
        (input.read(app).text().to_owned(), input.read(app).cursor())
    })
}

fn typing_goes_to_the_field(cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> bool {
    let input = cx.read(|app| ws.read(app).agent_views_for_test()[0].read(app).input().clone());
    cx.update(|window, app| input.focus_handle(app).is_focused(window))
}

/// The agent writes `Widgets/Trip.widget`: the file and the step that made it.
fn make_widget(fixture: &Fixture, script: &Script) {
    let path = fixture.root.join("Widgets").join("Trip.widget");
    fs::create_dir_all(fixture.root.join("Widgets")).unwrap();
    fs::write(&path, "<p>trip</p>").unwrap();
    let change = Change { path: path.clone(), before: None, after: Some("<p>trip</p>".into()) };
    script.send(Event::Step { id: "w".into(), step: StepKind::Edit(path) });
    script.send(Event::StepDone { id: "w".into(), ok: true, change: Some(change) });
}

fn widget_tabs(cx: &VisualTestContext, ws: &Entity<Workspace>) -> usize {
    cx.read(|app| {
        ws.read(app)
            .tabs
            .iter()
            .filter(|tab| matches!((&tab.kind, &tab.target), (TabKind::Widget(_), Target::File(_))))
            .count()
    })
}

fn close_widget_tabs(cx: &mut VisualTestContext, ws: &Entity<Workspace>) {
    ws.update_in(cx, |ws, window, cx| {
        while let Some(index) = ws.tabs.iter().position(|tab| matches!(tab.kind, TabKind::Widget(_))) {
            ws.close(index, window, cx);
        }
    });
    repaint(cx);
}

#[gpui::test]
fn ask_agent_puts_the_text_behind_what_is_written_and_sends_nothing(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    ask(cx, &ws, "Change this widget: ");
    assert!(cx.read(|app| ws.read(app).panel_shown(PanelKind::Agent)));
    let text = "Change this widget: ";
    assert_eq!(field(cx, &ws), (text.to_owned(), text.len()), "an empty field: just the text, the caret behind it");
    assert!(typing_goes_to_the_field(cx, &ws));

    cx.simulate_input("x");
    assert_eq!(field(cx, &ws).0, "Change this widget: x", "the keys are in the field");
    ask(cx, &ws, "More");
    let both = "Change this widget: x\nMore";
    assert_eq!(field(cx, &ws), (both.to_owned(), both.len()), "behind what is there, on a new line");
    assert!(script.written().is_empty(), "nothing is sent");
    assert!(cx.read(|app| ws.read(app).agent_views_for_test()[0].read(app).conversation().turns.is_empty()));
}

#[gpui::test]
fn ask_agent_without_a_ready_agent_says_so_and_does_nothing_else(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, _) = open(cx, &fixture, json!({}));
    ask(cx, &ws, "Change this widget: ");
    assert_eq!(status(cx, &ws).as_deref(), Some(NO_AGENT));
    assert!(cx.read(|app| ws.read(app).agent_views_for_test().is_empty()));
    assert!(cx.read(|app| ws.read(app).settings_view.is_none()), "no settings page: only the notice");
}

#[gpui::test]
fn a_widget_the_running_turn_made_is_shown_once_and_the_keys_stay(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    ask(cx, &ws, "Make a widget: ");
    cx.simulate_input("a trip");
    keys(cx, "enter");
    assert_eq!(script.starts.get(), 1);
    assert_eq!(widget_tabs(cx, &ws), 0);

    make_widget(&fixture, &script);
    repaint(cx);
    assert_eq!(widget_tabs(cx, &ws), 1, "shown while the turn runs");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Widgets/Trip.widget"), "in the focused group");
    assert!(typing_goes_to_the_field(cx, &ws), "the user's keys stay in the conversation");

    // The change comes again with the end of the turn: the user closed the tab, so it stays closed.
    close_widget_tabs(cx, &ws);
    script.send(Event::Text("Done".into()));
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(cx);
    assert_eq!(widget_tabs(cx, &ws), 0, "once per file and conversation");
    assert!(!titles(cx, &ws).contains(&"Trip".to_owned()));
}

#[gpui::test]
fn a_conversation_in_a_tab_shows_the_widget_at_the_right_and_stays_active(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    ask(cx, &ws, "Make a widget: ");
    keys(cx, "secondary-p");
    cx.simulate_input("Agent: Open conversation in a tab");
    repaint(cx);
    keys(cx, "enter");
    cx.simulate_input("a trip");
    keys(cx, "enter");
    assert_eq!(script.starts.get(), 1);

    make_widget(&fixture, &script);
    repaint(cx);
    assert_eq!(widget_tabs(cx, &ws), 1);
    let (conversation, widget, active) = cx.read(|app| {
        let ws = ws.read(app);
        let group = |wanted: fn(&TabKind) -> bool| ws.tabs.iter().find(|tab| wanted(&tab.kind)).map(|tab| tab.group);
        let active = ws.active.and_then(|index| ws.tabs.get(index)).map(|tab| matches!(tab.kind, TabKind::Agent(_)));
        (group(|kind| matches!(kind, TabKind::Agent(_))), group(|kind| matches!(kind, TabKind::Widget(_))), active)
    });
    assert!(conversation.is_some() && widget.is_some() && conversation != widget, "a group of its own, at the right");
    assert_eq!(active, Some(true), "the conversation is still the active tab");
    assert!(typing_goes_to_the_field(cx, &ws));
}
