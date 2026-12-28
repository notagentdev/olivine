//! Sessions, each with a name and folders of the test. A session the test did not start is never touched.

use super::*;
use crate::Keep;
use crate::restore_tests::{start, text, wait};

#[test]
fn session_names_are_never_the_beginning_of_another() {
    let one = Session::new(SessionKind::Screen, "olv-ab-1");
    let eleven = Session::new(SessionKind::Screen, "olv-ab-11");
    assert!(!eleven.name.starts_with(&one.name));
    assert_eq!(SessionProgram::from_name("auto"), SessionProgram::Auto);
    assert_eq!(SessionProgram::from_name("nonsense"), SessionProgram::Off);
    assert_eq!(SessionProgram::Off.resolve(), None);
}

#[cfg(unix)]
#[test]
fn session_folder_of_another_user_or_behind_a_link_is_refused() {
    use std::os::unix::fs::PermissionsExt;

    let dir = tempfile::tempdir().unwrap();
    let folder = dir.path().join("sockets");
    assert_eq!(private_folder(folder.clone()), Some(folder.clone()));
    assert_eq!(folder.metadata().unwrap().permissions().mode() & 0o777, 0o700);
    let link = dir.path().join("link");
    std::os::unix::fs::symlink(&folder, &link).unwrap();
    assert_eq!(private_folder(link), None);
    if !nix::unistd::getuid().is_root() {
        assert_eq!(private_folder("/".into()), None);
    }
}

#[cfg(unix)]
#[test]
fn session_goes_on_after_its_terminal_and_ends_with_its_tab() {
    for kind in SessionKind::ALL {
        if !kind.installed() {
            eprintln!("session test: {} is not installed, not tested", kind.program());
            continue;
        }
        let dir = tempfile::tempdir().unwrap();
        let session = Session::new(kind, &format!("olv-test-{}-{}", std::process::id(), kind.program()));
        let keep = Keep { file: Some(dir.path().join("1.snap")), lines: None, session: Some(session.clone()) };
        let (first, _events) = start(dir.path(), None, keep.clone());
        wait(&first, "the session", |_| session.alive());
        first.send_input("OLV_MARK=still-$((40+2)); echo here\r");
        wait(&first, "the first command", |t| text(t).contains("here"));
        drop(first);
        assert!(session.alive(), "{kind:?}: the shell lives on");
        let (second, _events) = start(dir.path(), None, keep);
        second.send_input("echo $OLV_MARK\r");
        wait(&second, "the same shell", |t| text(t).contains("still-42"));
        second.discard();
        wait(&second, "the end of the session", |_| !session.alive());
        assert!(!dir.path().join("1.snap").exists());
    }
}
