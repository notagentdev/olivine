//! Headless tests of the random note and the unique note.

use gpui::{TestAppContext, VisualTestContext};
use olivin_core::VaultPath;
use olivin_vault::{Date, Moment};

use super::TEST_MOMENT;
use crate::root::Launch;
use crate::ui_tests::{Fixture, active_path, opening, repaint, start, status, text, workspace};

fn command(cx: &mut VisualTestContext, name: &str) {
    cx.simulate_keystrokes("secondary-p");
    repaint(cx);
    cx.simulate_input(name);
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
}

fn at(hour: u8, minute: u8) {
    TEST_MOMENT.set(Some(Moment { date: Date { year: 2024, month: 1, day: 1 }, hour, minute, second: 0 }));
}

fn configure(fixture: &Fixture, configure: impl FnOnce(&mut olivin_vault::VaultConfig)) {
    let vault = olivin_vault::Vault::open(&fixture.root).unwrap();
    let mut config = olivin_vault::VaultConfig::default();
    configure(&mut config);
    config.save(&vault).unwrap();
}

#[gpui::test]
fn the_random_note_is_never_the_open_one(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", ""), ("b.md", ""), ("c.md", "")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    let mut seen = std::collections::BTreeSet::new();
    for _ in 0..20 {
        let before = active_path(cx, &workspace);
        command(cx, "Open random note");
        let after = active_path(cx, &workspace);
        assert_ne!(after, before);
        seen.extend(after);
    }
    assert_eq!(seen.len(), 3, "{seen:?}");
}

#[gpui::test]
fn a_vault_with_one_note_has_no_other_note(cx: &mut TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "")]);
    let launch = Launch { open: vec!["a.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    command(cx, "Open random note");
    assert_eq!(status(cx, &workspace).as_deref(), Some("No other note"));
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("a.md"));
}

#[gpui::test]
fn the_unique_note_is_named_after_the_time_and_never_replaces_one(cx: &mut TestAppContext) {
    at(9, 45);
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    command(cx, "Create new unique note");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("202401010945.md"));
    command(cx, "Create new unique note");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("202401010946.md"));
    assert!(fixture.root.join("202401010945.md").is_file());
    TEST_MOMENT.set(None);
}

#[gpui::test]
fn the_unique_note_uses_the_format_folder_and_template(cx: &mut TestAppContext) {
    at(23, 59);
    let fixture = Fixture::new(&[("Templates/unique.md", "# {{title}} on {{date}}")]);
    configure(&fixture, |config| {
        config.unique.format = "YYYY-MM-DD HHmm".into();
        config.unique.folder = VaultPath::new("Zettel/New");
        config.unique.template = VaultPath::new("Templates/unique.md");
    });
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    command(cx, "Create new unique note");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Zettel/New/2024-01-01 2359.md"));
    assert_eq!(text(cx, &workspace).as_deref(), Some("# 2024-01-01 2359 on 2024-01-01"));
    command(cx, "Create new unique note");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("Zettel/New/2024-01-02 0000.md"));
    TEST_MOMENT.set(None);
}

#[gpui::test]
fn missing_template_still_creates_an_empty_unique_note(cx: &mut TestAppContext) {
    at(10, 30);
    let fixture = Fixture::new(&[]);
    configure(&fixture, |config| {
        config.unique.format = "YYYYMMDDHHmm".into();
        config.unique.template = VaultPath::new("Missing.md");
    });
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    repaint(cx);
    command(cx, "Create new unique note");
    TEST_MOMENT.set(None);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("202401011030.md"));
    assert_eq!(text(cx, &ws).as_deref(), Some(""));
}

#[test]
fn a_minute_goes_on_across_the_end_of_a_day_month_and_year() {
    let moment = |year, month, day, hour, minute| Moment { date: Date { year, month, day }, hour, minute, second: 7 };
    assert_eq!(super::next_minute(moment(2024, 1, 1, 9, 45)), moment(2024, 1, 1, 9, 46));
    assert_eq!(super::next_minute(moment(2024, 1, 1, 9, 59)), moment(2024, 1, 1, 10, 0));
    assert_eq!(super::next_minute(moment(2024, 2, 28, 23, 59)), moment(2024, 2, 29, 0, 0));
    assert_eq!(super::next_minute(moment(2023, 2, 28, 23, 59)), moment(2023, 3, 1, 0, 0));
    assert_eq!(super::next_minute(moment(2024, 4, 30, 23, 59)), moment(2024, 5, 1, 0, 0));
    assert_eq!(super::next_minute(moment(2024, 12, 31, 23, 59)), moment(2025, 1, 1, 0, 0));
}
