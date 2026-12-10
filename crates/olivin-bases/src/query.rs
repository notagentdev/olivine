//! The rows, groups and summaries of one view of a base.

mod summary;

#[cfg(test)]
mod query_tests;

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use olivin_core::VaultPath;
use olivin_vault::Moment;

use crate::expr::{Eval, Expr, Scope, Value, parse};
use crate::model::{BaseFile, Direction, Filter, View};
use crate::{FileRecord, Files};

use self::summary::{BuiltIn, Calculation};

/// Everything a layout draws for one view.
#[derive(Clone, Debug, Default)]
pub struct ViewResult {
    /// The properties of `order`, then the extra ones the caller asked for.
    pub columns: Vec<Column>,
    /// False for a view without `groupBy`: then `groups` is one group with the key null.
    pub grouped: bool,
    pub groups: Vec<Group>,
    /// Group keys in their automatic order, including ones hidden by `groupOrder`.
    /// Empty when the view has no `groupBy`.
    pub group_keys: Vec<Value>,
    /// One per column: the summary over all rows, where the view names one.
    pub summaries: Vec<Option<Summary>>,
    /// The rows that passed filter and search, before the limit.
    pub total: usize,
    /// Expressions that did not parse.
    pub problems: Vec<Problem>,
}

#[derive(Clone, Debug)]
pub struct Column {
    /// The property as the file writes it: `status`, `note.status`, `file.name`, `formula.ppu`.
    pub property: String,
    /// The header: its `displayName`, else the property without `note.`.
    pub name: String,
    /// False for an extra column that only the layout reads, such as the cover of a card.
    pub shown: bool,
}

#[derive(Clone, Debug)]
pub struct Group {
    /// The value of the `groupBy` property; null for the files without one.
    pub key: Value,
    pub rows: Vec<Row>,
    /// One per column: the summary over the rows of this group.
    pub summaries: Vec<Option<Summary>>,
}

#[derive(Clone, Debug)]
pub struct Row {
    pub path: VaultPath,
    /// One per column.
    pub cells: Vec<Value>,
}

#[derive(Clone, Debug)]
pub struct Summary {
    pub name: String,
    pub value: Value,
}

#[derive(Clone, Debug)]
pub struct Problem {
    /// Where the expression stands: `filters`, `views[0].filters`, `formulas.ppu`, `summaries.customAverage`.
    pub place: String,
    pub message: String,
}

/// Evaluate a view against the vault, without reading or changing any files.
pub fn run(
    base: &BaseFile,
    view: &View,
    extra: &[String],
    files: &dyn Files,
    this: Option<&FileRecord>,
    now: Moment,
    search: &str,
) -> ViewResult {
    let mut expressions = Expressions::default();
    let base_filter = base.filters.as_ref().and_then(|filter| expressions.filter(filter, "filters"));
    let view_place = base
        .views
        .iter()
        .position(|candidate| std::ptr::eq(candidate, view))
        .or_else(|| base.views.iter().position(|candidate| candidate == view))
        .map_or_else(|| "view".to_owned(), |index| format!("views[{index}]"));
    let view_filter =
        view.filters.as_ref().and_then(|filter| expressions.filter(filter, &format!("{view_place}.filters")));
    let mut formulas = BTreeMap::new();
    let mut invalid = BTreeMap::new();
    for (name, source) in &base.formulas {
        match expressions.read(source, format!("formulas.{name}")) {
            Ok(expr) => {
                formulas.insert(name.clone(), expr);
            }
            Err(message) => {
                invalid.insert(name.clone(), message);
            }
        }
    }
    let columns = columns(base, view, extra);
    let summaries = expressions.summaries(base, view, &view_place);
    let summaries = columns.iter().map(|column| summaries.get(&property_key(&column.property))).collect::<Vec<_>>();
    let scope = Scope { files, now, row: None, this, formulas: Some(&formulas), variables: None };
    let search = search.to_lowercase();
    let mut rows = Vec::new();
    for record in files.all() {
        let scope = Scope { row: Some(record), ..scope };
        let mut eval = Eval::for_row(&scope, &invalid);
        if [base_filter.as_ref(), view_filter.as_ref()].into_iter().flatten().any(|filter| !filter.matches(&mut eval)) {
            continue;
        }
        let cells = columns.iter().map(|column| eval.property(property_key(&column.property))).collect::<Vec<_>>();
        if !search.is_empty()
            && !columns
                .iter()
                .zip(&cells)
                .any(|(column, value)| column.shown && value.display().to_lowercase().contains(&search))
        {
            continue;
        }
        rows.push(CandidateRow {
            row: Row { path: record.path.clone(), cells },
            keys: view.sort.iter().map(|sort| eval.property(property_key(&sort.property))).collect(),
            group: view.group_by.as_ref().map_or(Value::Null, |sort| eval.property(property_key(&sort.property))),
        });
    }
    let total = rows.len();
    rows.sort_unstable_by(|a, b| {
        a.keys
            .iter()
            .zip(&b.keys)
            .zip(&view.sort)
            .map(|((a, b), sort)| compare(a, b, sort.direction))
            .find(|ordering| !ordering.is_eq())
            .unwrap_or_else(|| a.row.path.cmp(&b.row.path))
    });
    if let Some(limit) = view.limit {
        rows.truncate(limit as usize);
    }
    let mut groups = groups(rows, view);
    let group_keys =
        if view.group_by.is_some() { groups.iter().map(|group| group.key.clone()).collect() } else { Vec::new() };
    if let Some(order) = view.group_order.as_ref().filter(|_| view.group_by.is_some()) {
        groups = manual_groups(groups, order);
    }
    let overall = summarize(groups.iter().flat_map(|group| &group.rows), &summaries, &scope);
    for group in &mut groups {
        group.summaries = summarize(group.rows.iter(), &summaries, &scope);
    }
    ViewResult {
        columns,
        grouped: view.group_by.is_some(),
        groups,
        group_keys,
        summaries: overall,
        total,
        problems: expressions.problems,
    }
}

fn property_key(property: &str) -> (&str, &str) {
    if let Some(name) = property.strip_prefix("file.") {
        ("file", name)
    } else if let Some(name) = property.strip_prefix("formula.") {
        ("formula", name)
    } else {
        ("note", property.strip_prefix("note.").unwrap_or(property))
    }
}

fn columns(base: &BaseFile, view: &View, extra: &[String]) -> Vec<Column> {
    let display_names = base
        .properties
        .iter()
        .map(|(property, settings)| (property_key(property), settings))
        .collect::<HashMap<_, _>>();
    let mut seen = view.order.iter().map(|property| property_key(property)).collect::<HashSet<_>>();
    let shown = view.order.iter().map(|property| (property, true));
    let hidden = extra.iter().filter(|property| seen.insert(property_key(property))).map(|property| (property, false));
    shown
        .chain(hidden)
        .map(|(property, shown)| {
            let key = property_key(property);
            let name = base
                .display_name(property)
                .or_else(|| display_names.get(&key).and_then(|settings| settings.display_name.as_deref()))
                .unwrap_or_else(|| property.strip_prefix("note.").unwrap_or(property));
            Column { property: property.clone(), name: name.into(), shown }
        })
        .collect()
}

#[derive(Default)]
struct Expressions<'a> {
    parsed: HashMap<&'a str, Result<Expr, String>>,
    problems: Vec<Problem>,
}

impl<'a> Expressions<'a> {
    fn read(&mut self, source: &'a str, place: String) -> Result<Expr, String> {
        let result = self.parsed.entry(source).or_insert_with(|| parse(source).map_err(|error| error.to_string()));
        if let Err(message) = result {
            self.problems.push(Problem { place, message: message.clone() });
        }
        result.clone()
    }

    fn filter(&mut self, filter: &'a Filter, place: &str) -> Option<CompiledFilter> {
        let (children, key, build): (_, _, fn(Vec<CompiledFilter>) -> CompiledFilter) = match filter {
            Filter::Expr(source) => return self.read(source, place.into()).ok().map(CompiledFilter::Expr),
            Filter::And(children) => (children, "and", CompiledFilter::And),
            Filter::Or(children) => (children, "or", CompiledFilter::Or),
            Filter::Not(children) => (children, "not", CompiledFilter::Not),
        };
        // Report every malformed leaf, then ignore this entire filter, even under `not`.
        children
            .iter()
            .enumerate()
            .map(|(index, child)| self.filter(child, &format!("{place}.{key}[{index}]")))
            .collect::<Vec<_>>()
            .into_iter()
            .collect::<Option<Vec<_>>>()
            .map(build)
    }

    fn summaries(
        &mut self,
        base: &'a BaseFile,
        view: &'a View,
        place: &str,
    ) -> HashMap<(&'a str, &'a str), (&'a str, Calculation)> {
        let custom = base
            .summaries
            .iter()
            .map(|(name, source)| {
                let calculation = match self.read(source, format!("summaries.{name}")) {
                    Ok(expr) => Calculation::Custom(expr),
                    Err(message) => Calculation::Error(message),
                };
                (name.as_str(), calculation)
            })
            .collect::<HashMap<_, _>>();
        view.summaries
            .iter()
            .map(|(property, name)| {
                let calculation = match (BuiltIn::named(name), custom.get(name.as_str())) {
                    (Some(builtin), _) => Calculation::BuiltIn(builtin),
                    (None, Some(calculation)) => calculation.clone(),
                    (None, None) => {
                        let message = format!("unknown summary: {name}");
                        self.problems
                            .push(Problem { place: format!("{place}.summaries.{property}"), message: message.clone() });
                        Calculation::Error(message)
                    }
                };
                (property_key(property), (name.as_str(), calculation))
            })
            .collect()
    }
}

enum CompiledFilter {
    Expr(Expr),
    And(Vec<Self>),
    Or(Vec<Self>),
    Not(Vec<Self>),
}

impl CompiledFilter {
    fn matches(&self, eval: &mut Eval<'_>) -> bool {
        match self {
            Self::Expr(expr) => eval.eval(expr).truthy(),
            Self::And(filters) => filters.iter().all(|filter| filter.matches(eval)),
            Self::Or(filters) => filters.iter().any(|filter| filter.matches(eval)),
            Self::Not(filters) => !filters.iter().any(|filter| filter.matches(eval)),
        }
    }
}

struct CandidateRow {
    row: Row,
    keys: Vec<Value>,
    group: Value,
}

fn compare(a: &Value, b: &Value, direction: Direction) -> Ordering {
    match direction {
        Direction::Asc => a.compare(b),
        Direction::Desc => b.compare(a),
    }
}

fn groups(mut rows: Vec<CandidateRow>, view: &View) -> Vec<Group> {
    let group = |key, rows| Group { key, rows, summaries: Vec::new() };
    let Some(sort) = &view.group_by else {
        return vec![group(Value::Null, rows.into_iter().map(|row| row.row).collect())];
    };
    // A stable group sort retains the order already established within each group.
    rows.sort_by(|a, b| compare(&a.group, &b.group, sort.direction));
    let mut groups = Vec::<Group>::new();
    for CandidateRow { row, group: key, .. } in rows {
        match groups.last_mut() {
            Some(previous) if previous.key.compare(&key).is_eq() => previous.rows.push(row),
            _ => groups.push(group(key, vec![row])),
        }
    }
    groups
}

fn manual_groups(groups: Vec<Group>, order: &[Option<String>]) -> Vec<Group> {
    let mut by_label = HashMap::<_, Vec<_>>::new();
    for group in groups {
        let label = (!matches!(group.key, Value::Null)).then(|| group.key.display());
        by_label.entry(label).or_default().push(group);
    }
    let mut seen = HashSet::new();
    order
        .iter()
        .filter(|label| seen.insert(*label))
        .flat_map(|label| {
            by_label.remove(label).unwrap_or_else(|| {
                vec![Group {
                    key: label.clone().map_or(Value::Null, Value::Text),
                    rows: Vec::new(),
                    summaries: Vec::new(),
                }]
            })
        })
        .collect()
}

fn summarize<'a>(
    rows: impl Iterator<Item = &'a Row> + Clone,
    summaries: &[Option<&(&str, Calculation)>],
    scope: &Scope<'_>,
) -> Vec<Option<Summary>> {
    summaries
        .iter()
        .enumerate()
        .map(|(index, summary)| {
            let (name, calculation) = (*summary)?;
            let values = rows.clone().filter_map(|row| row.cells.get(index)).collect();
            Some(Summary { name: (*name).into(), value: calculation.evaluate(values, scope) })
        })
        .collect()
}
