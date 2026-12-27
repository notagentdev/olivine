//! Board and list share the same forms, card projection and drop targets.
use crate::{KanbanEvent, KanbanView, preferences, table};
use chrono::{Datelike, Days, Local, Months, NaiveDate, NaiveTime};
use gpui::{prelude::*, *};
use olivin_editor::{Editor, EditorEvent, Mode};
use olivin_kanban::{
    Board, BoardFormat, Card, Lane,
    ops::{self, Address, Side},
    projection::{self, CardFacts},
    settings::{self, InsertionMethod, MetadataPosition, NewLineTrigger, Settings, Swimlanes, TagAction},
};
use olivin_ui::{FONT_TEXT, FONT_UI_SMALL, IconName as Icon, RADIUS_M, RADIUS_S, icon, icon_button, scrollbar, theme};
use std::{
    collections::{BTreeMap, BTreeSet},
    ops::Range,
    time::Duration,
};

#[derive(Default)]
pub struct State {
    form: Option<Form>,
    picker_bounds: std::rc::Rc<std::cell::Cell<Bounds<Pixels>>>,
    menu: Option<Menu>,
    search: Option<Entity<Editor>>,
    pub(crate) filter_tags: BTreeSet<String>,
    debounce: Option<Task<()>>,
    readers: BTreeMap<(Address, String), Entity<Editor>>,
    folded: BTreeSet<String>,
    active_row: String,
    sorts: BTreeMap<usize, (Sort, bool)>,
    scroll: ScrollHandle,
    stacks: BTreeMap<(usize, String), ScrollHandle>,
    menu_scroll: ScrollHandle,
    hovered: Option<(Address, olivin_editor::HoveredLink)>,
    new_tab: bool,
    started: bool,
    /// The text of a form whose card or list an outside change took away, shown by [`Menu::Lost`].
    lost: String,
}

#[derive(Clone, Copy, PartialEq)]
enum Target {
    NewLane(usize),
    Lane(usize),
    NewCard(Address),
    Card(Address),
}
struct Form {
    target: Target,
    editor: Entity<Editor>,
    complete: bool,
    picker: Option<Picker>,
    anchor: ScrollAnchor,
}
struct Picker {
    scroll: ScrollHandle,
    range: Range<usize>,
    day: NaiveDate,
    time: Option<String>,
    selected: usize,
}
#[derive(Clone, Copy)]
enum Menu {
    Swimlanes,
    Tags,
    Lane(usize),
    Card(Address),
    Confirm(Destructive),
    Lost,
}
#[derive(Clone, Copy)]
enum Destructive {
    Cards(usize),
    Archive(usize),
    Delete(usize),
}
#[derive(Clone, PartialEq)]
enum Sort {
    Text,
    Date,
    Tags,
    Field(String),
}

fn button(label: impl Into<SharedString>, cx: &App) -> Stateful<Div> {
    let label = label.into();
    let hover = theme(cx).control_hover;
    div()
        .id(label.clone())
        .debug_selector(|| label.to_string())
        .cursor_pointer()
        .px(px(6.))
        .py(px(4.))
        .rounded(RADIUS_S)
        .hover(move |d| d.bg(hover))
        .child(label)
}
fn column() -> Div {
    div().flex().flex_col().gap(px(8.))
}
fn row() -> Div {
    div().flex().items_center().gap(px(4.))
}
fn frame(cx: &App) -> Div {
    column()
        .flex_shrink_0()
        .p(px(8.))
        .rounded(RADIUS_S)
        .bg(theme(cx).background)
        .border_1()
        .border_color(theme(cx).border)
}
fn prepend(s: &Settings) -> bool {
    s.new_card_insertion_method != InsertionMethod::Append
}
fn card_at(view: &KanbanView, at: Address) -> Option<&Card> {
    view.board.lanes.get(at.0)?.cards.get(at.1)
}
fn project(card: &Card, s: &Settings) -> CardFacts {
    projection::facts(card, &s.date_trigger, &s.time_trigger)
}
fn lane_text(lane: &Lane) -> String {
    lane.wip_limit.map_or_else(|| lane.title.clone(), |n| format!("{} ({n})", lane.title))
}
/// The only item of `items`, or `None` when there is none or more than one.
fn only<T>(mut items: impl Iterator<Item = T>) -> Option<T> {
    let first = items.next()?;
    items.next().is_none().then_some(first)
}
/// Where the card at `at` of `old` is in `new`: the one card equal to it.
fn follow_card(old: &Board, new: &Board, at: Address) -> Option<Address> {
    let card = old.lanes.get(at.0)?.cards.get(at.1)?;
    only(
        new.lanes.iter().enumerate().flat_map(|(i, lane)| {
            lane.cards.iter().enumerate().filter(move |(_, c)| *c == card).map(move |(j, _)| (i, j))
        }),
    )
}
/// Where lane `i` of `old` is in `new`: the one lane with its title, or equal to it in all when `whole`.
fn follow_lane(old: &Board, new: &Board, i: usize, whole: bool) -> Option<usize> {
    let lane = old.lanes.get(i)?;
    only(new.lanes.iter().enumerate().filter(|(_, l)| if whole { *l == lane } else { l.title == lane.title }))
        .map(|(k, _)| k)
}

impl KanbanView {
    pub(crate) fn completion_date(&self) -> Option<NaiveDate> {
        self.settings.completed_date.then(|| Local::now().date_naive())
    }

    fn cancel(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.board_state.menu = None;
        self.board_state.form = None;
        self.board_state.search = None;
        self.board_state.debounce = None;
        self.search.clear();
        window.focus(&self.focus);
        cx.notify();
    }

    fn start(&mut self, target: Target, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(false, window, cx);
        let mut complete = false;
        let text = match target {
            Target::Lane(i) => {
                let Some(lane) = self.board.lanes.get(i) else { return };
                complete = lane.complete;
                lane_text(lane)
            }
            Target::Card(at) => card_at(self, at).map(|c| c.text.clone()).unwrap_or_default(),
            _ => String::new(),
        };
        self.cancel(window, cx);
        let editor = cx.new(|cx| {
            let mut editor = Editor::new(text, cx);
            editor.set_mode(Mode::LivePreview, cx);
            editor.set_scale(FONT_UI_SMALL / FONT_TEXT, cx);
            editor.move_to_end(cx);
            editor
        });
        window.focus(&editor.focus_handle(cx));
        cx.subscribe(&editor, |view, editor, event, cx| {
            if matches!(event, EditorEvent::Changed)
                && let Some(form) = &mut view.board_state.form
                && form.editor == editor
            {
                form.picker = typed_picker(editor.read(cx), &view.settings);
                cx.notify();
            }
        })
        .detach();
        let handle = match target {
            Target::NewCard((i, _)) | Target::Card((i, _)) if self.board.format == BoardFormat::Board => {
                self.board_state.stacks.entry((i, self.board_state.active_row.clone())).or_default().clone()
            }
            _ => self.board_state.scroll.clone(),
        };
        let anchor = ScrollAnchor::for_handle(handle);
        anchor.scroll_to(window, cx);
        self.board_state.form = Some(Form { target, editor, complete, picker: None, anchor });
        cx.notify();
    }

    fn submit(&mut self, repeat: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(form) = &self.board_state.form else { return };
        let text = form.editor.read(cx).text().trim().to_owned();
        if text.is_empty() {
            self.cancel(window, cx);
            return;
        }
        let target = form.target;
        let complete = form.complete;
        let mode = self.settings.swimlanes;
        let group = self.board_state.active_row.clone();
        let result = self.edit(cx, |b| match target {
            Target::Lane(i) | Target::NewLane(i) => {
                let (title, limit) = text
                    .strip_suffix(')')
                    .and_then(|v| v.rsplit_once('('))
                    .and_then(|(name, n)| Some((name.trim_end().to_owned(), Some(n.parse().ok()?).filter(|n| *n > 0))))
                    .unwrap_or((text, None));
                if matches!(target, Target::Lane(_)) {
                    ops::rename_lane(b, i, title)?;
                    ops::set_complete(b, i, complete)?;
                } else if i == b.lanes.len() {
                    ops::add_lane(b, title, complete);
                } else {
                    ops::insert_lane(b, i, Side::Before, title, complete)?;
                }
                ops::set_wip(b, i, limit)
            }
            Target::Card(at) => ops::edit_card(b, at, text),
            Target::NewCard((i, j)) => {
                if j == 0 || b.lanes.get(i).is_some_and(|l| j == l.cards.len()) {
                    ops::add_card(b, i, text, j == 0)?;
                } else {
                    let at = ops::insert_card(b, (i, j), Side::Before)?;
                    ops::edit_card(b, at, text)?;
                }
                ops::change_swimlane(b, (i, j), mode, "", &group)
            }
        });
        if result.is_ok() {
            self.cancel(window, cx);
            if repeat && let Target::NewLane(i) = target {
                self.start(Target::NewLane(i + 1), window, cx);
            }
        }
    }

    /// After an outside change from `old`: the form, the menu and a pending question follow their card or list
    /// when it is found again without doubt, else they close and write nothing. Typed text that is closed so is shown.
    pub(crate) fn follow(&mut self, old: &Board, cx: &mut Context<Self>) {
        let new = &self.board;
        let state = &mut self.board_state;
        state.menu = match state.menu {
            Some(Menu::Lane(i)) => follow_lane(old, new, i, false).map(Menu::Lane),
            Some(Menu::Card(at)) => follow_card(old, new, at).map(Menu::Card),
            // A question about a list holds only while the list is unchanged.
            Some(Menu::Confirm(Destructive::Cards(i))) => {
                follow_lane(old, new, i, true).map(|i| Menu::Confirm(Destructive::Cards(i)))
            }
            Some(Menu::Confirm(Destructive::Archive(i))) => {
                follow_lane(old, new, i, true).map(|i| Menu::Confirm(Destructive::Archive(i)))
            }
            Some(Menu::Confirm(Destructive::Delete(i))) => {
                follow_lane(old, new, i, true).map(|i| Menu::Confirm(Destructive::Delete(i)))
            }
            menu => menu,
        };
        let Some(form) = &mut state.form else { return };
        let (target, before) = match form.target {
            Target::Card(at) => (
                follow_card(old, new, at).map(Target::Card),
                old.lanes.get(at.0).and_then(|l| l.cards.get(at.1)).map(|c| c.text.clone()),
            ),
            Target::Lane(i) => (follow_lane(old, new, i, false).map(Target::Lane), old.lanes.get(i).map(lane_text)),
            Target::NewLane(i) => {
                let at = if i == old.lanes.len() { Some(new.lanes.len()) } else { follow_lane(old, new, i, false) };
                (at.map(Target::NewLane), None)
            }
            Target::NewCard((i, j)) => {
                let end = old.lanes.get(i).map(|l| l.cards.len());
                let at = if j == 0 || Some(j) == end {
                    follow_lane(old, new, i, false)
                        .and_then(|k| Some((k, if j == 0 { 0 } else { new.lanes.get(k)?.cards.len() })))
                } else {
                    follow_card(old, new, (i, j))
                };
                (at.map(Target::NewCard), None)
            }
        };
        if let Some(target) = target {
            form.target = target;
            return;
        }
        let text = form.editor.read(cx).text().trim().to_owned();
        state.form = None;
        if !text.is_empty() && Some(&text) != before.as_ref() {
            state.lost = text;
            state.menu = Some(Menu::Lost);
        }
    }

    fn find(&mut self, query: String, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(false, window, cx);
        self.cancel(window, cx);
        self.search.clone_from(&query);
        let field = cx.new(|cx| Editor::single_line(query, "Search board", cx));
        window.focus(&field.focus_handle(cx));
        cx.subscribe(&field, |view, field, event, cx| {
            if matches!(event, EditorEvent::Changed) {
                view.board_state.debounce = Some(cx.spawn(async move |view, cx| {
                    cx.background_executor().timer(Duration::from_millis(250)).await;
                    let _ = view.update(cx, |v, cx| {
                        v.search = field.read(cx).text().trim().into();
                        cx.notify();
                    });
                }));
            }
        })
        .detach();
        self.board_state.search = Some(field);
        cx.notify();
    }

    fn popup(&mut self, menu: Menu, window: &mut Window, cx: &mut Context<Self>) {
        self.board_state.menu_scroll.set_offset(Point::default());
        self.board_state.menu = Some(menu);
        window.focus(&self.focus);
        cx.notify();
    }

    fn archive(&mut self, card: Option<Address>, action: Option<Destructive>, cx: &mut Context<Self>) {
        let s = &self.settings;
        let append = s.append_archive_date;
        let stamp = s.archive_stamp(Local::now().naive_local()).map(|date| {
            let sep = &s.archive_date_separator;
            if append { format!("{sep} {date}") } else { format!("{date} {sep}") }.trim().to_owned()
        });
        let max = s.max_archive_size;
        let _ = self.edit(cx, |b| {
            // ops reads this flag from the board; don't persist an inherited value.
            let key = "append-archive-date";
            let old = b.settings.insert(key.into(), append.into());
            let result = match (card, action) {
                (Some(at), _) => ops::archive_card(b, at, stamp, max),
                (_, Some(Destructive::Cards(i))) => ops::archive_lane_cards(b, i, stamp, max),
                (_, Some(Destructive::Archive(i))) => ops::archive_lane(b, i, stamp, max),
                (_, Some(Destructive::Delete(i))) => ops::delete_lane(b, i).map(drop),
                _ => {
                    ops::archive_completed(b, stamp, max);
                    Ok(())
                }
            };
            if let Some(value) = old {
                b.settings.insert(key.into(), value);
            } else {
                b.settings.remove(key);
            }
            result
        });
    }

    fn sort(&mut self, i: usize, by: Sort, cx: &mut Context<Self>) {
        let reverse = self.board_state.sorts.get(&i) == Some(&(by.clone(), false));
        let s = self.settings.clone();
        let _ = self.edit(cx, |b| {
            ops::sort_lane(
                b,
                i,
                |card| {
                    let facts = project(card, &s);
                    let key = match &by {
                        Sort::Text => Vec::new(),
                        Sort::Tags => facts
                            .tags
                            .iter()
                            .map(|tag| {
                                let (rank, name) = s.tag_sort_key(tag);
                                (rank, name.to_owned())
                            })
                            .collect(),
                        Sort::Date => facts
                            .date
                            .and_then(|d| settings::parse_date(&d.text, &s.date_format))
                            .map(|d| (0, d.to_string()))
                            .into_iter()
                            .collect(),
                        Sort::Field(name) => facts
                            .inline
                            .iter()
                            .chain(&facts.tasks)
                            .filter(|f| f.key == *name)
                            .map(|f| (0, f.value.clone()))
                            .collect(),
                    };
                    (key.is_empty(), key, facts.title.to_lowercase())
                },
                reverse,
            )
        });
        self.board_state.sorts.insert(i, (by, reverse));
    }
}

fn header(view: &KanbanView, cx: &mut Context<KanbanView>) -> impl IntoElement {
    let s = &view.settings;
    let mut bar = row().h(px(36.)).px(px(8.)).flex_shrink_0();
    if s.show_add_list {
        bar = bar.child(icon_button("add-list", Icon::Add, cx).debug_selector(|| "add-list".into()).on_click(
            cx.listener(|v, _, w, cx| {
                if v.board.format == BoardFormat::Table {
                    v.layout(BoardFormat::Board, w, cx);
                }
                v.start(Target::NewLane(v.board.lanes.len()), w, cx);
            }),
        ));
    }
    if s.show_archive_all {
        bar = bar.child(
            icon_button("archive", Icon::Archive, cx)
                .debug_selector(|| "archive".into())
                .on_click(cx.listener(|v, _, _, cx| v.archive(None, None, cx))),
        );
    }
    if s.show_view_as_markdown {
        bar = bar.child(
            icon_button("markdown", Icon::File, cx)
                .debug_selector(|| "markdown".into())
                .on_click(cx.listener(|_, _, _, cx| cx.emit(KanbanEvent::ShowMarkdown))),
        );
    }
    if s.show_board_settings {
        bar = bar.child(
            icon_button("settings", Icon::Settings, cx)
                .debug_selector(|| "settings".into())
                .on_click(cx.listener(|v, _, w, cx| preferences::open(v, w, cx))),
        );
    }
    if let Some(field) = &view.board_state.search {
        bar = bar.child(div().flex_1().h(px(28.)).child(field.clone())).child(
            icon_button("cancel", Icon::Close, cx)
                .debug_selector(|| "cancel".into())
                .on_click(cx.listener(|v, _, w, cx| v.cancel(w, cx))),
        );
    } else if s.show_search {
        bar = bar.child(
            icon_button("search", Icon::Search, cx)
                .debug_selector(|| "search".into())
                .on_click(cx.listener(|v, _, w, cx| v.find(String::new(), w, cx))),
        );
    }
    if s.show_set_view {
        for (name, img, format) in [
            ("board", Icon::SplitHorizontal, BoardFormat::Board),
            ("list", Icon::ListUnordered, BoardFormat::List),
            ("table", Icon::Table, BoardFormat::Table),
        ] {
            bar = bar.child(
                icon_button(name, img, cx)
                    .debug_selector(|| name.into())
                    .when(view.board.format == format, |d| d.bg(theme(cx).selection))
                    .on_click(cx.listener(move |v, _, w, cx| v.layout(format, w, cx))),
            );
        }
    }
    let active = !view.board_state.filter_tags.is_empty();
    bar.child(
        button("Filter by tag", cx)
            .when(active, |d| d.bg(theme(cx).selection))
            .on_click(cx.listener(|v, _, w, cx| v.popup(Menu::Tags, w, cx))),
    )
    .when(view.board.format == BoardFormat::Board, |bar| {
        bar.child(
            button("Swimlanes", cx)
                .when(view.settings.swimlanes != Swimlanes::None, |d| d.bg(theme(cx).selection))
                .on_click(cx.listener(|v, _, w, cx| v.popup(Menu::Swimlanes, w, cx))),
        )
    })
    .when(active, |bar| {
        bar.child(button("Clear tags", cx).on_click(cx.listener(|v, _, _, cx| {
            v.board_state.filter_tags.clear();
            cx.notify();
        })))
    })
}

impl KanbanView {
    /// Opens the form of a new lane after the last one (the command `kanban:add-lane`).
    pub fn add_lane(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.start(Target::NewLane(self.board.lanes.len()), window, cx);
    }

    /// Archives every completed card (the command `kanban:archive-completed`).
    pub fn archive_completed(&mut self, cx: &mut Context<Self>) {
        self.archive(None, None, cx);
    }

    /// Shows the board as a board, a list or a table (the commands `kanban:view-*`).
    pub fn set_format(&mut self, format: BoardFormat, window: &mut Window, cx: &mut Context<Self>) {
        self.layout(format, window, cx);
    }

    fn layout(&mut self, format: BoardFormat, window: &mut Window, cx: &mut Context<Self>) {
        self.submit(false, window, cx);
        window.focus(&self.focus);
        if self.board.format != format {
            let _ = self.edit(cx, |b| {
                b.format = format;
                b.settings.insert(
                    "kanban-plugin".into(),
                    match format {
                        BoardFormat::Board => "board",
                        BoardFormat::List => "list",
                        BoardFormat::Table => "table",
                    }
                    .into(),
                );
                Ok(())
            });
        }
    }
}

fn option(
    label: impl Into<SharedString>,
    cx: &mut Context<KanbanView>,
    act: impl Fn(&mut KanbanView, &mut Window, &mut Context<KanbanView>) + 'static,
) -> Stateful<Div> {
    button(label, cx).flex_shrink_0().on_click(cx.listener(move |v, _, w, cx| {
        v.board_state.menu = None;
        act(v, w, cx);
        cx.notify();
    }))
}

fn menu_element(view: &KanbanView, menu: Menu, cx: &mut Context<KanbanView>) -> Div {
    let mut list = column()
        .id("actions")
        .gap_0()
        .w(px(260.))
        .max_h(relative(0.9))
        .track_scroll(&view.board_state.menu_scroll)
        .overflow_y_scroll()
        .bg(theme(cx).surface)
        .p(px(8.))
        .rounded(RADIUS_M)
        .shadow_lg()
        .occlude();
    match menu {
        Menu::Swimlanes => {
            for (name, mode) in [("None", Swimlanes::None), ("Tag", Swimlanes::Tag), ("Priority", Swimlanes::Priority)]
            {
                list = list.child(
                    option(name, cx, move |v, _, cx| {
                        v.settings.swimlanes = mode;
                        let key = "olivin-swimlanes";
                        v.board.settings.remove(key);
                        if let Some(value) = settings::overrides(&v.settings, &v.global).remove(key) {
                            v.board.settings.insert(key.into(), value);
                        }
                        v.board_state.folded.clear();
                        cx.emit(KanbanEvent::SettingsChanged(v.board.settings.clone()));
                    })
                    .when(view.settings.swimlanes == mode, |d| d.bg(theme(cx).selection)),
                );
            }
        }
        Menu::Tags => {
            let mut counts = BTreeMap::new();
            for card in view.board.lanes.iter().flat_map(|lane| &lane.cards) {
                for tag in project(card, &view.settings).tags.into_iter().collect::<BTreeSet<_>>() {
                    *counts.entry(tag).or_insert(0) += 1;
                }
            }
            for (tag, count) in counts {
                list = list.child(
                    button(format!("#{tag} ({count})"), cx)
                        .flex_shrink_0()
                        .when(view.board_state.filter_tags.contains(&tag), |d| d.bg(theme(cx).selection))
                        .on_click(cx.listener(move |v, _, _, cx| {
                            if !v.board_state.filter_tags.remove(&tag) {
                                v.board_state.filter_tags.insert(tag.clone());
                            }
                            cx.notify();
                        })),
                );
            }
        }
        Menu::Lost => {
            let text = view.board_state.lost.clone();
            list = list
                .child("The card or list changed outside this view. Your text was not saved:")
                .child(div().p(px(6.)).text_color(theme(cx).text_muted).child(text.clone()))
                .child(option("Copy text", cx, move |_, _, cx| {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                }));
        }
        Menu::Confirm(action) => {
            list = list
                .child("Are you sure?")
                .child(option("Confirm", cx, move |v, _, cx| v.archive(None, Some(action), cx)));
        }
        Menu::Lane(i) => {
            if let Some(lane) = view.board.lanes.get(i) {
                for (name, target) in [
                    ("Edit list", Target::Lane(i)),
                    ("Insert list before", Target::NewLane(i)),
                    ("Insert list after", Target::NewLane(i + 1)),
                ] {
                    list = list.child(option(name, cx, move |v, w, cx| v.start(target, w, cx)));
                }
                let mut sorts = vec![("Text".to_owned(), Sort::Text), ("Tags".into(), Sort::Tags)];
                let mut fields = BTreeSet::new();
                let mut dated = false;
                for card in &lane.cards {
                    let f = project(card, &view.settings);
                    dated |= f.date.is_some();
                    fields.extend(
                        f.inline
                            .into_iter()
                            .chain(f.tasks)
                            .map(|f| f.key)
                            .filter(|k| !k.eq_ignore_ascii_case("repeat")),
                    );
                }
                if dated {
                    sorts.push(("Date".into(), Sort::Date));
                }
                sorts.extend(fields.into_iter().map(|name| (format!("Field: {name}"), Sort::Field(name))));
                for (name, by) in sorts {
                    list = list.child(option(format!("Sort by {name}"), cx, move |v, _, cx| v.sort(i, by.clone(), cx)));
                }
                for (name, action) in [
                    ("Archive cards", Destructive::Cards(i)),
                    ("Archive list", Destructive::Archive(i)),
                    ("Delete list", Destructive::Delete(i)),
                ] {
                    list = list.child(option(name, cx, move |v, w, cx| v.popup(Menu::Confirm(action), w, cx)));
                }
            }
        }
        Menu::Card(at) => {
            if let Some(card) = card_at(view, at) {
                let (i, j) = at;
                for (name, target) in [
                    ("Edit card", Target::Card(at)),
                    ("Insert card before", Target::NewCard(at)),
                    ("Insert card after", Target::NewCard((i, j + 1))),
                ] {
                    list = list.child(option(name, cx, move |v, w, cx| v.start(target, w, cx)));
                }
                list = list.child(option("Duplicate card", cx, move |v, _, cx| {
                    let _ = v.edit(cx, |b| ops::duplicate_card(b, at).map(drop));
                }));
                if card.text.contains('\n') {
                    list = list.child(option("Split card", cx, move |v, _, cx| {
                        let _ = v.edit(cx, |b| ops::split_card(b, at));
                    }));
                }
                for (k, lane) in view.board.lanes.iter().enumerate() {
                    let targets = if k == i {
                        vec![("Move to top".to_string(), 0), ("Move to bottom".into(), lane.cards.len())]
                    } else {
                        vec![(format!("Move to {} · {}", k + 1, lane.title), 0)]
                    };
                    for (name, pos) in targets {
                        list = list.child(option(name, cx, move |v, _, cx| {
                            let today = v.completion_date();
                            let _ = v.edit(cx, |b| ops::move_card_dated(b, at, (k, pos), today));
                        }));
                    }
                }
                let facts = project(card, &view.settings);
                for (time, name, token) in [(false, "date", &facts.date), (true, "time", &facts.time)] {
                    if time && facts.date.is_none() {
                        continue;
                    }
                    let action = if token.is_some() { "Edit" } else { "Add" };
                    list = list.child(option(format!("{action} {name}"), cx, move |v, w, cx| v.pick(at, time, w, cx)));
                    if let Some(token) = token {
                        let range = token.range.clone();
                        list = list.child(option(format!("Remove {name}"), cx, move |v, _, cx| {
                            if let Some(c) = card_at(v, at)
                                && c.text.get(range.clone()).is_some()
                            {
                                let mut text = c.text.clone();
                                text.replace_range(range.clone(), "");
                                let _ = v.edit(cx, |b| ops::edit_card(b, at, text.trim().to_owned()));
                            }
                        }));
                    }
                }
                for (name, event) in [
                    ("Move to board", KanbanEvent::MoveToBoard(at)),
                    ("Copy link to card", KanbanEvent::CopyCardLink(at)),
                    ("New note from card", KanbanEvent::NewNoteFromCard(at)),
                ] {
                    list = list.child(option(name, cx, move |_, _, cx| cx.emit(event.clone())));
                }
                list = list.child(option("Archive card", cx, move |v, _, cx| v.archive(Some(at), None, cx))).child(
                    option("Delete card", cx, move |v, _, cx| {
                        let _ = v.edit(cx, |b| ops::delete_card(b, at).map(drop));
                    }),
                );
            }
        }
    }
    div()
        .absolute()
        .inset_0()
        .flex()
        .justify_center()
        .items_center()
        .occlude()
        .bg(theme(cx).scrim)
        .child(list.child(option(if matches!(menu, Menu::Tags) { "Done" } else { "Cancel" }, cx, |_, _, _| {})))
        .child(scrollbar("actions-bar", Axis::Vertical, &view.board_state.menu_scroll))
}

fn typed_picker(editor: &Editor, s: &Settings) -> Option<Picker> {
    let end = editor.cursor();
    let word = editor.text().get(..end)?.rsplit(char::is_whitespace).next()?;
    let time = if !s.time_trigger.is_empty()
        && let Some(prefix) = word.strip_prefix(&s.time_trigger)
        && !prefix.contains(['{', '['])
    {
        Some(prefix.into())
    } else if !s.date_trigger.is_empty() && word == s.date_trigger {
        None
    } else {
        return None;
    };
    Some(Picker {
        scroll: ScrollHandle::new(),
        range: end - word.len()..end,
        day: Local::now().date_naive(),
        time,
        selected: 0,
    })
}
fn times(prefix: &str, s: &Settings) -> Vec<String> {
    (0..96)
        .filter_map(|i| NaiveTime::from_hms_opt(i / 4, i % 4 * 15, 0))
        .map(|t| settings::format(Local::now().date_naive().and_time(t), &s.time_format))
        .filter(|t| t.starts_with(prefix) || t.trim_start_matches('0').starts_with(prefix))
        .collect()
}
impl KanbanView {
    fn pick(&mut self, at: Address, time: bool, w: &mut Window, cx: &mut Context<Self>) {
        let Some(card) = card_at(self, at) else { return };
        let facts = project(card, &self.settings);
        let day = facts
            .date
            .as_ref()
            .and_then(|d| settings::parse_date(&d.text, &self.settings.date_format))
            .unwrap_or_else(|| Local::now().date_naive());
        let end = card.text.len();
        let range = if time { facts.time } else { facts.date }.map_or(end..end, |t| t.range);
        self.start(Target::Card(at), w, cx);
        if let Some(form) = &mut self.board_state.form {
            form.picker =
                Some(Picker { scroll: ScrollHandle::new(), range, day, time: time.then(String::new), selected: 0 });
        }
    }
    fn choose(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &mut self.board_state.form else { return };
        let Some(p) = form.picker.take() else { return };
        let s = &self.settings;
        let mut text = if let Some(prefix) = &p.time {
            let Some(t) = times(prefix, s).get(p.selected).cloned() else { return };
            format!("{}{{{t}}}", s.time_trigger)
        } else {
            let date = settings::format(p.day.and_time(NaiveTime::MIN), &s.date_format);
            if s.link_date_to_daily_note {
                format!("{}[[{date}]]", s.date_trigger)
            } else {
                format!("{}{{{date}}}", s.date_trigger)
            }
        };
        if p.range.is_empty() && p.range.start > 0 {
            text.insert(0, ' ');
        }
        form.editor.update(cx, |e, cx| e.edit(&olivin_core::Edit { range: p.range, text }, cx));
        cx.notify();
    }
    fn step(&mut self, delta: i32, cx: &mut Context<Self>) {
        if let Some(p) = self.board_state.form.as_mut().and_then(|f| f.picker.as_mut()) {
            if let Some(prefix) = &p.time {
                p.selected = p
                    .selected
                    .saturating_add_signed(delta.signum() as isize)
                    .min(times(prefix, &self.settings).len().saturating_sub(1));
                p.scroll.scroll_to_item(p.selected);
            } else {
                p.day = if delta == 30 {
                    p.day.checked_add_months(Months::new(1))
                } else if delta == -30 {
                    p.day.checked_sub_months(Months::new(1))
                } else {
                    p.day.checked_add_signed(chrono::Duration::days(delta.into()))
                }
                .unwrap_or(p.day);
            }
            cx.stop_propagation();
            cx.notify();
        }
    }
    fn enter_form(&mut self, modified: bool, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(f) = &self.board_state.form {
            cx.stop_propagation();
            if f.picker.is_some() {
                self.choose(cx);
            } else if modified == (self.settings.new_line_trigger == NewLineTrigger::Enter) {
                self.submit(true, w, cx);
            } else {
                f.editor.update(cx, |e, cx| e.insert("\n", cx));
            }
        }
    }
}
fn picker_element(p: &Picker, s: &Settings, cx: &mut Context<KanbanView>) -> Div {
    let mut panel = frame(cx).absolute().top(px(42.)).right(px(12.)).w(px(256.)).occlude().shadow_lg();
    if let Some(prefix) = &p.time {
        let mut items = column().gap_0().id("times").max_h(px(280.)).overflow_y_scroll().track_scroll(&p.scroll);
        for (i, t) in times(prefix, s).into_iter().enumerate() {
            items = items.child(
                button(t, cx).flex_shrink_0().when(i == p.selected, |d| d.bg(theme(cx).selection)).on_click(
                    cx.listener(move |v, _, _, cx| {
                        if let Some(p) = v.board_state.form.as_mut().and_then(|f| f.picker.as_mut()) {
                            p.selected = i;
                            v.choose(cx);
                        }
                    }),
                ),
            );
        }
        return panel.child(items).child(scrollbar("times-bar", Axis::Vertical, &p.scroll));
    }
    panel = panel.child(
        row()
            .justify_between()
            .child(
                icon_button("prev", Icon::ChevronLeft, cx)
                    .debug_selector(|| "prev".into())
                    .on_click(cx.listener(|v, _, _, cx| v.step(-30, cx))),
            )
            .child(p.day.format("%B %Y").to_string())
            .child(
                icon_button("next", Icon::ChevronRight, cx)
                    .debug_selector(|| "next".into())
                    .on_click(cx.listener(|v, _, _, cx| v.step(30, cx))),
            ),
    );
    let first = p.day.with_day(1).unwrap_or(p.day);
    let offset =
        (first.weekday().num_days_from_sunday() + 7 - u32::from(s.date_picker_week_start.unwrap_or(0) % 7)) % 7;
    let mut grid = div().flex().flex_wrap();
    for _ in 0..offset {
        grid = grid.child(div().w(px(34.)));
    }
    for day in (0..31).filter_map(|n| first.checked_add_days(Days::new(n))).take_while(|d| d.month() == first.month()) {
        grid = grid.child(
            button(day.day().to_string(), cx).w(px(34.)).when(day == p.day, |d| d.bg(theme(cx).selection)).on_click(
                cx.listener(move |v, _, _, cx| {
                    if let Some(p) = v.board_state.form.as_mut().and_then(|f| f.picker.as_mut()) {
                        p.day = day;
                        v.choose(cx);
                    }
                }),
            ),
        );
    }
    panel.child(grid)
}

struct Ghost(String);
impl Render for Ghost {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        frame(cx).w(px(224.)).opacity(0.8).text_color(theme(cx).text).child(self.0.clone())
    }
}
#[derive(Clone)]
struct Drag<T> {
    source: WeakEntity<KanbanView>,
    from: T,
    label: String,
}
type CardDrag = Drag<(Address, String)>;
fn draggable<T: Clone + 'static>(el: Stateful<Div>, from: T, label: &str, cx: &Context<KanbanView>) -> Stateful<Div> {
    el.on_drag(Drag { source: cx.weak_entity(), from, label: label.into() }, |drag, _, window, cx| {
        if let Some(view) = drag.source.upgrade() {
            window.focus(&view.focus_handle(cx));
        }
        cx.new(|_| Ghost(drag.label.clone()))
    })
}
// Scroll the board or a single stack when the pointer reaches an edge during a drag.
fn scroll_edge<T: 'static>(handle: &ScrollHandle, event: &DragMoveEvent<T>, window: &mut Window) {
    let p = event.event.position;
    let bounds = handle.bounds();
    if !bounds.contains(&p) {
        return;
    }
    let delta = |x: Pixels, start: Pixels, end: Pixels| {
        if x - start < px(18.) {
            px(14.)
        } else if end - x < px(18.) {
            px(-14.)
        } else {
            px(0.)
        }
    };
    let shift = point(delta(p.x, bounds.left(), bounds.right()), delta(p.y, bounds.top(), bounds.bottom()));
    if shift != Point::default() {
        handle.set_offset(handle.offset() + shift);
        window.refresh();
    }
}
fn lane_drop(el: Stateful<Div>, i: usize, vertical: bool, cx: &mut Context<KanbanView>) -> Stateful<Div> {
    el.drag_over::<Drag<usize>>(move |d, _, _, cx| {
        if vertical { d.border_t_2() } else { d.border_l_2() }.border_color(theme(cx).accent)
    })
    .on_drop(cx.listener(move |v, drag: &Drag<usize>, _, cx| {
        let from = drag.from;
        if drag.source == cx.weak_entity() {
            let to = i - usize::from(from < i);
            if from != to {
                let _ = v.edit(cx, |b| ops::move_lane(b, from, to));
            }
        } else if let Ok(Ok(())) =
            drag.source.update(cx, |source, cx| source.edit(cx, |b| ops::transfer_lane(b, from, &mut v.board, i)))
        {
            cx.emit(KanbanEvent::Changed(v.board.clone()));
            cx.notify();
        }
        v.board_state.sorts.clear();
        cx.stop_propagation();
    }))
}
fn card_drop(el: Stateful<Div>, to: Address, group: &str, cx: &mut Context<KanbanView>) -> Stateful<Div> {
    let group = group.to_owned();
    el.drag_over::<CardDrag>(|d, _, _, cx| d.border_t_2().border_color(theme(cx).accent)).on_drop(cx.listener(
        move |v, drag: &CardDrag, _, cx| {
            let (from, ref old) = drag.from;
            let mode = if v.board.format == BoardFormat::Board { v.settings.swimlanes } else { Swimlanes::None };
            let today = v.completion_date();
            if drag.source == cx.weak_entity() {
                let to = (to.0, to.1 - usize::from(from.0 == to.0 && from.1 < to.1));
                if from != to || old != &group {
                    let _ = v.edit(cx, |b| {
                        ops::move_card_dated(b, from, to, today)?;
                        ops::change_swimlane(b, to, mode, old, &group)
                    });
                }
            } else if let Ok(Ok(())) = drag.source.update(cx, |source, cx| {
                source.edit(cx, |b| {
                    ops::transfer_card_dated(b, from, &mut v.board, to, today)?;
                    ops::change_swimlane(&mut v.board, to, mode, old, &group)
                })
            }) {
                cx.emit(KanbanEvent::Changed(v.board.clone()));
                cx.notify();
            }
            v.board_state.sorts.remove(&to.0);
            cx.stop_propagation();
        },
    ))
}

fn display(f: &mut CardFacts, s: &Settings) -> Option<chrono::NaiveDateTime> {
    let now = Local::now().naive_local();
    let date = f.date.as_ref().and_then(|d| settings::parse_date(&d.text, &s.date_format));
    let time = f.time.as_ref().and_then(|t| settings::parse_time(&t.text, &s.time_format));
    let moment = date.unwrap_or(now.date()).and_time(time.unwrap_or_default());
    let pattern = match (date, time) {
        (Some(_), Some(_)) => &s.date_time_display_format,
        (Some(_), None) => &s.date_display_format,
        (None, Some(_)) => &s.time_format,
        _ => return None,
    };
    let mut label = settings::format(moment, pattern);
    if s.show_relative_date
        && let Some(day) = date
    {
        label.push_str(&format!(" · {}", settings::relative_date(day, now.date())));
    }
    f.display_date_time = Some(label);
    Some(moment)
}

fn markdown(card: &Card, f: &CardFacts, s: &Settings) -> String {
    let mut text = card.text.clone();
    let mut remove = Vec::new();
    if s.move_dates {
        remove.extend(f.date.iter().chain(&f.time).map(|t| t.range.clone()));
    }
    if s.inline_metadata_position != MetadataPosition::Body {
        remove.extend(f.inline.iter().map(|t| t.range.clone()));
    }
    remove.extend(
        f.tasks
            .iter()
            .filter(|t| s.move_task_metadata || (s.completed_date && t.key == "done"))
            .map(|t| t.range.clone()),
    );
    remove.sort_by_key(|r| r.start);
    let mut end = text.len();
    for r in remove.into_iter().rev() {
        if r.end <= end && text.get(r.clone()).is_some() {
            end = r.start;
            text.replace_range(r, "");
        }
    }
    if s.move_tags {
        let mut tags = f.tags.iter().collect::<Vec<_>>();
        tags.sort_by_key(|tag| std::cmp::Reverse(tag.len()));
        for tag in tags {
            text = text.replace(&format!("#{tag}"), "");
        }
    }
    for field in &f.linked {
        if field.markdown {
            text.push_str("\n\n");
            if !field.hide_label {
                text.push_str(&format!("**{}:** ", field.label));
            }
            text.push_str(&field.value);
        }
    }
    text
}
fn open_link(link: &olivin_core::Link, new_tab: bool, cx: &mut Context<KanbanView>) {
    let mut target = link.target.clone();
    if let Some(heading) = &link.heading {
        target.push('#');
        target.push_str(heading);
    }
    cx.emit(KanbanEvent::OpenLink { target, new_tab });
}
fn reader(
    view: &mut KanbanView,
    at: Address,
    group: &str,
    text: String,
    cx: &mut Context<KanbanView>,
) -> Entity<Editor> {
    let key = (at, group.to_owned());
    if let Some(editor) = view.board_state.readers.get(&key)
        && editor.read(cx).text() == text
    {
        return editor.clone();
    }
    let editor = cx.new(|cx| {
        let mut editor = Editor::new(text, cx);
        editor.set_scale(FONT_UI_SMALL / FONT_TEXT, cx);
        editor.set_mode(Mode::Reading, cx);
        editor
    });
    cx.subscribe(&editor, move |v, e, event, cx| match event {
        EditorEvent::LinkHovered(hover) => {
            v.board_state.hovered = hover.clone().map(|h| (at, h));
            cx.notify();
        }
        EditorEvent::OpenLink(link) => {
            open_link(link, v.board_state.new_tab, cx);
        }
        EditorEvent::OpenUrl(url) => cx.open_url(url),
        EditorEvent::Changed => {
            if let Some(c) = card_at(v, at) {
                let before = markdown(c, &project(c, &v.settings), &v.settings);
                if let Some(line) = before.lines().zip(e.read(cx).text().lines()).position(|(a, b)| a != b) {
                    let _ = v.edit(cx, |b| ops::toggle_nested(b, at, line));
                }
            }
        }
        _ => {}
    })
    .detach();
    view.board_state.readers.insert(key, editor.clone());
    editor
}
fn color(d: Stateful<Div>, fg: Option<&str>, bg: Option<&str>) -> Stateful<Div> {
    d.when_some(fg.and_then(|c| Rgba::try_from(c).ok()), |d, c| d.text_color(c))
        .when_some(bg.and_then(|c| Rgba::try_from(c).ok()), |d, c| d.bg(c))
}
fn card_color(f: &CardFacts, s: &Settings, cx: &App) -> Option<Hsla> {
    if !s.card_colors {
        return None;
    }
    if let Some(rule) =
        s.tag_colors.iter().find(|rule| f.tags.iter().any(|tag| tag == rule.tag_key.trim_start_matches('#')))
    {
        return Rgba::try_from(rule.color.as_str())
            .or_else(|_| Rgba::try_from(rule.background_color.as_str()))
            .ok()
            .map(Into::into);
    }
    let t = theme(cx);
    match f.priority()? {
        "🔺" | "⏫" => Some(t.error),
        "🔼" => Some(t.warning),
        "🔽" | "⏬" => Some(t.success),
        _ => None,
    }
}

fn card_element(
    view: &mut KanbanView,
    at: Address,
    card: &Card,
    group: &str,
    complete: bool,
    cx: &mut Context<KanbanView>,
) -> Option<Stateful<Div>> {
    let mut f = project(card, &view.settings);
    if let Some(page) = f.links.last().and_then(|l| view.linked.get(&l.target)) {
        f.linked = view
            .settings
            .metadata_keys
            .iter()
            .filter_map(|k| page.field(&k.metadata_key, &k.label, k.should_hide_label, k.contains_markdown))
            .collect();
    }
    let moment = display(&mut f, &view.settings);
    let tags = &view.board_state.filter_tags;
    if !(tags.is_empty() || f.tags.iter().any(|tag| tags.contains(tag))) || !projection::matches(card, &f, &view.search)
    {
        return None;
    }
    let t = theme(cx).clone();
    let (i, j) = at;
    let text = markdown(card, &f, &view.settings);
    let chars = ((view.settings.lane_width - 48.) / 7.).max(8.) as usize;
    let lines: usize = text.lines().map(|l| l.chars().count().div_ceil(chars).max(1)).sum();
    let editor = reader(view, at, group, text, cx);
    let s = &view.settings;
    let mut controls = row().justify_end();
    if s.show_checkboxes || complete {
        let archive = !s.show_checkboxes;
        let img = if archive {
            Icon::Archive
        } else if card.status == ' ' {
            Icon::CircleLarge
        } else {
            Icon::Check
        };
        controls =
            controls.child(icon_button("toggle", img, cx).debug_selector(|| format!("toggle-{i}-{j}")).on_click(
                cx.listener(move |v, e: &ClickEvent, _, cx| {
                    if archive || e.modifiers().secondary() {
                        v.archive(Some(at), None, cx);
                    } else {
                        let today = v.completion_date();
                        let _ = v.edit(cx, |b| ops::toggle_card_dated(b, at, today));
                    }
                    cx.stop_propagation();
                }),
            ));
    }
    controls = controls.child(div().flex_1()).child(
        icon_button("actions", Icon::Ellipsis, cx)
            .debug_selector(|| format!("actions-{i}-{j}"))
            .invisible()
            .group_hover("card", |d| d.visible())
            .on_click(cx.listener(move |v, _, w, cx| {
                v.popup(Menu::Card(at), w, cx);
                cx.stop_propagation();
            })),
    );
    let mut el = frame(cx)
        .id(("card", j))
        .debug_selector(|| format!("card-{i}-{j}"))
        .group("card")
        .when_some(card_color(&f, s, cx), |d, color| {
            d.relative().child(div().absolute().left_0().top_0().bottom_0().w(px(3.)).bg(color))
        })
        .hover(move |d| d.border_color(t.accent))
        .on_mouse_down(MouseButton::Right, cx.listener(move |v, _, w, cx| v.popup(Menu::Card(at), w, cx)))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |v, e: &MouseDownEvent, window, cx| {
                v.board_state.new_tab = e.modifiers.secondary();
                if e.click_count == 2 {
                    window.prevent_default();
                    v.start(Target::Card(at), window, cx);
                }
            }),
        )
        .on_mouse_down(
            MouseButton::Middle,
            cx.listener(move |v, _, _, cx| {
                if let Some((address, h)) = &v.board_state.hovered
                    && *address == at
                {
                    open_link(&h.link, true, cx);
                }
            }),
        )
        .child(controls)
        // Cancel the note editor's page margins inside the card, without clipping its content.
        .child(
            div()
                .debug_selector(|| format!("reader-{i}-{j}"))
                .overflow_hidden()
                .h(px(lines.max(1) as f32 * 24.))
                .child(div().m(px(-32.)).h(px(64. + lines.max(1) as f32 * 24.)).child(editor)),
        );
    let mut chips = row().flex_wrap();
    for (n, tag) in f.tags.iter().enumerate() {
        let query = format!("#{tag}");
        let mut chip = div()
            .id(("tag", n))
            .cursor_pointer()
            .rounded(RADIUS_S)
            .px(px(4.))
            .child(query.clone())
            .debug_selector(|| format!("tag-{i}-{j}-{n}"))
            .text_color(t.accent_text)
            .on_click(cx.listener(move |v, _, w, cx| {
                if v.settings.tag_action == TagAction::Kanban {
                    v.find(query.clone(), w, cx);
                } else {
                    cx.emit(KanbanEvent::SearchTag(query.clone()));
                }
            }));
        if let Some(c) = s.tag_color(tag) {
            chip = color(chip, Some(&c.color), Some(&c.background_color));
        }
        chips = chips.child(chip);
    }
    if !f.tags.is_empty() {
        el = el.child(chips);
    }
    if let Some(label) = f.display_date_time {
        let time = f.date.is_none();
        let mut date = row()
            .id("date")
            .debug_selector(|| format!("date-{i}-{j}"))
            .cursor_pointer()
            .text_color(t.text_muted)
            .child(icon(Icon::Calendar))
            .child(label)
            .on_click(cx.listener(move |v, _, w, cx| v.pick(at, time, w, cx)));
        if let Some(rule) = moment.and_then(|d| s.date_color(d, Local::now().naive_local())) {
            date = color(date, rule.color.as_deref(), rule.background_color.as_deref());
        }
        el = el.child(date);
        if f.time.is_some() && !time {
            el = el.child(button("Edit time", cx).on_click(cx.listener(move |v, _, w, cx| v.pick(at, true, w, cx))));
        }
    }
    for field in f.tasks.iter().filter(|t| s.completed_date && t.key == "done") {
        el = el.child(row().text_color(t.text_muted).child("✅").child(field.value.clone()));
    }
    for field in f
        .inline
        .iter()
        .filter(|_| s.inline_metadata_position != MetadataPosition::Body)
        .chain(f.tasks.iter().filter(|t| s.move_task_metadata && !(s.completed_date && t.key == "done")))
    {
        el = el.child(row().text_color(t.text_muted).child(field.key.clone()).child(field.value.clone()));
    }
    for field in f.linked.into_iter().filter(|f| !f.markdown) {
        el = el
            .child(row().text_color(t.text_muted).when(!field.hide_label, |d| d.child(field.label)).child(field.value));
    }
    Some(card_drop(draggable(el, (at, group.to_owned()), &card.text, cx), at, group, cx))
}

fn lane_element(
    view: &mut KanbanView,
    i: usize,
    lane: &Lane,
    group: &str,
    members: Option<&BTreeSet<Address>>,
    cx: &mut Context<KanbanView>,
) -> Stateful<Div> {
    let t = theme(cx).clone();
    let list = view.board.format == BoardFormat::List;
    let compact = view.settings.new_card_insertion_method == InsertionMethod::PrependCompact;
    let count = lane.cards.len();
    let collapsed = ops::collapsed(&view.board, i).unwrap_or_default();
    let new = (i, if prepend(&view.settings) { 0 } else { count });
    let mut lane_box = column()
        .id(("lane", i))
        .debug_selector(|| format!("lane-{i}"))
        .flex_shrink_0()
        .bg(t.surface)
        .p(px(8.))
        .rounded(RADIUS_M)
        .w(px(view.settings.lane_width as f32))
        .when(list && view.settings.full_list_lane_width, |d| d.w_full())
        .relative()
        .when(!list && members.is_none(), |d| d.max_h_full())
        .when(members.is_some(), |d| d.max_h(px(600.)))
        .drag_over::<CardDrag>(move |d, _, _, _| d.bg(t.surface_hover));
    let chevron = icon_button("collapse", if collapsed { Icon::ChevronRight } else { Icon::ChevronDown }, cx)
        .debug_selector(|| format!("collapse-{i}"))
        .on_click(cx.listener(move |v, _, _, cx| {
            let _ = v.edit(cx, |b| ops::set_collapsed(b, i, !collapsed));
            cx.stop_propagation();
        }));
    if collapsed {
        lane_box = lane_box.w(px(40.)).child(chevron).child(
            div()
                .text_color(t.text_muted)
                .child(lane.title.chars().map(|c| c.to_string()).collect::<Vec<_>>().join("\n")),
        );
        return lane_drop(card_drop(draggable(lane_box, i, &lane.title, cx), new, group, cx), i, list, cx);
    }
    let mut head = row()
        .id("head")
        .debug_selector(|| format!("head-{i}"))
        .flex_shrink_0()
        .h(px(32.))
        .child(chevron)
        .when(lane.complete, |d| d.child(icon(Icon::Check).text_color(t.text_faint)))
        .child(div().flex_1().truncate().font_weight(FontWeight::BOLD).child(lane.title.clone()))
        .on_mouse_down(
            MouseButton::Left,
            cx.listener(move |v, e: &MouseDownEvent, w, cx| {
                if e.click_count == 2 {
                    w.prevent_default();
                    v.start(Target::Lane(i), w, cx)
                }
            }),
        );
    if !view.settings.hide_card_count {
        let label = lane.wip_limit.map_or_else(|| count.to_string(), |n| format!("{count}/{n}"));
        head = head.child(
            div()
                .text_color(if lane.wip_limit.is_some_and(|n| count > n as usize) { t.error } else { t.text_faint })
                .child(label),
        );
    }
    let adding = view.board_state.search.is_none();
    if adding {
        head = head.child(
            icon_button("add-card", Icon::Add, cx)
                .debug_selector(|| format!("add-{i}"))
                .on_click(cx.listener(move |v, _, w, cx| v.start(Target::NewCard(new), w, cx))),
        );
    }
    head = head.child(
        icon_button("lane-menu", Icon::Ellipsis, cx)
            .debug_selector(|| format!("menu-{i}"))
            .on_click(cx.listener(move |v, _, w, cx| v.popup(Menu::Lane(i), w, cx))),
    );
    let form = view.board_state.form.as_ref().filter(|_| group == view.board_state.active_row);
    let target = form.map(|f| f.target);
    if let Some(f) = form
        && f.target == Target::Lane(i)
    {
        lane_box = lane_box.child(form_element(f, cx));
    } else {
        lane_box = lane_box.child(draggable(head, i, &lane.title, cx));
    }
    let handle = view.board_state.stacks.entry((i, group.to_owned())).or_default().clone();
    let mut stack = column().id("stack").min_h(px(18.)).when(!list, |d| {
        let drag = handle.clone();
        d.overflow_y_scroll().track_scroll(&handle).on_drag_move::<CardDrag>(move |e, w, _| scroll_edge(&drag, e, w))
    });
    for j in 0..=count {
        let at = (i, j);
        if (target == Some(Target::NewCard(at)) || target == Some(Target::Card(at)))
            && let Some(f) = &view.board_state.form
        {
            stack = stack.child(form_element(f, cx));
        }
        if target != Some(Target::Card(at))
            && let Some(card) = lane.cards.get(j)
            && members.is_none_or(|m| m.contains(&at))
            && let Some(el) = card_element(view, at, card, group, lane.complete, cx)
        {
            stack = stack.child(el);
        }
    }
    let mut foot = row()
        .id("foot")
        .debug_selector(|| if members.is_some() { format!("foot-{i}-{group}") } else { format!("foot-{i}") })
        .min_h(px(16.))
        .flex_shrink_0()
        .text_color(t.text_muted);
    if adding && !compact {
        foot = foot
            .cursor_pointer()
            .child(icon(Icon::Add))
            .child("New")
            .on_click(cx.listener(move |v, _, w, cx| v.start(Target::NewCard(new), w, cx)));
    }
    lane_box = lane_box
        .child(stack)
        .when(!list, |d| d.child(scrollbar("stack-bar", Axis::Vertical, &handle)))
        .child(card_drop(foot, (i, count), group, cx));
    lane_drop(lane_box, i, list, cx)
}

fn swimlanes(view: &mut KanbanView, mut body: Stateful<Div>, cx: &mut Context<KanbanView>) -> Stateful<Div> {
    let tags = view.settings.swimlanes == Swimlanes::Tag;
    let lanes = view.board.lanes.clone();
    let mut groups = BTreeMap::<String, BTreeSet<Address>>::new();
    for (i, lane) in lanes.iter().enumerate() {
        for (j, card) in lane.cards.iter().enumerate() {
            let facts = project(card, &view.settings);
            if tags && !facts.tags.is_empty() {
                for tag in facts.tags {
                    groups.entry(tag).or_default().insert((i, j));
                }
            } else {
                let value = if tags { "" } else { facts.priority().unwrap_or_default() };
                groups.entry(value.into()).or_default().insert((i, j));
            }
        }
    }
    view.board_state.readers.retain(|(at, key), _| groups.get(key).is_some_and(|members| members.contains(at)));
    view.board_state.stacks.retain(|(i, key), _| *i < lanes.len() && (key.is_empty() || groups.contains_key(key)));
    let empty = groups.remove("").unwrap_or_default();
    for (group, members) in groups.into_iter().chain([(String::new(), empty)]) {
        let title = match (tags, group.is_empty()) {
            (true, true) => "No tag".into(),
            (false, true) => "No priority".into(),
            (true, false) => format!("#{group}"),
            _ => group.clone(),
        };
        let folded = view.board_state.folded.contains(&group);
        let key = group.clone();
        let head = button(title.clone(), cx)
            .flex()
            .items_center()
            .child(icon(if folded { Icon::ChevronRight } else { Icon::ChevronDown }))
            .on_click(cx.listener(move |v, _, _, cx| {
                if !v.board_state.folded.remove(&key) {
                    v.board_state.folded.insert(key.clone());
                }
                cx.notify();
            }));
        let mut section =
            column().id(SharedString::from(format!("swim-{title}"))).flex_shrink_0().items_start().child(head);
        if !folded {
            let mut strip = div().flex().gap(px(12.)).items_start();
            if view.settings.lane_wrap {
                section = section.w_full();
                strip = strip.w_full().flex_wrap().content_start();
            }
            for (i, lane) in lanes.iter().enumerate() {
                strip = strip.child(lane_element(view, i, lane, &group, Some(&members), cx));
            }
            for mouse in [MouseButton::Left, MouseButton::Right] {
                let key = group.clone();
                section = section
                    .on_mouse_down(mouse, cx.listener(move |v, _, _, _| v.board_state.active_row.clone_from(&key)));
            }
            section = section.child(strip);
        }
        body = body.child(section);
    }
    body
}

fn lanes(view: &mut KanbanView, cx: &mut Context<KanbanView>) -> AnyElement {
    let list = view.board.format == BoardFormat::List;
    let grouped = !list && view.settings.swimlanes != Swimlanes::None;
    let mut body = div()
        .id("lanes")
        .flex()
        .flex_1()
        .min_h_0()
        .items_start()
        .gap(px(12.))
        .p(px(16.))
        .overflow_scroll()
        .track_scroll(&view.board_state.scroll)
        .when(list || grouped, |d| d.flex_col())
        .when(!list && !grouped && view.settings.lane_wrap, |d| d.flex_wrap().content_start());
    body = body
        .on_drag_move(cx.listener(|v, e: &DragMoveEvent<CardDrag>, w, _| scroll_edge(&v.board_state.scroll, e, w)))
        .on_drag_move(cx.listener(|v, e: &DragMoveEvent<Drag<usize>>, w, _| scroll_edge(&v.board_state.scroll, e, w)));
    let count = view.board.lanes.len();
    for i in 0..=count {
        if let Some(f) = &view.board_state.form
            && f.target == Target::NewLane(i)
        {
            body = body.child(form_element(f, cx).w(px(view.settings.lane_width as f32)));
        }
        if !grouped && let Some(lane) = view.board.lanes.get(i).cloned() {
            body = body.child(lane_element(view, i, &lane, "", None, cx));
        }
    }
    if grouped {
        body = swimlanes(view, body, cx);
    } else {
        view.board_state.active_row.clear();
        view.board_state.readers.retain(|(_, key), _| key.is_empty());
    }
    body.child(lane_drop(
        div()
            .id("end")
            .debug_selector(|| "end".into())
            .flex_shrink_0()
            .w(px(40.))
            .h_full()
            .when(view.settings.lane_wrap, |d| d.h(px(40.)))
            .when(list || grouped, |d| d.w_full().h(px(40.))),
        count,
        list || grouped,
        cx,
    ))
    .into_any_element()
}

pub fn render(view: &mut KanbanView, window: &mut Window, cx: &mut Context<KanbanView>) -> AnyElement {
    if !view.board_state.started {
        view.board_state.started = true;
        if view.board.lanes.is_empty() && view.board.format != BoardFormat::Table {
            view.start(Target::NewLane(0), window, cx);
        }
    }
    view.board_state.readers.retain(|&((i, j), _), _| view.board.lanes.get(i).is_some_and(|l| j < l.cards.len()));
    let body = if view.board.format == BoardFormat::Table { table::render(view, window, cx) } else { lanes(view, cx) };
    let mut root = div()
        .relative()
        .track_focus(&view.focus)
        .size_full()
        .flex()
        .flex_col()
        .bg(theme(cx).background)
        .text_size(FONT_UI_SMALL)
        .text_color(theme(cx).text)
        .child(header(view, cx))
        .child(body)
        .when(view.board.format != BoardFormat::Table, |d| {
            d.child(scrollbar("lanes-x", Axis::Horizontal, &view.board_state.scroll)).child(scrollbar(
                "lanes-y",
                Axis::Vertical,
                &view.board_state.scroll,
            ))
        });
    if view.preferences.is_none() {
        root = root
            .capture_key_down(cx.listener(|v, e: &KeyDownEvent, w, cx| match e.keystroke.key.as_str() {
                "escape" => {
                    if !cx.stop_active_drag(w)
                        && v.board_state.menu.take().is_none()
                        && v.board_state.form.as_mut().and_then(|f| f.picker.take()).is_none()
                    {
                        v.cancel(w, cx);
                    }
                    cx.notify();
                    cx.stop_propagation();
                }
                "f" if e.keystroke.modifiers.secondary() => {
                    v.find(String::new(), w, cx);
                    cx.stop_propagation();
                }
                "enter" => v.enter_form(e.keystroke.modifiers.shift || e.keystroke.modifiers.secondary(), w, cx),
                "left" => v.step(-1, cx),
                "right" => v.step(1, cx),
                "up" => v.step(-7, cx),
                "down" => v.step(7, cx),
                _ => {}
            }))
            .capture_action(cx.listener(|v, _: &olivin_editor::Enter, w, cx| v.enter_form(false, w, cx)))
            .capture_action(cx.listener(|v, _: &olivin_editor::ShiftEnter, w, cx| v.enter_form(true, w, cx)))
            .capture_action(cx.listener(|v, _: &olivin_editor::Left, _, cx| v.step(-1, cx)))
            .capture_action(cx.listener(|v, _: &olivin_editor::Right, _, cx| v.step(1, cx)))
            .capture_action(cx.listener(|v, _: &olivin_editor::Up, _, cx| v.step(-7, cx)))
            .capture_action(cx.listener(|v, _: &olivin_editor::Down, _, cx| v.step(7, cx)));
    }
    if let Some((_, hover)) = &view.board_state.hovered
        && hover.secondary
        && let Some(page) = view.linked.get(&hover.link.target)
    {
        let mut preview = frame(cx)
            .absolute()
            .bottom(px(16.))
            .right(px(16.))
            .w(px(250.))
            .shadow_lg()
            .child(hover.link.target.clone());
        for (index, (key, value)) in page.yaml.iter().enumerate() {
            preview = preview.child(
                div().debug_selector(move || format!("linked-property-{index}")).child(format!("{key}: {value}")),
            );
        }
        root = root.child(preview);
    }
    if let Some(p) = view.board_state.form.as_ref().and_then(|f| f.picker.as_ref()) {
        let bounds = view.board_state.picker_bounds.clone();
        root = root.child(
            picker_element(p, &view.settings, cx)
                .child(canvas(|_, _, _| (), move |b, _, _, _| bounds.set(b)).absolute().inset_0()),
        );
    }
    if let Some(menu) = view.board_state.menu {
        root = root.child(menu_element(view, menu, cx));
    }
    root.children(view.preferences.clone()).into_any_element()
}

fn form_element(form: &Form, cx: &mut Context<KanbanView>) -> Stateful<Div> {
    let lane = matches!(form.target, Target::Lane(_) | Target::NewLane(_));
    let mut element = frame(cx)
        .id("form")
        .on_mouse_down_out(cx.listener(|v, e: &MouseDownEvent, w, cx| {
            if v.board_state.form.as_ref().is_some_and(|f| f.picker.is_none())
                || !v.board_state.picker_bounds.get().contains(&e.position)
            {
                v.submit(false, w, cx);
            }
        }))
        .anchor_scroll(Some(form.anchor.clone()))
        .border_color(theme(cx).accent)
        .child(div().h(px(124.)).child(form.editor.clone()));
    if lane {
        element = element.child(
            button("Completion list", cx)
                .when(form.complete, |d| d.bg(theme(cx).selection).child(icon(Icon::Check)))
                .on_click(cx.listener(|v, _, _, cx| {
                    if let Some(f) = &mut v.board_state.form {
                        f.complete = !f.complete;
                        cx.notify();
                    }
                })),
        );
    }
    element.child(
        row()
            .child(
                button("Save", cx)
                    .bg(theme(cx).accent)
                    .text_color(theme(cx).on_accent)
                    .on_click(cx.listener(|v, _, w, cx| v.submit(true, w, cx))),
            )
            .child(button("Cancel", cx).on_click(cx.listener(|v, _, w, cx| v.cancel(w, cx)))),
    )
}

#[cfg(test)]
#[path = "board_tests.rs"]
mod board_tests;
