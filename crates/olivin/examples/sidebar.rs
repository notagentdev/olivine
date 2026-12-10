//! The sidebar on its own, for looking at it and for scripted checks.
//!
//! `cargo run -p olivin --example sidebar -- <vault folder> [seconds]`

use std::{env, process::ExitCode, time::Duration};

use gpui::{
    App, Application, Bounds, Context, Entity, Render, TitlebarOptions, Window, WindowBounds, WindowOptions, div,
    prelude::*, px, size,
};
use olivin::sidebar::{Sidebar, SidebarEvent};
use olivin_vault::{Entry, Vault};

struct SidebarOnly {
    sidebar: Entity<Sidebar>,
}

impl SidebarOnly {
    fn new(vault_name: String, entries: Vec<Entry>, cx: &mut Context<Self>) -> Self {
        let sidebar = cx.new(|cx| Sidebar::new(vault_name, entries, cx));
        cx.subscribe(&sidebar, |_, _, event: &SidebarEvent, _| eprintln!("sidebar: {event:?}")).detach();
        Self { sidebar }
    }
}

impl Render for SidebarOnly {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().size_full().child(self.sidebar.clone())
    }
}

fn main() -> ExitCode {
    let mut args = env::args().skip(1);
    let (Some(folder), seconds) = (args.next(), args.next()) else {
        eprintln!("usage: sidebar <vault folder> [seconds]");
        return ExitCode::FAILURE;
    };
    let seconds = match seconds {
        Some(text) => match text.parse::<u64>() {
            Ok(seconds) => seconds,
            Err(_) => {
                eprintln!("seconds must be a number, got {text:?}");
                return ExitCode::FAILURE;
            }
        },
        None => 5,
    };

    let vault = match Vault::open(&folder) {
        Ok(vault) => vault,
        Err(error) => {
            eprintln!("{folder}: {error}");
            return ExitCode::FAILURE;
        }
    };
    let entries = match vault.scan() {
        Ok(entries) => entries,
        Err(error) => {
            eprintln!("{folder}: {error}");
            return ExitCode::FAILURE;
        }
    };
    eprintln!("{}: {} entries", vault.name(), entries.len());

    Application::new().with_assets(olivin_ui::Assets).run(move |cx: &mut App| {
        olivin_ui::init(cx);
        // The rename field is an editor: its keys are bound by the editor crate.
        olivin_editor::init(cx);
        let name = vault.name();
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(300.), px(700.)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("Olivine sidebar".into()), ..Default::default() }),
            ..Default::default()
        };
        // The first folder open, so the tree shows more than its root level.
        let first_open = entries
            .iter()
            .find(|entry| entry.is_dir)
            .and_then(|folder| {
                let below = format!("{}/", folder.path);
                entries.iter().find(|entry| entry.path.as_str().starts_with(&below))
            })
            .map(|entry| entry.path.clone());
        let opened = cx.open_window(options, move |_, cx| {
            cx.new(move |cx| {
                let view = SidebarOnly::new(name, entries, cx);
                // A whiteboard is what the app shows here, so a file may be added
                // to one: the example turns the offer on.
                view.sidebar.update(cx, |sidebar, cx| {
                    sidebar.set_board_open(true, cx);
                    if let Some(path) = first_open.as_ref() {
                        sidebar.set_active(Some(path.clone()), cx);
                    }
                });
                view
            })
        });
        if let Err(error) = opened {
            eprintln!("sidebar: cannot open the window: {error}");
            cx.quit();
            return;
        }
        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.spawn(async move |cx| {
            cx.background_executor().timer(Duration::from_secs(seconds)).await;
            cx.update(|cx| cx.quit()).ok();
        })
        .detach();
    });
    ExitCode::SUCCESS
}
