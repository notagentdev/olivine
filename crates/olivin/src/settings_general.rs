//! The settings page "General".

use crate::named;
use gpui::{Context, div, prelude::*};

use super::{Item, SettingsEvent, SettingsView};
use crate::commands::actions::About;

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
        ]
    }
}
