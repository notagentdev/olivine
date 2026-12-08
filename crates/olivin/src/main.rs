//! The Olivin desktop app.

// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::time::Duration;

use gpui::{App, Application, Bounds, TitlebarOptions, WindowBounds, WindowOptions, prelude::*, px, size};
use olivin::root::{Launch, Root};

fn main() {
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
            titlebar: Some(TitlebarOptions { title: Some("Olivin".into()), ..Default::default() }),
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
