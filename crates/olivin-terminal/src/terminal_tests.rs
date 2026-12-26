use std::thread;
use std::time::{Duration, Instant};

use alacritty_terminal::grid::Dimensions;
#[cfg(unix)]
use alacritty_terminal::{index::Side, term::TermMode};
use async_channel::{Receiver, TryRecvError};
use tempfile::TempDir;

use crate::terminal::encode_paste;
use crate::{SpawnOptions, Terminal, TerminalEvent, TerminalSize};

const DEADLINE: Duration = Duration::from_secs(5);

#[cfg(unix)]
fn shell() -> Option<String> {
    use std::env;
    use std::os::unix::fs::PermissionsExt;

    env::var_os("PATH")
        .into_iter()
        .flat_map(|path| env::split_paths(&path).collect::<Vec<_>>())
        .map(|dir| dir.join("sh"))
        .find(|path| path.metadata().is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0))
        .and_then(|path| path.into_os_string().into_string().ok())
}

#[cfg(windows)]
fn shell() -> Option<String> {
    use std::path::PathBuf;

    std::env::var_os("ComSpec")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("SystemRoot").map(|dir| PathBuf::from(dir).join("System32").join("cmd.exe")))
        .filter(|path| path.is_file())
        .and_then(|path| path.into_os_string().into_string().ok())
}

fn options(temp: &TempDir, program: String, args: &[&str]) -> SpawnOptions {
    SpawnOptions {
        cwd: temp.path().to_path_buf(),
        program: Some(program),
        args: args.iter().map(|arg| (*arg).into()).collect(),
        env: vec![("OLIVINE_PTY_TEST".into(), "inherited".into())],
        size: TerminalSize::default(),
    }
}

fn event(events: &Receiver<TerminalEvent>, predicate: impl Fn(&TerminalEvent) -> bool) -> TerminalEvent {
    let end = Instant::now() + DEADLINE;
    loop {
        assert!(Instant::now() < end, "Timed out waiting for the terminal event");
        match events.try_recv() {
            Ok(event) if predicate(&event) => return event,
            Ok(_) => (),
            Err(TryRecvError::Empty) => thread::sleep(Duration::from_millis(5)),
            Err(TryRecvError::Closed) => panic!("Terminal events closed unexpectedly"),
        }
    }
}

fn contains_row(terminal: &Terminal, contains: impl Fn(&str) -> bool) -> bool {
    terminal.with_content(|term| {
        let mut row = String::new();
        let grid = term.grid();
        for item in grid.display_iter() {
            row.push(item.cell.c);
            if item.point.column == grid.last_column() {
                if contains(row.trim()) {
                    return true;
                }
                row.clear();
            }
        }
        false
    })
}

fn until_grid(terminal: &Terminal, events: &Receiver<TerminalEvent>, contains: impl Fn(&str) -> bool) {
    event(events, |event| *event == TerminalEvent::Wakeup && contains_row(terminal, &contains));
}

fn wait_exit(events: &Receiver<TerminalEvent>) -> TerminalEvent {
    event(events, |event| matches!(event, TerminalEvent::Exit(_)))
}

#[test]
fn invalid_working_directory_is_reported_before_spawn() {
    let temp = tempfile::tempdir().unwrap();
    let mut opts = options(&temp, String::new(), &[]);
    opts.cwd.push("missing folder");
    let error = crate::shell_config::build_command(&opts).err().unwrap();
    assert_eq!(error.to_string(), format!("Could not start terminal: Not a directory: {}", opts.cwd.display()));
}

#[test]
fn shell_arguments_keep_the_default_shell_and_restore_the_user_environment() {
    use std::{env, process::Command};
    // Isolate environment changes from parallel PTY tests.
    let temp = tempfile::tempdir().unwrap();
    if env::var_os("OLIVIN_TEST_SHELL_CONFIG").is_none() {
        let output = Command::new(env::current_exe().unwrap())
            .args(["--exact", std::thread::current().name().unwrap()])
            .env("OLIVIN_TEST_SHELL_CONFIG", "child")
            .env("ZDOTDIR", temp.path().join("notmux").join("shell"))
            .env("NOTMUX_REAL_ZDOTDIR", temp.path())
            .env_remove("LANG")
            .output()
            .unwrap();
        assert!(output.status.success(), "{output:?}");
        return;
    }
    let mut opts = options(&temp, String::new(), &["-i"]);
    opts.program = None;
    let command = crate::shell_config::build_command(&opts).unwrap();
    assert_eq!(command.get_argv(), &[std::ffi::OsString::from(command.get_shell()), "-i".into()]);
    assert_eq!(command.get_env("ZDOTDIR"), env::var_os("NOTMUX_REAL_ZDOTDIR").as_deref());
    assert!(command.get_env("NOTMUX_REAL_ZDOTDIR").is_none());
    #[cfg(unix)]
    assert_eq!(command.get_env("LANG"), Some(std::ffi::OsStr::new("en_US.UTF-8")));
}

#[test]
fn missing_program_fails_at_spawn() {
    let temp = tempfile::tempdir().unwrap();
    let program = temp.path().join("missing shell.exe");
    let result = Terminal::spawn(options(&temp, program.to_string_lossy().into_owned(), &[]));
    assert!(matches!(result, Err(crate::TerminalError::Spawn(reason)) if !reason.is_empty()));
}

#[test]
fn exit_drains_final_output_and_leaves_a_resizable_grid() {
    let Some(shell) = shell() else { return };
    let temp = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    let args = &["-c", "read value; echo received-$value; exit 7"];
    #[cfg(windows)]
    let args = &["/D", "/Q", "/V:ON", "/C", "set /p value= & echo received-!value!& exit 7"];
    let (terminal, events) = Terminal::spawn(options(&temp, shell, args)).unwrap();
    terminal.send_input("done\r");
    assert_eq!(wait_exit(&events), TerminalEvent::Exit(Some(7)));
    assert!(contains_row(&terminal, |row| row == "received-done"));
    terminal.send_input("ignored\r");
    terminal.kill();
    terminal.resize(TerminalSize { cols: 0, rows: 0, ..TerminalSize::default() });
    assert_eq!(terminal.with_content(|term| (term.columns(), term.screen_lines())), (2, 1));
    assert_eq!(terminal.exited(), Some(Some(7)));
}

#[test]
fn echo_reaches_grid_and_resize_changes_grid() {
    let Some(shell) = shell() else { return };
    let temp = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    let args = &["-i"];
    #[cfg(windows)]
    let args = &["/D", "/Q"];
    let (terminal, events) = Terminal::spawn(options(&temp, shell, args)).unwrap();
    // Typed before the shell has its prompt, the prompt comes after it: the echo gets a row of its own.
    terminal.send_input(if cfg!(windows) { "echo olivin-pty-echo\r" } else { "echo; echo olivin-pty-echo\r" });
    until_grid(&terminal, &events, |row| row == "olivin-pty-echo");
    assert!(terminal.take_dirty());
    let generation = terminal.content_generation();

    terminal.resize(TerminalSize { cols: 43, rows: 12, ..TerminalSize::default() });
    assert_eq!(terminal.with_content(|term| (term.columns(), term.screen_lines())), (43, 12));
    assert!(terminal.content_generation() > generation);
    terminal.select_all();
    assert!(terminal.selected_text().unwrap().contains("olivin-pty-echo"));
    terminal.clear();
    assert!(!contains_row(&terminal, |row| row == "olivin-pty-echo"));
    assert!(terminal.selected_text().is_none());
}

#[test]
fn exit_code_and_title() {
    let Some(shell) = shell() else { return };
    let temp = tempfile::tempdir().unwrap();
    #[cfg(unix)]
    let args = &["-c", "printf '\\033]2;Olivine PTY test\\007'; exit 3"];
    #[cfg(windows)]
    let args = {
        // cmd has no printf built-in. A batch file supplies literal OSC bytes.
        std::fs::write(
            temp.path().join("title.bat"),
            b"@echo off\r\n<nul set /p \"=\x1b]2;Olivine PTY test\x07\"\r\nexit /b 3\r\n",
        )
        .unwrap();
        &["/D", "/Q", "/C", "title.bat"]
    };
    let (terminal, events) = Terminal::spawn(options(&temp, shell, args)).unwrap();
    let title = TerminalEvent::Title("Olivine PTY test".into());
    assert_eq!(event(&events, |event| event == &title), title);
    assert_eq!(terminal.title().as_deref(), Some("Olivine PTY test"));
    assert_eq!(wait_exit(&events), TerminalEvent::Exit(Some(3)));
    assert_eq!(terminal.exited(), Some(Some(3)));
}

#[test]
fn paste_keeps_lines_inside_brackets_only_when_requested() {
    assert_eq!(encode_paste("one\ntwo\x1b[201~\x1b", true), b"\x1b[200~one\ntwo\x1b[201~");
    assert_eq!(encode_paste("one\r\ntwo\n", false), b"one\rtwo\r");
}

#[cfg(unix)]
#[test]
fn sends_bracketed_paste_to_a_real_pty() {
    let Some(shell) = shell() else { return };
    let temp = tempfile::tempdir().unwrap();
    let (terminal, events) =
        Terminal::spawn(options(&temp, shell, &["-c", "stty raw -echo; printf '\\033[?2004h'; od -An -tx1 -N 15"]))
            .unwrap();
    event(&events, |event| *event == TerminalEvent::Wakeup && terminal.mode().contains(TermMode::BRACKETED_PASTE));
    terminal.send_paste("a\nb");
    until_grid(&terminal, &events, |row| {
        row.split_whitespace()
            .eq(["1b", "5b", "32", "30", "30", "7e", "61", "0a", "62", "1b", "5b", "32", "30", "31", "7e"])
    });
    assert_eq!(wait_exit(&events), TerminalEvent::Exit(Some(0)));
}

#[cfg(unix)]
#[test]
fn kill_and_drop_end_sleep_children() {
    use sysinfo::{Pid, ProcessStatus, ProcessesToUpdate, System};

    let Some(shell) = shell() else { return };
    let temp = tempfile::tempdir().unwrap();
    for drop_terminal in [false, true] {
        let (terminal, events) = Terminal::spawn(options(
            &temp,
            shell.clone(),
            &["-c", "sleep 30 & child=$!; printf 'child=%s\\n' \"$child\"; wait \"$child\""],
        ))
        .unwrap();
        let mut child = None;
        event(&events, |kind| {
            if *kind != TerminalEvent::Wakeup {
                return false;
            }
            // Look at the output, not the command line, to ensure sleep has started.
            contains_row(&terminal, |row| row.strip_prefix("child=").is_some_and(|pid| pid.parse::<u32>().is_ok()))
        });
        terminal.with_content(|term| {
            let mut row = String::new();
            for item in term.grid().display_iter() {
                row.push(item.cell.c);
                if item.point.column == term.grid().last_column() {
                    if let Some(pid) = row.trim().strip_prefix("child=").and_then(|pid| pid.parse::<u32>().ok()) {
                        child = Some(Pid::from_u32(pid));
                        break;
                    }
                    row.clear();
                }
            }
        });
        let child = child.unwrap();
        assert_eq!(terminal.exited(), None);
        if drop_terminal {
            drop(terminal);
            assert!(matches!(wait_exit(&events), TerminalEvent::Exit(_)));
        } else {
            terminal.kill();
            assert!(matches!(wait_exit(&events), TerminalEvent::Exit(_)));
            assert!(terminal.exited().is_some());
        }
        let start = Instant::now();
        let mut system = System::new();
        loop {
            system.refresh_processes(ProcessesToUpdate::Some(&[child]));
            if system.process(child).is_none_or(|proc| proc.status() == ProcessStatus::Zombie) {
                break;
            }
            assert!(start.elapsed() < DEADLINE, "sleep survived terminal shutdown");
            thread::sleep(Duration::from_millis(10));
        }
    }
}

#[cfg(windows)]
#[test]
fn kill_ends_a_waiting_cmd() {
    let Some(shell) = shell() else { return };
    let temp = tempfile::tempdir().unwrap();
    let (terminal, events) =
        Terminal::spawn(options(&temp, shell, &["/D", "/Q", "/C", "echo waiting & ping -n 30 127.0.0.1 >nul"]))
            .unwrap();
    until_grid(&terminal, &events, |row| row == "waiting");
    terminal.kill();
    assert!(matches!(wait_exit(&events), TerminalEvent::Exit(_)));
    assert!(terminal.exited().is_some());
}

#[cfg(unix)]
#[test]
fn env_clipboard_bell_and_word_selection() {
    let Some(shell) = shell() else { return };
    let temp = tempfile::tempdir().unwrap();
    let (terminal, events) = Terminal::spawn(options(
        &temp,
        shell,
        &["-c", "printf '%s %s %s %s\\n' \"$TERM\" \"$COLORTERM\" \"$TERM_PROGRAM\" \"$OLIVINE_PTY_TEST\"; printf '\\007\\033]52;c;aGk=\\007'"],
    )).unwrap();
    assert_eq!(event(&events, |event| *event == TerminalEvent::Bell), TerminalEvent::Bell);
    let clipboard = TerminalEvent::Clipboard("hi".into());
    assert_eq!(event(&events, |event| event == &clipboard), clipboard);
    assert_eq!(wait_exit(&events), TerminalEvent::Exit(Some(0)));
    assert!(contains_row(&terminal, |row| row == "xterm-256color truecolor Olivine inherited"));
    terminal.start_word_selection(26, 0);
    assert_eq!(terminal.selected_text().as_deref(), Some("Olivine"));
    terminal.clear_selection();
    terminal.start_selection(25, 0, Side::Left);
    terminal.update_selection(31, 0, Side::Right);
    terminal.end_selection();
    assert_eq!(terminal.selected_text().as_deref(), Some("Olivine"));
}
