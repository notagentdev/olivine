use std::ops::RangeInclusive;

use gpui::{
    AppContext, ClipboardItem, Context, Entity, Focusable, KeyDownEvent, MouseDownEvent, Pixels, Point, Subscription,
    Window,
};
use olivin_bases::expr::Value;
use olivin_core::FileKind;
use olivin_editor::{Editor, EditorEvent};
use olivin_markdown::{PropertyValue, properties, set_property};

use crate::{BaseMenu, BaseView, BaseViewEvent};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Cell {
    pub row: usize,
    pub col: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Selection {
    pub anchor: Cell,
    pub head: Cell,
}

impl Selection {
    fn at(cell: Cell) -> Self {
        Self { anchor: cell, head: cell }
    }

    fn rows(self) -> RangeInclusive<usize> {
        self.anchor.row.min(self.head.row)..=self.anchor.row.max(self.head.row)
    }

    fn columns(self) -> RangeInclusive<usize> {
        self.anchor.col.min(self.head.col)..=self.anchor.col.max(self.head.col)
    }

    pub fn contains(self, at: Cell) -> bool {
        self.rows().contains(&at.row) && self.columns().contains(&at.col)
    }
}

#[derive(Clone, Copy)]
enum Kind {
    Text,
    Number,
    Checkbox,
    Date,
    DateTime,
    List,
}

impl Kind {
    fn of(value: &Value) -> Self {
        match value {
            Value::Number(_) => Self::Number,
            Value::Bool(_) => Self::Checkbox,
            Value::Date(date) if date.has_time => Self::DateTime,
            Value::Date(_) => Self::Date,
            Value::List(_) => Self::List,
            _ => Self::Text,
        }
    }

    fn parse(self, text: &str) -> Option<PropertyValue> {
        let trimmed = text.trim();
        Some(match self {
            Self::Text => PropertyValue::Text(text.to_owned()),
            Self::Number => PropertyValue::Number(trimmed.parse::<f64>().ok().filter(|n| n.is_finite())?),
            Self::Checkbox => PropertyValue::Checkbox(trimmed.parse().ok()?),
            Self::List => PropertyValue::List(
                trimmed.split(',').map(str::trim).filter(|s| !s.is_empty()).map(str::to_owned).collect(),
            ),
            Self::Date | Self::DateTime => {
                let value = match self {
                    Self::Date => PropertyValue::Date(trimmed.to_owned()),
                    _ => PropertyValue::DateTime(trimmed.to_owned()),
                };
                let edit = set_property("", "value", &value);
                return properties(&edit.text).first().is_some_and(|p| p.value == value).then_some(value);
            }
        })
    }
}

pub(crate) fn note_key(property: &str) -> Option<&str> {
    let key = property.strip_prefix("note.").or_else(|| (!property.contains('.')).then_some(property))?;
    (!key.is_empty()).then_some(key)
}

/// The stored value need not be the same as the link's display label.
fn stored_text(value: &Value) -> String {
    match value {
        Value::Link(link) => {
            let heading = link.heading.as_ref().map_or_else(String::new, |heading| format!("#{heading}"));
            let label = link.display.as_ref().map_or_else(String::new, |label| format!("|{}", label.display()));
            format!("[[{}{heading}{label}]]", link.target)
        }
        Value::Url(url) => url.address.clone(),
        _ => value.display(),
    }
}

pub(crate) fn group_property(value: &Value) -> Option<PropertyValue> {
    match value {
        Value::Null => None,
        Value::List(items) => Some(PropertyValue::List(items.iter().map(stored_text).collect())),
        _ => Kind::of(value).parse(&stored_text(value)),
    }
}

fn field_text(value: &Value) -> String {
    match value {
        Value::List(items) => items.iter().map(Value::display).collect::<Vec<_>>().join(", "),
        _ => value.display(),
    }
}

pub(crate) struct Edit {
    pub at: Cell,
    pub field: Entity<Editor>,
    pub error: bool,
    kind: Kind,
    /// What the field held at the start: enter without a change writes nothing.
    before: String,
    _changed: Subscription,
}

impl BaseView {
    fn cell_value(&self, at: Cell) -> Option<&Value> {
        self.table_row(at.row)?.cells.get(self.table.cols.get(at.col)?.index)
    }

    fn cell_kind(&self, at: Cell) -> Kind {
        let value = self.cell_value(at).filter(|value| !matches!(value, Value::Null)).or_else(|| {
            let index = self.table.cols.get(at.col)?.index;
            self.result
                .groups
                .iter()
                .flat_map(|group| &group.rows)
                .filter_map(|row| row.cells.get(index))
                .find(|value| !matches!(value, Value::Null))
        });
        value.map_or(Kind::Text, Kind::of)
    }

    fn editable(&self, at: Cell) -> Option<(&olivin_core::VaultPath, &str)> {
        let row = self.table_row(at.row)?;
        let property = &self.result.columns.get(self.table.cols.get(at.col)?.index)?.property;
        (row.path.kind() == FileKind::Note).then_some((&row.path, note_key(property)?))
    }

    fn write_cell(&self, at: Cell, value: Option<PropertyValue>, cx: &mut Context<Self>) {
        if let Some((path, key)) = self.editable(at) {
            cx.emit(BaseViewEvent::SetProperty { path: path.clone(), key: key.to_owned(), value });
        }
    }

    fn select(&mut self, at: Cell, extend: bool, cx: &mut Context<Self>) {
        let selection =
            Selection { anchor: self.table.selection.filter(|_| extend).map_or(at, |s| s.anchor), head: at };
        self.table.selection = Some(selection);
        self.table.reveal(at);
        cx.notify();
    }

    pub(crate) fn press_cell(&mut self, at: Cell, e: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.prevent_default();
        self.focus.focus(window);
        self.table.edit = None;
        self.select(at, e.modifiers.shift, cx);
        if e.click_count == 2 && !e.modifiers.shift && !matches!(self.cell_value(at), Some(Value::Bool(_))) {
            self.start_edit(at, window, cx);
        }
    }

    pub(crate) fn cell_menu(&mut self, at: Cell, position: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        cx.stop_propagation();
        if !self.table.selection.is_some_and(|selection| selection.contains(at)) {
            self.table.edit = None;
            self.select(at, false, cx);
            self.focus.focus(window);
        }
        let selection = self.table.selection.unwrap_or_else(|| Selection::at(at));
        let paths = selection.rows().filter_map(|row| Some(self.table_row(row)?.path.clone())).collect();
        cx.emit(BaseViewEvent::Menu { menu: BaseMenu::Files(paths), position });
    }

    fn start_edit(&mut self, at: Cell, window: &mut Window, cx: &mut Context<Self>) {
        if self.editable(at).is_none() {
            return;
        }
        // As the note holds it: a link by its label alone would be written back as plain text.
        let before = self.cell_value(at).map_or_else(String::new, |value| match value {
            Value::List(items) => items.iter().map(stored_text).collect::<Vec<_>>().join(", "),
            _ => stored_text(value),
        });
        let field = cx.new(|cx| Editor::single_line(before.clone(), "", cx));
        let changed = cx.subscribe(&field, |this, _, event, cx| {
            if matches!(event, EditorEvent::Changed)
                && let Some(edit) = &mut this.table.edit
            {
                edit.error = false;
                cx.notify();
            }
        });
        field.read(cx).focus_handle(cx).focus(window);
        self.table.edit = Some(Edit { at, kind: self.cell_kind(at), before, field, error: false, _changed: changed });
        cx.notify();
    }

    fn edit_key(&mut self, key: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(edit) = &mut self.table.edit else { return false };
        match key {
            "enter" if edit.field.read(cx).text() == edit.before => {}
            "enter" => {
                if let Some(value) = edit.kind.parse(edit.field.read(cx).text()) {
                    let at = edit.at;
                    self.write_cell(at, Some(value), cx);
                } else {
                    edit.error = true;
                    cx.notify();
                    return true;
                }
            }
            "escape" => {}
            _ => return false,
        }
        self.table.edit = None;
        self.focus.focus(window);
        cx.notify();
        true
    }

    fn copy(&self, selection: Selection, cx: &mut Context<Self>) {
        let tsv = selection
            .rows()
            .map(|row| {
                selection
                    .columns()
                    .map(|col| self.cell_value(Cell { row, col }).map_or_else(String::new, field_text))
                    .collect::<Vec<_>>()
                    .join("\t")
            })
            .collect::<Vec<_>>()
            .join("\n");
        cx.write_to_clipboard(ClipboardItem::new_string(tsv));
    }

    fn paste(&self, start: Cell, cx: &mut Context<Self>) {
        let Some(tsv) = cx.read_from_clipboard().and_then(|item| item.text()) else { return };
        // The text after the last line break is no row.
        let tsv = tsv.strip_suffix('\n').unwrap_or(&tsv);
        for (row, line) in (start.row..self.table.rows.len()).zip(tsv.split('\n')) {
            for (col, text) in
                (start.col..self.table.cols.len()).zip(line.strip_suffix('\r').unwrap_or(line).split('\t'))
            {
                let at = Cell { row, col };
                if self.editable(at).is_some() {
                    if text.is_empty() {
                        self.write_cell(at, None, cx);
                    } else if let Some(value) = self.cell_kind(at).parse(text) {
                        self.write_cell(at, Some(value), cx);
                    }
                }
            }
        }
    }

    pub(crate) fn table_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let key = event.keystroke.key.as_str();
        let modifiers = event.keystroke.modifiers;
        if self.table.edit.is_some() {
            if self.edit_key(key, window, cx) {
                window.prevent_default();
                cx.stop_propagation();
            }
            return;
        }
        let Some(selection) = self.table.selection else { return };
        let Cell { row, col } = selection.head;
        let last_row = self.table.rows.len().saturating_sub(1);
        let last_col = self.table.cols.len().saturating_sub(1);
        if modifiers.secondary() {
            match key {
                "a" => {
                    if let Some(group) = self.table.rows.get(row).and_then(|row| self.table.groups.get(row.group)) {
                        self.table.selection = Some(Selection {
                            anchor: Cell { row: group.start, col: 0 },
                            head: Cell { row: group.end.saturating_sub(1), col: last_col },
                        });
                        cx.notify();
                    }
                }
                "c" => self.copy(selection, cx),
                "v" => self.paste(Cell { row: *selection.rows().start(), col: *selection.columns().start() }, cx),
                _ => return,
            }
        } else {
            let next = match key {
                "left" => Some(Cell { row, col: col.saturating_sub(1) }),
                "right" => Some(Cell { row, col: (col + 1).min(last_col) }),
                "up" => Some(Cell { row: row.saturating_sub(1), col }),
                "down" => Some(Cell { row: (row + 1).min(last_row), col }),
                "home" => Some(Cell { row, col: 0 }),
                "end" => Some(Cell { row, col: last_col }),
                "pageup" | "pagedown" => Some(Cell { row: self.table.page(row, key == "pagedown"), col }),
                "tab" if modifiers.shift && col > 0 => Some(Cell { row, col: col - 1 }),
                "tab" if modifiers.shift && row > 0 => Some(Cell { row: row - 1, col: last_col }),
                "tab" if !modifiers.shift && col < last_col => Some(Cell { row, col: col + 1 }),
                "tab" if !modifiers.shift && row < last_row => Some(Cell { row: row + 1, col: 0 }),
                "tab" => Some(selection.head),
                "escape" => {
                    self.table.selection = None;
                    cx.notify();
                    None
                }
                "enter" => {
                    if let Some(Value::Bool(value)) = self.cell_value(selection.head) {
                        self.write_cell(selection.head, Some(PropertyValue::Checkbox(!value)), cx);
                    } else {
                        self.start_edit(selection.head, window, cx);
                    }
                    None
                }
                "backspace" => {
                    for row in selection.rows() {
                        for col in selection.columns() {
                            self.write_cell(Cell { row, col }, None, cx);
                        }
                    }
                    None
                }
                _ => return,
            };
            if let Some(next) = next {
                self.select(next, modifiers.shift && key != "tab", cx);
            }
        }
        window.prevent_default();
        cx.stop_propagation();
    }
}
