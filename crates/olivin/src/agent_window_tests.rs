//! Headless tests of the agent window in the app. No test starts an agent: sessions are scripted.

use std::cell::{Cell, RefCell};
use std::fs;
use std::rc::Rc;

use async_channel::{Receiver, Sender};
use gpui::{Entity, Focusable, TestAppContext, VisualTestContext, px, size};
use olivin_agent_api::{Otherwise, Profile, local_call, new_token};
use olivin_agents::{Change, Event, Session, StepKind, TurnEnd};
use serde_json::{Map, Value, json};

use super::panels::{Docks, PanelKind};
use super::{TabKind, Target, Workspace};
use crate::root::Launch;
use crate::settings_view::Section;
use crate::ui_tests::{Fixture, bounds, click, disk, opening, repaint, start, workspace};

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
    assert_eq!(views(cx, &ws), 1);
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
    assert_eq!(views(cx, &ws), 0);
    assert!(script.lines.borrow().as_ref().unwrap().is_closed(), "the session ended");

    // Opened from the history, the conversation starts no process.
    click(cx, "agent-head-history");
    click(cx, "agent-menu-history-0");
    assert_eq!(views(cx, &ws), 1);
    assert_eq!(script.starts.get(), 1);
    let title = cx.read(|app| ws.read(app).agent_views_for_test()[0].read(app).conversation().title.clone());
    assert_eq!(title, "Hello");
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
    for _ in 0..30 {
        ws.update_in(cx, |ws, window, cx| ws.new_agent(window, cx));
    }
    repaint(cx);
    click(cx, "agent-head-title");
    let menu = bounds(cx, "agent-menu");
    assert!(menu.size.height <= px(olivin_agent_view::MENU_HEIGHT + 0.5), "{menu:?}");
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
