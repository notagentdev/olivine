//! The tests of the dialog of the web history.

use super::*;
use chrono::{Local, TimeZone};

/// A noon of a day in the local zone, so the test tells which day it is wherever the machine is.
fn at(year: i32, month: u32, day: u32) -> i64 {
    Local.with_ymd_and_hms(year, month, day, 12, 0, 0).unwrap().timestamp()
}

fn page(title: &str, address: &str, at: i64) -> Page {
    Page { id: 0, title: title.to_owned(), address: address.to_owned(), at }
}

fn days(rows: &[Row]) -> Vec<String> {
    rows.iter()
        .filter_map(|row| match row {
            Row::Day(label) => Some(label.clone()),
            Row::Page(_) => None,
        })
        .collect()
}

fn pages(rows: &[Row]) -> Vec<String> {
    rows.iter()
        .filter_map(|row| match row {
            Row::Page(page) => Some(page.name().to_owned()),
            Row::Day(_) => None,
        })
        .collect()
}

#[test]
fn every_day_comes_before_its_pages() {
    let mut history = crate::web_history::History::in_memory();
    history.record("Today's page", "https://today.test/", at(2025, 3, 5));
    history.record("Yesterday's page", "https://yesterday.test/", at(2025, 3, 4));
    let rows = rows(history.pages(), "", at(2025, 3, 5) + 60);
    assert_eq!(days(&rows), ["Today", "Yesterday"]);
    assert_eq!(pages(&rows), ["Today's page", "Yesterday's page"]);
}

#[test]
fn a_query_keeps_the_days_of_the_pages_it_finds() {
    let mut history = crate::web_history::History::in_memory();
    history.record("Rust and chewing gum", "https://blog.test/rust", at(2025, 3, 5));
    history.record("Something else", "https://news.test/", at(2025, 3, 4));
    let rows = rows(history.pages(), "chewing", at(2025, 3, 5) + 60);
    assert_eq!(days(&rows), ["Today"]);
    assert_eq!(pages(&rows), ["Rust and chewing gum"]);
}

#[test]
fn the_rows_of_a_page_are_their_own() {
    let visits =
        [page("Newer", "https://newer.test/", at(2025, 3, 5)), page("Older", "https://older.test/", at(2025, 3, 4))];
    let rows = rows(&visits, "", at(2025, 3, 5) + 60);
    assert_eq!(days(&rows), ["Today", "Yesterday"]);
    assert_eq!(pages(&rows), ["Newer", "Older"]);
}

#[test]
fn a_history_without_pages_has_no_rows() {
    let history = crate::web_history::History::in_memory();
    assert!(rows(history.pages(), "", at(2025, 3, 5)).is_empty());
}
