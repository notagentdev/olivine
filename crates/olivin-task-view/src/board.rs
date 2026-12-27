//! Task note lists and boards. The host owns the snapshot; edits never mutate it.
use crate::TaskEvent;
use chrono::{Datelike, NaiveDate};
use gpui::{
    App, Axis, Context, Div, EntityId, EventEmitter, FocusHandle, Focusable, FontWeight, KeyDownEvent, Modifiers,
    MouseButton, ScrollHandle, Stateful, Window, div, prelude::*, px, uniform_list,
};
use olivin_core::VaultPath;
use olivin_tasks::{TaskNote, dates, notes, time};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_M, icon, icon_button, scrollbar, theme};
use std::collections::{BTreeMap, HashMap, HashSet};

#[cfg(test)]
#[path = "board_tests.rs"]
mod board_tests;

type Note = (VaultPath, TaskNote);
const ORDER: &str = "tasknotes_manual_order";
/// A board as high as its content draws this many rows of a list whole; a longer list scrolls in this room.
const FIT_ROWS: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Layout {
    #[default]
    List,
    Kanban,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Preset {
    Today,
    Inbox,
    Archived,
    Manual,
    #[default]
    All,
    NotBlocked,
    Overdue,
    ThisWeek,
    Unscheduled,
}
const PRESETS: [Preset; 9] = [
    Preset::Today,
    Preset::Inbox,
    Preset::Archived,
    Preset::Manual,
    Preset::All,
    Preset::NotBlocked,
    Preset::Overdue,
    Preset::ThisWeek,
    Preset::Unscheduled,
];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Status,
    Priority,
    Due,
    Scheduled,
    Projects,
    Tags,
    Contexts,
    Title,
    Manual,
    Progress,
    Recurrence,
}
use Field::*;
impl Field {
    pub fn matches(self, note: &TaskNote, value: &str) -> bool {
        self.values(note).iter().any(|v| v == value)
    }

    fn values(self, n: &TaskNote) -> Vec<String> {
        let values = match self {
            Status => vec![n.status.clone()],
            Priority => vec![n.priority.clone()],
            Due => n.due.clone().into_iter().collect(),
            Scheduled => n.scheduled.clone().into_iter().collect(),
            Projects => n.projects.clone(),
            Tags => n.tags.clone(),
            Contexts => n.contexts.clone(),
            Title => vec![n.title.clone()],
            Manual => vec![rank(n).to_owned()],
            Recurrence => n.recurrence.clone().into_iter().collect(),
            Progress => vec![],
        };
        if values.is_empty() { vec![String::new()] } else { values }
    }
    fn assign(self, n: &mut TaskNote, old: &str, value: &str, today: NaiveDate) -> bool {
        if old == value {
            return true;
        }
        match self {
            Status => {
                if n.recurrence.is_some() && (value == "done" || n.status == "done") {
                    return false;
                }
                n.status = value.into();
                n.completed_date = (value == "done").then(|| today.to_string());
            }
            Priority => n.priority = value.into(),
            Due | Scheduled => {
                let date = (!value.is_empty()).then(|| value.to_owned());
                if self == Due { n.due = date } else { n.scheduled = date }
            }
            Tags | Projects | Contexts => {
                let list = match self {
                    Tags => &mut n.tags,
                    Projects => &mut n.projects,
                    _ => &mut n.contexts,
                };
                list.retain(|v| v != old);
                if !value.is_empty() && !list.iter().any(|v| v == value) {
                    list.push(value.into())
                }
                if value.is_empty() && !list.is_empty() {
                    return false;
                }
            }
            _ => return false,
        }
        true
    }
}

/// Clone these options to make a focused view without changing the source view.
#[derive(Clone, Debug)]
pub struct Options {
    pub layout: Layout,
    pub color_by: crate::ColorBy,
    pub preset: Preset,
    pub filters: Vec<(Field, String)>,
    pub sort: Vec<Field>,
    pub group: Option<Field>,
    pub lane: Option<Field>,
    pub properties: Vec<Field>,
    pub columns: Vec<String>,
    pub lanes: Vec<String>,
    pub pinned: Vec<String>,
    pub hide_empty: bool,
    pub wip: Option<usize>,
    pub width: u16,
    pub lane_height: u16,
    pub compact: bool,
    pub inline: Option<bool>,
    pub hide_subtasks: bool,
    pub left_chevron: bool,
    pub collapsed: HashSet<(Field, String)>,
    /// First-level checked and total counts supplied by the file.tasks projection.
    pub progress: HashMap<VaultPath, (usize, usize)>,
}
impl Default for Options {
    fn default() -> Self {
        Self {
            layout: Layout::List,
            color_by: crate::ColorBy::None,
            preset: Preset::All,
            filters: vec![],
            sort: vec![],
            group: Some(Status),
            lane: None,
            properties: vec![Priority, Due, Scheduled, Recurrence, Progress],
            columns: vec![],
            lanes: vec![],
            pinned: vec![],
            hide_empty: false,
            wip: None,
            width: 280,
            lane_height: 600,
            compact: false,
            inline: None,
            hide_subtasks: false,
            left_chevron: false,
            collapsed: HashSet::new(),
            progress: HashMap::new(),
        }
    }
}
fn rank(n: &TaskNote) -> &str {
    n.extra.get(ORDER).and_then(|v| v.as_str()).unwrap_or("")
}
// LexoRank bucket zero. Extend precision instead of rewriting neighbours when a gap fills.
fn between(low: &str, high: &str) -> Option<String> {
    fn digits(s: &str) -> Option<String> {
        let (whole, frac) = s.strip_prefix("0|")?.split_once(':')?;
        (whole.len() == 6).then(|| format!("{whole}{frac}"))
    }
    let a = digits(if low.is_empty() { "0|000000:" } else { low })?;
    let b = digits(if high.is_empty() { "0|zzzzzz:" } else { high })?;
    if a >= b {
        return None;
    }
    let mut result = String::new();
    let mut carry = 0;
    let mut left = a.chars();
    let mut right = b.chars();
    for i in 0..a.len().max(b.len()) + 1 {
        if i == 6 {
            result.push(':')
        }
        let sum = left.next().unwrap_or('0').to_digit(36)? + right.next().unwrap_or('0').to_digit(36)? + carry * 36;
        carry = sum % 2;
        let mut digit = sum / 2;
        if digit >= 36 {
            digit -= 36;
            let mut tail = String::new();
            while let Some(c) = result.pop() {
                if c == ':' {
                    tail.push(c);
                    continue;
                }
                if c == 'z' {
                    tail.push('0');
                    continue;
                }
                result.push(char::from_digit(c.to_digit(36)? + 1, 36)?);
                break;
            }
            result.extend(tail.chars().rev());
        }
        result.push(char::from_digit(digit, 36)?);
    }
    let value = format!("0|{}", result.trim_end_matches('0'));
    (value.as_str() > low && (high.is_empty() || value.as_str() < high)).then_some(value)
}

#[derive(Clone, Debug, PartialEq, Eq, Default, Hash)]
struct Cell {
    column: String,
    lane: String,
}
#[derive(Clone, Debug, PartialEq, Eq)]
struct Row {
    index: usize,
    cell: Cell,
    depth: usize,
}
#[derive(Clone)]
enum Item {
    Head(Cell, bool, usize),
    Task(Row),
}
#[derive(Clone)]
enum Target {
    Column(String),
    Lane(String),
    Cell(Cell),
    Before(Row),
    Parent(usize),
}
#[derive(Clone)]
struct Drag {
    owner: EntityId,
    revision: usize,
    source: Target,
    label: String,
}
pub(crate) struct Ghost(pub(crate) String);
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().opacity(0.8).bg(theme(cx).surface).text_color(theme(cx).text).p(px(8.)).child(self.0.clone())
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Prompt {
    Help,
    Actions,
    Search,
    Move,
    Set(Field),
    Edit,
    Confirm,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Relation {
    Subtasks,
    Blocking,
    Occurrences,
    Projects,
    BlockedBy,
}
const RELATIONS: [Relation; 5] =
    [Relation::Subtasks, Relation::Blocking, Relation::Occurrences, Relation::Projects, Relation::BlockedBy];

pub struct TaskBoard {
    focus: FocusHandle,
    notes: Vec<Note>,
    today: NaiveDate,
    revision: usize,
    pub options: Options,
    links: HashMap<String, usize>,
    children: HashMap<usize, Vec<usize>>,
    folded: HashSet<VaultPath>,
    visible_parents: HashSet<usize>,
    related: Option<(VaultPath, Relation, bool)>,
    board_scroll: ScrollHandle,
    scrolls: HashMap<Option<Cell>, gpui::UniformListScrollHandle>,
    cells: HashMap<Cell, Vec<Row>>,
    columns: Vec<String>,
    lanes: Vec<String>,
    visible: Vec<Row>,
    selected: HashSet<usize>,
    cursor: Option<Row>,
    anchor: Option<usize>,
    reveal: bool,
    prompt: Option<Prompt>,
    input: String,
    search: String,
    pending: Vec<Note>,
    undo: Vec<(Note, TaskNote)>,
    inline: bool,
    /// The board is as high as its content: the note around it scrolls.
    pub fit: bool,
}
impl EventEmitter<TaskEvent> for TaskBoard {}
impl Focusable for TaskBoard {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}
impl TaskBoard {
    pub fn new(notes: Vec<Note>, today: NaiveDate, cx: &mut Context<Self>) -> Self {
        let mut board = Self {
            focus: cx.focus_handle(),
            notes: vec![],
            today,
            revision: 0,
            options: Options::default(),
            links: HashMap::new(),
            children: HashMap::new(),
            folded: HashSet::new(),
            visible_parents: HashSet::new(),
            related: None,
            board_scroll: ScrollHandle::new(),
            scrolls: HashMap::new(),
            cells: HashMap::new(),
            columns: vec![],
            lanes: vec![],
            visible: vec![],
            selected: HashSet::new(),
            cursor: None,
            anchor: None,
            reveal: false,
            prompt: None,
            input: String::new(),
            search: String::new(),
            pending: vec![],
            undo: vec![],
            inline: true,
            fit: false,
        };
        board.set_notes(notes, today, cx);
        board
    }
    pub fn set_notes(&mut self, notes: Vec<Note>, today: NaiveDate, cx: &mut Context<Self>) {
        self.notes = notes;
        self.today = today;
        self.revision = self.revision.wrapping_add(1);
        self.clear();
        self.links.clear();
        self.children.clear();
        let mut ambiguous = HashSet::new();
        for (i, (path, _)) in self.notes.iter().enumerate() {
            for key in [
                path.as_str().to_owned(),
                notes::link(path, false),
                notes::link(path, true),
                format!("[[{}]]", path.stem()),
                path.stem().to_owned(),
            ] {
                if self.links.insert(key.clone(), i).is_some_and(|other| other != i) {
                    ambiguous.insert(key);
                }
            }
        }
        self.links.retain(|key, _| !ambiguous.contains(key));
        for (i, (_, n)) in self.notes.iter().enumerate() {
            for parent in n.projects.iter().filter_map(|s| self.links.get(s)) {
                self.children.entry(*parent).or_default().push(i)
            }
        }
        cx.notify();
    }
    fn clear(&mut self) {
        self.selected.clear();
        self.cursor = None;
        self.anchor = None;
        self.prompt = None;
        self.input.clear();
        self.pending.clear()
    }
    fn related_indices(&self, i: usize, relation: Relation) -> Vec<usize> {
        let Some((_, n)) = self.notes.get(i) else { return vec![] };
        match relation {
            Relation::Subtasks => self.children.get(&i).cloned().unwrap_or_default(),
            Relation::Projects => n.projects.iter().filter_map(|s| self.links.get(s).copied()).collect(),
            Relation::BlockedBy => n.blocked_by.iter().filter_map(|d| self.links.get(&d.uid).copied()).collect(),
            Relation::Blocking | Relation::Occurrences => self
                .notes
                .iter()
                .enumerate()
                .filter_map(|(j, (_, other))| {
                    let found = if relation == Relation::Blocking {
                        other.blocked_by.iter().any(|d| self.links.get(&d.uid) == Some(&i))
                    } else {
                        other.extra.get("recurrence_parent").and_then(|v| v.as_str()).and_then(|s| self.links.get(s))
                            == Some(&i)
                    };
                    found.then_some(j)
                })
                .collect(),
        }
    }
    /// Embed the board as a relationships widget; placement belongs to the note host.
    pub fn relationships(&mut self, path: Option<VaultPath>, cx: &mut Context<Self>) {
        self.related = path.map(|path| {
            if let Some((old, r, closed)) = &self.related
                && old == &path
            {
                return (path, *r, *closed);
            }
            let relation = self
                .links
                .get(path.as_str())
                .and_then(|i| RELATIONS.into_iter().find(|r| !self.related_indices(*i, *r).is_empty()))
                .unwrap_or(Relation::Subtasks);
            (path, relation, false)
        });
        self.clear();
        cx.notify()
    }
    fn safe_parent(&self, child: usize, parent: usize) -> bool {
        let mut seen = HashSet::new();
        let mut stack = vec![child];
        while let Some(i) = stack.pop() {
            if i == parent {
                return false;
            }
            if seen.insert(i)
                && let Some(children) = self.children.get(&i)
            {
                stack.extend(children)
            }
        }
        true
    }
    fn matches(&self, n: &TaskNote) -> bool {
        let day = |s: &Option<String>| s.as_deref()?.get(..10)?.parse::<NaiveDate>().ok();
        let due = day(&n.due);
        let scheduled = day(&n.scheduled);
        let active = n.status != "done";
        n.archived == (self.options.preset == Preset::Archived)
            && match self.options.preset {
                Preset::Today => active && [due, scheduled].contains(&Some(self.today)),
                Preset::Inbox => active && n.projects.is_empty() && scheduled.is_none(),
                Preset::NotBlocked => {
                    active
                        && n.blocked_by.iter().all(|d| {
                            self.links
                                .get(&d.uid)
                                .and_then(|i| self.notes.get(*i))
                                .is_some_and(|(_, t)| t.status == "done")
                        })
                }
                Preset::Overdue => active && due.is_some_and(|d| d < self.today),
                Preset::ThisWeek => {
                    active && [due, scheduled].into_iter().flatten().any(|d| d.iso_week() == self.today.iso_week())
                }
                Preset::Unscheduled => active && scheduled.is_none(),
                _ => true,
            }
            && self.options.filters.iter().all(|(f, v)| f.matches(n, v))
    }
    fn manual(&self) -> bool {
        self.options.preset == Preset::Manual || self.options.sort.first() == Some(&Manual)
    }
    fn closed(&self, field: Option<Field>, key: &str) -> bool {
        field.is_some_and(|f| self.options.collapsed.contains(&(f, key.into())))
    }
    fn layout(&self) -> Layout {
        match self.related {
            Some((_, Relation::Subtasks | Relation::Blocking, _)) => Layout::Kanban,
            Some(_) => Layout::List,
            None => self.options.layout,
        }
    }
    fn rebuild(&mut self) {
        let o = &self.options;
        self.cells.clear();
        self.visible.clear();
        self.visible_parents.clear();
        let mut ids = if let Some((path, r, closed)) = &self.related {
            if *closed {
                return;
            }
            self.links.get(path.as_str()).map(|i| self.related_indices(*i, *r)).unwrap_or_default()
        } else {
            self.notes
                .iter()
                .enumerate()
                .filter_map(|(i, (_, n))| {
                    (self.matches(n) && !(o.hide_subtasks && n.projects.iter().any(|s| self.links.contains_key(s))))
                        .then_some(i)
                })
                .collect()
        };
        let manual = self.manual();
        ids.sort_by_cached_key(|i| {
            self.notes.get(*i).map(|(_, n)| {
                let mut key = vec![];
                if manual {
                    key.push(if rank(n).is_empty() { "~".into() } else { rank(n).into() })
                }
                key.extend(o.sort.iter().filter(|f| **f != Manual).map(|f| f.values(n).join(", ")));
                key
            })
        });
        let mut columns = BTreeMap::new();
        let mut lanes = BTreeMap::new();
        ids.retain(|i| self.notes.get(*i).is_some_and(|(_, n)| n.title.to_lowercase().contains(&self.search)));
        let shown: HashSet<_> = ids.iter().copied().collect();
        let mut nested = HashSet::new();
        let mut children = HashMap::<usize, Vec<usize>>::new();
        for &i in &ids {
            let Some((_, n)) = self.notes.get(i) else { continue };
            // A subtask can inherit several project links. Prefer its first visible parent.
            if let Some(&parent) =
                n.projects.iter().filter_map(|s| self.links.get(s)).find(|&&j| j != i && shown.contains(&j))
            {
                nested.insert(i);
                children.entry(parent).or_default().push(i);
            }
        }
        let mut seen = HashSet::new();
        // Visit roots first, then any cycles imported from disk that have no root.
        for &index in ids.iter().filter(|i| !nested.contains(i)).chain(&ids) {
            if seen.contains(&index) {
                continue;
            }
            let Some((_, n)) = self.notes.get(index) else { continue };
            let mut tree = Vec::new();
            let mut stack = vec![(index, 0, true)];
            while let Some((i, depth, visible)) = stack.pop() {
                if !seen.insert(i) {
                    continue;
                }
                if visible {
                    tree.push((i, depth));
                }
                if let Some(subtasks) = children.get(&i) {
                    self.visible_parents.insert(i);
                    let expanded = visible && self.notes.get(i).is_some_and(|(path, _)| !self.folded.contains(path));
                    stack.extend(subtasks.iter().rev().map(|j| (*j, depth + 1, expanded)));
                }
            }
            let values = |field: Option<Field>| field.map_or_else(|| vec![String::new()], |f| f.values(n));
            for column in values(o.group) {
                for lane in values(o.lane) {
                    columns.insert(column.clone(), ());
                    lanes.insert(lane.clone(), ());
                    let cell = Cell { column: column.clone(), lane };
                    let rows = self.cells.entry(cell.clone()).or_default();
                    rows.extend(tree.iter().map(|&(index, depth)| Row { index, cell: cell.clone(), depth }));
                }
            }
        }
        let keys = |field: Option<Field>, mut present: BTreeMap<String, ()>, order: &[String], pinned: &[String]| {
            if field.is_none() {
                return vec![String::new()];
            }
            let mut result = vec![];
            for key in pinned.iter().chain(order) {
                if (present.remove(key).is_some() || !o.hide_empty || pinned.contains(key)) && !result.contains(key) {
                    result.push(key.clone())
                }
            }
            result.extend(present.into_keys());
            result
        };
        self.columns = keys(o.group, columns, &o.columns, &o.pinned);
        self.lanes = keys(o.lane, lanes, &o.lanes, &[]);
        self.scrolls.entry(None).or_default();
        self.scrolls.retain(|key, _| key.as_ref().is_none_or(|cell| self.cells.contains_key(cell)));
        for cell in self.cells.keys() {
            self.scrolls.entry(Some(cell.clone())).or_default();
        }
        for column in &self.columns {
            for lane in &self.lanes {
                if !self.closed(o.group, column)
                    && !self.closed(o.lane, lane)
                    && let Some(rows) = self.cells.get(&Cell { column: column.clone(), lane: lane.clone() })
                {
                    self.visible.extend_from_slice(rows)
                }
            }
        }
    }
    fn commit(&mut self, mut changes: Vec<Note>, confirm: bool, cx: &mut Context<Self>) {
        changes.retain(|(path, n)| {
            self.links.get(path.as_str()).and_then(|i| self.notes.get(*i)).is_some_and(|(_, old)| n != old)
        });
        if changes.is_empty() {
            return;
        }
        if confirm && changes.len() > 1 {
            self.pending = changes;
            self.prompt = Some(Prompt::Confirm);
            return;
        }
        self.undo = changes
            .iter()
            .filter_map(|(path, n)| Some((self.notes.get(*self.links.get(path.as_str())?)?.clone(), n.clone())))
            .collect();
        if changes.len() > 1 {
            cx.emit(TaskEvent::EditNotes(changes))
        } else if let Some((path, n)) = changes.pop() {
            cx.emit(TaskEvent::EditNote(path, n))
        }
    }
    fn undo(&mut self, cx: &mut Context<Self>) {
        if self.undo.iter().all(|((path, _), expected)| {
            self.links.get(path.as_str()).and_then(|i| self.notes.get(*i)).is_some_and(|(_, n)| n == expected)
        }) {
            let changes = self.undo.iter().map(|(old, _)| old.clone()).collect();
            self.commit(changes, true, cx)
        }
    }
    fn apply_cell(&self, index: Option<usize>, n: &mut TaskNote, from: &Cell, to: &Target) -> bool {
        let mut assign = |field: Option<Field>, old: &str, new: &str| {
            if field == Some(Projects)
                && !new.is_empty()
                && let Some(i) = index
                && !self.links.get(new).is_some_and(|parent| self.safe_parent(i, *parent))
            {
                return false;
            }
            field.is_none_or(|f| f.assign(n, old, new, self.today))
        };
        let group = self.options.group;
        let lane = self.options.lane;
        match to {
            Target::Column(s) => assign(group, &from.column, s),
            Target::Lane(s) => assign(lane, &from.lane, s),
            Target::Cell(cell) | Target::Before(Row { cell, .. }) => {
                assign(group, &from.column, &cell.column) && assign(lane, &from.lane, &cell.lane)
            }
            Target::Parent(parent) => {
                let Some((path, _)) = self.notes.get(*parent) else { return false };
                if index.is_some_and(|i| !self.safe_parent(i, *parent))
                    || n.projects.iter().any(|key| self.links.get(key) == Some(parent))
                {
                    return false;
                }
                n.projects.push(notes::link(path, false));
                true
            }
        }
    }
    fn create(&self, target: &Target, cx: &mut Context<Self>) {
        let mut n = TaskNote { archived: self.options.preset == Preset::Archived, ..Default::default() };
        if matches!(self.options.preset, Preset::Today | Preset::ThisWeek) {
            n.scheduled = Some(self.today.to_string())
        }
        for (f, v) in &self.options.filters {
            f.assign(&mut n, "", v, self.today);
        }
        if self.apply_cell(None, &mut n, &Cell::default(), target) {
            if let Some((path, Relation::Subtasks, _)) = &self.related {
                let link = notes::link(path, false);
                if !n.projects.contains(&link) {
                    n.projects.push(link);
                }
            }
            for link in n.projects.clone() {
                if let Some((_, parent)) = self.links.get(&link).and_then(|i| self.notes.get(*i)) {
                    for project in &parent.projects {
                        if !n.projects.contains(project) {
                            n.projects.push(project.clone());
                        }
                    }
                }
            }
            cx.emit(TaskEvent::CreateNote(n))
        }
    }
    fn drop_item(&mut self, drag: &Drag, to: &Target, cx: &mut Context<Self>) {
        if drag.owner != cx.entity_id() || drag.revision != self.revision {
            return;
        }
        let reorder = |order: &mut Vec<String>, keys: &[String], from: &str, to: &str| {
            *order = keys.to_vec();
            let Some(at) = order.iter().position(|s| s == to) else { return };
            order.retain(|s| s != from);
            order.insert(at.min(order.len()), from.into());
        };
        match (&drag.source, to) {
            (Target::Column(a), Target::Column(b)) if a != b => reorder(&mut self.options.columns, &self.columns, a, b),
            (Target::Lane(a), Target::Lane(b)) if a != b => reorder(&mut self.options.lanes, &self.lanes, a, b),
            (Target::Before(row), _) => {
                let Some((path, mut n)) = self.notes.get(row.index).cloned() else { return };
                if !self.apply_cell(Some(row.index), &mut n, &row.cell, to) {
                    return;
                }
                let mut changes = vec![];
                if self.manual()
                    && let Target::Before(before) = to
                {
                    if before.index == row.index
                        || before.depth != 0
                        || n.extra.get(ORDER).is_some_and(|v| v.as_str().is_none())
                    {
                        return;
                    }
                    let Some(rows) = self.cells.get(&before.cell) else { return };
                    let mut low = String::new();
                    for entry in rows.iter().filter(|r| r.depth == 0 && r.index != row.index) {
                        let Some((p, other)) = self.notes.get(entry.index) else { return };
                        let mut high = rank(other).to_owned();
                        if high.is_empty() {
                            if other.extra.contains_key(ORDER) {
                                return;
                            }
                            let Some(key) = between(&low, "") else { return };
                            high = key;
                            let mut other = other.clone();
                            other.extra.insert(ORDER.into(), high.clone().into());
                            changes.push((p.clone(), other));
                        }
                        if entry.index == before.index {
                            let Some(key) = between(&low, &high) else { return };
                            n.extra.insert(ORDER.into(), key.into());
                            break;
                        }
                        low = high;
                    }
                }
                changes.push((path, n));
                self.commit(changes, true, cx)
            }
            _ => {}
        }
        cx.notify()
    }
    fn open(&self, i: usize, m: Modifiers, middle: bool, cx: &mut Context<Self>) {
        if let Some((path, _)) = self.notes.get(i) {
            let path = path.clone();
            cx.emit(if m.shift && (middle || m.secondary() || m.alt) {
                TaskEvent::OpenWindow(path)
            } else if m.alt {
                TaskEvent::OpenSide(path)
            } else {
                TaskEvent::Open { path, line: None, new_tab: middle || m.secondary() }
            })
        }
    }
    fn select(&mut self, row: Row, extend: bool) {
        let pos = self.visible.iter().position(|r| *r == row);
        if !extend {
            self.anchor = pos
        }
        self.selected.clear();
        if let Some(pos) = pos {
            let start = self.anchor.unwrap_or(pos);
            self.selected
                .extend(self.visible.iter().skip(start.min(pos)).take(start.abs_diff(pos) + 1).map(|r| r.index))
        }
        self.cursor = Some(row)
    }
    fn navigate(&mut self, forward: bool, horizontal: bool, extend: bool) {
        let next = if let Some(row) = &self.cursor {
            let adjacent = |p: usize| if forward { p.checked_add(1) } else { p.checked_sub(1) };
            if horizontal {
                self.columns
                    .iter()
                    .position(|s| *s == row.cell.column)
                    .and_then(adjacent)
                    .and_then(|p| self.columns.get(p))
                    .and_then(|col| self.visible.iter().find(|r| r.cell.column == *col && r.cell.lane == row.cell.lane))
            } else {
                self.visible.iter().position(|r| r == row).and_then(adjacent).and_then(|p| self.visible.get(p))
            }
        } else {
            self.visible.first()
        };
        if let Some(row) = next {
            self.select(row.clone(), extend);
            self.reveal = true
        }
    }
    fn change(&mut self, mut f: impl FnMut(&mut TaskNote, NaiveDate) -> bool, cx: &mut Context<Self>) {
        let mut changes = vec![];
        for i in &self.selected {
            let Some((path, mut n)) = self.notes.get(*i).cloned() else { return };
            if !f(&mut n, self.today) {
                return;
            }
            changes.push((path, n))
        }
        self.commit(changes, true, cx)
    }
    fn toggle(&mut self, cx: &mut Context<Self>) {
        self.change(
            |n, today| {
                if n.recurrence.is_some() {
                    false
                } else if n.status == "done" {
                    Status.assign(n, "done", "open", today)
                } else {
                    notes::complete(n, today, &notes::statuses())
                }
            },
            cx,
        )
    }
    fn prompt(&mut self, p: Prompt) {
        self.prompt = Some(p);
        self.input = if p == Prompt::Search { self.search.clone() } else { String::new() }
    }
    fn move_target(&self) -> Option<Cell> {
        self.columns
            .iter()
            .flat_map(|column| self.lanes.iter().map(move |lane| Cell { column: column.clone(), lane: lane.clone() }))
            .find(|c| format!("{} {}", c.column, c.lane).to_lowercase().contains(&self.input.to_lowercase()))
    }
    fn submit(&mut self, cx: &mut Context<Self>) {
        let input = self.input.trim().to_owned();
        match self.prompt.take() {
            Some(Prompt::Confirm) => {
                let changes = std::mem::take(&mut self.pending);
                self.commit(changes, false, cx)
            }
            Some(Prompt::Search) => {
                self.search = input.to_lowercase();
                self.clear()
            }
            Some(Prompt::Move) => {
                if let Some(cell) = self.move_target() {
                    let mut changes = vec![];
                    for i in &self.selected {
                        let Some(row) = self.cursor.iter().chain(&self.visible).find(|r| r.index == *i) else { return };
                        let Some((path, mut n)) = self.notes.get(*i).cloned() else { return };
                        if !self.apply_cell(Some(*i), &mut n, &row.cell, &Target::Cell(cell.clone())) {
                            return;
                        }
                        changes.push((path, n))
                    }
                    self.commit(changes, true, cx)
                }
            }
            Some(Prompt::Edit) if !input.is_empty() => self.change(
                |n, _| {
                    n.title.clone_from(&input);
                    true
                },
                cx,
            ),
            Some(Prompt::Set(field)) => self.change(
                |n, today| {
                    if field == Tags {
                        n.tags = input.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect();
                        return true;
                    }
                    let value = if matches!(field, Due | Scheduled) && !input.is_empty() {
                        let Some(day) = dates::parse_day(&input, today) else { return false };
                        day.to_string()
                    } else {
                        input.clone()
                    };
                    field.assign(n, &field.values(n).join(""), &value, today)
                },
                cx,
            ),
            _ => {}
        }
    }
    fn key(&mut self, e: &KeyDownEvent, w: &mut Window, cx: &mut Context<Self>) {
        let k = &e.keystroke;
        let m = k.modifiers;
        let key = k.key.as_str();
        if key == "escape" {
            if !cx.stop_active_drag(w) {
                if self.prompt.take().is_some() {
                    self.pending.clear()
                } else {
                    self.clear();
                    self.search.clear()
                }
            }
        } else if let Some(p) = self.prompt
            && p != Prompt::Actions
        {
            match key {
                "enter" => self.submit(cx),
                "backspace" => {
                    self.input.pop();
                }
                _ if !matches!(p, Prompt::Confirm | Prompt::Help) && !m.secondary() => {
                    if key == "space" {
                        self.input.push(' ')
                    } else if let Some(s) = k.key_char.as_deref().or_else(|| (key.chars().count() == 1).then_some(key))
                    {
                        self.input.push_str(s)
                    }
                }
                _ => return,
            }
        } else {
            self.prompt = None;
            match key {
                "a" if m.secondary() => self.selected.extend(self.visible.iter().map(|r| r.index)),
                "k" if m.secondary() => self.prompt(Prompt::Actions),
                "z" if m.secondary() => self.undo(cx),
                _ if m.secondary() || m.alt => return,
                "?" => self.prompt(Prompt::Help),
                "/" if m.shift => self.prompt(Prompt::Help),
                "/" => self.prompt(Prompt::Search),
                "h" if m.shift => self.prompt(Prompt::Set(Scheduled)),
                "j" | "down" | "k" | "up" | "h" | "left" | "l" | "right" => self.navigate(
                    matches!(key, "j" | "down" | "l" | "right"),
                    matches!(key, "h" | "left" | "l" | "right"),
                    m.shift,
                ),
                "x" => self.toggle(cx),
                "enter" => {
                    if let Some(row) = &self.cursor {
                        self.open(row.index, m, false, cx)
                    }
                }
                "e" => self.prompt(Prompt::Edit),
                "s" => self.prompt(Prompt::Set(Status)),
                "p" => self.prompt(Prompt::Set(Priority)),
                "d" => self.prompt(Prompt::Set(Due)),
                "t" => self.prompt(Prompt::Set(Tags)),
                "m" => self.prompt(Prompt::Move),
                "c" => self.create(&Target::Cell(self.cursor.as_ref().map(|r| r.cell.clone()).unwrap_or_default()), cx),
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify()
    }
    fn draggable(&self, d: Stateful<Div>, source: Target, label: String, cx: &Context<Self>) -> Stateful<Div> {
        let weak = cx.weak_entity();
        d.on_drag(Drag { owner: cx.entity_id(), revision: self.revision, source, label }, move |drag, _, window, cx| {
            if let Some(board) = weak.upgrade() {
                board.read(cx).focus.focus(window)
            }
            cx.new(|_| Ghost(drag.label.clone()))
        })
    }
    fn target(&self, d: Stateful<Div>, to: Target, cx: &Context<Self>) -> Stateful<Div> {
        d.drag_over::<Drag>(|s, _, _, cx| s.bg(theme(cx).surface_hover).border_t_2().border_color(theme(cx).accent))
            .on_drop(cx.listener(move |this, drag: &Drag, _, cx| {
                cx.stop_propagation();
                this.drop_item(drag, &to, cx)
            }))
    }
    fn head(&self, cell: Cell, lane: bool, count: usize, cx: &Context<Self>) -> Stateful<Div> {
        let t = theme(cx);
        let o = &self.options;
        let (key, field) = if lane { (&cell.lane, o.lane) } else { (&cell.column, o.group) };
        let closed = self.closed(field, key);
        let label = if key.is_empty() { "None".to_owned() } else { key.clone() };
        let target = if lane { Target::Lane(key.clone()) } else { Target::Column(key.clone()) };
        let add = if lane && self.layout() == Layout::List { Target::Cell(cell.clone()) } else { target.clone() };
        let value = key.clone();
        let title = div()
            .id("title")
            .flex()
            .flex_1()
            .min_w_0()
            .items_center()
            .gap(px(4.))
            .h_full()
            .cursor_pointer()
            .debug_selector(|| format!("head-{lane}-{key}"))
            .child(icon(if closed { IconName::ChevronRight } else { IconName::ChevronDown }).size(px(14.)).flex_none())
            .child(div().truncate().font_weight(FontWeight::BOLD).child(label.clone()))
            .child(
                div()
                    .text_color(if o.wip.is_some_and(|max| count > max) { t.error } else { t.text_faint })
                    .child(count.to_string()),
            )
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                let Some(f) = field else { return };
                let k = (f, value.clone());
                if e.modifiers().alt {
                    let keys = if lane { &this.lanes } else { &this.columns };
                    this.options.collapsed.extend(keys.iter().map(|s| (f, s.clone())));
                    this.options.collapsed.remove(&k);
                } else if !this.options.collapsed.remove(&k) {
                    this.options.collapsed.insert(k);
                }
                this.clear();
                cx.notify()
            }));
        let mut d = div()
            .id(gpui::SharedString::from(format!("head-{lane}-{cell:?}")))
            .h(px(32.))
            .w_full()
            .flex_none()
            .flex()
            .items_center()
            .child(self.draggable(title, target.clone(), label, cx));
        if !closed {
            if field == Some(Projects)
                && let Some(i) = self.links.get(key).copied()
                && let Some((path, n)) = self.notes.get(i)
            {
                d =
                    d.child(
                        icon_button("jump", IconName::ArrowRight, cx)
                            .debug_selector(|| format!("jump-{i}"))
                            .tooltip(olivin_ui::tooltip(format!("{} · {}", n.title, path.as_str())))
                            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                                this.open(i, e.modifiers(), false, cx)
                            })),
                    )
            }
            d = d.child(
                icon_button("add", IconName::Add, cx)
                    .debug_selector(|| format!("add-{lane}-{key}"))
                    .on_click(cx.listener(move |this, _, _, cx| this.create(&add, cx))),
            )
        }
        self.target(d, target, cx)
    }
    fn fields(&self, path: &VaultPath, n: &TaskNote, cx: &Context<Self>) -> Div {
        let t = theme(cx);
        let mut d = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .min_w_0()
            .overflow_hidden()
            .text_size(FONT_UI_SMALLER)
            .text_color(t.text_muted);
        for field in &self.options.properties {
            let mut value = field.values(n).join(", ");
            match field {
                Progress => {
                    if let Some((done, total)) = self.options.progress.get(path) {
                        value = format!("{done}/{total}")
                    }
                }
                Recurrence if n.recurrence.is_some() => {
                    d = d.child(icon(IconName::Refresh).size(px(14.)).flex_none());
                    continue;
                }
                Priority => {
                    value = match value.as_str() {
                        "high" => "⏫".into(),
                        "low" => "🔽".into(),
                        "normal" | "none" => String::new(),
                        _ => value,
                    }
                }
                Due | Scheduled if !value.is_empty() => d = d.child(icon(IconName::Calendar).size(px(14.)).flex_none()),
                _ => {}
            }
            if value.is_empty() {
                continue;
            }
            let mut text = div().truncate().child(value.clone());
            if *field == Due
                && let Some(day) = value.get(..10).and_then(|s| s.parse::<NaiveDate>().ok())
            {
                if day < self.today {
                    text = text.text_color(t.error)
                } else if day == self.today {
                    text = text.text_color(t.warning)
                }
            }
            d = d.child(text)
        }
        d
    }
    fn row(&self, row: Row, cx: &Context<Self>) -> Stateful<Div> {
        let i = row.index;
        let Some((path, n)) = self.notes.get(i) else { return div().id("missing") };
        let t = theme(cx);
        let hover = t.surface_hover;
        let card = self.layout() == Layout::Kanban;
        let inline = self.inline;
        let expanded = !self.folded.contains(path);
        let bar = self.options.color_by.bar(n, t.accent);
        let chevron = || {
            icon_button("expand", if expanded { IconName::ChevronDown } else { IconName::ChevronRight }, cx)
                .debug_selector(|| format!("expand-{i}"))
                .on_click(cx.listener(move |this, _, _, cx| {
                    if let Some((path, _)) = this.notes.get(i)
                        && !this.folded.remove(path)
                    {
                        this.folded.insert(path.clone());
                    }
                    cx.notify()
                }))
        };
        let has_children = self.visible_parents.contains(&i);
        let toggle = row.clone();
        let edit = row.clone();
        let postpone = row.clone();
        let click = row.clone();
        let title = div()
            .id("title")
            .flex_1()
            .min_w(px(20.))
            .truncate()
            .cursor_pointer()
            .debug_selector(|| format!("title-{i}"))
            .child(if n.title.is_empty() { path.stem().to_owned() } else { n.title.clone() })
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| this.open(i, e.modifiers, true, cx)),
            )
            .on_click(cx.listener(move |this, e: &gpui::ClickEvent, _, cx| {
                let m = e.modifiers();
                this.select(click.clone(), m.shift);
                if !m.shift || m.secondary() || m.alt {
                    this.open(i, m, false, cx)
                }
                cx.notify()
            }));
        let line = div()
            .flex()
            .items_center()
            .h(px(28.))
            .gap(px(4.))
            .pl(px(row.depth.min(6) as f32 * 12. + if !card && bar.is_some() { 5. } else { 0. }))
            .when(has_children && self.options.left_chevron, |d| d.child(chevron()))
            .child(
                div()
                    .id("check")
                    .size(px(16.))
                    .flex_none()
                    .border_1()
                    .border_color(t.text_muted)
                    .text_color(t.text_muted)
                    .flex()
                    .items_center()
                    .justify_center()
                    .cursor_pointer()
                    .debug_selector(|| format!("check-{i}"))
                    .child(match n.status.as_str() {
                        "done" => "✓".into(),
                        "open" | "none" => String::new(),
                        _ => n.status.chars().take(1).collect(),
                    })
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.select(toggle.clone(), false);
                        this.toggle(cx);
                        cx.notify()
                    })),
            )
            .child(self.draggable(title, Target::Before(row.clone()), n.title.clone(), cx))
            .when(inline, |d| d.child(self.fields(path, n, cx)))
            .child(
                div()
                    .flex()
                    .flex_none()
                    .opacity(0.)
                    .group_hover("task", |s| s.opacity(1.))
                    .when(has_children && !self.options.left_chevron, |d| d.child(chevron()))
                    .child(icon_button("edit", IconName::Edit, cx).debug_selector(|| format!("edit-{i}")).on_click(
                        cx.listener(move |this, _, _, cx| {
                            this.select(edit.clone(), false);
                            this.prompt(Prompt::Edit);
                            cx.notify()
                        }),
                    ))
                    .child(
                        icon_button("later", IconName::ArrowRight, cx)
                            .debug_selector(|| format!("later-{i}"))
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.select(postpone.clone(), false);
                                this.change(
                                    |n, today| {
                                        n.due = n.due.as_deref().map_or_else(
                                            || today.succ_opt().map(|day| day.to_string()),
                                            |s| time::shift(s, 1, false),
                                        );
                                        n.due.is_some()
                                    },
                                    cx,
                                );
                                cx.notify()
                            })),
                    ),
            )
            .child(
                self.target(
                    div()
                        .id("parent")
                        .debug_selector(|| format!("parent-{i}"))
                        .text_color(t.text_faint)
                        .cursor_pointer()
                        .tooltip(olivin_ui::tooltip("Create subtask · Drop to add parent"))
                        .on_click(cx.listener(move |this, _, _, cx| this.create(&Target::Parent(i), cx)))
                        .child("↳"),
                    Target::Parent(i),
                    cx,
                ),
            );
        let d = div()
            .id(("row", i))
            .group("task")
            .relative()
            .children(bar)
            .w_full()
            .when(card, |d| {
                d.bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .rounded(RADIUS_M)
                    .px(px(8.))
                    .when(!self.options.compact, |d| d.py(px(6.)))
            })
            .when(self.selected.contains(&i), |d| d.bg(t.selection))
            .hover(move |s| s.bg(hover))
            .child(line)
            .when(!inline, |d| d.child(div().h(px(22.)).pl(px(20.)).child(self.fields(path, n, cx))));
        self.target(d, Target::Before(row), cx)
    }
    fn item(&self, item: Item, cx: &Context<Self>) -> Div {
        match item {
            Item::Head(cell, lane, count) => div().child(self.head(cell, lane, count, cx)),
            Item::Task(row) => div().when(self.layout() == Layout::Kanban, |d| d.pb(px(8.))).child(self.row(row, cx)),
        }
    }
    fn items(&self, items: Vec<Item>, cx: &Context<Self>) -> Stateful<Div> {
        let card = self.layout() == Layout::Kanban;
        if items.is_empty() {
            return div().id("empty");
        }
        let key = if card {
            items.first().and_then(|item| match item {
                Item::Task(row) => Some(row.cell.clone()),
                _ => None,
            })
        } else {
            None
        };
        let scroll = self.scrolls.get(&key).cloned().unwrap_or_default();
        let handle = scroll.0.borrow().base_handle.clone();
        let virtualized = items.len()
            > if self.fit {
                FIT_ROWS
            } else if card {
                29
            } else {
                99
            };
        if self.reveal
            && let Some(cursor) = &self.cursor
            && let Some(i) = items.iter().position(|item| matches!(item,Item::Task(r) if r==cursor))
        {
            if virtualized { scroll.scroll_to_item(i, gpui::ScrollStrategy::Center) } else { handle.scroll_to_item(i) }
        }
        let d = div().id("rows").relative().min_h_0().on_drag_move::<Drag>(move |event, _, cx| {
            let p = event.event.position;
            let bounds = event.bounds;
            if bounds.contains(&p) {
                let mut offset = handle.offset();
                if p.y < bounds.top() + px(24.) {
                    offset.y += px(16.)
                } else if p.y > bounds.bottom() - px(24.) {
                    offset.y -= px(16.)
                } else {
                    return;
                }
                handle.set_offset(offset);
                cx.refresh_windows();
            }
        });
        let bar = scrollbar("rows-bar", Axis::Vertical, &scroll);
        if !virtualized {
            let rows = div()
                .id("items")
                .min_h_0()
                .track_scroll(&scroll.0.borrow().base_handle)
                .overflow_y_scroll()
                .children(items.into_iter().map(|item| self.item(item, cx)));
            return d.flex().flex_col().child(rows).child(bar);
        }
        let weak = cx.weak_entity();
        let height = if card {
            if self.inline { 38. } else { 72. }
        } else if self.inline {
            32.
        } else {
            50.
        };
        d.map(|d| if self.fit { d.flex_none().h(px(height * FIT_ROWS as f32)).occlude() } else { d.flex_1() })
            .overflow_hidden()
            .child(
                uniform_list("virtual", items.len(), move |range, _, cx| {
                    weak.update(cx, |this, cx| {
                        range
                            .filter_map(|i| Some(this.item(items.get(i)?.clone(), cx).h(px(height))))
                            .collect::<Vec<_>>()
                    })
                    .unwrap_or_default()
                })
                .track_scroll(scroll.clone())
                .h_full(),
            )
            .child(bar)
    }
    fn list(&self, cx: &Context<Self>) -> Div {
        let o = &self.options;
        let mut items = vec![];
        for column in &self.columns {
            if o.group.is_some() {
                items.push(Item::Head(Cell { column: column.clone(), lane: String::new() }, false, self.count(column)))
            }
            if self.closed(o.group, column) {
                continue;
            }
            for lane in &self.lanes {
                let cell = Cell { column: column.clone(), lane: lane.clone() };
                let rows = self.cells.get(&cell);
                if o.lane.is_some() {
                    items.push(Item::Head(cell, true, rows.map_or(0, Vec::len)))
                }
                if !self.closed(o.lane, lane)
                    && let Some(rows) = rows
                {
                    items.extend(rows.iter().cloned().map(Item::Task))
                }
            }
        }
        div().flex().flex_col().flex_1().min_h_0().px(px(16.)).child(self.items(items, cx))
    }
    fn count(&self, column: &str) -> usize {
        self.cells.iter().filter(|(cell, _)| cell.column == column).map(|(_, rows)| rows.len()).sum()
    }
    fn kanban(&self, cx: &Context<Self>) -> Stateful<Div> {
        let o = &self.options;
        let t = theme(cx);
        let mut board = div()
            .id("kanban")
            .track_scroll(&self.board_scroll)
            .p(px(16.))
            .flex_1()
            .min_h_0()
            .overflow_scroll()
            .flex()
            .flex_col()
            .gap(px(12.));
        for lane in &self.lanes {
            if o.lane.is_some() {
                board = board.child(self.head(
                    Cell { lane: lane.clone(), column: String::new() },
                    true,
                    self.cells.iter().filter(|(c, _)| c.lane == *lane).map(|(_, v)| v.len()).sum(),
                    cx,
                ));
                if self.closed(o.lane, lane) {
                    continue;
                }
            }
            let mut strip = div()
                .flex()
                .gap(px(12.))
                .when(o.lane.is_none(), |d| d.flex_1().min_h_0())
                .when(o.lane.is_some(), |d| d.flex_none().h(px(f32::from(o.lane_height))));
            for column in &self.columns {
                let cell = Cell { column: column.clone(), lane: lane.clone() };
                let closed = self.closed(o.group, column);
                let mut d = div()
                    .id(gpui::SharedString::from(format!("column-{cell:?}")))
                    .debug_selector(|| format!("column-{column}-{lane}"))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .w(px(if closed { 40. } else { f32::from(o.width) }))
                    .child(self.head(cell.clone(), false, self.count(column), cx));
                let target = Target::Cell(cell.clone());
                if !closed {
                    let add = target.clone();
                    let items = self.cells.get(&cell).into_iter().flatten().cloned().map(Item::Task).collect();
                    d = d.child(self.items(items, cx)).child(
                        div()
                            .id("new")
                            .h(px(28.))
                            .flex_none()
                            .cursor_pointer()
                            .text_color(t.text_muted)
                            .debug_selector(|| format!("new-{column}-{lane}"))
                            .child("+ New")
                            .on_click(cx.listener(move |this, _, _, cx| this.create(&add, cx))),
                    )
                }
                strip = strip.child(self.target(d, target, cx));
            }
            board = board.child(strip)
        }
        board
    }
    fn toolbar(&self, cx: &Context<Self>) -> Div {
        let bar = div().flex().flex_none().h(px(32.)).items_center().gap(px(12.)).px(px(16.));
        if let Some((_, relation, closed)) = &self.related {
            return bar
                .child(
                    icon_button(
                        "relationships",
                        if *closed { IconName::ChevronRight } else { IconName::ChevronDown },
                        cx,
                    )
                    .debug_selector(|| "relationships".into())
                    .on_click(cx.listener(|this, _, _, cx| {
                        if let Some((_, _, closed)) = &mut this.related {
                            *closed = !*closed
                        }
                        cx.notify()
                    })),
                )
                .children(RELATIONS.into_iter().enumerate().map(|(i, r)| {
                    div()
                        .id(("related", i))
                        .cursor_pointer()
                        .debug_selector(|| format!("related-{r:?}"))
                        .when(*relation == r, |d| d.text_color(theme(cx).accent_text))
                        .child(format!("{r:?}"))
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if let Some((_, current, closed)) = &mut this.related {
                                *current = r;
                                *closed = false
                            }
                            this.clear();
                            cx.notify()
                        }))
                }));
        }
        bar.child(
            icon_button(
                "layout",
                if self.layout() == Layout::List { IconName::SplitHorizontal } else { IconName::ListUnordered },
                cx,
            )
            .debug_selector(|| "layout".into())
            .on_click(cx.listener(|this, _, _, cx| {
                this.options.layout = if this.layout() == Layout::List { Layout::Kanban } else { Layout::List };
                cx.notify()
            })),
        )
        .child(
            div()
                .id("preset")
                .cursor_pointer()
                .debug_selector(|| "preset".into())
                .child(format!("{:?} ▸", self.options.preset))
                .on_click(cx.listener(|this, _, _, cx| {
                    let mut presets = PRESETS.into_iter().cycle();
                    presets.find(|p| *p == this.options.preset);
                    if let Some(next) = presets.next() {
                        this.options.preset = next
                    }
                    this.clear();
                    cx.notify()
                })),
        )
        .child(div().text_color(theme(cx).text_muted).child(self.search.clone()))
    }
    fn message(&self, p: Prompt) -> String {
        match p{
        Prompt::Help=>"J/K ↑↓ · H/L ←→ · Shift extend · X toggle · Enter open · E edit · C create · / search · Esc clear · Mod+A all · Mod+K actions · Mod+Z undo".into(),
        Prompt::Actions=>"S status · P priority · D due · Shift+H scheduled · T tags · M move · X toggle · E edit · C create".into(),
        Prompt::Confirm=>format!("Enter to apply · Esc to cancel: {}",self.pending.iter().filter_map(|(p,n)|{
            let (_,old)=self.notes.get(*self.links.get(p.as_str())?)?;
            let edits=[Title,Status,Priority,Due,Scheduled,Tags,Contexts,Projects,Manual].into_iter().filter(|f|f.values(n)!=f.values(old)).map(|f|format!("{f:?} → {}",f.values(n).join(", "))).collect::<Vec<_>>();
            Some(format!("{}: {}",p.as_str(),edits.join(", ")))
        }).collect::<Vec<_>>().join("; ")),
        Prompt::Move=>format!("Move: {} → {}",self.input,self.move_target().map(|c|format!("{} {}",c.column,c.lane)).unwrap_or_default()),
        _=>format!("{p:?}: {}",self.input)
    }
    }
}
impl Render for TaskBoard {
    fn render(&mut self, w: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.rebuild();
        self.inline = if self.layout() == Layout::Kanban {
            self.options.compact
        } else {
            self.options.inline.unwrap_or(w.viewport_size().width >= px(640.))
        };
        let t = theme(cx);
        let mut d = div()
            .id("task-board")
            .relative()
            .track_focus(&self.focus)
            .key_context("TaskBoard")
            .on_key_down(cx.listener(Self::key))
            .flex()
            .flex_col()
            .size_full()
            .overflow_hidden()
            .bg(t.background)
            .text_color(t.text)
            .text_size(FONT_UI_SMALL)
            .child(self.toolbar(cx));
        if let Some(p) = self.prompt {
            d = d.child(div().flex_none().p(px(8.)).bg(t.surface).child(self.message(p)))
        }
        if self.related.as_ref().is_some_and(|(_, _, closed)| *closed) {
            return d;
        }
        if self.columns.is_empty() || self.lanes.is_empty() {
            return d.child(div().p(px(16.)).text_color(t.text_faint).child("No tasks match"));
        }
        let board = match self.layout() {
            Layout::List => d.child(self.list(cx)),
            Layout::Kanban => d
                .child(self.kanban(cx))
                .child(scrollbar("board-x", Axis::Horizontal, &self.board_scroll))
                .child(scrollbar("board-y", Axis::Vertical, &self.board_scroll)),
        };
        self.reveal = false;
        board
    }
}
