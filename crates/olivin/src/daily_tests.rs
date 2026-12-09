use super::*;

#[gpui::test]
fn today_command_creates_and_reopens_a_note(cx: &mut gpui::TestAppContext) {
    use crate::ui_tests::{Fixture, active_path, opening, repaint, start, text, workspace};
    let moment = Moment { date: Date { year: 2024, month: 1, day: 3 }, hour: 12, minute: 0, second: 0 };
    TEST_MOMENT.set(Some(moment));
    let fixture = Fixture::new(&[]);
    let (root, cx) = start(cx, &fixture, opening(&fixture));
    let workspace = workspace(cx, &root);
    repaint(cx);
    cx.simulate_keystrokes("secondary-p");
    repaint(cx);
    cx.simulate_input("Open today's daily note");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("2024-01-03.md"));
    assert_eq!(text(cx, &workspace).as_deref(), Some(""));
    assert!(fixture.root.join("2024-01-03.md").is_file());
    TEST_MOMENT.set(None);
}

#[test]
fn navigation_picks_nearest_day() {
    let daily = olivin_vault::DailyNotes::default();
    let paths: Vec<_> =
        ["2024-01-01.md", "2024-01-03.md", "2024-01-05.md"].iter().map(|name| VaultPath::new(name).unwrap()).collect();
    let day = Date { year: 2024, month: 1, day: 3 };
    assert_eq!(nearest(&daily, paths.iter(), day, false), paths.first().cloned());
    assert_eq!(nearest(&daily, paths.iter(), day, true), paths.last().cloned());
}

#[gpui::test]
fn template_is_filtered_inserted_and_undone(cx: &mut gpui::TestAppContext) {
    use crate::root::Launch;
    use crate::ui_tests::{Fixture, opening, repaint, start, text, workspace};
    let fixture =
        Fixture::new(&[("note.md", ""), ("Templates/other.md", "Other"), ("Templates/meeting.md", "Hello {{title}}")]);
    let vault = olivin_vault::Vault::open(&fixture.root).unwrap();
    let mut config = olivin_vault::VaultConfig::default();
    config.templates.folder = Some(VaultPath::new("Templates").unwrap());
    config.save(&vault).unwrap();
    let launch = Launch { open: vec!["note.md".into()], ..opening(&fixture) };
    let (root, cx) = start(cx, &fixture, launch);
    let workspace = workspace(cx, &root);
    repaint(cx);
    cx.simulate_keystrokes("secondary-p");
    repaint(cx);
    cx.simulate_input("Insert template");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    cx.simulate_input("meeting");
    repaint(cx);
    cx.simulate_keystrokes("enter");
    repaint(cx);
    assert_eq!(text(cx, &workspace).as_deref(), Some("Hello note"));
    cx.simulate_keystrokes("secondary-z");
    repaint(cx);
    assert_eq!(text(cx, &workspace).as_deref(), Some(""));
}
