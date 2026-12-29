//! Window geometry belongs to the computer, independently of a vault's tabs and panels.

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Bounds, Context, Pixels, Window, WindowBounds, WindowOptions, px, size};
use serde::{Deserialize, Serialize};

#[derive(Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Windowed,
    Maximized,
    Fullscreen,
}

#[derive(Deserialize, Serialize)]
struct Placement {
    display: Option<String>,
    mode: Mode,
    bounds: Bounds<Pixels>,
}

impl Placement {
    fn capture(window: &Window, cx: &App) -> Self {
        let state = window.inner_window_bounds();
        let mut bounds = state.get_bounds();
        let mode = match state {
            WindowBounds::Windowed(_) => {
                // A native title bar adds to the frame. Opening takes the content size.
                bounds.size = window.viewport_size();
                Mode::Windowed
            }
            WindowBounds::Maximized(_) => Mode::Maximized,
            WindowBounds::Fullscreen(_) => Mode::Fullscreen,
        };
        let display = window.display(cx).and_then(|screen| screen.uuid().ok()).map(|id| id.to_string());
        Self { display, mode, bounds }
    }

    fn valid(&self) -> bool {
        let Bounds { origin, size } = self.bounds;
        [origin.x, origin.y, size.width, size.height].into_iter().all(|n| f32::from(n).is_finite())
            && size.width > px(0.)
            && size.height > px(0.)
    }

    fn fit(self, screen: Bounds<Pixels>, missing: bool) -> WindowBounds {
        let mut bounds = self.bounds;
        bounds.size.width = bounds.size.width.min(screen.size.width);
        bounds.size.height = bounds.size.height.min(screen.size.height);
        if missing {
            bounds = Bounds::centered_at(screen.center(), bounds.size);
        } else {
            bounds.origin.x = bounds.origin.x.max(screen.left()).min(screen.right() - bounds.size.width);
            bounds.origin.y = bounds.origin.y.max(screen.top()).min(screen.bottom() - bounds.size.height);
        }
        match self.mode {
            Mode::Windowed => WindowBounds::Windowed(bounds),
            Mode::Maximized => WindowBounds::Maximized(bounds),
            Mode::Fullscreen => WindowBounds::Fullscreen(bounds),
        }
    }
}

pub(crate) fn options(file: Option<&Path>, (width, height): (u32, u32), cx: &App) -> WindowOptions {
    let saved = file
        .and_then(|file| std::fs::read(file).ok())
        .and_then(|bytes| serde_json::from_slice::<Placement>(&bytes).ok())
        .filter(Placement::valid);
    if let Some(saved) = saved {
        let display = saved.display.as_ref().and_then(|id| {
            cx.displays().into_iter().find(|display| display.uuid().is_ok_and(|uuid| uuid.to_string() == *id))
        });
        let missing = saved.display.is_some() && display.is_none();
        if let Some(screen) = display.or_else(|| cx.primary_display()) {
            return WindowOptions {
                display_id: Some(screen.id()),
                window_bounds: Some(saved.fit(screen.bounds(), missing)),
                ..Default::default()
            };
        }
    }
    WindowOptions {
        window_bounds: Some(WindowBounds::centered(size(px(width as f32), px(height as f32)), cx)),
        ..Default::default()
    }
}

struct Pending {
    file: PathBuf,
    latest: Cell<Option<Placement>>,
}

impl Pending {
    fn flush(&self) {
        if let Some(placement) = self.latest.take()
            && let Err(error) = crate::settings::write_json(&self.file, &serde_json::json!(placement))
        {
            eprintln!("olivin: cannot save window placement: {error}");
        }
    }
}

/// Coalesce moves and resizes, including the last one before closing a window or quitting the app.
pub(crate) fn watch<T: 'static>(file: PathBuf, window: &mut Window, cx: &mut Context<T>) {
    let pending = Rc::new(Pending { file, latest: Cell::new(None) });
    let quit = pending.clone();
    let subscription = cx.on_app_quit(move |_, _| {
        quit.flush();
        async {}
    });
    let close = pending.clone();
    cx.on_release(move |_, _| {
        drop(subscription);
        close.flush();
    })
    .detach();
    let mut timer = None;
    cx.observe_window_bounds(window, move |_, window, cx| {
        let placement = Placement::capture(window, cx);
        if placement.valid() {
            pending.latest.set(Some(placement));
            let save = pending.clone();
            let delay = cx.background_executor().timer(Duration::from_millis(250));
            drop(timer.replace(cx.spawn(async move |_, _| {
                delay.await;
                save.flush();
            })));
        }
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui_tests::{Fixture, advance, opening, repaint, start};
    use gpui::{TestAppContext, point};

    #[gpui::test]
    fn resize_saves_the_last_bounds_and_close_flushes_immediately(cx: &mut TestAppContext) {
        let fixture = Fixture::new(&[("a.md", "one")]);
        let file = fixture.dir.path().join("window.json");
        let (root, cx) = start(cx, &fixture, opening(&fixture));
        root.update_in(cx, |_, window, cx| watch(file.clone(), window, cx));
        cx.simulate_resize(size(px(840.), px(510.)));
        repaint(cx);
        advance(cx, 150);
        let last = size(px(930.), px(580.));
        cx.simulate_resize(last);
        repaint(cx);
        advance(cx, 150);
        assert!(!file.exists());
        advance(cx, 110);
        let restored = cx.read(|app| options(Some(&file), (1200, 800), app));
        assert_eq!(restored.window_bounds.unwrap().get_bounds().size, last);
        assert!(restored.display_id.is_some());

        let final_size = size(px(920.), px(600.));
        cx.simulate_resize(final_size);
        repaint(cx);
        drop(root);
        cx.update(|window, _| window.remove_window());
        cx.run_until_parked();
        let saved: Placement = serde_json::from_slice(&std::fs::read(file).unwrap()).unwrap();
        assert_eq!(saved.bounds.size, final_size);
    }

    #[test]
    fn placement_preserves_position_and_mode_and_recovers_on_a_smaller_display() {
        let screen = Bounds::new(point(px(0.), px(0.)), size(px(1440.), px(900.)));
        let bounds = Bounds::new(point(px(137.), px(62.)), size(px(900.), px(700.)));
        let saved = |mode| Placement { display: None, mode, bounds };
        assert_eq!(saved(Mode::Windowed).fit(screen, false), WindowBounds::Windowed(bounds));
        assert_eq!(saved(Mode::Fullscreen).fit(screen, false), WindowBounds::Fullscreen(bounds));
        let centered = Bounds::centered_at(screen.center(), bounds.size);
        assert_eq!(saved(Mode::Maximized).fit(screen, true), WindowBounds::Maximized(centered));
        let small = Bounds::new(point(px(0.), px(0.)), size(px(800.), px(600.)));
        assert_eq!(saved(Mode::Windowed).fit(small, false), WindowBounds::Windowed(small));
    }

    #[gpui::test]
    fn invalid_geometry_and_explicit_sizes_use_the_requested_defaults(cx: &mut TestAppContext) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("window.json");
        std::fs::write(&path, "broken").unwrap();
        cx.read(|app| {
            let from = |file| options(file, (860, 620), app).window_bounds.unwrap().get_bounds().size;
            assert_eq!(from(Some(path.as_path())), size(px(860.), px(620.)));
            let invalid = Placement { display: None, mode: Mode::Windowed, bounds: Bounds::default() };
            std::fs::write(&path, serde_json::to_vec(&invalid).unwrap()).unwrap();
            assert_eq!(from(Some(path.as_path())), size(px(860.), px(620.)));
            assert_eq!(from(None), size(px(860.), px(620.)));
        });
    }
}
