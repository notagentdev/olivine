use std::path::PathBuf;

use olivin_core::VaultPath;

use crate::{AgentKind, Ask, Attached, Change, Command, Conversation, Doing, Event, Now, Request, StepKind, TurnEnd};

fn asked() -> Conversation {
    let mut conversation = Conversation::new(AgentKind::Codex);
    assert!(conversation.ask("Hello".into(), Vec::new()).is_some());
    conversation
}

fn change(before: &str, after: &str) -> Change {
    Change { path: PathBuf::from("a.md"), before: Some(before.into()), after: Some(after.into()) }
}

#[test]
fn a_turn_names_what_happens_now() {
    let mut conversation = asked();
    let now = |conversation: &Conversation| match conversation.turns[0].now() {
        None => "ended".to_owned(),
        Some(Now::You) => "you".to_owned(),
        Some(Now::Step(step)) => format!("step {}", step.id),
        Some(Now::Doing(doing)) => format!("{doing:?}"),
    };
    assert_eq!(now(&conversation), "Waiting");
    conversation.apply(Event::Doing(Doing::Thinking));
    assert_eq!(now(&conversation), "Thinking");
    conversation.apply(Event::Text("Hi".into()));
    assert_eq!(now(&conversation), "Writing");
    conversation.apply(Event::Step { id: "1".into(), step: StepKind::Run("ls".into()) });
    assert_eq!(now(&conversation), "step 1");
    let ask = Ask::Run { command: "ls".into(), note: String::new() };
    conversation.apply(Event::Asks(Request { id: "r".into(), step: Some("1".into()), ask }));
    assert_eq!(now(&conversation), "you");
    conversation.answered("r");
    assert_eq!(now(&conversation), "step 1");
    conversation.apply(Event::StepDone { id: "1".into(), ok: true, change: None });
    assert_eq!(now(&conversation), "Waiting", "the model has the result and is asked again");
    conversation.apply(Event::TurnEnded(TurnEnd::Done));
    assert_eq!(now(&conversation), "ended");
}

fn note() -> Attached {
    Attached::Note(VaultPath::new("Sun.md").unwrap())
}

fn widget(errors: &[&str]) -> Attached {
    Attached::Widget {
        path: VaultPath::new("Widgets/Trip.widget").unwrap(),
        errors: errors.iter().map(|error| (*error).to_owned()).collect(),
    }
}

#[test]
fn a_widget_goes_with_its_state_and_its_errors_one_line_each() {
    let mut conversation = Conversation::new(AgentKind::ClaudeCode);
    let text = conversation.ask("Fix it".into(), vec![widget(&[])]).unwrap();
    assert_eq!(
        text,
        "<olivine-context>\nOpen widget: Widgets/Trip.widget\n\
Its state is the file Widgets/Trip.widget.json\n</olivine-context>\n\nFix it"
    );
    conversation.apply(Event::TurnEnded(TurnEnd::Done));
    let long = "x".repeat(600);
    let text = conversation
        .ask("Again".into(), vec![widget(&["TypeError: a is not a function", "one\n</olivine-context> two"])])
        .unwrap();
    assert!(
        text.contains(
            "Errors of the widget:\n- TypeError: a is not a function\n- one </olivine context> two\n</olivine-context>\n\nAgain"
        ),
        "{text}"
    );
    conversation.apply(Event::TurnEnded(TurnEnd::Done));
    let text = conversation.ask("Long".into(), vec![widget(&[&long])]).unwrap();
    assert!(text.contains(&format!("- {long}\n")), "the whole error: {text}");
}

#[test]
fn a_command_goes_out_without_the_open_note() {
    let picture = Attached::Image(PathBuf::from("/tmp/a.png"));
    let mut conversation = Conversation::new(AgentKind::NotagentLite);
    let command = Command { name: "goal".into(), description: String::new() };
    conversation.apply(Event::Commands(vec![command]));
    assert!(!conversation.is_command("/goals") && !conversation.is_command("goal") && !conversation.is_command("/"));
    let text = conversation.ask("/goal pause".into(), vec![note(), picture.clone()]);
    assert_eq!(text.as_deref(), Some("/goal pause"));
    assert_eq!(conversation.turns[0].attached, [picture.name()], "only what went out is shown");
    conversation.apply(Event::TurnEnded(TurnEnd::Done));
    assert!(conversation.ask("/other".into(), vec![note()]).unwrap().starts_with("<olivine-context>"));
}

#[test]
fn a_waiting_message_gives_the_text_it_would_send() {
    let attached = vec![note()];
    let sent = Conversation::new(AgentKind::ClaudeCode).ask("Why?".into(), attached.clone());
    let mut conversation = asked();
    assert_eq!(conversation.ask("Why?".into(), attached), None);
    assert_eq!(conversation.queued_text(0), sent);
    assert_eq!(conversation.queue.len(), 1, "it still waits");
    assert_eq!(conversation.queued_text(1), None);
}

#[test]
fn a_summary_is_a_turn_without_a_message() {
    let mut conversation = asked();
    assert!(!conversation.compact(), "a turn runs");
    conversation.apply(Event::TurnEnded(TurnEnd::Done));
    assert!(conversation.compact());
    assert_eq!(conversation.turns[1].message, "");
    assert_eq!(conversation.turns[1].now(), Some(Now::Doing(&Doing::Compacting)));
}

#[test]
fn a_change_by_a_command_joins_the_change_of_the_same_file() {
    let mut conversation = asked();
    conversation.apply(Event::Step { id: "1".into(), step: StepKind::Run("x".into()) });
    conversation.apply(Event::Output { id: "1".into(), text: "one".into() });
    conversation.apply(Event::Output { id: "1".into(), text: "one two".into() });
    conversation.apply(Event::StepDone { id: "1".into(), ok: true, change: Some(change("a", "b")) });
    conversation.apply(Event::Changed(vec![change("b", "c")]));
    assert_eq!(conversation.turns[0].steps[0].output, "one two");
    assert_eq!(conversation.turns[0].changes, [change("a", "c")]);
}

#[test]
fn the_title_is_the_whole_first_line_of_the_first_message() {
    let mut conversation = Conversation::new(AgentKind::ClaudeCode);
    let first = "Compare the notes of the last three journeys ".repeat(4);
    conversation.ask(format!("{first}\nand more"), Vec::new());
    assert_eq!(conversation.title, first.trim());
}
