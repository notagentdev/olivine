//! The settings page "Interface".

use gpui::Context;

use crate::settings::{Feature, RIBBON_BUTTONS, WindowFrame, window_frame_name};

use super::{Item, SettingsEvent, SettingsView, button_group};

impl SettingsView {
    #[cfg(test)]
    pub(crate) fn interface_rows_for_test(&self, cx: &mut Context<Self>) -> Vec<&'static str> {
        self.interface_items(cx)
            .into_iter()
            .filter_map(|item| match item {
                Item::Row { key, .. } => Some(key),
                _ => None,
            })
            .collect()
    }

    pub(super) fn interface_items(&self, cx: &mut Context<Self>) -> Vec<Item> {
        let mut items = vec![
            Item::row(
                "tab-header",
                "Show tab title bar",
                "Show the header at the top of every tab.",
                self.switch("settings-tab-header", self.tab_header, |this, _, cx| this.toggle_tab_header(cx), cx),
            ),
            Item::row(
                "ribbon",
                "Show ribbon",
                "Show the strip of buttons at the left edge of the window.",
                self.switch("settings-ribbon", self.ribbon, |this, _, cx| this.toggle_ribbon(cx), cx),
            ),
        ];
        items.push(Item::Heading("Notifications"));
        for (key, setting, title, help, default) in [
            (
                "notifications-enabled",
                "enabled",
                "Show system notifications",
                "Show reminders, widget alerts and agent questions without including private details. Off by default.",
                false,
            ),
            (
                "notifications-reminders",
                "reminders",
                "Task reminders",
                "A reminder of a task line that came due.",
                true,
            ),
            ("notifications-alerts", "alerts", "Widget alerts", "A new alert of a widget.", true),
            (
                "notifications-asks",
                "asks",
                "Agent questions",
                "A question of the agent API that waits for an answer.",
                true,
            ),
        ] {
            let on =
                self.feature(Feature::Notifications).get(setting).and_then(|value| value.as_bool()).unwrap_or(default);
            items.push(Item::row(
                key,
                title,
                help,
                self.switch(
                    &format!("settings-{key}"),
                    on,
                    move |this, _, cx| this.set_feature(Feature::Notifications, setting, (!on).into(), cx),
                    cx,
                ),
            ));
        }
        if self.ribbon {
            items.push(Item::Heading("Ribbon buttons"));
            items.extend(RIBBON_BUTTONS.map(|(name, key, title)| {
                let shown = !self.ribbon_hidden.contains(name);
                Item::row(
                    key,
                    title,
                    "",
                    self.switch(
                        &format!("settings-{key}"),
                        shown,
                        move |this, _, cx| {
                            let shown = this.ribbon_hidden.remove(name);
                            if !shown {
                                this.ribbon_hidden.insert(name);
                            }
                            cx.emit(SettingsEvent::RibbonButton { name, shown });
                            cx.notify();
                        },
                        cx,
                    ),
                )
            }));
        }
        let frames = [(WindowFrame::Custom, "Olivine frame"), (WindowFrame::Native, "Native frame")]
            .into_iter()
            .map(|(frame, label)| {
                self.button(
                    &format!("settings-frame-{}", window_frame_name(frame)),
                    label,
                    self.window_frame == frame,
                    move |this, _, cx| {
                        this.window_frame = frame;
                        cx.emit(SettingsEvent::WindowFrame(frame));
                        cx.notify();
                    },
                    cx,
                )
            })
            .collect();
        items.push(Item::row(
            "window-frame",
            "Window frame style",
            "The frame of the window: the one of Olivine, or the one of the operating system above the header. Takes effect at the next start of the app.",
            button_group(frames),
        ));
        items
    }
}
