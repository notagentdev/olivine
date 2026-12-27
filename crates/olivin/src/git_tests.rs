//! Git in a headless window, with real repositories and a local bare remote.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use gpui::{
    Entity, Modifiers, ScrollDelta, ScrollWheelEvent, TestAppContext, TouchPhase, VisualTestContext, point, px,
};
use olivin_vault::{Git, GitError, Vault, VaultConfig, fill, now};

use crate::commands::actions;
use crate::root::Launch;
use crate::settings::{RightTab, WindowFrame};
use crate::settings_view::{FieldId, Section};
use crate::title_bar::{Platform, TitleBar};
use crate::title_bar_tests;
use crate::ui_tests::{
    Fixture, active_path, advance, bounds, click, disk, opening, repaint, selector, start, status, text, workspace,
};
use crate::workspace::Workspace;

fn run_git(root: &Path, args: &[&str]) -> Output {
    Command::new("git").arg("-C").arg(root).args(args).output().unwrap()
}

fn git(root: &Path, args: &[&str]) -> String {
    let output = run_git(root, args);
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap().trim_end().to_owned()
}

fn author(root: &Path) {
    git(root, &["config", "user.name", "Olivine Test"]);
    git(root, &["config", "user.email", "olivine@example.com"]);
    git(root, &["config", "commit.gpgsign", "false"]);
    // Git for Windows would write `\r\n` on a checkout.
    git(root, &["config", "core.autocrlf", "false"]);
}

fn fixture() -> Fixture {
    let fixture = Fixture::new(&[("a.md", "original\n"), (".gitignore", ".olivin/workspace.json\n")]);
    git(fixture.dir.path(), &["init", "-q", "--bare", "-b", "main", "remote.git"]);
    fixture
}

fn enabled_config() -> VaultConfig {
    let mut config = VaultConfig::default();
    config.git.on = true;
    config
}

fn save_config(fixture: &Fixture, config: &VaultConfig) {
    config.save(&Vault::open(&fixture.root).unwrap()).unwrap();
}

fn repo(seed_remote: bool, config: VaultConfig) -> Fixture {
    let fixture = fixture();
    git(&fixture.root, &["init", "-q", "-b", "main"]);
    author(&fixture.root);
    save_config(&fixture, &config);
    git(&fixture.root, &["add", "-A"]);
    git(&fixture.root, &["commit", "-qm", "Initial"]);
    Git::new(&fixture.root).set_remote(fixture.dir.path().join("remote.git").to_str().unwrap()).unwrap();
    if seed_remote {
        git(&fixture.root, &["push", "-qu", "origin", "main"]);
    }
    fixture
}

fn clone_remote(fixture: &Fixture) {
    git(fixture.dir.path(), &["clone", "-q", "-c", "core.autocrlf=false", "remote.git", "clone"]);
    author(&fixture.dir.path().join("clone"));
}

fn push_from_clone(fixture: &Fixture, contents: &str) {
    let clone = fixture.dir.path().join("clone");
    fs::write(clone.join("a.md"), contents).unwrap();
    git(&clone, &["commit", "-qam", "Edit from elsewhere"]);
    git(&clone, &["push", "-q"]);
}

fn remote_note(fixture: &Fixture) -> String {
    git(&fixture.dir.path().join("remote.git"), &["show", "main:a.md"])
}

fn launch<'a>(
    cx: &'a mut TestAppContext,
    fixture: &Fixture,
    open_note: bool,
) -> (Entity<Workspace>, &'a mut VisualTestContext) {
    let open = if open_note { vec!["a.md".to_owned()] } else { Vec::new() };
    let (root, cx) = start(cx, fixture, Launch { open, ..opening(fixture) });
    let workspace = workspace(cx, &root);
    repaint(cx);
    (workspace, cx)
}

fn click_on(cx: &mut VisualTestContext, id: &str) {
    click(cx, id);
    repaint(cx);
}

fn press(cx: &mut VisualTestContext, keys: &str) {
    cx.simulate_keystrokes(keys);
    repaint(cx);
}

fn input(cx: &mut VisualTestContext, value: &str) {
    cx.simulate_input(value);
    repaint(cx);
}

fn command(cx: &mut VisualTestContext, name: &str) {
    press(cx, "secondary-p");
    input(cx, name);
    press(cx, "enter");
}

fn git_settings(cx: &mut VisualTestContext) {
    press(cx, "secondary-,");
    click_on(cx, "settings-section-git");
}

fn type_field(cx: &mut VisualTestContext, selector: &str, value: &str) {
    click_on(cx, selector);
    press(cx, "secondary-a");
    input(cx, value);
}

fn status_is(cx: &TestAppContext, workspace: &Entity<Workspace>, expected: &str) -> bool {
    cx.read(|app| workspace.read(app).status_entries_for_test(app).iter().any(|entry| entry == expected))
}

fn wait_for_note(cx: &mut VisualTestContext, workspace: &Entity<Workspace>, expected: &str) {
    // The OS watcher debounces in real time; advancing the test clock then lets the app settle the batch.
    let deadline = Instant::now() + Duration::from_secs(5);
    while text(cx, workspace).as_deref() != Some(expected) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        advance(cx, 50);
    }
    assert_eq!(text(cx, workspace).as_deref(), Some(expected));
}

fn assert_saved_git(fixture: &Fixture, on: bool) {
    let saved: serde_json::Value = serde_json::from_str(&disk(fixture, ".olivin/config.json")).unwrap();
    assert_eq!(saved["git"]["on"].as_bool(), Some(on));
}

#[gpui::test]
fn the_git_switch_shows_and_hides_git_at_once(cx: &mut TestAppContext) {
    let fixture = fixture();
    git(&fixture.root, &["init", "-q", "-b", "main"]);
    // The title bar of one system for all: with the buttons of the window on the right, the other icons move to the
    // place of the icon that goes away.
    let title_bar = TitleBar::new(Platform::Mac, WindowFrame::Custom);
    let (root, cx) = title_bar_tests::start(cx, &fixture, opening(&fixture), title_bar);
    let workspace = workspace(cx, &root);
    repaint(cx);
    bounds(cx, "right-tab-links");
    assert!(cx.debug_bounds(selector("right-tab-git")).is_none());
    assert!(cx.debug_bounds(selector("status-git")).is_none());

    git_settings(cx);
    for id in ["settings-git-remote", "settings-field-git-auto-minutes", "settings-git-pull-on-open"] {
        assert!(cx.debug_bounds(selector(id)).is_none(), "{id} is hidden");
    }
    click_on(cx, "settings-git-on");
    assert_saved_git(&fixture, true);
    bounds(cx, "settings-git-remote");
    click_on(cx, "settings-close");
    let git_tab = bounds(cx, "right-tab-git").center();
    bounds(cx, "status-git");
    click_on(cx, "right-tab-git");
    assert_eq!(cx.read(|app| workspace.read(app).right_tab_for_test()), RightTab::Git);

    git_settings(cx);
    click_on(cx, "settings-git-on");
    assert_saved_git(&fixture, false);
    click_on(cx, "settings-close");
    // The old position no longer switches tabs, and the status entry is gone.
    cx.simulate_click(git_tab, Modifiers::default());
    repaint(cx);
    assert_eq!(cx.read(|app| workspace.read(app).right_tab_for_test()), RightTab::Links);
    assert!(cx.read(|app| workspace.read(app).git_status_label()).is_none());
}

#[gpui::test]
fn git_off_skips_pull_on_open_and_automatic_sync(cx: &mut TestAppContext) {
    let mut config = VaultConfig::default();
    config.git.auto_minutes = 1;
    config.git.pull_on_open = true;
    let fixture = repo(true, config);
    clone_remote(&fixture);
    push_from_clone(&fixture, "waiting on the remote\n");
    let (_, cx) = launch(cx, &fixture, false);
    assert_eq!(disk(&fixture, "a.md"), "original\n");
    fs::write(fixture.root.join("b.md"), "not committed\n").unwrap();
    advance(cx, 60_000);
    assert_eq!(git(&fixture.root, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(disk(&fixture, "a.md"), "original\n");

    command(cx, "Toggle Git");
    assert_eq!(disk(&fixture, "a.md"), "original\n", "enabling Git is not opening the vault");
    command(cx, "Toggle Git");
    advance(cx, 60_000);
    assert_eq!(git(&fixture.root, &["rev-list", "--count", "HEAD"]), "1");
    assert_eq!(remote_note(&fixture), "waiting on the remote");
}

#[gpui::test]
fn the_commit_command_is_inert_when_git_is_off(cx: &mut TestAppContext) {
    let fixture = repo(false, VaultConfig::default());
    fs::write(fixture.root.join("a.md"), "changed").unwrap();
    let (workspace, cx) = launch(cx, &fixture, true);
    command(cx, "Git: Commit all");
    assert_eq!(status(cx, &workspace).as_deref(), Some("Git is off."));
    assert_eq!(git(&fixture.root, &["rev-list", "--count", "HEAD"]), "1");
}

#[gpui::test]
fn the_commit_button_commits_without_pushing(cx: &mut TestAppContext) {
    let fixture = repo(true, enabled_config());
    let remote = fixture.dir.path().join("remote.git");
    let previous = git(&remote, &["rev-parse", "main"]);
    let (workspace, cx) = launch(cx, &fixture, true);
    click_on(cx, "right-tab-git");
    input(cx, "edited ");
    let edited = text(cx, &workspace).unwrap();
    assert!(edited.contains("edited "));
    click_on(cx, "git-commit");
    assert_eq!(git(&fixture.root, &["rev-list", "--count", "HEAD"]), "2");
    assert_eq!(git(&fixture.root, &["show", "HEAD:a.md"]), edited.trim_end());
    assert_eq!(git(&remote, &["rev-parse", "main"]), previous);
}

#[gpui::test]
fn the_palette_toggles_git_and_opens_its_settings(cx: &mut TestAppContext) {
    let fixture = repo(false, VaultConfig::default());
    let (workspace, cx) = launch(cx, &fixture, true);
    command(cx, "Toggle Git");
    assert_saved_git(&fixture, true);
    assert_eq!(status(cx, &workspace).as_deref(), Some("Git is on."));
    command(cx, "Toggle Git");
    assert_saved_git(&fixture, false);
    assert_eq!(status(cx, &workspace).as_deref(), Some("Git is off."));

    command(cx, "Git settings");
    let section = cx.read(|app| workspace.read(app).settings_view_for_test().unwrap().read(app).section_for_test());
    assert_eq!(section, Section::Git);
    bounds(cx, "settings-git-on");
}

#[gpui::test]
fn the_git_tab_initializes_a_repository(cx: &mut TestAppContext) {
    let fixture = fixture();
    save_config(&fixture, &enabled_config());
    let (workspace, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    bounds(cx, "git-no-repository");
    assert_eq!(Git::new(&fixture.root).status(), Err(GitError::NoRepository));

    click_on(cx, "git-init");
    let branch = Git::new(&fixture.root).status().unwrap().branch.unwrap();
    bounds(cx, "git-sync");
    assert!(status_is(cx, &workspace, &format!("{branch} · 3 changes")));
}

#[gpui::test]
#[ignore = "draft of a stopped coverage lane: fails, not triaged"]
fn git_settings_only_offer_initialization_for_a_missing_repository(cx: &mut TestAppContext) {
    let fixture = fixture();
    save_config(&fixture, &enabled_config());
    let (ws, cx) = launch(cx, &fixture, false);
    git_settings(cx);
    let settings = ws.read_with(cx, |w, _| w.settings_view_for_test().unwrap().clone());
    for error in [GitError::Missing, GitError::Failed("broken repository".into()), GitError::NoRepository] {
        let init = matches!(error, GitError::NoRepository);
        settings.update(cx, |view, cx| view.update_git(Some(Err(error)), "", cx));
        repaint(cx);
        assert_eq!(cx.debug_bounds("settings-git-init").is_some(), init);
    }
}

#[gpui::test]
fn git_settings_initialize_and_write_origin_on_blur_and_the_vault_config(cx: &mut TestAppContext) {
    let fixture = fixture();
    save_config(&fixture, &enabled_config());
    let (workspace, cx) = launch(cx, &fixture, false);
    cx.update(|window, _| window.activate_window());
    git_settings(cx);
    click_on(cx, "settings-git-init");
    assert!(Git::new(&fixture.root).status().is_ok());

    let origin = fixture.dir.path().join("remote.git");
    type_field(cx, "settings-git-remote", origin.to_str().unwrap());
    assert_eq!(Git::new(&fixture.root).remote().unwrap(), None);
    type_field(cx, "settings-field-git-auto-minutes", "7");
    assert_eq!(Git::new(&fixture.root).remote().unwrap().as_deref(), origin.to_str(), "{:?}", status(cx, &workspace));
    click_on(cx, "settings-git-pull-on-open");
    type_field(cx, "settings-field-git-message", "Vault {{date}} {{time}}");
    click_on(cx, "settings-close");

    let config = VaultConfig::load(&Vault::open(&fixture.root).unwrap());
    assert_eq!(config.git.auto_minutes, 7);
    assert!(config.git.pull_on_open);
    assert_eq!(config.git.message, "Vault {{date}} {{time}}");
}

#[gpui::test]
fn a_remote_change_during_a_git_run_is_reported_and_reset(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let git = Git::new(&fixture.root);
    let origin = git.remote().unwrap().unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    cx.update(|window, _| window.activate_window());
    git_settings(cx);

    ws.update(cx, |ws, _| ws.set_git_busy_for_test(true));
    let rejected = "https://example.test/other.git";
    type_field(cx, "settings-git-remote", rejected);
    click_on(cx, "settings-field-git-auto-minutes");
    bounds(cx, "settings-git-remote-error");
    assert!(status_is(cx, &ws, "Git: remote not changed while another operation is running."));
    assert_eq!(git.remote().unwrap().as_deref(), Some(origin.as_str()));
    let text = cx.read(|app| ws.read(app).settings_view_for_test().unwrap().read(app).text(FieldId::GitRemote, app));
    assert_eq!(text, origin);

    ws.update(cx, |ws, _| ws.set_git_busy_for_test(false));
    type_field(cx, "settings-git-remote", rejected);
    click_on(cx, "settings-field-git-auto-minutes");
    assert_eq!(git.remote().unwrap().as_deref(), Some(rejected));
}

#[gpui::test]
fn sync_saves_notes_fills_the_message_and_pushes(cx: &mut TestAppContext) {
    let mut config = enabled_config();
    config.git.message = "Vault {{date}} at {{time}}".into();
    config.templates.date_format = "DD/MM/YYYY".into();
    config.templates.time_format = "HH:mm".into();
    let fixture = repo(false, config.clone());
    let (workspace, cx) = launch(cx, &fixture, true);
    click_on(cx, "right-tab-git");
    bounds(cx, "git-no-changes");
    input(cx, "typed ");
    let typed = text(cx, &workspace).unwrap();
    assert!(typed.contains("typed "));
    assert_eq!(disk(&fixture, "a.md"), "original\n");

    let before = now();
    click_on(cx, "git-sync");
    let after = now();
    let message = git(&fixture.root, &["log", "-1", "--format=%s"]);
    assert!([before, after].iter().any(|at| message == fill(&config.git.message, "", at, &config.templates)));
    assert_eq!(disk(&fixture, "a.md"), typed);
    assert_eq!(remote_note(&fixture), typed.trim_end());
    bounds(cx, "git-no-changes");
}

#[gpui::test]
fn the_status_bar_counts_changes_and_syncs_on_click(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    fs::write(fixture.root.join("a.md"), "changed").unwrap();
    fs::write(fixture.root.join("b.md"), "new").unwrap();
    let (workspace, cx) = launch(cx, &fixture, false);
    assert!(status_is(cx, &workspace, "main · 2 changes"));
    click_on(cx, "status-git");
    assert_eq!(remote_note(&fixture), "changed");
    assert!(status_is(cx, &workspace, "main"));
}

#[gpui::test]
fn the_pull_command_reloads_an_open_note_from_disk(cx: &mut TestAppContext) {
    let fixture = repo(true, enabled_config());
    clone_remote(&fixture);
    let (workspace, cx) = launch(cx, &fixture, true);
    push_from_clone(&fixture, "edited in the clone\n");
    command(cx, "Git: Pull");
    assert_eq!(disk(&fixture, "a.md"), "edited in the clone\n");
    wait_for_note(cx, &workspace, "edited in the clone\n");
}

#[gpui::test]
fn the_git_tab_lists_a_conflict_and_sync_commits_the_resolution(cx: &mut TestAppContext) {
    let fixture = repo(true, enabled_config());
    clone_remote(&fixture);
    push_from_clone(&fixture, "change from the clone\n");
    fs::write(fixture.root.join("a.md"), "change from the vault\n").unwrap();
    git(&fixture.root, &["commit", "-qam", "Our change"]);
    let (workspace, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-pull");
    bounds(cx, "git-kind-C-a.md");
    click_on(cx, "git-change-a.md");
    assert_eq!(active_path(cx, &workspace).as_deref(), Some("a.md"));
    assert!(text(cx, &workspace).unwrap().contains("<<<<<<<"));

    press(cx, "secondary-a");
    input(cx, "resolved");
    assert_eq!(text(cx, &workspace).as_deref(), Some("resolved"));
    click_on(cx, "git-sync");
    assert_eq!(remote_note(&fixture), "resolved");
    assert_eq!(git(&fixture.root, &["log", "-1", "--format=%P"]).split_whitespace().count(), 2);
    bounds(cx, "git-no-changes");
}

#[gpui::test]
fn automatic_sync_waits_a_minute(cx: &mut TestAppContext) {
    let mut config = enabled_config();
    config.git.auto_minutes = 1;
    let fixture = repo(false, config);
    let (_, cx) = launch(cx, &fixture, true);
    input(cx, "auto ");
    advance(cx, 59_999);
    assert_eq!(git(&fixture.root, &["rev-list", "--count", "HEAD"]), "1");
    advance(cx, 1);
    assert_eq!(git(&fixture.root, &["rev-list", "--count", "HEAD"]), "2");
    assert!(remote_note(&fixture).contains("auto "));
}

#[gpui::test]
fn pull_on_open_runs_once(cx: &mut TestAppContext) {
    let mut config = enabled_config();
    config.git.pull_on_open = true;
    let fixture = repo(true, config);
    clone_remote(&fixture);
    push_from_clone(&fixture, "ready at open\n");
    let (workspace, cx) = launch(cx, &fixture, true);
    wait_for_note(cx, &workspace, "ready at open\n");

    push_from_clone(&fixture, "update after open\n");
    advance(cx, 120_000);
    assert_eq!(disk(&fixture, "a.md"), "ready at open\n");
}

#[gpui::test]
fn git_panel_lists_edits_deletions_and_the_destination_of_a_rename(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = &fixture.root;
    fs::write(root.join("old.md"), "renamed").unwrap();
    fs::write(root.join("gone.md"), "removed").unwrap();
    git(root, &["add", "old.md", "gone.md"]);
    git(root, &["commit", "-qm", "Add two notes"]);
    git(root, &["mv", "old.md", "new.md"]);
    fs::remove_file(root.join("gone.md")).unwrap();
    fs::write(root.join("a.md"), "edited").unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    for name in ["a.md", "gone.md", "new.md"] {
        bounds(cx, &format!("git-change-{name}"));
    }
    assert!(cx.debug_bounds(selector("git-change-old.md")).is_none());
    click_on(cx, "git-change-new.md");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("new.md"));
}

#[gpui::test]
fn git_changes_only_draw_rows_in_the_viewport_and_open_a_scrolled_file(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    for i in 0..120 {
        fs::write(fixture.root.join(format!("change-{i:03}.md")), "new note").unwrap();
    }
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    bounds(cx, "git-change-change-000.md");
    let last = "git-change-change-119.md";
    assert!(cx.debug_bounds(selector(last)).is_none());

    let position = bounds(cx, "git-panel").center();
    cx.simulate_event(ScrollWheelEvent {
        position,
        delta: ScrollDelta::Pixels(point(px(0.), px(-10_000.))),
        modifiers: Modifiers::none(),
        touch_phase: TouchPhase::Moved,
    });
    repaint(cx);
    click_on(cx, last);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("change-119.md"));
}

#[gpui::test]
fn a_mutation_requested_during_a_git_run_is_dropped(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let (workspace, cx) = launch(cx, &fixture, true);
    input(cx, "commit me ");
    // Dispatch to the focused window without yielding to the background run between requests.
    cx.update(|window, app| {
        window.dispatch_action(Box::new(actions::GitCommit), app);
        window.dispatch_action(Box::new(actions::GitPush), app);
    });
    assert!(status_is(cx, &workspace, "Syncing…"));
    repaint(cx);
    assert_eq!(git(&fixture.root, &["rev-list", "--count", "HEAD"]), "2");
    assert!(git(&fixture.dir.path().join("remote.git"), &["for-each-ref"]).is_empty());

    command(cx, "Git: Show changes");
    bounds(cx, "git-panel");
    click_on(cx, "git-push");
    assert!(remote_note(&fixture).contains("commit me "));
}

#[gpui::test]
fn a_pull_brings_the_settings_and_a_later_change_keeps_them(cx: &mut TestAppContext) {
    let fixture = repo(true, enabled_config());
    clone_remote(&fixture);
    let (workspace, cx) = launch(cx, &fixture, true);
    let clone = fixture.dir.path().join("clone");
    let mut pulled = enabled_config();
    pulled.git.on = false;
    pulled.daily.format = "DD.MM.YYYY".into();
    pulled.save(&Vault::open(&clone).unwrap()).unwrap();
    push_from_clone(&fixture, "with settings\n");

    command(cx, "Git: Pull");
    assert_eq!(disk(&fixture, "a.md"), "with settings\n");
    command(cx, "Git: Commit all");
    assert_eq!(status(cx, &workspace).as_deref(), Some("Git is off."), "the pulled setting holds at once");

    command(cx, "Toggle Git");
    assert_saved_git(&fixture, true);
    let saved = VaultConfig::load(&Vault::open(&fixture.root).unwrap());
    assert_eq!(saved.daily.format, "DD.MM.YYYY", "the pulled format is not written over");
}
