//! Markdown interchange for Kanban notes. Only top-level blocks belong to the board;
//! inside a card we need the original Markdown, not rendered text.

use std::fmt::{self, Write};
use std::ops::Range;

use pulldown_cmark::{Event, Parser, Tag};
use serde_json::{Map, Value};

use crate::{Board, BoardFormat, Card, Lane};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Indent {
    Tab,
    Spaces,
}

#[derive(Debug, PartialEq, Eq)]
pub struct ParseError {
    pub line: usize,
    pub message: String,
}

impl fmt::Display for ParseError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Line {}: {}", self.line, self.message)
    }
}

impl std::error::Error for ParseError {}

const MARKER: &str = "kanban-plugin";
const FOOTER: &str = "%% kanban:settings";
type Object = Map<String, Value>;

pub fn new_board() -> String {
    "---\n\nkanban-plugin: board\n\n---\n\n".into()
}

fn header(text: &str) -> Result<(&str, Object, &str), ParseError> {
    let Some((_, rest)) = text.split_once('\n').filter(|(line, _)| line.trim_end() == "---") else {
        return Err(ParseError { line: 1, message: "Expected YAML front matter".into() });
    };
    let (yaml, tail) = rest
        .split_once("\n---")
        .filter(|_| !rest.starts_with("---"))
        .ok_or_else(|| ParseError { line: text.lines().count(), message: "Unclosed front matter".into() })?;
    let properties = serde_yaml_ng::from_str(yaml).map_err(|error| ParseError {
        line: error.location().map_or(2, |loc| loc.line() + 1),
        message: error.to_string(),
    })?;
    Ok((yaml, properties, tail.split_once('\n').map_or("", |(_, body)| body)))
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null | Value::Bool(false) => false,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => !s.is_empty(),
        _ => true,
    }
}

pub fn is_board(text: &str) -> bool {
    text.contains(MARKER) && header(text.trim()).is_ok_and(|(_, yaml, _)| yaml.get(MARKER).is_some_and(truthy))
}

fn format(marker: &Value) -> BoardFormat {
    match marker.as_str() {
        Some("table") => BoardFormat::Table,
        Some("list") => BoardFormat::List,
        _ => BoardFormat::Board,
    }
}

// Only these top-level YAML properties migrate to the settings object.
const SETTINGS: &[&str] = &[
    "show-checkboxes",
    "new-line-trigger",
    "new-card-insertion-method",
    "hide-card-count",
    "lane-width",
    "full-list-lane-width",
    "list-collapse",
    "table-sizing",
    "max-archive-size",
    "archive-with-date",
    "append-archive-date",
    "archive-date-separator",
    "archive-date-format",
    "new-note-folder",
    "new-note-template",
    "move-tags",
    "tag-action",
    "tag-sort",
    "tag-colors",
    "date-trigger",
    "time-trigger",
    "date-format",
    "time-format",
    "date-display-format",
    "date-time-display-format",
    "move-dates",
    "show-relative-date",
    "link-date-to-daily-note",
    "date-picker-week-start",
    "date-colors",
    "inline-metadata-position",
    "move-task-metadata",
    "metadata-keys",
    "show-add-list",
    "show-archive-all",
    "show-view-as-markdown",
    "show-board-settings",
    "show-search",
    "show-set-view",
];

fn footer(body: &str, first_line: usize) -> Result<(&str, Object), ParseError> {
    let tail = body.trim_end_matches(['%', '\n']);
    let fenced = tail
        .strip_suffix("```")
        .and_then(|s| s.rsplit_once("\n```").or_else(|| s.strip_prefix("```").map(|json| ("", json))));
    let Some((before, json)) = fenced else {
        if let Some((prefix, _)) =
            body.split_once(FOOTER).filter(|(prefix, _)| prefix.is_empty() || prefix.ends_with('\n'))
        {
            return Err(ParseError {
                line: first_line + prefix.matches('\n').count(),
                message: "Incomplete settings footer".into(),
            });
        }
        return Ok((body, Object::new()));
    };
    let settings = serde_json::from_str(json).map_err(|error| ParseError {
        line: first_line + before.matches('\n').count() + error.line(),
        message: error.to_string(),
    })?;
    let content = match before.rsplit_once('\n') {
        Some((content, label)) if label.trim_start().starts_with("%%") => content,
        _ if before.starts_with("%%") && !before.contains('\n') => "",
        _ => before,
    };
    Ok((content, settings))
}

pub fn parse(text: &str) -> Result<Board, ParseError> {
    let text = text.trim().replace("\r\n", "\n");
    let (raw, mut yaml, body) = header(&text)?;
    let marker = yaml
        .get_mut(MARKER)
        .filter(|v| truthy(v))
        .ok_or_else(|| ParseError { line: 2, message: "Missing or inactive kanban-plugin marker".into() })?;
    let mut changed = marker == "basic";
    if changed {
        *marker = "board".into();
    }
    let (body, mut settings) = footer(body, raw.matches('\n').count() + 4)?;
    let format = format(marker);
    settings.insert(MARKER.into(), marker.clone());
    for &key in SETTINGS {
        if let Some(value) = yaml.shift_remove(key) {
            changed = true;
            settings.insert(key.into(), value);
        }
    }
    let front_matter = if changed {
        serde_yaml_ng::to_string(&yaml).map_err(|error| ParseError { line: 2, message: error.to_string() })?
    } else {
        raw.to_owned()
    };
    let mut board =
        Board { front_matter: front_matter.trim_matches('\n').into(), format, settings, ..Board::default() };
    read_blocks(body, &mut board);
    Ok(board)
}

fn block_id(line: &str) -> (&str, Option<String>) {
    if let Some((text, id)) = line.rsplit_once('^')
        && text.ends_with(char::is_whitespace)
        && !id.is_empty()
        && id.bytes().all(|c| c.is_ascii_alphanumeric() || c == b'-')
    {
        return (text.trim_end(), Some(id.into()));
    }
    (line, None)
}

fn lane(heading: &str) -> Lane {
    let heading = heading.trim();
    let title = if heading.starts_with('#') && heading.trim_start_matches('#').starts_with(char::is_whitespace) {
        let title = heading.trim_start_matches('#');
        let bare = title.trim_end_matches('#');
        if bare.ends_with(char::is_whitespace) { bare } else { title }
    } else if let Some((text, _)) = heading.rsplit_once('\n') {
        text
    } else {
        heading.trim_matches('#')
    };
    let (mut title, block_id) = block_id(title.trim());
    let mut wip_limit = None;
    if let Some((name, digits)) = title.strip_suffix(')').and_then(|s| s.rsplit_once('('))
        && digits.bytes().all(|c| c.is_ascii_digit())
        && let Ok(count) = digits.parse::<u32>()
    {
        title = name.trim_end();
        wip_limit = (count > 0).then_some(count);
    }
    Lane { title: title.replace("<br>", "\n"), wip_limit, block_id, ..Lane::default() }
}

fn card(item: &str) -> Card {
    let item = item.trim().split_once(char::is_whitespace).map_or("", |(_, s)| s.trim_start());
    let (status, text) = if let Some((mark, rest)) = item.strip_prefix('[').and_then(|s| s.split_once(']'))
        && let Some(ch) = mark.chars().next()
        && mark.len() == ch.len_utf8()
        && ch != '\n'
        && (rest.is_empty() || rest.starts_with(char::is_whitespace))
    {
        (if ch == '\t' { ' ' } else { ch }, rest.trim())
    } else {
        (' ', item)
    };
    let text = text.replace("<br>", "\n");
    let mut lines = text.lines();
    let (first, block_id) = block_id(lines.next().unwrap_or_default());
    let mut text = first.to_owned();
    for line in lines {
        text.push('\n');
        text.push_str(line.strip_prefix('\t').or_else(|| line.strip_prefix("    ")).unwrap_or(line));
    }
    Card { text, status, block_id }
}

fn complete(paragraph: &str) -> bool {
    let mut plain = String::new();
    for event in Parser::new(paragraph) {
        match event {
            Event::Text(s) | Event::Code(s) => plain.push_str(&s),
            Event::SoftBreak | Event::HardBreak => plain.push('\n'),
            _ => {}
        }
    }
    plain == "Complete"
}

fn keep(board: &mut Board, body: &str, range: Range<usize>) {
    let extra = body.get(range).unwrap_or_default().trim_matches('\n');
    if !extra.trim().is_empty() {
        board.kept.push((board.lanes.len().checked_sub(1), extra.into()));
    }
}

fn read_blocks(body: &str, board: &mut Board) {
    let mut cursor = 0;
    let mut rule = None;
    let mut awaiting_list = false;
    let mut archive = None;
    let mut events = Parser::new(body).into_offset_iter().peekable();
    while let Some((event, range)) = events.next() {
        let raw = body.get(range.clone()).unwrap_or_default();
        let previous_rule = rule.take();
        match event {
            Event::Rule => rule = Some(range.start),
            Event::Start(Tag::Heading { .. }) => {
                let lane = lane(raw);
                archive = previous_rule.filter(|_| lane.title == "Archive").map(|start| {
                    keep(board, body, cursor..start);
                    cursor = start;
                    board.kept.len()
                });
                keep(board, body, cursor..range.start);
                cursor = range.end;
                board.lanes.push(lane);
                awaiting_list = true;
            }
            Event::Start(Tag::Paragraph) if awaiting_list && complete(raw) => {
                keep(board, body, cursor..range.start);
                cursor = range.end;
                if let Some(lane) = board.lanes.last_mut() {
                    lane.complete = true;
                }
            }
            Event::Start(Tag::List(_)) if awaiting_list => {
                keep(board, body, cursor..range.start);
                cursor = range.end;
                awaiting_list = false;
                let mut cards = Vec::new();
                let mut end = 0;
                while events.peek().is_some_and(|(_, r)| r.start < range.end) {
                    if let Some((Event::Start(Tag::Item), item)) = events.next()
                        && item.start >= end
                    {
                        end = item.end;
                        cards.push(card(body.get(item).unwrap_or_default()));
                    }
                }
                if let Some(rule_index) = archive.take() {
                    board.lanes.pop();
                    board.archive.extend(cards);
                    // Only now is the preceding thematic break part of the archive.
                    if let Some((rule, rest)) = board.kept.get_mut(rule_index..).and_then(|s| s.split_first_mut()) {
                        rule.1.clear();
                        for (after, _) in rest {
                            *after = board.lanes.len().checked_sub(1);
                        }
                    }
                    board.kept.retain(|(_, text)| !text.is_empty());
                } else if let Some(lane) = board.lanes.last_mut() {
                    lane.cards = cards;
                }
            }
            _ => {}
        }
        // Start ranges span their entire block, including all nested events.
        while events.peek().is_some_and(|(_, r)| r.start < range.end) {
            events.next();
        }
    }
    keep(board, body, cursor..body.len());
    // Prose before and after the same list becomes one block on save.
    board.kept.dedup_by(|next, previous| {
        if next.0 != previous.0 {
            return false;
        }
        previous.1.push_str("\n\n");
        previous.1.push_str(&next.1);
        true
    });
}

fn write_id(out: &mut String, id: &Option<String>) {
    if let Some(id) = id {
        out.push_str(" ^");
        out.push_str(id);
    }
}

fn write_cards(out: &mut String, cards: &[Card], indent: Indent) {
    for (index, card) in cards.iter().enumerate() {
        if index != 0 {
            out.push('\n');
        }
        let mut lines = card.text.trim().split('\n');
        let _ = write!(out, "- [{}] {}", card.status, lines.next().unwrap_or_default());
        write_id(out, &card.block_id);
        for line in lines {
            out.push_str(match indent {
                Indent::Tab => "\n\t",
                Indent::Spaces => "\n    ",
            });
            out.push_str(line);
        }
    }
}

fn write_kept(out: &mut String, board: &Board, index: Option<usize>) {
    for (after, text) in &board.kept {
        if after.filter(|i| *i < board.lanes.len()) == index {
            out.push_str(text);
            out.push_str("\n\n");
        }
    }
}

/// Write canonical Markdown. Kept prose between a heading and its list follows
/// that lane's cards, since the model anchors extra blocks to lanes, not cards.
pub fn write(board: &Board, indent: Indent) -> String {
    let mut settings = board.settings.clone();
    let mut front = board.front_matter.clone();
    let yaml = serde_yaml_ng::from_str::<Object>(&front);
    let marker = match board.format {
        BoardFormat::Board => "board",
        BoardFormat::List => "list",
        BoardFormat::Table => "table",
    };
    if let Some(value) =
        yaml.as_ref().ok().and_then(|map| map.get(MARKER)).filter(|v| truthy(v) && format(v) == board.format)
    {
        settings.insert(MARKER.into(), value.clone());
    } else {
        settings.insert(MARKER.into(), marker.into());
        if let Ok(mut yaml) = yaml {
            yaml.insert(MARKER.into(), marker.into());
            if let Ok(changed) = serde_yaml_ng::to_string(&yaml) {
                front = changed;
            }
        } else {
            let _ = write!(front, "\n{MARKER}: {marker}");
        }
    }
    let mut out = format!("---\n\n{}\n\n---\n\n", front.trim_matches('\n'));
    write_kept(&mut out, board, None);
    for (index, lane) in board.lanes.iter().enumerate() {
        out.push_str("## ");
        out.push_str(&lane.title.trim().replace('\n', "<br>"));
        if let Some(limit) = lane.wip_limit.filter(|n| *n > 0) {
            let _ = write!(out, " ({limit})");
        }
        write_id(&mut out, &lane.block_id);
        out.push_str("\n\n");
        if lane.complete {
            out.push_str("**Complete**\n");
        }
        write_cards(&mut out, &lane.cards, indent);
        if !lane.cards.is_empty() {
            out.push('\n');
        }
        out.push_str("\n\n");
        write_kept(&mut out, board, Some(index));
    }
    if !board.archive.is_empty() {
        out.push_str("***\n\n## Archive\n\n");
        write_cards(&mut out, &board.archive, indent);
    }
    let _ = write!(out, "\n\n{FOOTER}\n```\n{}\n```\n%%", Value::Object(settings));
    out
}
