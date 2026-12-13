//! Global Kanban preferences share the board's form, including resets to defaults.

use gpui::{AppContext, Context, Entity, IntoElement, Window};
use olivin_kanban_view::preferences::{PreferencesEvent, PreferencesForm};

use super::{Item, SettingsEvent, SettingsView};
use crate::settings::{Feature, Features};

pub(super) struct Page {
    form: Entity<PreferencesForm>,
}

impl Page {
    pub(super) fn new(features: &Features, _window: &mut Window, cx: &mut Context<SettingsView>) -> Self {
        let form = cx.new(|cx| PreferencesForm::new(features.kanban.clone(), cx));
        cx.subscribe(&form, |this, _, event, cx| {
            if let PreferencesEvent::Changed { values, .. } = event {
                this.features.kanban.clone_from(values);
                cx.emit(SettingsEvent::Feature(Feature::Kanban, values.clone()));
                cx.notify();
            }
        })
        .detach();
        Self { form }
    }
}

impl SettingsView {
    pub(super) fn kanban_items(&self, _window: &Window, _cx: &mut Context<Self>) -> Vec<Item> {
        vec![Item::Custom(self.kanban_page.form.clone().into_any_element())]
    }
}
