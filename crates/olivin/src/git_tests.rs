//! Git in a headless window, with real repositories and a local bare remote.

use std::fs;
use std::path::Path;
use std::process::{Command, Output};
use std::time::{Duration, Instant};

use gpui::{Entity, TestAppContext, VisualTestContext};
use olivin_vault::{Git, GitError, Vault, VaultConfig, fill, now};

use crate::commands::actions;
use crate::root::Launch;
use crate::ui_tests::{
    Fixture, active_path, advance, bounds, click, disk, opening, repaint, start, status, text, workspace,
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
}

fn fixture() -> Fixture {
    let fixture = Fixture::new(&[("a.md", "original\n"), (".gitignore", ".olivin/workspace.json\n")]);
    git(fixture.dir.path(), &["init", "-q", "--bare", "-b", "main", "remote.git"]);
    fixture
}

fn repo(seed_remote: bool, config: VaultConfig) -> Fixture {
    let fixture = fixture();
    git(&fixture.root, &["init", "-q", "-b", "main"]);
    author(&fixture.root);
    config.save(&Vault::open(&fixture.root).unwrap()).unwrap();
    git(&fixture.root, &["add", "-A"]);
    git(&fixture.root, &["commit", "-qm", "Initial"]);
    Git::new(&fixture.root).set_remote(fixture.dir.path().join("remote.git").to_str().unwrap()).unwrap();
    if seed_remote {
        git(&fixture.root, &["push", "-qu", "origin", "main"]);
    }
    fixture
}

fn clone_remote(fixture: &Fixture) {
    git(fixture.dir.path(), &["clone", "-q", "remote.git", "clone"]);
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

#[gpui::test]
fn the_git_tab_initializes_a_repository(cx: &mut TestAppContext) {
    let fixture = fixture();
    let (workspace, cx) = launch(cx, &fixture, false);
    click_on(cx, "right-tab-git");
    bounds(cx, "git-no-repository");
    assert_eq!(Git::new(&fixture.root).status(), Err(GitError::NoRepository));

    click_on(cx, "git-init");
    let branch = Git::new(&fixture.root).status().unwrap().branch.unwrap();
    bounds(cx, "git-sync");
    assert!(status_is(cx, &workspace, &format!("{branch} · 2 changes")));
}

#[gpui::test]
fn git_settings_initialize_and_write_origin_on_blur_and_the_vault_config(cx: &mut TestAppContext) {
    let fixture = fixture();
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
fn sync_saves_notes_fills_the_message_and_pushes(cx: &mut TestAppContext) {
    let mut config = VaultConfig::default();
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
    let fixture = repo(false, VaultConfig::default());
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
    let fixture = repo(true, VaultConfig::default());
    clone_remote(&fixture);
    let (workspace, cx) = launch(cx, &fixture, true);
    push_from_clone(&fixture, "edited in the clone\n");
    command(cx, "Git: Pull");
    assert_eq!(disk(&fixture, "a.md"), "edited in the clone\n");
    wait_for_note(cx, &workspace, "edited in the clone\n");
}

#[gpui::test]
fn the_git_tab_lists_a_conflict_and_sync_commits_the_resolution(cx: &mut TestAppContext) {
    let fixture = repo(true, VaultConfig::default());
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
    let mut config = VaultConfig::default();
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
    let mut config = VaultConfig::default();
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
fn a_mutation_requested_during_a_git_run_is_dropped(cx: &mut TestAppContext) {
    let fixture = repo(false, VaultConfig::default());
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
