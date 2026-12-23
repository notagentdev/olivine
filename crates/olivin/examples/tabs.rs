//! The tab bar on its own: 30 tabs, one click activates, × removes.
//!
//! `cargo run -p olivin --example tabs -- 5` runs it for 5 seconds (the default).

use std::time::Duration;

use gpui::{
    App, Application, Bounds, Context, Entity, Render, Subscription, Timer, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, size,
};
use olivin::tabs::{TabBar, TabBarEvent, TabLabel};
use olivin_ui::theme;

struct TabsExample {
    bar: Entity<TabBar>,
    tabs: Vec<TabLabel>,
    active: Option<usize>,
    _events: Subscription,
}

impl TabsExample {
    fn new(cx: &mut Context<Self>) -> Self {
        let tabs: Vec<TabLabel> = (1..=30)
            .map(|number| TabLabel {
                title: format!("Note {number}"),
                dirty: number % 3 == 0,
                file_name: None,
                icon: None,
                pinned: false,
            })
            .collect();
        let active = tabs.get(19).map(|_| 19);
        let bar = cx.new(|cx| {
            let mut bar = TabBar::new(cx);
            bar.set_tabs(tabs.clone(), active, cx);
            bar
        });
        let events = cx.subscribe(&bar, |this, _, event, cx| {
            eprintln!("tabs example: {event:?}");
            match *event {
                TabBarEvent::Activate(index) => this.active = Some(index),
                TabBarEvent::Move { from, to } => {
                    if from < this.tabs.len() && to < this.tabs.len() {
                        let tab = this.tabs.remove(from);
                        this.tabs.insert(to, tab);
                    }
                }
                TabBarEvent::NewTab => {
                    this.tabs.push(TabLabel {
                        title: "Untitled".to_string(),
                        dirty: true,
                        file_name: None,
                        icon: None,
                        pinned: false,
                    });
                    this.active = this.tabs.len().checked_sub(1);
                }
                TabBarEvent::Unpin(index) => {
                    if let Some(tab) = this.tabs.get_mut(index) {
                        tab.pinned = false;
                    }
                }
                TabBarEvent::Close(index) => {
                    if index < this.tabs.len() {
                        this.tabs.remove(index);
                    }
                    this.active = match this.tabs.len() {
                        0 => None,
                        len => this.active.map(|active| active.min(len - 1)),
                    };
                }
            }
            let (tabs, active) = (this.tabs.clone(), this.active);
            this.bar.update(cx, |bar, cx| bar.set_tabs(tabs, active, cx));
        });
        Self { bar, tabs, active, _events: events }
    }
}

impl Render for TabsExample {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        div().flex().flex_col().size_full().bg(theme(cx).background).child(self.bar.clone())
    }
}

fn main() {
    let seconds: u64 = std::env::args().nth(1).and_then(|arg| arg.parse().ok()).unwrap_or(5);
    Application::new().with_assets(olivin_ui::Assets).run(move |cx: &mut App| {
        olivin_ui::init(cx);
        let bounds = Bounds::centered(None, size(px(700.), px(200.)), cx);
        if let Err(error) = cx.open_window(
            WindowOptions { window_bounds: Some(WindowBounds::Windowed(bounds)), ..Default::default() },
            |_, cx| cx.new(TabsExample::new),
        ) {
            eprintln!("tabs example: cannot open the window: {error}");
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
