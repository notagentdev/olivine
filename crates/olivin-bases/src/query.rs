//! The rows, groups and summaries of one view of a base.

use olivin_core::VaultPath;

use crate::expr::Value;

/// Everything a layout draws for one view.
#[derive(Clone, Debug, Default)]
pub struct ViewResult {
    /// The properties of `order`, then the extra ones the caller asked for.
    pub columns: Vec<Column>,
    /// False for a view without `groupBy`: then `groups` is one group with the key null.
    pub grouped: bool,
    pub groups: Vec<Group>,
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
