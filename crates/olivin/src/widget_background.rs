//! Widgets that run while no place shows them: which ones, how many, and the question for one more.
//! Contract: `docs/contracts.md`, "Stage 24", "In the background".

use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use gpui::{Context, Div, Entity, EntityId, Stateful, WeakEntity, Window};
use olivin_core::VaultPath;
use olivin_ui::{IconName, Theme};
use olivin_web_view::WidgetFrame;
use olivin_widgets::Alert;
use serde::{Deserialize, Serialize};

use super::widget_net::{Net, question_row, write_whole};
use super::{TabKind, Workspace};
use crate::settings::DEFAULT_BACKGROUND_WIDGETS;

pub(super) const STOPPED: &str = "The user does not let this widget run in the background";
const WITHDRAWN: &str = "The widget does not run in the background";
const ALERT_KEY: &str = "olivine-background";

/// What the user and the widget settled for one widget with one state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
enum Run {
    /// It asked and runs.
    On,
    /// The user let it run beyond the limit.
    More,
    /// The user stopped or refused it.
    Off,
}

/// By widget path, then by state.
type Store = BTreeMap<String, BTreeMap<String, Run>>;

#[derive(Default)]
pub(super) struct Background {
    /// `None` until the file was read.
    store: Option<Store>,
    /// The file held something that could not be read: writing over it comes with a notice.
    unreadable: bool,
    /// The frames that run in the background, held by the workspace, one per widget and state.
    held: Vec<Held>,
    /// The questions that stand, in order.
    asking: Vec<Asking>,
    /// The widgets still to start, one per frame of the window; `None` until the first frame.
    starts: Option<VecDeque<(VaultPath, String)>>,
    /// The alerts asked for, as `widget_alert` got them.
    #[cfg(test)]
    pub(super) alerted: Vec<(VaultPath, String, Alert)>,
}

struct Held {
    path: VaultPath,
    state: String,
    frame: Entity<WidgetFrame>,
    /// A tab or a note had it when last looked.
    placed: bool,
}

struct Asking {
    path: VaultPath,
    state: String,
    /// The calls that wait for the answer, each with its frame.
    calls: Vec<(WeakEntity<WidgetFrame>, u64)>,
}

impl Background {
    fn runs(&self, path: &VaultPath, state: &str) -> bool {
        self.held.iter().any(|held| held.path == *path && held.state == state)
    }

    /// Whether some state of the widget `path` runs in the background.
    pub(super) fn runs_any(&self, path: &VaultPath) -> bool {
        self.held.iter().any(|held| held.path == *path)
    }

    /// The warning while the widget `path` with `state` waits for the answer of the user.
    fn question(&self, path: &VaultPath, state: &str) -> Option<String> {
        let asking = self.asking.iter().find(|asking| asking.path == *path && asking.state == state)?;
        asking
            .calls
            .iter()
            .any(|(frame, _)| frame.upgrade().is_some())
            .then(|| format!("{} widgets already run in the background. Let {} run too?", self.held.len(), path.stem()))
    }

    /// How many run or are about to start, without this one.
    fn taken(&self, path: &VaultPath, state: &str) -> usize {
        let starts = self.starts.iter().flatten().filter(|(other, of)| other != path || of != state);
        self.held.len() + starts.count()
    }

    #[cfg(test)]
    pub(super) fn held_frames(&self) -> Vec<(VaultPath, String, Entity<WidgetFrame>)> {
        self.held.iter().map(|held| (held.path.clone(), held.state.clone(), held.frame.clone())).collect()
    }
}

/// The question a widget has now: the internet first, then the background.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Question {
    Internet(String),
    Background(String),
}

pub(super) fn question_of(net: &Net, background: &Background, path: &VaultPath, state: &str) -> Option<Question> {
    net.question(path).map(Question::Internet).or_else(|| background.question(path, state).map(Question::Background))
}

/// The row of `question` under the bar of a tab or of a widget in a note.
pub(super) fn question_view(
    key: &str,
    question: Question,
    workspace: WeakEntity<Workspace>,
    path: &VaultPath,
    state: &str,
    theme: &Theme,
) -> Stateful<Div> {
    let path = path.clone();
    match question {
        Question::Internet(text) => {
            question_row(key, text, IconName::Globe, theme.accent_text, workspace, theme, move |ws, allowed, cx| {
                ws.set_widget_internet(&path, allowed, cx);
            })
        }
        Question::Background(text) => {
            let state = state.to_owned();
            question_row(key, text, IconName::Warning, theme.warning, workspace, theme, move |ws, allowed, cx| {
                ws.set_widget_background(&path, &state, allowed, None, cx);
            })
        }
    }
}

/// `<data folder>/olivin/widget-background/<vault id>.json`, beside the versions; in tests beside the vault.
fn store_file(root: &Path) -> Option<PathBuf> {
    if cfg!(test) {
        return Some(root.parent()?.join("widget-background.json"));
    }
    let snapshots = super::recovery::snapshot_folder(root)?;
    let id = snapshots.file_name()?.to_str()?;
    Some(snapshots.parent()?.parent()?.join("widget-background").join(format!("{id}.json")))
}

/// Whether `key` is `path` or lies in the folder `path`.
fn under(key: &str, path: &VaultPath) -> bool {
    key.strip_prefix(path.as_str()).is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

impl Workspace {
    pub(super) fn max_background_widgets(&self) -> u32 {
        self.settings.as_ref().map_or(DEFAULT_BACKGROUND_WIDGETS, |(_, settings)| settings.max_background_widgets)
    }

    /// The question the widget `path` with `state` has now.
    pub(super) fn widget_question(&self, path: &VaultPath, state: &str) -> Option<Question> {
        question_of(&self.widgets.net, &self.background_widgets, path, state)
    }

    /// Whether the widget `path` with `state` runs in the background.
    pub(super) fn runs_in_background(&self, path: &VaultPath, state: &str) -> bool {
        self.background_widgets.runs(path, state)
    }

    /// Reads the store once.
    fn load_background(&mut self) {
        if self.background_widgets.store.is_some() {
            return;
        }
        let text = store_file(self.session.vault().root()).map(fs::read_to_string);
        let read = match text {
            None => Ok(Store::new()),
            Some(Err(error)) if error.kind() == io::ErrorKind::NotFound => Ok(Store::new()),
            Some(Err(_)) => Err(()),
            Some(Ok(text)) => serde_json::from_str(&text).map_err(|_| ()),
        };
        self.background_widgets.unreadable = read.is_err();
        self.background_widgets.store = Some(read.unwrap_or_default());
    }

    fn write_background(&mut self, cx: &mut Context<Self>) {
        let (Some(file), Some(store)) = (store_file(self.session.vault().root()), &mut self.background_widgets.store)
        else {
            return;
        };
        store.retain(|_, states| !states.is_empty());
        let text = serde_json::to_string_pretty(store).unwrap_or_default();
        match write_whole(&file, &text) {
            Err(error) => self.report(format!("cannot save {}: {error}", file.display()), cx),
            Ok(()) if std::mem::take(&mut self.background_widgets.unreadable) => self
                .report(format!("{} could not be read: the widgets in the background start anew", file.display()), cx),
            Ok(()) => {}
        }
    }

    fn stored_run(&self, path: &VaultPath, state: &str) -> Option<Run> {
        self.background_widgets.store.as_ref()?.get(path.as_str())?.get(state).copied()
    }

    /// Sets what is kept for the widget; `None` takes it out. Written when it changed.
    fn store_run(&mut self, path: &VaultPath, state: &str, run: Option<Run>, cx: &mut Context<Self>) {
        let Some(store) = &mut self.background_widgets.store else { return };
        let states = store.entry(path.as_str().to_owned()).or_default();
        let before = match run {
            Some(run) => states.insert(state.to_owned(), run),
            None => states.remove(state),
        };
        if before != run {
            self.write_background(cx);
        }
    }

    /// Whether a tab or a note shows the frame `id` now.
    fn frame_placed(&self, id: EntityId) -> bool {
        self.tabs.iter().any(|tab| {
            matches!(&tab.kind, TabKind::Widget(widget) if widget.frame.entity_id() == id)
                || tab.note_widgets.frames().any(|frame| frame.entity_id() == id)
        })
    }

    fn hold(&mut self, path: &VaultPath, state: &str, frame: Entity<WidgetFrame>) {
        if self.background_widgets.runs(path, state) {
            return;
        }
        let placed = self.frame_placed(frame.entity_id());
        self.background_widgets.held.push(Held { path: path.clone(), state: state.to_owned(), frame, placed });
    }

    /// The frame that runs `path` with `state` in the background, for a tab or a note, unless one shows it now.
    pub(super) fn take_background_frame(&mut self, path: &VaultPath, state: &str) -> Option<Entity<WidgetFrame>> {
        let at =
            self.background_widgets.held.iter().position(|held| {
                held.path == *path && held.state == state && !self.frame_placed(held.frame.entity_id())
            })?;
        let held = self.background_widgets.held.get_mut(at)?;
        held.placed = true;
        Some(held.frame.clone())
    }

    /// Work of every frame: the widgets that run in the background are started and kept.
    pub(super) fn background_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.background_frames_left(cx);
        if self.background_widgets.starts.is_none() {
            let starts = self.background_starts(cx);
            self.background_widgets.starts = Some(starts);
        }
        let Some((path, state)) = self.background_widgets.starts.as_mut().and_then(VecDeque::pop_front) else {
            return;
        };
        if !self.background_widgets.runs(&path, &state) {
            let frame = match self.widgets.joined_frame(&path, &state) {
                Some(frame) => frame,
                None => self.widget_frame(&path, &state, window, cx),
            };
            frame.update(cx, |frame, cx| frame.start(window, cx));
            self.hold(&path, &state, frame);
            cx.notify();
        }
        if self.background_widgets.starts.as_ref().is_some_and(|starts| !starts.is_empty()) {
            window.request_animation_frame();
        }
    }

    /// The frames whose tab or note went stay hidden with the workspace; an older version runs the newest again.
    fn background_frames_left(&mut self, cx: &mut Context<Self>) {
        if !self.background_widgets.held.iter().any(|held| held.placed) {
            return;
        }
        let mut left = Vec::new();
        for at in 0..self.background_widgets.held.len() {
            let Some(id) = self.background_widgets.held.get(at).filter(|held| held.placed).map(|h| h.frame.entity_id())
            else {
                continue;
            };
            if !self.frame_placed(id)
                && let Some(held) = self.background_widgets.held.get_mut(at)
            {
                held.placed = false;
                left.push(held.frame.clone());
            }
        }
        for frame in left {
            let id = frame.entity_id();
            frame.update(cx, |frame, cx| frame.set_placed(false, false, cx));
            if self.widgets.open.is_some_and(|(open, _)| open == id) {
                self.widgets.open = None;
            }
            self.widgets.widths.borrow_mut().remove(&id);
            if self.widgets.doc_of(id).is_some_and(|(_, doc)| doc.version_of(id).is_some()) {
                self.show_widget_version(&frame, None, cx);
            }
        }
    }

    /// What starts with the workspace: `more`, then `on` up to the limit. The others stand in the bell; widgets whose
    /// file is gone are taken out.
    fn background_starts(&mut self, cx: &mut Context<Self>) -> VecDeque<(VaultPath, String)> {
        self.load_background();
        let root = self.session.vault().root().to_owned();
        let Some(store) = &mut self.background_widgets.store else { return VecDeque::new() };
        let before = store.len();
        store.retain(|key, _| VaultPath::new(key).is_some_and(|path| path.to_fs(&root).try_exists().unwrap_or(true)));
        let gone = store.len() != before;
        let (mut more, mut on) = (VecDeque::new(), Vec::new());
        for (key, states) in store.iter() {
            let Some(path) = VaultPath::new(key) else { continue };
            for (state, run) in states {
                match run {
                    Run::More => more.push_back((path.clone(), state.clone())),
                    Run::On => on.push((path.clone(), state.clone())),
                    Run::Off => {}
                }
            }
        }
        if gone {
            self.write_background(cx);
        }
        let room = (self.max_background_widgets() as usize).saturating_sub(more.len()).min(on.len());
        let left = on.split_off(room);
        more.extend(on);
        let text = format!("Does not run in the background: {} other widgets do", more.len());
        for (path, state) in left {
            let alert = Alert { title: None, text: text.clone(), key: Some(ALERT_KEY.to_owned()) };
            #[cfg(test)]
            self.background_widgets.alerted.push((path.clone(), state.clone(), alert.clone()));
            // The bell tells why when it cannot keep it; nothing else to do here.
            let _ = self.widget_alert(&path, &state, &alert, cx);
        }
        more
    }

    /// `olivine.background(on)` of the widget in `frame`. The message `id` is settled now, or when the user answered.
    pub(super) fn widget_background(
        &mut self,
        path: &VaultPath,
        state: &str,
        frame: &Entity<WidgetFrame>,
        id: u64,
        on: bool,
        cx: &mut Context<Self>,
    ) {
        self.load_background();
        let stored = self.stored_run(path, state);
        if !on {
            if matches!(stored, Some(Run::On | Run::More)) {
                self.store_run(path, state, None, cx);
            }
            self.background_widgets.held.retain(|held| !(held.path == *path && held.state == state));
            self.settle_background_asks(path, state, Err(WITHDRAWN), cx);
            return frame.update(cx, |frame, cx| frame.settle(id, Ok(()), cx));
        }
        let result = match stored {
            Some(Run::Off) => Err(STOPPED.to_owned()),
            _ if self.background_widgets.runs(path, state) => Ok(()),
            Some(Run::More) => {
                self.hold(path, state, frame.clone());
                Ok(())
            }
            _ if self.background_widgets.taken(path, state) < self.max_background_widgets() as usize => {
                self.store_run(path, state, Some(Run::On), cx);
                self.hold(path, state, frame.clone());
                Ok(())
            }
            _ => {
                let call = (frame.downgrade(), id);
                let asking = &mut self.background_widgets.asking;
                match asking.iter_mut().find(|asking| asking.path == *path && asking.state == state) {
                    Some(asking) => asking.calls.push(call),
                    None => asking.push(Asking { path: path.clone(), state: state.to_owned(), calls: vec![call] }),
                }
                self.sync_widget_questions(cx);
                return cx.notify();
            }
        };
        frame.update(cx, |frame, cx| frame.settle(id, result, cx));
        cx.notify();
    }

    /// The user lets the widget run in the background or stops it: the answer to the question, or the menu of the tab
    /// with its `frame`. It is kept, and every call that waits is settled.
    pub(super) fn set_widget_background(
        &mut self,
        path: &VaultPath,
        state: &str,
        run: bool,
        frame: Option<Entity<WidgetFrame>>,
        cx: &mut Context<Self>,
    ) {
        self.load_background();
        self.store_run(path, state, Some(if run { Run::More } else { Run::Off }), cx);
        let asked = self.background_widgets.asking.iter().find(|asking| asking.path == *path && asking.state == state);
        let frame =
            frame.or_else(|| asked.and_then(|asking| asking.calls.iter().find_map(|(frame, _)| frame.upgrade())));
        if run {
            if let Some(frame) = frame {
                self.hold(path, state, frame);
            }
            self.settle_background_asks(path, state, Ok(()), cx);
        } else {
            self.background_widgets.held.retain(|held| !(held.path == *path && held.state == state));
            self.settle_background_asks(path, state, Err(STOPPED), cx);
        }
        cx.notify();
    }

    fn settle_background_asks(
        &mut self,
        path: &VaultPath,
        state: &str,
        result: Result<(), &str>,
        cx: &mut Context<Self>,
    ) {
        let asking = &mut self.background_widgets.asking;
        let Some(at) = asking.iter().position(|asking| asking.path == *path && asking.state == state) else { return };
        let asked = asking.remove(at);
        for (frame, id) in asked.calls {
            if let Some(frame) = frame.upgrade() {
                frame.update(cx, |frame, cx| frame.settle(id, result.map_err(str::to_owned), cx));
            }
        }
        self.sync_widget_questions(cx);
    }

    /// Widgets moved, one entry per file: they run on.
    pub(super) fn widget_background_moved(&mut self, moves: &[(VaultPath, VaultPath)], cx: &mut Context<Self>) {
        self.load_background();
        let background = &mut self.background_widgets;
        let mut changed = false;
        for (from, to) in moves.iter().filter(|(from, _)| olivin_widgets::is_widget(from)) {
            background.held.iter_mut().filter(|held| held.path == *from).for_each(|held| held.path = to.clone());
            background
                .asking
                .iter_mut()
                .filter(|asking| asking.path == *from)
                .for_each(|asking| asking.path = to.clone());
            if let Some(store) = &mut background.store {
                changed |= match store.remove(from.as_str()) {
                    Some(states) => {
                        store.insert(to.as_str().to_owned(), states);
                        true
                    }
                    None => store.remove(to.as_str()).is_some(),
                };
            }
        }
        if changed {
            self.write_background(cx);
        }
    }

    /// `path` was deleted, a widget or a folder: the widgets in it run no more.
    pub(super) fn widget_background_deleted(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        self.load_background();
        let background = &mut self.background_widgets;
        background.held.retain(|held| !under(held.path.as_str(), path));
        background.asking.retain(|asking| !under(asking.path.as_str(), path));
        let Some(store) = &mut background.store else { return };
        let before = store.len();
        store.retain(|key, _| !under(key, path));
        if store.len() != before {
            self.write_background(cx);
        }
    }
}

#[cfg(test)]
#[path = "widget_background_tests.rs"]
mod tests;
