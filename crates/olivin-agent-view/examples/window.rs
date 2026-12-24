//! The agent window in a window of its own, without the focus:
//! `cargo run -p olivin-agent-view --example window -- <panel|tab> <dark|light> [retry|ask]`.
//!
//! No program starts: the conversation is made here, so a turn that ended with its footer and one that runs are both
//! there at once. The running turn has text and runs a command with output; with `retry` the model is asked again
//! instead, with `ask` it waits for the approval of an edit.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_channel::Sender;
use gpui::{
    App, Application, Bounds, Context, Entity, IntoElement, Render, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};
use olivin_agent_view::{AgentView, Host, StartFn};
use olivin_agents::{AgentKind, Ask, Change, Conversation, Doing, Event, Request, Session, StepKind, TurnEnd};
use olivin_ui::{Assets, ThemeMode, init, set_theme_mode, theme};

struct Demo {
    view: Entity<AgentView>,
}

impl Render for Demo {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(theme(cx).background).child(self.view.clone())
    }
}

/// A session without a program, so that nothing starts here. A message the example does not answer leaves its
/// turn running, which is what the picture shows.
fn scripted_start() -> StartFn {
    let keep: Rc<RefCell<Vec<Sender<Event>>>> = Rc::default();
    Rc::new(move |kind, _| {
        let (session, _lines) = Session::script(kind);
        let (sender, events) = async_channel::unbounded();
        keep.borrow_mut().push(sender);
        Ok((session, events))
    })
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|since| since.as_secs()).unwrap_or_default()
}

/// A note that the agent reads and finishes in one step.
fn read(conversation: &mut Conversation, id: &str, path: PathBuf) {
    conversation.apply(Event::Step { id: id.to_owned(), step: StepKind::Read(path) });
    conversation.apply(Event::StepDone { id: id.to_owned(), ok: true, change: None });
}

/// A note that the agent changes and finishes in one step.
fn edit(conversation: &mut Conversation, id: &str, before: Option<&str>, after: &str, path: PathBuf) {
    let change = Change { path: path.clone(), before: before.map(str::to_owned), after: Some(after.to_owned()) };
    conversation.apply(Event::Step { id: id.to_owned(), step: StepKind::Edit(path) });
    conversation.apply(Event::StepDone { id: id.to_owned(), ok: true, change: Some(change) });
}

fn review() -> String {
    "# This week\n\nTwo notes were worth the walk: [[The cast]] and [[Paper seas]].\n\nThe tides came in twice a \
     day, and the paragraph about the room stayed where it was.\n\n## Next week\n\n- the first reading\n- the second \
     reading\n"
        .to_owned()
}

fn tasks(before: &str) -> String {
    format!("{before}- [ ] read the second proof @2026-12-22\n- [ ] answer the letter @2026-12-23\n")
}

fn before_paragraph() -> String {
    "The tides come in twice a day.\nThe cast walks out at dusk.\nPaper seas keep the room still.\n".to_owned()
}

fn after_paragraph() -> String {
    "The tides come in twice a day.\nThe cast walks out at dusk, two of them early.\nPaper seas keep the room \
     still.\nThe soundings take the first measure.\nThe paragraph now names [[The cast]] and [[Paper seas]].\n"
        .to_owned()
}

fn conversation(folder: &Path, then: &str) -> Conversation {
    let mut conversation = Conversation::new(AgentKind::ClaudeCode);
    // A turn that ended: four notes read, one search, two files changed, and what it answered.
    let _ = conversation
        .ask("Write my weekly review from the daily notes and move open tasks to next week.".to_owned(), Vec::new());
    for name in ["2026-W51-01.md", "2026-W51-02.md", "2026-W51-03.md", "2026-W51-04.md"] {
        read(&mut conversation, name, folder.join(name));
    }
    conversation.apply(Event::Step { id: "search".to_owned(), step: StepKind::Search("next week".to_owned()) });
    conversation.apply(Event::StepDone { id: "search".to_owned(), ok: true, change: None });
    let review_note = folder.join("2026-W51.md");
    edit(&mut conversation, "review", None, &review(), review_note);
    let tasks_note = folder.join("Tasks.md");
    edit(&mut conversation, "tasks", Some(&tasks("")), &tasks(""), tasks_note);
    conversation.apply(Event::Text(
        "Your review is in [[2026-W51]]. Three things stood out:\n\n- the [[Kickoff readout]] was never revisited\n- \
         two [[Paper seas]] notes disagree about the date\n- the open tasks of Monday and Tuesday are the same\n\nI \
         moved the five open tasks to next week."
            .to_owned(),
    ));
    conversation.apply(Event::Notice("Claude Code compacted the conversation.".to_owned()));
    conversation.apply(Event::TurnEnded(TurnEnd::Done));
    if let Some(turn) = conversation.turns.last_mut() {
        turn.seconds = 41;
    }

    // A turn that runs: it reads the two notes and writes; then a command, a retry or an edit to allow.
    let _ = conversation.ask(
        "Good. Which notes back up the argument there? Work both into the paragraph I marked and link them.".to_owned(),
        Vec::new(),
    );
    read(&mut conversation, "cast", folder.join("The cast.md"));
    read(&mut conversation, "seas", folder.join("Paper seas.md"));
    conversation.apply(Event::Text("I keep your question and answer it with the two notes.".to_owned()));
    if then == "ask" {
        let paragraph = folder.join("Soundings.md");
        conversation.apply(Event::Step { id: "edit".to_owned(), step: StepKind::Edit(paragraph.clone()) });
        let change = Change { path: paragraph, before: Some(before_paragraph()), after: Some(after_paragraph()) };
        conversation.apply(Event::Asks(Request {
            id: "ask-1".to_owned(),
            step: Some("edit".to_owned()),
            ask: Ask::Change(change),
        }));
    } else if then == "retry" {
        conversation.apply(Event::Doing(Doing::Retry {
            attempt: 2,
            of: 5,
            reason: "The model is overloaded".to_owned(),
        }));
    } else {
        conversation
            .apply(Event::Step { id: "test".to_owned(), step: StepKind::Run("cargo test -p soundings".to_owned()) });
        conversation.apply(Event::Output {
            id: "test".to_owned(),
            text: "   Compiling soundings v0.1.0\n    Finished test profile\n     Running unittests src/lib.rs\n\
                   running 12 tests\ntest tides::twice_a_day ... ok\n"
                .to_owned(),
        });
    }
    conversation.apply(Event::Context { percent: 12 });
    if let Some(turn) = conversation.turns.last_mut() {
        turn.started = now().saturating_sub(14);
    }
    conversation
}

fn main() {
    Application::new().with_assets(Assets).run(|cx: &mut App| {
        init(cx);
        olivin_editor::init(cx);
        let has = |word: &str| std::env::args().skip(1).any(|argument| argument == word);
        let tab = !has("panel");
        let then = if has("retry") {
            "retry"
        } else if has("ask") {
            "ask"
        } else {
            "run"
        };
        set_theme_mode(if has("light") { ThemeMode::Light } else { ThemeMode::Dark }, cx);
        let folder = std::env::current_dir().unwrap_or_default();
        let agents = AgentKind::ALL.into_iter().map(|kind| (kind, folder.join(kind.id()))).collect();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(if tab { 1100. } else { 440. }), px(900.)),
                cx,
            ))),
            titlebar: Some(TitlebarOptions { title: Some("Olivine agent window".into()), ..Default::default() }),
            focus: false,
            ..Default::default()
        };
        let opened = cx.open_window(options, move |window, cx| {
            let mut host = Host::new(folder.clone(), folder.join(".agent-window"), agents);
            host.start = scripted_start();
            let folder = folder.clone();
            let view = cx.new(|cx| {
                let mut view = AgentView::new(conversation(&folder, then), host, window, cx);
                view.set_tab(tab, cx);
                view
            });
            cx.new(|_| Demo { view })
        });
        if let Err(error) = opened {
            eprintln!("agent window example: cannot open the window: {error}");
            cx.quit();
        }
    });
}
