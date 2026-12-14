//! Derived card data. Ranges always cover the complete token in `Card::text`, in bytes.

use std::collections::BTreeMap;
use std::ops::Range;

use olivin_core::Link;
use olivin_markdown::{LineKind, SpanKind};
use serde_json::{Map, Value};

use crate::{Board, Card};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token {
    /// Inside the delimiters, still in the board's storage format.
    pub text: String,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub key: String,
    pub value: String,
    pub range: Range<usize>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct CardFacts {
    pub title: String,
    /// In source order, without `#`.
    pub tags: Vec<String>,
    /// Internal candidates in source order. The last one supplies linked metadata.
    pub links: Vec<Link>,
    pub date: Option<Token>,
    pub time: Option<Token>,
    pub inline: Vec<Field>,
    pub tasks: Vec<Field>,
    /// Recompute from the current page snapshot when its metadata changes.
    pub linked: Vec<LinkedField>,
    /// The caller can supply localized date and time text for display and search.
    pub display_date_time: Option<String>,
}

impl CardFacts {
    pub fn priority(&self) -> Option<&str> {
        self.tasks.iter().find(|f| f.key == "priority").map(|f| f.value.trim_end_matches('\u{fe0f}'))
    }
}

pub fn facts(card: &Card, date_trigger: &str, time_trigger: &str) -> CardFacts {
    let text = &card.text;
    let note = olivin_markdown::parse(text);
    let syntax = olivin_markdown::syntax(text);
    let mut result = CardFacts { tags: note.tags, links: note.links, ..CardFacts::default() };
    let mut hidden = Vec::new();
    let mut protected = Vec::new();
    for span in syntax.spans {
        if matches!(span.kind, SpanKind::Markup | SpanKind::Comment | SpanKind::Html) {
            hidden.push(span.range.clone());
        }
        if matches!(
            span.kind,
            SpanKind::Code
                | SpanKind::Comment
                | SpanKind::Link { .. }
                | SpanKind::Image { .. }
                | SpanKind::Math
                | SpanKind::Html
        ) {
            protected.push(span.range);
        }
    }
    hidden.sort_by_key(|r| r.start);
    let mut from = 0;
    for range in hidden {
        result.title.push_str(text.get(from..range.start).unwrap_or_default());
        from = from.max(range.end);
    }
    result.title.push_str(text.get(from..).unwrap_or_default());

    protected.sort_by_key(|r| r.start);
    let mut protected = protected.into_iter().peekable();
    let mut consumed = 0;
    for line in syntax.lines {
        if matches!(line.kind, LineKind::Code | LineKind::Fence | LineKind::Math | LineKind::Html) {
            continue;
        }
        let Some(source) = text.get(line.range.clone()) else { continue };
        for (i, ch) in source.char_indices() {
            let start = line.range.start + i;
            if start < consumed {
                continue;
            }
            while protected.peek().is_some_and(|r| r.end <= start) {
                protected.next();
            }
            if protected.peek().is_some_and(|r| r.contains(&start)) {
                continue;
            }
            let Some(rest) = source.get(i..) else { continue };
            if source.get(..i).and_then(|s| s.chars().next_back()).is_none_or(char::is_whitespace) {
                if let Some(time) = token(rest, start, time_trigger, false) {
                    consumed = time.range.end;
                    result.time = Some(time);
                    continue;
                }
                if let Some(date) = token(rest, start, date_trigger, true) {
                    consumed = date.range.end;
                    result.date = Some(date);
                    continue;
                }
            }
            if matches!(ch, '[' | '(')
                && let Some(field) = inline_field(rest, start, ch)
            {
                consumed = field.range.end;
                result.inline.push(field);
            } else if line.range.start == 0
                && let Some(field) = task_field(rest, start, ch, date_trigger, time_trigger)
            {
                consumed = field.range.end;
                result.tasks.push(field);
            }
        }
    }
    result
}

fn token(rest: &str, start: usize, trigger: &str, date: bool) -> Option<Token> {
    if trigger.is_empty() {
        return None;
    }
    let body = rest.strip_prefix(trigger)?;
    let (open, close) = if date && body.starts_with("[[") { ("[[", "]]") } else { ("{", "}") };
    let (value, tail) = body.strip_prefix(open)?.split_once(close)?;
    if value.trim().is_empty() || value.contains(open) {
        return None;
    }
    Some(Token { text: value.into(), range: start..start + rest.len() - tail.len() })
}

fn inline_field(rest: &str, start: usize, open: char) -> Option<Field> {
    let close = if open == '[' { ']' } else { ')' };
    let body = rest.strip_prefix(open)?;
    let key_end = body.find([':', '[', ']', '(', ')'])?;
    let key = body.get(..key_end)?.trim();
    if key.is_empty() {
        return None;
    }
    let value = body.get(key_end..)?.strip_prefix("::")?;
    // Values can themselves contain wikilinks and Markdown links.
    let mut depth = 0;
    for (i, ch) in value.char_indices() {
        if ch == open {
            depth += 1;
        }
        if ch == close {
            if depth == 0 {
                return Some(Field {
                    key: key.into(),
                    value: value.get(..i)?.trim().into(),
                    range: start..start + rest.len() - value.len() + i + 1,
                });
            }
            depth -= 1;
        }
    }
    None
}

fn task_key(ch: char) -> Option<&'static str> {
    Some(match ch {
        '🔺' | '⏫' | '🔼' | '🔽' | '⏬' => "priority",
        '🛫' => "start",
        '➕' => "created",
        '⏳' | '⌛' => "scheduled",
        '📅' | '📆' | '🗓' => "due",
        '✅' => "done",
        '❌' => "cancelled",
        '🔁' => "repeat",
        '⛔' => "dependsOn",
        '🆔' => "id",
        _ => return None,
    })
}

fn task_field(rest: &str, start: usize, ch: char, date_trigger: &str, time_trigger: &str) -> Option<Field> {
    let key = task_key(ch)?;
    let after = rest.strip_prefix(ch)?.trim_start_matches('\u{fe0f}');
    let text = after.trim_start();
    let value = match key {
        "priority" => rest.get(..rest.len() - after.len())?,
        "repeat" => {
            let mut rule = text;
            for marker in [format!("{time_trigger}{{"), format!("{date_trigger}{{"), format!("{date_trigger}[[")] {
                if let Some((before, _)) = rule.split_once(&marker) {
                    rule = before;
                }
            }
            rule.split(|c| task_key(c).is_some() || matches!(c, '#' | '[' | '(')).next()?.trim_end()
        }
        "id" | "dependsOn" => {
            let mut end = 0;
            let mut remaining = text;
            loop {
                let size = remaining
                    .find(|c: char| !c.is_ascii_alphanumeric() && !matches!(c, '-' | '_'))
                    .unwrap_or(remaining.len());
                if size == 0 {
                    break;
                }
                end = text.len() - remaining.len() + size;
                let Some(next) = text.get(end..)?.trim_start().strip_prefix(',') else { break };
                if key == "id" {
                    break;
                }
                remaining = next.trim_start();
            }
            text.get(..end)?
        }
        _ => {
            let date = text.get(..10)?;
            if !date.bytes().enumerate().all(|(i, b)| if matches!(i, 4 | 7) { b == b'-' } else { b.is_ascii_digit() })
                || text.get(10..)?.starts_with(|c: char| c.is_ascii_digit())
            {
                return None;
            }
            date
        }
    };
    if value.is_empty() {
        return None;
    }
    let len = if key == "priority" { value.len() } else { rest.len() - text.len() + value.len() };
    Some(Field { key: key.into(), value: value.into(), range: start..start + len })
}

/// The host supplies fresh metadata, not a path or a handle to an index.
#[derive(Clone, Debug, Default)]
pub struct LinkedPage {
    pub yaml: Map<String, Value>,
    pub dataview: Map<String, Value>,
    pub tags: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinkedField {
    pub key: String,
    pub label: String,
    pub hide_label: bool,
    pub markdown: bool,
    pub value: String,
}

impl LinkedPage {
    /// Call in configured order. Date strings keep their supplied representation.
    pub fn field(&self, key: &str, label: &str, hide_label: bool, markdown: bool) -> Option<LinkedField> {
        let mut value = [&self.yaml, &self.dataview]
            .into_iter()
            .filter_map(|map| {
                let mut parts = key.split('.');
                let v = map.get(key).or_else(|| {
                    let root = map.get(parts.next()?)?;
                    parts.try_fold(root, |v, part| v.get(part))
                })?;
                Some(metadata_text(v))
            })
            .find(|v| !v.is_empty())
            .unwrap_or_default();
        if key == "tags" {
            let mut tags: Vec<_> = value
                .split(',')
                .chain(self.tags.iter().map(String::as_str))
                .map(|s| s.trim().trim_start_matches('#'))
                .filter(|s| !s.is_empty())
                .collect();
            tags.sort_unstable();
            tags.dedup();
            value = tags.join(", ");
        }
        (!value.is_empty()).then(|| LinkedField {
            key: key.into(),
            label: if label.is_empty() { key.into() } else { label.into() },
            hide_label,
            markdown,
            value,
        })
    }
}

fn metadata_text(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(s) => s.trim().into(),
        Value::Array(values) => {
            values.iter().map(metadata_text).filter(|s| !s.is_empty()).collect::<Vec<_>>().join(", ")
        }
        Value::Object(obj) if obj.is_empty() => String::new(),
        Value::Object(obj) => {
            let Some(path) = obj.get("path").and_then(Value::as_str) else { return value.to_string() };
            let embed = if obj.get("embed").and_then(Value::as_bool) == Some(true) { "!" } else { "" };
            let mut link = format!("{embed}[[{path}");
            for (key, separator) in [("subpath", '#'), ("display", '|')] {
                if let Some(s) = obj.get(key).and_then(Value::as_str).filter(|s| !s.is_empty()) {
                    link.push(separator);
                    link.push_str(s);
                }
            }
            format!("{link}]]")
        }
        _ => value.to_string(),
    }
}

pub fn matches(card: &Card, facts: &CardFacts, query: &str) -> bool {
    let query = query.trim().to_lowercase();
    let hit = |s: &str| s.to_lowercase().contains(&query);
    query.is_empty()
        || hit(&facts.title)
        || hit(&card.text)
        || facts.links.iter().any(|link| hit(&link.target))
        || facts.linked.iter().any(|field| hit(&field.key) || hit(&field.label) || hit(&field.value))
        || facts.display_date_time.as_deref().is_some_and(hit)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Table {
    /// Ordered (column id, display label) pairs.
    pub columns: Vec<(String, String)>,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    pub lane: usize,
    pub index: usize,
    /// Keyed by column id; missing cells are blank.
    pub cells: BTreeMap<String, String>,
}

/// The caller supplies facts with the board's triggers and any linked fields resolved.
pub fn table(board: &Board, mut project: impl FnMut(usize, usize, &Card) -> CardFacts) -> Table {
    let mut table =
        Table { columns: vec![("card".into(), "Card".into()), ("lane".into(), "List".into())], rows: Vec::new() };
    let mut metadata = Vec::new();
    let mut has_date = false;
    let mut has_tags = false;
    for (lane, list) in board.lanes.iter().enumerate() {
        for (index, card) in list.cards.iter().enumerate() {
            let f = project(lane, index, card);
            let mut cells = BTreeMap::from([("card".into(), f.title), ("lane".into(), list.title.clone())]);
            if let Some(date) = f.date {
                has_date = true;
                cells.insert(
                    "date".into(),
                    f.display_date_time.unwrap_or_else(|| match f.time {
                        Some(time) => format!("{} {}", date.text, time.text),
                        None => date.text,
                    }),
                );
            }
            if !f.tags.is_empty() {
                has_tags = true;
                cells.insert("card-tags".into(), f.tags.join(", "));
            }
            for (key, label, value) in f
                .inline
                .into_iter()
                .chain(f.tasks)
                .map(|field| (field.key, None, field.value))
                .chain(f.linked.into_iter().map(|field| (field.key, Some(field.label), field.value)))
            {
                if matches!(key.as_str(), "card" | "lane" | "date" | "card-tags") {
                    continue;
                }
                if let Some((_, name)) = metadata.iter_mut().find(|(id, _)| id == &key) {
                    if let Some(label) = label {
                        *name = label;
                    }
                } else {
                    metadata.push((key.clone(), label.unwrap_or_else(|| key.clone())));
                }
                cells.insert(key, value);
            }
            table.rows.push(Row { lane, index, cells });
        }
    }
    if has_date {
        table.columns.push(("date".into(), "Date".into()));
    }
    if has_tags {
        table.columns.push(("card-tags".into(), "Tags".into()));
    }
    table.columns.extend(metadata);
    table
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Lane;
    use serde_json::json;

    fn card(text: &str) -> Card {
        Card { text: text.into(), ..Card::default() }
    }
    fn project(text: &str) -> CardFacts {
        facts(&card(text), "@", "@@")
    }

    #[test]
    fn hashtags_and_internal_link_candidates_follow_markdown_order() {
        let f = project(
            "#team/Été #team/Été `#ignore` [[Lab#Section|Alias]] ![[Art]] [A](a%20b.md) ![alt](c%20d.png) [outside](https://example.org)",
        );
        assert_eq!(f.tags, ["team/Été"]);
        assert_eq!(
            f.links.iter().map(|l| (l.target.as_str(), l.embed)).collect::<Vec<_>>(),
            [("Lab", false), ("Art", true), ("a b.md", false), ("c d.png", true)]
        );
        assert_eq!(f.links.first().unwrap().alias.as_deref(), Some("Alias"));
    }

    #[test]
    fn metadata_lists_skip_null_without_hiding_false_or_zero() {
        assert_eq!(metadata_text(&serde_json::json!([null, false, 0])), "false, 0");
    }

    #[test]
    fn linked_fields_prefer_literal_yaml_then_nested_then_fallback() {
        let page = LinkedPage {
            yaml: Map::from_iter([
                ("owner.name".into(), json!("Ana")),
                ("owner".into(), json!({"name":"Jan","since":"2026-03-16"})),
                ("ref".into(), json!(" ")),
            ]),
            dataview: Map::from_iter([
                ("owner.name".into(), json!("Chris")),
                ("ref".into(), json!([{"path":"Team", "embed":true, "display":"People"}, "[[Lab]]"])),
            ]),
            ..LinkedPage::default()
        };
        let field = page.field("owner.name", "Lead", true, true).unwrap();
        assert_eq!(field.label, "Lead");
        assert!(field.hide_label && field.markdown);
        assert_eq!(field.value, "Ana");
        assert_eq!(page.field("owner.since", "", false, false).unwrap().value, "2026-03-16");
        assert_eq!(page.field("ref", "", false, true).unwrap().value, "![[Team|People]], [[Lab]]");
        assert!(page.field("missing", "", false, false).is_none());
    }

    #[test]
    fn refreshed_page_merges_sorts_and_deduplicates_tags() {
        let mut page = LinkedPage { tags: vec!["b".into(), "a".into()], ..LinkedPage::default() };
        let tags = |page: &LinkedPage| page.field("tags", "", false, false).unwrap().value;
        assert_eq!(tags(&page), "a, b");
        page.yaml.insert("tags".into(), json!(["#a", "c"]));
        assert_eq!(tags(&page), "a, b, c");
    }

    #[test]
    fn inline_fields_keep_nested_links_and_source_ranges() {
        let text = "📌 [owner:: [[Ada]]] `(skip:: no)`\n(cost eur:: 2) [unfinished:: ";
        let f = project(text);
        assert_eq!(
            f.inline
                .iter()
                .map(|v| (v.key.as_str(), v.value.as_str(), text.get(v.range.clone()).unwrap()))
                .collect::<Vec<_>>(),
            [("owner", "[[Ada]]", "[owner:: [[Ada]]]"), ("cost eur", "2", "(cost eur:: 2)")]
        );
    }

    #[test]
    fn task_symbols_accept_variants_and_only_first_line() {
        for (symbol, key) in [
            ("🛫", "start"),
            ("➕", "created"),
            ("⏳", "scheduled"),
            ("⌛", "scheduled"),
            ("📅", "due"),
            ("📆", "due"),
            ("🗓️", "due"),
            ("✅", "done"),
            ("❌", "cancelled"),
        ] {
            let text = format!("Test {symbol} 2026-03-16\n🆔 hidden");
            let f = project(&text);
            assert_eq!(
                f.tasks,
                [Field { key: key.into(), value: "2026-03-16".into(), range: 5..text.find('\n').unwrap() }]
            );
            assert!(f.date.is_none());
        }
        for priority in ["🔺", "⏫", "🔼", "🔽", "⏬"] {
            let f = project(priority);
            assert_eq!(f.tasks, [Field { key: "priority".into(), value: priority.into(), range: 0..priority.len() }]);
        }
        assert!(project("📅 not-date ✅ 2026-1-2 `🔺`").tasks.is_empty());
    }

    #[test]
    fn repeat_dependencies_and_id_are_separate_tasks_fields() {
        let f = project("🔁 every week on Friday @{today} ⛔ abc, def 🆔 xyz #team");
        assert_eq!(f.date.unwrap().text, "today");
        assert_eq!(
            f.tasks.iter().map(|v| (v.key.as_str(), v.value.as_str())).collect::<Vec<_>>(),
            [("repeat", "every week on Friday"), ("dependsOn", "abc, def"), ("id", "xyz")]
        );
    }

    #[test]
    fn incomplete_tokens_and_disabled_triggers_are_not_fields() {
        assert!(facts(&card("{today}"), "", "").date.is_none());
        assert!(project("@{ } @{a{b}").date.is_none());
        assert!(project("🆔 ").tasks.is_empty());
        assert_eq!(project("🆔 abc more").tasks[0].value, "abc");
    }

    #[test]
    fn table_reserves_builtin_columns_and_keeps_dates_without_times() {
        let board = Board {
            lanes: vec![Lane { title: "Now".into(), cards: vec![card("@{today} [lane:: other]")], ..Lane::default() }],
            ..Board::default()
        };
        let t = table(&board, |_, _, card| facts(card, "@", "@@"));
        assert_eq!(t.rows[0].cells["date"], "today");
        assert_eq!(t.rows[0].cells["lane"], "Now");
    }

    #[test]
    fn last_date_and_time_have_editable_byte_ranges() {
        let text = "@{first} @@{01:00} 🐈 @[[16 March 2026]] @@{2:45 PM}";
        let f = project(text);
        let date = f.date.unwrap();
        let time = f.time.unwrap();
        assert_eq!(date.text, "16 March 2026");
        assert_eq!(time.text, "2:45 PM");
        assert_eq!(text.get(date.range), Some("@[[16 March 2026]]"));
        assert_eq!(text.get(time.range), Some("@@{2:45 PM}"));
    }

    #[test]
    fn triggers_are_literal_and_require_boundaries_outside_code() {
        let f = facts(&card("📌{tomorrow} abc📌{ignored} `📌{no}`\n.*{11:10} @@{wrong}"), "📌", ".*");
        assert_eq!(f.date.unwrap().text, "tomorrow");
        assert_eq!(f.time.unwrap().text, "11:10");
        let f = project("x@{no} @{unclosed\n```\n@{code} [k:: v]\n```");
        assert!(f.date.is_none() && f.inline.is_empty());
        assert_eq!(project("@@{11:00}").time.unwrap().text, "11:00");
    }

    #[test]
    fn search_trims_and_matches_plain_text_links_code_and_enrichment() {
        let card = card("**Étude** of [[Work|Birds]] ![Heron](a%20b.png) `CODE` #team");
        let mut f = facts(&card, "@", "@@");
        f.display_date_time = Some("Monday at Noon".into());
        f.linked.push(LinkedField {
            key: "lead".into(),
            label: "Owner".into(),
            value: "Alice".into(),
            hide_label: false,
            markdown: false,
        });
        for query in
            [" ", "  ÉTUDE of Birds ", "work", "a b.png", "heron", "code", "#TEAM", "Lead", "owner", "alice", "at noon"]
        {
            assert!(matches(&card, &f, query), "{query}: {}", f.title);
        }
        assert!(!matches(&card, &f, "owl"));
    }

    #[test]
    fn table_flattens_only_active_cards_and_discovers_columns() {
        let board = Board {
            lanes: vec![
                Lane { title: "Backlog".into(), cards: vec![card("[cost:: 1]")], ..Lane::default() },
                Lane {
                    title: "Done".into(), cards: vec![card("#blue @{today} @@{12:30} 🆔 abc")], ..Lane::default()
                },
            ],
            archive: vec![card("[archived:: yes]")],
            ..Board::default()
        };
        let t = table(&board, |_, _, card| {
            let mut f = facts(card, "@", "@@");
            f.linked.push(LinkedField {
                key: "lead".into(),
                label: "Owner".into(),
                value: "Ada".into(),
                hide_label: true,
                markdown: false,
            });
            f
        });
        assert_eq!(
            t.columns.iter().map(|(k, v)| (k.as_str(), v.as_str())).collect::<Vec<_>>(),
            [
                ("card", "Card"),
                ("lane", "List"),
                ("date", "Date"),
                ("card-tags", "Tags"),
                ("cost", "cost"),
                ("lead", "Owner"),
                ("id", "id")
            ]
        );
        assert_eq!(t.rows.len(), 2);
        let row = t.rows.last().unwrap();
        assert_eq!((row.lane, row.index), (1, 0));
        assert_eq!(row.cells["lane"], "Done");
        assert_eq!(row.cells["date"], "today 12:30");
        assert_eq!(row.cells["lead"], "Ada");
        assert_eq!(table(&Board::default(), |_, _, _| CardFacts::default()).columns.len(), 2);
    }
}
