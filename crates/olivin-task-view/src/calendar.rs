//! Calendar projections use vault wall time. The host owns the clock, subscriptions and all writes.
use std::{
    cell::Cell,
    collections::{BTreeMap, HashSet},
    rc::Rc,
};

use crate::TaskEvent;
use chrono::{
    DateTime, Datelike, Months, NaiveDate as Day, NaiveDateTime as Stamp, NaiveTime, TimeDelta as Delta, TimeZone, Utc,
    Weekday,
};
use chrono_tz::Tz;
use gpui::{
    App, AppContext as _, Axis, Context, Div, Entity, EventEmitter, FocusHandle, Focusable, Hsla, InteractiveElement,
    IntoElement, KeyDownEvent, MouseButton, MouseDownEvent, MouseUpEvent, ParentElement, Pixels, Point, Render,
    ScrollHandle, StatefulInteractiveElement, Styled, Window, canvas, div, prelude::FluentBuilder, px, relative,
};
use olivin_core::VaultPath;
use olivin_editor::Editor;
use olivin_tasks::{TaskNote, dates, ics, notes, rrule, time};
use olivin_ui::{FONT_UI_SMALL, FONT_UI_SMALLER, IconName, RADIUS_S, icon_button, scrollbar, theme};

#[cfg(test)]
#[path = "calendar_tests.rs"]
mod calendar_tests;

#[derive(Debug, Clone)]
pub enum CalendarEvent {
    Daily {
        day: Day,
        create: bool,
    },
    /// Replace the exact previous block in its daily note, insert a new one (`previous` is `None`), or delete it
    /// (`block` is `None`). A new block has an empty id.
    Block {
        previous: Option<time::TimeBlock>,
        block: Option<time::TimeBlock>,
    },
    /// Undo (or redo) the last change of time blocks: one step, also when it touched two daily notes.
    Undo {
        redo: bool,
    },
    Refresh,
    /// A change of an event of a connected calendar.
    Remote(RemoteChange),
    /// The host resolves the configured folder, filename, and templates using Event::variables.
    Meeting {
        event: ics::Event,
        series: bool,
    },
}

/// A calendar events can be made in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RemoteCalendar {
    pub key: String,
    pub name: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RemoteChange {
    Create {
        calendar: String,
        title: String,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
        all_day: bool,
    },
    /// Moved, sized, or renamed (`title`). `uid` is the one of the event in the feeds.
    Update {
        uid: String,
        title: Option<String>,
        start: DateTime<Utc>,
        end: DateTime<Utc>,
    },
    /// `series`: every event of the series, else this one.
    Delete {
        uid: String,
        series: bool,
    },
}

/// What the text field is for.
#[derive(Debug, Clone, PartialEq)]
enum Field {
    Title(usize),
    Attach(usize),
    EventTitle(usize),
    NewEvent(String),
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Mode {
    Month,
    Week,
    Day,
    Year,
    List,
    Custom,
    Mini,
    Agenda,
}

#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Layer {
    Scheduled,
    Due,
    Recurrence,
    Feeds,
    Entries,
    Blocks,
    Custom,
    Completed,
    Skipped,
    Spans,
}

pub struct PropertyEvent {
    pub start: String,
    pub end: Option<String>,
    pub title: Option<String>,
    pub accent: Option<Hsla>,
}

pub struct Options {
    pub custom_days: u16,
    /// Zero selects a calendar month.
    pub agenda_days: u16,
    pub first_weekday: Weekday,
    pub color_by: crate::ColorBy,
    pub weekends: bool,
    pub week_numbers: bool,
    pub work_hours: std::ops::Range<u8>,
    pub twelve_hour: bool,
    pub hour_height: u16,
    pub snap_minutes: u16,
    pub grid_minutes: u16,
    pub minimum_height: u8,
    pub all_day_limit: usize,
    pub timed_limit: usize,
    pub simultaneous_limit: usize,
    pub overlap: bool,
    pub today_width: u8,
    pub show_now: bool,
    pub preview: bool,
    pub create_daily: bool,
    pub hide_subtasks: bool,
    pub hidden: HashSet<Layer>,
    pub properties: Vec<PropertyEvent>,
    pub mini_property: String,
    pub series: bool,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            custom_days: 3,
            agenda_days: 7,
            first_weekday: Weekday::Mon,
            color_by: crate::ColorBy::None,
            weekends: true,
            week_numbers: false,
            work_hours: 0..24,
            twelve_hour: false,
            hour_height: 48,
            snap_minutes: 15,
            grid_minutes: 60,
            minimum_height: 18,
            all_day_limit: 0,
            timed_limit: 0,
            simultaneous_limit: 0,
            overlap: false,
            today_width: 1,
            show_now: true,
            preview: true,
            create_daily: true,
            hide_subtasks: false,
            hidden: HashSet::from([Layer::Completed, Layer::Skipped, Layer::Spans]),
            properties: Vec::new(),
            mini_property: "Due".into(),
            series: false,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    Scheduled,
    Due,
    Pattern,
    Entry(usize),
    Block,
    Feed,
    Property(usize),
    Span,
    Density,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Item {
    kind: Kind,
    index: usize,
    start: Stamp,
    timed: bool,
    end: Stamp,
}

impl Item {
    fn editable(self, mode: Mode) -> bool {
        match self.kind {
            Kind::Scheduled | Kind::Due | Kind::Block | Kind::Entry(_) => true,
            Kind::Pattern => !matches!(mode, Mode::List | Mode::Agenda),
            _ => false,
        }
    }
}

#[derive(Clone, Copy)]
enum Drag {
    Event { item: Item, from: Point<Pixels>, resize: bool, open: bool },
    Range(Stamp),
}

pub struct TaskCalendar {
    pub open_on_click: bool,
    focus: FocusHandle,
    scroll: ScrollHandle,
    panel_scroll: ScrollHandle,
    notes: Vec<(VaultPath, TaskNote)>,
    feeds: Vec<ics::Event>,
    blocks: Vec<time::TimeBlock>,
    zone: Tz,
    now: Stamp,
    pub day: Day,
    pub mode: Mode,
    pub options: Options,
    selection: Vec<Item>,
    drag: Option<Drag>,
    range: Option<(Stamp, Stamp)>,
    expanded: HashSet<Day>,
    layers: bool,
    search: Option<String>,
    /// The text field of the panel and what it is for.
    entry: Option<(Field, Entity<Editor>)>,
    focus_entry: bool,
    remote_calendars: Vec<RemoteCalendar>,
    /// The events of the feeds that can be changed, and whether each is one of a series.
    remote_events: BTreeMap<String, bool>,
    /// The delete of an event waits for the answer.
    confirm: bool,
    width: Rc<Cell<Pixels>>,
}

impl EventEmitter<TaskEvent> for TaskCalendar {}
impl EventEmitter<CalendarEvent> for TaskCalendar {}
impl Focusable for TaskCalendar {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

fn midnight(day: Day) -> Stamp {
    day.and_time(NaiveTime::MIN)
}
fn stamp(raw: &str) -> Option<Stamp> {
    raw.parse::<Day>()
        .ok()
        .map(midnight)
        .or_else(|| Stamp::parse_from_str(raw, "%FT%H:%M").ok())
        .or_else(|| raw.parse().ok())
}
fn value(start: Stamp, timed: bool) -> String {
    start.format(if timed { "%FT%H:%M" } else { "%F" }).to_string()
}
fn days(day: Day, count: i64) -> Day {
    day.checked_add_signed(Delta::days(count)).unwrap_or(day)
}
fn clock(at: Stamp, twelve: bool) -> String {
    at.format(if twelve { "%-I:%M %p" } else { "%H:%M" }).to_string()
}
fn matches(text: &str, needle: &str) -> bool {
    let lower = text.to_lowercase();
    let mut chars = lower.chars();
    needle.to_lowercase().chars().all(|c| chars.any(|x| x == c))
}

type Schedule = BTreeMap<Day, Vec<Item>>;

impl TaskCalendar {
    pub fn new(now: DateTime<Utc>, zone: Tz, cx: &mut Context<Self>) -> Self {
        let now = now.with_timezone(&zone).naive_local();
        Self {
            focus: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            panel_scroll: ScrollHandle::new(),
            notes: vec![],
            feeds: vec![],
            blocks: vec![],
            zone,
            now,
            day: now.date(),
            mode: Mode::Month,
            open_on_click: false,
            options: Options::default(),
            selection: vec![],
            drag: None,
            range: None,
            expanded: HashSet::new(),
            layers: false,
            search: None,
            entry: None,
            focus_entry: false,
            remote_calendars: vec![],
            remote_events: BTreeMap::new(),
            confirm: false,
            width: Rc::default(),
        }
    }

    pub fn set(
        &mut self,
        notes: Vec<(VaultPath, TaskNote)>,
        feeds: Vec<ics::Event>,
        blocks: Vec<time::TimeBlock>,
        cx: &mut Context<Self>,
    ) {
        self.clear();
        self.notes = notes;
        self.feeds = feeds;
        self.blocks = blocks;
        cx.notify();
    }

    /// Which events of the feeds can be changed, and where new ones can be made.
    pub fn set_remote(
        &mut self,
        calendars: Vec<RemoteCalendar>,
        events: BTreeMap<String, bool>,
        cx: &mut Context<Self>,
    ) {
        self.remote_calendars = calendars;
        self.remote_events = events;
        cx.notify();
    }

    fn editable(&self, item: Item) -> bool {
        item.editable(self.mode())
            || item.kind == Kind::Feed
                && self.feeds.get(item.index).is_some_and(|f| self.remote_events.contains_key(&f.uid))
    }

    pub fn tick(&mut self, now: DateTime<Utc>, cx: &mut Context<Self>) {
        self.now = self.local(now);
        cx.notify();
    }

    fn clear(&mut self) {
        self.entry = None;
        self.confirm = false;
        self.selection.clear();
        self.drag = None;
        self.range = None;
    }
    fn local(&self, at: DateTime<Utc>) -> Stamp {
        at.with_timezone(&self.zone).naive_local()
    }
    fn utc(&self, at: Stamp) -> Option<DateTime<Utc>> {
        self.zone.from_local_datetime(&at).single().map(|t| t.with_timezone(&Utc))
    }
    fn visible(&self, layer: Layer) -> bool {
        !self.options.hidden.contains(&layer)
    }
    fn mode(&self) -> Mode {
        if self.mode == Mode::Week && self.width.get() < px(640.) { Mode::List } else { self.mode }
    }
    fn week(&self, day: Day) -> Day {
        days(day, -i64::from(day.weekday().days_since(self.options.first_weekday)))
    }
    fn bounds(&self) -> (Day, Day) {
        let day = self.day;
        let (first, count) = match self.mode() {
            Mode::Month | Mode::Mini => (self.week(day.with_day(1).unwrap_or(day)), 42),
            Mode::Year => {
                let first = day.with_ordinal(1).unwrap_or(day);
                return (first, day.with_ordinal(366).or_else(|| day.with_ordinal(365)).unwrap_or(day));
            }
            Mode::Week => (self.week(day), 7),
            Mode::Day => (day, 1),
            Mode::List => (if self.mode == Mode::Week { self.week(day) } else { day }, 7),
            Mode::Agenda if self.options.agenda_days == 0 => {
                let first = day.with_day(1).unwrap_or(day);
                return (first, first.checked_add_months(Months::new(1)).and_then(|d| d.pred_opt()).unwrap_or(day));
            }
            Mode::Agenda => (day, i64::from(self.options.agenda_days)),
            Mode::Custom => (day, i64::from(self.options.custom_days.max(1))),
        };
        (first, days(first, count - 1))
    }
    fn navigate(&mut self, step: i64) {
        self.clear();
        self.expanded.clear();
        self.day = match self.mode {
            Mode::Agenda if self.options.agenda_days == 0 => {
                let first = self.bounds().0;
                if step < 0 {
                    first.checked_sub_months(Months::new(1))
                } else {
                    first.checked_add_months(Months::new(1))
                }
                .unwrap_or(first)
            }
            Mode::Year | Mode::Month | Mode::Mini => {
                let by = Months::new(if self.mode == Mode::Year { 12 } else { 1 });
                if step < 0 { self.day.checked_sub_months(by) } else { self.day.checked_add_months(by) }
                    .unwrap_or(self.day)
            }
            _ => {
                let (a, b) = self.bounds();
                days(self.day, step * ((b - a).num_days() + 1))
            }
        };
    }
    fn title(&self, item: Item) -> &str {
        match item.kind {
            Kind::Block => self.blocks.get(item.index).map(|b| b.title.as_str()),
            Kind::Feed => self.feeds.get(item.index).map(|f| f.title.as_str()),
            _ => self.notes.get(item.index).map(|(path, note)| {
                if let Kind::Property(i) = item.kind
                    && let Some(key) = self.options.properties.get(i).and_then(|p| p.title.as_ref())
                    && let Some(title) = note.extra.get(key).and_then(|x| x.as_str())
                {
                    return title;
                }
                if note.title.is_empty() { path.stem() } else { &note.title }
            }),
        }
        .unwrap_or_default()
    }

    fn property_date(&self, n: &TaskNote, key: &str) -> Option<Stamp> {
        let raw = match key {
            "Due" => n.due.as_deref(),
            "Scheduled" => n.scheduled.as_deref(),
            "Created" => n.date_created.as_deref(),
            "Modified" => n.date_modified.as_deref(),
            key => n.extra.get(key).and_then(|v| v.as_str()),
        }?;
        stamp(raw).or_else(|| raw.parse().ok().map(|t| self.local(t)))
    }

    fn project(&self) -> Schedule {
        let (first, last) = self.bounds();
        let mut schedule = Schedule::new();
        let mut add = |item: Item| {
            if self.search.as_ref().is_some_and(|q| !matches(self.title(item), q)) {
                return;
            }
            let end = item
                .end
                .checked_sub_signed(Delta::nanoseconds(1))
                .unwrap_or(item.end)
                .date()
                .max(item.start.date())
                .min(last);
            let start = item.start.date().max(first);
            for i in 0..=(end - start).num_days() {
                schedule.entry(days(start, i)).or_default().push(item);
            }
        };
        let children: HashSet<_> = self
            .notes
            .iter()
            .filter_map(|(_, n)| {
                Some((n.extra.get("recurrence_parent")?.as_str()?, n.extra.get("occurrence_date")?.as_str()?))
            })
            .collect();
        for (index, (path, n)) in self.notes.iter().enumerate() {
            if n.archived
                || (!self.visible(Layer::Completed) && (n.completed_date.is_some() || n.status == "done"))
                || (self.mode == Mode::Agenda && self.options.hide_subtasks && n.extra.contains_key("parent"))
            {
                continue;
            }
            let property = |key: &str| n.extra.get(key).and_then(|v| v.as_str());
            let mut task = |kind, start: Stamp, timed: bool, end: Option<Stamp>| {
                let duration = Delta::minutes(i64::from(n.time_estimate.unwrap_or(30)));
                let end = end.or_else(|| timed.then(|| start.checked_add_signed(duration)).flatten()).unwrap_or(start);
                add(Item { kind, index, start, timed, end });
            };
            if self.mode == Mode::Mini {
                if let Some(at) = self.property_date(n, &self.options.mini_property) {
                    task(Kind::Density, at, false, None);
                }
                continue;
            }
            let scheduled = n.scheduled.as_deref().and_then(stamp);
            let due = n.due.as_deref().and_then(stamp);
            if self.mode == Mode::Agenda
                && scheduled.is_none()
                && due.is_none()
                && let Some(at) = self.property_date(n, "Created")
            {
                task(Kind::Density, at, false, None);
            }
            for (layer, kind, raw) in
                [(Layer::Scheduled, Kind::Scheduled, n.scheduled.as_deref()), (Layer::Due, Kind::Due, n.due.as_deref())]
            {
                if self.visible(layer)
                    && let Some(raw) = raw
                    && let Some(start) = stamp(raw)
                {
                    task(kind, start, raw.contains('T'), None);
                }
            }
            if self.visible(Layer::Spans)
                && let (Some(a), Some(b)) = (scheduled, due)
                && a.date() < b.date()
            {
                task(Kind::Span, midnight(a.date()), false, Some(midnight(days(b.date(), 1))));
            }
            if self.visible(Layer::Recurrence)
                && let Ok(rule) = rrule::Rule::from_task(n)
            {
                let link = notes::link(path, false);
                for at in rule.between(first, last) {
                    let date = at.date().to_string();
                    if scheduled.is_some_and(|s| s.date() == at.date())
                        || property("recurrence_original_date") == Some(&date)
                        || children.contains(&(link.as_str(), date.as_str()))
                        || (!self.visible(Layer::Completed) && n.complete_instances.contains(&date))
                        || (!self.visible(Layer::Skipped) && n.skipped_instances.contains(&date))
                    {
                        continue;
                    }
                    task(Kind::Pattern, at, rule.timed, None);
                }
            }
            if self.visible(Layer::Custom) {
                for (i, p) in self.options.properties.iter().enumerate() {
                    if let Some(raw) = property(&p.start)
                        && let Some(start) = stamp(raw)
                    {
                        task(
                            Kind::Property(i),
                            start,
                            raw.contains('T'),
                            p.end.as_deref().and_then(property).and_then(stamp),
                        );
                    }
                }
            }
            if self.visible(Layer::Entries) {
                for (i, e) in n.time_entries.iter().enumerate() {
                    if let Ok(start) = e.start.parse()
                        && let Some(end) = e.end.as_deref().and_then(|s| s.parse().ok())
                    {
                        task(Kind::Entry(i), self.local(start), true, Some(self.local(end)));
                    }
                }
            }
        }
        if self.mode != Mode::Mini && self.visible(Layer::Blocks) {
            for (index, b) in self.blocks.iter().enumerate() {
                add(Item { kind: Kind::Block, index, start: self.local(b.start), timed: true, end: self.local(b.end) });
            }
        }
        if self.mode != Mode::Mini && self.visible(Layer::Feeds) {
            for (index, f) in self.feeds.iter().enumerate() {
                add(Item {
                    kind: Kind::Feed,
                    index,
                    start: self.local(f.start),
                    timed: !f.all_day,
                    end: self.local(f.end),
                });
            }
        }
        for items in schedule.values_mut() {
            items.sort_by_key(|i| (i.timed, i.start));
        }
        schedule
    }

    fn press(&mut self, item: Item, e: &MouseDownEvent, resize: bool) {
        self.range = None;
        let multiple = e.modifiers.shift || e.modifiers.secondary();
        if multiple && let Some(i) = self.selection.iter().position(|x| *x == item) {
            self.selection.remove(i);
            self.drag = None;
            return;
        }
        if !multiple && !self.selection.contains(&item) {
            self.selection.clear();
        }
        if !self.selection.contains(&item) {
            self.selection.push(item);
        }
        let open = self.open_on_click && !multiple && !resize && !matches!(item.kind, Kind::Block | Kind::Feed);
        self.drag = (open || self.editable(item)).then_some(Drag::Event { item, from: e.position, resize, open });
    }

    fn drop_at(&mut self, day: Day, time: Option<NaiveTime>, pos: Point<Pixels>, cx: &mut Context<Self>) {
        match self.drag.take() {
            Some(Drag::Range(start)) => {
                let Some(end) = time.map(|t| day.and_time(t)) else { return };
                let end = if end == start { start.checked_add_signed(self.snap()).unwrap_or(start) } else { end };
                self.range = Some((start.min(end), start.max(end)));
            }
            Some(Drag::Event { item, from, open, .. }) if (pos.x - from.x).abs() + (pos.y - from.y).abs() <= px(3.) => {
                if open && let Some((path, _)) = self.notes.get(item.index) {
                    cx.emit(TaskEvent::Open { path: path.clone(), line: None, new_tab: false });
                }
            }
            Some(Drag::Event { item, resize, .. }) if self.editable(item) => {
                let grid = matches!(self.mode(), Mode::Week | Mode::Custom | Mode::Day);
                let timed = if grid { time.is_some() } else { item.timed };
                let target = day.and_time(time.unwrap_or(if timed { item.start.time() } else { NaiveTime::MIN }));
                if resize {
                    self.change(Delta::zero(), None, Some(target), cx);
                } else {
                    self.change(target - item.start, Some(timed), None, cx);
                }
            }
            _ => {}
        }
        cx.notify();
    }

    // Validate the entire selection before emitting a single host action.
    fn change(&self, by: Delta, timed: Option<bool>, resize: Option<Stamp>, cx: &mut Context<Self>) -> Option<()> {
        let first = *self.selection.first()?;
        let batch = self.selection.len() > 1;
        if !self.editable(first) || (batch && (resize.is_some() || !matches!(first.kind, Kind::Scheduled | Kind::Due)))
        {
            return None;
        }
        let mut edits = Vec::new();
        for &item in &self.selection {
            if item.kind != first.kind || item.timed != first.timed {
                return None;
            }
            let start = item.start.checked_add_signed(by)?;
            let end = resize.or_else(|| item.end.checked_add_signed(by))?;
            let timed = timed.unwrap_or(item.timed);
            if timed && self.zone.from_local_datetime(&start).single().is_none() {
                return None;
            }
            if item.kind == Kind::Feed {
                let event = self.feeds.get(item.index)?;
                let (from, to) = match (resize, timed) {
                    (Some(to), _) => (item.start, to),
                    (None, true) => (start, end),
                    (None, false) => (start.date().and_time(NaiveTime::MIN), end),
                };
                // A move between the hours and the day line is not one an event can make here.
                if timed != item.timed || to <= from {
                    return None;
                }
                let (start, end) = (self.utc(from)?, self.utc(to)?);
                let uid = event.uid.clone();
                cx.emit(CalendarEvent::Remote(RemoteChange::Update { uid, title: None, start, end }));
                return Some(());
            }
            if item.kind == Kind::Block {
                let previous = self.blocks.get(item.index)?.clone();
                let mut block = previous.clone();
                if !timed || !block.move_to(self.utc(start)?, self.utc(end)?) {
                    return None;
                }
                cx.emit(CalendarEvent::Block { previous: Some(previous), block: Some(block) });
                return Some(());
            }
            let (path, original) = self.notes.get(item.index)?;
            let mut note = original.clone();
            let raw = value(start, timed);
            match item.kind {
                Kind::Entry(i) => {
                    if !timed {
                        return None;
                    }
                    let entry = note.time_entries.get_mut(i)?;
                    *entry = time::log(self.utc(start)?, self.utc(end)?, entry.description.clone())?;
                }
                _ if resize.is_some() => {
                    if end <= start {
                        return None;
                    }
                    note.time_estimate = Some((end - start).num_minutes().try_into().ok()?);
                }
                Kind::Due => note.due = Some(raw),
                Kind::Scheduled => note.scheduled = Some(raw),
                Kind::Pattern => {
                    let rule = rrule::Rule::from_task(&note).ok()?;
                    if let Some(child) =
                        rrule::move_pattern(&mut note, &notes::link(path, false), item.start.date(), &raw).ok()?
                    {
                        cx.emit(TaskEvent::CreateNote(child));
                        return Some(());
                    }
                    if !note.extra.contains_key("recurrence_original_date")
                        && let Some(next) = note.scheduled.as_deref().and_then(stamp)
                        && next.time() == rule.start.time()
                    {
                        note.scheduled = Some(value(next.date().and_time(start.time()), timed));
                    }
                }
                _ => return None,
            }
            edits.push((path.clone(), note));
        }
        if batch {
            cx.emit(TaskEvent::EditNotes(edits));
        } else {
            let (path, note) = edits.pop()?;
            cx.emit(TaskEvent::EditNote(path, note));
        }
        Some(())
    }

    fn log(&self, i: usize, cx: &mut Context<Self>) -> Option<()> {
        let (start, end) = self.range?;
        let (path, mut note) = self.notes.get(i)?.clone();
        note.time_entries.push(time::log(self.utc(start)?, self.utc(end)?, None)?);
        cx.emit(TaskEvent::EditNote(path, note));
        Some(())
    }
    fn block(&self, task: Option<usize>, cx: &mut Context<Self>) -> Option<()> {
        let (a, b) = self.range?;
        let (title, tasks) = match task {
            Some(i) => {
                let (path, note) = self.notes.get(i)?;
                (note.title.clone(), vec![notes::link(path, false)])
            }
            None => ("Time block".into(), vec![]),
        };
        let block = time::TimeBlock { title, tasks, start: self.utc(a)?, end: self.utc(b)?, ..Default::default() };
        cx.emit(CalendarEvent::Block { previous: None, block: Some(block) });
        Some(())
    }
    /// Emits the selected block changed by `edit`, or deleted when `edit` is `None`.
    fn edit_block(&self, index: usize, edit: Option<&dyn Fn(&mut time::TimeBlock)>, cx: &mut Context<Self>) {
        let Some(previous) = self.blocks.get(index).cloned() else { return };
        let block = edit.map(|edit| {
            let mut block = previous.clone();
            edit(&mut block);
            block
        });
        cx.emit(CalendarEvent::Block { previous: Some(previous), block });
    }
    fn begin_entry(&mut self, field: Field, cx: &mut Context<Self>) {
        let (text, hint) = match &field {
            Field::Attach(_) => (String::new(), "Note"),
            Field::Title(i) => (self.blocks.get(*i).map(|b| b.title.clone()).unwrap_or_default(), "Title"),
            Field::EventTitle(i) => (self.feeds.get(*i).map(|f| f.title.clone()).unwrap_or_default(), "Title"),
            Field::NewEvent(_) => (String::new(), "Title"),
        };
        let editor = cx.new(|cx| Editor::single_line(text, hint, cx));
        self.entry = Some((field, editor));
        self.focus_entry = true;
    }
    fn finish_entry(&mut self, cx: &mut Context<Self>) {
        let Some((field, editor)) = self.entry.take() else { return };
        let text = editor.read(cx).text().trim().to_owned();
        if text.is_empty() {
            return;
        }
        match field {
            Field::Title(index) => self.edit_block(index, Some(&|b: &mut time::TimeBlock| b.title = text.clone()), cx),
            Field::Attach(index) => self.edit_block(
                index,
                Some(&|b: &mut time::TimeBlock| {
                    let name = text.trim_start_matches("[[").trim_end_matches("]]");
                    if !b.tasks.iter().any(|t| t.trim_start_matches("[[").trim_end_matches("]]") == name) {
                        b.tasks.push(format!("[[{name}]]"));
                    }
                }),
                cx,
            ),
            Field::EventTitle(index) => {
                let Some(f) = self.feeds.get(index) else { return };
                let (uid, start, end) = (f.uid.clone(), f.start, f.end);
                cx.emit(CalendarEvent::Remote(RemoteChange::Update { uid, title: Some(text), start, end }));
            }
            Field::NewEvent(calendar) => {
                let Some((start, end)) = self.range.and_then(|(a, b)| Some((self.utc(a)?, self.utc(b)?))) else {
                    return;
                };
                // A range drawn over whole days makes an all-day event.
                let all_day = self.range.is_some_and(|(a, b)| a.time() == NaiveTime::MIN && b.time() == NaiveTime::MIN);
                cx.emit(CalendarEvent::Remote(RemoteChange::Create { calendar, title: text, start, end, all_day }));
                self.range = None;
            }
        }
    }
    /// The text field of the panel, when it is open.
    fn entry_field(&self, cx: &Context<Self>) -> Option<Div> {
        let (field, editor) = self.entry.as_ref()?;
        let what = if matches!(field, Field::Attach(_)) { "Note" } else { "Title" };
        Some(
            div()
                .flex()
                .items_center()
                .gap(px(4.))
                .w(px(260.))
                .h(px(26.))
                .child(format!("{what}:"))
                .child(div().flex_1().debug_selector(|| "cal-block-field".into()).child(editor.clone()))
                .capture_key_down(cx.listener(|this, e: &KeyDownEvent, window, cx| {
                    match e.keystroke.key.as_str() {
                        "escape" => this.entry = None,
                        "enter" => this.finish_entry(cx),
                        _ => return,
                    }
                    window.focus(&this.focus);
                    cx.stop_propagation();
                    cx.notify();
                })),
        )
    }
    fn delete_event(&mut self, index: usize, series: bool, cx: &mut Context<Self>) {
        if let Some(f) = self.feeds.get(index) {
            cx.emit(CalendarEvent::Remote(RemoteChange::Delete { uid: f.uid.clone(), series }));
        }
        self.clear();
    }
    fn snap(&self) -> Delta {
        Delta::minutes(i64::from(self.options.snap_minutes.clamp(1, 1440)))
    }
    fn key(&mut self, e: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let key = e.keystroke.key.as_str();
        let mods = e.keystroke.modifiers;
        // The field of a block takes its own keys.
        if self.entry.is_some() {
            return;
        }
        if mods.secondary() {
            if key == "z" {
                cx.emit(CalendarEvent::Undo { redo: mods.shift });
                cx.stop_propagation();
            }
            return;
        }
        if let Some(query) = self.search.as_mut() {
            match key {
                "escape" => self.search = None,
                "backspace" => {
                    query.pop();
                }
                "enter" => {
                    let text = self.search.take().unwrap_or_default();
                    if let Some(day) = dates::parse_day(&text, self.now.date()).or_else(|| {
                        self.notes.iter().find_map(|(_, n)| {
                            if !matches(&n.title, &text) {
                                return None;
                            }
                            if self.mode == Mode::Mini {
                                return self.property_date(n, &self.options.mini_property).map(|d| d.date());
                            }
                            let raw = if self.options.mini_property == "Scheduled" {
                                n.scheduled.as_ref().or(n.due.as_ref())
                            } else {
                                n.due.as_ref().or(n.scheduled.as_ref())
                            };
                            raw.and_then(|s| stamp(s)).map(|d| d.date())
                        })
                    }) {
                        self.day = day;
                    }
                }
                "space" => query.push(' '),
                _ if key.chars().count() == 1 => query.push_str(key),
                _ => return,
            }
        } else if mods.alt && !self.selection.is_empty() {
            let by = match key {
                "left" => Delta::days(-1),
                "right" => Delta::days(1),
                "up" => -self.snap(),
                "down" => self.snap(),
                _ => return,
            };
            self.change(by, None, None, cx);
        } else {
            match key {
                "escape" => self.clear(),
                "[" => self.navigate(-1),
                "]" | "n" => self.navigate(1),
                "w" => self.mode = Mode::Week,
                "m" => self.mode = Mode::Month,
                "p" if self.selection.is_empty() => self.navigate(-1),
                "d" if self.selection.is_empty() => self.mode = Mode::Day,
                "t" if self.selection.is_empty() => self.day = self.now.date(),
                "/" => self.search = Some(String::new()),
                "enter" if self.mode == Mode::Mini => self.mode = Mode::Day,
                _ if self.mode == Mode::Mini => {
                    let by = match key {
                        "left" => -1,
                        "right" => 1,
                        "up" => -7,
                        "down" => 7,
                        _ => return,
                    };
                    self.day = days(self.day, by);
                }
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify();
    }
}

fn button(
    label: impl Into<String>,
    active: bool,
    cx: &Context<TaskCalendar>,
    action: impl Fn(&mut TaskCalendar, &mut Context<TaskCalendar>) + 'static,
) -> impl IntoElement {
    let label = label.into();
    let colors = theme(cx);
    div()
        .id(gpui::SharedString::from(label.clone()))
        .debug_selector(|| format!("cal-{label}"))
        .flex_none()
        .px(px(6.))
        .h(px(26.))
        .line_height(px(26.))
        .rounded(RADIUS_S)
        .cursor_pointer()
        .when(active, |d| d.bg(colors.selection))
        .hover(|s| s.bg(colors.surface_hover))
        .child(label)
        .on_click(cx.listener(move |this, _, _, cx| {
            action(this, cx);
            cx.notify();
        }))
}

impl TaskCalendar {
    fn toolbar(&self, cx: &Context<Self>) -> Div {
        let mut bar = div().flex().flex_wrap().items_center().flex_none().bg(theme(cx).surface).p(px(4.));
        for (name, icon, by) in [("previous", IconName::ChevronLeft, -1), ("next", IconName::ChevronRight, 1)] {
            bar = bar.child(icon_button(name, icon, cx).debug_selector(|| format!("cal-{name}")).on_click(
                cx.listener(move |this, _, _, cx| {
                    this.navigate(by);
                    cx.notify();
                }),
            ));
        }
        bar = bar
            .child(button("Today", false, cx, |s, _| {
                s.clear();
                s.day = s.now.date();
            }))
            .child(self.day.format("%b %Y").to_string());
        for mode in [Mode::Month, Mode::Week, Mode::Day, Mode::Year, Mode::List, Mode::Custom, Mode::Mini, Mode::Agenda]
        {
            bar = bar.child(button(format!("{mode:?}"), self.mode == mode, cx, move |s, _| {
                s.clear();
                s.mode = mode;
            }));
        }
        bar = bar
            .child(button("Layers", self.layers, cx, |s, _| s.layers = !s.layers))
            .child(button("Search", self.search.is_some(), cx, |s, _| {
                s.clear();
                s.search = if s.search.is_some() { None } else { Some(String::new()) };
            }))
            .when_some(self.search.clone(), |d, q| d.child(format!("{q}▏")));
        if self.layers {
            for layer in [
                Layer::Scheduled,
                Layer::Due,
                Layer::Recurrence,
                Layer::Entries,
                Layer::Blocks,
                Layer::Feeds,
                Layer::Custom,
                Layer::Completed,
                Layer::Skipped,
                Layer::Spans,
            ] {
                let label = if layer == Layer::Custom { "Properties".to_owned() } else { format!("{layer:?}") };
                bar = bar.child(button(label, self.visible(layer), cx, move |s, _| {
                    s.clear();
                    if !s.options.hidden.remove(&layer) {
                        s.options.hidden.insert(layer);
                    }
                }));
            }
        }
        match self.mode {
            Mode::Mini => {
                for key in ["Due", "Scheduled", "Created", "Modified"] {
                    bar = bar.child(button(format!("By {key}"), self.options.mini_property == key, cx, move |s, _| {
                        s.options.mini_property = key.into()
                    }));
                }
            }
            Mode::Agenda => {
                bar = bar.child(button("Overdue", false, cx, |s, _| {
                    if let Some(first) = s
                        .notes
                        .iter()
                        .filter(|(_, n)| !n.archived && n.completed_date.is_none() && n.status != "done")
                        .filter_map(|(_, n)| stamp(n.due.as_deref()?))
                        .map(|d| d.date())
                        .filter(|d| *d < s.now.date())
                        .min()
                    {
                        s.day = first;
                    }
                }));
                bar = bar.child(button("1 month", self.options.agenda_days == 0, cx, |s, _| s.options.agenda_days = 0));
                for count in [1, 7, 30, 365] {
                    bar = bar.child(button(format!("{count}d"), self.options.agenda_days == count, cx, move |s, _| {
                        s.options.agenda_days = count
                    }));
                }
            }
            Mode::Custom => {
                let count = self.options.custom_days.max(1);
                bar = bar
                    .child(button("Fewer days", false, cx, |s, _| {
                        s.options.custom_days = s.options.custom_days.saturating_sub(1).max(1)
                    }))
                    .child(format!("{count} days"))
                    .child(button("More days", false, cx, |s, _| {
                        s.options.custom_days = s.options.custom_days.max(1).saturating_add(1)
                    }));
            }
            _ => {}
        }
        bar
    }

    fn panel(&self, cx: &Context<Self>) -> Div {
        let mut panel = div().flex().flex_wrap().items_center().bg(theme(cx).surface);
        if let Some((a, b)) = self.range {
            panel = panel.child(format!("{a} – {b}")).children(self.entry_field(cx));
            for calendar in &self.remote_calendars {
                let key = calendar.key.clone();
                panel = panel.child(button(format!("Event in {}", calendar.name), false, cx, move |s, cx| {
                    s.begin_entry(Field::NewEvent(key.clone()), cx)
                }));
            }
            if self.visible(Layer::Blocks) {
                panel = panel.child(button("Block", false, cx, |s, cx| {
                    s.block(None, cx);
                }));
            }
            for (i, (path, _)) in self.notes.iter().enumerate() {
                if self.visible(Layer::Entries) {
                    panel = panel.child(button(format!("Log {path}"), false, cx, move |s, cx| {
                        s.log(i, cx);
                    }));
                }
                if self.visible(Layer::Blocks) {
                    panel = panel.child(button(format!("Block {path}"), false, cx, move |s, cx| {
                        s.block(Some(i), cx);
                    }));
                }
            }
        } else if let Some(&item) = self.selection.first() {
            let index = item.index;
            if self.options.preview {
                panel = panel.child(format!("{} · {}", self.title(item), value(item.start, item.timed)));
            }
            if self.editable(item) {
                for (label, by) in [("−1 day", -1), ("+1 day", 1)] {
                    panel = panel.child(button(label, false, cx, move |s, cx| {
                        s.change(Delta::days(by), None, None, cx);
                    }));
                }
            }
            if self.selection.len() == 1 {
                if item.kind == Kind::Feed
                    && let Some(f) = self.feeds.get(index)
                {
                    panel = panel.child(format!("{}  {}  {}", f.description, f.location, f.url));
                    if let Some(series) = self.remote_events.get(&f.uid).copied() {
                        panel = panel.children(self.entry_field(cx)).child(button(
                            "Rename event",
                            false,
                            cx,
                            move |s, cx| s.begin_entry(Field::EventTitle(index), cx),
                        ));
                        if !self.confirm {
                            panel = panel.child(button("Delete event", false, cx, |s, _| s.confirm = true));
                        } else if series {
                            panel = panel
                                .child(button("This event", false, cx, move |s, cx| s.delete_event(index, false, cx)))
                                .child(button("All events", false, cx, move |s, cx| s.delete_event(index, true, cx)));
                        } else {
                            panel = panel.child(button("Delete for good", false, cx, move |s, cx| {
                                s.delete_event(index, false, cx)
                            }));
                        }
                    }
                    panel = panel
                        .child(button("Refresh", false, cx, |_, cx| cx.emit(CalendarEvent::Refresh)))
                        .child(button("Series", self.options.series, cx, |s, _| s.options.series = !s.options.series))
                        .child(button("Meeting note", false, cx, move |s, cx| {
                            if let Some(event) = s.feeds.get(index) {
                                cx.emit(CalendarEvent::Meeting { event: event.clone(), series: s.options.series });
                            }
                        }))
                        .child(button("Meeting task", false, cx, move |s, cx| {
                            if let Some(event) = s.feeds.get(index) {
                                cx.emit(TaskEvent::CreateNote(event.task(s.zone, s.options.series)));
                            }
                        }));
                    for (i, (path, n)) in self.notes.iter().enumerate() {
                        let id = f.id(self.options.series);
                        let linked = n.extra.get("icsEventId").is_some_and(|ids| {
                            ids.as_str() == Some(&id)
                                || ids.as_array().is_some_and(|a| a.iter().any(|v| v.as_str() == Some(&id)))
                        });
                        panel = panel.child(button(
                            format!("{} {path}", if linked { "Open" } else { "Link" }),
                            linked,
                            cx,
                            move |s, cx| {
                                if let Some((path, mut note)) = s.notes.get(i).cloned()
                                    && let Some(event) = s.feeds.get(index)
                                {
                                    if linked {
                                        cx.emit(TaskEvent::Open { path, line: None, new_tab: false });
                                    } else {
                                        event.link(&mut note, s.options.series);
                                        cx.emit(TaskEvent::EditNote(path, note));
                                    }
                                }
                            },
                        ));
                    }
                } else if item.kind == Kind::Block
                    && let Some(block) = self.blocks.get(index)
                {
                    panel = panel.children(self.entry_field(cx));
                    panel = panel
                        .child(button("Rename block", false, cx, move |s, cx| s.begin_entry(Field::Title(index), cx)))
                        .child(button("Attach note", false, cx, move |s, cx| s.begin_entry(Field::Attach(index), cx)))
                        .child(button("Delete block", false, cx, move |s, cx| {
                            s.edit_block(index, None, cx);
                            s.clear();
                        }));
                    for link in block.tasks.clone() {
                        panel = panel.child(button(format!("Unlink {link}"), false, cx, move |s, cx| {
                            s.edit_block(index, Some(&|b: &mut time::TimeBlock| b.tasks.retain(|t| *t != link)), cx);
                        }));
                    }
                    for (path, _) in &self.notes {
                        let link = notes::link(path, false);
                        if block.tasks.contains(&link) {
                            continue;
                        }
                        panel = panel.child(button(format!("Link {path}"), false, cx, move |s, cx| {
                            s.edit_block(index, Some(&|b: &mut time::TimeBlock| b.tasks.push(link.clone())), cx);
                        }));
                    }
                } else if item.kind != Kind::Block {
                    panel = panel.child(button("Open", false, cx, move |s, cx| {
                        if let Some((path, _)) = s.notes.get(index) {
                            cx.emit(TaskEvent::Open { path: path.clone(), line: None, new_tab: false });
                        }
                    }));
                    if let Kind::Entry(entry) = item.kind {
                        panel = panel.child(button("Delete entry", false, cx, move |s, cx| {
                            if let Some((path, mut note)) = s.notes.get(index).cloned()
                                && entry < note.time_entries.len()
                            {
                                note.time_entries.remove(entry);
                                cx.emit(TaskEvent::EditNote(path, note));
                            }
                        }));
                    }
                }
            }
        }
        panel.child(button("Close", false, cx, |s, _| s.clear()))
    }

    fn face(&self, item: Item, cx: &Context<Self>) -> Div {
        let colors = theme(cx);
        let accent = match item.kind {
            Kind::Property(i) => self.options.properties.get(i).and_then(|p| p.accent).unwrap_or(colors.accent),
            _ => colors.accent,
        };
        let prefix = match item.kind {
            Kind::Due => "⚑ ",
            Kind::Entry(_) => "Log · ",
            Kind::Block => "Block · ",
            Kind::Feed if self.feeds.get(item.index).is_some_and(|f| f.uid.starts_with("remote:")) => "",
            Kind::Feed => "ICS · ",
            _ => "",
        };
        let priority = if item.kind == Kind::Span {
            self.notes.get(item.index).map(|(_, n)| format!("{} · ", n.priority)).unwrap_or_default()
        } else {
            String::new()
        };
        let time = if item.timed { format!("{} ", clock(item.start, self.options.twelve_hour)) } else { String::new() };
        let selected = self.selection.contains(&item);
        div()
            .relative()
            .flex_none()
            .h(px(22.))
            .px(px(4.))
            .rounded(RADIUS_S)
            .bg(accent.opacity(0.2))
            .text_color(colors.text)
            .cursor_pointer()
            .overflow_hidden()
            .debug_selector(|| format!("cal-{:?}-{}-{}", item.kind, item.index, item.start.date()))
            .when(matches!(item.kind, Kind::Pattern | Kind::Due), |d| d.border_1().border_color(accent).border_dashed())
            .when(item.kind == Kind::Pattern, |d| d.opacity(0.7))
            .when(selected, |d| d.border_2().border_color(accent))
            .when(!matches!(item.kind, Kind::Block | Kind::Feed), |d| {
                d.children(self.notes.get(item.index).and_then(|(_, n)| self.options.color_by.bar(n, colors.accent)))
            })
            .child(div().truncate().child(format!("{prefix}{time}{priority}{}", self.title(item))))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e, w, cx| {
                    s.focus.focus(w);
                    s.press(item, e, false);
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .when(
                item.timed && self.editable(item) && matches!(self.mode(), Mode::Week | Mode::Day | Mode::Custom),
                |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom_0()
                            .left_0()
                            .w_full()
                            .h(px(5.))
                            .cursor(gpui::CursorStyle::ResizeUpDown)
                            .debug_selector(|| format!("resize-{:?}-{}", item.kind, item.index))
                            .on_mouse_down(
                                MouseButton::Left,
                                cx.listener(move |s, e, w, cx| {
                                    s.focus.focus(w);
                                    s.press(item, e, true);
                                    cx.stop_propagation();
                                    cx.notify();
                                }),
                            ),
                    )
                },
            )
    }

    fn date(&self, day: Day, items: &[Item], cx: &Context<Self>) -> Div {
        let c = theme(cx);
        let mini = matches!(self.mode(), Mode::Year | Mode::Mini);
        let month = self.mode() == Mode::Month;
        let list = matches!(self.mode(), Mode::List | Mode::Agenda);
        let today = day == self.now.date();
        let mut cell = div()
            .min_w_0()
            .flex_1()
            .border_b_1()
            .border_r_1()
            .border_color(c.border)
            .px(px(2.))
            .debug_selector(|| format!("day-{day}"))
            .when(today, |d| d.border_l(px(f32::from(self.options.today_width))).border_color(c.accent))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseUpEvent, _, cx| s.drop_at(day, None, e.position, cx)),
            );
        if mini {
            return cell.child(
                div()
                    .id(gpui::SharedString::from(format!("density-{day}")))
                    .debug_selector(|| format!("density-{day}"))
                    .h(px(30.))
                    .bg(c.accent.opacity((items.len() as f32 * 0.12).min(0.8)))
                    .text_size(FONT_UI_SMALLER)
                    .text_color(if today { c.accent_text } else { c.text_muted })
                    .child(button(format!("{}", day.day()), self.day == day, cx, move |s, _| {
                        s.day = day;
                        s.mode = Mode::Day;
                    })),
            );
        }
        let label = if list {
            day.format("%a %b %-d").to_string()
        } else if month {
            day.day().to_string()
        } else {
            day.format("%a %-d").to_string()
        };
        cell = cell.child(
            div()
                .flex()
                .justify_between()
                .items_center()
                .text_color(if today { c.accent_text } else { c.text_muted })
                .text_size(FONT_UI_SMALLER)
                .child(
                    div()
                        .id(gpui::SharedString::from(format!("daily-{day}")))
                        .debug_selector(|| format!("daily-{day}"))
                        .cursor_pointer()
                        .child(label)
                        .on_click(cx.listener(move |s, _, _, cx| {
                            cx.emit(CalendarEvent::Daily { day, create: s.options.create_daily })
                        })),
                )
                .child(
                    icon_button(gpui::SharedString::from(format!("create-{day}")), IconName::Add, cx)
                        .debug_selector(|| format!("create-{day}"))
                        .on_click(cx.listener(move |_, _, _, cx| {
                            cx.emit(TaskEvent::CreateNote(TaskNote {
                                scheduled: Some(day.to_string()),
                                ..Default::default()
                            }))
                        })),
                ),
        );
        let limit = self.options.all_day_limit;
        let limit = if self.expanded.contains(&day) || list {
            usize::MAX
        } else if limit == 0 {
            if month { 3 } else { 4 }
        } else {
            limit
        };
        let mut count = 0;
        for &item in items.iter().filter(|i| month || list || !i.timed) {
            count += 1;
            if count <= limit {
                cell = cell.child(self.face(item, cx));
            }
        }
        if count > limit {
            cell = cell.child(self.more(day, count - limit, cx));
        }
        cell
    }
    fn more(&self, day: Day, count: usize, cx: &Context<Self>) -> impl IntoElement {
        div().id(gpui::SharedString::from(format!("overflow-{day}"))).debug_selector(|| format!("more-{day}")).child(
            button(format!("+{count} more"), false, cx, move |s, _| {
                s.expanded.insert(day);
            }),
        )
    }

    fn show_day(&self, day: Day) -> bool {
        self.options.weekends || self.mode() == Mode::Day || day.weekday().number_from_monday() <= 5
    }
    fn month(&self, first: Day, schedule: &Schedule, cx: &Context<Self>) -> Div {
        let c = theme(cx);
        let year = self.mode() == Mode::Year;
        let week = self.week(first);
        let mut month = div().flex().flex_col().flex_1().min_w_0();
        if year {
            month = month.child(first.format("%B").to_string());
        }
        let mut head = div().flex().h(px(30.)).items_center().bg(c.surface).text_color(c.text_muted);
        if self.options.week_numbers {
            head = head.child(div().w(px(26.)).child("W"));
        }
        for day in (0..7).map(|d| days(week, d)).filter(|d| self.show_day(*d)) {
            head = head.child(div().flex_1().child(day.format("%a").to_string()));
        }
        month = month.child(head);
        for row in 0..6 {
            let start = days(week, row * 7);
            let mut line = div().flex().flex_none().min_h(px(if self.mode() == Mode::Month { 110. } else { 30. }));
            if self.options.week_numbers {
                line = line.child(div().w(px(26.)).text_color(c.text_faint).child(start.iso_week().week().to_string()));
            }
            for day in (0..7).map(|d| days(start, d)).filter(|d| self.show_day(*d)) {
                line = if year && first.month() != day.month() {
                    line.child(div().flex_1())
                } else {
                    line.child(
                        self.date(day, schedule.get(&day).map_or(&[], Vec::as_slice), cx)
                            .when(day.month() != first.month(), |d| d.opacity(0.55)),
                    )
                };
            }
            month = month.child(line);
        }
        month
    }

    fn hours(&self, day: Day, items: &[Item], cx: &Context<Self>) -> Div {
        let c = theme(cx);
        let height = f32::from(self.options.hour_height.max(1));
        let first = i64::from(self.options.work_hours.start.min(23)) * 60;
        let last = (i64::from(self.options.work_hours.end.min(24)) * 60).max(first + 60);
        let top = move |minute: i64| px((minute - first) as f32 * height / 60.);
        let origin = Rc::new(Cell::new(px(0.)));
        let snap = self.snap().num_minutes();
        let slot = {
            let origin = origin.clone();
            move |y: Pixels| {
                let offset = (f32::from(y - origin.get()) * 60. / height / snap as f32).round() as i64 * snap;
                midnight(day).checked_add_signed(Delta::minutes((first + offset).clamp(first, last.min(1439))))
            }
        };
        let down = slot.clone();
        let menu = slot.clone();
        let mut col = div()
            .relative()
            .flex_1()
            .min_w_0()
            .h(top(last))
            .border_r_1()
            .border_color(c.border)
            .debug_selector(|| format!("hours-{day}"))
            .child(canvas(move |b, _, _| origin.set(b.origin.y), |_, _, _, _| {}).absolute().size_full())
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    s.clear();
                    s.drag = down(e.position.y).map(Drag::Range);
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |s, e: &MouseDownEvent, _, cx| {
                    if let Some(start) = menu(e.position.y)
                        && let Some(end) = start.checked_add_signed(s.snap())
                    {
                        s.clear();
                        s.range = Some((start, end));
                        cx.notify();
                    }
                }),
            )
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(move |s, e: &MouseUpEvent, _, cx| {
                    s.drop_at(day, slot(e.position.y).map(|a| a.time()), e.position, cx)
                }),
            );
        for minute in (first..last).step_by(usize::from(self.options.grid_minutes.clamp(1, 1440))) {
            let Some(at) = midnight(day).checked_add_signed(Delta::minutes(minute)) else { continue };
            col = col.child(
                div()
                    .absolute()
                    .top(top(minute))
                    .w_full()
                    .border_t_1()
                    .border_color(c.border)
                    .text_size(FONT_UI_SMALLER)
                    .text_color(c.text_faint)
                    .when(minute % 60 == 0, |d| d.child(clock(at, self.options.twelve_hour))),
            );
        }
        let mins = |at: Stamp| (at - midnight(day)).num_minutes();
        let mut lanes = Vec::<i64>::new();
        let mut placed = vec![];
        let mut hidden = 0;
        for &item in items.iter().filter(|i| i.timed && mins(i.end) > first && mins(i.start) < last) {
            let start = mins(item.start).max(first);
            let end = mins(item.end).min(last);
            let lane = lanes.iter().position(|&until| until <= start).unwrap_or(lanes.len());
            if !self.expanded.contains(&day)
                && ((self.options.timed_limit > 0 && placed.len() >= self.options.timed_limit)
                    || (self.options.simultaneous_limit > 0 && lane >= self.options.simultaneous_limit))
            {
                hidden += 1;
                continue;
            }
            if let Some(until) = lanes.get_mut(lane) {
                *until = end;
            } else {
                lanes.push(end);
            }
            placed.push((item, start, end, lane));
        }
        for (item, start, end, lane) in placed {
            let width = 1. / lanes.len() as f32;
            let left = lane as f32 * width;
            col = col.child(
                self.face(item, cx)
                    .absolute()
                    .top(top(start))
                    .h((top(end) - top(start)).max(px(f32::from(self.options.minimum_height))))
                    .left(relative(left))
                    .w(relative(if self.options.overlap { 1. - left } else { width })),
            );
        }
        if hidden > 0 {
            col = col.child(div().absolute().top_0().right_0().bg(c.surface).child(self.more(day, hidden, cx)));
        }
        if self.options.show_now && self.now.date() == day && (first..last).contains(&mins(self.now)) {
            col = col.child(div().absolute().top(top(mins(self.now))).w_full().h(px(2.)).bg(c.error));
        }
        col
    }
}

impl Render for TaskCalendar {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if std::mem::take(&mut self.focus_entry)
            && let Some((_, field)) = &self.entry
        {
            window.focus(&field.focus_handle(cx));
        }
        let c = theme(cx);
        let schedule = self.project();
        let (first, last) = self.bounds();
        let mut body = div().id("calendar-scroll").track_scroll(&self.scroll).flex_1().min_h_0().overflow_y_scroll();
        match self.mode() {
            Mode::Year => {
                for row in 0..4 {
                    let mut line = div().flex().gap(px(8.));
                    for month in 1..=3 {
                        if let Some(start) = first.with_month(row * 3 + month) {
                            line = line.child(self.month(start, &schedule, cx));
                        }
                    }
                    body = body.child(line);
                }
            }
            Mode::Month | Mode::Mini => {
                body = body.child(self.month(self.day.with_day(1).unwrap_or(self.day), &schedule, cx))
            }
            Mode::List | Mode::Agenda => {
                for (day, items) in &schedule {
                    if self.show_day(*day) {
                        body = body.child(self.date(*day, items, cx));
                    }
                }
                if schedule.is_empty() {
                    body = body.child(self.date(first, &[], cx));
                }
            }
            _ => {
                let mut all = div().flex();
                let mut hours = div().flex();
                for day in (0..=(last - first).num_days()).map(|i| days(first, i)).filter(|d| self.show_day(*d)) {
                    let items: &[Item] = schedule.get(&day).map_or(&[], Vec::as_slice);
                    all = all.child(self.date(day, items, cx));
                    hours = hours.child(self.hours(day, items, cx));
                }
                body = body.child(all).child(hours);
            }
        }
        let width = self.width.clone();
        div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .text_size(FONT_UI_SMALL)
            .text_color(c.text)
            .bg(c.background)
            .on_key_down(cx.listener(Self::key))
            .on_mouse_up(MouseButton::Left, cx.listener(|s, _, _, _| s.drag = None))
            .on_mouse_up_out(MouseButton::Left, cx.listener(|s, _, _, _| s.drag = None))
            .child(
                canvas(
                    move |b, w, _| {
                        if (width.replace(b.size.width) < px(640.)) != (b.size.width < px(640.)) {
                            w.request_animation_frame();
                        }
                    },
                    |_, _, _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .child(self.toolbar(cx))
            .child(body)
            .child(scrollbar("calendar-bar", Axis::Vertical, &self.scroll))
            .when(!self.selection.is_empty() || self.range.is_some(), |d| {
                d.child(
                    div()
                        .id("calendar-panel")
                        .max_h(px(150.))
                        .overflow_y_scroll()
                        .track_scroll(&self.panel_scroll)
                        .child(self.panel(cx)),
                )
                .child(scrollbar("panel-bar", Axis::Vertical, &self.panel_scroll))
            })
    }
}
