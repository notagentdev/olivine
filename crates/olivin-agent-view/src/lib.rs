//! The agent window: messages, approvals, input. The head (title, conversations, history) is the app's.

use std::cell::Cell;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use async_channel::Receiver;
use gpui::{
    AnyElement, App, ClickEvent, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, FontWeight, Hsla,
    IntoElement, KeyDownEvent, ListAlignment, ListState, SharedString, Stateful, Task, Window, canvas, div, list,
    prelude::*, px, relative,
};
use olivin_agents::{
    AgentError, AgentKind, Answer, Ask, Attached, Change, Conversation, DiffLine, Event, Request, Rights, Session,
    StartOptions, StepKind, Turn, TurnEnd, counts, diff, summary,
};
use olivin_editor::{Editor, EditorEvent, Mode};
use olivin_ui::{FONT_TEXT, FONT_UI_SMALL, FONT_UI_SMALLER, Hue, IconName, RADIUS_L, RADIUS_M, RADIUS_S, icon, theme};

#[cfg(test)]
mod ui_tests;

/// Starts a session: `Session::start` in the app, a scripted session in a test.
pub type StartFn = Rc<dyn Fn(AgentKind, StartOptions) -> Result<(Session, Receiver<Event>), AgentError>>;

/// What the app knows.
#[derive(Clone)]
pub struct Host {
    /// The vault folder: the agent works there.
    pub folder: PathBuf,
    /// The agents that are on, with their programs.
    pub agents: Vec<(AgentKind, PathBuf)>,
    pub start: StartFn,
}

impl Host {
    pub fn new(folder: PathBuf, agents: Vec<(AgentKind, PathBuf)>) -> Self {
        Host { folder, agents, start: Rc::new(Session::start) }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum AgentViewEvent {
    OpenLink {
        target: String,
        new_tab: bool,
    },
    OpenUrl(SharedString),
    /// Sent before a message goes out: the app saves the open notes, so that the agent reads what the user sees.
    BeforeSend,
    Undo {
        turn: usize,
    },
    /// The conversation changed in a way worth saving.
    Changed,
}

const ANSWER_FONT: f32 = 14.;
const ANSWER_LINE: f32 = ANSWER_FONT * 1.5;
/// The editor keeps this much room around its text; a card takes it back.
const EDITOR_PADDING: f32 = 32.;
const INPUT_LINES: usize = 8;
const TAB_WIDTH: f32 = 760.;
const MONOSPACE: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Model,
    Rights,
}

/// A question request being answered: its id, the labels chosen per question, a field per question.
type QuestionState = (String, Vec<Vec<String>>, Vec<Entity<Editor>>);

pub struct AgentView {
    conversation: Conversation,
    session: Option<Session>,
    host: Host,
    input: Entity<Editor>,
    attached: Vec<Attached>,
    readers: Vec<Option<Entity<Editor>>>,
    list: ListState,
    focus: FocusHandle,
    /// Turns whose steps are shown after they ended.
    open_steps: HashSet<usize>,
    /// Turns whose diff is shown.
    open_diff: HashSet<usize>,
    /// The request whose diff or command the approval bar shows.
    viewing: Option<String>,
    /// The question request being answered: its id, the labels chosen per question, a field per question.
    question: Option<QuestionState>,
    menu: Option<Menu>,
    pump: Option<Task<()>>,
    tab: bool,
    width: Rc<Cell<f32>>,
}

impl EventEmitter<AgentViewEvent> for AgentView {}

impl Focusable for AgentView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl AgentView {
    pub fn new(conversation: Conversation, host: Host, _window: &mut Window, cx: &mut Context<Self>) -> Self {
        let input = cx.new(|cx| {
            let mut editor = Editor::new(String::new(), cx);
            editor.set_scale(ANSWER_FONT / f32::from(FONT_TEXT), cx);
            editor
        });
        cx.subscribe(&input, |_, _, event, cx| {
            if matches!(event, EditorEvent::Changed) {
                cx.notify();
            }
        })
        .detach();
        let count = conversation.turns.len() * 2;
        AgentView {
            readers: Vec::new(),
            conversation,
            session: None,
            host,
            input,
            attached: Vec::new(),
            list: ListState::new(count, ListAlignment::Bottom, px(400.)),
            focus: cx.focus_handle(),
            open_steps: HashSet::new(),
            open_diff: HashSet::new(),
            viewing: None,
            question: None,
            menu: None,
            pump: None,
            tab: false,
            width: Rc::new(Cell::new(400.)),
        }
    }

    pub fn conversation(&self) -> &Conversation {
        &self.conversation
    }

    /// The parts that go along with the next message, as chips.
    pub fn attach(&mut self, attached: Vec<Attached>, cx: &mut Context<Self>) {
        self.attached = attached;
        cx.notify();
    }

    /// Ends the process; open requests are denied. The conversation stays.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        let open: Vec<String> = self
            .conversation
            .turns
            .last()
            .map(|turn| turn.requests.iter().map(|r| r.id.clone()).collect())
            .unwrap_or_default();
        for id in open {
            if let Some(session) = &self.session {
                let _ = session.answer(&id, Answer::Deny);
            }
            self.conversation.answered(&id);
        }
        self.session = None;
        self.pump = None;
        if self.conversation.running() {
            self.conversation.apply(Event::TurnEnded(TurnEnd::Stopped));
            cx.emit(AgentViewEvent::Changed);
        }
        cx.notify();
    }

    /// In a tab the messages stand in a column of 760 and start at the top.
    pub fn set_tab(&mut self, tab: bool, cx: &mut Context<Self>) {
        self.tab = tab;
        let alignment = if tab { ListAlignment::Top } else { ListAlignment::Bottom };
        self.list = ListState::new(self.conversation.turns.len() * 2, alignment, px(400.));
        cx.notify();
    }

    /// The agents that are on may change while the view is open.
    pub fn set_host(&mut self, host: Host, cx: &mut Context<Self>) {
        self.host = host;
        cx.notify();
    }

    /// The input of the view, for focusing it.
    pub fn input(&self) -> &Entity<Editor> {
        &self.input
    }

    /// Stops a running turn; the process stays.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.conversation.running()
            && let Some(session) = &self.session
        {
            let _ = session.stop();
        }
        cx.notify();
    }

    fn submit(&mut self, cx: &mut Context<Self>) {
        let text = self.input.read(cx).text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        self.input.update(cx, |input, cx| input.set_text(String::new(), cx));
        let attached = std::mem::take(&mut self.attached);
        if let Some(text) = self.conversation.ask(text, attached) {
            self.dispatch(text, cx);
        }
        self.sync_list();
        cx.emit(AgentViewEvent::Changed);
        cx.notify();
    }

    /// `BeforeSend` first; the text goes out after the app handled it.
    fn dispatch(&mut self, text: String, cx: &mut Context<Self>) {
        cx.emit(AgentViewEvent::BeforeSend);
        let view = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = view.update(cx, |view, cx| view.transmit(text, cx));
        });
    }

    fn transmit(&mut self, text: String, cx: &mut Context<Self>) {
        if self.session.is_none()
            && let Err(error) = self.start(cx)
        {
            self.conversation.apply(Event::TurnEnded(TurnEnd::Failed(error.to_string())));
            cx.emit(AgentViewEvent::Changed);
            cx.notify();
            return;
        }
        if let Some(session) = &self.session
            && session.send(&text).is_err()
        {
            self.session = None;
            self.conversation.apply(Event::TurnEnded(TurnEnd::Failed(AgentError::Closed.to_string())));
            cx.notify();
        }
    }

    fn start(&mut self, cx: &mut Context<Self>) -> Result<(), AgentError> {
        let kind = self.conversation.kind;
        let program = self
            .host
            .agents
            .iter()
            .find(|(agent, _)| *agent == kind)
            .map(|(_, program)| program.clone())
            .ok_or_else(|| AgentError::NotFound(format!("{} was not found on this computer", kind.name())))?;
        let options = StartOptions {
            program,
            folder: self.host.folder.clone(),
            model: self.conversation.model.clone(),
            rights: self.conversation.rights,
            resume: self.conversation.session.clone(),
        };
        let (session, events) = (self.host.start)(kind, options)?;
        self.session = Some(session);
        self.pump = Some(cx.spawn(async move |view, cx| {
            while let Ok(event) = events.recv().await {
                let mut batch = vec![event];
                while let Ok(more) = events.try_recv() {
                    batch.push(more);
                }
                if view.update(cx, |view, cx| view.handle(batch, cx)).is_err() {
                    break;
                }
            }
        }));
        Ok(())
    }

    /// Events of one wake-up, drawn in one frame.
    fn handle(&mut self, events: Vec<Event>, cx: &mut Context<Self>) {
        let mut changed = false;
        for event in events {
            match &event {
                Event::Exited { .. } => {
                    self.session = None;
                    changed = true;
                }
                Event::TurnEnded(_) => changed = true,
                _ => {}
            }
            if let Some(next) = self.conversation.apply(event) {
                self.dispatch(next, cx);
            }
        }
        self.sync_list();
        if changed {
            cx.emit(AgentViewEvent::Changed);
        }
        cx.notify();
    }

    fn sync_list(&mut self) {
        let count = self.conversation.turns.len() * 2;
        let old = self.list.item_count();
        if count > old {
            self.list.splice(old..old, count - old);
            if self.tab {
                self.list.scroll_to_reveal_item(count - 1);
            }
        } else if count < old {
            self.list.reset(count);
        }
    }

    fn answer(&mut self, request: String, answer: Answer, cx: &mut Context<Self>) {
        if let Some(session) = &self.session {
            let _ = session.answer(&request, answer);
        }
        self.conversation.answered(&request);
        self.viewing = None;
        cx.notify();
    }

    fn send_answers(&mut self, cx: &mut Context<Self>) {
        let Some((id, choices, fields)) = self.question.take() else { return };
        let lists = choices
            .into_iter()
            .zip(&fields)
            .map(|(mut labels, field)| {
                let other = field.read(cx).text().trim().to_owned();
                if !other.is_empty() {
                    labels.push(other);
                }
                labels
            })
            .collect();
        self.answer(id, Answer::Answers(lists), cx);
    }

    fn choose(&mut self, question: usize, label: String, many: bool, cx: &mut Context<Self>) {
        if let Some((_, choices, _)) = &mut self.question
            && let Some(chosen) = choices.get_mut(question)
        {
            if !many {
                *chosen = vec![label];
            } else if let Some(at) = chosen.iter().position(|known| *known == label) {
                chosen.remove(at);
            } else {
                chosen.push(label);
            }
        }
        cx.notify();
    }

    fn set_rights(&mut self, rights: Rights, cx: &mut Context<Self>) {
        self.conversation.rights = rights;
        if let Some(session) = &self.session {
            let _ = session.set_rights(rights);
        }
        self.menu = None;
        cx.notify();
    }

    fn set_model(&mut self, model: Option<String>, cx: &mut Context<Self>) {
        if let Some(session) = &self.session {
            let _ = session.set_model(model.as_deref());
        }
        self.conversation.model = model;
        self.menu = None;
        cx.notify();
    }

    fn next_agent(&mut self, cx: &mut Context<Self>) {
        if !self.conversation.turns.is_empty() {
            return;
        }
        let kinds: Vec<AgentKind> = self.host.agents.iter().map(|(kind, _)| *kind).collect();
        let at = kinds.iter().position(|kind| *kind == self.conversation.kind).map_or(0, |at| at + 1);
        if let Some(kind) = kinds.get(at % kinds.len().max(1)) {
            self.conversation.kind = *kind;
        }
        cx.notify();
    }

    fn reader(&mut self, turn: usize, cx: &mut Context<Self>) -> Option<Entity<Editor>> {
        let text = self.conversation.turns.get(turn)?.text.clone();
        if self.readers.len() <= turn {
            self.readers.resize(turn + 1, None);
        }
        let slot = self.readers.get_mut(turn)?;
        if let Some(editor) = slot {
            if editor.read(cx).text() != text {
                editor.update(cx, |editor, cx| editor.set_text(text, cx));
            }
            return Some(editor.clone());
        }
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(text, cx);
            editor.set_scale(ANSWER_FONT / f32::from(FONT_TEXT), cx);
            editor.set_mode(Mode::Reading, cx);
            editor
        });
        cx.subscribe(&editor, |_, _, event, cx| match event {
            EditorEvent::OpenLink(link) => {
                let mut target = link.target.clone();
                if let Some(heading) = &link.heading {
                    target.push('#');
                    target.push_str(heading);
                }
                cx.emit(AgentViewEvent::OpenLink { target, new_tab: false });
            }
            EditorEvent::OpenUrl(url) => cx.emit(AgentViewEvent::OpenUrl(url.clone().into())),
            _ => {}
        })
        .detach();
        *slot = Some(editor.clone());
        Some(editor)
    }
}

/// A file inside the vault by its name, one outside by its whole path.
fn name(path: &Path, folder: &Path) -> String {
    match path.strip_prefix(folder) {
        Ok(_) => path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default(),
        Err(_) => path.display().to_string(),
    }
}

/// "Tasks / Next week" for a file inside the vault.
fn crumbs(path: &Path, folder: &Path) -> String {
    match path.strip_prefix(folder) {
        Ok(relative) => {
            let relative = relative.with_extension("");
            relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" / ")
        }
        Err(_) => path.display().to_string(),
    }
}

fn step_icon(step: &StepKind) -> IconName {
    match step {
        StepKind::Read(_) => IconName::FileText,
        StepKind::Edit(_) | StepKind::Write(_) => IconName::Edit,
        StepKind::Search(_) => IconName::Search,
        StepKind::Run(_) => IconName::Terminal,
        StepKind::Web(_) => IconName::Globe,
        StepKind::Other(_) => IconName::Gear,
    }
}

/// "Read The cast"; with `doing`, "Reading The cast".
fn step_label(step: &StepKind, folder: &Path, doing: bool) -> String {
    let (verb, ing, what) = match step {
        StepKind::Read(path) => ("Read", "Reading", name(path, folder)),
        StepKind::Edit(path) => ("Edit", "Editing", name(path, folder)),
        StepKind::Write(path) => ("Write", "Writing", name(path, folder)),
        StepKind::Search(text) => ("Search", "Searching", text.clone()),
        StepKind::Run(text) => ("Run", "Running", text.clone()),
        StepKind::Web(text) => ("Look up", "Looking up", text.clone()),
        StepKind::Other(text) => ("Use", "Using", text.clone()),
    };
    let what: String = what.lines().next().unwrap_or_default().chars().take(80).collect();
    format!("{} {what}", if doing { ing } else { verb })
}

fn duration(seconds: u64) -> String {
    if seconds < 60 { format!("{seconds}s") } else { format!("{}m {}s", seconds / 60, seconds % 60) }
}

fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_secs())
}

fn named(element: Div, key: impl Into<String>) -> Stateful<Div> {
    let id = key.into();
    let selector = id.clone();
    element.id(SharedString::from(id)).debug_selector(move || selector)
}

fn button(key: impl Into<String>, label: &str, background: Hsla, color: Hsla) -> Stateful<Div> {
    named(div(), key)
        .flex()
        .flex_none()
        .items_center()
        .h(px(26.))
        .px(px(11.))
        .rounded(RADIUS_S)
        .bg(background)
        .text_color(color)
        .cursor_pointer()
        .child(label.to_owned())
}

/// The editor's own room taken back: a box of `lines` lines of text.
fn editor_box(editor: Entity<Editor>, lines: usize) -> Div {
    let height = lines.max(1) as f32 * ANSWER_LINE;
    div().h(px(height)).child(div().m(px(-EDITOR_PADDING)).h(px(height + 2. * EDITOR_PADDING)).child(editor))
}

/// How many lines a text takes at `width`; Markdown is drawn a little shorter than its source, so this errs high.
fn lines_of(text: &str, width: f32) -> usize {
    let per_line = ((width / (ANSWER_FONT * 0.5)).floor() as usize).max(8);
    let mut lines: usize = text.lines().map(|line| line.chars().count().div_ceil(per_line).max(1)).sum();
    if text.ends_with('\n') {
        lines += 1;
    }
    lines
}

fn diff_block(change: &Change, folder: &Path, cx: &App) -> Div {
    let t = theme(cx);
    let lines = diff(change.before.as_deref().unwrap_or_default(), &change.after, 3);
    let green = t.hue(Hue::Green).opacity(0.13);
    let red = t.hue(Hue::Red).opacity(0.13);
    div()
        .border_t_1()
        .border_color(t.border)
        .child(
            div()
                .px(px(13.))
                .py(px(7.))
                .text_color(t.text_muted)
                .text_size(FONT_UI_SMALLER)
                .child(crumbs(&change.path, folder)),
        )
        .child(div().font_family(MONOSPACE).text_size(px(12.)).pb(px(4.)).children(lines.into_iter().map(|line| {
            let row = div().px(px(13.)).whitespace_nowrap().overflow_hidden();
            match line {
                DiffLine::Same(text) => row.child(format!("  {text}")),
                DiffLine::Added(text) => row.bg(green).child(format!("+ {text}")),
                DiffLine::Removed(text) => row.bg(red).child(format!("\u{2212} {text}")),
                DiffLine::Gap(count) => row.text_color(t.text_faint).child(format!("\u{2026} {count} lines")),
            }
        })))
}

fn counts_label(added: usize, removed: usize, cx: &App) -> Div {
    let t = theme(cx);
    div()
        .flex()
        .gap(px(6.))
        .child(div().text_color(t.success).child(format!("+{added}")))
        .child(div().text_color(t.error).child(format!("\u{2212}{removed}")))
}

impl AgentView {
    fn user_message(&self, turn: &Turn, cx: &App) -> AnyElement {
        let t = theme(cx);
        div()
            .flex()
            .justify_end()
            .child(
                div()
                    .max_w(relative(0.84))
                    .bg(t.control)
                    .rounded(RADIUS_L)
                    .px(px(13.))
                    .py(px(9.))
                    .text_size(px(14.))
                    .when(!turn.attached.is_empty(), |bubble| {
                        bubble.child(
                            div()
                                .text_size(FONT_UI_SMALLER)
                                .text_color(t.text_muted)
                                .child(turn.attached.join(" \u{b7} ")),
                        )
                    })
                    .child(turn.message.clone()),
            )
            .into_any_element()
    }

    fn card(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let Some(turn) = self.conversation.turns.get(index).cloned() else { return div().into_any_element() };
        let folder = self.host.folder.clone();
        let running = turn.end.is_none();
        let open = running || self.open_steps.contains(&index);
        let waiting: Vec<String> = turn.requests.iter().filter_map(|request| request.step.clone()).collect();
        let seconds = if running { now().saturating_sub(turn.started) } else { turn.seconds };
        let reader = if turn.text.is_empty() { None } else { self.reader(index, cx) };
        let width = self.width.get() - 2. * 13. - 2. * 14.;
        let cx = &*cx;
        let t = theme(cx);

        let mut head = named(div(), format!("agent-card-head-{index}"))
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(13.))
            .py(px(9.))
            .text_color(t.text_muted)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                if !this.open_steps.remove(&index) {
                    this.open_steps.insert(index);
                }
                cx.notify();
            }));
        if running {
            let doing = turn
                .steps
                .iter()
                .rev()
                .find(|step| step.done.is_none())
                .map_or_else(|| "Thinking".to_owned(), |step| step_label(&step.step, &folder, true));
            head = head
                .child(div().flex_none().size(px(8.)).rounded(px(4.)).bg(t.accent))
                .child(div().text_color(t.text).overflow_hidden().whitespace_nowrap().child(doing));
        } else {
            head = head.child(div().overflow_hidden().whitespace_nowrap().child(summary(&turn)));
        }
        head = head.child(div().flex_1()).child(duration(seconds)).child(
            icon(if open { IconName::ChevronDown } else { IconName::ChevronRight })
                .size(px(12.))
                .text_color(t.text_muted),
        );

        let steps = div().px(px(13.)).pb(px(10.)).flex().flex_col().gap(px(6.)).text_color(t.text_muted).children(
            turn.steps.iter().map(|step| {
                let active = step.done.is_none() && running;
                let waits = waiting.contains(&step.id);
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .when(active, |row| row.text_color(t.text))
                    .child(icon(step_icon(&step.step)).size(px(13.)).text_color(if active {
                        t.text
                    } else {
                        t.text_muted
                    }))
                    .child(div().overflow_hidden().whitespace_nowrap().child(step_label(&step.step, &folder, false)))
                    .when(waits, |row| row.child(div().text_color(t.text_faint).child("waits for you")))
            }),
        );

        let mut card = div()
            .border_1()
            .border_color(t.border)
            .rounded(RADIUS_L)
            .bg(t.background)
            .overflow_hidden()
            .text_size(FONT_UI_SMALL)
            .child(head)
            .when(open && !turn.steps.is_empty(), |card| card.child(steps));
        if let Some(reader) = reader {
            card = card
                .child(div().px(px(13.)).pt(px(4.)).pb(px(12.)).child(editor_box(reader, lines_of(&turn.text, width))));
        }
        match &turn.end {
            Some(TurnEnd::Failed(sentence)) => {
                card = card.child(div().px(px(13.)).pb(px(12.)).text_color(t.error).child(sentence.clone()));
            }
            Some(TurnEnd::Stopped) => {
                card = card.child(div().px(px(13.)).pb(px(12.)).text_color(t.text_faint).child("Stopped"));
            }
            _ => {}
        }
        if !running && !turn.changes.is_empty() {
            let (added, removed) = turn.changes.iter().fold((0, 0), |(a, r), change| {
                let (add, rem) = counts(change.before.as_deref().unwrap_or_default(), &change.after);
                (a + add, r + rem)
            });
            let notes = turn.changes.iter().all(|change| change.path.extension().is_some_and(|ext| ext == "md"));
            let count = turn.changes.len();
            let label = match (count, notes) {
                (1, true) => "1 changed note".to_owned(),
                (_, true) => format!("{count} changed notes"),
                (1, false) => "1 changed file".to_owned(),
                (_, false) => format!("{count} changed files"),
            };
            let diff_open = self.open_diff.contains(&index);
            let mut row = div()
                .flex()
                .items_center()
                .gap(px(8.))
                .border_t_1()
                .border_color(t.border)
                .px(px(13.))
                .py(px(9.))
                .child(icon(IconName::SourceControl).size(px(14.)).text_color(t.text_muted))
                .child(div().font_weight(FontWeight::MEDIUM).child(label))
                .child(div().flex_1())
                .child(counts_label(added, removed, cx));
            row = if turn.undone {
                row.child(div().text_color(t.text_muted).child("Undone"))
            } else {
                row.child(button(format!("agent-undo-{index}"), "Undo", t.control, t.text).on_click(cx.listener(
                    move |this, _: &ClickEvent, _, cx| {
                        if let Some(turn) = this.conversation.turns.get_mut(index) {
                            turn.undone = true;
                        }
                        cx.emit(AgentViewEvent::Undo { turn: index });
                        cx.emit(AgentViewEvent::Changed);
                        cx.notify();
                    },
                )))
            };
            row = row.child(
                named(div(), format!("agent-diff-{index}"))
                    .cursor_pointer()
                    .child(
                        icon(if diff_open { IconName::ChevronUp } else { IconName::ChevronDown })
                            .size(px(12.))
                            .text_color(t.text_muted),
                    )
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        if !this.open_diff.remove(&index) {
                            this.open_diff.insert(index);
                        }
                        cx.notify();
                    })),
            );
            card = card.child(row);
            if diff_open {
                card = card.children(turn.changes.iter().map(|change| diff_block(change, &folder, cx)));
            }
        }
        card.into_any_element()
    }

    fn item(&mut self, index: usize, cx: &mut Context<Self>) -> AnyElement {
        let turn = index / 2;
        let content = if index.is_multiple_of(2) {
            match self.conversation.turns.get(turn) {
                Some(turn) => self.user_message(turn, cx),
                None => div().into_any_element(),
            }
        } else {
            self.card(turn, cx)
        };
        div()
            .w_full()
            .flex()
            .justify_center()
            .px(px(14.))
            .pt(px(if index == 0 { 16. } else { 0. }))
            .pb(px(14.))
            .child(div().w_full().when(self.tab, |column| column.max_w(px(TAB_WIDTH))).child(content))
            .into_any_element()
    }

    fn approval(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let turn = self.conversation.turns.last()?;
        let request: Request = turn.requests.first()?.clone();
        let total = turn.requests.len();
        let folder = self.host.folder.clone();
        if let Ask::Questions(questions) = &request.ask
            && self.question.as_ref().is_none_or(|(id, _, _)| *id != request.id)
        {
            let fields = questions
                .iter()
                .map(|_| cx.new(|cx| Editor::single_line(String::new(), "Another answer", cx)))
                .collect();
            self.question = Some((request.id.clone(), vec![Vec::new(); questions.len()], fields));
        }
        let cx = &*cx;
        let t = theme(cx);
        let frame = div().border_1().border_color(t.border).rounded(RADIUS_L).bg(t.background).text_size(FONT_UI_SMALL);
        if let Ask::Questions(questions) = &request.ask {
            let (_, choices, fields) = self.question.as_ref()?;
            let mut body = frame.px(px(13.)).py(px(10.)).flex().flex_col().gap(px(8.));
            for (q, question) in questions.iter().enumerate() {
                body = body.child(div().font_weight(FontWeight::SEMIBOLD).child(question.text.clone()));
                for (o, option) in question.options.iter().enumerate() {
                    let chosen = choices.get(q).is_some_and(|chosen| chosen.contains(&option.label));
                    let label = option.label.clone();
                    let many = question.many;
                    body = body.child(
                        named(div(), format!("agent-option-{q}-{o}"))
                            .flex()
                            .items_center()
                            .gap(px(8.))
                            .min_h(px(26.))
                            .px(px(8.))
                            .rounded(RADIUS_S)
                            .cursor_pointer()
                            .when(chosen, |row| row.bg(t.selection))
                            .hover(|row| row.bg(t.surface_hover))
                            .child(
                                icon(if chosen { IconName::Check } else { IconName::CircleLarge })
                                    .size(px(13.))
                                    .text_color(t.text_muted),
                            )
                            .child(option.label.clone())
                            .when(!option.description.is_empty() && option.description != option.label, |row| {
                                row.child(div().text_color(t.text_muted).child(option.description.clone()))
                            })
                            .on_click(
                                cx.listener(move |this, _: &ClickEvent, _, cx| this.choose(q, label.clone(), many, cx)),
                            ),
                    );
                }
                if let Some(field) = fields.get(q) {
                    body = body.child(
                        div()
                            .h(px(28.))
                            .px(px(8.))
                            .rounded(RADIUS_S)
                            .bg(t.control)
                            .flex()
                            .items_center()
                            .child(field.clone()),
                    );
                }
            }
            body = body.child(
                div().flex().justify_end().child(
                    button("agent-answer-send", "Send", t.accent, t.on_accent)
                        .font_weight(FontWeight::SEMIBOLD)
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.send_answers(cx))),
                ),
            );
            return Some(body.into_any_element());
        }

        let viewing = self.viewing.as_deref() == Some(request.id.as_str());
        let what: AnyElement = match &request.ask {
            Ask::Change(change) => {
                let (added, removed) = counts(change.before.as_deref().unwrap_or_default(), &change.after);
                div()
                    .flex()
                    .gap(px(5.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child(if change.before.is_some() { "Edit" } else { "Create" })
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(name(&change.path, &folder)))
                    .child(counts_label(added, removed, cx))
                    .into_any_element()
            }
            Ask::Run { command, .. } => div()
                .flex()
                .gap(px(5.))
                .overflow_hidden()
                .whitespace_nowrap()
                .child("Run")
                .child(
                    div()
                        .font_family(MONOSPACE)
                        .text_size(px(12.))
                        .child(command.lines().next().unwrap_or_default().to_owned()),
                )
                .into_any_element(),
            Ask::Other { name, detail } => div()
                .overflow_hidden()
                .whitespace_nowrap()
                .child(if detail.is_empty() { format!("Use {name}") } else { format!("Use {name}: {detail}") })
                .into_any_element(),
            Ask::Questions(_) => div().into_any_element(),
        };
        let id = request.id.clone();
        let deny_id = request.id.clone();
        let view_id = request.id.clone();
        let mut bar = frame.flex().flex_col().child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .pl(px(13.))
                .pr(px(10.))
                .py(px(9.))
                .child(icon(IconName::Lock).size(px(14.)).text_color(t.text))
                .child(div().flex_1().overflow_hidden().child(what))
                .when(total > 1, |row| row.child(div().text_color(t.text_faint).child(format!("1 of {total}"))))
                .child(
                    named(div(), "agent-view-request")
                        .px(px(6.))
                        .text_color(t.text_muted)
                        .cursor_pointer()
                        .child("View")
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.viewing = if this.viewing.as_deref() == Some(view_id.as_str()) {
                                None
                            } else {
                                Some(view_id.clone())
                            };
                            cx.notify();
                        })),
                )
                .child(button("agent-deny", "Deny", t.control, t.text).on_click(
                    cx.listener(move |this, _: &ClickEvent, _, cx| this.answer(deny_id.clone(), Answer::Deny, cx)),
                ))
                .child(
                    button("agent-allow", "Allow", t.accent, t.on_accent).font_weight(FontWeight::SEMIBOLD).on_click(
                        cx.listener(move |this, _: &ClickEvent, _, cx| this.answer(id.clone(), Answer::Allow, cx)),
                    ),
                ),
        );
        if viewing {
            let detail: AnyElement = match &request.ask {
                Ask::Change(change) => diff_block(change, &folder, cx).into_any_element(),
                Ask::Run { command, note } => div()
                    .border_t_1()
                    .border_color(t.border)
                    .px(px(13.))
                    .py(px(8.))
                    .when(!note.is_empty(), |d| d.child(div().text_color(t.text_muted).child(note.clone())))
                    .child(div().font_family(MONOSPACE).text_size(px(12.)).child(command.clone()))
                    .into_any_element(),
                Ask::Other { detail, .. } => div()
                    .border_t_1()
                    .border_color(t.border)
                    .px(px(13.))
                    .py(px(8.))
                    .child(detail.clone())
                    .into_any_element(),
                Ask::Questions(_) => div().into_any_element(),
            };
            bar = bar.child(named(div(), "agent-request-detail").max_h(px(320.)).overflow_y_scroll().child(detail));
        }
        Some(bar.into_any_element())
    }

    fn queue(&self, cx: &Context<Self>) -> Div {
        let t = theme(cx);
        div().flex().flex_col().children(self.conversation.queue.iter().enumerate().map(|(index, queued)| {
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .h(px(26.))
                .px(px(13.))
                .text_size(FONT_UI_SMALL)
                .text_color(t.text_muted)
                .child(
                    div()
                        .flex_1()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .child(queued.message.lines().next().unwrap_or_default().to_owned()),
                )
                .child(
                    named(div(), format!("agent-unqueue-{index}"))
                        .cursor_pointer()
                        .child(icon(IconName::Close).size(px(12.)).text_color(t.text_muted))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.conversation.unqueue(index);
                            cx.notify();
                        })),
                )
        }))
    }

    fn composer(&self, cx: &Context<Self>) -> Div {
        let t = theme(cx);
        let running = self.conversation.running();
        let text = self.input.read(cx).text().to_owned();
        let chips = div().flex().flex_wrap().gap(px(6.)).pb(px(4.)).children(self.attached.iter().enumerate().map(
            |(index, part)| {
                let glyph = match part {
                    Attached::Note(_) => IconName::FileText,
                    Attached::Lines { .. } => IconName::Quote,
                    Attached::Folder(_) => IconName::Folder,
                };
                let group: SharedString = format!("agent-chip-{index}").into();
                named(div(), format!("agent-chip-{index}"))
                    .group(group.clone())
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .h(px(22.))
                    .px(px(7.))
                    .rounded(RADIUS_S)
                    .bg(t.control)
                    .text_size(FONT_UI_SMALLER)
                    .text_color(t.text_muted)
                    .child(icon(glyph).size(px(12.)).text_color(t.text_muted))
                    .child(part.name())
                    .child(
                        named(div(), format!("agent-chip-remove-{index}"))
                            .cursor_pointer()
                            .child(
                                icon(IconName::Close)
                                    .size(px(12.))
                                    .text_color(Hsla::transparent_black())
                                    .group_hover(group, |style| style.text_color(t.text_muted)),
                            )
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                if index < this.attached.len() {
                                    this.attached.remove(index);
                                }
                                cx.notify();
                            })),
                    )
            },
        ));
        let width = self.width.get() - 2. * 14. - 2. * 12.;
        let lines = lines_of(&text, width).min(INPUT_LINES);
        let placeholder = if running {
            "Add to the queue\u{2026}".to_owned()
        } else {
            format!("Message {}\u{2026}", self.conversation.kind.name())
        };
        let field =
            div().relative().py(px(6.)).child(editor_box(self.input.clone(), lines)).when(text.is_empty(), |field| {
                field.child(
                    div()
                        .absolute()
                        .top(px(6.))
                        .left_0()
                        .text_size(px(14.))
                        .text_color(t.text_faint)
                        .child(placeholder),
                )
            });
        let model_name = match &self.conversation.model {
            None => "Default model".to_owned(),
            Some(id) => self
                .conversation
                .models
                .iter()
                .find(|model| model.id == *id)
                .map_or_else(|| id.clone(), |model| model.name.clone()),
        };
        let chevron = || icon(IconName::ChevronDown).size(px(10.)).text_color(t.text_faint);
        let choosing_agent = self.conversation.turns.is_empty() && self.host.agents.len() > 1;
        let send = named(div(), "agent-send")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .size(px(28.))
            .rounded(RADIUS_M)
            .bg(t.accent)
            .cursor_pointer()
            .child(if running {
                div().size(px(10.)).rounded(px(2.)).bg(t.on_accent).into_any_element()
            } else {
                icon(IconName::ArrowUp).text_color(t.on_accent).into_any_element()
            })
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                if this.conversation.running() {
                    this.stop(cx);
                } else {
                    this.submit(cx);
                }
            }));
        let row = div()
            .flex()
            .items_center()
            .gap(px(14.))
            .text_size(FONT_UI_SMALLER)
            .text_color(t.text_muted)
            .child(
                named(div(), "agent-kind")
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .text_color(t.text)
                    .child(self.conversation.kind.name())
                    .when(choosing_agent, |d| d.cursor_pointer().child(chevron()))
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.next_agent(cx))),
            )
            .child(
                named(div(), "agent-model")
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .cursor_pointer()
                    .child(model_name)
                    .child(chevron())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.menu = if this.menu == Some(Menu::Model) { None } else { Some(Menu::Model) };
                        cx.notify();
                    })),
            )
            .child(
                named(div(), "agent-rights")
                    .flex()
                    .items_center()
                    .gap(px(5.))
                    .cursor_pointer()
                    .child(icon(IconName::Lock).size(px(13.)).text_color(t.text_muted))
                    .child(self.conversation.rights.name())
                    .child(chevron())
                    .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                        this.menu = if this.menu == Some(Menu::Rights) { None } else { Some(Menu::Rights) };
                        cx.notify();
                    })),
            )
            .child(div().flex_1())
            .when_some(self.conversation.context, |row, percent| {
                row.child(div().text_color(t.text_faint).child(format!("{percent}%")))
            })
            .child(send);
        div()
            .relative()
            .border_1()
            .border_color(t.border)
            .rounded(RADIUS_L)
            .bg(t.background)
            .px(px(12.))
            .py(px(10.))
            .flex()
            .flex_col()
            .when(!self.attached.is_empty(), |composer| composer.child(chips))
            .child(field)
            .child(row)
            .when_some(self.menu, |composer, menu| composer.child(self.menu_list(menu, cx)))
    }

    fn menu_list(&self, menu: Menu, cx: &Context<Self>) -> Div {
        let t = theme(cx);
        let entry = |key: String, label: String, chosen: bool| {
            named(div(), key)
                .flex()
                .items_center()
                .gap(px(6.))
                .h(px(26.))
                .px(px(8.))
                .rounded(RADIUS_S)
                .cursor_pointer()
                .hover(|row| row.bg(t.surface_hover))
                .child(icon(IconName::Check).size(px(12.)).text_color(if chosen {
                    t.text
                } else {
                    Hsla::transparent_black()
                }))
                .child(label)
        };
        let mut items = div()
            .absolute()
            .bottom(px(44.))
            .left(px(12.))
            .w(px(220.))
            .p(px(4.))
            .rounded(RADIUS_M)
            .border_1()
            .border_color(t.border)
            .bg(t.surface)
            .shadow_lg()
            .occlude()
            .text_size(FONT_UI_SMALL);
        match menu {
            Menu::Rights => {
                for (index, rights) in [Rights::AskFirst, Rights::EditFreely].into_iter().enumerate() {
                    items = items.child(
                        entry(
                            format!("agent-rights-{index}"),
                            rights.name().to_owned(),
                            self.conversation.rights == rights,
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_rights(rights, cx))),
                    );
                }
            }
            Menu::Model => {
                items = items.child(
                    entry("agent-model-default".into(), "Default model".into(), self.conversation.model.is_none())
                        .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_model(None, cx))),
                );
                for (index, model) in
                    self.conversation.models.iter().enumerate().filter(|(_, model)| model.id != "default")
                {
                    let id = model.id.clone();
                    items = items.child(
                        entry(
                            format!("agent-model-{index}"),
                            model.name.clone(),
                            self.conversation.model.as_deref() == Some(id.as_str()),
                        )
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_model(Some(id.clone()), cx))),
                    );
                }
            }
        }
        items
    }
}

impl Render for AgentView {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let (text, muted) = (theme(cx).text, theme(cx).text_muted);
        let width = self.width.clone();
        let measure =
            canvas(move |bounds, _, _| width.set(f32::from(bounds.size.width)), |_, (), _, _| {}).absolute().inset_0();
        let messages = if self.conversation.turns.is_empty() {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(muted)
                .child("Ask about your vault")
                .into_any_element()
        } else {
            list(self.list.clone(), cx.processor(|this: &mut Self, index, _, cx| this.item(index, cx)))
                .size_full()
                .into_any_element()
        };
        let approval = self.approval(cx);
        let queue = self.queue(cx);
        let composer = self.composer(cx);
        let bottom = div().w_full().flex().justify_center().px(px(14.)).pb(px(14.)).child(
            div()
                .w_full()
                .when(self.tab, |column| column.max_w(px(TAB_WIDTH)))
                .flex()
                .flex_col()
                .when_some(approval, |column, bar| column.child(div().pb(px(8.)).child(bar)))
                .child(queue)
                .child(composer),
        );
        named(div(), "agent-view")
            .key_context("AgentView")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .text_color(text)
            .capture_action(cx.listener(|this, _: &olivin_editor::Enter, window, cx| {
                if this.input.focus_handle(cx).is_focused(window) {
                    cx.stop_propagation();
                    this.submit(cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &olivin_editor::ShiftEnter, window, cx| {
                if this.input.focus_handle(cx).is_focused(window) {
                    cx.stop_propagation();
                    this.input.update(cx, |input, cx| input.insert("\n", cx));
                }
            }))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    if this.menu.take().is_some() {
                        cx.stop_propagation();
                        cx.notify();
                    } else if this.conversation.running() {
                        cx.stop_propagation();
                        this.stop(cx);
                    }
                }
            }))
            .child(div().relative().flex_1().min_h(px(0.)).child(measure).child(messages))
            .child(bottom)
    }
}
