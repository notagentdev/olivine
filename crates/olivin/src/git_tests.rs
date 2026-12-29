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
    Fixture, active_path, advance, bounds, click, disk, opening, repaint, selector, start, status, text, titles,
    workspace,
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
    // The side shows its first tab again, the old place no longer shows Git, and the status entry is gone.
    assert_eq!(cx.read(|app| workspace.read(app).right_tab_for_test()), RightTab::Links);
    cx.simulate_click(git_tab, Modifiers::default());
    repaint(cx);
    assert_ne!(cx.read(|app| workspace.read(app).right_tab_for_test()), RightTab::Git);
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
fn git_settings_only_offer_initialization_for_a_missing_repository(cx: &mut TestAppContext) {
    let fixture = fixture();
    save_config(&fixture, &enabled_config());
    let (ws, cx) = launch(cx, &fixture, false);
    cx.update(|window, _| window.activate_window());
    git_settings(cx);
    let settings = ws.read_with(cx, |w, _| w.settings_view_for_test().unwrap().clone());
    let button = bounds(cx, "settings-git-init").center();
    let git = Git::new(&fixture.root);
    for error in [GitError::Missing, GitError::Failed("broken repository".into()), GitError::NoRepository] {
        let init = matches!(error, GitError::NoRepository);
        settings.update(cx, |view, cx| view.update_git(Some(Err(error)), "", cx));
        repaint(cx);
        // Hit testing follows the current frame even when an earlier frame recorded a selector.
        cx.simulate_click(button, Modifiers::none());
        repaint(cx);
        if init {
            assert!(git.status().is_ok());
        } else {
            assert_eq!(git.status(), Err(GitError::NoRepository));
        }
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
    click_on(cx, "git-open-a.md");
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
    for name in ["a.md", "gone.md"] {
        bounds(cx, &format!("git-change-{name}"));
    }
    // `git mv` stages the rename.
    bounds(cx, "git-staged-kind-R-new.md");
    assert!(cx.debug_bounds(selector("git-change-old.md")).is_none());
    assert!(cx.debug_bounds(selector("git-staged-old.md")).is_none());
    click_on(cx, "git-open-new.md");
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
    click_on(cx, "git-open-change-119.md");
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

// The rest of Git: staging, differences, history, line authorship, branches, clone, submodules, the password dialog.

use olivin_editor::{Editor, EditorEvent};
use olivin_vault::{Ask, AskServer, Snapshots};

use super::{Tab, TabKind};

const SNAPSHOT_TIME: u64 = 1_900_000_000;

/// Whether an element was drawn. gpui 0.2.2 keeps the bounds of an element that is gone (`Frame::clear` leaves
/// `debug_bounds` alone), so whether something went is asked of the state, as `dialog_open` and `git_tab` do.
fn shown(cx: &mut VisualTestContext, key: &str) -> bool {
    cx.debug_bounds(selector(key)).is_some()
}

fn dialog_detail(cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> String {
    cx.read(|app| ws.read(app).git.dialog().map(|dialog| dialog.read(app).detail_for_test().to_owned())).unwrap()
}

fn dialog_open(cx: &mut VisualTestContext, ws: &Entity<Workspace>) -> bool {
    cx.read(|app| ws.read(app).git.modal_open())
}

/// The hunks and the places with a conflict of the Git tab with this title.
fn git_tab(cx: &mut VisualTestContext, ws: &Entity<Workspace>, title: &str) -> (usize, usize) {
    let tabs = cx.read(|app| ws.read(app).git_tabs_for_test());
    let found = tabs.iter().find(|tab| tab.0 == title);
    found.map(|tab| (tab.2, tab.3)).unwrap_or_else(|| panic!("no Git tab {title:?} in {tabs:?}"))
}

/// Lets real time pass for work outside the test's executor (another process, another thread), with the clock on.
fn wait_until(cx: &mut VisualTestContext, what: &str, mut done: impl FnMut(&mut VisualTestContext) -> bool) {
    let deadline = Instant::now() + Duration::from_secs(10);
    while !done(cx) {
        assert!(Instant::now() < deadline, "waited in vain for {what}");
        std::thread::sleep(Duration::from_millis(10));
        advance(cx, 100);
    }
}

fn commit_file(root: &Path, name: &str, text: &str, message: &str) {
    fs::write(root.join(name), text).unwrap();
    git(root, &["add", "--", name]);
    git(root, &["commit", "-qm", message]);
}

fn staged(root: &Path) -> Vec<String> {
    git(root, &["-c", "core.quotepath=false", "diff", "--cached", "--name-only"]).lines().map(str::to_owned).collect()
}

fn head_files(root: &Path) -> String {
    git(root, &["-c", "core.quotepath=false", "show", "--name-only", "--format=", "HEAD"])
}

fn keep_snapshots(cx: &mut VisualTestContext, ws: &Entity<Workspace>, fixture: &Fixture) -> Snapshots {
    let folder = fixture.dir.path().join("copies");
    ws.update(cx, |ws, cx| ws.set_snapshot_folder(folder.clone(), SNAPSHOT_TIME, cx));
    Snapshots::open(folder)
}

fn kept(store: &Snapshots, name: &str) -> Vec<String> {
    store.of(&crate::ui_tests::path(name)).unwrap().iter().map(|snapshot| store.text(snapshot).unwrap()).collect()
}

fn refresh(cx: &mut VisualTestContext, ws: &Entity<Workspace>) {
    ws.update(cx, |ws, cx| ws.refresh_git(cx));
    repaint(cx);
}

fn numbered(count: usize) -> String {
    (1..=count).map(|line| format!("line {line}\n")).collect()
}

#[gpui::test]
fn rows_and_titles_stage_and_unstage_and_a_button_opens_the_file(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    fs::write(root.join("a.md"), "edited\n").unwrap();
    fs::write(root.join("Neue Ü note.md"), "new\n").unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    bounds(cx, "git-changes-title");
    assert!(!shown(cx, "git-staged-title"), "no title over an empty list of staged changes");

    click_on(cx, "git-stage-a.md");
    assert_eq!(staged(&root), ["a.md"]);
    bounds(cx, "git-staged-title");
    bounds(cx, "git-staged-kind-M-a.md");
    click_on(cx, "git-unstage-a.md");
    assert!(staged(&root).is_empty());
    bounds(cx, "git-change-a.md");

    click_on(cx, "git-changes-title-stage");
    assert_eq!(staged(&root), ["Neue Ü note.md", "a.md"]);
    bounds(cx, "git-staged-kind-A-Neue Ü note.md");
    click_on(cx, "git-staged-title-unstage");
    assert!(staged(&root).is_empty());

    click_on(cx, "git-open-Neue Ü note.md");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("Neue Ü note.md"));
}

#[gpui::test]
fn commit_takes_the_staged_files_and_the_message_and_amend_changes_the_last(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    for (name, text) in [("a.md", "edited\n"), ("b.md", "other\n"), ("c.md", "third\n")] {
        fs::write(root.join(name), text).unwrap();
    }
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-stage-a.md");
    type_field(cx, "git-message", "Only a");
    click_on(cx, "git-commit");
    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), "Only a");
    assert_eq!(head_files(&root), "a.md");
    assert!(cx.read(|app| ws.read(app).git_message_for_test().read(app).text().is_empty()), "the field empties");

    // "Commit all" takes what is not staged too; an empty field takes the template.
    click_on(cx, "git-stage-b.md");
    click_on(cx, "git-commit-all");
    assert_eq!(head_files(&root), "b.md\nc.md");
    let template = git(&root, &["log", "-1", "--format=%s"]);
    assert!(!template.is_empty() && template != "Only a");

    // "Commit" with nothing staged commits everything.
    fs::write(root.join("d.md"), "fourth\n").unwrap();
    refresh(cx, &ws);
    click_on(cx, "git-commit");
    assert_eq!(head_files(&root), "d.md");
    let count = git(&root, &["rev-list", "--count", "HEAD"]);

    command(cx, "Git: Amend last commit");
    assert_eq!(git(&root, &["rev-list", "--count", "HEAD"]), count);
    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), template, "an amend without a message keeps it");
    type_field(cx, "git-message", "Amended");
    command(cx, "Git: Amend last commit");
    assert_eq!(git(&root, &["log", "-1", "--format=%s"]), "Amended");
    assert_eq!(git(&root, &["rev-list", "--count", "HEAD"]), count);
}

#[gpui::test]
fn discard_asks_first_and_keeps_the_text_in_file_recovery(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    fs::write(root.join("a.md"), "lost words\n").unwrap();
    fs::write(root.join("new ä.md"), "brand new\n").unwrap();
    git(&root, &["add", "--", "new ä.md"]);
    let (ws, cx) = launch(cx, &fixture, false);
    let store = keep_snapshots(cx, &ws, &fixture);
    click_on(cx, "right-tab-git");

    click_on(cx, "git-discard-a.md");
    bounds(cx, "git-dialog-detail");
    click_on(cx, "git-dialog-Cancel");
    assert!(!dialog_open(cx, &ws));
    assert_eq!(disk(&fixture, "a.md"), "lost words\n");
    click_on(cx, "git-discard-a.md");
    click_on(cx, "git-dialog-Discard");
    assert_eq!(disk(&fixture, "a.md"), "original\n");
    assert!(kept(&store, "a.md").contains(&"lost words\n".to_owned()), "the text went to file recovery first");

    // The title of the staged list discards its files, with the keys of the dialog.
    click_on(cx, "git-staged-title-discard");
    press(cx, "escape");
    assert!(!dialog_open(cx, &ws));
    assert!(root.join("new ä.md").exists());
    click_on(cx, "git-staged-title-discard");
    press(cx, "enter");
    assert!(!root.join("new ä.md").exists());
    assert!(staged(&root).is_empty());
    assert!(kept(&store, "new ä.md").contains(&"brand new\n".to_owned()));
}

#[gpui::test]
fn the_difference_stages_unstages_and_discards_a_hunk(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    let original = numbered(20);
    commit_file(&root, "long ä.md", &original, "Long");
    let both = original.replace("line 2\n", "second\n").replace("line 19\n", "nineteenth\n");
    fs::write(root.join("long ä.md"), &both).unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    keep_snapshots(cx, &ws, &fixture);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-change-long ä.md");
    bounds(cx, "git-diff");
    assert!(titles(cx, &ws).contains(&"long ä.md (changes)".to_owned()));
    bounds(cx, "git-hunk-1");
    click_on(cx, "git-diff-layout");
    bounds(cx, "git-line-0");
    click_on(cx, "git-diff-layout");
    bounds(cx, "git-hunk-1");

    click_on(cx, "git-hunk-0-stage");
    let cached = git(&root, &["diff", "--cached"]);
    assert!(cached.contains("+second") && !cached.contains("nineteenth"), "{cached}");
    // Against the index one hunk is left; against the last commit both.
    let tab = "long ä.md (changes)";
    assert_eq!(git_tab(cx, &ws, tab).0, 1);
    click_on(cx, "git-diff-against");
    assert_eq!(git_tab(cx, &ws, tab).0, 2);
    click_on(cx, "git-diff-against");
    assert_eq!(git_tab(cx, &ws, tab).0, 1);

    click_on(cx, "git-hunk-0-discard");
    assert_eq!(disk(&fixture, "long ä.md"), original.replace("line 2\n", "second\n"));
    assert_eq!(git_tab(cx, &ws, tab).0, 0);
    bounds(cx, "git-diff-same");

    click_on(cx, "git-staged-long ä.md");
    assert!(titles(cx, &ws).contains(&"long ä.md (staged)".to_owned()));
    click_on(cx, "git-hunk-0-unstage");
    assert!(staged(&root).is_empty());
    click_on(cx, "git-diff-open");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("long ä.md"));

    // `git:open-diff`: the difference of the active note.
    command(cx, "Git: Open diff");
    bounds(cx, "git-hunk-0");
}

#[gpui::test]
fn a_picture_shows_both_versions_and_crlf_lines_stage(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    fs::write(root.join("pic.png"), b"\x89PNG\r\n\x1a\nold").unwrap();
    commit_file(&root, "crlf.md", "one\r\ntwo\r\nthree\r\n", "Pictures and CRLF");
    git(&root, &["add", "pic.png"]);
    git(&root, &["commit", "-qm", "Picture"]);
    fs::write(root.join("pic.png"), b"\x89PNG\r\n\x1a\nnew").unwrap();
    fs::write(root.join("crlf.md"), "one\r\n2\r\nthree\r\n").unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-change-pic.png");
    assert!(
        shown(cx, "git-picture-old"),
        "{:?} {:?} {:?} {:?}",
        cx.read(|app| ws.read(app).git_tabs_for_test()),
        titles(cx, &ws),
        active_path(cx, &ws),
        staged(&root)
    );
    bounds(cx, "git-picture-new");

    click_on(cx, "git-change-crlf.md");
    click_on(cx, "git-hunk-0-stage");
    assert_eq!(git(&root, &["show", ":crlf.md"]), "one\r\n2\r\nthree");
}

#[gpui::test]
fn a_conflict_opens_with_ours_theirs_and_both_per_place(cx: &mut TestAppContext) {
    let fixture = repo(true, enabled_config());
    let root = fixture.root.clone();
    // Git joins conflicts with few lines between them to one: eight lines keep three places.
    let same = "x\n".repeat(8);
    let base = format!("1\n{same}2\n{same}3\n");
    commit_file(&root, "c.md", &base, "Base");
    git(&root, &["push", "-q"]);
    clone_remote(&fixture);
    let clone = fixture.dir.path().join("clone");
    commit_file(&clone, "c.md", &base.replace('1', "t1").replace('2', "t2").replace('3', "t3"), "Theirs");
    git(&clone, &["push", "-q"]);
    commit_file(&root, "c.md", &base.replace('1', "o1").replace('2', "o2").replace('3', "o3"), "Ours");
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-pull");
    click_on(cx, "git-change-c.md");
    assert!(
        shown(cx, "git-conflict-2"),
        "{:?} {:?} {:?} {:?}",
        cx.read(|app| ws.read(app).git_tabs_for_test()),
        titles(cx, &ws),
        active_path(cx, &ws),
        status(cx, &ws)
    );
    let tab = "c.md (changes)";
    assert_eq!(git_tab(cx, &ws, tab).1, 3);
    click_on(cx, "git-conflict-0-ours");
    assert_eq!(git_tab(cx, &ws, tab).1, 2);
    click_on(cx, "git-conflict-0-theirs");
    click_on(cx, "git-conflict-0-both");
    assert_eq!(git_tab(cx, &ws, tab).1, 0);
    assert_eq!(disk(&fixture, "c.md"), format!("o1\n{same}t2\n{same}o3\nt3\n"));
}

#[gpui::test]
fn what_file_recovery_cannot_keep_is_lost_only_after_a_question(cx: &mut TestAppContext) {
    let mut config = enabled_config();
    config.recovery.on = false;
    let fixture = repo(false, config);
    let root = fixture.root.clone();
    fs::write(root.join("a.md"), "changed\n").unwrap();
    fs::write(root.join("new.md"), "new\n").unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-discard-a.md");
    assert_eq!(dialog_detail(cx, &ws), "The changes of a.md are lost for good: file recovery is off.");
    press(cx, "escape");
    click_on(cx, "git-changes-title-discard");
    assert_eq!(dialog_detail(cx, &ws), "The changes of 2 files are lost, 2 of them for good: file recovery is off.");
    press(cx, "escape");

    // One hunk asks as well, and "Cancel" keeps the text.
    click_on(cx, "git-change-a.md");
    click_on(cx, "git-hunk-0-discard");
    assert!(dialog_open(cx, &ws));
    click_on(cx, "git-dialog-Cancel");
    assert_eq!(disk(&fixture, "a.md"), "changed\n");
    click_on(cx, "git-hunk-0-discard");
    click_on(cx, "git-dialog-Discard");
    assert_eq!(disk(&fixture, "a.md"), "original\n");
}

#[gpui::test]
fn a_picture_is_lost_only_after_a_question(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    fs::write(fixture.root.join("pic.png"), b"\x89PNG\r\n\x1a\nnew").unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    keep_snapshots(cx, &ws, &fixture);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-discard-pic.png");
    assert_eq!(dialog_detail(cx, &ws), "The changes of pic.png are lost for good: file recovery keeps only texts.");
}

#[gpui::test]
fn a_conflict_never_overwrites_a_text_that_changed_meanwhile(cx: &mut TestAppContext) {
    let fixture = repo(true, enabled_config());
    let root = fixture.root.clone();
    commit_file(&root, "c.md", "1\n", "Base");
    git(&root, &["push", "-q"]);
    clone_remote(&fixture);
    let clone = fixture.dir.path().join("clone");
    commit_file(&clone, "c.md", "theirs\n", "Theirs");
    git(&clone, &["push", "-q"]);
    commit_file(&root, "c.md", "ours\n", "Ours");
    let (_, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-pull");
    click_on(cx, "git-change-c.md");
    bounds(cx, "git-conflict-0");
    let edited = format!("{}a line of the user\n", disk(&fixture, "c.md"));
    fs::write(root.join("c.md"), &edited).unwrap();
    click_on(cx, "git-conflict-0-ours");
    assert_eq!(disk(&fixture, "c.md"), edited, "the text of the user stays");
    // The tab has the new text now: the same click solves the conflict and keeps the line.
    click_on(cx, "git-conflict-0-ours");
    assert_eq!(disk(&fixture, "c.md"), "ours\na line of the user\n");
}

#[gpui::test]
fn the_history_reads_pages_opens_a_commit_its_file_and_restores_a_version(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    commit_file(&root, "a.md", "second\n", "Second");
    for index in 0..120 {
        git(&root, &["commit", "-q", "--allow-empty", "-m", &format!("Empty {index}")]);
    }
    let first = git(&root, &["rev-list", "--max-parents=0", "HEAD"]);
    let second = git(&root, &["rev-parse", "HEAD~120"]);
    let (ws, cx) = launch(cx, &fixture, false);
    keep_snapshots(cx, &ws, &fixture);
    command(cx, "Git history");
    bounds(cx, "git-history");
    let history = |cx: &mut VisualTestContext| cx.read(|app| ws.read(app).git_history_for_test());
    assert_eq!(history(cx).0, 100, "the first page");
    let label = bounds(cx, "git-ref-HEAD -> main");
    assert!(label.right() <= bounds(cx, "git-history").right(), "a branch does not leave the panel: {label:?}");
    assert!(label.size.width > px(40.), "the name of the branch can be read: {label:?}");
    assert!(!history(cx).1);

    let to_end = |cx: &mut VisualTestContext| {
        let position = bounds(cx, "git-history").center();
        cx.simulate_event(ScrollWheelEvent {
            position,
            delta: ScrollDelta::Pixels(point(px(0.), px(-100_000.))),
            modifiers: Modifiers::none(),
            touch_phase: TouchPhase::Moved,
        });
        repaint(cx);
    };
    to_end(cx);
    assert_eq!(history(cx).0, 122, "the next page comes while scrolling");
    assert!(history(cx).1);
    to_end(cx);

    click_on(cx, &format!("git-commit-{second}"));
    assert_eq!(history(cx).2.as_deref(), Some(second.as_str()));
    to_end(cx);
    click_on(cx, &format!("git-commit-file-{second}-a.md"));
    bounds(cx, "git-hunk-0");
    click_on(cx, &format!("git-commit-{first}"));
    to_end(cx);
    click_on(cx, &format!("git-commit-file-{first}-a.md"));
    click_on(cx, "git-diff-version");
    assert!(titles(cx, &ws).contains(&format!("a.md ({})", first.get(..7).unwrap())));
    click_on(cx, "git-version-restore");
    assert_eq!(disk(&fixture, "a.md"), "original\n");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    // A second click on an open commit closes it.
    click_on(cx, "right-tab-git-history");
    to_end(cx);
    click_on(cx, &format!("git-commit-{first}"));
    assert_eq!(history(cx).2, None);
}

#[gpui::test]
fn the_file_history_follows_a_rename(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    commit_file(&root, "old name.md", "one\n", "Add");
    git(&root, &["mv", "old name.md", "neu ä.md"]);
    git(&root, &["commit", "-qm", "Rename"]);
    commit_file(&root, "neu ä.md", "one\ntwo\n", "Edit");
    let added = git(&root, &["rev-parse", "HEAD~2"]);
    let (root_view, cx) = start(cx, &fixture, Launch { open: vec!["neu ä.md".to_owned()], ..opening(&fixture) });
    let ws = workspace(cx, &root_view);
    repaint(cx);
    command(cx, "Git: Show file history");
    bounds(cx, "git-history-file");
    assert_eq!(cx.read(|app| ws.read(app).git_history_for_test()).0, 3);
    click_on(cx, &format!("git-commit-{added}"));
    assert!(titles(cx, &ws).contains(&format!("old name.md ({})", added.get(..7).unwrap())), "{:?}", titles(cx, &ws));
    bounds(cx, "git-hunk-0");
    click_on(cx, "git-history-all");
    assert_eq!(cx.read(|app| ws.read(app).git_history_for_test()).0, 4);
}

fn note_editor(cx: &TestAppContext, ws: &Entity<Workspace>) -> Entity<Editor> {
    cx.read(|app| {
        let ws = ws.read(app);
        match ws.active.and_then(|index| ws.tabs.get(index)) {
            Some(Tab { kind: TabKind::Note(editor), .. }) => editor.clone(),
            _ => panic!("no note is active"),
        }
    })
}

#[gpui::test]
fn line_authorship_names_author_and_date_and_opens_the_commit(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let head = git(&fixture.root, &["rev-parse", "HEAD"]);
    let (ws, cx) = launch(cx, &fixture, true);
    input(cx, "new line\n");
    command(cx, "Git: Toggle line authorship");
    assert!(cx.read(|app| ws.read(app).authorship_on_for_test()));
    let editor = note_editor(cx, &ws);
    let notes = |cx: &mut VisualTestContext| {
        cx.read(|app| {
            editor
                .read(app)
                .line_notes()
                .iter()
                .map(|note| (note.lines.clone(), note.label.clone()))
                .collect::<Vec<_>>()
        })
    };
    let shown_notes = notes(cx);
    assert_eq!(shown_notes.len(), 2, "{shown_notes:?}");
    assert_eq!(shown_notes[0], (0..1, "Not committed yet".to_owned()));
    assert_eq!(shown_notes[1].0, 1..2);
    assert!(shown_notes[1].1.starts_with("Olivine Test · "), "{shown_notes:?}");

    editor.update(cx, |_, cx| cx.emit(EditorEvent::LineNoteClicked(1)));
    repaint(cx);
    assert_eq!(cx.read(|app| ws.read(app).git_history_for_test()).2.as_deref(), Some(head.as_str()));
    bounds(cx, &format!("git-commit-{head}"));
    editor.update(cx, |_, cx| cx.emit(EditorEvent::LineNoteClicked(0)));
    repaint(cx);
    assert_eq!(status(cx, &ws).as_deref(), Some("Not committed yet"));

    command(cx, "Git: Toggle line authorship");
    assert!(notes(cx).is_empty());
}

#[gpui::test]
fn branches_are_created_switched_merged_renamed_deleted_and_published(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    let current = |root: &Path| git(root, &["branch", "--show-current"]);
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "status-git-branch");
    bounds(cx, "git-dialog-rows");
    click_on(cx, "git-dialog-New branch");
    bounds(cx, "git-dialog-field");
    input(cx, "feature-ä");
    press(cx, "enter");
    assert_eq!(current(&root), "feature-ä");
    commit_file(&root, "a.md", "feature\n", "Feature");

    click_on(cx, "status-git-branch");
    click_on(cx, "git-dialog-row-1-Switch");
    assert_eq!(current(&root), "main");
    assert_eq!(disk(&fixture, "a.md"), "original\n");

    // A change in the way stops the switch and is named.
    fs::write(root.join("a.md"), "in the way\n").unwrap();
    click_on(cx, "status-git-branch");
    click_on(cx, "git-dialog-row-0-Switch");
    assert_eq!(current(&root), "main");
    let said = status(cx, &ws).unwrap_or_default();
    assert!(said.contains("cannot be switched") && said.contains("a.md"), "{said}");
    fs::write(root.join("a.md"), "original\n").unwrap();

    click_on(cx, "status-git-branch");
    click_on(cx, "git-dialog-row-0-Merge");
    assert_eq!(disk(&fixture, "a.md"), "feature\n");

    click_on(cx, "status-git-branch");
    click_on(cx, "git-dialog-row-0-Rename");
    input(cx, "done");
    press(cx, "enter");
    assert_eq!(git(&root, &["branch", "--list", "done", "--format=%(refname:short)"]), "done");

    click_on(cx, "status-git-branch");
    click_on(cx, "git-dialog-row-0-Delete");
    bounds(cx, "git-dialog-detail");
    click_on(cx, "git-dialog-Delete");
    assert_eq!(git(&root, &["branch", "--format=%(refname:short)"]), "main");

    click_on(cx, "status-git-branch");
    click_on(cx, "git-dialog-row-0-Publish");
    let remote = fixture.dir.path().join("remote.git");
    assert_eq!(git(&remote, &["rev-parse", "main"]), git(&root, &["rev-parse", "HEAD"]));
    assert_eq!(git(&root, &["rev-parse", "--abbrev-ref", "main@{upstream}"]), "origin/main");

    click_on(cx, "status-git-branch");
    press(cx, "escape");
    assert!(!dialog_open(cx, &ws));
    command(cx, "Git: Branches");
    bounds(cx, "git-dialog-rows");
}

#[gpui::test]
fn clone_from_the_palette_shows_progress_and_opens_the_vault(cx: &mut TestAppContext) {
    let fixture = repo(true, enabled_config());
    let (ws, cx) = launch(cx, &fixture, false);
    let windows = cx.update(|_, app| app.windows().len());
    command(cx, "Clone a repository");
    bounds(cx, "clone-dialog");
    click_on(cx, "clone-start");
    bounds(cx, "clone-error");

    let remote = fixture.dir.path().join("remote.git");
    let target = fixture.dir.path().join("cloned ä");
    type_field(cx, "clone-url", remote.to_str().unwrap());
    type_field(cx, "clone-folder", target.to_str().unwrap());
    click_on(cx, "clone-start");
    bounds(cx, "clone-progress");
    wait_until(cx, "the end of the clone", |cx| !dialog_open(cx, &ws));
    assert_eq!(fs::read_to_string(target.join("a.md")).unwrap(), "original\n");
    assert_eq!(cx.update(|_, app| app.windows().len()), windows + 1, "the cloned vault opens");

    command(cx, "Clone a repository");
    type_field(cx, "clone-url", fixture.dir.path().join("nothing here").to_str().unwrap());
    type_field(cx, "clone-folder", fixture.dir.path().join("second").to_str().unwrap());
    click_on(cx, "clone-start");
    wait_until(cx, "the error", |cx| cx.read(|app| ws.read(app).clone_error_for_test(app)).is_some());
    assert!(!fixture.dir.path().join("second").exists(), "a failed clone leaves no folder");
    click_on(cx, "clone-cancel");
    assert!(!dialog_open(cx, &ws));
}

fn allow_local_submodules() -> Vec<(String, String)> {
    [("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "protocol.file.allow"), ("GIT_CONFIG_VALUE_0", "always")]
        .into_iter()
        .map(|(key, value)| (key.to_owned(), value.to_owned()))
        .collect()
}

#[gpui::test]
fn submodules_are_listed_initialized_updated_and_synced(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    let source = fixture.dir.path().join("source");
    fs::create_dir(&source).unwrap();
    git(&source, &["init", "-q", "-b", "main"]);
    author(&source);
    commit_file(&source, "inner.md", "inner\n", "Inner");
    let bare = fixture.dir.path().join("source.git");
    git(fixture.dir.path(), &["clone", "-q", "--bare", "source", "source.git"]);
    git(&source, &["remote", "add", "origin", bare.to_str().unwrap()]);
    git(&root, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", bare.to_str().unwrap(), "sub"]);
    git(&root, &["commit", "-qm", "Add sub"]);
    git(&root, &["submodule", "deinit", "-q", "sub"]);
    assert!(!root.join("sub/inner.md").exists());
    let (ws, cx) = launch(cx, &fixture, false);
    ws.update(cx, |ws, _| ws.git.env_for_test = allow_local_submodules());
    click_on(cx, "right-tab-git");
    bounds(cx, "git-submodules-title");
    bounds(cx, "git-submodule-sub");

    click_on(cx, "git-submodules-init");
    assert_eq!(fs::read_to_string(root.join("sub/inner.md")).unwrap(), "inner\n");
    commit_file(&source, "inner.md", "newer\n", "Newer");
    git(&source, &["push", "-q", "origin", "main"]);
    click_on(cx, "git-submodules-update");
    assert_eq!(fs::read_to_string(root.join("sub/inner.md")).unwrap(), "newer\n");

    git_settings(cx);
    click_on(cx, "settings-git-submodules");
    let saved: serde_json::Value = serde_json::from_str(&disk(&fixture, ".olivin/config.json")).unwrap();
    assert_eq!(saved["git"]["submodules"].as_bool(), Some(true));
    let sub = root.join("sub");
    author(&sub);
    git(&sub, &["switch", "-q", "main"]);
    git(&sub, &["merge", "-q", "--ff-only", "origin/main"]);
    fs::write(sub.join("inner.md"), "changed in the vault\n").unwrap();
    cx.update(|window, app| window.dispatch_action(Box::new(actions::GitSync), app));
    repaint(cx);
    assert_eq!(git(&bare, &["show", "main:inner.md"]), "changed in the vault");
    assert_eq!(git(&root, &["status", "--porcelain"]), "", "the vault commits the new state of the submodule");
}

const SECRET: &str = "pw Ö\"7\" secret";

/// Every file under `folder` that holds `needle`.
fn files_holding(folder: &Path, needle: &[u8]) -> Vec<std::path::PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if fs::read(&path).is_ok_and(|bytes| bytes.windows(needle.len()).any(|window| window == needle)) {
                found.push(path);
            }
        }
    }
    found
}

/// What the program does when Git starts it as `GIT_ASKPASS` (`root::git_askpass`), on a thread of its own.
fn asking(address: &str, prompt: &'static str) -> std::sync::mpsc::Receiver<Option<String>> {
    let (send, receive) = std::sync::mpsc::channel();
    let address = address.to_owned();
    std::thread::spawn(move || send.send(olivin_vault::askpass_client(&address, prompt)));
    receive
}

#[track_caller]
fn answered(receive: &std::sync::mpsc::Receiver<Option<String>>) -> Option<String> {
    receive.recv_timeout(Duration::from_secs(10)).expect("the helper got no answer in time")
}

#[gpui::test]
fn the_password_dialog_answers_git_and_the_password_goes_nowhere(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    // Git's own helper, in the test folder, takes what "Remember" hands over.
    let store = fixture.dir.path().join("credentials");
    git(&root, &["config", "credential.helper", ""]);
    let helper = format!("store --file '{}'", store.to_string_lossy().replace('\\', "/"));
    git(&root, &["config", "--add", "credential.helper", &helper]);
    let (ws, cx) = launch(cx, &fixture, false);
    let env = ws.update(cx, |ws, cx| ws.git_ask_env_for_test(cx));
    let address = env.iter().find(|(key, _)| key == olivin_vault::ASKPASS).map(|(_, value)| value.clone()).unwrap();
    let ask = |prompt: &'static str| asking(&address, prompt);

    let name = ask("Username for 'https://example.com': ");
    wait_until(cx, "the question for the name", |cx| dialog_open(cx, &ws));
    assert!(!shown(cx, "git-dialog-remember"), "a name is no secret");
    input(cx, "me");
    click_on(cx, "git-dialog-OK");
    assert_eq!(answered(&name).as_deref(), Some("me"));

    let password = ask("Password for 'https://me@example.com': ");
    wait_until(cx, "the question for the password", |cx| dialog_open(cx, &ws));
    bounds(cx, "git-dialog-remember");
    input(cx, SECRET);
    click_on(cx, "git-dialog-remember");
    click_on(cx, "git-dialog-OK");
    assert_eq!(answered(&password).as_deref(), Some(SECRET));
    assert_eq!(cx.read(|app| ws.read(app).git_remembered_for_test()), (Some("me".to_owned()), true));

    let cancelled = ask("Password for 'https://me@example.com': ");
    wait_until(cx, "the next question", |cx| dialog_open(cx, &ws));
    click_on(cx, "git-dialog-Cancel");
    assert_eq!(answered(&cancelled), None, "Cancel gives Git no answer");

    // The run ended well: "Remember" hands the password to Git's helper.
    ws.update(cx, |ws, cx| {
        ws.set_git_busy_for_test(false);
        ws.end_git_asks(&root, true, cx);
    });
    repaint(cx);
    let stored = fs::read_to_string(&store).unwrap();
    assert!(stored.contains("me:") && stored.contains("example.com"), "{stored}");
    assert_eq!(files_holding(fixture.dir.path(), SECRET.as_bytes()), Vec::<std::path::PathBuf>::new());

    // Without "Remember" the helper forgets it again.
    let env = ws.update(cx, |ws, cx| ws.git_ask_env_for_test(cx));
    let address = env.iter().find(|(key, _)| key == olivin_vault::ASKPASS).map(|(_, value)| value.clone()).unwrap();
    let again = asking(&address, "Password for 'https://me@example.com': ");
    wait_until(cx, "the question again", |cx| dialog_open(cx, &ws));
    input(cx, SECRET);
    press(cx, "enter");
    assert_eq!(answered(&again).as_deref(), Some(SECRET));
    ws.update(cx, |ws, cx| {
        ws.set_git_busy_for_test(false);
        ws.end_git_asks(&root, true, cx);
    });
    repaint(cx);
    assert!(!fs::read_to_string(&store).unwrap().contains("example.com"));

    // Nowhere: not in a file of the test folders, not in the status bar.
    assert!(files_holding(fixture.dir.path(), SECRET.as_bytes()).is_empty());
    assert!(files_holding(fixture.dir.path(), b"secret").is_empty());
    assert!(!status(cx, &ws).unwrap_or_default().contains("secret"));
}

// The corrections of the review of delivery 1.

fn pulled_conflict(base: &str, ours: &str, theirs: &str) -> Fixture {
    let fixture = repo(true, enabled_config());
    commit_file(&fixture.root, "c.md", base, "Base");
    git(&fixture.root, &["push", "-q"]);
    clone_remote(&fixture);
    let clone = fixture.dir.path().join("clone");
    commit_file(&clone, "c.md", theirs, "Theirs");
    git(&clone, &["push", "-q"]);
    commit_file(&fixture.root, "c.md", ours, "Ours");
    fixture
}

fn blob(root: &Path, revision: &str, path: &str) -> String {
    String::from_utf8(Git::new(root).show(revision, path).unwrap()).unwrap()
}

fn ask_of(server: &AskServer, prompt: &'static str) -> (Ask, std::sync::mpsc::Receiver<Option<String>>) {
    let env = server.env(Path::new("olivin")).unwrap();
    let address = env.iter().find(|(key, _)| key == olivin_vault::ASKPASS).map(|(_, value)| value.clone()).unwrap();
    let receive = asking(&address, prompt);
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        if let Some(ask) = server.next() {
            return (ask, receive);
        }
        assert!(Instant::now() < deadline, "no question came");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[gpui::test]
fn corr_a_version_that_was_not_read_cannot_be_restored(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    commit_file(&root, "b.md", "to be deleted\n", "Add b");
    git(&root, &["rm", "-q", "b.md"]);
    git(&root, &["commit", "-qm", "Delete b"]);
    let head = git(&root, &["rev-parse", "HEAD"]);
    let (_, cx) = launch(cx, &fixture, false);
    command(cx, "Git history");
    click_on(cx, &format!("git-commit-{head}"));
    click_on(cx, &format!("git-commit-file-{head}-b.md"));
    click_on(cx, "git-diff-version");
    bounds(cx, "git-diff-error");
    assert!(!shown(cx, "git-version-restore"));
}

#[gpui::test]
fn corr_a_renamed_file_is_unstaged_and_discarded_with_both_names(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    commit_file(&root, "old.md", "text of the note\n", "Add");
    git(&root, &["mv", "old.md", "new.md"]);
    let (ws, cx) = launch(cx, &fixture, false);
    keep_snapshots(cx, &ws, &fixture);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-unstage-new.md");
    assert!(staged(&root).is_empty(), "{:?}", staged(&root));
    git(&root, &["add", "-A", "--", "old.md", "new.md"]);
    refresh(cx, &ws);
    click_on(cx, "git-discard-new.md");
    click_on(cx, "git-dialog-Discard");
    assert_eq!(disk(&fixture, "old.md"), "text of the note\n");
    assert!(!root.join("new.md").exists());
    assert_eq!(git(&root, &["status", "--porcelain", "--", "old.md", "new.md"]), "");
}

#[gpui::test]
fn corr_a_heading_underline_in_a_conflict_is_not_taken_apart(cx: &mut TestAppContext) {
    let fixture = pulled_conflict("t\n", "Title\n=======\n", "theirs\n");
    let (_, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-pull");
    click_on(cx, "git-change-c.md");
    bounds(cx, "git-conflict-0-unclear");
    assert!(!shown(cx, "git-conflict-0-ours"));
}

#[gpui::test]
fn corr_the_password_of_a_clone_has_the_keyboard_and_the_address_gets_it_back(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let (ws, cx) = launch(cx, &fixture, false);
    command(cx, "Clone a repository");
    type_field(cx, "clone-url", "address");
    let dialog = cx.read(|app| ws.read(app).clone_dialog_for_test()).unwrap();
    let server = AskServer::start().unwrap();
    let (ask, answer) = ask_of(&server, "Password for 'https://me@example.com': ");
    cx.update(|window, app| dialog.update(app, |dialog, cx| dialog.ask_for_test(ask, window, cx)));
    repaint(cx);
    input(cx, SECRET);
    assert_eq!(cx.read(|app| dialog.read(app).address_for_test(app)), "address");
    press(cx, "enter");
    assert_eq!(answered(&answer).as_deref(), Some(SECRET));
    input(cx, "x");
    assert_eq!(cx.read(|app| dialog.read(app).address_for_test(app)), "addressx");
}

#[gpui::test]
fn corr_a_staged_discard_keeps_the_staged_text_too(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    fs::write(root.join("a.md"), "staged words\n").unwrap();
    git(&root, &["add", "a.md"]);
    fs::write(root.join("a.md"), "later words\n").unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    let store = keep_snapshots(cx, &ws, &fixture);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-staged-title-discard");
    click_on(cx, "git-dialog-Discard");
    assert_eq!(disk(&fixture, "a.md"), "original\n");
    let kept = kept(&store, "a.md");
    assert!(kept.contains(&"staged words\n".to_owned()) && kept.contains(&"later words\n".to_owned()), "{kept:?}");
}

#[gpui::test]
fn corr_commit_refuses_staged_conflict_markers(cx: &mut TestAppContext) {
    let fixture = pulled_conflict("1\n", "ours\n", "theirs\n");
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-pull");
    let head = git(&fixture.root, &["rev-parse", "HEAD"]);
    click_on(cx, "git-changes-title-stage");
    click_on(cx, "git-commit");
    assert_eq!(git(&fixture.root, &["rev-parse", "HEAD"]), head);
    let said = status(cx, &ws).unwrap_or_default();
    assert!(said.contains("Conflict markers left in c.md"), "{said}");
}

#[gpui::test]
fn corr_hunks_work_at_the_end_of_a_file_without_a_line_break(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    let cases = [("one.md", "a\nb", "a\nb\nc"), ("two.md", "a\nb\n", "a\nc"), ("three.md", "a\nb", "a\nc\n")];
    for (name, old, _) in cases {
        commit_file(&root, name, old, "Add");
    }
    for (name, _, new) in cases {
        fs::write(root.join(name), new).unwrap();
    }
    let (ws, cx) = launch(cx, &fixture, false);
    keep_snapshots(cx, &ws, &fixture);
    click_on(cx, "right-tab-git");
    for (name, old, new) in cases {
        click_on(cx, &format!("git-change-{name}"));
        click_on(cx, "git-hunk-0-stage");
        assert_eq!(blob(&root, "", name), new, "stage {name}: {:?}", status(cx, &ws));
        click_on(cx, &format!("git-staged-{name}"));
        click_on(cx, "git-hunk-0-unstage");
        assert_eq!(blob(&root, "", name), old, "unstage {name}: {:?}", status(cx, &ws));
        click_on(cx, &format!("git-change-{name}"));
        click_on(cx, "git-hunk-0-discard");
        assert_eq!(disk(&fixture, name), old, "discard {name}: {:?}", status(cx, &ws));
    }
}

#[gpui::test]
fn corr_a_text_file_that_recovery_does_not_keep_is_discarded_after_the_question(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    commit_file(&root, "x.json", "{}\n", "Json");
    fs::write(root.join("x.json"), "{\"a\": 1}\n").unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    keep_snapshots(cx, &ws, &fixture);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-discard-x.json");
    assert_eq!(
        dialog_detail(cx, &ws),
        "The changes of x.json are lost for good: file recovery does not keep files of this kind."
    );
    click_on(cx, "git-dialog-Discard");
    assert_eq!(disk(&fixture, "x.json"), "{}\n");
}

#[gpui::test]
fn corr_a_click_on_a_change_reads_its_difference_again(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    let original = numbered(20);
    commit_file(&root, "long.md", &original, "Long");
    let once = original.replace("line 2\n", "second\n");
    fs::write(root.join("long.md"), &once).unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-change-long.md");
    assert_eq!(git_tab(cx, &ws, "long.md (changes)").0, 1);
    fs::write(root.join("long.md"), once.replace("line 19\n", "nineteenth\n")).unwrap();
    click_on(cx, "git-change-long.md");
    assert_eq!(git_tab(cx, &ws, "long.md (changes)").0, 2);
}

#[gpui::test]
fn corr_an_open_difference_becomes_a_conflict_after_the_run(cx: &mut TestAppContext) {
    let fixture = pulled_conflict("1\n", "1\n2\n", "theirs\n");
    fs::write(fixture.root.join("c.md"), "ours\n").unwrap();
    let (_, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-change-c.md");
    click_on(cx, "git-commit-all");
    click_on(cx, "git-pull");
    bounds(cx, "git-conflict-0");
}

#[gpui::test]
fn corr_a_sync_tells_the_conflicts(cx: &mut TestAppContext) {
    let fixture = repo(true, enabled_config());
    clone_remote(&fixture);
    push_from_clone(&fixture, "change from the clone\n");
    fs::write(fixture.root.join("a.md"), "change from the vault\n").unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-sync");
    assert_eq!(status(cx, &ws).as_deref(), Some("Git: the pull left conflicts in a.md"));
    click_on(cx, "git-pull");
    assert_eq!(status(cx, &ws).as_deref(), Some("Git: the pull left conflicts in a.md"));
}

#[gpui::test]
fn corr_a_passphrase_that_cannot_be_remembered_is_told(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    let (ws, cx) = launch(cx, &fixture, false);
    let env = ws.update(cx, |ws, cx| ws.git_ask_env_for_test(cx));
    let address = env.iter().find(|(key, _)| key == olivin_vault::ASKPASS).map(|(_, value)| value.clone()).unwrap();
    let passphrase = asking(&address, "Enter passphrase for key '/home/me/.ssh/id_ed25519': ");
    wait_until(cx, "the question", |cx| dialog_open(cx, &ws));
    input(cx, SECRET);
    click_on(cx, "git-dialog-remember");
    click_on(cx, "git-dialog-OK");
    assert_eq!(answered(&passphrase).as_deref(), Some(SECRET));
    ws.update(cx, |ws, cx| {
        ws.set_git_busy_for_test(false);
        ws.end_git_asks(&root, true, cx);
    });
    repaint(cx);
    let said = status(cx, &ws).unwrap_or_default();
    assert!(said.starts_with("Git: the password was not remembered"), "{said}");
}

#[gpui::test]
fn corr_a_clone_says_that_the_passphrase_was_not_remembered(cx: &mut TestAppContext) {
    let fixture = repo(true, enabled_config());
    let (ws, cx) = launch(cx, &fixture, false);
    let windows = cx.update(|_, app| app.windows().len());
    command(cx, "Clone a repository");
    type_field(cx, "clone-url", fixture.dir.path().join("remote.git").to_str().unwrap());
    type_field(cx, "clone-folder", fixture.dir.path().join("cloned").to_str().unwrap());
    let dialog = cx.read(|app| ws.read(app).clone_dialog_for_test()).unwrap();
    let server = AskServer::start().unwrap();
    let (ask, answer) = ask_of(&server, "Enter passphrase for key '/home/me/.ssh/id_ed25519': ");
    cx.update(|window, app| dialog.update(app, |dialog, cx| dialog.ask_for_test(ask, window, cx)));
    repaint(cx);
    click_on(cx, "clone-remember");
    click_on(cx, "clone-answer");
    answered(&answer);
    click_on(cx, "clone-start");
    wait_until(cx, "the message", |cx| cx.read(|app| ws.read(app).clone_error_for_test(app)).is_some());
    let said = cx.read(|app| ws.read(app).clone_error_for_test(app)).unwrap();
    assert!(said.starts_with("Cloned, but the password was not remembered"), "{said}");
    click_on(cx, "clone-cancel");
    assert!(!dialog_open(cx, &ws));
    assert_eq!(cx.update(|_, app| app.windows().len()), windows + 1);
}

#[gpui::test]
fn corr_a_long_line_of_a_difference_wraps(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    commit_file(&root, "w.md", "short\nsecond\n", "Add");
    fs::write(root.join("w.md"), format!("short\n{}\n", "a long paragraph ".repeat(60))).unwrap();
    let (_, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-change-w.md");
    let width = bounds(cx, "git-diff").size.width;
    for (long, layout) in [("git-line-2", "one column"), ("git-line-1", "side by side")] {
        let (short, long) = (bounds(cx, "git-line-0").size, bounds(cx, long).size);
        assert!(long.height > short.height * 2. && long.width <= width, "{layout}: {short:?} {long:?} {width:?}");
        click_on(cx, "git-diff-layout");
    }
}

#[gpui::test]
fn corr_the_file_history_compares_a_rename_with_the_old_path(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    commit_file(&root, "old name.md", "one\ntwo\n", "Add");
    git(&root, &["mv", "old name.md", "neu.md"]);
    git(&root, &["commit", "-qm", "Rename"]);
    let renamed = git(&root, &["rev-parse", "HEAD"]);
    let (root_view, cx) = start(cx, &fixture, Launch { open: vec!["neu.md".to_owned()], ..opening(&fixture) });
    let ws = workspace(cx, &root_view);
    repaint(cx);
    command(cx, "Git: Show file history");
    click_on(cx, &format!("git-commit-{renamed}"));
    assert_eq!(git_tab(cx, &ws, &format!("neu.md ({})", renamed.get(..7).unwrap())).0, 0);
}

#[gpui::test]
fn corr_no_hunk_buttons_against_the_last_commit_while_a_part_is_staged(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    let original = numbered(20);
    commit_file(&root, "long.md", &original, "Long");
    let once = original.replace("line 2\n", "second\n");
    fs::write(root.join("long.md"), &once).unwrap();
    git(&root, &["add", "long.md"]);
    fs::write(root.join("long.md"), once.replace("line 19\n", "nineteenth\n")).unwrap();
    let (_, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-change-long.md");
    click_on(cx, "git-diff-against");
    bounds(cx, "git-hunk-1");
    assert!(!shown(cx, "git-hunk-1-stage") && !shown(cx, "git-hunk-1-discard"));
}

#[gpui::test]
fn corr_the_message_stays_without_a_commit_and_words_typed_during_a_run_stay(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    assert!(bounds(cx, "git-message").size.height >= px(24.), "the field has room for a line");
    type_field(cx, "git-message", "Nothing yet");
    click_on(cx, "git-commit");
    let message =
        |cx: &mut VisualTestContext| cx.read(|app| ws.read(app).git_message_for_test().read(app).text().to_owned());
    assert_eq!(message(cx), "Nothing yet");

    fs::write(fixture.root.join("a.md"), "changed\n").unwrap();
    cx.update(|window, app| window.dispatch_action(Box::new(actions::GitCommit), app));
    let field = cx.read(|app| ws.read(app).git_message_for_test().clone());
    field.update(cx, |field, cx| field.set_text("Nothing yet, more".to_owned(), cx));
    repaint(cx);
    assert_eq!(git(&fixture.root, &["log", "-1", "--format=%s"]), "Nothing yet");
    assert_eq!(message(cx), "Nothing yet, more");
}

#[gpui::test]
fn corr_a_failed_list_and_a_refused_action_are_told(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    ws.update(cx, |ws, _| ws.set_git_busy_for_test(true));
    click_on(cx, "git-pull");
    assert_eq!(status(cx, &ws).as_deref(), Some("Git: not done while another operation is running."));
    ws.update(cx, |ws, cx| ws.fail_git_list_for_test(cx));
    repaint(cx);
    bounds(cx, "git-list-error");
}

#[gpui::test]
fn corr_switch_on_a_remote_branch_goes_to_its_local_branch(cx: &mut TestAppContext) {
    let fixture = repo(true, enabled_config());
    let root = fixture.root.clone();
    git(&root, &["switch", "-q", "-c", "x"]);
    git(&root, &["push", "-qu", "origin", "x"]);
    git(&root, &["switch", "-q", "main"]);
    let (ws, cx) = launch(cx, &fixture, false);
    click_on(cx, "status-git-branch");
    // main, x, origin/main, origin/x.
    click_on(cx, "git-dialog-row-3-Switch");
    assert_eq!(git(&root, &["branch", "--show-current"]), "x", "{:?}", status(cx, &ws));
}

#[gpui::test]
fn corr_unstaging_the_hunk_of_a_new_file_leaves_nothing_staged(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    fs::write(root.join("new.md"), "new\n").unwrap();
    git(&root, &["add", "new.md"]);
    let (_, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-staged-new.md");
    click_on(cx, "git-hunk-0-unstage");
    assert_eq!(git(&root, &["ls-files", "--", "new.md"]), "");
    assert_eq!(disk(&fixture, "new.md"), "new\n");
}

#[gpui::test]
fn corr_hunks_keep_the_line_ends_of_autocrlf(cx: &mut TestAppContext) {
    let fixture = repo(false, enabled_config());
    let root = fixture.root.clone();
    git(&root, &["config", "core.autocrlf", "true"]);
    let original = numbered(20).replace('\n', "\r\n");
    commit_file(&root, "w.md", &original, "CRLF");
    let changed = original.replace("line 2\r", "second\r").replace("line 19\r", "nineteenth\r");
    fs::write(root.join("w.md"), &changed).unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    keep_snapshots(cx, &ws, &fixture);
    click_on(cx, "right-tab-git");
    click_on(cx, "git-change-w.md");
    click_on(cx, "git-hunk-0-stage");
    assert_eq!(blob(&root, "", "w.md"), numbered(20).replace("line 2\n", "second\n"), "{:?}", status(cx, &ws));
    click_on(cx, "git-hunk-0-discard");
    assert_eq!(disk(&fixture, "w.md"), original.replace("line 2\r", "second\r"), "{:?}", status(cx, &ws));
}

#[gpui::test]
fn saved_git_tabs_reopen_changes_commits_and_file_versions(cx: &mut TestAppContext) {
    use serde_json::json;

    let fixture = repo(false, enabled_config());
    let parent = git(&fixture.root, &["rev-parse", "HEAD"]);
    commit_file(&fixture.root, "a.md", "revised\n", "Edit");
    let hash = git(&fixture.root, &["rev-parse", "HEAD"]);
    fs::write(fixture.root.join("a.md"), "work in progress\n").unwrap();
    let tabs = json!([
        {"git":{"kind":"change", "path":"a.md", "staged":false}},
        {"git":{"kind":"change", "path":"a.md", "staged":true}},
        {"git":{"kind":"commit", "path":"a.md", "hash":hash, "parent":parent, "from":null}},
        {"git":{"kind":"version", "path":"a.md", "hash":parent}},
    ]);
    let layout = json!({
        "groups": [{"share":1., "tabs":tabs, "active":3, "pinned":1}],
        "focused":0, "sidebar_width":260., "links_width":240., "links_shown":true, "right_tab":"links"
    });
    let file = fixture.root.join(".olivin").join("workspace.json");
    fs::write(file, layout.to_string()).unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    let current = ws.read_with(cx, |ws, _| ws.layout_for_test());
    let group = &current["groups"][0];
    assert_eq!(group["tabs"], tabs);
    assert_eq!(group["active"], 3);
    assert_eq!(group["pinned"], 1);
    bounds(cx, "git-version-restore");
    press(cx, "secondary-1");
    assert_eq!(git_tab(cx, &ws, "a.md (changes)").0, 1);
    assert_eq!(disk(&fixture, "a.md"), "work in progress\n");
    assert!(!current.to_string().contains("revised"));
}

#[gpui::test]
fn saved_git_tab_reports_a_missing_repository_and_keeps_other_tabs_usable(cx: &mut TestAppContext) {
    use serde_json::json;

    // This vault has no .git directory, as when a former worktree is no longer a repository.
    let fixture = Fixture::new(&[("a.md", "original\n")]);
    save_config(&fixture, &enabled_config());
    let target = json!({"git":{"kind":"change", "path":"a.md", "staged":false}});
    let saved = json!({
        "groups": [{"share":1., "tabs":["a.md", target], "active":1}],
        "focused":0, "sidebar_width":260., "links_width":240., "links_shown":true, "right_tab":"links"
    });
    fs::write(fixture.root.join(".olivin").join("workspace.json"), saved.to_string()).unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    wait_until(cx, "missing repository error", |cx| shown(cx, "git-diff-error"));
    let current = ws.read_with(cx, |ws, _| ws.layout_for_test());
    assert_eq!(current["groups"][0]["tabs"][1], target);
    press(cx, "secondary-1");
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
    assert_eq!(disk(&fixture, "a.md"), "original\n");
    press(cx, "secondary-2");
    bounds(cx, "git-diff-error");
}

#[gpui::test]
fn saved_git_tabs_leave_the_other_tabs_alone_when_disabled_or_invalid(cx: &mut TestAppContext) {
    use serde_json::json;

    let fixture = repo(false, VaultConfig::default());
    let saved = json!({
        "groups": [{"share":1., "tabs":[
            {"git":{"kind":"change", "path":"../other.md", "staged":false}},
            "a.md",
            {"git":{"kind":"change", "path":"a.md", "staged":false}}
        ], "active":2}],
        "focused":0, "sidebar_width":260., "links_width":240., "links_shown":true, "right_tab":"links"
    });
    fs::write(fixture.root.join(".olivin").join("workspace.json"), saved.to_string()).unwrap();
    let (ws, cx) = launch(cx, &fixture, false);
    assert_eq!(titles(cx, &ws), ["a"]);
    assert_eq!(active_path(cx, &ws).as_deref(), Some("a.md"));
}
