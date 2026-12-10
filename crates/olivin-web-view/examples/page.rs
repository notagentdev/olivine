//! A native page with an ordinary gpui toolbar: `cargo run -p olivin-web-view --example page -- <address>`.

use gpui::{
    App, Application, Bounds, Context, Entity, IntoElement, Render, TitlebarOptions, Window, WindowBounds,
    WindowOptions, div, prelude::*, px, size,
};
use olivin_ui::{Assets, FONT_UI_SMALL, IconName, icon_button, init, theme, tooltip};
use olivin_web_view::WebView;

struct Demo {
    page: Entity<WebView>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Command {
    Back,
    Forward,
    Reload,
    ToggleShown,
}

impl Demo {
    fn new(address: &str, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let page = cx.new(|cx| {
            let mut page = WebView::new(address, window, cx);
            page.set_shown(true, cx);
            page
        });
        cx.observe(&page, |_, _, cx| cx.notify()).detach();
        Self { page }
    }
}

impl Render for Demo {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let state = self.page.read(cx);
        let page = self.page.clone();
        let bar = toolbar(
            state.address().to_owned(),
            state.shown(),
            move |command, cx| {
                page.update(cx, |page, cx| match command {
                    Command::Back => page.back(cx),
                    Command::Forward => page.forward(cx),
                    Command::Reload => page.reload(cx),
                    Command::ToggleShown => page.set_shown(!page.shown(), cx),
                });
            },
            cx,
        );
        div().size_full().flex().flex_col().child(bar).child(div().flex_1().min_h_0().child(self.page.clone()))
    }
}

fn toolbar(
    address: String,
    shown: bool,
    on_command: impl Fn(Command, &mut App) + Clone + 'static,
    cx: &App,
) -> impl IntoElement {
    let theme = theme(cx);
    let (toggle, toggle_label) = if shown { (IconName::EyeClosed, "Hide page") } else { (IconName::Eye, "Show page") };
    div()
        .flex()
        .flex_none()
        .h(px(36.0))
        .items_center()
        .gap_1()
        .px_2()
        .bg(theme.tab_strip)
        .text_color(theme.text)
        .text_size(FONT_UI_SMALL)
        .children(
            [
                ("back", IconName::ArrowLeft, "Back", Command::Back),
                ("forward", IconName::ArrowRight, "Forward", Command::Forward),
                ("reload", IconName::Refresh, "Reload", Command::Reload),
                ("toggle", toggle, toggle_label, Command::ToggleShown),
            ]
            .into_iter()
            .map(|(id, icon, label, command)| {
                let on_command = on_command.clone();
                icon_button(id, icon, cx)
                    .debug_selector(|| id.to_owned())
                    .tooltip(tooltip(label))
                    .on_click(move |_, _, cx| on_command(command, cx))
            }),
        )
        .child(div().flex_1().min_w_0().truncate().child(address))
}

fn main() {
    let address = std::env::args().nth(1).unwrap_or_else(|| "https://example.com".to_owned());
    Application::new().with_assets(Assets).run(move |cx: &mut App| {
        init(cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(None, size(px(900.0), px(600.0)), cx))),
            titlebar: Some(TitlebarOptions { title: Some("Olivine web view".into()), ..Default::default() }),
            ..Default::default()
        };
        if let Err(error) = cx.open_window(options, |window, cx| cx.new(|cx| Demo::new(&address, window, cx))) {
            eprintln!("Cannot open the page example: {error}");
            cx.quit();
        }
    });
}

#[cfg(test)]
mod toolbar_tests {
    use std::{cell::RefCell, rc::Rc};

    use gpui::{Modifiers, TestAppContext};

    use super::*;

    struct Recorder(Rc<RefCell<Vec<Command>>>);

    impl Render for Recorder {
        fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
            let commands = self.0.clone();
            toolbar("https://example.com".to_owned(), true, move |command, _| commands.borrow_mut().push(command), cx)
        }
    }

    #[gpui::test]
    fn buttons_send_their_commands(cx: &mut TestAppContext) {
        let commands = Rc::new(RefCell::new(Vec::new()));
        let (_, cx) = cx.add_window_view(|_, _| Recorder(commands.clone()));
        cx.update(|window, cx| window.draw(cx).clear());
        for id in ["back", "forward", "reload", "toggle"] {
            let center = cx.debug_bounds(id).unwrap().center();
            cx.simulate_click(center, Modifiers::none());
        }
        assert_eq!(*commands.borrow(), [Command::Back, Command::Forward, Command::Reload, Command::ToggleShown]);
    }
}
