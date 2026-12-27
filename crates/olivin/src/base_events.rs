//! Apply requests from the layout through the workspace's file operations.

use gpui::EntityId;
use olivin_base_view::{BaseViewEvent, NotePlace};
use olivin_core::LinkKind;
use olivin_markdown::PropertyValue;

use super::*;

impl Workspace {
    pub(super) fn base_event(
        &mut self,
        id: EntityId,
        event: &BaseViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.base_index(id) else { return };
        let Some(host) = self.tabs.get(index).and_then(Tab::path) else { return };
        match event {
            BaseViewEvent::Open { path, new_tab } => self.open_from_base(id, path, *new_tab, window, cx),
            BaseViewEvent::OpenLink { target, from } => {
                let (target, heading) = target
                    .split_once('#')
                    .map_or((target.as_str(), None), |(target, heading)| (target, Some(heading.to_owned())));
                let link = Link {
                    kind: LinkKind::Wiki,
                    target: target.into(),
                    heading,
                    alias: None,
                    embed: false,
                    range: 0..0,
                };
                self.follow_note_link(from, &link, window, cx);
            }
            BaseViewEvent::OpenUrl(url) => self.open_note_url(url, window, cx),
            BaseViewEvent::SetProperty { path, key, value } => self.set_base_property(path, key, value.as_ref(), cx),
            BaseViewEvent::MoveFile { path, folder } => self.move_path(path, folder.as_ref(), cx),
            BaseViewEvent::NewNote { properties, place } => {
                let folder = match place {
                    NotePlace::Host => host.parent(),
                    NotePlace::Folder(folder) => folder.clone(),
                };
                self.new_base_note(folder.as_ref(), properties, window, cx);
            }
            BaseViewEvent::ViewChanged(view) => self.edit_base(
                id,
                |file, shown| {
                    if let Some(current) = file.views.get_mut(*shown)
                        && current.name == view.name
                        && current.kind == view.kind
                    {
                        *current = view.clone();
                    }
                    Ok(())
                },
                cx,
            ),
            BaseViewEvent::Menu { menu, position } => {
                self.open_base_menu(id, base_menus::Page::Context(menu.clone()), *position, window, cx);
            }
        }
    }

    pub(super) fn open_from_base(
        &mut self,
        id: EntityId,
        path: &VaultPath,
        new_tab: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(index) = self.base_index(id) else { return };
        let Some(tab) = self.tabs.get(index) else { return };
        let group = tab.group;
        if !new_tab && tab.path() == Some(path) {
            return;
        }
        if !new_tab && tab.save.dirty {
            self.save(index, cx);
            if self.tabs.get(index).is_some_and(|tab| tab.save.dirty) {
                return;
            }
        }
        let target = Target::File(path.clone());
        // Only notes share their text between tabs: two tabs of another file would save over each other.
        if path.kind() != FileKind::Note
            && let Some(open) = self.tab_of(&target)
        {
            return self.activate(open, window, cx);
        }
        let Some((kind, save)) = self.build_view(&target, false, window, cx) else { return };
        if new_tab {
            self.push_tab(target, kind, save, group, window, cx);
        } else {
            self.forget_passage_tab(index);
            let Some(tab) = self.tabs.get_mut(index) else { return };
            *tab = Tab { kind, save, pinned: tab.pinned, ..Tab::new(group, target) };
            self.connect_view(index, window, cx);
            self.activate(index, window, cx);
            self.layout_changed(cx);
        }
    }

    fn set_base_property(
        &mut self,
        path: &VaultPath,
        key: &str,
        value: Option<&PropertyValue>,
        cx: &mut Context<Self>,
    ) {
        if path.kind() != FileKind::Note {
            return;
        }
        let edit = |text: &str| match value {
            Some(value) => Some(olivin_markdown::set_property(text, key, value)),
            None => olivin_markdown::remove_property(text, key),
        };
        if let Some(editor) = self.open_editor(path).cloned() {
            editor.update(cx, |editor, cx| {
                if let Some(edit) = edit(editor.text()) {
                    editor.edit(&edit, cx);
                }
            });
            return;
        }
        let old = match self.note_text(path, cx) {
            Ok(text) => text,
            Err(error) => return self.report(format!("{path}: {error}"), cx),
        };
        let Some(text) = edit(&old).and_then(|edit| edit.apply(&old)) else { return };
        let result = match self.write_tab(path, Some(&old), &text, cx) {
            Ok(result) => result,
            Err(error) => return self.report(format!("cannot save {path}: {error}"), cx),
        };
        self.saved_document(path.clone(), text, result, cx);
    }

    pub(super) fn new_base_note(
        &mut self,
        folder: Option<&VaultPath>,
        properties: &[(String, PropertyValue)],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut text = String::new();
        for (key, value) in properties {
            if let Some(updated) = olivin_markdown::set_property(&text, key, value).apply(&text) {
                text = updated;
            }
        }
        match self.session.create_numbered(folder, "Untitled", "md", &text) {
            Ok((path, change)) => {
                self.wrote_file(&path, &text, cx);
                self.changed(change, cx);
                self.open_path(&path, window, cx);
            }
            Err(error) => self.report(format!("cannot create note: {error}"), cx),
        }
    }
}
