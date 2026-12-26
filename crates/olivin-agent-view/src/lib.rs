//! The agent window: messages, approvals, input. The head (title, conversations, history) is the app's.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use async_channel::Receiver;
use gpui::{
    AnyElement, App, ClickEvent, Context, Corner, Div, DragMoveEvent, Entity, EntityId, EventEmitter, ExternalPaths,
    FocusHandle, Focusable, FontWeight, Hsla, ImgResourceLoader, IntoElement, KeyDownEvent, ListAlignment,
    ListHorizontalSizingBehavior, ListOffset, ListState, MouseButton, MouseDownEvent, MouseUpEvent, ObjectFit,
    PathPromptOptions, Resource, ScrollHandle, ScrollStrategy, SharedString, Stateful, Task, UniformListScrollHandle,
    Window, anchored, canvas, deferred, div, img, list, point, prelude::*, px, relative, uniform_list,
};
use image::{AnimationDecoder, ImageFormat};
use olivin_agents::{
    AgentError, AgentKind, Answer, Ask, Attached, Change, Command, Conversation, DiffLine, Doing, Event, Image, Model,
    Now, Rights, Session, StartOptions, Step, StepKind, Turn, TurnEnd, diff, summary,
};
use olivin_core::{Link, VaultPath};
use olivin_editor::{Attachment, Editor, EditorEvent, Embed, Mode};
use olivin_ui::{
    FONT_TEXT, FONT_UI_SMALL, FONT_UI_SMALLER, Hue, IconName, RADIUS_L, RADIUS_M, RADIUS_S, icon, theme, tooltip,
};

#[cfg(test)]
mod ui_tests;

/// Asks for files to attach: the file dialog in the app, a list in a test.
type PickFn = Rc<dyn Fn(&mut App) -> Task<Vec<PathBuf>>>;

/// Starts a session: `Session::start` in the app, a scripted session in a test.
pub type StartFn = Rc<dyn Fn(AgentKind, StartOptions) -> Result<(Session, Receiver<Event>), AgentError>>;

/// Finds a file of the vault by the name a link gives.
pub type FindFn = Rc<dyn Fn(&str, &App) -> Option<PathBuf>>;

/// The model and the level of a conversation; `None`: the program's own choice.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    pub model: Option<String>,
    pub effort: Option<String>,
}

/// What the app knows.
#[derive(Clone)]
pub struct Host {
    /// The vault folder: the agent works there.
    pub folder: PathBuf,
    /// A folder of the app, outside the vault, for a file a program needs.
    pub data: PathBuf,
    /// The agents that are on, with their programs.
    pub agents: Vec<(AgentKind, PathBuf)>,
    /// The models each agent's program named last: choosing an agent before the first message offers them.
    pub models: Vec<(AgentKind, Vec<Model>)>,
    /// The rights the user chose last, in any conversation; `None`: never chosen.
    pub rights: Option<Rights>,
    /// The model and the level the user chose last for each agent.
    pub chosen: Vec<(AgentKind, Chosen)>,
    pub start: StartFn,
    /// The picture of the vault that an answer names without its folder.
    pub find: FindFn,
}

impl Host {
    pub fn new(folder: PathBuf, data: PathBuf, agents: Vec<(AgentKind, PathBuf)>) -> Self {
        Host {
            folder,
            data,
            agents,
            models: Vec::new(),
            rights: None,
            chosen: Vec::new(),
            start: Rc::new(Session::start),
            find: Rc::new(|_, _| None),
        }
    }

    /// What a new conversation with `kind` starts with. A model the program no longer names is left out.
    pub fn chosen(&self, kind: AgentKind) -> Chosen {
        let chosen = self.chosen.iter().find(|(known, _)| *known == kind).map(|(_, chosen)| chosen.clone());
        let mut chosen = chosen.unwrap_or_default();
        let models = self.models.iter().find(|(known, _)| *known == kind).map_or(&[][..], |(_, models)| models);
        if !models.is_empty() && !models.iter().any(|model| Some(&model.id) == chosen.model.as_ref()) {
            chosen.model = None;
        }
        chosen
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
    /// A step of the running turn changed a file.
    Edited,
    /// The user chose what the agent may do: new conversations start with it.
    Rights(Rights),
    /// The user chose the agent, the model or the level: new conversations start with them.
    Chosen(AgentKind, Chosen),
}

const ANSWER_FONT: f32 = 14.;
const ANSWER_LINE: f32 = ANSWER_FONT * 1.5;
const INPUT_LINES: usize = 8;
/// The greatest height of a menu; a longer one scrolls.
pub const MENU_HEIGHT: f32 = 320.;
const TAB_WIDTH: f32 = 760.;
/// After this long without a sign of the agent, the state line says so and offers "Stop".
const SILENT: u64 = 20;
/// The time between two frames of the state line.
const FRAME: Duration = Duration::from_millis(125);
/// The line height of a command and its output.
const OUTPUT_LINE: f32 = 17.;
const OUTPUT_HEIGHT: f32 = 240.;
/// The most a picture that goes along may have, in bytes.
const PICTURE_MAX: u64 = 5 * 1024 * 1024;
/// The longest side of a picture that goes along, in pixels: a larger one is made smaller.
const PICTURE_SIDE: u32 = 2000;
/// The largest file that is read to be made fit, in bytes.
const READ_MAX: u64 = 200 * 1024 * 1024;
/// The width of the button `Add` and the gap between it and the send button.
const ADD_WIDTH: f32 = 22.;
const ADD_GAP: f32 = 8.;
const MONOSPACE: &str = if cfg!(target_os = "macos") {
    "Menlo"
} else if cfg!(target_os = "windows") {
    "Consolas"
} else {
    "DejaVu Sans Mono"
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Menu {
    Agent,
    Model,
    Rights,
}

/// A key on the open list of commands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ListKey {
    Up,
    Down,
    /// Tab and Enter: the chosen command goes into the input.
    Take,
}

/// How the last row of the input shows its menus at the width it has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum RowForm {
    Full,
    Short,
    Icons,
}

/// The lines of an open step, made again only when its command or output changed.
struct Shown {
    source: String,
    /// Each line, and whether it is the command (else the output).
    lines: Rc<Vec<(SharedString, bool)>>,
    longest: usize,
    scroll: UniformListScrollHandle,
}

/// A question request being answered: its id, the labels chosen per question, a field per question.
type QuestionState = (String, Vec<Vec<String>>, Vec<Entity<Editor>>);

/// What the changes of a turn or a request come to, worked out once per change and not in every frame.
struct Worked {
    added: usize,
    removed: usize,
    /// One diff per change, in their order.
    diffs: Vec<Vec<DiffLine>>,
}

impl Worked {
    fn new<'a>(changes: impl IntoIterator<Item = &'a Change>) -> Self {
        let diffs: Vec<Vec<DiffLine>> = changes
            .into_iter()
            .map(|change| {
                diff(change.before.as_deref().unwrap_or_default(), change.after.as_deref().unwrap_or_default(), 3)
            })
            .collect();
        let count = |pick: fn(&DiffLine) -> bool| diffs.iter().flatten().filter(|line| pick(line)).count();
        Worked {
            added: count(|line| matches!(line, DiffLine::Added(_))),
            removed: count(|line| matches!(line, DiffLine::Removed(_))),
            diffs,
        }
    }
}

pub struct AgentView {
    conversation: Conversation,
    session: Option<Session>,
    host: Host,
    input: Entity<Editor>,
    readers: Vec<Option<Entity<Editor>>>,
    list: ListState,
    /// The user scrolled the messages since the last frame.
    scrolled: Rc<Cell<bool>>,
    /// New text keeps the end in view: the user did not scroll up.
    follow: bool,
    focus: FocusHandle,
    /// Turns whose steps are shown after they ended.
    open_steps: HashSet<usize>,
    /// Steps whose command and output are shown, by turn and step id.
    open_outputs: HashMap<(usize, String), Shown>,
    /// Turns whose diff is shown.
    open_diff: HashSet<usize>,
    /// The request whose diff or command the approval bar shows.
    viewing: Option<String>,
    /// The question request being answered: its id, the labels chosen per question, a field per question.
    question: Option<QuestionState>,
    menu: Option<Menu>,
    pump: Option<Task<()>>,
    /// Only while a turn runs.
    clock: Option<Task<()>>,
    tab: bool,
    width: Rc<Cell<f32>>,
    height: Rc<Cell<f32>>,
    /// The picture shown large over the view.
    large: Option<PathBuf>,
    /// The files dragged over the view from outside, while they are.
    dragged: Option<Vec<PathBuf>>,
    pick: PickFn,
    /// The vault folder as the host names it and with its links followed: the program names the real path.
    folders: Places,
    /// The parts the app last said go along: the active tab and its selection.
    context: Vec<Attached>,
    /// Chips the user took away; they stay away until the message is sent.
    removed: Vec<Attached>,
    /// The note or the widget that went along with the message before: it does not go along again.
    last_note: Option<Attached>,
    /// The counts and diffs of ended turns, by turn.
    worked: HashMap<usize, Rc<Worked>>,
    /// The counts and diff of the request in the approval bar, by its id.
    asked: Option<(String, Rc<Worked>)>,
    /// Pictures, notes and folders the user pasted or dropped for the next message.
    added: Vec<Attached>,
    /// Why a pasted or dropped file does not go along.
    notice: Option<String>,
    /// The process was started before the message, once per agent: one that ends at once is not started at every key.
    warmed: bool,
    /// The pictures of the last turn, the one with this count, are being read: the program has no message yet.
    reading: Option<usize>,
    /// The turn during which the program could not take a message into it.
    steer_refused: Option<usize>,
    /// The chosen entry of the list of commands, among those that fit.
    command_pick: usize,
    /// Escape closed the list of commands until the input changes.
    commands_closed: bool,
    commands_scroll: ScrollHandle,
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
            editor.set_bare(true, cx);
            editor
        });
        cx.subscribe(&input, |this, _, event, cx| match event {
            EditorEvent::Changed => {
                this.commands_closed = false;
                this.command_pick = 0;
                if !this.input.read(cx).text().is_empty() {
                    this.warm(cx);
                }
                cx.notify();
            }
            EditorEvent::Pasted(attachment) => this.paste_picture(attachment, cx),
            EditorEvent::Dropped(paths) => this.drop_files(paths.clone(), cx),
            _ => {}
        })
        .detach();
        let count = conversation.turns.len() * 2;
        let folders = Places::new(&host.folder);
        let list = ListState::new(count, ListAlignment::Top, px(400.));
        let scrolled = Rc::new(Cell::new(false));
        let flag = scrolled.clone();
        list.set_scroll_handler(move |_, _, _| flag.set(true));
        AgentView {
            readers: Vec::new(),
            conversation,
            session: None,
            host,
            input,
            list,
            scrolled,
            follow: true,
            focus: cx.focus_handle(),
            open_steps: HashSet::new(),
            open_outputs: HashMap::new(),
            open_diff: HashSet::new(),
            viewing: None,
            question: None,
            menu: None,
            pump: None,
            clock: None,
            tab: false,
            width: Rc::new(Cell::new(400.)),
            height: Rc::new(Cell::new(600.)),
            large: None,
            dragged: None,
            pick: Rc::new(ask_paths),
            folders,
            context: Vec::new(),
            removed: Vec::new(),
            last_note: None,
            worked: HashMap::new(),
            asked: None,
            added: Vec::new(),
            notice: None,
            warmed: false,
            reading: None,
            steer_refused: None,
            command_pick: 0,
            commands_closed: false,
            commands_scroll: ScrollHandle::new(),
        }
    }

    pub fn conversation(&self) -> &Conversation {
        &self.conversation
    }

    /// What may go along with the next message: the active tab and its selection. The app calls it whenever they
    /// may have changed.
    pub fn attach(&mut self, attached: Vec<Attached>, cx: &mut Context<Self>) {
        if attached != self.context {
            self.context = attached;
            cx.notify();
        }
    }

    /// The chips: what may go along, without those the user took away and the note or widget of the message
    /// before, then what the user pasted or dropped. A widget with new errors has other chips, so it goes again.
    fn chips(&self) -> Vec<Attached> {
        self.context
            .iter()
            .filter(|part| !self.removed.contains(part) && self.last_note.as_ref() != Some(*part))
            .chain(&self.added)
            .cloned()
            .collect()
    }

    /// A pasted picture is made fit off the main thread and goes along as a chip.
    fn paste_picture(&mut self, attachment: &Attachment, cx: &mut Context<Self>) {
        let (name, bytes, data) = (attachment.name.clone(), attachment.bytes.clone(), self.host.data.clone());
        let made = cx.background_executor().spawn(async move { fit_picture(&name, &bytes, None, &data) });
        cx.spawn(async move |view, cx| {
            let made = made.await;
            let _ = view.update(cx, |view, cx| match made {
                Ok(file) => view.add(vec![Attached::Image(file)], Vec::new(), cx),
                Err(sentence) => view.add(Vec::new(), vec![sentence], cx),
            });
        })
        .detach();
    }

    /// Dropped or chosen pictures go along, made fit, and notes and folders of the vault; they are looked at off the
    /// main thread.
    fn drop_files(&mut self, paths: Vec<PathBuf>, cx: &mut Context<Self>) {
        let (folder, data) = (self.host.folder.clone(), self.host.data.clone());
        let look = cx.background_executor().spawn(async move {
            let mut parts = Vec::new();
            let mut refused = Vec::new();
            for path in paths {
                match dropped(&path, &folder, &data) {
                    Ok(part) => parts.push(part),
                    Err(sentence) => refused.push(sentence),
                }
            }
            (parts, refused)
        });
        cx.spawn(async move |view, cx| {
            let (parts, refused) = look.await;
            let _ = view.update(cx, |view, cx| view.add(parts, refused, cx));
        })
        .detach();
    }

    /// The button `Add`: the files chosen in the dialog go along as dropped files do.
    fn pick_files(&mut self, cx: &mut Context<Self>) {
        let paths = (self.pick)(cx);
        cx.spawn(async move |view, cx| {
            let paths = paths.await;
            if !paths.is_empty() {
                let _ = view.update(cx, |view, cx| view.drop_files(paths, cx));
            }
        })
        .detach();
    }

    fn add(&mut self, parts: Vec<Attached>, refused: Vec<String>, cx: &mut Context<Self>) {
        for part in parts {
            if !self.added.contains(&part) {
                self.added.push(part);
            }
        }
        self.notice = (!refused.is_empty()).then(|| refused.join("\n"));
        cx.notify();
    }

    /// Shows `path` large over the view; the view takes the focus, so that Escape reaches it.
    fn enlarge(&mut self, path: PathBuf, window: &mut Window, cx: &mut Context<Self>) {
        self.large = Some(path);
        if !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus);
        }
        cx.notify();
    }

    /// Summarizes the conversation in a turn without a message: only between two turns, after the first.
    pub fn compact(&mut self, cx: &mut Context<Self>) {
        if !self.can_compact() || !self.conversation.compact() {
            return;
        }
        let started = if self.session.is_none() { self.start(cx) } else { Ok(()) };
        let sent = started.and_then(|()| self.session.as_ref().map_or(Err(AgentError::Closed), Session::compact));
        if let Err(error) = sent {
            self.fail(error, cx);
        }
        self.follow = true;
        self.sync_list();
        cx.emit(AgentViewEvent::Changed);
        cx.notify();
    }

    /// No turn runs and the conversation has one: it can be summarized.
    pub fn can_compact(&self) -> bool {
        !self.conversation.running() && !self.conversation.turns.is_empty()
    }

    /// The app undid files of `turn`: its row says "Undone".
    pub fn undone(&mut self, turn: usize, cx: &mut Context<Self>) {
        if let Some(turn) = self.conversation.turns.get_mut(turn) {
            turn.undone = true;
            cx.emit(AgentViewEvent::Changed);
            cx.notify();
        }
    }

    /// A waiting message goes into the running turn, after `BeforeSend`, as a message does.
    fn steer(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(text) = self.conversation.queued_text(index) else { return };
        cx.emit(AgentViewEvent::BeforeSend);
        let view = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = view.update(cx, |view, cx| {
                let taken = view.conversation.running()
                    && view.session.as_ref().is_some_and(|session| session.steer(&text).unwrap_or(false));
                view.steered(index, taken, cx);
            });
        });
    }

    /// `taken`: the message leaves the queue and stands under the message of the turn; else a sentence says that it
    /// waits for the end of the turn.
    fn steered(&mut self, index: usize, taken: bool, cx: &mut Context<Self>) {
        if taken {
            if let Some(message) = self.conversation.unqueue(index) {
                self.conversation.steered(message);
            }
            cx.emit(AgentViewEvent::Changed);
        } else if self.conversation.running() {
            self.steer_refused = self.conversation.turns.len().checked_sub(1);
        }
        cx.notify();
    }

    fn set_effort(&mut self, effort: Option<String>, cx: &mut Context<Self>) {
        if let Some(session) = &self.session {
            let _ = session.set_effort(effort.as_deref());
        }
        self.conversation.effort = effort;
        self.menu = None;
        self.tell_chosen(cx);
        cx.notify();
    }

    /// The commands that fit the input, by their index: while it is "/" and a word, those whose name starts with
    /// the word first, then those that hold it. Empty: no list.
    fn command_matches(&self, cx: &App) -> Vec<usize> {
        if self.commands_closed {
            return Vec::new();
        }
        matching(&self.conversation.commands, self.input.read(cx).text())
    }

    /// Up, Down, Tab and Enter while the list of commands is open act on the list; `false`: it is not open.
    fn command_key(&mut self, key: ListKey, window: &Window, cx: &mut Context<Self>) -> bool {
        if !self.input.focus_handle(cx).is_focused(window) {
            return false;
        }
        let matches = self.command_matches(cx);
        let Some(last) = matches.len().checked_sub(1) else { return false };
        let pick = self.command_pick.min(last);
        match key {
            ListKey::Up => self.command_pick = pick.checked_sub(1).unwrap_or(last),
            ListKey::Down => self.command_pick = if pick == last { 0 } else { pick + 1 },
            ListKey::Take => {
                if let Some(&command) = matches.get(pick) {
                    self.take_command(command, cx);
                }
            }
        }
        self.commands_scroll.scroll_to_item(self.command_pick);
        cx.notify();
        true
    }

    /// "/name " goes into the input.
    fn take_command(&mut self, command: usize, cx: &mut Context<Self>) {
        let Some(name) = self.conversation.commands.get(command).map(|command| command.name.clone()) else { return };
        self.input.update(cx, |input, cx| {
            input.set_text(String::new(), cx);
            input.insert(&format!("/{name} "), cx);
        });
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

    /// In a tab the messages stand in a column of 760.
    pub fn set_tab(&mut self, tab: bool, cx: &mut Context<Self>) {
        self.tab = tab;
        cx.notify();
    }

    /// The agents that are on may change while the view is open.
    pub fn set_host(&mut self, host: Host, cx: &mut Context<Self>) {
        if host.folder != self.host.folder {
            self.folders = Places::new(&host.folder);
        }
        self.host = host;
        if self.conversation.models.is_empty() {
            self.conversation.models = self.known_models();
        }
        cx.notify();
    }

    /// The input of the view, for focusing it.
    pub fn input(&self) -> &Entity<Editor> {
        &self.input
    }

    /// Olivine itself wrote a file of the vault: this is no change of the agent.
    pub fn saved(&self, path: &Path, text: &str) {
        if let Some(session) = &self.session {
            session.saved(path, text);
        }
    }

    /// Stops a running turn; the process stays.
    pub fn stop(&mut self, cx: &mut Context<Self>) {
        if self.reading.take().is_some() {
            if let Some(next) = self.conversation.apply(Event::TurnEnded(TurnEnd::Stopped)) {
                self.dispatch(next, cx);
                self.sync_list();
            }
            cx.emit(AgentViewEvent::Changed);
            cx.notify();
            return;
        }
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
        let attached = self.chips();
        if self.conversation.is_command(&text) {
            // A command takes only its pictures: notes, lines and folders stay for the next message.
            self.added.retain(|part| !matches!(part, Attached::Image(_)));
        } else {
            self.last_note =
                attached.iter().find(|part| matches!(part, Attached::Note(_) | Attached::Widget { .. })).cloned();
            self.removed.clear();
            self.added.clear();
        }
        self.notice = None;
        self.follow = true;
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

    /// The text of the turn that began last; its pictures are read off the main thread first.
    fn transmit(&mut self, text: String, cx: &mut Context<Self>) {
        if self.session.is_none()
            && let Err(error) = self.start(cx)
        {
            return self.fail(error, cx);
        }
        let pictures = self.conversation.turns.last().map(|turn| turn.images.clone()).unwrap_or_default();
        if pictures.is_empty() {
            let sent = self.session.as_ref().map(|session| session.send(&text));
            if let Some(Err(error)) = sent {
                self.fail(error, cx);
            }
            return;
        }
        let turns = self.conversation.turns.len();
        self.reading = Some(turns);
        let read = cx.background_executor().spawn(async move { pictures.into_iter().map(read_picture).collect() });
        cx.spawn(async move |view, cx| {
            let images: Result<Vec<Image>, String> = read.await;
            let _ = view.update(cx, |view, cx| {
                // Stopped while the pictures were read: nothing goes out.
                if view.reading != Some(turns) {
                    return;
                }
                view.reading = None;
                let sent = match images {
                    Ok(images) => view
                        .session
                        .as_ref()
                        .map_or(Err(AgentError::Closed), |session| session.send_with(&text, &images)),
                    Err(sentence) => Err(AgentError::Io(sentence)),
                };
                if let Err(error) = sent {
                    view.fail(error, cx);
                }
            });
        })
        .detach();
    }

    /// The turn fails with `error`; a closed process is started again with the next message.
    fn fail(&mut self, error: AgentError, cx: &mut Context<Self>) {
        if error == AgentError::Closed {
            self.session = None;
        }
        self.conversation.apply(Event::TurnEnded(TurnEnd::Failed(error.to_string())));
        cx.emit(AgentViewEvent::Changed);
        cx.notify();
    }

    /// Starts the process before the message, when the user begins to write or opens the model menu: it names the levels
    /// of thinking and the commands then. No message goes out. What fails here is told when the message is sent.
    fn warm(&mut self, cx: &mut Context<Self>) {
        if self.session.is_none() && !self.conversation.running() && !std::mem::replace(&mut self.warmed, true) {
            let _ = self.start(cx);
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
            data: self.host.data.clone(),
            model: self.conversation.model.clone(),
            effort: self.conversation.effort.clone(),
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
        let mut edited = false;
        for event in events {
            match &event {
                Event::StepDone { change: Some(_), .. } | Event::Changed(_) => edited = true,
                Event::Exited { .. } => {
                    self.session = None;
                    changed = true;
                }
                Event::TurnEnded(_) => changed = true,
                // A model without the chosen level goes back to the program's own choice.
                Event::Efforts(efforts)
                    if self.conversation.effort.as_ref().is_some_and(|effort| !efforts.contains(effort)) =>
                {
                    self.conversation.effort = None;
                    if let Some(session) = &self.session {
                        let _ = session.set_effort(None);
                    }
                }
                _ => {}
            }
            if let Some(next) = self.conversation.apply(event) {
                self.dispatch(next, cx);
            }
        }
        // Only the last turn changes; its counts are worked out again once.
        if let Some(last) = self.conversation.turns.len().checked_sub(1) {
            self.worked.remove(&last);
        }
        self.sync_list();
        if changed {
            cx.emit(AgentViewEvent::Changed);
        }
        if edited {
            cx.emit(AgentViewEvent::Edited);
        }
        cx.notify();
    }

    fn sync_list(&mut self) {
        let count = self.conversation.turns.len() * 2;
        let old = self.list.item_count();
        if count > old {
            self.list.splice(old..old, count - old);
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
        self.host.rights = Some(rights);
        cx.emit(AgentViewEvent::Rights(rights));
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
        self.tell_chosen(cx);
        cx.notify();
    }

    fn tell_chosen(&self, cx: &mut Context<Self>) {
        let (kind, model, effort) =
            (self.conversation.kind, self.conversation.model.clone(), self.conversation.effort.clone());
        cx.emit(AgentViewEvent::Chosen(kind, Chosen { model, effort }));
    }

    /// The models the app knows for the agent of the conversation.
    fn known_models(&self) -> Vec<Model> {
        let kind = self.conversation.kind;
        self.host.models.iter().find(|(known, _)| *known == kind).map(|(_, models)| models.clone()).unwrap_or_default()
    }

    /// Before the first message: another agent, with its models and what the user chose for it last.
    fn set_agent(&mut self, kind: AgentKind, cx: &mut Context<Self>) {
        self.menu = None;
        if self.conversation.turns.is_empty() && self.conversation.kind != kind {
            // The process of the agent before, if it runs already.
            self.session = None;
            self.pump = None;
            self.warmed = false;
            self.conversation.session = None;
            self.conversation.context = None;
            self.conversation.kind = kind;
            self.conversation.rights = self.host.rights.unwrap_or_else(|| Rights::start(kind));
            self.conversation.models = self.known_models();
            let chosen = self.host.chosen(kind);
            self.conversation.model = chosen.model;
            self.conversation.effort = chosen.effort;
            self.conversation.efforts.clear();
            self.conversation.commands.clear();
            self.tell_chosen(cx);
        }
        cx.notify();
    }

    /// While a turn runs, the view is drawn `FRAME` by `FRAME` for its dots and its clock; otherwise not.
    fn tick(&mut self, cx: &mut Context<Self>) {
        if !self.conversation.running() {
            self.clock = None;
            return;
        }
        if self.clock.is_none() {
            self.clock = Some(cx.spawn(async move |view, cx| {
                loop {
                    cx.background_executor().timer(FRAME).await;
                    let running = view.update(cx, |view, cx| {
                        cx.notify();
                        view.conversation.running()
                    });
                    if !running.unwrap_or(false) {
                        break;
                    }
                }
            }));
        }
    }

    /// New text keeps the end in view, unless the user scrolled up. Whether the user follows is decided when they
    /// scroll, not from the last frame: by then the last card may have grown past the end of the view.
    fn follow_end(&mut self) {
        if self.scrolled.take() {
            let end = self.list.max_offset_for_scrollbar().height;
            self.follow = -self.list.scroll_px_offset_for_scrollbar().y >= end - px(1.);
        }
        if self.follow {
            self.list.scroll_to(ListOffset { item_ix: self.list.item_count(), offset_in_item: px(0.) });
        }
    }

    fn reader(&mut self, turn: usize, cx: &mut Context<Self>) -> Option<Entity<Editor>> {
        let text = self.conversation.turns.get(turn)?.text.clone();
        if self.readers.len() <= turn {
            self.readers.resize(turn + 1, None);
        }
        let slot = self.readers.get_mut(turn)?;
        if let Some(editor) = slot.clone() {
            if editor.read(cx).text() != text {
                editor.update(cx, |editor, cx| editor.set_text(text, cx));
                self.show_embeds(&editor, cx);
            }
            return Some(editor);
        }
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(text, cx);
            editor.set_scale(ANSWER_FONT / f32::from(FONT_TEXT), cx);
            editor.set_mode(Mode::Reading, cx);
            editor.set_bare(true, cx);
            editor
        });
        cx.subscribe(&editor, |this, _, event, cx| match event {
            EditorEvent::OpenPicture(path) => {
                this.large = Some(path.clone());
                cx.notify();
            }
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
        self.show_embeds(&editor, cx);
        Some(editor)
    }

    /// The reading editor of an answer draws the pictures it may show; every other embed stays a box.
    fn show_embeds(&self, editor: &Entity<Editor>, cx: &mut Context<Self>) {
        let embeds = self.answer_embeds(editor.read(cx).embeds(), cx);
        editor.update(cx, |editor, cx| editor.set_embeds(embeds, cx));
    }

    /// The pictures of an answer that are drawn: a file of the vault (the folder of the session) or below
    /// `Host::data`, compared after following links. Any other file and every address of the web is left out.
    fn answer_embeds(&self, links: Vec<Link>, cx: &App) -> Vec<(Link, Embed)> {
        links
            .into_iter()
            .filter_map(|link| {
                let target = Path::new(&link.target);
                let file = if target.is_absolute() { target.to_path_buf() } else { self.host.folder.join(target) };
                picture_mime(&file)?;
                let file = if file.is_file() { file } else { (self.host.find)(&link.target, cx)? };
                let allowed = olivin_agents::relative(&file, &self.host.folder).is_ok()
                    || olivin_agents::relative(&file, &self.host.data).is_ok();
                allowed.then(|| (link, Embed::Image(file)))
            })
            .collect()
    }
}

/// The vault folder, and what each path the agent named is in it: compared after following links, once per path.
struct Places {
    folder: PathBuf,
    known: RefCell<HashMap<PathBuf, Result<PathBuf, PathBuf>>>,
}

impl Places {
    fn new(folder: &Path) -> Self {
        Places { folder: folder.to_path_buf(), known: RefCell::default() }
    }

    /// The path inside the vault; `Err`: outside, with the real path.
    fn inside(&self, path: &Path) -> Result<PathBuf, PathBuf> {
        if let Some(known) = self.known.borrow().get(path) {
            return known.clone();
        }
        let inside = olivin_agents::relative(path, &self.folder);
        self.known.borrow_mut().insert(path.to_path_buf(), inside.clone());
        inside
    }
}

/// A file inside the vault by its name, one outside by its whole path.
fn name(path: &Path, folders: &Places) -> String {
    match folders.inside(path) {
        Ok(inside) => inside.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default(),
        Err(real) => real.display().to_string(),
    }
}

/// "Tasks / Next week" for a file inside the vault.
fn crumbs(path: &Path, folders: &Places) -> String {
    match folders.inside(path) {
        Ok(relative) => {
            let relative = relative.with_extension("");
            relative
                .components()
                .map(|part| part.as_os_str().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
                .join(" / ")
        }
        Err(real) => real.display().to_string(),
    }
}

/// The type of a picture that may go along, by its extension.
fn picture_mime(path: &Path) -> Option<&'static str> {
    match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
        "png" => Some("image/png"),
        "jpg" | "jpeg" => Some("image/jpeg"),
        "gif" => Some("image/gif"),
        "webp" => Some("image/webp"),
        _ => None,
    }
}

/// Whether a file is taken for a picture, by its extension.
fn picture_like(path: &Path) -> bool {
    path.extension().and_then(|ext| ext.to_str()).is_some_and(|ext| {
        ["png", "jpg", "jpeg", "gif", "webp", "tif", "tiff", "bmp", "svg"].contains(&ext.to_ascii_lowercase().as_str())
    })
}

/// What a dropped or chosen file is as a chip: a picture made fit, a note or a folder of the vault; `Err`: the
/// sentence that says why it does not go along. Blocks.
fn dropped(path: &Path, folder: &Path, data: &Path) -> Result<Attached, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    if picture_like(path) {
        let size = std::fs::metadata(path).map_err(|_| format!("{name} could not be read"))?.len();
        if size > READ_MAX {
            return Err(format!("{name} is too large to be read"));
        }
        let bytes = std::fs::read(path).map_err(|_| format!("{name} could not be read"))?;
        return fit_picture(&name, &bytes, Some(path), data).map(Attached::Image);
    }
    let vault =
        olivin_agents::relative(path, folder).ok().and_then(|inside| VaultPath::from_fs(folder, &folder.join(inside)));
    match vault {
        Some(vault) if path.is_dir() => Ok(Attached::Folder(vault)),
        Some(vault) if path.extension().is_some_and(|ext| ext == "md") => Ok(Attached::Note(vault)),
        _ => Err(format!("{name} does not go along: only pictures, and notes and folders of the vault")),
    }
}

/// The file of a picture that goes along: a PNG, JPEG, GIF or WebP within the limits as it is (`file`, when it has
/// the extension of its kind), else made smaller or turned into PNG below `Host::data`. `Err`: the sentence that
/// names it and says why it does not go along. Blocks.
fn fit_picture(name: &str, bytes: &[u8], file: Option<&Path>, data: &Path) -> Result<PathBuf, String> {
    if Path::new(name).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("svg")) {
        return Err(format!("{name} is an SVG: only PNG, JPEG, GIF, WebP, TIFF and BMP pictures go along"));
    }
    let unreadable = || format!("{name} could not be read as a picture");
    let format = image::guess_format(bytes).map_err(|_| unreadable())?;
    let (width, height) =
        image::ImageReader::with_format(Cursor::new(bytes), format).into_dimensions().map_err(|_| unreadable())?;
    let small = bytes.len() as u64 <= PICTURE_MAX && width.max(height) <= PICTURE_SIDE;
    let sent = matches!(format, ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::Gif | ImageFormat::WebP);
    if small && sent {
        if let Some(file) = file.filter(|file| picture_mime(file) == Some(format.to_mime_type())) {
            return Ok(file.to_path_buf());
        }
        return save(name, bytes, format.extensions_str().first().unwrap_or(&"png"), data);
    }
    if !sent && !matches!(format, ImageFormat::Tiff | ImageFormat::Bmp) {
        return Err(format!("{name} is no PNG, JPEG, GIF, WebP, TIFF or BMP picture"));
    }
    if animated(bytes, format) {
        return Err(format!("{name} is an animation larger than 5 MB or 2,000 px"));
    }
    let picture = image::load_from_memory_with_format(bytes, format).map_err(|_| unreadable())?;
    let picture = if width.max(height) > PICTURE_SIDE {
        picture.resize(PICTURE_SIDE, PICTURE_SIDE, image::imageops::FilterType::Triangle)
    } else {
        picture
    };
    let mut png = Vec::new();
    picture.write_to(&mut Cursor::new(&mut png), ImageFormat::Png).map_err(|_| unreadable())?;
    if png.len() as u64 <= PICTURE_MAX {
        return save(name, &png, "png", data);
    }
    // A photo is smaller as JPEG.
    let mut jpeg = Vec::new();
    image::DynamicImage::ImageRgb8(picture.to_rgb8())
        .write_to(&mut Cursor::new(&mut jpeg), ImageFormat::Jpeg)
        .map_err(|_| unreadable())?;
    if jpeg.len() as u64 <= PICTURE_MAX {
        return save(name, &jpeg, "jpg", data);
    }
    Err(format!("{name} is larger than 5 MB even when made smaller"))
}

/// A GIF or WebP of more than one frame.
fn animated(bytes: &[u8], format: ImageFormat) -> bool {
    match format {
        ImageFormat::Gif => image::codecs::gif::GifDecoder::new(Cursor::new(bytes))
            .is_ok_and(|decoder| decoder.into_frames().take(2).count() > 1),
        ImageFormat::WebP => {
            image::codecs::webp::WebPDecoder::new(Cursor::new(bytes)).is_ok_and(|decoder| decoder.has_animation())
        }
        _ => false,
    }
}

/// Writes a picture below `Host::data`. Blocks.
fn save(name: &str, bytes: &[u8], extension: &str, data: &Path) -> Result<PathBuf, String> {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let folder = data.join("pictures");
    let file = folder.join(format!("{}-{}.{extension}", now(), NEXT.fetch_add(1, Ordering::Relaxed)));
    std::fs::create_dir_all(&folder)
        .and_then(|()| std::fs::write(&file, bytes))
        .map(|()| file)
        .map_err(|error| format!("{name} could not be saved: {error}"))
}

/// The file dialog for several pictures, notes and folders.
fn ask_paths(cx: &mut App) -> Task<Vec<PathBuf>> {
    let answer = cx.prompt_for_paths(PathPromptOptions {
        files: true,
        directories: true,
        multiple: true,
        prompt: Some("Attach".into()),
    });
    cx.spawn(async move |_| answer.await.ok().and_then(Result::ok).flatten().unwrap_or_default())
}

/// How a picture fills the room it has.
#[derive(Clone, Copy, PartialEq)]
enum Fit {
    /// As high as the room, cut at the sides where it is wider.
    Cover,
    /// Whole, made smaller where it is larger.
    Contain,
    /// Whole, as large as the room.
    Grow,
}

/// The size a picture is drawn at in a room of `max`: from its own size, decoded once by the asset cache of gpui and
/// off the main thread. `None` while it loads and when it does not load: the view is drawn again once it did.
fn fitted(path: &Path, (width, height): (f32, f32), how: Fit, window: &mut Window, cx: &mut App) -> Option<(f32, f32)> {
    let data = window.use_asset::<ImgResourceLoader>(&Resource::Path(Arc::from(path)), cx)?.ok()?;
    let size = data.size(0);
    let (own_width, own_height) = (size.width.0 as f32, size.height.0 as f32);
    if own_width <= 0. || own_height <= 0. {
        return None;
    }
    Some(match how {
        Fit::Cover => ((height * own_width / own_height).min(width), height),
        Fit::Contain | Fit::Grow => {
            let scale = (width / own_width).min(height / own_height);
            let scale = if how == Fit::Grow { scale } else { scale.min(1.) };
            (own_width * scale, own_height * scale)
        }
    })
}

/// The pictures among the parts of a message.
fn images(parts: &[Attached]) -> impl Iterator<Item = &PathBuf> {
    parts.iter().filter_map(|part| if let Attached::Image(path) = part { Some(path) } else { None })
}

/// The bytes of a picture that goes along. Blocks.
fn read_picture(path: PathBuf) -> Result<Image, String> {
    let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
    let mime = picture_mime(&path).ok_or_else(|| format!("{name} is no PNG, JPEG, GIF or WebP picture"))?;
    let bytes = std::fs::read(&path).map_err(|error| format!("{name} could not be read: {error}"))?;
    if bytes.len() as u64 > PICTURE_MAX {
        return Err(format!("{name} is larger than 5 MB"));
    }
    Ok(Image { path, mime, bytes })
}

/// The commands that fit `text`, "/" and a word, by their index: names that start with the word first, then names
/// that hold it. Empty after the first space.
fn matching(commands: &[Command], text: &str) -> Vec<usize> {
    let Some(word) = text.strip_prefix('/') else { return Vec::new() };
    if word.contains(char::is_whitespace) {
        return Vec::new();
    }
    let word = word.to_lowercase();
    let names: Vec<String> = commands.iter().map(|command| command.name.to_lowercase()).collect();
    let starts = names.iter().enumerate().filter(|(_, name)| name.starts_with(&word)).map(|(at, _)| at);
    let holds =
        names.iter().enumerate().filter(|(_, name)| !name.starts_with(&word) && name.contains(&word)).map(|(at, _)| at);
    starts.chain(holds).collect()
}

/// "high" → "High".
fn capitalized(text: &str) -> String {
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| first.to_uppercase().chain(chars).collect())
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
fn step_label(step: &StepKind, folders: &Places, doing: bool) -> String {
    let (verb, ing, what) = match step {
        StepKind::Read(path) => ("Read", "Reading", name(path, folders)),
        StepKind::Edit(path) => ("Edit", "Editing", name(path, folders)),
        StepKind::Write(path) => ("Write", "Writing", name(path, folders)),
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

/// What a running turn does now, in words, and the reason of a retry; `None` once it ended.
fn now_label(turn: &Turn, agent: &str, folders: &Places) -> Option<(String, Option<String>)> {
    Some(match turn.now()? {
        Now::You => ("Waiting for you".to_owned(), None),
        Now::Step(step) => (step_label(&step.step, folders, true), None),
        // A turn without a message summarizes the conversation.
        Now::Doing(doing) if turn.message.is_empty() && !matches!(doing, Doing::Retry { .. }) => {
            ("Summarizing the conversation".to_owned(), None)
        }
        Now::Doing(doing) => match doing {
            Doing::Waiting => (format!("Waiting for {agent}"), None),
            Doing::Thinking => ("Thinking".to_owned(), None),
            Doing::Writing => ("Writing".to_owned(), None),
            Doing::Working => ("Working".to_owned(), None),
            Doing::Compacting => ("Summarizing the conversation".to_owned(), None),
            Doing::Retry { attempt, of, reason } => {
                let words = if *of == 0 { format!("Retry {attempt}") } else { format!("Retry {attempt} of {of}") };
                (words, (!reason.is_empty()).then(|| reason.clone()))
            }
        },
    })
}

/// How long the agent has said nothing, once that is `SILENT` or more; never while the user or a step is waited for.
fn silent(turn: &Turn, at: u64) -> Option<u64> {
    let quiet = at.saturating_sub(turn.heard);
    (turn.heard > 0 && quiet >= SILENT && matches!(turn.now(), Some(Now::Doing(_)))).then_some(quiet)
}

/// The whole text a step names: its command, search, path.
fn step_text(step: &StepKind) -> String {
    match step {
        StepKind::Read(path) | StepKind::Edit(path) | StepKind::Write(path) => path.display().to_string(),
        StepKind::Search(text) | StepKind::Run(text) | StepKind::Web(text) | StepKind::Other(text) => text.clone(),
    }
}

/// A step has more to show than its row: an output, or a command that its row cuts off.
fn has_detail(step: &Step, row_width: f32) -> bool {
    let text = step_text(&step.step);
    !step.output.is_empty() || text.lines().count() > 1 || text_width(&text) > row_width
}

/// About how wide a text of 12 or 13 px is; a little more rather than less.
fn text_width(text: &str) -> f32 {
    text.chars().count() as f32 * 7.
}

/// The form of the last row of the input at `width`, from the widths of its menus with their names in full, and
/// whether the percentage still fits.
fn row_form(width: f32, menus: [f32; 3], has_percent: bool) -> (RowForm, bool) {
    let gaps = 14. * (menus.len() - 1) as f32;
    // The buttons `Add` and send, the gaps before them, and the percentage with its gap.
    let right = 28. + ADD_GAP + ADD_WIDTH + 14.;
    let percent = if has_percent { 26. + 14. } else { 0. };
    let left = width - right - percent;
    if left >= menus.iter().sum::<f32>() + gaps {
        (RowForm::Full, true)
    } else if left >= 48. * menus.len() as f32 + gaps {
        (RowForm::Short, true)
    } else {
        (RowForm::Icons, width - right >= 13. * menus.len() as f32 + gaps + percent)
    }
}

/// `row_form`, and whether the level of thinking, `level` wide, stands behind the model's name: it goes first when
/// the row gets narrow, before the names shorten.
fn row_layout(width: f32, menus: [f32; 3], level: f32, has_percent: bool) -> (RowForm, bool, bool) {
    let [agent, model, rights] = menus;
    let (form, percent) = row_form(width, [agent, model + level, rights], has_percent);
    if level > 0. && form == RowForm::Full {
        return (form, percent, true);
    }
    let (form, percent) = row_form(width, menus, has_percent);
    (form, percent, false)
}

/// Three dots of 5 that swell one after the other. Drawn from the time, at the pace of `AgentView::tick`: an animation
/// of gpui would draw the whole window at the full rate of the screen for as long as the agent works.
fn dots(accent: Hsla) -> Div {
    let at = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |time| time.as_millis() % 1200) as f32 / 1200.;
    div().flex().flex_none().items_center().gap(px(2.)).children((0..3).map(move |dot| {
        let phase = (at - dot as f32 / 6.).rem_euclid(1.);
        let swell = if phase < 0.5 { (phase * std::f32::consts::TAU).sin().max(0.) } else { 0. };
        div()
            .flex()
            .items_center()
            .justify_center()
            .size(px(7.))
            .child(div().size(px(5. + 2. * swell)).rounded_full().bg(accent.opacity(0.45 + 0.55 * swell)))
    }))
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

/// A press on a menu does not take the focus: what is typed next still goes into the input.
fn keep_focus(_: &MouseDownEvent, window: &mut Window, _: &mut App) {
    window.prevent_default();
}

/// The height of an editor's text from its last layout, `estimate` before it has one, between `min` and `max`.
fn fit(editor: &Editor, estimate: f32, (min, max): (f32, f32)) -> f32 {
    editor.content_height().map_or(estimate, f32::from).clamp(min, max)
}

/// A bare editor in a box as high as its text was in the last frame. When the text came out at another height
/// (headings, tables, code, wide characters), the view is drawn again. `{key}-editor` is the editor's own element.
fn editor_box(
    key: String,
    editor: Entity<Editor>,
    estimate: f32,
    range: (f32, f32),
    view: EntityId,
    cx: &App,
) -> Stateful<Div> {
    let height = fit(editor.read(cx), estimate, range);
    let laid_out = editor.clone();
    let check = canvas(
        |_, _, _| {},
        move |_, (), _, cx| {
            if (fit(laid_out.read(cx), estimate, range) - height).abs() > 0.5 {
                cx.defer(move |cx| cx.notify(view));
            }
        },
    )
    .absolute()
    .size_0();
    let inner = named(div(), format!("{key}-editor")).size_full().child(editor);
    named(div(), key).relative().h(px(height)).child(inner).child(check)
}

/// How many lines a text takes at `width`, before its editor has laid it out.
fn lines_of(text: &str, width: f32) -> usize {
    let per_line = ((width / (ANSWER_FONT * 0.5)).floor() as usize).max(8);
    let mut lines: usize = text.lines().map(|line| line.chars().count().div_ceil(per_line).max(1)).sum();
    if text.ends_with('\n') {
        lines += 1;
    }
    lines
}

fn diff_block(path: &Path, lines: &[DiffLine], folders: &Places, cx: &App) -> Div {
    let t = theme(cx);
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
                .child(crumbs(path, folders)),
        )
        .child(div().font_family(MONOSPACE).text_size(px(12.)).pb(px(4.)).children(lines.iter().map(|line| {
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
    /// A picture in a room of `max`, with its border; a click shows it large. While it loads, and when its file is
    /// gone, its name.
    fn picture(
        key: String,
        path: &Path,
        max: (f32, f32),
        how: Fit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let size = fitted(path, max, how, window, cx);
        let t = theme(cx);
        let open = path.to_path_buf();
        let frame = named(div(), key)
            .flex_none()
            .overflow_hidden()
            .rounded(RADIUS_S)
            .border_1()
            .border_color(t.border)
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, window, cx| this.enlarge(open.clone(), window, cx)));
        match size {
            Some((width, height)) => {
                frame.child(img(path.to_path_buf()).w(px(width)).h(px(height)).object_fit(if how == Fit::Cover {
                    ObjectFit::Cover
                } else {
                    ObjectFit::Contain
                }))
            }
            None => frame
                .max_w(px(max.0))
                .p(px(6.))
                .text_size(FONT_UI_SMALLER)
                .text_color(t.text_muted)
                .truncate()
                .child(path.file_name().unwrap_or_default().to_string_lossy().into_owned()),
        }
    }

    /// The message, its pictures under it, then what the user sent into the running turn.
    fn user_message(&self, index: usize, turn: &Turn, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let pictures: Vec<Stateful<Div>> = turn
            .images
            .iter()
            .enumerate()
            .map(|(at, path)| {
                Self::picture(format!("agent-picture-{index}-{at}"), path, (260., 160.), Fit::Contain, window, cx)
            })
            .collect();
        let t = theme(cx);
        let bubble = |key: String| {
            named(div(), key)
                .max_w(relative(0.84))
                .bg(t.control)
                .rounded(RADIUS_L)
                .px(px(13.))
                .py(px(9.))
                .text_size(px(14.))
        };
        let names: Vec<String> = turn
            .images
            .iter()
            .map(|path| path.file_name().unwrap_or_default().to_string_lossy().into_owned())
            .collect();
        let names: Vec<&str> = turn.attached.iter().filter(|name| !names.contains(name)).map(String::as_str).collect();
        div()
            .flex()
            .flex_col()
            .items_end()
            .gap(px(6.))
            .when(!turn.message.is_empty(), |column| {
                column.child(
                    bubble(format!("agent-message-{index}"))
                        .when(!names.is_empty(), |bubble| {
                            bubble.child(
                                div().text_size(FONT_UI_SMALLER).text_color(t.text_muted).child(names.join(" \u{b7} ")),
                            )
                        })
                        .child(turn.message.clone()),
                )
            })
            .when(!pictures.is_empty(), |column| {
                column.child(div().flex().flex_wrap().justify_end().gap(px(6.)).children(pictures))
            })
            .children(
                turn.steered
                    .iter()
                    .enumerate()
                    .map(|(at, text)| bubble(format!("agent-steered-{index}-{at}")).child(text.clone())),
            )
            .into_any_element()
    }

    /// The picture over the whole view, as large as fits, its name below; a click or Escape closes it.
    fn large_picture(&self, path: &Path, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let room = (self.width.get() - 2. * 24., self.height.get() - 2. * 24. - 28.);
        let size = fitted(path, room, Fit::Grow, window, cx);
        let t = theme(cx);
        let close = |this: &mut Self, _: &ClickEvent, _: &mut Window, cx: &mut Context<Self>| {
            this.large = None;
            cx.notify();
        };
        let overlay = named(div(), "agent-large")
            .absolute()
            .inset_0()
            .occlude()
            .bg(t.background.opacity(0.9))
            .p(px(24.))
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(8.))
            .on_click(cx.listener(close))
            .when_some(size, |overlay, (width, height)| {
                overlay.child(
                    img(path.to_path_buf())
                        .w(px(width))
                        .h(px(height))
                        .rounded(RADIUS_S)
                        .border_1()
                        .border_color(t.border),
                )
            })
            .child(
                div()
                    .text_size(FONT_UI_SMALL)
                    .text_color(t.text_muted)
                    .child(path.file_name().unwrap_or_default().to_string_lossy().into_owned()),
            )
            .child(
                button("agent-large-close", "Close", t.control, t.text)
                    .absolute()
                    .top(px(12.))
                    .right(px(12.))
                    .on_click(cx.listener(close)),
            );
        deferred(overlay).with_priority(3).into_any_element()
    }

    /// The counts and diffs of an ended turn, worked out the first time they are drawn.
    fn worked(&mut self, index: usize) -> Option<Rc<Worked>> {
        let turn = self.conversation.turns.get(index).filter(|turn| turn.end.is_some() && !turn.changes.is_empty())?;
        Some(self.worked.entry(index).or_insert_with(|| Rc::new(Worked::new(&turn.changes))).clone())
    }

    /// The width of the column of messages and of the input.
    fn column(&self) -> f32 {
        let width = self.width.get() - 2. * 14.;
        if self.tab { width.min(TAB_WIDTH) } else { width }
    }

    /// The lines of the open steps of a turn, made again where the command or the output changed.
    fn refresh_outputs(&mut self, index: usize) {
        let Some(turn) = self.conversation.turns.get(index) else { return };
        for ((at, id), shown) in self.open_outputs.iter_mut() {
            if *at != index {
                continue;
            }
            let Some(step) = turn.steps.iter().find(|step| step.id == *id) else { continue };
            let command = step_text(&step.step);
            if shown.source.len() == command.len() + step.output.len()
                && shown.source.starts_with(&command)
                && shown.source.ends_with(&step.output)
            {
                continue;
            }
            let lines: Vec<(SharedString, bool)> = command
                .lines()
                .map(|line| (SharedString::from(line.to_owned()), true))
                .chain(step.output.lines().map(|line| (SharedString::from(line.to_owned()), false)))
                .collect();
            shown.longest =
                lines.iter().enumerate().max_by_key(|(_, (line, _))| line.chars().count()).map_or(0, |(at, _)| at);
            shown.scroll.scroll_to_item(lines.len().saturating_sub(1), ScrollStrategy::Bottom);
            shown.lines = Rc::new(lines);
            shown.source = format!("{command}{}", step.output);
        }
    }

    fn toggle_output(&mut self, index: usize, id: String, cx: &mut Context<Self>) {
        let key = (index, id);
        if self.open_outputs.remove(&key).is_none() {
            let shown = Shown {
                source: String::new(),
                lines: Rc::default(),
                longest: 0,
                scroll: UniformListScrollHandle::new(),
            };
            self.open_outputs.insert(key, shown);
            // An empty source never matches: the first frame makes the lines.
            self.refresh_outputs(index);
        }
        cx.notify();
    }

    /// The whole command and the output of an open step: only the lines in view are laid out.
    fn output_box(&self, index: usize, s: usize, shown: &Shown, cx: &App) -> Stateful<Div> {
        let t = theme(cx);
        let lines = shown.lines.clone();
        let height = (lines.len() as f32 * OUTPUT_LINE).min(OUTPUT_HEIGHT);
        let rows =
            uniform_list(SharedString::from(format!("agent-output-{index}-{s}")), lines.len(), move |range, _, cx| {
                let t = theme(cx);
                range
                    .filter_map(|at| {
                        let (line, command) = lines.get(at)?;
                        Some(
                            named(div(), format!("agent-line-{index}-{s}-{at}"))
                                .h(px(OUTPUT_LINE))
                                .px(px(8.))
                                .whitespace_nowrap()
                                .text_color(if *command { t.text } else { t.text_muted })
                                .child(line.clone()),
                        )
                    })
                    .collect()
            })
            .track_scroll(shown.scroll.clone())
            .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
            .with_width_from_item(Some(shown.longest))
            .h(px(height));
        named(div(), format!("agent-step-detail-{index}-{s}"))
            .mt(px(4.))
            .py(px(4.))
            .rounded(RADIUS_S)
            .bg(t.surface)
            .font_family(MONOSPACE)
            .text_size(px(12.))
            .line_height(px(OUTPUT_LINE))
            .child(rows)
    }

    fn card(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let has_text = self.conversation.turns.get(index).is_some_and(|turn| !turn.text.is_empty());
        let reader = if has_text { self.reader(index, cx) } else { None };
        let worked = self.worked(index);
        self.refresh_outputs(index);
        let view = cx.entity_id();
        let column = self.column();
        let Some(turn) = self.conversation.turns.get(index) else { return div().into_any_element() };
        let folders = &self.folders;
        let running = turn.end.is_none();
        let compaction = turn.message.is_empty();
        let open = running || self.open_steps.contains(&index);
        let waiting: Vec<&str> = turn.requests.iter().filter_map(|request| request.step.as_deref()).collect();
        let width = self.width.get() - 2. * 13. - 2. * 14.;
        // The pictures of each step, under its row; under the head while the steps are folded.
        let mut pictures: Vec<Vec<Stateful<Div>>> = turn
            .steps
            .iter()
            .enumerate()
            .map(|(s, step)| {
                step.pictures
                    .iter()
                    .enumerate()
                    .map(|(at, path)| {
                        let key = format!("agent-step-picture-{index}-{s}-{at}");
                        Self::picture(key, path, (220., 120.), Fit::Contain, window, cx)
                    })
                    .collect()
            })
            .collect();
        let cx = &*cx;
        let t = theme(cx);
        // Where the text of a step begins: after its icon and the gap.
        let shelf = || div().flex().flex_wrap().gap(px(6.)).pl(px(13. + 8.)).pt(px(4.));

        let head = named(div(), format!("agent-card-head-{index}"))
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
            }))
            .child(div().flex_1().min_w(px(0.)).truncate().child(summary(turn)))
            .when(!running, |head| {
                head.child(named(div(), format!("agent-clock-{index}")).flex_none().child(duration(turn.seconds)))
            })
            .child(
                icon(if open { IconName::ChevronDown } else { IconName::ChevronRight })
                    .size(px(12.))
                    .text_color(t.text_muted),
            );

        // The room of a step's label: the card, its padding, the icon and the chevron.
        let row_width = column - 2. - 2. * 13. - 13. - 8. - 20.;
        let folded: Vec<Stateful<Div>> =
            if open { Vec::new() } else { std::mem::take(&mut pictures).into_iter().flatten().collect() };
        let steps = div().px(px(13.)).pb(px(10.)).flex().flex_col().gap(px(6.)).text_color(t.text_muted).children(
            turn.steps.iter().zip(pictures).enumerate().map(|(s, (step, shots))| {
                let active = step.done.is_none() && running;
                let waits = waiting.contains(&step.id.as_str());
                let detail = has_detail(step, row_width);
                let shown = self.open_outputs.get(&(index, step.id.clone()));
                let id = step.id.clone();
                let row =
                    named(div(), format!("agent-step-{index}-{s}"))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .when(active, |row| row.text_color(t.text))
                        .child(icon(step_icon(&step.step)).size(px(13.)).text_color(if active {
                            t.text
                        } else {
                            t.text_muted
                        }))
                        .child(div().min_w(px(0.)).truncate().child(step_label(&step.step, folders, false)))
                        .when(waits, |row| row.child(div().flex_none().text_color(t.text_faint).child("waits for you")))
                        .when(detail, |row| {
                            row.cursor_pointer()
                                .child(div().flex_1())
                                .child(
                                    icon(if shown.is_some() { IconName::ChevronDown } else { IconName::ChevronRight })
                                        .size(px(12.))
                                        .text_color(t.text_muted),
                                )
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.toggle_output(index, id.clone(), cx)
                                }))
                        });
                div()
                    .flex()
                    .flex_col()
                    .child(row)
                    .when_some(shown, |item, shown| item.child(self.output_box(index, s, shown, cx)))
                    .when(!shots.is_empty(), |item| item.child(shelf().children(shots)))
            }),
        );

        let mut card = named(div(), format!("agent-card-{index}"))
            .border_1()
            .border_color(t.border)
            .rounded(RADIUS_L)
            .bg(t.background)
            .overflow_hidden()
            .text_size(FONT_UI_SMALL)
            .when((!running && !compaction) || !turn.steps.is_empty(), |card| card.child(head))
            .when(open && !turn.steps.is_empty(), |card| card.child(steps))
            .when(!folded.is_empty(), |card| {
                card.child(shelf().px(px(13.)).pl(px(13. + 13. + 8.)).pb(px(10.)).children(folded))
            });
        if let Some(reader) = reader {
            let estimate = lines_of(&turn.text, width) as f32 * ANSWER_LINE;
            card = card.child(div().px(px(13.)).pt(px(4.)).pb(px(if running { 6. } else { 12. })).child(editor_box(
                format!("agent-reader-{index}"),
                reader,
                estimate,
                (0., f32::INFINITY),
                view,
                cx,
            )));
        }
        for (n, notice) in turn.notices.iter().enumerate() {
            card = card.child(
                named(div(), format!("agent-notice-{index}-{n}"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(13.))
                    .pb(px(8.))
                    .text_color(t.text_muted)
                    .child(icon(IconName::Info).size(px(13.)).text_color(t.text_muted))
                    .child(div().min_w(px(0.)).child(notice.clone())),
            );
        }
        if let Some((words, reason)) = now_label(turn, self.conversation.kind.name(), folders) {
            let at = now();
            let quiet = silent(turn, at);
            let words = quiet.map_or(words, |quiet| format!("No answer for {quiet} s"));
            card = card.child(
                named(div(), format!("agent-now-{index}"))
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .px(px(13.))
                    .py(px(9.))
                    .text_color(t.text_muted)
                    .child(dots(t.accent))
                    .child(div().min_w(px(0.)).truncate().child(words))
                    .when_some(reason.filter(|_| quiet.is_none()), |line, reason| {
                        line.child(div().min_w(px(0.)).truncate().text_color(t.warning).child(reason))
                    })
                    .child(div().flex_1())
                    .when(quiet.is_some(), |line| {
                        line.child(
                            button(format!("agent-now-stop-{index}"), "Stop", t.control, t.text)
                                .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.stop(cx))),
                        )
                    })
                    .child(
                        named(div(), format!("agent-now-clock-{index}"))
                            .flex_none()
                            .child(duration(at.saturating_sub(turn.started))),
                    ),
            );
        }
        match &turn.end {
            Some(TurnEnd::Failed(sentence)) => {
                card = card.child(div().px(px(13.)).pb(px(12.)).text_color(t.error).child(sentence.clone()));
            }
            Some(TurnEnd::Stopped) => {
                card = card.child(div().px(px(13.)).pb(px(12.)).text_color(t.text_faint).child("Stopped"));
            }
            Some(TurnEnd::Done) if compaction => {
                card = card.child(
                    named(div(), format!("agent-summarized-{index}"))
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .px(px(13.))
                        .py(px(9.))
                        .text_color(t.text_muted)
                        .child(div().flex_1().min_w(px(0.)).truncate().child("Conversation summarized"))
                        .child(div().flex_none().child(duration(turn.seconds))),
                );
            }
            _ => {}
        }
        if let Some(worked) = worked {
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
                .child(div().flex_1().min_w(px(0.)).truncate().font_weight(FontWeight::MEDIUM).child(label))
                .child(counts_label(worked.added, worked.removed, cx).flex_none());
            row = if turn.undone {
                row.child(div().flex_none().text_color(t.text_muted).child("Undone"))
            } else {
                row.child(button(format!("agent-undo-{index}"), "Undo", t.control, t.text).on_click(cx.listener(
                    // The row says "Undone" once the app could undo a file: `AgentView::undone`.
                    move |_, _: &ClickEvent, _, cx| cx.emit(AgentViewEvent::Undo { turn: index }),
                )))
            };
            row = row.child(
                named(div(), format!("agent-diff-{index}"))
                    .flex_none()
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
                card = card.children(
                    turn.changes
                        .iter()
                        .zip(&worked.diffs)
                        .map(|(change, lines)| diff_block(&change.path, lines, folders, cx)),
                );
            }
        }
        card.into_any_element()
    }

    fn item(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) -> AnyElement {
        let turn = index / 2;
        let content = if index.is_multiple_of(2) {
            match self.conversation.turns.get(turn) {
                // A summary of the conversation has no message above its card.
                Some(of) if of.message.is_empty() && of.steered.is_empty() => return div().into_any_element(),
                Some(of) => self.user_message(turn, of, window, cx),
                None => div().into_any_element(),
            }
        } else {
            self.card(turn, window, cx)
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
        let request = self.conversation.turns.last()?.requests.first()?;
        if let Ask::Questions(questions) = &request.ask
            && self.question.as_ref().is_none_or(|(id, _, _)| *id != request.id)
        {
            let fields = questions
                .iter()
                .map(|_| cx.new(|cx| Editor::single_line(String::new(), "Another answer", cx)))
                .collect();
            self.question = Some((request.id.clone(), vec![Vec::new(); questions.len()], fields));
        }
        if let Ask::Change(change) = &request.ask
            && self.asked.as_ref().is_none_or(|(id, _)| *id != request.id)
        {
            self.asked = Some((request.id.clone(), Rc::new(Worked::new([change]))));
        }
        let turn = self.conversation.turns.last()?;
        let request = turn.requests.first()?;
        let total = turn.requests.len();
        let folders = &self.folders;
        let worked = self.asked.as_ref().filter(|(id, _)| *id == request.id).map(|(_, worked)| worked.clone());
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
            Ask::Change(change) => div()
                .flex()
                .gap(px(5.))
                .overflow_hidden()
                .whitespace_nowrap()
                .child(match (&change.before, &change.after) {
                    (_, None) => "Delete",
                    (None, _) => "Create",
                    _ => "Edit",
                })
                .child(div().font_weight(FontWeight::SEMIBOLD).child(name(&change.path, folders)))
                .when_some(worked.as_ref(), |row, worked| row.child(counts_label(worked.added, worked.removed, cx)))
                .into_any_element(),
            Ask::Run { command, .. } => {
                let mut lines = command.lines();
                let first = lines.next().unwrap_or_default().to_owned();
                let more = lines.count();
                div()
                    .flex()
                    .gap(px(5.))
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .child("Run")
                    .child(div().font_family(MONOSPACE).text_size(px(12.)).overflow_hidden().child(first))
                    .when(more > 0, |row| {
                        row.child(
                            named(div(), "agent-request-more").flex_none().text_color(t.warning).child(if more == 1 {
                                "+1 line".to_owned()
                            } else {
                                format!("+{more} lines")
                            }),
                        )
                    })
                    .into_any_element()
            }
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
        let buttons = div()
            .flex()
            .flex_none()
            .items_center()
            .gap(px(8.))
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
            );
        // Too narrow for what is asked and the buttons in one row: the buttons go below it.
        let narrow = self.column() < 360.;
        let asked = div()
            .flex()
            .items_center()
            .gap(px(8.))
            .pl(px(13.))
            .pr(px(10.))
            .py(px(9.))
            .child(icon(IconName::Lock).size(px(14.)).text_color(t.text))
            .child(div().flex_1().min_w(px(0.)).overflow_hidden().child(what))
            .when(total > 1, |row| {
                row.child(div().flex_none().text_color(t.text_faint).child(format!("1 of {total}")))
            });
        let mut bar = frame.flex().flex_col().map(|bar| {
            if narrow {
                bar.child(asked).child(div().flex().justify_end().pr(px(10.)).pb(px(9.)).child(buttons))
            } else {
                bar.child(asked.child(buttons))
            }
        });
        if viewing {
            let detail: AnyElement = match &request.ask {
                Ask::Change(change) => match worked.as_ref().and_then(|worked| worked.diffs.first()) {
                    Some(lines) => diff_block(&change.path, lines, folders, cx).into_any_element(),
                    None => div().into_any_element(),
                },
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

    fn queue(&self, window: &mut Window, cx: &mut Context<Self>) -> Div {
        let pictures: Vec<Vec<Stateful<Div>>> = self
            .conversation
            .queue
            .iter()
            .enumerate()
            .map(|(index, queued)| {
                images(&queued.attached)
                    .enumerate()
                    .map(|(at, path)| {
                        let key = format!("agent-queued-picture-{index}-{at}");
                        Self::picture(key, path, (100., 56.), Fit::Cover, window, cx)
                    })
                    .collect()
            })
            .collect();
        let cx = &*cx;
        let t = theme(cx);
        let running = self.conversation.running();
        let refused = running
            && self.steer_refused.is_some()
            && self.steer_refused == self.conversation.turns.len().checked_sub(1);
        let rows = self.conversation.queue.iter().zip(pictures).enumerate().map(|(index, (queued, shots))| {
            // A message with pictures cannot go into a running turn.
            let steer = running && shots.is_empty();
            let row = div()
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
                        .min_w(px(0.))
                        .truncate()
                        .child(queued.message.lines().next().unwrap_or_default().to_owned()),
                )
                .when(steer, |row| {
                    row.child(
                        named(div(), format!("agent-steer-{index}"))
                            .flex_none()
                            .cursor_pointer()
                            .child(icon(IconName::ArrowUp).size(px(12.)).text_color(t.text_muted))
                            .tooltip(tooltip("Send now"))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.steer(index, cx))),
                    )
                })
                .child(
                    named(div(), format!("agent-unqueue-{index}"))
                        .flex_none()
                        .cursor_pointer()
                        .child(icon(IconName::Close).size(px(12.)).text_color(t.text_muted))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.conversation.unqueue(index);
                            cx.notify();
                        })),
                );
            div().flex().flex_col().child(row).when(!shots.is_empty(), |item| {
                item.child(div().flex().flex_wrap().gap(px(6.)).px(px(13.)).pb(px(4.)).children(shots))
            })
        });
        div().flex().flex_col().children(rows).when(refused, |queue| {
            queue.child(
                named(div(), "agent-steer-refused")
                    .px(px(13.))
                    .pb(px(4.))
                    .text_size(FONT_UI_SMALLER)
                    .text_color(t.text_faint)
                    .child(format!("{} takes it after this turn", self.conversation.kind.name())),
            )
        })
    }

    fn composer(&self, window: &mut Window, cx: &mut Context<Self>) -> Stateful<Div> {
        let attached = self.chips();
        let thumbs: Vec<Option<Stateful<Div>>> = attached
            .iter()
            .enumerate()
            .map(|(index, part)| match part {
                Attached::Image(path) => Some(Self::picture(
                    format!("agent-chip-picture-{index}"),
                    path,
                    (100., 56.),
                    Fit::Cover,
                    window,
                    cx,
                )),
                _ => None,
            })
            .collect();
        let cx = &*cx;
        let t = theme(cx);
        let running = self.conversation.running();
        let text = self.input.read(cx).text().to_owned();
        let dropping = self.dragged.is_some() && cx.has_active_drag();
        let chips = div().flex().flex_wrap().items_center().gap(px(6.)).pb(px(4.)).children(
            attached.iter().zip(thumbs).enumerate().map(|(index, (part, thumb))| {
                let taken = part.clone();
                let remove = cx.listener(move |this, _: &ClickEvent, _, cx| {
                    match this.added.iter().position(|part| *part == taken) {
                        Some(at) => drop(this.added.remove(at)),
                        None => this.removed.push(taken.clone()),
                    }
                    cx.notify();
                });
                let group: SharedString = format!("agent-chip-{index}").into();
                if let Some(thumb) = thumb {
                    // The picture with its cross in a round mark at its upper right corner, under the pointer.
                    return named(div(), format!("agent-chip-{index}"))
                        .group(group.clone())
                        .relative()
                        .pt(px(4.))
                        .pr(px(4.))
                        .child(thumb)
                        .child(
                            named(div(), format!("agent-chip-remove-{index}"))
                                .absolute()
                                .top_0()
                                .right_0()
                                .size(px(16.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded_full()
                                .bg(t.surface)
                                .border_1()
                                .border_color(t.border)
                                .cursor_pointer()
                                .occlude()
                                .opacity(0.)
                                .group_hover(group, |style| style.opacity(1.))
                                .child(icon(IconName::Close).size(px(10.)).text_color(t.text_muted))
                                .on_click(remove),
                        );
                }
                let glyph = match part {
                    Attached::Note(_) => IconName::FileText,
                    Attached::Lines { .. } => IconName::Quote,
                    Attached::Folder(_) => IconName::Folder,
                    Attached::Widget { .. } => IconName::Extensions,
                    Attached::Image(_) => IconName::FileMedia,
                };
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
                            .on_click(remove),
                    )
            }),
        );
        let width = self.width.get() - 2. * 14. - 2. * 12.;
        let estimate = lines_of(&text, width).max(1) as f32 * ANSWER_LINE;
        let placeholder = if dropping {
            "Drop to attach".to_owned()
        } else if running {
            "Add to the queue\u{2026}".to_owned()
        } else {
            format!("Message {}\u{2026}", self.conversation.kind.name())
        };
        let field = div()
            .relative()
            .py(px(6.))
            .child(editor_box(
                "agent-input-box".into(),
                self.input.clone(),
                estimate,
                (ANSWER_LINE, INPUT_LINES as f32 * ANSWER_LINE),
                cx.entity_id(),
                cx,
            ))
            .when(text.is_empty() || dropping, |field| {
                field.child(
                    named(div(), if dropping { "agent-drop-hint" } else { "agent-placeholder" })
                        .absolute()
                        .top(px(6.))
                        .left_0()
                        .text_size(px(ANSWER_FONT))
                        .line_height(px(ANSWER_LINE))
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
        let effort = self.conversation.effort.as_deref().map(capitalized);
        let chevron_icon = || icon(IconName::ChevronDown).size(px(10.)).text_color(t.text_faint);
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
        let add = named(div(), "agent-add")
            .flex()
            .flex_none()
            .items_center()
            .justify_center()
            .w(px(ADD_WIDTH))
            .h(px(28.))
            .cursor_pointer()
            .child(icon(IconName::Add).size(px(14.)).text_color(t.text_muted))
            .tooltip(tooltip("Attach pictures or files"))
            .on_mouse_down(MouseButton::Left, keep_focus)
            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.pick_files(cx)));
        let agent = self.conversation.kind.name();
        let rights = self.conversation.rights.name();
        let row_width = self.column() - 2. - 2. * 12.;
        let widths = [
            text_width(agent) + if choosing_agent { 15. } else { 0. },
            text_width(&model_name) + 15.,
            13. + 5. + text_width(rights) + 15.,
        ];
        let level = effort.as_deref().map_or(0., |effort| 5. + text_width(effort));
        let (form, percent, with_level) = row_layout(row_width, widths, level, self.conversation.context.is_some());
        let effort = effort.filter(|_| with_level);
        // One menu of the row in its form: its icon, its name, a faint word after it, its chevron.
        let part = |part: Stateful<Div>, glyph: Option<IconName>, name: &str, faint: Option<&str>, chevron: bool| {
            let name = SharedString::from(name.to_owned());
            if form == RowForm::Icons {
                let glyph = glyph.unwrap_or(IconName::Robot);
                return part
                    .flex_none()
                    .child(icon(glyph).size(px(13.)).text_color(t.text_muted))
                    .tooltip(tooltip(name));
            }
            part.min_w(px(0.))
                .flex_shrink()
                .when_some(glyph, |part, glyph| part.child(icon(glyph).size(px(13.)).text_color(t.text_muted)))
                .child(div().min_w(px(0.)).truncate().child(name))
                .when_some(faint.map(str::to_owned), |part, faint| {
                    part.child(named(div(), "agent-model-level").flex_none().text_color(t.text_faint).child(faint))
                })
                .when(chevron, |part| part.child(chevron_icon()))
        };
        let kind = if choosing_agent {
            self.menu_button("agent-kind", Menu::Agent, cx)
        } else {
            named(div(), "agent-kind").flex().items_center()
        };
        let menus = div()
            .flex()
            .flex_1()
            .min_w(px(0.))
            .items_center()
            .gap(px(14.))
            .child(part(kind.text_color(t.text), None, agent, None, choosing_agent))
            .child(part(
                self.menu_button("agent-model", Menu::Model, cx),
                (form == RowForm::Icons).then_some(IconName::Chip),
                &model_name,
                effort.as_deref(),
                true,
            ))
            .child(part(self.menu_button("agent-rights", Menu::Rights, cx), Some(IconName::Lock), rights, None, true));
        let row = div()
            .flex()
            .items_center()
            .gap(px(14.))
            .text_size(FONT_UI_SMALLER)
            .text_color(t.text_muted)
            .child(menus)
            .when_some(self.conversation.context.filter(|_| percent), |row, percent| {
                row.child(
                    named(div(), "agent-context").flex_none().text_color(t.text_faint).child(format!("{percent}%")),
                )
            })
            .child(div().flex().flex_none().items_center().gap(px(ADD_GAP)).child(add).child(send));
        named(div(), "agent-composer")
            .relative()
            .map(
                |card| {
                    if dropping {
                        card.border_2().border_color(t.accent)
                    } else {
                        card.border_1().border_color(t.border)
                    }
                },
            )
            .rounded(RADIUS_L)
            .bg(t.background)
            .px(px(12.))
            .py(px(10.))
            .flex()
            .flex_col()
            .children(self.command_list(cx))
            .when_some(self.notice.clone(), |composer, notice| {
                composer.child(
                    named(div(), "agent-attach-notice")
                        .pb(px(4.))
                        .text_size(FONT_UI_SMALLER)
                        .text_color(t.text_muted)
                        .child(notice),
                )
            })
            .when(!attached.is_empty(), |composer| composer.child(chips))
            .child(field)
            .child(row)
    }

    /// The commands that fit what is typed, over the input: name and description on one line, 320 high at most.
    fn command_list(&self, cx: &Context<Self>) -> Option<AnyElement> {
        let matches = self.command_matches(cx);
        let last = matches.len().checked_sub(1)?;
        let pick = self.command_pick.min(last);
        let t = theme(cx);
        let rows = matches.iter().enumerate().filter_map(|(at, &index)| {
            let command = self.conversation.commands.get(index)?;
            Some(
                named(div(), format!("agent-command-{at}"))
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap(px(8.))
                    .h(px(26.))
                    .px(px(8.))
                    .rounded(RADIUS_S)
                    .whitespace_nowrap()
                    .cursor_pointer()
                    .when(at == pick, |row| row.bg(t.surface_hover))
                    .hover(|row| row.bg(t.surface_hover))
                    .child(div().flex_none().text_color(t.text).child(format!("/{}", command.name)))
                    .child(div().min_w(px(0.)).truncate().text_color(t.text_muted).child(command.description.clone()))
                    .on_mouse_down(MouseButton::Left, keep_focus)
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.take_command(index, cx))),
            )
        });
        let list = named(div(), "agent-commands")
            .w(px(self.column()))
            .max_h(px(MENU_HEIGHT))
            .overflow_y_scroll()
            .track_scroll(&self.commands_scroll)
            .flex()
            .flex_col()
            .p(px(4.))
            .rounded(RADIUS_M)
            .border_1()
            .border_color(t.border)
            .bg(t.surface)
            .shadow_lg()
            .occlude()
            .text_size(FONT_UI_SMALL)
            .children(rows);
        // Above the input's top left corner, moved back into the window where it would leave it.
        let anchored = anchored()
            .anchor(Corner::BottomLeft)
            .offset(point(px(-13.), px(-16.)))
            .snap_to_window_with_margin(px(8.))
            .child(list);
        Some(div().absolute().top_0().left_0().child(deferred(anchored).with_priority(2)).into_any_element())
    }

    /// A button of the last row that opens `menu`; the open menu stands above it.
    fn menu_button(&self, key: &'static str, menu: Menu, cx: &Context<Self>) -> Stateful<Div> {
        named(div(), key)
            .on_mouse_down(MouseButton::Left, keep_focus)
            .relative()
            .flex()
            .items_center()
            .gap(px(5.))
            .cursor_pointer()
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.menu = Some(menu);
                if menu == Menu::Model {
                    this.warm(cx);
                }
                cx.notify();
            }))
            .when(self.menu == Some(menu), |button| button.child(self.menu_list(menu, cx)))
    }

    /// Drawn over everything and not clipped by a parent; a press anywhere else closes it.
    fn menu_list(&self, menu: Menu, cx: &Context<Self>) -> AnyElement {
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
        let mut items = named(div(), "agent-menu-list")
            .w(px(220.))
            .max_h(px(MENU_HEIGHT))
            .overflow_y_scroll()
            .p(px(4.))
            .rounded(RADIUS_M)
            .border_1()
            .border_color(t.border)
            .bg(t.surface)
            .shadow_lg()
            .occlude()
            .text_size(FONT_UI_SMALL)
            .text_color(t.text)
            .on_mouse_down(MouseButton::Left, keep_focus)
            .on_mouse_down_out(cx.listener(|this, _: &MouseDownEvent, _, cx| {
                this.menu = None;
                cx.notify();
            }));
        match menu {
            Menu::Agent => {
                for (index, (kind, _)) in self.host.agents.iter().enumerate() {
                    let kind = *kind;
                    items = items.child(
                        entry(format!("agent-agent-{index}"), kind.name().to_owned(), self.conversation.kind == kind)
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| this.set_agent(kind, cx))),
                    );
                }
            }
            Menu::Rights => {
                for (index, rights) in Rights::ALL.into_iter().enumerate() {
                    let about =
                        div().text_size(px(11.)).text_color(t.text_faint).child(rights.about(self.conversation.kind));
                    items = items.child(
                        entry(format!("agent-rights-{index}"), String::new(), self.conversation.rights == rights)
                            .h(px(40.))
                            .child(div().flex().flex_col().child(rights.name()).child(about))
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
                if !self.conversation.efforts.is_empty() {
                    items = items.child(
                        named(div(), "agent-thinking")
                            .mt(px(4.))
                            .pt(px(4.))
                            .px(px(8.))
                            .h(px(26.))
                            .flex()
                            .items_center()
                            .border_t_1()
                            .border_color(t.border)
                            .text_size(FONT_UI_SMALLER)
                            .text_color(t.text_faint)
                            .child("Thinking"),
                    );
                    items = items.child(
                        entry("agent-effort-default".into(), "Default".into(), self.conversation.effort.is_none())
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| this.set_effort(None, cx))),
                    );
                    for (index, effort) in self.conversation.efforts.iter().enumerate() {
                        let chosen = self.conversation.effort.as_ref() == Some(effort);
                        let effort = effort.clone();
                        items = items.child(
                            entry(format!("agent-effort-{index}"), capitalized(&effort), chosen).on_click(cx.listener(
                                move |this, _: &ClickEvent, _, cx| this.set_effort(Some(effort.clone()), cx),
                            )),
                        );
                    }
                }
            }
        }
        // Above the button's top left corner, moved back into the window where it would leave it.
        let menu = anchored()
            .anchor(Corner::BottomLeft)
            .offset(point(px(-8.), px(-6.)))
            .snap_to_window_with_margin(px(8.))
            .child(items);
        div().absolute().top_0().left_0().child(deferred(menu).with_priority(2)).into_any_element()
    }
}

impl Render for AgentView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.tick(cx);
        self.follow_end();
        let (text, muted) = (theme(cx).text, theme(cx).text_muted);
        let (width, height) = (self.width.clone(), self.height.clone());
        let measure = canvas(
            move |bounds, _, _| {
                width.set(f32::from(bounds.size.width));
                height.set(f32::from(bounds.size.height));
            },
            |_, (), _, _| {},
        )
        .absolute()
        .inset_0();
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
            list(self.list.clone(), cx.processor(|this: &mut Self, index, window, cx| this.item(index, window, cx)))
                .size_full()
                .into_any_element()
        };
        let approval = self.approval(cx);
        let queue = self.queue(window, cx);
        let composer = self.composer(window, cx);
        let large = self.large.clone().map(|path| self.large_picture(&path, window, cx));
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
        // While a menu is open, a press beside it only closes it.
        let shield = self.menu.map(|_| deferred(div().absolute().inset_0().occlude()).with_priority(1));
        named(div(), "agent-view")
            .relative()
            .key_context("AgentView")
            .track_focus(&self.focus)
            .size_full()
            .flex()
            .flex_col()
            .text_color(text)
            .capture_action(cx.listener(|this, _: &olivin_editor::Enter, window, cx| {
                if this.command_key(ListKey::Take, window, cx) {
                    cx.stop_propagation();
                } else if this.input.focus_handle(cx).is_focused(window) {
                    cx.stop_propagation();
                    this.submit(cx);
                }
            }))
            .capture_action(cx.listener(|this, _: &olivin_editor::Tab, window, cx| {
                if this.command_key(ListKey::Take, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &olivin_editor::Up, window, cx| {
                if this.command_key(ListKey::Up, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &olivin_editor::Down, window, cx| {
                if this.command_key(ListKey::Down, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .capture_action(cx.listener(|this, _: &olivin_editor::ShiftEnter, window, cx| {
                if this.input.focus_handle(cx).is_focused(window) {
                    cx.stop_propagation();
                    this.input.update(cx, |input, cx| input.insert("\n", cx));
                }
            }))
            // Files from outside are taken wherever they are dropped, also over an answer, whose editor takes no drop.
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<ExternalPaths>, _, cx| {
                let paths = event.drag(cx).paths();
                if !paths.is_empty() && this.dragged.as_deref() != Some(paths) {
                    this.dragged = Some(paths.to_vec());
                    cx.notify();
                }
            }))
            .capture_any_mouse_up(cx.listener(|this, _: &MouseUpEvent, _, cx| {
                let Some(paths) = this.dragged.take() else { return };
                if cx.has_active_drag() {
                    cx.stop_propagation();
                    this.drop_files(paths, cx);
                }
                cx.notify();
            }))
            .capture_key_down(cx.listener(|this, event: &KeyDownEvent, _, cx| {
                if event.keystroke.key == "escape" {
                    if this.large.take().is_some() || this.menu.take().is_some() {
                        cx.stop_propagation();
                        cx.notify();
                    } else if !this.command_matches(cx).is_empty() {
                        // It closes the list of commands and stops no turn.
                        this.commands_closed = true;
                        cx.stop_propagation();
                        cx.notify();
                    } else if this.conversation.running() {
                        cx.stop_propagation();
                        this.stop(cx);
                    }
                }
            }))
            .child(measure)
            .child(div().relative().flex_1().min_h(px(0.)).child(messages))
            .child(bottom)
            .children(shield)
            .children(large)
    }
}
