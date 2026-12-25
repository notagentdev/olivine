//! The settings page "General".

use crate::named;
use gpui::{Context, Div, div, prelude::*};

use super::{Item, SettingsEvent, SettingsView};
use crate::commands::actions::About;
use crate::settings::MAX_BACKGROUND_WIDGETS;

impl SettingsView {
    pub(super) fn general_items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        vec![
            Item::row(
                "version",
                "Version",
                concat!("Olivine ", env!("CARGO_PKG_VERSION")),
                self.button(
                    "settings-about",
                    "About",
                    false,
                    |this, window, cx| {
                        this.commit_focused(window, cx);
                        window.dispatch_action(Box::new(About), cx);
                    },
                    cx,
                ),
            ),
            Item::row(
                "startup-notice",
                "Notify if startup takes longer than expected",
                "Report unusually slow starts in the status bar.",
                div()
                    .flex()
                    .flex_col()
                    .child(self.switch(
                        "settings-startup-notice",
                        self.startup_notice,
                        |this, _, cx| {
                            this.startup_notice = !this.startup_notice;
                            cx.emit(SettingsEvent::StartupNotice(this.startup_notice));
                            cx.notify();
                        },
                        cx,
                    ))
                    .children(self.startup_time.as_ref().map(|line| named(div(), "startup-time").child(line.clone()))),
            ),
            Item::row(
                "background-widgets",
                "Widgets that may run in the background",
                "How many run on without being seen. One more asks you first.",
                self.background_stepper(cx),
            ),
        ]
    }

    fn background_stepper(&self, cx: &mut Context<Self>) -> Div {
        let step = |key, sign, to: u32, cx: &mut Context<Self>| {
            self.button(
                key,
                sign,
                false,
                move |this, _, cx| {
                    this.max_background_widgets = to;
                    cx.emit(SettingsEvent::MaxBackgroundWidgets(to));
                    cx.notify();
                },
                cx,
            )
        };
        let now = self.max_background_widgets;
        div()
            .flex()
            .items_center()
            .gap_2()
            .child(step("settings-background-widgets-less", "−", now.saturating_sub(1), cx))
            .child(named(div(), "settings-background-widgets-value").child(now.to_string()))
            .child(step("settings-background-widgets-more", "+", (now + 1).min(MAX_BACKGROUND_WIDGETS), cx))
    }
}
