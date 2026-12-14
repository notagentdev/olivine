//! Expression fields over the base and view filter trees.

use std::collections::BTreeMap;

use gpui::EntityId;
use olivin_bases::expr;
use olivin_bases::model::Filter;

use super::base_config::{actions, element};
use super::base_menus::{Page, field, heading, input, row};
use super::base_tab::BaseTab;
use super::*;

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

pub(super) struct Filters {
    owner: EntityId,
    fields: BTreeMap<Place, (Entity<Editor>, Subscription)>,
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

impl Workspace {
    pub(super) fn base_filter_editors(&self, owner: EntityId, cx: &mut Context<Self>) -> Filters {
        let mut fields = BTreeMap::new();
        if let Some(base) = self.base(owner) {
            let mut rows = vec![];
            for scope in [Scope::All, Scope::View] {
                expressions(&root(base, scope), &Place(scope, vec![]), &mut rows);
            }
            for (place, expression) in rows {
                let field = input(expression, "Expression", cx);
                let edit_place = place.clone();
                let subscription = cx.subscribe(&field, move |this, editor, event, cx| {
                    if matches!(event, EditorEvent::Changed) {
                        let text = editor.read(cx).text().to_owned();
                        this.edit_base_filter(
                            owner,
                            &edit_place,
                            |filter, path| {
                                if let Some(Filter::Expr(expression)) = at(filter, path) {
                                    *expression = text;
                                }
                            },
                            cx,
                        );
                    }
                });
                fields.insert(place, (field, subscription));
            }
        }
        Filters { owner, fields }
    }

    pub(super) fn base_filter_rows(&self, filters: &Filters, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let Some(base) = self.base(filters.owner) else { return vec![] };
        let mut rows = vec![];
        for (scope, title) in [(Scope::All, "All views"), (Scope::View, "This view")] {
            rows.push(heading(title, theme(cx)).into_any_element());
            rows.push(filter_row(filters, &root(base, scope), &Place(scope, vec![]), cx));
        }
        rows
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
        let filters = self.base_filter_editors(owner, cx);
        self.focus_base_menu(window);
        self.base_page(Page::Filters(filters), cx);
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

fn filter_row(filters: &Filters, filter: &Filter, place: &Place, cx: &mut Context<Workspace>) -> AnyElement {
    let colors = theme(cx).clone();
    let remove = |cx: &mut Context<Workspace>| {
        filter_button(filters, place, Edit::Remove, "remove", "×", cx).tooltip(olivin_ui::tooltip("Remove filter"))
    };
    let (label, rows) = match filter {
        Filter::Expr(expression) => {
            let Some((editor, _)) = filters.fields.get(place) else { return div().into_any_element() };
            let mut field = field(format!("base-filter-expression-{}", place.id()), editor, &colors);
            if let Err(error) = expr::parse(expression) {
                field = field
                    .border_color(colors.error)
                    .text_color(colors.error)
                    .tooltip(olivin_ui::tooltip(error.to_string()));
            }
            return div().flex().gap_1().items_center().child(field).child(remove(cx)).into_any_element();
        }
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
                .child(filter_row(filters, filter, &place.child(index), cx)),
            )
        }))
        .into_any_element()
}
