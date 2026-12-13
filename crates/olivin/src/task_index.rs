use std::{collections::BTreeMap, ops::Range};

use olivin_core::VaultPath;
use olivin_markdown::{LineKind, PropertyValue, SpanKind};
use olivin_tasks::{Dialect, TaskNote, line, notes, query::TaskItem};
use serde_json::Value;

#[derive(Default)]
pub(crate) struct Index {
    pub items: Vec<TaskItem>,
    pub notes: BTreeMap<VaultPath, TaskNote>,
    pub dialect: Dialect,
    pub filter: String,
    pub identifier: notes::Identifier,
    pub fields: notes::FieldMap,
}

pub(super) fn front(text: &str) -> Option<Range<usize>> {
    let mut lines = text.split_inclusive('\n');
    let first = lines.next()?;
    if first.trim() != "---" {
        return None;
    }
    let mut end = first.len();
    for raw in lines {
        if matches!(raw.trim(), "---" | "...") {
            return Some(first.len()..end);
        }
        end += raw.len();
    }
    None
}

pub(in crate::workspace) fn properties(text: &str) -> notes::Properties {
    olivin_markdown::properties(text)
        .into_iter()
        .map(|p| {
            let value = match p.value {
                PropertyValue::Checkbox(v) => Value::from(v),
                PropertyValue::Number(v) => Value::from(v),
                PropertyValue::List(v) => Value::from(v),
                PropertyValue::Text(v)
                | PropertyValue::Other(v)
                | PropertyValue::Date(v)
                | PropertyValue::DateTime(v) => Value::from(v),
            };
            (p.key, value)
        })
        .collect()
}

impl Index {
    pub fn add(&mut self, path: &VaultPath, text: &str) {
        if let Some(yaml) = front(text).and_then(|r| text.get(r))
            && self.identifier.matches(yaml) == Ok(true)
        {
            let mut task = notes::read(yaml, &self.fields);
            if task.title.is_empty() {
                task.title = path.stem().to_owned();
            }
            self.notes.insert(path.clone(), task);
        }
        let syntax = olivin_markdown::syntax(text);
        let mut heading = None;
        let mut parents = Vec::new();
        let mut props = None;
        for (number, row) in syntax.lines.iter().enumerate() {
            let Some(raw) = text.get(row.range.clone()) else { continue };
            if matches!(row.kind, LineKind::Heading(_)) {
                heading = Some(raw.trim_matches('#').trim().to_owned());
                parents.clear();
            }
            if row.kind != LineKind::Text
                || syntax
                    .spans
                    .get(row.spans.clone())
                    .is_some_and(|spans| spans.iter().any(|s| s.kind == SpanKind::Comment))
            {
                continue;
            }
            let indent = raw.len() - raw.trim_start().len();
            while parents.last().is_some_and(|&(width, _)| width >= indent) {
                parents.pop();
            }
            let Some(task) = line::parse(raw, self.dialect, &self.filter) else { continue };
            let mut item = TaskItem::new(task, path.clone(), number);
            item.markdown = raw.to_owned();
            item.continuation = syntax
                .lines
                .iter()
                .skip(number + 1)
                .map_while(|row| text.get(row.range.clone()))
                .take_while(|next| {
                    !next.trim().is_empty()
                        && next.len() - next.trim_start().len() > indent
                        && line::parse(next, self.dialect, "").is_none()
                })
                .map(str::to_owned)
                .collect();
            item.heading.clone_from(&heading);
            item.parent = parents.last().map(|&(_, line)| line);
            item.properties = props.get_or_insert_with(|| properties(text)).clone();
            parents.push((indent, number));
            self.items.push(item);
        }
    }
}

#[cfg(test)]
#[test]
fn continuation_stops_at_tasks_and_outdents() {
    let mut index = Index::default();
    index.add(
        &VaultPath::new("A.md").unwrap(),
        "- [ ] work\n  details\n  - example\n  - [ ] child\n    child details\n  outdent",
    );
    assert_eq!(index.items[0].continuation, ["  details", "  - example"]);
    assert_eq!(index.items[1].continuation, ["    child details"]);
}
