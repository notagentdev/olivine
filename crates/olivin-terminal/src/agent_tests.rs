// Ported from NotTerm (MIT), crates/notterm-terminal/src/agent_detect.rs (its tests).

use std::collections::HashSet;

use super::*;

fn detect(kind: AgentKind, screen: &str, title: Option<&str>) -> Detection {
    let lines: Vec<String> = screen.lines().map(|line| line.trim_end().to_owned()).collect();
    kind.detect(&Screen { lines: &lines, title })
}

/// One screen per rule, as text: the rule it must fire and the state it gives.
const SCREENS: &[(AgentKind, &str, Option<&str>, &str, AgentState)] = &[
    (
        AgentKind::Claude,
        "╭──────╮\n│ ❯    │\n╰──────╯",
        Some("⠋ Editing files"),
        "claude.title_spinner_working",
        AgentState::Working,
    ),
    (
        AgentKind::Claude,
        "\n· Thinking… (12s · esc to interrupt)\n\n╭──────╮\n│ ❯    │\n╰──────╯\n",
        None,
        "claude.esc_to_interrupt_working",
        AgentState::Working,
    ),
    (
        AgentKind::Claude,
        "Bash command\n\n  cargo test\n\nDo you want to proceed?\n❯ 1. Yes\n  2. No\n\nEsc to cancel",
        None,
        "claude.dialog_waiting",
        AgentState::Waiting,
    ),
    (
        AgentKind::Claude,
        "Fetch https://example.com\n\nClaude needs your permission to use Fetch",
        None,
        "claude.permission_waiting",
        AgentState::Waiting,
    ),
    (
        AgentKind::Claude,
        "Done.\n\n╭──────────╮\n│ ❯        │\n╰──────────╯\n  ? for shortcuts",
        Some("✳ Claude Code"),
        "claude.prompt_idle",
        AgentState::Idle,
    ),
    (AgentKind::Claude, "the answer, scrolled up", Some("✳ Claude Code"), "claude.title_idle", AgentState::Idle),
    (AgentKind::Codex, "• Working (8s • esc to interrupt)\n\n› ", None, "codex.working", AgentState::Working),
    (
        AgentKind::Codex,
        "Allow command?\n\n  git push\n\n› 1. Yes (y)\n  2. No, and tell Codex what to do differently (esc)",
        None,
        "codex.approval_waiting",
        AgentState::Waiting,
    ),
    (AgentKind::Codex, "Done.\n\n› ", None, "codex.prompt_idle", AgentState::Idle),
    (AgentKind::Gemini, "⠋ Reading files (esc to cancel, 4s)", None, "gemini.working", AgentState::Working),
    (
        AgentKind::Gemini,
        "Apply this change?\n● 1. Yes, allow once\n  2. Yes, allow always\n  3. No",
        None,
        "gemini.approval_waiting",
        AgentState::Waiting,
    ),
    (AgentKind::Gemini, "> Type your message or @path/to/file", None, "gemini.prompt_idle", AgentState::Idle),
    (
        AgentKind::OpenCode,
        "▣ Build · claude-sonnet\n\nworking…   esc interrupt",
        None,
        "opencode.working",
        AgentState::Working,
    ),
    (
        AgentKind::OpenCode,
        "Permission required\n\n  bash: rm -rf dist\n\n  [a]ccept   [r]eject   [A]lways",
        None,
        "opencode.permission_waiting",
        AgentState::Waiting,
    ),
    (AgentKind::OpenCode, "> \n\n  enter send   ctrl+? help", None, "opencode.prompt_idle", AgentState::Idle),
    (AgentKind::Cursor, "Generating… (esc to interrupt)", None, "cursor.working", AgentState::Working),
    (
        AgentKind::Cursor,
        "Run this command?\n\n  npm test\n\n  Yes (y) / No (n)",
        None,
        "cursor.approval_waiting",
        AgentState::Waiting,
    ),
    (AgentKind::Cursor, "Done.\n\n› \n  enter to send · / for commands", None, "cursor.prompt_idle", AgentState::Idle),
];

#[test]
fn each_rule_of_each_agent_fires_on_its_screen() {
    for (kind, screen, title, rule, state) in SCREENS {
        let detection = detect(*kind, screen, *title);
        assert_eq!(detection.rule, Some(*rule), "{kind:?} on {screen:?}");
        assert_eq!(detection.state, *state, "{rule}");
    }
}

#[test]
fn every_rule_has_a_screen_and_every_pattern_compiles() {
    let tested: HashSet<&str> = SCREENS.iter().map(|(_, _, _, rule, _)| *rule).collect();
    fn patterns(matcher: &Matcher, out: &mut Vec<&'static str>) {
        match matcher {
            Matcher::Regex(pattern) | Matcher::LineRegex(pattern) => out.push(pattern),
            Matcher::Contains(_) => {}
            Matcher::Not(inner) => patterns(inner, out),
            Matcher::All(all) | Matcher::Any(all) => all.iter().for_each(|matcher| patterns(matcher, out)),
        }
    }
    for kind in AgentKind::ALL {
        assert!(!rules(kind).is_empty(), "{kind:?} has rules");
        for rule in rules(kind) {
            assert!(tested.contains(rule.id), "rule {} has no screen", rule.id);
            let mut found = Vec::new();
            patterns(&rule.matcher, &mut found);
            for pattern in found {
                assert!(Regex::new(pattern).is_ok(), "{pattern}");
            }
        }
    }
}

#[test]
fn nothing_matching_is_unknown_never_a_guess() {
    for kind in AgentKind::ALL {
        let detection = detect(kind, "some transcript text\nwith no prompt box", None);
        assert_eq!(detection, Detection { state: AgentState::Unknown, rule: None }, "{kind:?}");
    }
}

#[test]
fn a_higher_rule_wins_over_a_lower_one() {
    // The prompt is there, but the title spinner says it works.
    let detection = detect(AgentKind::Claude, "│ ❯    │", Some("⠙ Thinking"));
    assert_eq!(detection.state, AgentState::Working);
    // A dialog with "Esc to cancel" is no idle prompt even with a `❯` choice.
    let detection = detect(AgentKind::Claude, "Do you want to proceed?\n❯ 1. Yes\nEsc to cancel", None);
    assert_eq!(detection.state, AgentState::Waiting);
}

#[test]
fn the_last_rows_ignore_blank_padding() {
    let lines: Vec<String> = "a\n\n\nb\n\nc\n\n".lines().map(str::to_owned).collect();
    let screen = Screen { lines: &lines, title: None };
    assert_eq!(screen.region(Region::LastNonEmpty(2)), "b\nc");
    assert_eq!(screen.region(Region::LastNonEmpty(10)), "a\nb\nc");
    assert_eq!(screen.region(Region::Title), "");
}

#[test]
fn command_lines_name_their_agent() {
    assert_eq!(AgentKind::from_command_line("claude --resume abc"), Some(AgentKind::Claude));
    assert_eq!(
        AgentKind::from_command_line("node /usr/lib/node_modules/@anthropic-ai/claude-code/cli.js"),
        Some(AgentKind::Claude)
    );
    assert_eq!(AgentKind::from_command_line("/opt/homebrew/bin/codex resume 1"), Some(AgentKind::Codex));
    assert_eq!(AgentKind::from_command_line("node /x/@openai/codex/bin/codex.js"), Some(AgentKind::Codex));
    assert_eq!(AgentKind::from_command_line("C:\\tools\\gemini.exe"), Some(AgentKind::Gemini));
    assert_eq!(AgentKind::from_command_line("opencode"), Some(AgentKind::OpenCode));
    assert_eq!(AgentKind::from_command_line("cursor-agent"), Some(AgentKind::Cursor));
    assert_eq!(AgentKind::from_command_line("vim main.rs"), None);
    assert_eq!(AgentKind::from_command_line("cargo build"), None);
}

#[test]
fn labels_name_the_agent_and_its_state() {
    let agent = Agent { kind: AgentKind::Claude, state: AgentState::Waiting };
    assert_eq!(agent.label(), "Claude Code · waits for you");
    assert_eq!(AgentState::Working.label(), "working");
    assert_eq!(AgentState::Idle.label(), "idle");
    assert_eq!(AgentState::Unknown.label(), "unknown");
    let names: Vec<_> = AgentKind::ALL.iter().map(|kind| kind.name()).collect();
    assert_eq!(names, ["Claude Code", "Codex", "Gemini", "OpenCode", "Cursor"]);
}
