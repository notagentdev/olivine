//! The search panel on its own, over forty notes it keeps in memory.
//!
//! `cargo run -p olivin --example search [seconds]` runs it for 5 seconds by default.
//!
//! Type a word: "search" and "panel" are in every note, "日本" only in one, so
//! the counts, the marked matches, the options row and `down` / `up` / `enter` /
//! `escape` can be tried without a vault.

use std::time::Duration;

use gpui::{
    App, Application, Bounds, Context, Entity, Render, Subscription, Timer, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, size,
};
use olivin::search_panel::{SearchPanel, SearchPanelEvent, SearchPreferences};
use olivin_core::VaultPath;
use olivin_index::SearchIndex;
use olivin_ui::theme;

struct SearchExample {
    panel: Entity<SearchPanel>,
    _events: Subscription,
}

impl SearchExample {
    fn new(cx: &mut Context<Self>) -> Self {
        let index = vault();
        let panel = cx.new(|cx| {
            let mut panel = SearchPanel::new(SearchPreferences::default(), cx);
            panel.set_index(index, cx);
            panel
        });
        let events = cx.subscribe(&panel, |_, _, event: &SearchPanelEvent, _| {
            eprintln!("search example: {event:?}");
        });
        Self { panel, _events: events }
    }
}

impl Render for SearchExample {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().size_full().bg(theme(cx).background).child(self.panel.clone())
    }
}

/// Forty notes that all say the same thing, and one that says it in Japanese.
fn vault() -> SearchIndex {
    let mut index = SearchIndex::new();
    for number in 1..=40 {
        let text = format!("Note {number}.\n\nThe search panel shows only what it is given.\n");
        add(&mut index, &format!("notes/note-{number}.md"), &text);
    }
    add(&mut index, "notes/japanese.md", "日本語のノートと日本\n");
    index
}

fn add(index: &mut SearchIndex, rel: &str, text: &str) {
    match VaultPath::new(rel) {
        Some(path) => index.set(path, text),
        None => eprintln!("search example: {rel:?} is not a vault path"),
    }
}

fn main() {
    let seconds: u64 = std::env::args().nth(1).and_then(|arg| arg.parse().ok()).unwrap_or(5);
    Application::new().with_assets(olivin_ui::Assets).run(move |cx: &mut App| {
        olivin_ui::init(cx);
        olivin_editor::init(cx);
        olivin::search_panel::init(cx);
        let bounds = Bounds::centered(None, size(px(500.), px(700.)), cx);
        if let Err(error) = cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
            |_, cx| cx.new(SearchExample::new),
        ) {
            eprintln!("search example: cannot open the window: {error}");
            cx.quit();
            return;
        }
        cx.spawn(async move |cx| {
            Timer::after(Duration::from_secs(seconds)).await;
            cx.update(|cx| cx.quit()).ok();
        })
        .detach();
    });
}
