//! A note tab's editable filename, hosted above the document rather than in it.

#[cfg(test)]
#[path = "inline_title_tests.rs"]
mod inline_title_tests;

use gpui::{
    App, Context, Entity, EntityId, Focusable, IntoElement, KeyBinding, Render, Subscription, WeakEntity, Window,
    actions, div, prelude::*,
};
use olivin_editor::{Editor, HostView, Mode, layout::paragraph_metrics};
use olivin_ui::FONT_TEXT;

use super::{TabKind, Workspace};

actions!(inline_title, [Commit, Cancel]);

pub(crate) fn init(cx: &mut App) {
    for context in ["InlineTitle > Input", "InlineTitle > Reading"] {
        cx.bind_keys([
            KeyBinding::new("enter", Commit, Some(context)),
            KeyBinding::new("down", Commit, Some(context)),
            KeyBinding::new("escape", Cancel, Some(context)),
        ]);
    }
}

pub(super) struct InlineTitle {
    field: Entity<Editor>,
    view: Entity<TitleView>,
}

impl InlineTitle {
    fn new(name: String, mode: Mode, cx: &mut Context<Workspace>) -> Self {
        let field = cx.new(|cx| {
            let mut field = Editor::single_line_heading(name, cx);
            field.set_mode(mode, cx);
            field
        });
        let workspace = cx.entity().downgrade();
        let view = cx.new(|_| TitleView { field: field.clone(), workspace, blur: None });
        Self { field, view }
    }

    pub(super) fn attach(&self, note: &Entity<Editor>, scale: f32, cx: &mut App) {
        self.field.update(cx, |field, cx| field.set_scale(scale, cx));
        let (_, height) = paragraph_metrics(Some(1), FONT_TEXT * scale);
        note.update(cx, |note, cx| {
            note.set_lead(Some(HostView { view: self.view.clone().into(), height, fit: None }), cx)
        });
    }

    pub(super) fn set_mode(&self, mode: Mode, cx: &mut App) {
        self.field.update(cx, |field, cx| field.set_mode(mode, cx));
    }

    pub(super) fn reset(&self, name: &str, cx: &mut App) {
        if self.field.read(cx).text() != name {
            self.field.update(cx, |field, cx| field.set_text(name.to_owned(), cx));
        }
    }
}

struct TitleView {
    field: Entity<Editor>,
    workspace: WeakEntity<Workspace>,
    blur: Option<Subscription>,
}

impl TitleView {
    fn finish(&self, commit: bool, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let id = self.field.entity_id();
        let _ = self.workspace.update(cx, |workspace, cx| workspace.finish_inline_title(id, commit, window, cx));
    }
}

impl Render for TitleView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.blur.is_none() {
            let handle = self.field.focus_handle(cx);
            self.blur = Some(cx.on_blur(&handle, window, |this, _, cx| this.finish(true, None, cx)));
        }
        div()
            .id("inline-title")
            .debug_selector(|| "inline-title".to_owned())
            .key_context("InlineTitle")
            .size_full()
            .on_action(cx.listener(|this, _: &Commit, window, cx| this.finish(true, Some(window), cx)))
            .on_action(cx.listener(|this, _: &Cancel, window, cx| this.finish(false, Some(window), cx)))
            .child(self.field.clone())
    }
}

impl Workspace {
    #[cfg(test)]
    pub(crate) fn note_inline_titles_for_test(&self) -> Vec<bool> {
        self.tabs
            .iter()
            .filter(|tab| matches!(tab.kind, TabKind::Note(_)))
            .map(|tab| tab.inline_title.is_some())
            .collect()
    }

    pub(super) fn apply_inline_title(&mut self, show: bool, cx: &mut Context<Self>) {
        if self.inline_title == show {
            return;
        }
        self.inline_title = show;
        for index in 0..self.tabs.len() {
            self.sync_inline_title(index, cx);
        }
        if let Some(view) = &self.settings_view {
            view.update(cx, |view, cx| view.sync_inline_title(show, cx));
        }
        cx.notify();
    }

    pub(super) fn sync_inline_title(&mut self, index: usize, cx: &mut Context<Self>) {
        let scale = self.note_scale();
        let Some(tab) = self.tabs.get_mut(index) else { return };
        let TabKind::Note(note) = &tab.kind else {
            tab.inline_title = None;
            return;
        };
        if self.inline_title {
            if tab.inline_title.is_none()
                && let Some(path) = tab.path()
            {
                let title = InlineTitle::new(path.stem().to_owned(), note.read(cx).mode(), cx);
                title.attach(note, scale, cx);
                tab.inline_title = Some(title);
            }
        } else if tab.inline_title.take().is_some() {
            note.update(cx, |note, cx| note.set_lead(None, cx));
        }
    }

    pub(super) fn focus_inline_title(&self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(title) = self.tabs.get(index).and_then(|tab| tab.inline_title.as_ref()) {
            title.field.update(cx, |field, cx| field.move_to_end(cx));
            window.focus(&title.field.focus_handle(cx));
        }
    }

    fn finish_inline_title(&mut self, id: EntityId, commit: bool, window: Option<&mut Window>, cx: &mut Context<Self>) {
        let Some((index, tab, title)) = self.tabs.iter().enumerate().find_map(|(index, tab)| {
            let title = tab.inline_title.as_ref().filter(|title| title.field.entity_id() == id)?;
            Some((index, tab, title))
        }) else {
            return;
        };
        let Some(path) = tab.path().cloned() else { return };
        let field = title.field.read(cx);
        let name = field.text().trim();
        if commit
            && field.mode() != Mode::Reading
            && field.text() != path.stem()
            && !name.is_empty()
            && name != path.stem()
        {
            let name = name.to_owned();
            self.rename_path(&path, &name, cx);
        }
        if let Some(tab) = self.tabs.get(index) {
            // On refusal (or Escape), this is still the old path. After a successful rename it is the new one.
            if let Some((title, path)) = tab.inline_title.as_ref().zip(tab.path()) {
                title.reset(path.stem(), cx);
            }
            if let (Some(window), TabKind::Note(note)) = (window, &tab.kind) {
                note.update(cx, |note, cx| note.focus_start(window, cx));
            }
        }
    }
}
