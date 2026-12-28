// Ported from NotTerm (MIT), crates/notterm-terminal/src/agent_detect.rs.

//! The state of a coding agent read from what it shows. For the agent that runs in a terminal, an ordered table of
//! rules looks at the visible rows and the title; the rule with the highest priority that matches gives the state.
//! Without a matching rule the state is `Unknown`, never a guess.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock, PoisonError};

use regex::Regex;

/// What an agent is doing.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentState {
    Working,
    /// It asks a question or for a permission.
    Waiting,
    Idle,
    Unknown,
}

impl AgentState {
    /// The words a tab shows.
    pub fn label(self) -> &'static str {
        match self {
            Self::Working => "working",
            Self::Waiting => "waits for you",
            Self::Idle => "idle",
            Self::Unknown => "unknown",
        }
    }
}

/// The agents with a table of rules.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum AgentKind {
    Claude,
    Codex,
    Gemini,
    OpenCode,
    Cursor,
}

impl AgentKind {
    pub const ALL: [Self; 5] = [Self::Claude, Self::Codex, Self::Gemini, Self::OpenCode, Self::Cursor];

    /// The name of the product.
    pub fn name(self) -> &'static str {
        match self {
            Self::Claude => "Claude Code",
            Self::Codex => "Codex",
            Self::Gemini => "Gemini",
            Self::OpenCode => "OpenCode",
            Self::Cursor => "Cursor",
        }
    }

    /// The agent a command line starts. Interpreters (`node …/cli.js`) put the agent after the runtime, and npm shims
    /// name the package, so the first tokens and the package paths are looked at.
    pub fn from_command_line(command: &str) -> Option<Self> {
        let lower = command.to_ascii_lowercase();
        for (needle, kind) in [
            ("@anthropic-ai/claude-code", Self::Claude),
            ("@openai/codex", Self::Codex),
            ("@google/gemini-cli", Self::Gemini),
            ("opencode-ai", Self::OpenCode),
        ] {
            if lower.contains(needle) {
                return Some(kind);
            }
        }
        lower.split_whitespace().take(3).find_map(|token| {
            let base = token.rsplit(['/', '\\']).next().unwrap_or(token);
            match base.strip_suffix(".exe").unwrap_or(base) {
                "claude" => Some(Self::Claude),
                "codex" => Some(Self::Codex),
                "gemini" => Some(Self::Gemini),
                "opencode" => Some(Self::OpenCode),
                "cursor-agent" | "cursor" => Some(Self::Cursor),
                _ => None,
            }
        })
    }

    /// The state the screen shows, and the rule that said so.
    pub fn detect(self, screen: &Screen<'_>) -> Detection {
        let mut best: Option<&Rule> = None;
        for rule in rules(self) {
            if best.is_some_and(|best| best.priority >= rule.priority) {
                continue;
            }
            let text = screen.region(rule.region);
            if rule.matcher.eval(&text, &text.to_lowercase()) {
                best = Some(rule);
            }
        }
        Detection { state: best.map_or(AgentState::Unknown, |rule| rule.state), rule: best.map(|rule| rule.id) }
    }
}

/// The agent in a terminal and its state.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Agent {
    pub kind: AgentKind,
    pub state: AgentState,
}

impl Agent {
    /// "Claude Code · working".
    pub fn label(self) -> String {
        format!("{} · {}", self.kind.name(), self.state.label())
    }
}

/// What a table decided.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Detection {
    pub state: AgentState,
    /// The rule that gave the state; `None` when no rule matched.
    pub rule: Option<&'static str>,
}

/// The visible rows, top to bottom, with trailing spaces trimmed, and the title.
#[derive(Clone, Copy, Debug)]
pub struct Screen<'a> {
    pub lines: &'a [String],
    pub title: Option<&'a str>,
}

impl Screen<'_> {
    fn region(&self, region: Region) -> String {
        match region {
            Region::LastNonEmpty(count) => {
                let rows: Vec<&str> =
                    self.lines.iter().map(String::as_str).filter(|line| !line.trim().is_empty()).collect();
                rows.iter().skip(rows.len().saturating_sub(count)).copied().collect::<Vec<_>>().join("\n")
            }
            Region::Title => self.title.unwrap_or_default().to_owned(),
        }
    }
}

/// The part of the screen a rule looks at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Region {
    /// The last rows that are not empty: the live part of an agent stands at the bottom.
    LastNonEmpty(usize),
    Title,
}

/// A test of the text of a region. Text is compared without case; regular expressions as written.
#[derive(Clone, Debug)]
enum Matcher {
    Contains(&'static str),
    /// Over the whole text of the region, rows joined by `\n`.
    Regex(&'static str),
    /// Must match one row on its own.
    LineRegex(&'static str),
    Not(Box<Matcher>),
    All(Vec<Matcher>),
    Any(Vec<Matcher>),
}

impl Matcher {
    fn eval(&self, text: &str, lower: &str) -> bool {
        match self {
            Self::Contains(part) => lower.contains(&part.to_lowercase()),
            Self::Regex(pattern) => compiled(pattern).is_some_and(|regex| regex.is_match(text)),
            Self::LineRegex(pattern) => compiled(pattern).is_some_and(|regex| text.lines().any(|l| regex.is_match(l))),
            Self::Not(matcher) => !matcher.eval(text, lower),
            Self::All(matchers) => matchers.iter().all(|matcher| matcher.eval(text, lower)),
            Self::Any(matchers) => matchers.iter().any(|matcher| matcher.eval(text, lower)),
        }
    }
}

/// The patterns are fixed, so each is compiled once. One that does not compile matches nothing (a test proves that
/// all compile).
fn compiled(pattern: &'static str) -> Option<Regex> {
    static CACHE: OnceLock<Mutex<HashMap<&'static str, Option<Regex>>>> = OnceLock::new();
    let mut cache = CACHE.get_or_init(Mutex::default).lock().unwrap_or_else(PoisonError::into_inner);
    cache.entry(pattern).or_insert_with(|| Regex::new(pattern).ok()).clone()
}

#[derive(Clone, Debug)]
struct Rule {
    id: &'static str,
    state: AgentState,
    /// The higher wins when several match.
    priority: u16,
    region: Region,
    matcher: Matcher,
}

fn rules(kind: AgentKind) -> &'static [Rule] {
    static TABLES: OnceLock<HashMap<AgentKind, Vec<Rule>>> = OnceLock::new();
    TABLES.get_or_init(tables).get(&kind).map(Vec::as_slice).unwrap_or_default()
}

fn rule(id: &'static str, state: AgentState, priority: u16, region: Region, matcher: Matcher) -> Rule {
    Rule { id, state, priority, region, matcher }
}

fn tables() -> HashMap<AgentKind, Vec<Rule>> {
    use AgentState::{Idle, Waiting, Working};
    use Matcher::{All, Any, Contains, LineRegex, Not, Regex};
    use Region::{LastNonEmpty, Title};
    let mut tables = HashMap::new();

    // Claude Code: a running turn shows a spinner line ending in "esc to interrupt"; questions and permissions offer
    // numbered choices with "Esc to cancel"; the input box has a `❯` prompt. The title starts with a braille spinner
    // while it works and with `✳` when it is ready.
    tables.insert(
        AgentKind::Claude,
        vec![
            rule("claude.title_spinner_working", Working, 110, Title, Regex(r"^[\x{2800}-\x{28FF}\x{25D0}-\x{25D3}]")),
            rule("claude.esc_to_interrupt_working", Working, 100, LastNonEmpty(12), LineRegex(r"(?i)esc to interrupt")),
            rule(
                "claude.dialog_waiting",
                Waiting,
                90,
                LastNonEmpty(24),
                All(vec![
                    Contains("esc to cancel"),
                    Any(vec![
                        Contains("do you want to proceed"),
                        Contains("do you want to"),
                        Contains("enter to confirm"),
                        Contains("enter to select"),
                        Contains("would you like to"),
                    ]),
                ]),
            ),
            rule(
                "claude.permission_waiting",
                Waiting,
                85,
                LastNonEmpty(24),
                Any(vec![
                    Contains("waiting for permission"),
                    Contains("do you want to allow this connection"),
                    Contains("needs your permission"),
                ]),
            ),
            rule(
                "claude.prompt_idle",
                Idle,
                50,
                LastNonEmpty(8),
                All(vec![LineRegex(r"^[\s│]*❯"), Not(Box::new(Contains("esc to cancel")))]),
            ),
            rule("claude.title_idle", Idle, 40, Title, Regex(r"^\x{2733}")),
        ],
    );

    // Codex: "• Working (…s • esc to interrupt)" while a turn runs; approvals ask "Allow command?" or "Would you like
    // to …" with yes/no choices and an (esc) way out; the composer prompt is `›`.
    tables.insert(
        AgentKind::Codex,
        vec![
            rule(
                "codex.working",
                Working,
                100,
                LastNonEmpty(12),
                Any(vec![LineRegex(r"(?i)esc to interrupt"), LineRegex(r"(?i)^\s*[•·▪]?\s*working\b")]),
            ),
            rule(
                "codex.approval_waiting",
                Waiting,
                90,
                LastNonEmpty(24),
                All(vec![
                    Any(vec![
                        Contains("allow command"),
                        Contains("would you like to"),
                        Contains("do you want to"),
                        Contains("approve"),
                    ]),
                    Any(vec![
                        Contains("yes (y)"),
                        Contains("(esc)"),
                        Contains("press enter"),
                        LineRegex(r"(?i)^\s*[›>]?\s*\d+\.\s*yes\b"),
                    ]),
                ]),
            ),
            rule("codex.prompt_idle", Idle, 50, LastNonEmpty(8), LineRegex(r"^\s*›")),
        ],
    );

    // Gemini CLI: a running turn shows "(esc to cancel, …s)" next to the spinner; tool approvals offer "Yes, allow
    // once" and "Yes, allow always"; the idle composer reads "> Type your message …".
    tables.insert(
        AgentKind::Gemini,
        vec![
            rule("gemini.working", Working, 100, LastNonEmpty(12), LineRegex(r"(?i)esc to cancel,?\s*\d*\s*s?\)?")),
            rule(
                "gemini.approval_waiting",
                Waiting,
                90,
                LastNonEmpty(24),
                Any(vec![
                    Contains("allow once"),
                    Contains("allow always"),
                    Contains("yes, allow"),
                    Contains("apply this change?"),
                ]),
            ),
            rule("gemini.prompt_idle", Idle, 50, LastNonEmpty(8), LineRegex(r"(?i)^\s*>\s*(type your message|$)")),
        ],
    );

    // OpenCode: a permission dialog names the permission and offers keys to accept or reject; a running turn shows
    // "esc interrupt" in the footer; the idle footer offers "enter send".
    tables.insert(
        AgentKind::OpenCode,
        vec![
            rule(
                "opencode.working",
                Working,
                100,
                LastNonEmpty(8),
                Any(vec![Contains("esc interrupt"), Contains("esc to interrupt")]),
            ),
            rule(
                "opencode.permission_waiting",
                Waiting,
                90,
                LastNonEmpty(24),
                All(vec![
                    Contains("permission"),
                    Any(vec![
                        Contains("accept"),
                        Contains("allow"),
                        Contains("reject"),
                        // Key hints spell the verb with the key in brackets.
                        Regex(r"(?i)\[a\]ccept|\[r\]eject|\[y\]es"),
                    ]),
                ]),
            ),
            rule(
                "opencode.prompt_idle",
                Idle,
                50,
                LastNonEmpty(8),
                Any(vec![Contains("enter send"), Contains("enter to send")]),
            ),
        ],
    );

    // Cursor Agent: approvals ask "Run this command?" with a y/n choice; a running turn shows "esc to interrupt";
    // the composer footer offers "enter to send".
    tables.insert(
        AgentKind::Cursor,
        vec![
            rule("cursor.working", Working, 100, LastNonEmpty(12), LineRegex(r"(?i)esc to interrupt|generating")),
            rule(
                "cursor.approval_waiting",
                Waiting,
                90,
                LastNonEmpty(24),
                Any(vec![Contains("run this command?"), Contains("apply this edit?"), Contains("(y/n)")]),
            ),
            rule(
                "cursor.prompt_idle",
                Idle,
                50,
                LastNonEmpty(8),
                Any(vec![Contains("enter to send"), LineRegex(r"^\s*[›>]\s*$")]),
            ),
        ],
    );

    tables
}

#[cfg(test)]
#[path = "agent_tests.rs"]
mod agent_tests;
