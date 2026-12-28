//! The filter trees of a base: rows of a property, an operator and a value, or an expression.

use std::collections::{BTreeMap, BTreeSet};

use gpui::EntityId;
use olivin_bases::expr;
use olivin_bases::filter::{self, Condition, Kind, Operand, Operator, Picker};
use olivin_bases::model::Filter;
use olivin_vault::{Date, days_in_month};

use super::base_config::{actions, element};
use super::base_menus::{Page, field, heading, input, row};
use super::base_tab::BaseTab;
use super::*;

const WEEKDAYS: [&str; 7] = ["Mo", "Tu", "We", "Th", "Fr", "Sa", "Su"];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Scope {
    All,
    View,
}

impl Scope {
    fn name(self) -> &'static str {
        match self {
            Self::All => "all",
            Self::View => "view",
        }
    }
}

#[derive(Clone, PartialEq, Eq, PartialOrd, Ord)]
struct Place(Scope, Vec<usize>);

impl Place {
    fn child(&self, index: usize) -> Self {
        let mut path = self.1.clone();
        path.push(index);
        Self(self.0, path)
    }

    fn id(&self) -> String {
        let mut id = self.0.name().to_owned();
        for index in &self.1 {
            id.push_str(&format!("-{index}"));
        }
        id
    }
}

/// The part of a row whose list is open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Choosing {
    Property,
    Operator,
    Value,
}

/// What a rebuild of the fields keeps.
#[derive(Clone, Default)]
struct State {
    picking: Option<(Place, Choosing)>,
    /// Rows the code button shows as their expression.
    code: BTreeSet<Place>,
    /// The month the date picker shows.
    month: Option<(i32, u8)>,
}

type Field = (Entity<Editor>, Subscription);

pub(super) struct Filters {
    owner: EntityId,
    fields: BTreeMap<Place, Field>,
    values: BTreeMap<Place, Field>,
    search: Entity<Editor>,
    state: State,
}

#[derive(Clone, Copy)]
enum Edit {
    Conjunction,
    AddRow,
    AddGroup,
    Remove,
}

fn root(base: &BaseTab, scope: Scope) -> Filter {
    let source = match scope {
        Scope::All => base.file.as_ref().ok().and_then(|file| file.filters.as_ref()),
        Scope::View => base.current().and_then(|view| view.filters.as_ref()),
    };
    group(source)
}

fn group(filter: Option<&Filter>) -> Filter {
    match filter {
        None => Filter::And(vec![]),
        Some(filter @ Filter::Expr(_)) => Filter::And(vec![filter.clone()]),
        Some(filter) => filter.clone(),
    }
}

fn children(filter: &mut Filter) -> Option<&mut Vec<Filter>> {
    match filter {
        Filter::And(rows) | Filter::Or(rows) | Filter::Not(rows) => Some(rows),
        Filter::Expr(_) => None,
    }
}

#[test]
fn a_filter_path_cannot_descend_into_an_expression() {
    let mut group = Filter::And(vec![Filter::Expr("true".into())]);
    assert!(at(&mut group, &[0, 0]).is_none());
    assert!(matches!(at(&mut group, &[0]), Some(Filter::Expr(text)) if text == "true"));
}

fn at<'a>(mut filter: &'a mut Filter, path: &[usize]) -> Option<&'a mut Filter> {
    for &index in path {
        filter = children(filter)?.get_mut(index)?;
    }
    Some(filter)
}

fn expressions(filter: &Filter, place: &Place, result: &mut Vec<(Place, String)>) {
    match filter {
        Filter::Expr(text) => result.push((place.clone(), text.clone())),
        Filter::And(rows) | Filter::Or(rows) | Filter::Not(rows) => {
            for (index, row) in rows.iter().enumerate() {
                expressions(row, &place.child(index), result);
            }
        }
    }
}

/// The value of a row whose field is typed into.
fn typed(condition: &Condition, picker: Picker) -> bool {
    !condition.operator.many() && matches!(picker, Picker::Text | Picker::Number | Picker::Date)
}

/// The operand a typed text makes, `None` while it is not a whole value yet.
fn typed_operand(text: &str, picker: Picker) -> Option<Operand> {
    if text.is_empty() {
        return Some(Operand::Text(String::new()));
    }
    let operand = Operand::from_picked(text, picker);
    match &operand {
        Operand::Expression(source) if picker == Picker::Number || expr::parse(source).is_err() => None,
        _ => Some(operand),
    }
}

/// The condition with another property: operator and values stay where they still fit.
fn with_property(old: Option<&Condition>, property: &str, old_kind: Option<Kind>, kind: Kind) -> Condition {
    let operators = filter::operators(kind);
    let same = old_kind == Some(kind);
    let operator = old
        .map(|old| old.operator)
        .filter(|operator| operators.contains(operator))
        .or_else(|| operators.first().copied())
        .unwrap_or(Operator::Is);
    let values = match old {
        Some(old) if same => old.values.clone(),
        _ if kind == Kind::Checkbox => vec![Operand::Bool(true)],
        _ => Vec::new(),
    };
    Condition { property: property.to_owned(), operator, values }
}

impl Workspace {
    fn filter_kind(&self, property: &str) -> Kind {
        self.base_records.snapshot.as_deref().map_or(Kind::Text, |records| filter::kind(property, records))
    }

    fn filter_condition(&self, expression: &str) -> Option<Condition> {
        filter::read(expression, |property| self.filter_kind(property))
    }

    pub(super) fn base_filter_editors(&self, owner: EntityId, cx: &mut Context<Self>) -> Filters {
        self.build_filter_editors(owner, State::default(), cx)
    }

    fn build_filter_editors(&self, owner: EntityId, state: State, cx: &mut Context<Self>) -> Filters {
        let mut fields = BTreeMap::new();
        let mut values = BTreeMap::new();
        let search = input(String::new(), "Search or type a value", cx);
        cx.observe(&search, |_, _, cx| cx.notify()).detach();
        if let Some(base) = self.base(owner) {
            let mut rows = vec![];
            for scope in [Scope::All, Scope::View] {
                expressions(&root(base, scope), &Place(scope, vec![]), &mut rows);
            }
            for (place, expression) in rows {
                let condition = self.filter_condition(&expression);
                if let Some(condition) = condition {
                    let picker = condition.operator.picker(self.filter_kind(&condition.property));
                    if typed(&condition, picker) {
                        let label = condition.values.first().map_or_else(String::new, Operand::label);
                        let field = input(label, "Value", cx);
                        let edit_place = place.clone();
                        let subscription = cx.subscribe(&field, move |this, editor, event, cx| {
                            if matches!(event, EditorEvent::Changed) {
                                let text = editor.read(cx).text().to_owned();
                                if let Some(operand) = typed_operand(&text, picker) {
                                    this.merge_typing(owner, &edit_place);
                                    this.set_filter_value(owner, &edit_place, operand, cx);
                                }
                            }
                        });
                        values.insert(place.clone(), (field, subscription));
                    }
                }
                let field = input(expression, "Expression", cx);
                let edit_place = place.clone();
                let subscription = cx.subscribe(&field, move |this, editor, event, cx| {
                    if matches!(event, EditorEvent::Changed) {
                        let text = editor.read(cx).text().to_owned();
                        this.merge_typing(owner, &edit_place);
                        this.set_filter_expression(owner, &edit_place, text, cx);
                    }
                });
                fields.insert(place, (field, subscription));
            }
        }
        Filters { owner, fields, values, search, state }
    }

    pub(super) fn base_filter_rows(&self, filters: &Filters, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(base) = self.base(filters.owner) else { return vec![] };
        let mut rows = vec![];
        for (scope, title) in [(Scope::All, "All views"), (Scope::View, "This view")] {
            rows.push(heading(title, theme(cx)).into_any_element());
            rows.push(self.filter_row(filters, &root(base, scope), &Place(scope, vec![]), cx));
        }
        rows
    }

    fn merge_typing(&mut self, owner: EntityId, place: &Place) {
        if let Some(base) = self.base_mut(owner) {
            base.history.merge = Some(format!("filter-{}", place.id()));
        }
    }

    fn set_filter_expression(&mut self, owner: EntityId, place: &Place, text: String, cx: &mut Context<Self>) {
        self.edit_base_filter(
            owner,
            place,
            |filter, path| {
                if let Some(Filter::Expr(expression)) = at(filter, path) {
                    *expression = text;
                }
            },
            cx,
        );
    }

    /// The expression of the row at `place` as the base holds it now.
    fn filter_text(&self, owner: EntityId, place: &Place) -> Option<String> {
        let mut filter = root(self.base(owner)?, place.0);
        match at(&mut filter, &place.1)? {
            Filter::Expr(text) => Some(text.clone()),
            _ => None,
        }
    }

    fn set_filter_value(&mut self, owner: EntityId, place: &Place, operand: Operand, cx: &mut Context<Self>) {
        let Some(mut condition) = self.filter_text(owner, place).and_then(|text| self.filter_condition(&text)) else {
            return;
        };
        condition.values = vec![operand];
        self.set_filter_expression(owner, place, condition.expression(), cx);
    }

    fn edit_base_filter(
        &mut self,
        owner: EntityId,
        place: &Place,
        edit: impl FnOnce(&mut Filter, &[usize]),
        cx: &mut Context<Self>,
    ) {
        self.edit_base(
            owner,
            |file, shown| {
                let destination = match place.0 {
                    Scope::All => &mut file.filters,
                    Scope::View => {
                        let Some(view) = file.views.get_mut(*shown) else { return Ok(()) };
                        &mut view.filters
                    }
                };
                let mut filter = group(destination.as_ref());
                edit(&mut filter, &place.1);
                *destination = Some(filter);
                Ok(())
            },
            cx,
        );
    }

    /// Builds the fields again after a change of the rows or of what is open.
    fn refresh_filters(&mut self, change: impl FnOnce(&mut State), window: &mut Window, cx: &mut Context<Self>) {
        let Some(Page::Filters(filters)) = self.base_menu.as_ref().map(|menu| &menu.page) else { return };
        let owner = filters.owner;
        let mut state = filters.state.clone();
        change(&mut state);
        let filters = self.build_filter_editors(owner, state, cx);
        self.focus_base_menu(window);
        self.base_page(Page::Filters(filters), cx);
    }

    fn change_base_filter(
        &mut self,
        owner: EntityId,
        place: &Place,
        action: Edit,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.edit_base_filter(
            owner,
            place,
            |filter, path| {
                if matches!(action, Edit::Remove) {
                    if let Some((&index, parent)) = path.split_last()
                        && let Some(siblings) = at(filter, parent).and_then(children)
                        && index < siblings.len()
                    {
                        siblings.remove(index);
                    }
                    return;
                }
                let Some(filter) = at(filter, path) else { return };
                match action {
                    Edit::Conjunction => match filter {
                        Filter::And(rows) => *filter = Filter::Or(std::mem::take(rows)),
                        Filter::Or(rows) => *filter = Filter::Not(std::mem::take(rows)),
                        Filter::Not(rows) => *filter = Filter::And(std::mem::take(rows)),
                        Filter::Expr(_) => {}
                    },
                    Edit::AddRow => {
                        if let Some(rows) = children(filter) {
                            rows.push(Filter::Expr(String::new()));
                        }
                    }
                    Edit::AddGroup => {
                        if let Some(rows) = children(filter) {
                            rows.push(Filter::And(vec![]));
                        }
                    }
                    Edit::Remove => {}
                }
            },
            cx,
        );
        self.refresh_filters(
            |state| {
                // Removing a row moves the places of the rows behind it.
                if matches!(action, Edit::Remove) {
                    state.code.clear();
                    state.picking = None;
                }
            },
            window,
            cx,
        );
    }

    fn choose_property(
        &mut self,
        owner: EntityId,
        place: &Place,
        property: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let old = self.filter_text(owner, place).and_then(|text| self.filter_condition(&text));
        let old_kind = old.as_ref().map(|old| self.filter_kind(&old.property));
        let next = with_property(old.as_ref(), property, old_kind, self.filter_kind(property));
        self.set_filter_expression(owner, place, next.expression(), cx);
        self.refresh_filters(|state| state.picking = None, window, cx);
    }

    fn choose_operator(
        &mut self,
        owner: EntityId,
        place: &Place,
        operator: Operator,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut condition) = self.filter_text(owner, place).and_then(|text| self.filter_condition(&text)) else {
            return;
        };
        let kind = self.filter_kind(&condition.property);
        if operator.picker(kind) != condition.operator.picker(kind) {
            condition.values.clear();
        } else if !operator.many() {
            condition.values.truncate(1);
        }
        condition.operator = operator;
        self.set_filter_expression(owner, place, condition.expression(), cx);
        self.refresh_filters(|state| state.picking = None, window, cx);
    }

    /// Picks `operand` for the row: the one value, or one more (or one less) of a list of values.
    fn choose_value(
        &mut self,
        owner: EntityId,
        place: &Place,
        operand: Operand,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mut condition) = self.filter_text(owner, place).and_then(|text| self.filter_condition(&text)) else {
            return;
        };
        let many = condition.operator.many();
        if !many {
            condition.values = vec![operand];
        } else if condition.values.contains(&operand) {
            condition.values.retain(|value| value != &operand);
        } else {
            condition.values.push(operand);
        }
        self.set_filter_expression(owner, place, condition.expression(), cx);
        self.refresh_filters(
            |state| {
                if !many {
                    state.picking = None;
                }
            },
            window,
            cx,
        );
    }

    fn filter_row(&self, filters: &Filters, filter: &Filter, place: &Place, cx: &mut Context<Self>) -> AnyElement {
        let colors = theme(cx).clone();
        let remove = |cx: &mut Context<Workspace>| {
            filter_button(filters, place, Edit::Remove, "remove", "×", cx).tooltip(olivin_ui::tooltip("Remove filter"))
        };
        let (label, rows) = match filter {
            Filter::Expr(expression) => return self.condition_row(filters, expression, place, remove(cx), cx),
            Filter::And(rows) => ("All the following are true", rows),
            Filter::Or(rows) => ("Any of the following are true", rows),
            Filter::Not(rows) => ("None of the following are true", rows),
        };
        let conjunction = filter_button(filters, place, Edit::Conjunction, "conjunction", label, cx)
            .tooltip(olivin_ui::tooltip("Change conjunction"));
        let header = actions(conjunction, (!place.1.is_empty()).then(|| remove(cx)));
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(header)
            .child(
                div()
                    .flex()
                    .child(filter_button(filters, place, Edit::AddRow, "add", "Add filter", cx))
                    .child(filter_button(filters, place, Edit::AddGroup, "group", "Add filter group", cx)),
            )
            .children(rows.iter().enumerate().map(|(index, filter)| {
                element(
                    named(
                        div().pl_2().border_l_1().border_color(colors.border),
                        format!("base-filter-row-{}-{index}", place.id()),
                    )
                    .child(self.filter_row(filters, filter, &place.child(index), cx)),
                )
            }))
            .into_any_element()
    }

    fn condition_row(
        &self,
        filters: &Filters,
        expression: &str,
        place: &Place,
        remove: Stateful<Div>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let colors = theme(cx).clone();
        let id = place.id();
        let condition = self.filter_condition(expression);
        let code = filters.state.code.contains(place);
        let toggle = {
            let place = place.clone();
            row(format!("base-filter-code-{id}"), "</>", code, cx, move |this, window, cx| {
                let place = place.clone();
                this.refresh_filters(
                    move |state| {
                        if !state.code.remove(&place) {
                            state.code.insert(place);
                        }
                        state.picking = None;
                    },
                    window,
                    cx,
                );
            })
            .tooltip(olivin_ui::tooltip("Show expression"))
        };
        let picking = filters.state.picking.as_ref().filter(|(at, _)| at == place).map(|(_, what)| *what);
        let open = |key: String, label: String, what: Choosing, cx: &mut Context<Workspace>| {
            let place = place.clone();
            row(key, label, false, cx, move |this, window, cx| {
                let place = place.clone();
                this.refresh_filters(
                    move |state| {
                        let next = Some((place, what));
                        state.picking = if state.picking == next { None } else { next };
                        state.month = None;
                    },
                    window,
                    cx,
                );
            })
        };
        let column = div().flex().flex_col().gap_1();
        let Some(condition) = condition.filter(|_| !code) else {
            let Some((editor, _)) = filters.fields.get(place) else { return div().into_any_element() };
            let mut text = field(format!("base-filter-expression-{id}"), editor, &colors);
            if let Err(error) = expr::parse(expression)
                && !expression.is_empty()
            {
                text = text
                    .border_color(colors.error)
                    .text_color(colors.error)
                    .tooltip(olivin_ui::tooltip(error.to_string()));
            }
            let mut line = div().flex().gap_1().items_center().child(text);
            if self.filter_condition(expression).is_some() {
                line = line.child(toggle);
            }
            let mut column = column.child(line.child(remove));
            // A new row is made with the picker or by typing.
            if expression.is_empty() {
                column = column.child(open(
                    format!("base-filter-property-{id}"),
                    "Choose property…".into(),
                    Choosing::Property,
                    cx,
                ));
                if picking == Some(Choosing::Property) {
                    column = column.children(self.filter_choices(filters, place, None, Choosing::Property, cx));
                }
            }
            return column.into_any_element();
        };
        let kind = self.filter_kind(&condition.property);
        let picker = condition.operator.picker(kind);
        let property = condition.property.strip_prefix("note.").unwrap_or(&condition.property).to_owned();
        let header = div()
            .flex()
            .items_center()
            .child(div().flex_1().min_w_0().child(open(
                format!("base-filter-property-{id}"),
                property,
                Choosing::Property,
                cx,
            )))
            .child(open(
                format!("base-filter-operator-{id}"),
                condition.operator.word().to_owned(),
                Choosing::Operator,
                cx,
            ))
            .child(toggle)
            .child(remove);
        let mut column = column.child(header);
        if let Some((editor, _)) = filters.values.get(place) {
            let text = field(format!("base-filter-value-{id}"), editor, &colors);
            let mut line = div().flex().gap_1().items_center().child(text);
            if picker == Picker::Date {
                line = line.child(open(format!("base-filter-calendar-{id}"), "Date…".into(), Choosing::Value, cx));
            }
            column = column.child(line);
        } else if picker == Picker::Checkbox {
            let current = condition.values.first().cloned();
            let choices = [true, false].map(|value| {
                let operand = Operand::Bool(value);
                let (place, owner) = (place.clone(), filters.owner);
                let checked = current.as_ref() == Some(&operand);
                row(
                    format!("base-filter-check-{id}-{value}"),
                    value.to_string(),
                    checked,
                    cx,
                    move |this, window, cx| {
                        this.choose_value(owner, &place, operand.clone(), window, cx);
                    },
                )
            });
            column = column.child(div().flex().children(choices));
        } else if picker != Picker::None {
            let labels = condition.values.iter().map(Operand::label).collect::<Vec<_>>().join(", ");
            let label = if labels.is_empty() { "Choose value…".to_owned() } else { labels };
            column = column.child(open(format!("base-filter-value-{id}"), label, Choosing::Value, cx));
        }
        if let Some(what) = picking {
            column = column.children(self.filter_choices(filters, place, Some(&condition), what, cx));
        }
        column.into_any_element()
    }

    /// The list that is open below a row.
    fn filter_choices(
        &self,
        filters: &Filters,
        place: &Place,
        condition: Option<&Condition>,
        what: Choosing,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let owner = filters.owner;
        let colors = theme(cx).clone();
        let needle = filters.search.read(cx).text().trim().to_lowercase();
        let search = field("base-filter-search", &filters.search, &colors).into_any_element();
        let mut rows = vec![];
        match what {
            Choosing::Property => {
                rows.push(search);
                let Some(base) = self.base(owner) else { return rows };
                let mut names = self.base_property_names(base);
                names.retain(|name| name != "file.file" && name != "file");
                names.push("file".into());
                for name in names.into_iter().filter(|name| name.to_lowercase().contains(&needle)) {
                    let label = name.strip_prefix("note.").unwrap_or(&name).to_owned();
                    let checked = condition.is_some_and(|condition| condition.property == name);
                    let place = place.clone();
                    // Note properties are written without their namespace, as Obsidian does.
                    let property = if name.starts_with("note.") { label.clone() } else { name.clone() };
                    rows.push(element(row(
                        format!("base-filter-choice-{label}"),
                        label,
                        checked,
                        cx,
                        move |this, window, cx| this.choose_property(owner, &place, &property, window, cx),
                    )));
                }
            }
            Choosing::Operator => {
                let Some(condition) = condition else { return rows };
                for (index, operator) in
                    filter::operators(self.filter_kind(&condition.property)).iter().copied().enumerate()
                {
                    let place = place.clone();
                    rows.push(element(row(
                        format!("base-filter-operator-choice-{index}"),
                        operator.word(),
                        operator == condition.operator,
                        cx,
                        move |this, window, cx| this.choose_operator(owner, &place, operator, window, cx),
                    )));
                }
            }
            Choosing::Value => {
                let Some(condition) = condition else { return rows };
                let picker = condition.operator.picker(self.filter_kind(&condition.property));
                if picker == Picker::Date {
                    return self.filter_calendar(filters, place, condition, cx);
                }
                rows.push(search);
                let mut choices = self
                    .base_records
                    .snapshot
                    .as_deref()
                    .map_or_else(Vec::new, |records| filter::choices(picker, &condition.property, records));
                choices.retain(|choice| choice.to_lowercase().contains(&needle));
                // What was typed is a value too.
                let typed = filters.search.read(cx).text().trim().to_owned();
                let typed_new = (!typed.is_empty() && !choices.contains(&typed)).then_some(typed);
                for (choice, new) in
                    typed_new.into_iter().map(|t| (t, true)).chain(choices.into_iter().map(|c| (c, false)))
                {
                    let operand = Operand::from_picked(&choice, picker);
                    let checked = condition.values.contains(&operand);
                    let place = place.clone();
                    let key = if new { "base-filter-typed".to_owned() } else { format!("base-filter-choice-{choice}") };
                    let label = if new { format!("Use “{choice}”") } else { choice };
                    rows.push(element(row(key, label, checked, cx, move |this, window, cx| {
                        this.choose_value(owner, &place, operand.clone(), window, cx);
                    })));
                }
            }
        }
        rows
    }

    fn filter_calendar(
        &self,
        filters: &Filters,
        place: &Place,
        condition: &Condition,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let owner = filters.owner;
        let chosen = match condition.values.first() {
            Some(Operand::Date(date)) => olivin_vault::parse_date(date, "YYYY-MM-DD"),
            _ => None,
        };
        let today = olivin_vault::now().date;
        let (year, month) =
            filters.state.month.unwrap_or_else(|| chosen.map_or((today.year, today.month), |d| (d.year, d.month)));
        let turn = |key: &'static str, label: &'static str, by: i32, cx: &mut Context<Workspace>| {
            row(key, label, false, cx, move |this, window, cx| {
                let months = year * 12 + i32::from(month) - 1 + by;
                let next = (months.div_euclid(12), months.rem_euclid(12) as u8 + 1);
                this.refresh_filters(move |state| state.month = Some(next), window, cx);
            })
        };
        let header = div()
            .flex()
            .items_center()
            .child(turn("base-filter-month-previous", "‹", -1, cx))
            .child(div().flex_1().flex().justify_center().child(format!("{year}-{month:02}")))
            .child(turn("base-filter-month-next", "›", 1, cx))
            .into_any_element();
        let cell = || div().w(px(32.)).flex().justify_center();
        let names = div().flex().children(WEEKDAYS.map(|day| cell().child(day))).into_any_element();
        let first = Date { year, month, day: 1 };
        let blank = usize::from(first.weekday().saturating_sub(1));
        let colors = theme(cx).clone();
        let days = (1..=days_in_month(year, month)).map(|day| {
            let text = format!("{year:04}-{month:02}-{day:02}");
            let key = format!("base-filter-day-{text}");
            let place = place.clone();
            let marked = chosen == Some(Date { year, month, day });
            named(cell().cursor_pointer().rounded(RADIUS_S).hover(|d| d.bg(colors.surface_hover)), key)
                .when(marked, |d| d.bg(colors.surface_hover).text_color(colors.accent_text))
                .child(day.to_string())
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose_value(owner, &place, Operand::Date(text.clone()), window, cx);
                }))
                .into_any_element()
        });
        let grid = div()
            .flex()
            .flex_wrap()
            .w(px(224.))
            .children((0..blank).map(|_| cell().into_any_element()))
            .children(days)
            .into_any_element();
        vec![header, names, grid]
    }
}

fn filter_button(
    filters: &Filters,
    place: &Place,
    action: Edit,
    id: &str,
    label: &'static str,
    cx: &mut Context<Workspace>,
) -> Stateful<Div> {
    let owner = filters.owner;
    let key = format!("base-filter-{id}-{}", place.id());
    let place = place.clone();
    row(key, label, false, cx, move |this, window, cx| this.change_base_filter(owner, &place, action, window, cx))
}
