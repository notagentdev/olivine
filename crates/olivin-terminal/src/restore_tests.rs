//! A terminal that comes back: real shells, each with files and folders of its test.

use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use alacritty_terminal::term::TermMode;
use alacritty_terminal::vte::ansi::{Color, NamedColor, Rgb};
use async_channel::Receiver;

use crate::{Keep, RESTORED_MARK, SpawnOptions, Terminal, TerminalEvent, TerminalSize, snapshot};

pub(crate) fn start(cwd: &Path, script: Option<&str>, keep: Keep) -> (Arc<Terminal>, Receiver<TerminalEvent>) {
    let args = script.map_or_else(|| vec!["-i".into()], |script| vec!["-c".into(), script.into()]);
    Terminal::spawn_kept(
        SpawnOptions {
            cwd: cwd.to_path_buf(),
            program: Some("/bin/sh".into()),
            args,
            env: vec![("PS1".into(), "$ ".into()), ("ENV".into(), String::new())],
            size: TerminalSize::default(),
        },
        keep,
    )
    .unwrap()
}

pub(crate) fn wait(terminal: &Terminal, what: &str, check: impl Fn(&Terminal) -> bool) {
    let end = Instant::now() + Duration::from_secs(20);
    while !check(terminal) {
        assert!(Instant::now() < end, "timed out waiting for {what}: {:#?}", text(terminal));
        thread::sleep(Duration::from_millis(10));
    }
}

/// Every line, scrollback first.
pub(crate) fn text(terminal: &Terminal) -> String {
    terminal.select_all();
    let text = terminal.selected_text().unwrap_or_default();
    terminal.clear_selection();
    text
}

fn has_line(terminal: &Terminal, line: &str) -> bool {
    text(terminal).lines().any(|row| row.trim_end() == line)
}

fn kept(file: &Path) -> Keep {
    Keep { file: Some(file.to_path_buf()), ..Keep::default() }
}

/// The colour and the mark of the first cell of the line that starts with `start`.
fn cell(terminal: &Terminal, start: char) -> Option<(Color, Option<Color>)> {
    terminal.with_content(|term| {
        term.renderable_content()
            .display_iter
            .find(|cell| cell.point.column.0 == 0 && cell.c == start)
            .map(|cell| (cell.fg, cell.underline_color()))
    })
}

#[cfg(unix)]
#[test]
fn restore_shows_old_output_with_colours_and_starts_in_the_old_folder() {
    let dir = tempfile::tempdir().unwrap();
    let inner = dir.path().join("inner");
    std::fs::create_dir(&inner).unwrap();
    let file = dir.path().join("data").join("1.snap");
    let (first, _events) = start(dir.path(), None, kept(&file));
    first.send_input("cd inner; printf '\\033[31mred 漢字\\033[0m\\n'\r");
    wait(&first, "the output", |t| has_line(t, "red 漢字"));
    // No flush: the running terminal writes by itself, at most a second later.
    wait(&first, "the snapshot", |_| {
        snapshot::load(&file).is_some_and(|s| String::from_utf8_lossy(&s.bytes).contains("\x1b[31mred 漢字"))
    });
    drop(first);
    assert!(file.exists(), "dropping a terminal keeps its file");

    let (second, _events) = start(dir.path(), None, kept(&file));
    assert!(has_line(&second, "red 漢字"), "{}", text(&second));
    assert!(has_line(&second, "Restored"));
    assert_eq!(cell(&second, 'r').unwrap().0, Color::Named(NamedColor::Red));
    let (r, g, b) = RESTORED_MARK;
    assert_eq!(cell(&second, 'R').unwrap().1, Some(Color::Spec(Rgb { r, g, b })));
    second.send_input("pwd\r");
    let inner = inner.canonicalize().unwrap();
    wait(&second, "the old folder", |t| {
        text(t).replace('\n', "").contains(inner.file_name().unwrap().to_str().unwrap())
    });
    assert_eq!(second.cwd().unwrap().canonicalize().unwrap(), inner);
}

#[cfg(unix)]
#[test]
fn restore_of_old_output_only_draws() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("1.snap");
    let received = dir.path().join("received");
    let old = "old\r\n\x1b]52;c;c2VjcmV0\x07\x1b[c\x1b[>c\x1b[5n\x1b[6n\x1b[14t\x1b[18t\x1b]10;?\x07\x1b]4;1;?\x07\x07\
        \x1b]9;note\x07\x1b]0;old title\x07\x1b[?1000h\x1b[?1002h\x1b[?1003h\x1b[?1004h\x1b[?1006h\x1b[?2004h\
        \x1b[?1h\x1b=\x1b[>31u\x1b[?u\x1b[?25l\x1b[?1049hfull\x1b[?2026h\x1b[3";
    snapshot::append(&file, 80, 24, old.as_bytes()).unwrap();
    let script = format!("stty raw -echo; printf ready; cat > '{}'", received.display());
    let (terminal, events) = start(dir.path(), Some(&script), kept(&file));
    assert!(has_line(&terminal, "old") && has_line(&terminal, "Restored"), "{}", text(&terminal));
    let mode = terminal.mode();
    assert!(
        !mode.intersects(
            TermMode::MOUSE_MODE
                | TermMode::ALT_SCREEN
                | TermMode::BRACKETED_PASTE
                | TermMode::FOCUS_IN_OUT
                | TermMode::APP_CURSOR
                | TermMode::APP_KEYPAD
                | TermMode::KITTY_KEYBOARD_PROTOCOL
                | TermMode::SGR_MOUSE
        ),
        "{mode:?}"
    );
    assert!(mode.contains(TermMode::SHOW_CURSOR));
    wait(&terminal, "the new program", |t| text(t).contains("ready"));
    terminal.send_input("END");
    wait(&terminal, "the input", |_| std::fs::read(&received).is_ok_and(|bytes| bytes.ends_with(b"END")));
    assert_eq!(std::fs::read(&received).unwrap(), b"END", "old output sent nothing to the new program");
    while let Ok(event) = events.try_recv() {
        assert!(matches!(event, TerminalEvent::Wakeup), "{event:?}");
    }
    assert_eq!(terminal.title(), None);
}

#[cfg(unix)]
#[test]
fn restore_of_a_damaged_file_is_an_empty_terminal_and_tabs_do_not_mix() {
    let dir = tempfile::tempdir().unwrap();
    let (one, two) = (dir.path().join("1.snap"), dir.path().join("2.snap"));
    std::fs::write(&one, b"not a snapshot").unwrap();
    let (first, _a) = start(dir.path(), None, kept(&one));
    let (second, _b) = start(dir.path(), None, kept(&two));
    assert!(!has_line(&first, "Restored"));
    first.send_input("echo from-one\r");
    second.send_input("echo from-two\r");
    wait(&first, "one", |t| has_line(t, "from-one"));
    wait(&second, "two", |t| has_line(t, "from-two"));
    first.flush();
    second.flush();
    let read = |file| String::from_utf8_lossy(&snapshot::load(file).unwrap().bytes).into_owned();
    assert!(read(&one).contains("from-one") && !read(&one).contains("from-two"));
    assert!(read(&two).contains("from-two") && !read(&two).contains("from-one"));
    assert!(!read(&one).contains("not a snapshot"));
    first.discard();
    drop(first);
    assert!(!one.exists() && !snapshot::state_file(&one).exists() && two.exists(), "a closed tab leaves no file");
}

#[cfg(unix)]
#[test]
fn restore_keeps_the_lines_asked_for_and_alternate_screen_output_is_not_saved() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("1.snap");
    let keep = Keep { lines: Some(20), ..kept(&file) };
    let script = "i=0; while [ $i -lt 100 ]; do echo line$i; i=$((i+1)); done; \
        printf '\\033[?1049hFULLSCREEN\\033[?1049l'; echo done; sleep 30";
    let (first, _events) = start(dir.path(), Some(script), keep.clone());
    wait(&first, "the end", |t| has_line(t, "done"));
    first.flush();
    let saved = String::from_utf8_lossy(&snapshot::load(&file).unwrap().bytes).into_owned();
    assert!(!saved.contains("FULLSCREEN"), "{saved:?}");
    assert!(saved.contains("done"));
    assert!(saved.lines().count() <= 40, "written anew when twice of what is kept: {}", saved.lines().count());
    drop(first);
    let (second, _events) = start(dir.path(), Some("sleep 30"), keep);
    assert!(has_line(&second, "line99") && !has_line(&second, "line50"), "{}", text(&second));
}
