//! The tests of the history of the web viewer.

use super::*;
use chrono::TimeZone;

/// A noon of a day in the local zone, so the test tells which day it is wherever the machine is.
fn at(year: i32, month: u32, day: u32) -> i64 {
    Local.with_ymd_and_hms(year, month, day, 12, 0, 0).unwrap().timestamp()
}

fn page(title: &str, address: &str, at: i64) -> Page {
    Page { id: 0, title: title.to_owned(), address: address.to_owned(), at }
}

#[test]
fn the_newest_visit_comes_first() {
    let mut history = History::in_memory();
    history.record("One", "https://one.test/", at(2025, 3, 4));
    history.record("Two", "https://two.test/", at(2025, 3, 5));
    assert_eq!(
        history.pages(),
        [
            Page { id: 2, ..page("Two", "https://two.test/", at(2025, 3, 5)) },
            Page { id: 1, ..page("One", "https://one.test/", at(2025, 3, 4)) },
        ]
    );
}

#[test]
fn the_same_page_twice_is_one_row() {
    let mut history = History::in_memory();
    let first = history.record("First", "https://test/", at(2025, 3, 4)).unwrap();
    let second = history.record("Second", "https://test/", at(2025, 3, 5)).unwrap();
    assert!(!history.title(first, "Stale"));
    assert_eq!(history.pages(), [Page { id: second, ..page("Second", "https://test/", at(2025, 3, 5)) }]);
}

#[test]
fn a_page_without_an_address_is_not_recorded() {
    let mut history = History::in_memory();
    history.record("Nothing", "", at(2025, 3, 4));
    history.record("Nothing", "  ", at(2025, 3, 4));
    history.record("Blank", "about:blank", at(2025, 3, 4));
    assert!(history.is_empty());
}

#[test]
fn a_visit_is_found_by_its_title_or_its_address() {
    let mut history = History::in_memory();
    history.record("Rust and chewing gum", "https://blog.test/rust", at(2025, 3, 4));
    history.record("Something else", "https://news.test/", at(2025, 3, 5));
    assert_eq!(history.search("gum").len(), 1);
    assert_eq!(history.search("NEWS.test").len(), 1);
    assert_eq!(history.search("nothing of the sort").len(), 0);
    assert_eq!(history.search("").len(), 2);
}

#[test]
fn a_visit_is_forgotten_one_by_one() {
    let mut history = History::in_memory();
    let first = at(2025, 3, 4);
    let id = history.record("One", "https://one.test/", first).unwrap();
    history.record("Two", "https://two.test/", at(2025, 3, 5));
    assert!(history.remove(id));
    assert!(!history.remove(id));
    assert_eq!(history.pages(), [Page { id: 2, ..page("Two", "https://two.test/", at(2025, 3, 5)) }]);
}

#[test]
fn deleted_visit_cannot_rename_a_same_second_revisit() {
    let mut history = History::in_memory();
    let old = history.record("Old", "https://test/", 10).unwrap();
    assert!(history.remove(old));
    let new = history.record("New", "https://test/", 10).unwrap();
    assert_ne!(old, new);
    assert!(!history.title(old, "Late"));
    assert_eq!(history.pages()[0].title, "New");
    history.clear();
    assert!(!history.title(new, "Later"));
}

#[test]
fn title_updates_only_the_visit_of_its_tab() {
    let mut history = History::in_memory();
    let first = history.record("First", "https://test/", 10).unwrap();
    history.record("In between", "https://other.test/", 10);
    let second = history.record("Second", "https://test/", 10).unwrap();
    assert!(history.title(first, "First updated"));
    assert_eq!(history.pages().iter().find(|page| page.id == first).unwrap().title, "First updated");
    assert_eq!(history.pages().iter().find(|page| page.id == second).unwrap().title, "Second");
}

#[test]
fn every_visit_is_forgotten_at_once() {
    let mut history = History::in_memory();
    history.record("One", "https://one.test/", at(2025, 3, 4));
    history.clear();
    assert!(history.is_empty());
}

#[test]
fn the_visits_are_grouped_by_day() {
    let now = at(2025, 3, 6);
    let pages = [
        page("Today", "https://today.test/", at(2025, 3, 6)),
        page("Also today", "https://also.test/", at(2025, 3, 6)),
        page("Yesterday", "https://yesterday.test/", at(2025, 3, 5)),
        page("Older", "https://older.test/", at(2025, 3, 1)),
    ];
    let days = by_day(&pages, now);
    let labels: Vec<&str> = days.iter().map(|day| day.label.as_str()).collect();
    assert_eq!(labels, ["Today", "Yesterday", "March 1, 2025"]);
    assert_eq!(days.first().map(|day| day.pages.len()), Some(2));
}

#[test]
fn a_visit_without_a_title_shows_its_address() {
    assert_eq!(page("  ", "https://test/", 0).name(), "https://test/");
    assert_eq!(page(" A title ", "https://test/", 0).name(), "A title");
}

#[test]
fn the_file_holds_the_visits() {
    let folder = tempfile::tempdir().unwrap();
    let mut history = History::in_app_data(Some(folder.path()), true);
    history.record("One", "https://one.test/", at(2025, 3, 4));
    history.record("Two", "https://two.test/", at(2025, 3, 5));
    write(history.pages(), &history.file().unwrap());
    let read_back = History::in_app_data(Some(folder.path()), true);
    assert_eq!(
        read_back.pages().iter().map(|page| (&page.title, &page.address, page.at)).collect::<Vec<_>>(),
        history.pages().iter().map(|page| (&page.title, &page.address, page.at)).collect::<Vec<_>>()
    );

    let mut read_back = read_back;
    read_back.record("Three", "https://three.test/", at(2025, 3, 6));
    write(read_back.pages(), &read_back.file().unwrap());
    assert_eq!(History::in_app_data(Some(folder.path()), true).pages().len(), 3);
    read_back.clear();
    write(read_back.pages(), &read_back.file().unwrap());
    assert!(History::in_app_data(Some(folder.path()), true).is_empty());
}

#[test]
fn a_history_that_is_not_kept_reads_and_writes_no_file() {
    let folder = tempfile::tempdir().unwrap();
    let mut kept = History::in_app_data(Some(folder.path()), true);
    kept.record("One", "https://one.test/", at(2025, 3, 4));
    write(kept.pages(), &kept.file().unwrap());
    let mut history = History::in_app_data(Some(folder.path()), false);
    assert_eq!(history.file(), None);
    assert!(history.is_empty());
    history.record("Two", "https://two.test/", at(2025, 3, 5));
    assert_eq!(history.pages().len(), 1);
    write(history.pages(), &folder.path().join("nothing.json"));
    assert!(
        History::in_app_data(Some(folder.path()), true).pages().iter().all(|page| page.address != "https://two.test/")
    );
}

#[test]
fn the_visits_of_this_run_come_before_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let mut kept = History::in_app_data(Some(folder.path()), true);
    kept.record("On disk", "https://disk.test/", at(2025, 3, 4));
    write(kept.pages(), &kept.file().unwrap());
    let mut history = History::in_app_data(Some(folder.path()), true);
    history.record("This run", "https://now.test/", at(2025, 3, 6));
    let read_back = History::in_app_data(Some(folder.path()), true);
    assert_eq!(history.pages().first().map(|page| page.name()), Some("This run"));
    assert!(read_back.pages().iter().any(|page| page.address == "https://disk.test/"));
}

#[test]
fn the_end_of_the_app_deletes_the_file() {
    let folder = tempfile::tempdir().unwrap();
    let mut history = History::in_app_data(Some(folder.path()), true);
    history.record("One", "https://one.test/", at(2025, 3, 4));
    let file = history.file().unwrap();
    write(history.pages(), &file);
    assert!(file.exists());
    history.forget_file();
    assert!(!file.exists());
}

#[test]
fn of_two_fast_changes_the_file_holds_the_last() {
    let folder = tempfile::tempdir().unwrap();
    let mut history = History::in_app_data(Some(folder.path()), true);
    history.record("", "https://test/", at(2025, 3, 4));
    let first = snapshot(&mut history).unwrap();
    let id = history.pages()[0].id;
    assert!(history.title(id, "Title"));
    let last = snapshot(&mut history).unwrap();
    last.write();
    first.write();
    assert_eq!(History::in_app_data(Some(folder.path()), true).pages()[0].title, "Title");

    let late = snapshot(&mut history).unwrap();
    history.forget_file();
    late.write();
    assert!(!folder.path().join(FILE).exists(), "a waiting write brought the file back");
}

#[test]
fn the_suggestions_name_each_page_once_the_best_first() {
    let pages = [
        page("About rust", "https://blog.test/a", 9),
        page("Other", "https://news.test/rust", 8),
        page("x", "https://www.rust.test/", 7),
        page("y", "https://my-rust.test/", 6),
        page("About rust", "https://blog.test/a", 5),
    ];
    let found: Vec<String> = suggestions(&pages, "Rust").into_iter().map(|page| page.address).collect();
    assert_eq!(
        found,
        ["https://www.rust.test/", "https://my-rust.test/", "https://blog.test/a", "https://news.test/rust"]
    );
    assert!(suggestions(&pages, "  ").is_empty());
}

#[test]
fn a_trail_lists_and_steps_through_the_pages_of_a_tab() {
    let mut trail = Trail::default();
    for address in ["https://a/", "https://b/", "https://c/"] {
        trail.visit(address);
        trail.title(&address.to_uppercase());
    }
    let back: Vec<isize> = trail.list(true).into_iter().map(|row| row.0).collect();
    assert_eq!(back, [-1, -2]);
    assert!(trail.step(-2));
    trail.visit("https://a/");
    assert_eq!(trail.list(false).len(), 2);
    assert_eq!(trail.neighbor("https://b/"), Some(1));
    trail.visit("https://d/");
    assert!(trail.list(false).is_empty());
    assert!(!trail.step(1));
}

#[test]
fn a_damaged_file_is_an_empty_history() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().join(FILE);
    std::fs::write(&path, "{not json").unwrap();
    assert!(History::in_app_data(Some(folder.path()), true).is_empty());
    std::fs::write(&path, r#"{"pages": [{"address": "about:blank"}, {"title": "No address"}, 4]}"#).unwrap();
    assert!(History::in_app_data(Some(folder.path()), true).is_empty());
    assert!(History::in_app_data(Some(&folder.path().join("missing")), true).is_empty());
}

#[test]
fn a_visit_shows_the_time_of_its_day() {
    let moment = Local.with_ymd_and_hms(2025, 3, 4, 9, 5, 0).unwrap().timestamp();
    assert_eq!(clock(moment), "09:05");
    assert_eq!(day(moment), "2025-03-04");
}
