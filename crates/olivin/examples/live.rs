//! Prints the batches of vault events the app receives, with no window.
//!
//! `cargo run -p olivin --example live -- <folder> [seconds]`
//!
//! A thread of its own creates a note in the folder after 1 s, changes it after
//! 2 s and deletes it after 3 s, so one run shows the whole path working.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::thread;
use std::time::Duration;

use gpui::{App, Application};
use olivin::live::watch;
use olivin_vault::Vault;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let Some(folder) = args.next() else {
        eprintln!("usage: live <folder> [seconds]");
        return ExitCode::FAILURE;
    };
    let seconds = match args.next() {
        None => 5,
        Some(text) => match text.parse::<u64>() {
            Ok(seconds) => seconds,
            Err(_) => {
                eprintln!("seconds must be a number, got {text:?}");
                return ExitCode::FAILURE;
            }
        },
    };
    let folder = PathBuf::from(folder);
    let vault = match Vault::open(folder.clone()) {
        Ok(vault) => vault,
        Err(error) => {
            eprintln!("live: cannot open {}: {error}", folder.display());
            return ExitCode::FAILURE;
        }
    };

    thread::spawn(move || demo(&folder));

    Application::new().run(move |cx: &mut App| {
        let watcher = match watch(&vault, cx, |events, _| eprintln!("{events:?}")) {
            Ok(watcher) => watcher,
            Err(error) => {
                eprintln!("live: cannot watch: {error}");
                cx.quit();
                return;
            }
        };
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(seconds)).await;
            drop(watcher);
            let _ = cx.update(|cx| cx.quit());
        })
        .detach();
    });
    ExitCode::SUCCESS
}

/// Creates, changes and deletes a note in `folder`, one second apart.
fn demo(folder: &Path) {
    let note = folder.join("live-demo.md");
    for text in [Some("first\n"), Some("second\n"), None] {
        thread::sleep(Duration::from_secs(1));
        let action = match text {
            Some(text) => std::fs::write(&note, text),
            None => std::fs::remove_file(&note),
        };
        if let Err(error) = action {
            eprintln!("live: {error}");
        }
    }
}
