//! The Olivine desktop app.

// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::time::Duration;

use gpui::{
    App, Application, Bounds, TitlebarOptions, WindowBounds, WindowDecorations, WindowOptions, point, prelude::*, px,
    size,
};
use olivin::root::{Launch, Root};

/// The application id of the window: the name of the desktop entry in
/// `packaging/linux/olivin.desktop`, so that Linux shows its icon for it.
const APP_ID: &str = "olivin";

fn main() {
    olivin::root::mark_process_start();
    Application::new().with_assets(olivin_ui::Assets).run(|cx: &mut App| {
        olivin_ui::init(cx);
        olivin_editor::init(cx);
        olivin_whiteboard::init(cx);
        olivin::init(cx);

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

        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(1200.), px(800.)), cx))),
            titlebar: Some(TitlebarOptions {
                title: Some("Olivine".into()),
                appears_transparent: true,
                traffic_light_position: Some(point(px(13.), px(13.))),
            }),
            window_decorations: Some(WindowDecorations::Server),
            app_id: Some(APP_ID.to_owned()),
            ..Default::default()
        };
        let launch = Launch::from_args(std::env::args().skip(1));
        if let Err(error) = cx.open_window(options, move |window, cx| cx.new(|cx| Root::new(launch, window, cx))) {
            eprintln!("olivin: cannot open the window: {error}");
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
    use super::APP_ID;

    /// The window and the desktop entry are one name: Linux finds the entry's
    /// icon for the window by it.
    #[test]
    fn the_desktop_entry_has_the_id_of_the_window() {
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../packaging/linux/olivin.desktop");
        let entry = std::fs::read_to_string(path).expect("the desktop entry");
        assert!(entry.lines().any(|line| line == format!("StartupWMClass={APP_ID}")), "{entry}");
    }
}
