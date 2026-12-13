//! In-memory board edits. Indices are zero-based; move destinations are final positions.

use std::collections::HashSet;
use std::fmt;

use pulldown_cmark::{Event, Options, Parser};
use serde_json::Value;

use crate::{Board, Card, Lane};

pub type Address = (usize, usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Side {
    Before,
    After,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OpError {
    Lane(usize),
    Card(Address),
    NotTask(usize),
    NoBlockIds,
}

impl fmt::Display for OpError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Lane(i) => write!(f, "Invalid lane position {i}"),
            Self::Card((i, j)) => write!(f, "Invalid card position {j} in lane {i}"),
            Self::NotTask(line) => write!(f, "No task on line {line}"),
            Self::NoBlockIds => f.write_str("No six-character block IDs left"),
        }
    }
}

impl std::error::Error for OpError {}

fn lane_mut(board: &mut Board, i: usize) -> Result<&mut Lane, OpError> {
    board.lanes.get_mut(i).ok_or(OpError::Lane(i))
}

fn card_mut(board: &mut Board, at: Address) -> Result<&mut Card, OpError> {
    lane_mut(board, at.0)?.cards.get_mut(at.1).ok_or(OpError::Card(at))
}

const COLLAPSE: &str = "list-collapse";

pub fn collapsed(board: &Board, i: usize) -> Result<bool, OpError> {
    board.lanes.get(i).ok_or(OpError::Lane(i))?;
    Ok(board.settings.get(COLLAPSE).and_then(|v| v.get(i)).and_then(Value::as_bool).unwrap_or(false))
}

fn edit_flags(board: &mut Board, edit: impl FnOnce(&mut Vec<Value>)) {
    let value = board.settings.entry(COLLAPSE).or_insert(Value::Null);
    if !value.is_array() {
        *value = Value::Array(Vec::new());
    }
    if let Value::Array(flags) = value {
        flags.resize(board.lanes.len(), Value::Bool(false));
        edit(flags);
    }
}

pub fn set_collapsed(board: &mut Board, i: usize, value: bool) -> Result<(), OpError> {
    board.lanes.get(i).ok_or(OpError::Lane(i))?;
    edit_flags(board, |flags| {
        if let Some(flag) = flags.get_mut(i) {
            *flag = Value::Bool(value);
        }
    });
    Ok(())
}

fn put_lane(board: &mut Board, i: usize, lane: Lane, folded: bool) {
    if folded || board.settings.contains_key(COLLAPSE) {
        edit_flags(board, |flags| flags.insert(i, Value::Bool(folded)));
    }
    for (after, _) in &mut board.kept {
        if let Some(n) = after
            && *n >= i
            && *n < board.lanes.len()
        {
            *n += 1;
        }
    }
    board.lanes.insert(i, lane);
}

pub fn add_lane(board: &mut Board, title: String, complete: bool) -> usize {
    let i = board.lanes.len();
    put_lane(board, i, Lane { title, complete, ..Lane::default() }, false);
    i
}

pub fn insert_lane(board: &mut Board, i: usize, side: Side, title: String, complete: bool) -> Result<usize, OpError> {
    board.lanes.get(i).ok_or(OpError::Lane(i))?;
    let pos = i + usize::from(side == Side::After);
    put_lane(board, pos, Lane { title, complete, ..Lane::default() }, false);
    Ok(pos)
}

pub fn rename_lane(board: &mut Board, i: usize, title: String) -> Result<(), OpError> {
    lane_mut(board, i)?.title = title;
    Ok(())
}

pub fn set_complete(board: &mut Board, i: usize, complete: bool) -> Result<(), OpError> {
    lane_mut(board, i)?.complete = complete;
    Ok(())
}

pub fn set_wip(board: &mut Board, i: usize, limit: Option<u32>) -> Result<(), OpError> {
    lane_mut(board, i)?.wip_limit = limit.filter(|n| *n > 0);
    Ok(())
}

pub fn delete_lane(board: &mut Board, i: usize) -> Result<Lane, OpError> {
    board.lanes.get(i).ok_or(OpError::Lane(i))?;
    if board.settings.contains_key(COLLAPSE) {
        edit_flags(board, |flags| {
            flags.remove(i);
        });
    }
    // Unrelated Markdown stays in this note, even when its preceding lane goes away.
    for (after, _) in &mut board.kept {
        if let Some(n) = *after
            && n >= i
        {
            *after = n.checked_sub(1);
        }
    }
    Ok(board.lanes.remove(i))
}

pub fn move_lane(board: &mut Board, from: usize, to: usize) -> Result<(), OpError> {
    board.lanes.get(to).ok_or(OpError::Lane(to))?;
    board.lanes.get(from).ok_or(OpError::Lane(from))?;
    if board.settings.contains_key(COLLAPSE) {
        edit_flags(board, |flags| {
            let flag = flags.remove(from);
            flags.insert(to, flag);
        });
    }
    for (after, _) in &mut board.kept {
        if let Some(n) = after {
            if *n == from {
                *n = to;
            } else if from < *n && *n <= to {
                *n -= 1;
            } else if to <= *n && *n < from {
                *n += 1;
            }
        }
    }
    let lane = board.lanes.remove(from);
    board.lanes.insert(to, lane);
    Ok(())
}

pub fn transfer_lane(board: &mut Board, from: usize, target: &mut Board, to: usize) -> Result<(), OpError> {
    if to > target.lanes.len() {
        return Err(OpError::Lane(to));
    }
    let folded = collapsed(board, from)?;
    let lane = delete_lane(board, from)?;
    put_lane(target, to, lane, folded);
    Ok(())
}

/// The caller selects the projected key: text, parsed date, (tag priority, text), or a non-repeat field.
pub fn sort_lane<K: Ord>(
    board: &mut Board,
    i: usize,
    by: impl FnMut(&Card) -> K,
    reverse: bool,
) -> Result<(), OpError> {
    let cards = &mut lane_mut(board, i)?.cards;
    if reverse {
        let mut by = by;
        cards.sort_by_cached_key(|c| std::cmp::Reverse(by(c)));
    } else {
        cards.sort_by_cached_key(by);
    }
    Ok(())
}

fn new_card(text: String, done: bool) -> Card {
    Card { text, status: if done { 'x' } else { ' ' }, block_id: None }
}

pub fn add_card(board: &mut Board, i: usize, text: String, prepend: bool) -> Result<Address, OpError> {
    let lane = lane_mut(board, i)?;
    let pos = if prepend { 0 } else { lane.cards.len() };
    lane.cards.insert(pos, new_card(text, lane.complete));
    Ok((i, pos))
}

pub fn edit_card(board: &mut Board, at: Address, text: String) -> Result<(), OpError> {
    card_mut(board, at)?.text = text;
    Ok(())
}

pub fn insert_card(board: &mut Board, at: Address, side: Side) -> Result<Address, OpError> {
    card_mut(board, at)?;
    let lane = lane_mut(board, at.0)?;
    let pos = at.1 + usize::from(side == Side::After);
    lane.cards.insert(pos, new_card(String::new(), lane.complete));
    Ok((at.0, pos))
}

pub fn duplicate_card(board: &mut Board, at: Address) -> Result<Address, OpError> {
    let mut copy = card_mut(board, at)?.clone();
    copy.block_id = None;
    lane_mut(board, at.0)?.cards.insert(at.1 + 1, copy);
    Ok((at.0, at.1 + 1))
}

pub fn delete_card(board: &mut Board, at: Address) -> Result<Card, OpError> {
    card_mut(board, at)?;
    Ok(lane_mut(board, at.0)?.cards.remove(at.1))
}

pub fn split_card(board: &mut Board, at: Address) -> Result<(), OpError> {
    let card = card_mut(board, at)?;
    let mut lines = card.text.lines().map(str::trim).filter(|line| !line.is_empty());
    let Some(first) = lines.next() else { return Ok(()) };
    let mut head = new_card(first.to_owned(), false);
    head.block_id = card.block_id.clone();
    let parts: Vec<_> = std::iter::once(head).chain(lines.map(|s| new_card(s.to_owned(), false))).collect();
    lane_mut(board, at.0)?.cards.splice(at.1..=at.1, parts);
    Ok(())
}

fn check_destination(board: &Board, to: Address) -> Result<(), OpError> {
    let lane = board.lanes.get(to.0).ok_or(OpError::Lane(to.0))?;
    if to.1 > lane.cards.len() {
        return Err(OpError::Card(to));
    }
    Ok(())
}

/// Empty values denote the ungrouped row. Only real Markdown tags and Tasks signs are editable.
pub fn change_swimlane(
    board: &mut Board,
    at: Address,
    mode: crate::settings::Swimlanes,
    from: &str,
    to: &str,
) -> Result<(), OpError> {
    use crate::settings::Swimlanes;
    let card = card_mut(board, at)?;
    if from == to || mode == Swimlanes::None {
        return Ok(());
    }
    let mut ranges = Vec::new();
    let mut replacement = to.to_owned();
    if mode == Swimlanes::Tag {
        if !to.is_empty() {
            replacement.insert(0, '#');
        }
        for span in olivin_markdown::syntax(&card.text).spans {
            if span.kind == olivin_markdown::SpanKind::Tag
                && let Some(tag) = card.text.get(span.range.clone()).and_then(|s| s.strip_prefix('#'))
            {
                if tag == to {
                    replacement.clear();
                }
                if to.is_empty() || tag == from {
                    ranges.push(span.range);
                }
            }
        }
    } else {
        ranges.extend(
            crate::projection::facts(card, "@", "@@")
                .tasks
                .into_iter()
                .filter(|f| f.key == "priority")
                .map(|f| f.range),
        );
    }
    if ranges.is_empty() && !replacement.is_empty() {
        let end = card.text.find('\n').unwrap_or(card.text.len());
        card.text.insert_str(end, &format!(" {replacement}"));
    } else {
        ranges.sort_by_key(|r| r.start);
        for mut range in ranges.into_iter().rev() {
            if replacement.is_empty() && card.text.get(..range.start).is_some_and(|s| s.ends_with(' ')) {
                range.start -= 1;
            }
            if card.text.get(range.clone()).is_some() {
                card.text.replace_range(range, &replacement);
                replacement.clear();
            }
        }
    }
    Ok(())
}

fn stamp(card: &mut Card, today: Option<chrono::NaiveDate>) {
    let Some(today) = today else { return };
    let done = crate::projection::facts(card, "@", "@@").tasks.into_iter().find(|f| f.key == "done");
    if card.status == ' ' {
        if let Some(field) = done {
            let mut range = field.range;
            if card.text.get(..range.start).is_some_and(|s| s.ends_with(' ')) {
                range.start -= 1;
            }
            card.text.replace_range(range, "");
        }
    } else if done.is_none() {
        // Tasks metadata belongs to the task line, not a nested checklist.
        let end = card.text.find('\n').unwrap_or(card.text.len());
        card.text.insert_str(end, &format!(" ✅ {today}"));
    }
}

fn receive(lane: &mut Lane, pos: usize, mut card: Card, was_complete: bool, today: Option<chrono::NaiveDate>) {
    if lane.complete {
        card.status = 'x';
    } else if was_complete {
        card.status = ' ';
    }
    if lane.complete || was_complete {
        stamp(&mut card, today);
    }
    lane.cards.insert(pos, card);
}

/// A drop at the old length of the same lane also means bottom.
pub fn move_card(board: &mut Board, from: Address, to: Address) -> Result<(), OpError> {
    move_card_dated(board, from, to, None)
}

pub fn move_card_dated(
    board: &mut Board,
    from: Address,
    to: Address,
    today: Option<chrono::NaiveDate>,
) -> Result<(), OpError> {
    check_destination(board, to)?;
    let complete = lane_mut(board, from.0)?.complete;
    let card = delete_card(board, from)?;
    let lane = lane_mut(board, to.0)?;
    if from.0 == to.0 {
        lane.cards.insert(to.1.min(lane.cards.len()), card);
    } else {
        receive(lane, to.1, card, complete, today);
    }
    Ok(())
}

pub fn transfer_card(board: &mut Board, from: Address, target: &mut Board, to: Address) -> Result<(), OpError> {
    transfer_card_dated(board, from, target, to, None)
}

pub fn transfer_card_dated(
    board: &mut Board,
    from: Address,
    target: &mut Board,
    to: Address,
    today: Option<chrono::NaiveDate>,
) -> Result<(), OpError> {
    check_destination(target, to)?;
    let complete = lane_mut(board, from.0)?.complete;
    let card = delete_card(board, from)?;
    receive(lane_mut(target, to.0)?, to.1, card, complete, today);
    Ok(())
}

pub fn toggle_card(board: &mut Board, at: Address) -> Result<(), OpError> {
    toggle_card_dated(board, at, None)
}

pub fn toggle_card_dated(board: &mut Board, at: Address, today: Option<chrono::NaiveDate>) -> Result<(), OpError> {
    let card = card_mut(board, at)?;
    card.status = if card.status == ' ' { 'x' } else { ' ' };
    stamp(card, today);
    Ok(())
}

/// Toggle a nested Markdown task by its zero-based line in the card source.
pub fn toggle_nested(board: &mut Board, at: Address, line: usize) -> Result<(), OpError> {
    let text = &mut card_mut(board, at)?.text;
    let mut lines = text.split_inclusive('\n');
    let offset: usize = lines.by_ref().take(line).map(str::len).sum();
    let row = lines.next().ok_or(OpError::NotTask(line))?;
    let (marker, rest) = row.trim_start().split_once(char::is_whitespace).ok_or(OpError::NotTask(line))?;
    if !matches!(marker, "-" | "+" | "*") && marker.strip_suffix(['.', ')']).is_none_or(|s| s.parse::<u32>().is_err()) {
        return Err(OpError::NotTask(line));
    }
    let task = rest.trim_start().strip_prefix('[').ok_or(OpError::NotTask(line))?;
    let status = task.chars().next().ok_or(OpError::NotTask(line))?;
    let tail = task.get(status.len_utf8()..).and_then(|s| s.strip_prefix(']')).ok_or(OpError::NotTask(line))?;
    if status == ']' || !(tail.is_empty() || tail.starts_with(char::is_whitespace)) {
        return Err(OpError::NotTask(line));
    }
    let start = offset + row.len() - task.len();
    text.replace_range(start..start + status.len_utf8(), if status == ' ' { "x" } else { " " });
    Ok(())
}

// Stamps come formatted with their separator. Within a batch keep the original board order.
fn archive(board: &mut Board, mut cards: Vec<Card>, stamp: Option<String>, max: i64) {
    if let Some(stamp) = stamp.filter(|s| !s.is_empty()) {
        let append = board.settings.get("append-archive-date").and_then(Value::as_bool).unwrap_or(false);
        for card in &mut cards {
            card.text = if append { format!("{} {stamp}", card.text) } else { format!("{stamp} {}", card.text) };
        }
    }
    board.archive.splice(..0, cards);
    if let Ok(limit) = usize::try_from(max)
        && limit != 0
    {
        board.archive.truncate(limit);
    }
}

pub fn archive_card(board: &mut Board, at: Address, stamp: Option<String>, max: i64) -> Result<(), OpError> {
    let card = delete_card(board, at)?;
    archive(board, vec![card], stamp, max);
    Ok(())
}

pub fn archive_lane_cards(board: &mut Board, i: usize, stamp: Option<String>, max: i64) -> Result<(), OpError> {
    let cards = std::mem::take(&mut lane_mut(board, i)?.cards);
    archive(board, cards, stamp, max);
    Ok(())
}

pub fn archive_lane(board: &mut Board, i: usize, stamp: Option<String>, max: i64) -> Result<(), OpError> {
    let lane = delete_lane(board, i)?;
    archive(board, lane.cards, stamp, max);
    Ok(())
}

pub fn archive_completed(board: &mut Board, stamp: Option<String>, max: i64) {
    let mut cards = Vec::new();
    for lane in &mut board.lanes {
        cards.extend(lane.cards.extract_if(.., |c| lane.complete || c.status == 'x'));
    }
    archive(board, cards, stamp, max);
}

pub fn ensure_block_id(board: &mut Board, at: Address) -> Result<String, OpError> {
    if let Some(id) = &card_mut(board, at)?.block_id {
        return Ok(id.clone());
    }
    let cards = board.lanes.iter().flat_map(|lane| &lane.cards).chain(&board.archive);
    let used: HashSet<_> = board
        .lanes
        .iter()
        .filter_map(|l| l.block_id.as_deref())
        .chain(cards.filter_map(|c| c.block_id.as_deref()))
        .collect();
    for mut n in 0..36_u32.pow(6) {
        let mut id = String::new();
        for _ in 0..6 {
            id.push(char::from_digit(n % 36, 36).ok_or(OpError::NoBlockIds)?);
            n /= 36;
        }
        if !used.contains(id.as_str()) {
            card_mut(board, at)?.block_id = Some(id.clone());
            return Ok(id);
        }
    }
    Err(OpError::NoBlockIds)
}

pub fn note_title(card: &Card) -> String {
    let line = card.text.lines().next().unwrap_or_default();
    let mut title = String::new();
    for event in Parser::new_ext(line, Options::ENABLE_WIKILINKS) {
        if let Event::Text(s) | Event::Code(s) = event {
            title.push_str(&s);
        }
    }
    title.retain(|c| {
        !['\\', '/', ':', '*', '?', '"', '<', '>', '|', '[', ']', '^'].contains(&c)
            && (!c.is_control() || c.is_whitespace())
    });
    title
        .split_whitespace()
        .filter(|s| !s.starts_with('#'))
        .collect::<Vec<_>>()
        .join(" ")
        .replace('#', "")
        .trim_end_matches(['.', ' '])
        .to_owned()
}

pub fn link_note(board: &mut Board, at: Address, link: &str) -> Result<(), OpError> {
    let text = &mut card_mut(board, at)?.text;
    text.replace_range(..text.find('\n').unwrap_or(text.len()), link);
    Ok(())
}
