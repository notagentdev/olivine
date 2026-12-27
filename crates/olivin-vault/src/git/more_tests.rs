//! The rest of Git on real repositories in temporary folders: odd names, CRLF, an empty repository, a detached head,
//! a merge with a conflict.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::AtomicBool;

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

fn repository(dir: &Path) {
    git_in(dir, &["init", "-q", "-b", "main"]);
    git_in(dir, &["config", "user.name", "Test"]);
    git_in(dir, &["config", "user.email", "test@example.com"]);
    git_in(dir, &["config", "commit.gpgsign", "false"]);
    git_in(dir, &["config", "core.autocrlf", "false"]);
    git_in(dir, &["config", "protocol.file.allow", "always"]);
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

/// Names a writer may give a note: spaces, umlauts, quotes, and on systems that allow it a line break.
fn odd_names() -> Vec<&'static str> {
    let mut names = vec!["a note.md", "Überschrift ä.md", "say \"hi\" 'there'.md"];
    if !cfg!(windows) {
        names.push("two\nlines.md");
    }
    names
}

fn strings(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

#[test]
fn git_staging_splits_index_and_working_tree_with_odd_names() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let git = Git::new(dir.path());
    let names = odd_names();
    for name in &names {
        write(dir.path(), name, "one\n");
    }
    // An empty repository: everything is new, nothing staged.
    let files = git.files().unwrap();
    assert!(files.staged.is_empty());
    let mut expected: Vec<GitChange> = names.iter().map(|name| change(name, ChangeKind::Added)).collect();
    let mut changes = files.changes.clone();
    expected.sort_by(|a, b| a.path.cmp(&b.path));
    changes.sort_by(|a, b| a.path.cmp(&b.path));
    assert_eq!(changes, expected);

    git.stage(&strings(&names)).unwrap();
    let files = git.files().unwrap();
    assert_eq!(files.staged.len(), names.len());
    assert!(files.changes.is_empty());
    // Unstage in the empty repository takes them out of the index again.
    git.unstage(&strings(&names[..1])).unwrap();
    let files = git.files().unwrap();
    assert_eq!(files.changes, vec![change(names[0], ChangeKind::Added)]);

    assert!(git.commit("first").unwrap());
    // The index held the others: only they went in.
    assert_eq!(git.files().unwrap().changes, vec![change(names[0], ChangeKind::Added)]);

    write(dir.path(), names[1], "two\n");
    git.stage(&strings(&names[1..2])).unwrap();
    write(dir.path(), names[1], "three\n");
    let files = git.files().unwrap();
    assert_eq!(files.staged, vec![change(names[1], ChangeKind::Modified)]);
    assert!(files.changes.contains(&change(names[1], ChangeKind::Modified)));

    git.unstage(&strings(&names[1..2])).unwrap();
    let files = git.files().unwrap();
    assert!(files.staged.is_empty());
    assert_eq!(read(dir.path(), names[1]), "three\n", "unstage keeps the working tree");
}

#[test]
fn git_discard_brings_back_the_index_and_deletes_new_files() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let git = Git::new(dir.path());
    let names = odd_names();
    for name in &names {
        write(dir.path(), name, "one\n");
    }
    git.commit_all("first").unwrap();
    for name in &names {
        write(dir.path(), name, "changed\n");
    }
    write(dir.path(), "new one.md", "new\n");
    let mut all = strings(&names);
    all.push("new one.md".into());
    git.discard(&all).unwrap();
    for name in &names {
        assert_eq!(read(dir.path(), name), "one\n");
    }
    assert!(!dir.path().join("new one.md").exists());
    assert!(git.files().unwrap().changes.is_empty());

    // A staged change goes back to the last commit; a staged new file goes away.
    write(dir.path(), names[0], "staged\n");
    write(dir.path(), "added.md", "added\n");
    git.stage(&[names[0].to_owned(), "added.md".to_owned()]).unwrap();
    git.discard_staged(&[names[0].to_owned(), "added.md".to_owned()]).unwrap();
    assert_eq!(read(dir.path(), names[0]), "one\n");
    assert!(!dir.path().join("added.md").exists());
    assert_eq!(git.files().unwrap(), Staging::default());
}

/// The hunk that changes `line` of a text of five lines, with the ends `end`.
fn hunk_lines(end: &str) -> (String, String, Vec<(char, String)>) {
    let old: String = (1..=5).map(|n| format!("line {n}{end}")).collect();
    let new = old.replace("line 3", "line three");
    let lines = vec![
        (' ', format!("line 2{end}")),
        ('-', format!("line 3{end}")),
        ('+', format!("line three{end}")),
        (' ', format!("line 4{end}")),
    ];
    (old, new, lines)
}

#[test]
fn git_hunks_stage_unstage_and_discard_with_crlf_and_odd_names() {
    for end in ["\n", "\r\n"] {
        for name in odd_names() {
            let dir = tempdir().unwrap();
            repository(dir.path());
            let git = Git::new(dir.path());
            let (old, new, lines) = hunk_lines(end);
            write(dir.path(), name, &old);
            git.commit_all("first").unwrap();
            write(dir.path(), name, &new);
            let lines: Vec<(char, &str)> = lines.iter().map(|(kind, text)| (*kind, text.as_str())).collect();
            let hunk = patch(name, 2, 2, &lines);

            git.apply(&hunk, true, false).unwrap_or_else(|error| panic!("{name:?} {end:?}: {error}\n{hunk}"));
            assert_eq!(String::from_utf8(git.show("", name).unwrap()).unwrap(), new, "staged {name:?}");
            git.apply(&hunk, true, true).unwrap();
            assert_eq!(String::from_utf8(git.show("", name).unwrap()).unwrap(), old, "unstaged {name:?}");
            git.apply(&hunk, false, true).unwrap();
            assert_eq!(read(dir.path(), name), old, "discarded {name:?} {end:?}");
        }
    }
}

#[test]
fn git_a_hunk_at_the_end_without_a_line_break() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let git = Git::new(dir.path());
    write(dir.path(), "n.md", "a\nb");
    git.commit_all("first").unwrap();
    write(dir.path(), "n.md", "a\nc");
    let hunk = patch("n.md", 1, 1, &[(' ', "a\n"), ('-', "b"), ('+', "c")]);
    git.apply(&hunk, true, false).unwrap();
    assert_eq!(git.show("", "n.md").unwrap(), b"a\nc");
}

#[test]
fn git_commit_takes_what_is_staged_or_everything_and_amend_changes_the_last() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let git = Git::new(dir.path());
    write(dir.path(), "a.md", "a\n");
    write(dir.path(), "b.md", "b\n");
    git.stage(&["a.md".to_owned()]).unwrap();
    assert!(git.commit("only a").unwrap());
    assert_eq!(git.files().unwrap().changes, vec![change("b.md", ChangeKind::Added)]);
    // Nothing staged: everything.
    assert!(git.commit("the rest").unwrap());
    assert_eq!(git.files().unwrap(), Staging::default());
    assert!(!git.commit("nothing").unwrap());

    write(dir.path(), "c.md", "c\n");
    git.stage(&["c.md".to_owned()]).unwrap();
    git.amend(None).unwrap();
    let log = git.log(0, 10).unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].subject, "the rest");
    git.amend(Some("the rest, amended")).unwrap();
    let log = git.log(0, 10).unwrap();
    assert_eq!(log[0].subject, "the rest, amended");
    assert_eq!(git.commit_files(&log[0]).unwrap().len(), 2);
}

#[test]
fn git_log_in_pages_of_every_branch() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let git = Git::new(dir.path());
    assert_eq!(git.log(0, 10).unwrap(), Vec::new(), "an empty repository has no log");
    for n in 0..5 {
        write(dir.path(), "n.md", &format!("{n}\n"));
        git.commit_all(&format!("commit {n} with \"quotes\" and ü")).unwrap();
    }
    git_in(dir.path(), &["branch", "side", "HEAD~2"]);
    git_in(dir.path(), &["switch", "-q", "side"]);
    write(dir.path(), "side.md", "s\n");
    git.commit_all("on side").unwrap();
    git_in(dir.path(), &["switch", "-q", "main"]);

    let first = git.log(0, 4).unwrap();
    let second = git.log(4, 4).unwrap();
    assert_eq!(first.len(), 4);
    assert_eq!(second.len(), 2);
    let subjects: Vec<&str> = first.iter().chain(&second).map(|commit| commit.subject.as_str()).collect();
    assert!(subjects.contains(&"on side"));
    assert!(subjects.contains(&"commit 0 with \"quotes\" and ü"));
    let head = first.iter().find(|commit| commit.subject.starts_with("commit 4")).unwrap();
    assert!(head.refs.iter().any(|item| item == "HEAD -> main"), "{:?}", head.refs);
    assert_eq!(head.author, "Test");
    assert!(head.time > 1_600_000_000);
    assert_eq!(git.find_commit(&head.hash).unwrap(), *head);
    assert!(git.find_commit("nothing-like-this").is_err());
    let root = second.last().unwrap();
    assert!(root.parents.is_empty());
    assert_eq!(git.commit_files(root).unwrap(), vec![(change("n.md", ChangeKind::Added), None)]);
}

#[test]
fn git_file_log_follows_renames_and_shows_old_versions() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let git = Git::new(dir.path());
    let name = "Überschrift \"ä\".md";
    write(dir.path(), name, "first version\nof a long enough text\nto be found again\n");
    git.commit_all("first").unwrap();
    git_in(dir.path(), &["mv", name, "renamed note.md"]);
    write(dir.path(), "renamed note.md", "first version\nof a long enough text\nto be found again\nmore\n");
    git.commit_all("second").unwrap();

    let log = git.file_log("renamed note.md", 0, 10).unwrap();
    assert_eq!(log.len(), 2);
    assert_eq!(log[0].path, "renamed note.md");
    assert_eq!(log[0].kind, ChangeKind::Renamed);
    assert_eq!(log[1].path, name);
    assert_eq!(log[1].commit.subject, "first");
    let old = git.show(&log[1].commit.hash, &log[1].path).unwrap();
    assert!(String::from_utf8(old).unwrap().ends_with("again\n"));
    assert_eq!(git.file_log("renamed note.md", 1, 10).unwrap().len(), 1, "pages");

    let files = git.commit_files(&log[0].commit).unwrap();
    assert_eq!(files, vec![(change("renamed note.md", ChangeKind::Renamed), Some(name.to_owned()))]);
}

#[test]
fn git_blame_names_the_commit_of_each_line_and_lines_not_committed() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let git = Git::new(dir.path());
    // A file Git does not know, in an empty repository.
    let blame = git.blame("n.md", "a\nb\n").unwrap();
    assert_eq!(blame.lines.len(), 2);
    assert_eq!(blame.line(1).unwrap().hash, NOT_COMMITTED);

    write(dir.path(), "a note.md", "one\r\ntwo\r\n");
    git.commit_all("first").unwrap();
    write(dir.path(), "a note.md", "one\r\ntwo\r\nthree\r\n");
    git.commit_all("second").unwrap();
    let blame = git.blame("a note.md", "zero\none\r\ntwo\r\nthree\r\n").unwrap();
    assert_eq!(blame.lines.len(), 4);
    assert_eq!(blame.line(0).unwrap().hash, NOT_COMMITTED);
    assert_eq!(blame.line(1).unwrap().summary, "first");
    assert_eq!(blame.line(3).unwrap().summary, "second");
    assert_eq!(blame.line(3).unwrap().author, "Test");
}

#[test]
fn git_branches_create_switch_rename_merge_delete_and_a_detached_head() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let git = Git::new(dir.path());
    write(dir.path(), "n.md", "one\n");
    git.commit_all("first").unwrap();
    git.create_branch("side").unwrap();
    assert_eq!(git.status().unwrap().branch.as_deref(), Some("side"));
    write(dir.path(), "n.md", "side\n");
    git.commit_all("on side").unwrap();

    let main = git.branches().unwrap().into_iter().find(|branch| branch.name == "main").unwrap();
    assert!(!main.current && !main.remote);
    // A change in the way stops the switch and names the file.
    write(dir.path(), "n.md", "local\n");
    assert_eq!(git.switch_branch(&main).unwrap(), vec!["n.md".to_owned()]);
    assert_eq!(git.status().unwrap().branch.as_deref(), Some("side"));
    git.discard(&["n.md".to_owned()]).unwrap();
    assert_eq!(git.switch_branch(&main).unwrap(), Vec::<String>::new());
    assert_eq!(read(dir.path(), "n.md"), "one\n");

    git.rename_branch("side", "other side").unwrap_err();
    git.rename_branch("side", "feature").unwrap();
    assert!(git.branches().unwrap().iter().any(|branch| branch.name == "feature"));
    assert_eq!(git.merge("feature").unwrap(), Vec::<String>::new());
    assert_eq!(read(dir.path(), "n.md"), "side\n");
    git.delete_branch("feature").unwrap();
    assert_eq!(git.branches().unwrap().len(), 1);

    // A detached head: no branch, a log all the same.
    let hash = git_in(dir.path(), &["rev-parse", "HEAD"]);
    git_in(dir.path(), &["switch", "-q", "--detach", &hash]);
    assert_eq!(git.status().unwrap().branch, None);
    assert!(git.branches().unwrap().iter().all(|branch| !branch.current));
    assert_eq!(git.log(0, 5).unwrap().len(), 2);
    assert_eq!(git.blame("n.md", "side\n").unwrap().line(0).unwrap().summary, "on side");
}

#[test]
fn git_merge_with_a_conflict_names_the_file() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    let git = Git::new(dir.path());
    write(dir.path(), "a note.md", "one\n");
    git.commit_all("first").unwrap();
    git.create_branch("side").unwrap();
    write(dir.path(), "a note.md", "side\n");
    git.commit_all("side").unwrap();
    git_in(dir.path(), &["switch", "-q", "main"]);
    write(dir.path(), "a note.md", "main\n");
    git.commit_all("main").unwrap();
    assert_eq!(git.merge("side").unwrap(), vec!["a note.md".to_owned()]);
    assert!(git.status().unwrap().merging);
    assert_eq!(git.files().unwrap().changes, vec![change("a note.md", ChangeKind::Conflict)]);
    assert!(read(dir.path(), "a note.md").contains("<<<<<<< "));
}

#[test]
fn git_publish_pushes_a_branch_with_its_upstream() {
    let dir = tempdir().unwrap();
    let remote = dir.path().join("remote.git");
    fs::create_dir(&remote).unwrap();
    git_in(&remote, &["init", "-q", "--bare", "-b", "main"]);
    let work = dir.path().join("work");
    fs::create_dir(&work).unwrap();
    repository(&work);
    let git = Git::new(&work);
    assert!(git.publish("main").is_err(), "no remote");
    git.set_remote(remote.to_str().unwrap()).unwrap();
    write(&work, "n.md", "n\n");
    git.commit_all("first").unwrap();
    git.create_branch("topic").unwrap();
    git.publish("topic").unwrap();
    let topic = git.branches().unwrap().into_iter().find(|branch| branch.name == "topic").unwrap();
    assert_eq!(topic.upstream.as_deref(), Some("origin/topic"));
    assert!(git.branches().unwrap().iter().any(|branch| branch.remote && branch.name == "origin/topic"));
}

fn bare_with_note(dir: &Path) -> PathBuf {
    let source = dir.join("source");
    fs::create_dir(&source).unwrap();
    repository(&source);
    write(&source, "note.md", "hello\n");
    Git::new(&source).commit_all("first").unwrap();
    source
}

#[test]
fn git_clone_reports_progress_and_ends() {
    let dir = tempdir().unwrap();
    let source = bare_with_note(dir.path());
    let target = dir.path().join("my vault");
    let mut steps = Vec::new();
    clone(source.to_str().unwrap(), &target, Vec::new(), |step| steps.push(step), &AtomicBool::new(false)).unwrap();
    assert_eq!(read(&target, "note.md"), "hello\n");

    // A clone that fails leaves no folder behind; a cancelled one neither.
    let missing = dir.path().join("missing");
    let error = clone(missing.to_str().unwrap(), &dir.path().join("x"), Vec::new(), |_| {}, &AtomicBool::new(false));
    assert!(matches!(error, Err(GitError::Failed(_))));
    assert!(!dir.path().join("x").exists());
    let cancelled = clone(source.to_str().unwrap(), &dir.path().join("y"), Vec::new(), |_| {}, &AtomicBool::new(true));
    assert_eq!(cancelled, Err(GitError::Failed("Clone cancelled".into())));
    assert!(!dir.path().join("y").exists());
}

#[test]
fn git_a_clone_never_touches_a_folder_with_files() {
    let dir = tempdir().unwrap();
    let source = bare_with_note(dir.path());
    let full = dir.path().join("documents");
    write(&full, "mine.txt", "mine\n");
    write(&full, "deep/also mine.txt", "also mine\n");
    for cancel in [false, true] {
        let result = clone(source.to_str().unwrap(), &full, Vec::new(), |_| {}, &AtomicBool::new(cancel));
        assert!(matches!(result, Err(GitError::Failed(_))), "{result:?}");
        assert!(full.join("mine.txt").exists(), "a clone (cancel: {cancel}) took away files of the user");
        assert_eq!(read(&full, "mine.txt"), "mine\n");
        assert_eq!(read(&full, "deep/also mine.txt"), "also mine\n");
        assert_eq!(fs::read_dir(&full).unwrap().count(), 2);
    }
    // An empty folder is taken, and stays, empty, when the clone fails.
    let empty = dir.path().join("empty");
    fs::create_dir(&empty).unwrap();
    assert!(clone("/no/such/repository", &empty, Vec::new(), |_| {}, &AtomicBool::new(false)).is_err());
    assert_eq!(fs::read_dir(&empty).unwrap().count(), 0);
    clone(source.to_str().unwrap(), &empty, Vec::new(), |_| {}, &AtomicBool::new(false)).unwrap();
    assert_eq!(read(&empty, "note.md"), "hello\n");
}

#[test]
fn git_clone_keeps_files_that_arrive_during_the_transfer() {
    let dir = tempdir().unwrap();
    let source = bare_with_note(dir.path());
    // Request the Git transfer protocol even for this local repository, so Git reports progress.
    let path = source.to_str().unwrap().replace(std::path::MAIN_SEPARATOR, "/").replace('%', "%25");
    let url = format!("file:///{}", path.trim_start_matches('/').replace(' ', "%20").replace('#', "%23"));
    for (name, cancel) in [("cancelled", true), ("occupied", false)] {
        let target = dir.path().join(name);
        fs::create_dir(&target).unwrap();
        let stop = AtomicBool::new(false);
        let mut arrived = false;
        let result = clone(
            &url,
            &target,
            Vec::new(),
            |_| {
                if !arrived {
                    write(&target, "mine.md", "saved while cloning");
                    arrived = true;
                    stop.store(cancel, std::sync::atomic::Ordering::Relaxed);
                }
            },
            &stop,
        );
        assert!(arrived, "expected progress during the local transfer: {result:?}");
        assert_eq!(read(&target, "mine.md"), "saved while cloning");
        assert!(result.is_err(), "a clone must leave a newly occupied destination alone");
        assert_eq!(fs::read_dir(&target).unwrap().count(), 1);
    }
}

#[test]
fn git_submodules_listed_initialised_updated_and_synced() {
    let dir = tempdir().unwrap();
    let source = bare_with_note(dir.path());
    // The submodule's remote takes pushes: a bare one.
    let bare = dir.path().join("source.git");
    git_in(dir.path(), &["clone", "-q", "--bare", source.to_str().unwrap(), bare.to_str().unwrap()]);
    let source = bare;
    let work = dir.path().join("work");
    fs::create_dir(&work).unwrap();
    repository(&work);
    let git = Git::new(&work);
    assert_eq!(git.submodules().unwrap(), Vec::new());
    git_in(&work, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", source.to_str().unwrap(), "sub mod"]);
    git.commit_all("add submodule").unwrap();
    assert_eq!(git.submodules().unwrap(), vec![Submodule { path: "sub mod".into(), state: SubmoduleState::Clean }]);

    write(&work.join("sub mod"), "note.md", "changed\n");
    assert_eq!(git.submodules().unwrap()[0].state, SubmoduleState::Modified);
    write(&work.join("sub mod"), "new.md", "new\n");
    fs::remove_file(work.join("sub mod").join("note.md")).unwrap();
    git_in(&work.join("sub mod"), &["checkout", "-q", "--", "note.md"]);
    assert_eq!(git.submodules().unwrap()[0].state, SubmoduleState::Untracked);

    // Commit and sync goes into the submodule first.
    git_in(&work.join("sub mod"), &["config", "user.name", "Test"]);
    git_in(&work.join("sub mod"), &["config", "user.email", "test@example.com"]);
    let synced = git.sync_with_submodules("sync").unwrap();
    assert!(synced.committed);
    assert_eq!(git.submodules().unwrap()[0].state, SubmoduleState::Clean);
    assert!(Git::new(&work.join("sub mod")).status().unwrap().changes.is_empty());

    // A fresh clone has the submodule not checked out until init.
    let copy = dir.path().join("copy");
    git_in(dir.path(), &["clone", "-q", work.to_str().unwrap(), copy.to_str().unwrap()]);
    git_in(&copy, &["config", "protocol.file.allow", "always"]);
    // Submodules from a folder need the file transport, which Git turns off by default.
    let allow =
        [("GIT_CONFIG_COUNT", "1"), ("GIT_CONFIG_KEY_0", "protocol.file.allow"), ("GIT_CONFIG_VALUE_0", "always")];
    let copy_git = Git::new(&copy).with_env(allow.map(|(key, value)| (key.to_owned(), value.to_owned())).to_vec());
    assert_eq!(copy_git.submodules().unwrap()[0].state, SubmoduleState::NotInitialized);
    copy_git.submodule_init().unwrap();
    assert_eq!(copy_git.submodules().unwrap()[0].state, SubmoduleState::Clean);
    assert!(copy.join("sub mod").join("new.md").exists());
    copy_git.submodule_update().unwrap();
}

#[test]
fn git_askpass_hands_a_question_over_and_the_answer_back() {
    let server = AskServer::start().unwrap();
    let env = server.env(Path::new("/app/olivin")).unwrap();
    let get = |key: &str| env.iter().find(|(name, _)| name == key).map(|(_, value)| value.clone()).unwrap();
    assert_eq!(get("GIT_ASKPASS"), "/app/olivin");
    assert_eq!(get("SSH_ASKPASS"), "/app/olivin");
    let address = get(ASKPASS);
    let helper = std::thread::spawn(move || askpass_client(&address, "Password for 'https://me@host': "));
    let ask = loop {
        if let Some(ask) = server.next() {
            break ask;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    assert_eq!(ask.kind, AskKind::Secret);
    assert_eq!(ask.url(), Some("https://me@host"));
    assert!(!format!("{ask:?}").contains("secret"));
    ask.answer(Some("s3cret pass"));
    assert_eq!(helper.join().unwrap().as_deref(), Some("s3cret pass"));

    // Cancel: no answer.
    let address = get(ASKPASS);
    let helper = std::thread::spawn(move || askpass_client(&address, "Username for 'https://host': "));
    let ask = loop {
        if let Some(ask) = server.next() {
            break ask;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    };
    assert_eq!(ask.kind, AskKind::Name);
    ask.answer(None);
    assert_eq!(helper.join().unwrap(), None);

    // A helper without the token gets nothing.
    let socket = get(ASKPASS).split_once(' ').unwrap().0.to_owned();
    let helper = std::thread::spawn(move || askpass_client(&format!("{socket} wrong"), "Password: "));
    std::thread::sleep(std::time::Duration::from_millis(100));
    assert!(server.next().is_none());
    assert_eq!(helper.join().unwrap(), None);
}

#[test]
fn git_asks_through_the_helper_and_the_password_stays_out_of_errors() {
    // A run of Git with the helper's environment: its errors name the address, never a password.
    if cfg!(windows) {
        return;
    }
    let dir = tempdir().unwrap();
    repository(dir.path());
    let script = dir.path().join("askpass.sh");
    fs::write(&script, "#!/bin/sh\necho \"$1\" >> \"$(dirname \"$0\")/asked\"\necho topsecret-pw\n").unwrap();
    Command::new("chmod").arg("+x").arg(&script).status().unwrap();
    let git = Git::new(dir.path()).with_env(askpass_env(&script, "unused"));
    git.set_remote("http://me@127.0.0.1:9/repo.git").unwrap();
    let error = git.pull().unwrap_err().to_string() + &git.push().unwrap_err().to_string();
    assert!(!error.contains("topsecret-pw"), "{error}");
    let credential = Credential { url: "https://host".into(), username: "me".into(), password: "topsecret-pw".into() };
    assert!(!format!("{credential:?}").contains("topsecret-pw"));
    git.credential(&credential, false).unwrap();
}

/// A server that wants a password for every request: it answers 401 and keeps the `Authorization` lines it got.
fn password_server() -> (u16, std::thread::JoinHandle<Vec<String>>) {
    use std::io::{BufRead, BufReader, Write};
    let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    let handle = std::thread::spawn(move || {
        let mut seen = Vec::new();
        // Git asks without a password, with the name of the address alone, and with the password; then it gives up.
        for _ in 0..3 {
            let Ok((stream, _)) = listener.accept() else { break };
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            while reader.read_line(&mut line).is_ok_and(|read| read > 0) && line != "\r\n" {
                if line.to_lowercase().starts_with("authorization:") {
                    seen.push(line.trim_end().to_owned());
                }
                line.clear();
            }
            let mut stream = stream;
            let answer = "HTTP/1.1 401 Unauthorized\r\nWWW-Authenticate: Basic realm=\"test\"\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
            let _ = stream.write_all(answer.as_bytes());
        }
        seen
    });
    (port, handle)
}

#[test]
fn git_asks_the_app_for_the_password_and_it_goes_nowhere_else() {
    // The helper speaks the protocol of `askpass_client` in bash, as the program of the app does in Rust.
    if cfg!(windows) {
        return;
    }
    let dir = tempdir().unwrap();
    let repo = dir.path().join("vault");
    fs::create_dir(&repo).unwrap();
    repository(&repo);
    git_in(&repo, &["config", "credential.helper", ""]);
    // Without a commit Git ends before it reaches the server.
    git_in(&repo, &["commit", "-q", "--allow-empty", "-m", "First"]);
    let script = dir.path().join("askpass");
    fs::write(
        &script,
        "#!/bin/bash\nread -r address token <<< \"$OLIVIN_ASKPASS\"\nexec 3<>\"/dev/tcp/${address%:*}/${address##*:}\"\n\
         printf '%s\\n%s\\n' \"$token\" \"$1\" >&3\nIFS= read -r answer <&3 || exit 1\nprintf '%s\\n' \"$answer\"\n",
    )
    .unwrap();
    Command::new("chmod").arg("+x").arg(&script).status().unwrap();
    let server = AskServer::start().unwrap();
    let (port, http) = password_server();
    let git = Git::new(&repo).with_env(server.env(&script).unwrap());
    git.set_remote(&format!("http://me@127.0.0.1:{port}/notes.git")).unwrap();
    let push = std::thread::spawn(move || git.push().unwrap_err().to_string());

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    let ask = loop {
        if let Some(ask) = server.next() {
            break ask;
        }
        assert!(std::time::Instant::now() < deadline, "Git never asked");
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    assert_eq!(ask.kind, AskKind::Secret);
    assert_eq!(ask.url(), Some(format!("http://me@127.0.0.1:{port}").as_str()), "{}", ask.prompt);
    ask.answer(Some("topsecret-pw"));
    let error = push.join().unwrap();
    // base64 of "me:" and of "me:topsecret-pw": the answer reached Git, and Git sent it to the server.
    assert_eq!(http.join().unwrap(), ["Authorization: Basic bWU6", "Authorization: Basic bWU6dG9wc2VjcmV0LXB3"]);
    assert!(!error.contains("topsecret-pw"), "{error}");
    let mut folders = vec![dir.path().to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let bytes = fs::read(&path).unwrap();
                assert!(!bytes.windows(12).any(|window| window == b"topsecret-pw"), "{path:?}");
            }
        }
    }
}

/// A vault with a remote and a second clone of it that pushed `theirs` to `n.md` while the vault committed `ours`.
fn diverged(dir: &Path, ours: &str, theirs: &str) -> PathBuf {
    let remote = dir.join("remote.git");
    fs::create_dir(&remote).unwrap();
    git_in(&remote, &["init", "-q", "--bare", "-b", "main"]);
    let work = dir.join("work");
    fs::create_dir(&work).unwrap();
    repository(&work);
    let git = Git::new(&work);
    git.set_remote(remote.to_str().unwrap()).unwrap();
    write(&work, "n.md", "base\n");
    git.commit_all("base").unwrap();
    git.push().unwrap();
    let other = dir.join("other");
    git_in(dir, &["clone", "-q", remote.to_str().unwrap(), other.to_str().unwrap()]);
    repository_config(&other);
    write(&other, "n.md", theirs);
    Git::new(&other).commit_all("theirs").unwrap();
    Git::new(&other).push().unwrap();
    write(&work, "n.md", ours);
    git.commit_all("ours").unwrap();
    work
}

fn repository_config(dir: &Path) {
    git_in(dir, &["config", "user.name", "Test"]);
    git_in(dir, &["config", "user.email", "test@example.com"]);
    git_in(dir, &["config", "commit.gpgsign", "false"]);
    git_in(dir, &["config", "core.autocrlf", "false"]);
}

#[test]
fn corr_discard_and_unstage_of_a_rename_act_on_both_names() {
    for (old, new) in [("old.md", "new.md"), ("case.md", "Case.md")] {
        let dir = tempdir().unwrap();
        repository(dir.path());
        let git = Git::new(dir.path());
        write(dir.path(), old, "text of the note\n");
        git.commit_all("first").unwrap();
        git_in(dir.path(), &["mv", old, new]);
        git.unstage(&[new.to_owned()]).unwrap();
        assert_eq!(git.files().unwrap().staged, Vec::new(), "nothing of the rename stays in the index");

        fs::rename(dir.path().join(new), dir.path().join(old)).unwrap();
        git_in(dir.path(), &["mv", old, new]);
        git.discard_staged(&[new.to_owned()]).unwrap();
        assert_eq!(read(dir.path(), old), "text of the note\n");
        assert_eq!(git.files().unwrap(), Staging::default());
    }
}

#[test]
fn corr_commit_refuses_staged_conflict_markers_in_a_folder_of_the_repository() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    write(dir.path(), "vault/n.md", "one\n");
    let git = Git::new(&dir.path().join("vault"));
    git.commit_all("first").unwrap();
    git.create_branch("side").unwrap();
    write(dir.path(), "vault/n.md", "side\n");
    git.commit_all("side").unwrap();
    git_in(dir.path(), &["switch", "-q", "main"]);
    write(dir.path(), "vault/n.md", "main\n");
    git.commit_all("main").unwrap();
    git.merge("side").unwrap();
    git.stage(&["n.md".to_owned()]).unwrap();
    let refused = Err(GitError::Failed("Conflict markers left in n.md".into()));
    assert_eq!(git.commit("merge"), refused);
    assert_eq!(git.commit_all("merge"), refused);
    write(dir.path(), "vault/n.md", "solved\n");
    git.stage(&["n.md".to_owned()]).unwrap();
    assert_eq!(git.commit("merge"), Ok(true));
}

#[test]
fn corr_a_sync_stops_at_the_conflict_of_a_submodule() {
    let dir = tempdir().unwrap();
    let work = diverged(dir.path(), "ours\n", "theirs\n");
    let outer = dir.path().join("outer");
    fs::create_dir(&outer).unwrap();
    repository(&outer);
    let remote = dir.path().join("remote.git");
    git_in(&outer, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", remote.to_str().unwrap(), "sub"]);
    let git = Git::new(&outer);
    git.commit_all("add sub").unwrap();
    let sub = outer.join("sub");
    repository_config(&sub);
    // The submodule commits what `work` committed, so its pull meets another change.
    git_in(&sub, &["reset", "-q", "--hard", "HEAD~1"]);
    write(&sub, "n.md", &read(&work, "n.md"));
    write(&outer, "mine.md", "not yet committed\n");
    let before = git_in(&outer, &["rev-parse", "HEAD"]);
    let synced = git.sync_with_submodules("sync").unwrap();
    assert_eq!(synced.conflicts, ["sub/n.md"]);
    assert!(synced.committed && !synced.pushed);
    assert_eq!(git_in(&outer, &["rev-parse", "HEAD"]), before);
}

#[test]
fn corr_switch_to_the_remote_branch_of_a_local_one_goes_to_the_local() {
    let dir = tempdir().unwrap();
    let work = diverged(dir.path(), "ours\n", "theirs\n");
    let git = Git::new(&work);
    git.create_branch("x").unwrap();
    git.publish("x").unwrap();
    git_in(&work, &["switch", "-q", "main"]);
    let remote = git.branches().unwrap().into_iter().find(|branch| branch.name == "origin/x").unwrap();
    assert_eq!(git.switch_branch(&remote), Ok(Vec::new()));
    assert_eq!(git.status().unwrap().branch.as_deref(), Some("x"));
}

#[test]
fn corr_remember_without_a_helper_is_an_error() {
    let dir = tempdir().unwrap();
    repository(dir.path());
    git_in(dir.path(), &["config", "credential.helper", ""]);
    let credential = Credential { url: "https://host".into(), username: "me".into(), password: "pw".into() };
    let git = Git::new(dir.path());
    assert_eq!(git.credential(&credential, true), Err(GitError::Failed("Git has no credential helper".into())));
}
