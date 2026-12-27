use std::fs;
use std::path::Path;
use std::process::Command;

use tempfile::tempdir;

use super::*;

fn git_in(dir: &Path, args: &[&str]) -> String {
    let output = Command::new("git")
        .arg("-C")
        .arg(dir)
        .args(args)
        .env("GIT_TERMINAL_PROMPT", "0")
        .stdin(std::process::Stdio::null())
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&output.stderr));
    String::from_utf8_lossy(&output.stdout).trim().to_string()
}

/// The settings a test repository carries so it does not depend on the machine's global ones.
fn configure(dir: &Path) {
    git_in(dir, &["config", "user.name", "Test"]);
    git_in(dir, &["config", "user.email", "test@example.com"]);
    git_in(dir, &["config", "commit.gpgsign", "false"]);
}

/// A repository with the branch `main`, empty.
fn repository(dir: &Path) {
    git_in(dir, &["init", "-q", "-b", "main"]);
    configure(dir);
}

/// A bare repository, the remote of a test.
fn bare_remote(dir: &Path) -> std::path::PathBuf {
    let remote = dir.join("remote.git");
    fs::create_dir(&remote).unwrap();
    git_in(&remote, &["init", "-q", "--bare", "-b", "main"]);
    remote
}

/// A clone of `remote` at `dir`, configured like a test repository.
fn clone_of(dir: &Path, remote: &Path, name: &str) -> std::path::PathBuf {
    let clone = dir.join(name);
    let remote = remote.to_str().unwrap();
    let clone_text = clone.to_str().unwrap();
    git_in(dir, &["clone", "-q", remote, clone_text]);
    configure(&clone);
    clone
}

fn write(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, text).unwrap();
}

fn read(dir: &Path, name: &str) -> String {
    fs::read_to_string(dir.join(name)).unwrap()
}

fn change(path: &str, kind: ChangeKind) -> GitChange {
    GitChange { path: path.to_string(), kind }
}

/// One bare remote and two clones of it that both changed the line of `note.md`: the second clone
/// pulled with a conflict in that file, so its merge waits. The remote and the second clone.
fn conflict_in_note(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    let remote = bare_remote(dir);
    let a = dir.join("a");
    fs::create_dir(&a).unwrap();
    repository(&a);
    write(&a, "note.md", "one\n");
    let git_a = Git::new(&a);
    git_a.set_remote(remote.to_str().unwrap()).unwrap();
    git_a.sync("first").unwrap();
    let b = clone_of(dir, &remote, "b");

    write(&a, "note.md", "from a\n");
    assert!(git_a.sync("a").unwrap().pushed);
    write(&b, "note.md", "from b\n");
    let synced = Git::new(&b).sync("b").unwrap();
    assert_eq!(synced, Synced { committed: true, pulled: true, pushed: false, conflicts: vec!["note.md".into()] });
    (remote, b)
}

#[test]
fn status_of_a_fresh_repository() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    write(dir.path(), "a.md", "one");
    let git = Git::new(dir.path());
    let status = git.status().unwrap();
    assert_eq!(status.branch.as_deref(), Some("main"));
    assert!(!status.upstream);
    assert_eq!((status.ahead, status.behind), (0, 0));
    assert!(!status.merging);
    assert_eq!(status.changes, vec![change("a.md", ChangeKind::Added)]);

    assert!(git.commit_all("first").unwrap());
    assert!(git.status().unwrap().changes.is_empty());
}

#[test]
fn status_names_every_kind_of_change() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    write(dir.path(), "plain.md", "plain");
    write(dir.path(), "gone.md", "gone");
    write(dir.path(), "old.md", "old");
    let git = Git::new(dir.path());
    assert!(git.commit_all("first").unwrap());

    write(dir.path(), "plain.md", "changed");
    fs::remove_file(dir.path().join("gone.md")).unwrap();
    git_in(dir.path(), &["mv", "old.md", "new name é.md"]);
    write(dir.path(), "fresh.md", "fresh");
    assert_eq!(
        git.status().unwrap().changes,
        vec![
            change("gone.md", ChangeKind::Deleted),
            change("new name é.md", ChangeKind::Renamed),
            change("plain.md", ChangeKind::Modified),
            change("fresh.md", ChangeKind::Added),
        ]
    );
}

#[test]
fn status_of_a_vault_inside_a_larger_repository() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let vault = dir.path().join("vault");
    write(&vault, "note.md", "one");
    write(dir.path(), "elsewhere.md", "one");
    git_in(dir.path(), &["add", "-A"]);
    git_in(dir.path(), &["commit", "-q", "-m", "one"]);

    write(&vault, "note.md", "two");
    write(&vault, "sub/deep.md", "deep");
    write(dir.path(), "elsewhere.md", "two");
    write(dir.path(), "other.md", "other");
    assert_eq!(
        Git::new(&vault).status().unwrap().changes,
        vec![change("note.md", ChangeKind::Modified), change("sub/deep.md", ChangeKind::Added)]
    );
}

#[test]
fn every_file_of_an_untracked_folder_is_one_row() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    write(dir.path(), "sub/a.md", "a");
    write(dir.path(), "sub/deep/b.md", "b");
    assert_eq!(
        Git::new(dir.path()).status().unwrap().changes,
        vec![change("sub/a.md", ChangeKind::Added), change("sub/deep/b.md", ChangeKind::Added)]
    );
}

#[test]
fn a_folder_that_is_no_repository() {
    let dir = tempdir().unwrap();
    assert_eq!(Git::new(dir.path()).status().unwrap_err(), GitError::NoRepository);
}

#[test]
fn init_makes_a_repository_and_writes_the_ignore_file() {
    let dir = tempdir().unwrap();
    let git = Git::new(dir.path());
    git.init().unwrap();
    assert_eq!(read(dir.path(), ".gitignore"), ".olivin/workspace.json\n.olivin/cache/\n");
    let status = git.status().unwrap();
    let branch = git_in(dir.path(), &["symbolic-ref", "--short", "HEAD"]);
    assert_eq!(status.branch.as_deref(), Some(branch.as_str()));
    assert_eq!(status.changes, vec![change(".gitignore", ChangeKind::Added)]);

    let kept = tempdir().unwrap();
    write(kept.path(), ".gitignore", "target\n");
    Git::new(kept.path()).init().unwrap();
    assert_eq!(read(kept.path(), ".gitignore"), "target\n");
}

#[test]
fn pull_checks_origin_when_the_branch_has_no_upstream() {
    let dir = tempdir().unwrap();
    let local = tempdir().unwrap();
    let git = Git::new(local.path());
    assert!(matches!(git.remote(), Err(GitError::NoRepository)));
    repository(local.path());
    let remote = bare_remote(dir.path());
    git.set_remote(remote.to_str().unwrap()).unwrap();
    write(local.path(), "note.md", "one");
    git_in(local.path(), &["add", "note.md"]);
    assert_eq!(git.status().unwrap().changes, [change("note.md", ChangeKind::Added)]);
    git.commit_all("first").unwrap();
    assert!(git.pull().unwrap().is_empty());
    git_in(local.path(), &["push", "origin", "main"]);
    assert!(git.pull().unwrap().is_empty());
    git.set_remote(dir.path().join("missing").to_str().unwrap()).unwrap();
    assert!(git.pull().is_err());
}

#[test]
fn remote_and_set_remote() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let git = Git::new(dir.path());
    assert_eq!(git.remote().unwrap(), None);

    git.set_remote("https://example.com/a.git").unwrap();
    assert_eq!(git.remote().unwrap(), Some("https://example.com/a.git".into()));
    git.set_remote("https://example.com/b.git").unwrap();
    assert_eq!(git.remote().unwrap(), Some("https://example.com/b.git".into()));
    git.set_remote("").unwrap();
    assert_eq!(git.remote().unwrap(), None);
    git.set_remote("").unwrap();
}

#[test]
fn commit_all_commits_every_change_and_says_when_there_is_nothing() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let git = Git::new(dir.path());
    assert!(!git.commit_all("nothing").unwrap());

    write(dir.path(), "a.md", "one");
    write(dir.path(), "sub/b.md", "two");
    assert!(git.commit_all("first").unwrap());
    assert_eq!(git_in(dir.path(), &["log", "-1", "--format=%s"]), "first");
    assert!(!git.commit_all("again").unwrap());

    fs::remove_file(dir.path().join("a.md")).unwrap();
    assert!(git.commit_all("remove").unwrap());
    assert!(git.status().unwrap().changes.is_empty());
}

#[test]
fn commit_hook_receives_c_locale_and_failure_is_not_an_empty_commit() {
    let dir = tempdir().unwrap();
    let root = dir.path();
    repository(root);
    git_in(root, &["config", "core.hooksPath", ".git/hooks"]);
    write(
        root,
        ".git/hooks/pre-commit",
        "#!/bin/sh\nprintf 'nothing to commit; LC_ALL=%s LANGUAGE=%s\\n' \"$LC_ALL\" \"$LANGUAGE\" >&2\nexit 1\n",
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(root.join(".git/hooks/pre-commit"), fs::Permissions::from_mode(0o755)).unwrap();
    }

    let git = Git::new(root);
    assert!(!git.commit_all("empty").unwrap());
    write(root, "note.md", "new text");
    let err = git.commit_all("staged").unwrap_err();
    assert!(matches!(err, GitError::Failed(text) if text.contains("nothing to commit; LC_ALL=C LANGUAGE=C")));
}

#[test]
fn commit_all_finishes_a_merge_with_an_unchanged_tree() {
    let dir = tempdir().unwrap();
    let (_remote, b) = conflict_in_note(dir.path());
    let git = Git::new(&b);
    write(&b, "note.md", "from b\n");
    assert!(git.commit_all("keep our version").unwrap());
    assert!(!git.status().unwrap().merging);
}

#[test]
fn sync_commits_pulls_and_pushes_to_a_bare_remote() {
    let dir = tempdir().unwrap();
    let vault = dir.path().join("vault");
    fs::create_dir(&vault).unwrap();
    repository(&vault);
    let remote = bare_remote(dir.path());
    let git = Git::new(&vault);
    git.set_remote(remote.to_str().unwrap()).unwrap();
    write(&vault, "note.md", "one");

    let synced = git.sync("first").unwrap();
    assert_eq!(synced, Synced { committed: true, pulled: true, pushed: true, conflicts: vec![] });
    assert_eq!(git_in(&remote, &["log", "-1", "--format=%s", "main"]), "first");
    let status = git.status().unwrap();
    assert!(status.upstream);
    assert_eq!((status.ahead, status.behind), (0, 0));

    write(&vault, "note.md", "two");
    assert!(git.sync("second").unwrap().pushed);
    assert_eq!(git_in(&remote, &["log", "-1", "--format=%s", "main"]), "second");
}

#[test]
fn a_change_pushed_by_one_clone_is_pulled_by_the_other() {
    let dir = tempdir().unwrap();
    let remote = bare_remote(dir.path());
    let a = dir.path().join("a");
    fs::create_dir(&a).unwrap();
    repository(&a);
    write(&a, "note.md", "one");
    let git_a = Git::new(&a);
    git_a.set_remote(remote.to_str().unwrap()).unwrap();
    git_a.sync("first").unwrap();

    let b = clone_of(dir.path(), &remote, "b");
    let git_b = Git::new(&b);
    write(&a, "note.md", "two");
    assert!(git_a.sync("second").unwrap().pushed);

    let synced = git_b.sync("nothing of mine").unwrap();
    assert_eq!(synced, Synced { committed: false, pulled: true, pushed: true, conflicts: vec![] });
    assert_eq!(read(&b, "note.md"), "two");
}

#[test]
fn a_conflict_lists_the_file_and_blocks_the_push() {
    let dir = tempdir().unwrap();
    let (remote, b) = conflict_in_note(dir.path());
    let git_b = Git::new(&b);
    let status = git_b.status().unwrap();
    assert!(status.merging);
    assert_eq!(status.changes, vec![change("note.md", ChangeKind::Conflict)]);
    assert!(read(&b, "note.md").contains("<<<<<<<"));
    assert_eq!(git_in(&remote, &["show", "main:note.md"]), "from a");

    write(&b, "note.md", "resolved\n");
    let synced = git_b.sync("merge").unwrap();
    assert_eq!(synced, Synced { committed: true, pulled: true, pushed: true, conflicts: vec![] });
    assert_eq!(git_in(&remote, &["show", "main:note.md"]), "resolved");
    let status = git_b.status().unwrap();
    assert!(!status.merging);
    assert!(status.changes.is_empty());
}

#[test]
fn conflict_markers_left_in_a_note_stop_the_commit() {
    let dir = tempdir().unwrap();
    let (_remote, b) = conflict_in_note(dir.path());
    let git = Git::new(&b);
    let commits = git_in(&b, &["rev-list", "--count", "HEAD"]);

    assert_eq!(git.sync("mine").unwrap_err(), GitError::Failed("Conflict markers left in note.md".into()));
    assert_eq!(git_in(&b, &["rev-list", "--count", "HEAD"]), commits);
    assert!(read(&b, "note.md").contains("<<<<<<< "));
    assert!(git.status().unwrap().merging);
}

#[test]
fn pull_and_push_without_a_remote_do_nothing() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let git = Git::new(dir.path());
    write(dir.path(), "note.md", "one");
    assert!(git.pull().unwrap().is_empty());
    git.push().unwrap();
    assert_eq!(git.sync("first").unwrap(), Synced { committed: true, pulled: false, pushed: false, conflicts: vec![] });
}

#[test]
fn git_sync_section() {
    let dir = tempdir().unwrap();
    let vault = Vault::open(dir.path()).unwrap();
    let expected = GitSync {
        on: false,
        auto_minutes: 0,
        pull_on_open: false,
        submodules: false,
        message: "Notes {{date}} {{time}}".into(),
    };
    assert_eq!(VaultConfig::default().git, expected);
    assert_eq!(VaultConfig::load(&vault).git, expected);

    let mut config = VaultConfig::load(&vault);
    config.git = GitSync {
        on: true,
        auto_minutes: 15,
        pull_on_open: true,
        submodules: true,
        message: "Sync at {{time}}".into(),
    };
    config.save(&vault).unwrap();
    assert_eq!(VaultConfig::load(&vault).git, config.git);

    let file = vault.root().join(".olivin").join("config.json");
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(json["git"]["on"], true);
    assert_eq!(json["git"]["submodules"], true);

    // A missing `on` reads as off.
    fs::write(&file, r#"{"git":{"auto_minutes":0,"pull_on_open":true,"message":"","future":7}}"#).unwrap();
    let config = VaultConfig::load(&vault);
    assert_eq!(config.git, GitSync { pull_on_open: true, ..expected.clone() });
    config.save(&vault).unwrap();
    let json: serde_json::Value = serde_json::from_slice(&fs::read(&file).unwrap()).unwrap();
    assert_eq!(json["git"]["future"], 7);
    assert_eq!(json["git"]["auto_minutes"], 0);
    assert_eq!(json["git"]["on"], false);
    assert_eq!(VaultConfig::load(&vault).git, config.git);
}
