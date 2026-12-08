//! The quick switcher on its own: 30 made-up notes, typing narrows them down.
//!
//! `cargo run -p olivin --example switcher -- 5` runs it for 5 seconds (the default).

use std::time::Duration;

use gpui::{
    App, Application, Bounds, Context, Entity, Focusable, Render, Subscription, Timer, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};
use olivin::FileMatch;
use olivin::switcher::{Switcher, SwitcherEvent};
use olivin_core::VaultPath;
use olivin_ui::theme;

/// The files the example pretends the vault holds.
fn notes() -> Vec<String> {
    (1..=30)
        .map(|number| match number % 3 {
            0 => format!("notes/daily/Note {number}.md"),
            1 => format!("notes/Note {number}.md"),
            _ => format!("boards/Note {number}.canvas"),
        })
        .collect()
}

struct SwitcherExample {
    switcher: Entity<Switcher>,
    names: Vec<String>,
    _events: Subscription,
}

impl SwitcherExample {
    fn new(cx: &mut Context<Self>) -> Self {
        let names = notes();
        let switcher = cx.new(Switcher::new);
        let events = cx.subscribe(&switcher, |this, _, event, cx| {
            eprintln!("switcher example: {event:?}");
            if let SwitcherEvent::Query(query) = event {
                let matches = this.matches(query);
                this.switcher.update(cx, |switcher, cx| switcher.set_matches(matches, cx));
            }
        });
        Self { switcher, names, _events: events }
    }

    /// The files whose names `query` matches, as the switcher wants them.
    fn matches(&self, query: &str) -> Vec<FileMatch> {
        let names: Vec<&str> = self.names.iter().map(String::as_str).collect();
        olivin_index::match_names(query, &names, 50)
            .into_iter()
            .filter_map(|found| {
                let name = names.get(found.index)?;
                Some(FileMatch { path: VaultPath::new(name)?, positions: found.positions })
            })
            .collect()
    }
}

impl Render for SwitcherExample {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = theme(cx).clone();
        let mut vault = div().flex().flex_col().gap_1().p_4();
        for name in &self.names {
            vault = vault.child(div().text_sm().text_color(theme.text_muted).child(name.clone()));
        }

        div()
            .size_full()
            .bg(theme.background)
            .text_color(theme.text)
            .text_sm()
            .child(vault)
            .child(div().absolute().top_4().left_4().child(self.switcher.clone()))
    }
}

fn main() {
    let seconds: u64 = std::env::args().nth(1).and_then(|arg| arg.parse().ok()).unwrap_or(5);
    Application::new().with_assets(olivin_ui::Assets).run(move |cx: &mut App| {
        olivin_ui::init(cx);
        olivin_editor::init(cx);
        olivin::switcher::init(cx);
        let bounds = Bounds::centered(None, size(px(800.), px(600.)), cx);
        let window = match cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
            |_, cx| cx.new(SwitcherExample::new),
        ) {
            Ok(window) => window,
            Err(error) => {
                eprintln!("switcher example: cannot open the window: {error}");
                cx.quit();
                return;
            }
        };
        // The field takes the focus, so typing goes into the switcher.
        window
            .update(cx, |view, window, cx| {
                let handle = view.switcher.read(cx).focus_handle(cx);
                window.focus(&handle);
            })
            .ok();
        cx.spawn(async move |cx| {
            Timer::after(Duration::from_secs(seconds)).await;
            cx.update(|cx| cx.quit()).ok();
        })
        .detach();
    });
}
