//! Headless tests of terminals that come back, and of the agent on their tab. Real shells in a temporary vault.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{Entity, VisualTestContext};
use serde_json::{Value, json};

use super::Workspace;
use super::terminal_tab_tests::{enter, has_line, keys, open, rows, terminal, wait};
use crate::settings_view_tests::reveal;
use crate::ui_tests::{Fixture, advance, click, disk, opening, repaint, start, titles, workspace};

/// Every file under `folder`.
fn files(folder: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(folder) else { return Vec::new() };
    entries
        .flatten()
        .map(|entry| entry.path())
        .flat_map(|path| if path.is_dir() { files(&path) } else { vec![path] })
        .collect()
}

fn snapshots(fixture: &Fixture) -> Vec<PathBuf> {
    let mut found = files(&fixture.dir.path().join("data"));
    found.retain(|path| path.extension().is_some_and(|extension| extension == "snap"));
    found
}

fn change(cx: &mut VisualTestContext, fixture: &Fixture, ws: &Entity<Workspace>, name: &str, value: Value) {
    let file = fixture.dir.path().join("settings.json");
    let mut settings: Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    settings[name] = value;
    fs::write(&file, settings.to_string()).unwrap();
    ws.update(cx, |ws, cx| ws.set_settings_file(file, cx));
    repaint(cx);
}

#[cfg(unix)]
#[gpui::test]
fn terminal_restore_brings_the_tab_back_with_its_output(cx: &mut gpui::TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture);
    click(cx, "ribbon-terminal");
    let (_, first) = terminal(cx, &ws, 0);
    enter(cx, "echo kept-$((40+2))");
    wait(cx, &first, "the output", |_| has_line(&first, "kept-42"));
    advance(cx, 1_100);
    let layout: Value = serde_json::from_str(&disk(&fixture, ".olivin/workspace.json")).unwrap();
    assert_eq!(layout["groups"][0]["tabs"], json!(["a.md", {"terminal": 0}]));
    // The window closes: the tab is not closed, so its file stays.
    first.flush();
    cx.update(|window, _| window.remove_window());
    cx.run_until_parked();
    assert_eq!(snapshots(&fixture).len(), 1);
    for file in files(&fixture.root) {
        assert!(!String::from_utf8_lossy(&fs::read(&file).unwrap()).contains("kept-42"), "{}", file.display());
    }

    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let ws = workspace(cx, &root);
    assert_eq!(titles(cx, &ws).len(), 2);
    repaint(cx);
    let (_, second) = terminal(cx, &ws, 0);
    assert!(has_line(&second, "kept-42") && has_line(&second, "Restored"), "{:#?}", rows(&second));
}

#[cfg(unix)]
#[gpui::test]
fn terminal_restore_file_goes_with_a_closed_tab_and_with_the_switch(cx: &mut gpui::TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture);
    click(cx, "ribbon-terminal");
    let (_, first) = terminal(cx, &ws, 0);
    enter(cx, "echo first");
    wait(cx, &first, "the output", |_| has_line(&first, "first"));
    first.flush();
    assert_eq!(snapshots(&fixture).len(), 1);
    click(cx, "tab-1-close");
    wait(cx, &first, "the shell to end", |_| first.exited().is_some());
    assert!(snapshots(&fixture).is_empty(), "a closed tab leaves no file");

    change(cx, &fixture, &ws, "terminal_restore", json!(false));
    click(cx, "ribbon-terminal");
    let (_, second) = terminal(cx, &ws, 1);
    enter(cx, "echo second");
    wait(cx, &second, "the output", |_| has_line(&second, "second"));
    second.flush();
    assert!(snapshots(&fixture).is_empty(), "nothing is saved while restore is off");
}

#[cfg(unix)]
#[gpui::test]
fn terminal_tab_shows_the_agent_and_marks_one_that_waits_behind(cx: &mut gpui::TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture);
    // A program named as the agent, showing what it shows when it asks.
    let claude = fixture.dir.path().join("claude");
    fs::write(&claude, "#!/bin/sh\nsleep 1\nprintf 'Do you want to proceed?\\n1. Yes\\nEsc to cancel\\n'\nsleep 30\n")
        .unwrap();
    click(cx, "ribbon-terminal");
    let (_, shell) = terminal(cx, &ws, 0);
    enter(cx, &format!("sh '{}'", claude.display()));
    keys(cx, "secondary-shift-`");
    wait(cx, &shell, "the waiting agent", |cx| {
        advance(cx, 1_000);
        titles(cx, &ws).iter().any(|title| title == "● Claude Code · waits for you")
    });
    click(cx, "tab-1-label");
    advance(cx, 1_000);
    assert_eq!(titles(cx, &ws)[1], "Claude Code · waits for you", "shown: the mark is gone");
}

#[gpui::test]
fn terminal_restore_settings_are_rows_of_the_terminal_page(cx: &mut gpui::TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture);
    let saved = |fixture: &Fixture| -> Value {
        serde_json::from_slice(&fs::read(fixture.dir.path().join("settings.json")).unwrap()).unwrap()
    };
    cx.update(|window, _| window.activate_window());
    keys(cx, "secondary-,");
    click(cx, "settings-section-terminal");
    repaint(cx);
    reveal(cx, "settings-row-terminal-restore");
    click(cx, "settings-terminal-restore");
    repaint(cx);
    reveal(cx, "settings-row-terminal-restore-lines");
    click(cx, "settings-field-terminal-restore-lines");
    enter(cx, "500000");
    reveal(cx, "settings-row-terminal-sessions");
    assert!(cx.debug_bounds("settings-terminal-sessions-off").is_some());
    keys(cx, "escape");
    assert_eq!(saved(&fixture)["terminal_restore"], false);
    assert_eq!(saved(&fixture)["terminal_restore_lines"], 500_000);
    ws.read_with(cx, |ws, _| assert_eq!(ws.terminal_restore_lines(), Some(500_000)));
}

#[cfg(unix)]
#[gpui::test]
fn a_change_of_lines_to_restore_bounds_a_running_terminal(cx: &mut gpui::TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture);
    click(cx, "ribbon-terminal");
    let (_, view) = terminal(cx, &ws, 0);
    enter(cx, "for i in $(seq 1 40); do echo line-$i; done");
    wait(cx, &view, "the output", |_| has_line(&view, "line-40"));
    view.flush();
    let saved = |fixture: &Fixture| -> String {
        let Some(file) = snapshots(fixture).into_iter().next() else { return String::new() };
        String::from_utf8_lossy(&fs::read(file).unwrap()).into_owned()
    };
    assert!(saved(&fixture).contains("line-1\r\n"), "{:?}", saved(&fixture));

    change(cx, &fixture, &ws, "terminal_restore_lines", json!(3));
    enter(cx, "echo newest");
    wait(cx, &view, "the output", |_| has_line(&view, "newest"));
    view.flush();
    let kept = saved(&fixture);
    assert!(kept.contains("newest"), "the new output is written: {kept:?}");
    assert!(!kept.contains("line-1\r\n"), "the older lines go with the setting: {kept:?}");
}

#[cfg(unix)]
#[gpui::test]
fn a_closed_tab_frees_its_terminal(cx: &mut gpui::TestAppContext) {
    let fixture = Fixture::new(&[("a.md", "one")]);
    let (ws, cx) = open(cx, &fixture);
    click(cx, "ribbon-terminal");
    let (tab, view) = terminal(cx, &ws, 0);
    enter(cx, "echo hi");
    wait(cx, &view, "the output", |_| has_line(&view, "hi"));
    click(cx, "tab-1-close");
    wait(cx, &view, "the shell to end", |_| view.exited().is_some());
    drop(tab);
    advance(cx, 1_500);
    assert_eq!(Arc::strong_count(&view), 1, "nothing keeps the terminal of a closed tab");
}
