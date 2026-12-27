//! The Olivine desktop app.

// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Application};
use olivin::root::Launch;

/// The HTML the system clipboard holds now, or `None` when it holds none or
/// the clipboard cannot be opened. A Wayland session without XWayland gives
/// none, so the plain text is pasted.
fn clipboard_html() -> Option<String> {
    let mut clipboard = arboard::Clipboard::new().ok()?;
    clipboard.get().html().ok()
}

fn main() {
    // Started by Git to ask for a password: answer and end, without a window.
    if let Some(code) = olivin::root::git_askpass() {
        std::process::exit(code);
    }
    olivin::root::mark_process_start();
    Application::new().with_assets(olivin_ui::Assets).run(|cx: &mut App| {
        olivin_ui::init(cx);
        olivin_editor::init(cx);
        olivin_whiteboard::init(cx);
        olivin::init(cx);
        let reader: olivin_editor::HtmlSource = Rc::new(clipboard_html);
        olivin::set_html_paste(Some(reader), cx);

        // `OLIVIN_QUIT_AFTER=<seconds>`: quit by itself, for scripted checks, and
        // never take the focus from whoever is using the machine.
        let quit_after = std::env::var("OLIVIN_QUIT_AFTER").ok().and_then(|seconds| seconds.parse::<u64>().ok());
        if let Some(seconds) = quit_after {
            cx.spawn(async move |cx| {
                cx.background_executor().timer(Duration::from_secs(seconds)).await;
                cx.update(|cx| cx.quit()).ok();
            })
            .detach();
        }

        let launch = Launch::from_args(std::env::args().skip(1));
        if !olivin::root::open_window(launch, cx) {
            cx.quit();
            return;
        }
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        if quit_after.is_none() {
            cx.activate(true);
        }
    });
}

#[cfg(test)]
mod tests {
    use olivin::root::APP_ID;

    /// The window and the desktop entry are one name: Linux finds the entry's
    /// icon for the window by it.
    #[test]
    fn the_desktop_entry_has_the_id_of_the_window() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/linux/olivin.desktop");
        let entry = std::fs::read_to_string(path).expect("the desktop entry");
        assert!(entry.lines().any(|line| line == format!("StartupWMClass={APP_ID}")), "{entry}");
    }
}
