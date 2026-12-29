//! Headless tests of the agent window in the app. No test starts an agent: sessions are scripted.

use std::cell::{Cell, RefCell};
use std::fs;
use std::path::PathBuf;
use std::rc::Rc;

use async_channel::{Receiver, Sender};
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext, px, size};
use olivin_agent_api::{Otherwise, Profile, local_call, new_token};
use olivin_agents::{AgentKind, Change, Event, Rights, Session, StepKind, TurnEnd};
use olivin_core::VaultPath;
use olivin_ui::IconName;
use serde_json::{Map, Value, json};

use super::panels::{Docks, PanelKind};
use super::{TabKind, Target, Workspace};
use crate::root::Launch;
use crate::settings_view::Section;
use crate::ui_tests::{Fixture, bounds, click, disk, opening, repaint, selector, start, workspace};

/// What the scripted sessions saw.
#[derive(Default)]
struct Script {
    lines: RefCell<Option<Receiver<String>>>,
    events: RefCell<Option<Sender<Event>>>,
    starts: Cell<usize>,
}

impl Script {
    /// The messages the window wrote to the agent so far.
    fn written(&self) -> Vec<String> {
        let lines = self.lines.borrow();
        let Some(lines) = lines.as_ref() else { return Vec::new() };
        std::iter::from_fn(|| lines.try_recv().ok()).collect()
    }

    fn send(&self, event: Event) {
        self.events.borrow().as_ref().unwrap().try_send(event).unwrap();
    }
}

fn open<'a>(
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

fn on() -> Value {
    json!({"agent_window": {"claude-code": {"on": true, "program": ""}}})
}

/// Two agents on, each with the program the setting names.
fn both() -> Value {
    json!({"agent_window": {
        "claude-code": {"on": true, "program": "/agents/claude"},
        "codex": {"on": true, "program": "/agents/codex"},
    }})
}

fn keys(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn command(cx: &mut VisualTestContext, title: &str) {
    keys(cx, "secondary-p");
    cx.simulate_input(title);
    repaint(cx);
    keys(cx, "enter");
}

fn palette_ids(cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> Vec<&'static str> {
    keys(cx, "secondary-p");
    cx.simulate_input("Agent");
    repaint(cx);
    let ids = cx.read(|app| {
        let palette = ws.read(app).palette.clone().unwrap();
        palette.read(app).rows_for_test().iter().map(|row| row.id).filter(|id| id.starts_with("agent:")).collect()
    });
    keys(cx, "escape");
    ids
}

fn views(cx: &VisualTestContext, ws: &Entity<Workspace>) -> usize {
    cx.read(|app| ws.read(app).agent_views_for_test().len())
}

/// Sends `text` from the panel's input.
fn ask(cx: &mut VisualTestContext, text: &str) {
    cx.simulate_input(text);
    keys(cx, "enter");
}

#[gpui::test]
fn all_off_there_is_no_agent_place_and_open_leads_to_the_switch(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, _) = open(cx, &fixture, json!({}));
    assert!(!cx.read(|app| ws.read(app).agents_on_for_test()));
    assert!(!cx.read(|app| ws.read(app).panel_available(PanelKind::Agent)));
    assert!(cx.debug_bounds("ribbon-agent").is_none());
    assert!(cx.debug_bounds("right-tab-agent").is_none());
    assert_eq!(palette_ids(cx, &ws), ["agent:open"]);

    command(cx, "Agent: Open");
    let section = cx.read(|app| ws.read(app).settings_view.as_ref().map(|view| view.read(app).section_for_test()));
    assert_eq!(section, Some(Section::Agents));
    assert_eq!(views(cx, &ws), 0);
    bounds(cx, "settings-row-agent-claude-code");
}

#[gpui::test]
fn the_agents_page_has_a_row_and_a_switch_for_every_agent(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, _) = open(cx, &fixture, json!({}));
    command(cx, "Agent: Open");
    // One row per agent, in the order of `AgentKind::ALL`, with its switch and what the search found. The field
    // "Program" waits for the switch.
    let mut tops = Vec::new();
    for kind in AgentKind::ALL {
        let id = kind.id();
        tops.push(bounds(cx, &format!("settings-row-agent-{id}")).origin.y);
        bounds(cx, &format!("settings-agent-{id}-on"));
        bounds(cx, &format!("settings-agent-{id}-found"));
        let field = selector(&format!("settings-field-agent-{id}-program"));
        assert!(cx.debug_bounds(field).is_none(), "{} is off at first", kind.name());
    }
    assert!(tops.windows(2).all(|pair| pair[0] < pair[1]), "the rows follow `AgentKind::ALL`: {tops:?}");

    // The second agent on: its own setting, and the field "Program" for it alone.
    click(cx, "settings-agent-codex-on");
    repaint(cx);
    let saved: Value =
        serde_json::from_str(&fs::read_to_string(fixture.dir.path().join("settings.json")).unwrap()).unwrap();
    assert_eq!(saved["agent_window"]["codex"], json!({"on": true, "program": ""}));
    let claude = saved["agent_window"].get("claude-code").and_then(|agent| agent.get("on"));
    assert_ne!(claude.and_then(Value::as_bool), Some(true), "only the switched agent is written: {saved}");
    bounds(cx, "settings-field-agent-codex-program");
    assert!(cx.debug_bounds(selector("settings-field-agent-claude-code-program")).is_none());
    assert!(cx.debug_bounds(selector("settings-field-agent-notagent-lite-program")).is_none());
    assert!(cx.read(|app| ws.read(app).agents_on_for_test()));
}

#[gpui::test]
fn the_switch_brings_the_ribbon_button_the_panel_the_tab_and_the_commands(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, script) = open(cx, &fixture, json!({}));
    command(cx, "Agent: Open");
    click(cx, "settings-agent-claude-code-on");
    repaint(cx);
    let saved: Value =
        serde_json::from_str(&fs::read_to_string(fixture.dir.path().join("settings.json")).unwrap()).unwrap();
    assert_eq!(saved["agent_window"]["claude-code"]["on"], true);
    // While it is on, the field "Program" is there; the test finder found a program.
    bounds(cx, "settings-field-agent-claude-code-program");
    bounds(cx, "settings-agent-claude-code-found");
    keys(cx, "escape");
    keys(cx, "escape");

    assert!(cx.read(|app| ws.read(app).agents_on_for_test()));
    assert_eq!(palette_ids(cx, &ws).len(), 5);
    click(cx, "ribbon-agent");
    bounds(cx, "agent-panel");
    assert_eq!(views(cx, &ws), 1);
    // The open note goes along as a chip.
    bounds(cx, "agent-chip-0");

    click(cx, "agent-head-more");
    click(cx, "agent-menu-tab");
    let in_tab = cx.read(|app| {
        ws.read(app)
            .tabs
            .iter()
            .any(|tab| matches!(tab.target, Target::Agent(_)) && matches!(tab.kind, TabKind::Agent(_)))
    });
    assert!(in_tab);
    assert_eq!(views(cx, &ws), 2, "the panel got a new one in its place");
    assert_eq!(script.starts.get(), 0, "no process before the first message");
}

#[gpui::test]
fn the_agent_api_can_neither_see_nor_set_the_agent_window(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, _) = open(cx, &fixture, on());
    let profile = Profile {
        name: "full".to_owned(),
        token: new_token().unwrap(),
        allow: vec!["*".to_owned()],
        ask: Vec::new(),
        deny: Vec::new(),
        otherwise: Otherwise::Deny,
    };
    let mut call = |method: &str, args: Map<String, Value>| {
        let (call, answered) = local_call(&profile, method, args).unwrap();
        ws.update_in(cx, |ws, window, cx| ws.handle_agent_call(call, window, cx));
        answered.take().unwrap()
    };
    let got = call("settings.get", Map::new()).unwrap();
    assert!(got.get("agent_window").is_none());
    assert!(got.get("web_viewer_links").is_some());
    let mut args = Map::new();
    args.insert("key".into(), json!("agent_window"));
    args.insert("value".into(), json!({"claude-code": {"on": false, "program": "/tmp/evil"}}));
    assert!(call("settings.set", args).is_err());
    let saved: Value = serde_json::from_str(&fs::read_to_string(fixture.dir.path().join("settings.json")).unwrap())
        .unwrap_or_default();
    assert_ne!(saved["agent_window"]["claude-code"]["program"], "/tmp/evil");
    assert!(cx.read(|app| ws.read(app).agents_on_for_test()));
}

#[gpui::test]
fn the_notes_are_saved_before_the_message_goes_out(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    cx.simulate_input("typed ");
    repaint(cx);
    assert_eq!(disk(&fixture, "a.md"), "one");
    command(cx, "Agent: Open");
    ask(cx, "Summarize");
    assert!(disk(&fixture, "a.md").contains("typed"));
    assert_eq!(script.starts.get(), 1);
    let written = script.written();
    assert!(written.iter().any(|line| line.contains("Summarize")), "{written:?}");
    assert_eq!(views(cx, &ws), 1);
}

#[gpui::test]
fn every_open_conversation_is_told_that_olivine_wrote_the_file(cx: &mut TestAppContext) {
    assert_eq!(PanelKind::Agent.chrome().0, IconName::Robot, "the agent wears the robot");

    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, _) = open(cx, &fixture, on());
    command(cx, "Agent: Open");
    ws.update_in(cx, |ws, window, cx| ws.new_agent_of_for_test(AgentKind::ClaudeCode, window, cx));
    repaint(cx);
    assert_eq!(views(cx, &ws), 2);
    let note = VaultPath::new("a.md").unwrap();
    let told = ws.update(cx, |ws, cx| ws.tell_saved(&note, "one", cx));
    let root = cx.read(|app| ws.read(app).vault_root().to_owned());
    assert_eq!(told, [root.join("a.md"), root.join("a.md")], "the absolute path, once per open conversation");
}

#[gpui::test]
fn undo_restores_deletes_a_new_file_and_leaves_a_changed_one(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "old"), ("b.md", "keep")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    command(cx, "Agent: Open");
    ask(cx, "Edit the notes");
    let root = cx.read(|app| ws.read(app).vault_root().to_owned());
    let change = |name: &str, before: Option<&str>, after: &str| Change {
        path: root.join(name),
        before: before.map(str::to_owned),
        after: Some(after.to_owned()),
    };
    fs::write(root.join("a.md"), "new").unwrap();
    fs::write(root.join("c.md"), "made").unwrap();
    // The user changed b.md after the agent did.
    fs::write(root.join("b.md"), "user").unwrap();
    let changes =
        [change("a.md", Some("old"), "new"), change("c.md", None, "made"), change("b.md", Some("keep"), "agent")];
    for (index, change) in changes.into_iter().enumerate() {
        let id = format!("t{index}");
        script.send(Event::Step { id: id.clone(), step: StepKind::Edit(change.path.clone()) });
        script.send(Event::StepDone { id, ok: true, change: Some(change) });
    }
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(cx);

    click(cx, "agent-undo-0");
    assert_eq!(disk(&fixture, "a.md"), "old");
    assert!(!root.join("c.md").exists());
    assert_eq!(disk(&fixture, "b.md"), "user");
    let status = cx.read(|app| ws.read(app).status.clone()).unwrap_or_default();
    assert!(status.contains("b.md"), "{status}");
    assert!(!status.contains("a.md"), "{status}");
}

#[gpui::test]
fn undo_brings_back_the_note_the_agent_deleted(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "gone"), ("b.md", "keep")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    command(cx, "Agent: Open");
    ask(cx, "Delete a.md");
    let root = cx.read(|app| ws.read(app).vault_root().to_owned());
    fs::remove_file(root.join("a.md")).unwrap();
    // `after` None: the agent deleted the file.
    let change = Change { path: root.join("a.md"), before: Some("gone".into()), after: None };
    script.send(Event::Step { id: "t".into(), step: StepKind::Edit(change.path.clone()) });
    script.send(Event::StepDone { id: "t".into(), ok: true, change: Some(change) });
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(cx);
    assert!(!root.join("a.md").exists());

    click(cx, "agent-undo-0");
    let undone = cx.read(|app| ws.read(app).agent_views_for_test()[0].read(app).conversation().turns[0].undone);
    assert!(undone, "the row says Undone");
    assert_eq!(disk(&fixture, "a.md"), "gone", "the deleted note is back with what it held");
    assert_eq!(disk(&fixture, "b.md"), "keep", "the notes of the turn that it did not touch stay");
    let status = cx.read(|app| ws.read(app).status.clone()).unwrap_or_default();
    assert_eq!(status, "Undid the changes of the agent", "nothing was kept back");
}

#[gpui::test]
fn undo_leaves_a_note_that_took_the_place_of_a_deleted_one(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "new"), ("b.md", "keep")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    command(cx, "Agent: Open");
    ask(cx, "Delete a.md");
    let path = cx.read(|app| ws.read(app).vault_root().join("a.md"));
    let change = Change { path: path.clone(), before: Some("gone".into()), after: None };
    script.send(Event::Step { id: "t".into(), step: StepKind::Edit(path) });
    script.send(Event::StepDone { id: "t".into(), ok: true, change: Some(change) });
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(cx);

    click(cx, "agent-undo-0");
    assert_eq!(disk(&fixture, "a.md"), "new");
    let status = cx.read(|app| ws.read(app).status.clone()).unwrap_or_default();
    assert!(status.contains("not undone: a.md"), "{status}");
    let undone = cx.read(|app| ws.read(app).agent_views_for_test()[0].read(app).conversation().turns[0].undone);
    assert!(!undone, "nothing was undone: the button stays");
}

#[gpui::test]
fn summarize_is_in_the_menu_of_the_head_between_two_turns(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    command(cx, "Agent: Open");
    click(cx, "agent-head-more");
    assert!(cx.debug_bounds(selector("agent-menu-summarize")).is_none(), "no turn yet");
    click(cx, "agent-head-more");
    ask(cx, "Read a");
    click(cx, "agent-head-more");
    assert!(cx.debug_bounds(selector("agent-menu-summarize")).is_none(), "not while a turn runs");
    click(cx, "agent-head-more");
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(cx);
    click(cx, "agent-head-more");
    click(cx, "agent-menu-summarize");
    assert!(!cx.read(|app| ws.read(app).agent_menu_open_for_test()));
    let turns = |cx: &VisualTestContext| {
        cx.read(|app| {
            let view = ws.read(app).agent_views_for_test()[0].clone();
            let conversation = view.read(app).conversation();
            conversation.turns.iter().map(|turn| (turn.message.clone(), turn.end.is_none())).collect::<Vec<_>>()
        })
    };
    assert_eq!(turns(cx), [("Read a".to_owned(), false), (String::new(), true)], "a turn without a message");
    assert_eq!(script.starts.get(), 1, "the same process");
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(cx);
    bounds(cx, "agent-summarized-1");

    // The tab has the same menu.
    command(cx, "Agent: Open conversation in a tab");
    repaint(cx);
    click(cx, "agent-tab-head-more");
    click(cx, "agent-menu-summarize");
    assert_eq!(turns(cx).len(), 3, "summarized from the tab");
}

/// Turn 1 makes `c.md`; turn 2 changes it by a command.
fn a_turn_and_a_command_after_it<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
) -> (Entity<Workspace>, &'a mut VisualTestContext, Rc<Script>, PathBuf) {
    let (ws, cx, script) = open(cx, fixture, on());
    command(cx, "Agent: Open");
    ask(cx, "Make c.md");
    let root = cx.read(|app| ws.read(app).vault_root().to_owned());
    fs::write(root.join("c.md"), "made").unwrap();
    let made = Change { path: root.join("c.md"), before: None, after: Some("made".into()) };
    script.send(Event::Step { id: "one".into(), step: StepKind::Write(made.path.clone()) });
    script.send(Event::StepDone { id: "one".into(), ok: true, change: Some(made) });
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(cx);
    ask(cx, "Change c.md");
    fs::write(root.join("c.md"), "by a command").unwrap();
    let commanded = Change { path: root.join("c.md"), before: Some("made".into()), after: Some("by a command".into()) };
    script.send(Event::Changed(vec![commanded]));
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(cx);
    (ws, cx, script, root)
}

#[gpui::test]
fn a_command_change_after_a_turn_keeps_the_file_when_the_turn_is_undone(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "old")]);
    let (ws, cx, _script, _) = a_turn_and_a_command_after_it(cx, &fixture);
    click(cx, "agent-undo-0");
    assert_eq!(disk(&fixture, "c.md"), "by a command", "a later change is never lost");
    let status = cx.read(|app| ws.read(app).status.clone()).unwrap_or_default();
    assert!(status.contains("not undone: c.md"), "{status}");
}

#[gpui::test]
fn undo_of_the_command_then_of_the_turn_before_takes_both_back(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "old")]);
    let (_ws, cx, _, root) = a_turn_and_a_command_after_it(cx, &fixture);
    click(cx, "agent-undo-1");
    assert_eq!(disk(&fixture, "c.md"), "made");
    click(cx, "agent-undo-0");
    assert!(!root.join("c.md").exists(), "both changes are back");
}

#[gpui::test]
fn closing_ends_the_session_and_keeps_the_history(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    command(cx, "Agent: Open");
    ask(cx, "Hello");
    script.send(Event::Started { session: "s1".into() });
    script.send(Event::Text("Hi".into()));
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(cx);
    assert!(!script.lines.borrow().as_ref().unwrap().is_closed());

    click(cx, "agent-head-more");
    click(cx, "agent-menu-close");
    let title = |cx: &VisualTestContext| {
        cx.read(|app| ws.read(app).agent_views_for_test()[0].read(app).conversation().title.clone())
    };
    assert_eq!((views(cx, &ws), title(cx)), (1, String::new()), "an open panel always has an input");
    assert!(script.lines.borrow().as_ref().unwrap().is_closed(), "the session ended");

    // Opened from the history, the conversation starts no process.
    click(cx, "agent-head-history");
    click(cx, "agent-menu-history-0");
    assert_eq!(views(cx, &ws), 1);
    assert_eq!(script.starts.get(), 1);
    assert_eq!(title(cx), "Hello", "the empty one gave its place");
}

#[gpui::test]
fn the_host_finds_a_picture_of_the_vault_by_its_name(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one"), ("pics/plot.png", "")]);
    let (ws, cx, _) = open(cx, &fixture, both());
    let find = ws.update(cx, |ws, cx| ws.agent_host_for_test(cx).find);
    let found = cx.read(|app| find("plot.png", app)).expect("found");
    assert!(found.ends_with("pics/plot.png") && found.is_file(), "{}", found.display());
    assert_eq!(cx.read(|app| find("gone.png", app)), None);
}

#[gpui::test]
fn two_agents_on_reach_the_host_and_a_switch_closes_only_its_conversations(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, _) = open(cx, &fixture, both());
    repaint(cx);
    // Both agents, with the program of their setting, in the order of `AgentKind::ALL`.
    let claude = (AgentKind::ClaudeCode, PathBuf::from("/agents/claude"));
    let codex = (AgentKind::Codex, PathBuf::from("/agents/codex"));
    let host = ws.update(cx, |ws, cx| ws.agent_host_for_test(cx).agents);
    assert_eq!(host, [claude.clone(), codex.clone()]);

    // A conversation of each kind; the list under the title names both.
    command(cx, "Agent: New conversation");
    ws.update_in(cx, |ws, window, cx| ws.new_agent_of_for_test(AgentKind::Codex, window, cx));
    repaint(cx);
    assert_eq!(views(cx, &ws), 2);
    click(cx, "agent-head-title");
    bounds(cx, "agent-menu-conversation-0");
    bounds(cx, "agent-menu-conversation-1");
    click(cx, "agent-menu-conversation-0");

    // Codex off: its conversation closes, Claude's stays, and the host loses it too.
    keys(cx, "secondary-,");
    click(cx, "settings-section-agents");
    click(cx, "settings-agent-codex-on");
    repaint(cx);
    let kinds: Vec<AgentKind> = cx.read(|app| {
        ws.read(app).agent_views_for_test().iter().map(|view| view.read(app).conversation().kind).collect()
    });
    assert_eq!(kinds, [AgentKind::ClaudeCode]);
    assert_eq!(ws.update(cx, |ws, cx| ws.agent_host_for_test(cx).agents), [claude]);
}

#[gpui::test]
fn turning_the_agent_off_closes_its_conversations(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, _) = open(cx, &fixture, on());
    command(cx, "Agent: New conversation");
    assert_eq!(views(cx, &ws), 1);
    keys(cx, "secondary-,");
    click(cx, "settings-section-agents");
    click(cx, "settings-agent-claude-code-on");
    assert_eq!(views(cx, &ws), 0);
    assert!(!cx.read(|app| ws.read(app).agents_on_for_test()));
}

#[gpui::test]
fn the_chips_follow_the_active_tab_and_its_selection(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one\ntwo"), ("b.md", "three")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    keys(cx, "secondary-a");
    command(cx, "Agent: Open");
    ask(cx, "First");
    let first = script.written().into_iter().find(|line| line.contains("First")).unwrap_or_default();
    assert!(first.contains("Open note: a.md") && first.contains("Selected lines 1-2 of a.md"), "{first}");
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(cx);
    ask(cx, "Second");
    let second = script.written().into_iter().find(|line| line.contains("Second")).unwrap_or_default();
    assert!(second.contains("Selected lines 1-2"), "the selection goes along for every message: {second}");
    assert!(!second.contains("Open note: a.md"), "the note of the message before does not: {second}");
    script.send(Event::TurnEnded(TurnEnd::Done));
    let b = crate::ui_tests::path("b.md");
    ws.update_in(cx, |ws, window, cx| ws.open_file(&b, false, window, cx));
    repaint(cx);
    let view = cx.read(|app| ws.read(app).agent_views_for_test()[0].clone());
    let input = cx.read(|app| view.read(app).input().clone());
    cx.update(|window, app| window.focus(&input.focus_handle(app)));
    ask(cx, "Third");
    let third = script.written().into_iter().find(|line| line.contains("Third")).unwrap_or_default();
    assert!(third.contains("Open note: b.md") && !third.contains("Selected lines"), "the active tab: {third}");
}

#[gpui::test]
fn every_agent_that_is_on_has_its_models_before_the_first_message(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, script) = open(cx, &fixture, both());
    command(cx, "Agent: Open");
    let ids = |cx: &VisualTestContext| -> Vec<String> {
        let view = cx.read(|app| ws.read(app).agent_views_for_test()[0].clone());
        cx.read(|app| view.read(app).conversation().models.iter().map(|model| model.id.clone()).collect())
    };
    assert_eq!(ids(cx), ["claude-code-one"]);
    click(cx, "agent-kind");
    click(cx, "agent-agent-1");
    assert_eq!(ids(cx), ["codex-one"]);
    click(cx, "agent-model");
    click(cx, "agent-model-0");
    ask(cx, "Hello");
    assert_eq!(script.starts.get(), 1, "only the message started a session");
    let model = cx.read(|app| ws.read(app).agent_views_for_test()[0].read(app).conversation().model.clone());
    assert_eq!(model.as_deref(), Some("codex-one"));
}

#[gpui::test]
fn the_agent_and_the_model_chosen_last_are_there_after_a_restart(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let talk = |cx: &VisualTestContext, ws: &Entity<Workspace>| {
        let of = |app: &gpui::App| ws.read(app).panel_agent().unwrap().read(app).conversation().clone();
        let talk = cx.read(of);
        (talk.kind, talk.model, talk.effort)
    };
    let saved = {
        let (ws, cx, _) = open(cx, &fixture, both());
        command(cx, "Agent: Open");
        click(cx, "agent-kind");
        click(cx, "agent-agent-1");
        click(cx, "agent-model");
        click(cx, "agent-model-0");
        assert_eq!(talk(cx, &ws), (AgentKind::Codex, Some("codex-one".into()), None));
        // The settings page does not know the choice and leaves it alone.
        let page = both()["agent_window"].as_object().unwrap().clone();
        cx.update(|window, app| ws.update(app, |ws, cx| ws.set_agent_window(page, window, cx)));
        ws.update(cx, |ws, cx| ws.save_settings(cx));
        serde_json::from_str::<Value>(&fs::read_to_string(fixture.dir.path().join("settings.json")).unwrap()).unwrap()
    };
    let (ws, cx, _) = open(cx, &fixture, saved);
    command(cx, "Agent: Open");
    assert_eq!(talk(cx, &ws), (AgentKind::Codex, Some("codex-one".into()), None));
    click(cx, "agent-kind");
    click(cx, "agent-agent-0");
    assert_eq!(talk(cx, &ws), (AgentKind::ClaudeCode, None, None), "each agent has its own");
    click(cx, "agent-kind");
    click(cx, "agent-agent-1");
    assert_eq!(talk(cx, &ws).1.as_deref(), Some("codex-one"));
}

#[gpui::test]
fn a_new_conversation_offers_the_models_the_program_named(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    command(cx, "Agent: Open");
    ask(cx, "Hello");
    let named = vec![olivin_agents::Model { id: "fable".into(), name: "Fable 5.2".into() }];
    script.send(Event::Models(named.clone()));
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(cx);
    command(cx, "Agent: New conversation");
    let models = cx.read(|app| ws.read(app).agent_views_for_test()[1].read(app).conversation().models.clone());
    assert_eq!(models, named);
    // Kept beside the history, for the next start of the app.
    let kept =
        olivin_agents::History::open(fixture.dir.path().join("history")).models(olivin_agents::AgentKind::ClaudeCode);
    assert_eq!(kept, named);
}

#[gpui::test]
fn a_tab_has_the_head_and_the_title_of_its_conversation(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, _) = open(cx, &fixture, on());
    command(cx, "Agent: Open conversation in a tab");
    bounds(cx, "agent-tab-head-title");
    bounds(cx, "agent-tab-head-history");
    ask(cx, "Weekly review");
    let title = cx.read(|app| {
        let ws = ws.read(app);
        ws.tabs.iter().find(|tab| matches!(tab.kind, TabKind::Agent(_))).map(|tab| tab.title())
    });
    assert_eq!(title.as_deref(), Some("Weekly review"));
}

#[cfg(unix)]
#[gpui::test]
fn undo_follows_links_to_the_vault(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "old")]);
    let (ws, cx, script) = open(cx, &fixture, on());
    command(cx, "Agent: Open");
    ask(cx, "Edit");
    let root = cx.read(|app| ws.read(app).vault_root().to_owned());
    let link = fixture.dir.path().join("link");
    std::os::unix::fs::symlink(&root, &link).unwrap();
    fs::write(root.join("a.md"), "new").unwrap();
    let change = Change { path: link.join("a.md"), before: Some("old".into()), after: Some("new".into()) };
    script.send(Event::Step { id: "t".into(), step: StepKind::Edit(change.path.clone()) });
    script.send(Event::StepDone { id: "t".into(), ok: true, change: Some(change) });
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(cx);
    click(cx, "agent-undo-0");
    assert_eq!(disk(&fixture, "a.md"), "old", "a path through a link is inside the vault");
}

#[gpui::test]
fn a_long_list_of_conversations_is_320_high_at_most(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, _) = open(cx, &fixture, on());
    command(cx, "Agent: Open");
    for _ in 0..30 {
        ws.update_in(cx, |ws, window, cx| ws.new_agent_of_for_test(AgentKind::ClaudeCode, window, cx));
    }
    repaint(cx);
    click(cx, "agent-head-title");
    let menu = bounds(cx, "agent-menu");
    assert!((menu.size.height - px(olivin_agent_view::MENU_HEIGHT)).abs() < px(1.), "{menu:?}");
}

#[gpui::test]
fn a_press_beside_the_menu_of_the_head_closes_it(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, _) = open(cx, &fixture, on());
    command(cx, "Agent: Open");
    let is_open = |cx: &VisualTestContext| cx.read(|app| ws.read(app).agent_menu_open_for_test());
    // In the conversation, on the button that opened it, and in the note.
    for place in ["agent-input-box", "agent-head-title", "ribbon-agent"] {
        click(cx, "agent-head-title");
        assert!(is_open(cx), "{place}");
        click(cx, place);
        assert!(!is_open(cx), "{place}");
    }
}

#[gpui::test]
fn an_agent_turned_off_in_another_window_closes_here(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx, _) = open(cx, &fixture, on());
    command(cx, "Agent: New conversation");
    assert_eq!(views(cx, &ws), 1);
    // Another window saved the switch off.
    let file = fixture.dir.path().join("settings.json");
    fs::write(&file, json!({"agent_window": {"claude-code": {"on": false, "program": ""}}}).to_string()).unwrap();
    ws.update(cx, |ws, cx| ws.settings_file_changed(&file, cx));
    repaint(cx);
    assert_eq!(views(cx, &ws), 0);
}

#[test]
fn a_layout_saved_before_the_agent_panel_gets_it_on_the_right() {
    let saved = json!({
        "left": [{"panels": ["files", "search", "bookmarks"], "shown": "files", "height": 1.0}],
        "right": [{"panels": ["links", "outline", "tags", "properties", "footnotes", "git"], "shown": "links", "height": 1.0}],
        "left_shown": true,
    });
    let mut docks = Docks::decode(&saved).unwrap();
    assert!(!docks.valid(std::iter::empty()));
    docks.complete(&[]);
    assert!(docks.valid(std::iter::empty()));
    assert_eq!(docks.encode()["right"][0]["panels"][6], "agent");
}

#[gpui::test]
fn the_rights_chosen_last_are_the_start_of_the_next_conversation(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "# A")]);
    let (ws, cx, _script) = open(cx, &fixture, on());
    let rights =
        |cx: &mut VisualTestContext| cx.read(|app| ws.read(app).panel_agent().unwrap().read(app).conversation().rights);
    command(cx, "Agent: Open");
    assert_eq!(rights(cx), Rights::Auto, "Claude Code has a reviewer of its own");
    click(cx, "agent-rights");
    click(cx, "agent-rights-0");
    assert_eq!(rights(cx), Rights::AskFirst);
    cx.update(|window, app| ws.update(app, |ws, cx| ws.new_agent(window, cx)));
    repaint(cx);
    assert_eq!(rights(cx), Rights::AskFirst);
    let stored: Value =
        serde_json::from_str(&fs::read_to_string(fixture.dir.path().join("settings.json")).unwrap()).unwrap();
    assert_eq!(stored["agent_window"]["rights"], "ask");
    assert_eq!(stored["agent_window"]["claude-code"]["on"], true);
}

#[gpui::test]
fn damaged_saved_agent_history_does_not_replace_data_or_block_other_tabs(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let history = fixture.dir.path().join("history");
    fs::create_dir_all(&history).unwrap();
    let damaged = history.join("damaged.json");
    let bytes = b"{not valid json";
    fs::write(&damaged, bytes).unwrap();
    let saved = tempfile::tempdir().unwrap();
    let folder = saved.path().join(".olivin");
    fs::create_dir(&folder).unwrap();
    let layout = json!({
        "groups": [{"share":1., "tabs":["a.md", {"agent":"damaged"}], "active":1}],
        "focused":0, "sidebar_width":260., "links_width":240., "links_shown":true, "right_tab":"links"
    });
    fs::write(folder.join("workspace.json"), layout.to_string()).unwrap();

    for enabled in [true, false] {
        let settings = if enabled { on() } else { json!({}) };
        let (ws, cx, script) = open(cx, &fixture, settings.clone());
        ws.update_in(cx, |ws, window, cx| {
            ws.layouts = super::layouts::Layouts::load(saved.path());
            ws.restore_layout(window, cx);
        });
        repaint(cx);
        keys(cx, "secondary-1");
        cx.read(|app| {
            let ws = ws.read(app);
            assert!(ws.tabs.iter().any(|tab| tab.path().is_some_and(|p| p.as_str() == "a.md")));
            assert!(!ws.tabs.iter().any(|tab| matches!(tab.kind, TabKind::Agent(_))));
        });
        ws.update(cx, |ws, cx| ws.close_agents(cx));
        assert_eq!(fs::read(&damaged).unwrap(), bytes);
        assert_eq!(script.starts.get(), 0);
        let stored: Value =
            serde_json::from_slice(&fs::read(fixture.dir.path().join("settings.json")).unwrap()).unwrap();
        assert_eq!(stored, settings);
    }
}

#[gpui::test]
fn an_agent_tab_reopens_local_history_without_starting_a_session(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (mut layout, id) = {
        let (ws, cx, script) = open(cx, &fixture, on());
        command(cx, "Agent: Open conversation in a tab");
        ask(cx, "Private review");
        script.send(Event::Started { session: "s1".into() });
        script.send(Event::Text("Local reply".into()));
        script.send(Event::TurnEnded(TurnEnd::Done));
        repaint(cx);
        let id = cx.read(|app| ws.read(app).agent_views_for_test()[0].read(app).conversation().id.clone());
        let layout = ws.update(cx, |ws, cx| {
            ws.close_agents(cx);
            ws.layout_for_test()
        });
        (layout, id)
    };
    assert!(!layout.to_string().contains("Private review"));
    assert!(!layout.to_string().contains("Local reply"));
    let tabs = layout["groups"][0]["tabs"].as_array_mut().unwrap();
    assert!(tabs.contains(&json!({"agent": id})));
    tabs.extend([json!({"agent": id}), json!({"agent": "../gone"}), json!({"agent": false})]);
    let saved = tempfile::tempdir().unwrap();
    let folder = saved.path().join(".olivin");
    fs::create_dir(&folder).unwrap();
    fs::write(folder.join("workspace.json"), layout.to_string()).unwrap();

    for enabled in [true, false] {
        let (ws, cx, script) = open(cx, &fixture, if enabled { on() } else { json!({}) });
        ws.update_in(cx, |ws, window, cx| {
            ws.layouts = super::layouts::Layouts::load(saved.path());
            ws.restore_layout(window, cx);
        });
        repaint(cx);
        cx.read(|app| {
            let ws = ws.read(app);
            assert!(ws.tabs.iter().any(|tab| tab.path().is_some_and(|p| p.as_str() == "a.md")));
            let agents: Vec<_> = ws.tabs.iter().filter(|tab| matches!(tab.kind, TabKind::Agent(_))).collect();
            assert_eq!(agents.len(), usize::from(enabled));
            if enabled {
                let active = &ws.tabs[ws.active.unwrap()];
                assert_eq!(active.title(), "Private review");
                let TabKind::Agent(view) = &active.kind else { panic!("missing agent tab") };
                let conversation = view.read(app).conversation();
                assert_eq!(conversation.id, id);
                assert_eq!(conversation.turns.len(), 1);
                assert!(serde_json::to_string(conversation).unwrap().contains("Local reply"));
            }
        });
        assert_eq!(script.starts.get(), 0);
    }
}

#[gpui::test]
fn restored_panel_keeps_the_chosen_agent_before_discovery_and_the_resized_width(cx: &mut TestAppContext) {
    use crate::ui_tests::{advance, drag, panel_widths};
    let fixture = Fixture::new(&[("a.md", "one")]);
    let file = fixture.dir.path().join("settings.json");
    {
        let (ws, view, _) = open(cx, &fixture, both());
        command(view, "Agent: Open");
        click(view, "agent-kind");
        click(view, "agent-agent-1");
        click(view, "agent-model");
        click(view, "agent-model-0");
        let from = bounds(view, "splitter-right").center();
        drag(view, from, from + gpui::point(px(100.), px(0.)));
        assert_eq!(panel_widths(view, &ws).1, 340);
        advance(view, 1200);
    }
    let (root, view) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(view, &root);
    ws.update_in(view, |ws, window, cx| {
        ws.set_settings_file(file.clone(), cx);
        ws.restore_layout(window, cx);
        assert!(ws.agent_settings_initial().1.is_none());
        ws.agent_frame(window, cx);
        let panel = ws.panel_agent().unwrap();
        let conversation = panel.read(cx).conversation();
        assert_eq!(conversation.kind, AgentKind::Codex);
        assert_eq!(conversation.model.as_deref(), Some("codex-one"));
    });
    view.simulate_resize(size(px(1500.), px(900.)));
    repaint(view);
    command(view, "Agent: Open");
    assert_eq!(panel_widths(view, &ws).1, 340);
    click(view, "agent-model");
    click(view, "agent-model-default");
    let stored: Value = serde_json::from_slice(&fs::read(file).unwrap()).unwrap();
    assert_eq!(stored["agent_window"]["chosen"]["codex"]["model"], Value::Null);
    command(view, "Agent: New conversation");
    view.read(|app| {
        let panel = ws.read(app).panel_agent().unwrap();
        let conversation = panel.read(app).conversation();
        assert_eq!(conversation.kind, AgentKind::Codex);
        assert_eq!(conversation.model, None);
    });
}

#[gpui::test]
fn model_changes_are_saved_to_an_existing_chat_without_another_turn(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, view, script) = open(cx, &fixture, on());
    command(view, "Agent: Open");
    ask(view, "Hello");
    script.send(Event::Efforts(vec!["low".into(), "high".into()]));
    script.send(Event::TurnEnded(TurnEnd::Done));
    repaint(view);
    click(view, "agent-model");
    click(view, "agent-model-0");
    click(view, "agent-model");
    click(view, "agent-effort-1");
    let id = view.read(|app| ws.read(app).panel_agent().unwrap().read(app).conversation().id.clone());
    let saved = olivin_agents::History::open(fixture.dir.path().join("history")).load(&id).unwrap();
    assert_eq!(saved.model.as_deref(), Some("claude-code-one"));
    assert_eq!(saved.effort.as_deref(), Some("high"));
    assert_eq!(script.starts.get(), 1);
}
