//! Multiple editor views of the same note, with one edit and save lifecycle.

use std::collections::HashSet;

use olivin_core::Edit;
use unicode_segmentation::GraphemeCursor;

use super::*;

/// The one splice from `old` to `new`, with endpoints the editor can accept.
fn difference(old: &str, new: &str) -> Option<Edit> {
    let mut start = old.bytes().zip(new.bytes()).take_while(|(a, b)| a == b).count();
    if start == old.len() && start == new.len() {
        return None;
    }
    while !old.is_char_boundary(start) || !new.is_char_boundary(start) {
        start -= 1;
    }
    while start > 0 {
        let before = boundary_at_or_before(old, start).min(boundary_at_or_before(new, start));
        if before == start {
            break;
        }
        start = before;
    }
    let mut suffix = old
        .bytes()
        .rev()
        .zip(new.bytes().rev())
        .take(old.len().min(new.len()) - start)
        .take_while(|(a, b)| a == b)
        .count();
    while !old.is_char_boundary(old.len() - suffix) || !new.is_char_boundary(new.len() - suffix) {
        suffix -= 1;
    }
    let suffix = shared_suffix_boundary(old, new, suffix);
    Some(Edit { range: start..old.len() - suffix, text: new.get(start..new.len() - suffix)?.to_owned() })
}

fn boundary_at_or_before(text: &str, at: usize) -> usize {
    let mut cursor = GraphemeCursor::new(at, text.len(), true);
    if cursor.is_boundary(text, 0) == Ok(true) {
        at
    } else {
        cursor.prev_boundary(text, 0).ok().flatten().unwrap_or_default()
    }
}

fn shared_suffix_boundary(old: &str, new: &str, suffix: usize) -> usize {
    let mut old_cursor = GraphemeCursor::new(old.len() - suffix, old.len(), true);
    let mut new_cursor = GraphemeCursor::new(new.len() - suffix, new.len(), true);
    let next = |cursor: &mut GraphemeCursor, text: &str| {
        text.len() - cursor.next_boundary(text, 0).ok().flatten().unwrap_or(text.len())
    };
    let mut a = if old_cursor.is_boundary(old, 0) == Ok(true) { suffix } else { next(&mut old_cursor, old) };
    let mut b = if new_cursor.is_boundary(new, 0) == Ok(true) { suffix } else { next(&mut new_cursor, new) };
    // Keep each cursor's context as we align boundaries (e.g. shifted flag pairs).
    while a != b {
        if a > b {
            a = next(&mut old_cursor, old);
        } else {
            b = next(&mut new_cursor, new);
        }
    }
    a
}

impl Workspace {
    /// The link belongs to open views. Renaming a file keeps the views linked.
    pub(super) fn toggle_linked_scroll(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get(index) else { return };
        let TabKind::Note(source) = &tab.kind else { return };
        let source = source.clone();
        let link = !tab.linked_scroll;
        let target = tab.target.clone();
        for peer in self.tabs.iter_mut().filter(|peer| peer.target == target) {
            peer.linked_scroll = link;
        }
        if link {
            self.follow_scroll(&source, source.read(cx).scroll_top(), cx);
        }
        cx.notify();
    }

    pub(super) fn follow_scroll(&self, source: &Entity<Editor>, top: f32, cx: &mut Context<Self>) {
        let Some(tab) = self
            .tabs
            .iter()
            .find(|tab| tab.linked_scroll && matches!(&tab.kind, TabKind::Note(editor) if editor == source))
        else {
            return;
        };
        for peer in self.tabs.iter().filter(|peer| peer.linked_scroll && peer.target == tab.target) {
            if let TabKind::Note(editor) = &peer.kind
                && editor != source
                && editor.read(cx).scroll_top() != top
            {
                editor.update(cx, |editor, cx| editor.set_scroll_top(top, cx));
            }
        }
    }

    pub(super) fn index_in_group(&self, group: GroupId, target: &Target) -> Option<usize> {
        // An ordinary open should leave the current copy and its caret in place.
        self.active
            .filter(|&index| self.tabs.get(index).is_some_and(|tab| tab.group == group && &tab.target == target))
            .or_else(|| self.tabs.iter().position(|tab| tab.group == group && &tab.target == target))
    }

    pub(super) fn show_note_in_group(
        &mut self,
        source: usize,
        group: GroupId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(source) else { return };
        if let Some(index) = self.index_in_group(group, &tab.target) {
            self.activate(index, window, cx);
        } else {
            self.duplicate_note(source, group, window, cx);
        }
    }

    pub(super) fn duplicate_note(
        &mut self,
        source: usize,
        group: GroupId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.tabs.get(source) else { return };
        let target = tab.target.clone();
        let view = match &tab.kind {
            TabKind::Note(view) => Some((TabKind::Note(self.copy_note(view, cx)), tab.save.clone())),
            TabKind::Kanban(_) => {
                let Some(path) = target.path() else { return };
                let Some(text) = self.note_memory(path, cx).map(str::to_owned) else { return };
                let save = tab.save.clone();
                self.kanban_view_for(path, &text, window, cx).map(|view| (TabKind::Kanban(view), save))
            }
            TabKind::Parked if target.path().is_some_and(|path| path.kind() == FileKind::Note) => {
                self.build_view(&target, true, window, cx)
            }
            _ => None,
        };
        if let Some((kind, save)) = view {
            self.push_tab(target, kind, save, group, window, cx);
        }
    }

    pub(super) fn copy_note(&self, view: &Entity<Editor>, cx: &mut Context<Self>) -> Entity<Editor> {
        let editor = view.read(cx);
        let (text, mode, scroll, folds) =
            (editor.text().to_owned(), editor.mode(), editor.scroll_top(), editor.folds());
        let tables = editor.table_widths();
        cx.new(|cx| {
            let mut editor = Editor::new(text, cx);
            editor.set_code_font(self.code_family(), cx);
            editor.set_mode(mode, cx);
            editor.set_options(self.editor_options, cx);
            editor.set_scale(self.note_scale(), cx);
            editor.set_properties_hidden(self.properties_hidden, cx);
            editor.set_tab_width(self.indent_visual_width, cx);
            editor.set_strict_line_breaks(self.strict_line_breaks, cx);
            editor.set_html_paste(self.html_source(cx), cx);
            editor.set_vim_keys(self.vim_keys, cx);
            editor.set_folds(&folds, cx);
            editor.set_table_widths(tables, cx);
            editor.set_scroll_top(scroll, cx);
            editor
        })
    }

    pub(super) fn note_changed(&mut self, index: usize, source: &Entity<Editor>, cx: &mut Context<Self>) {
        let Some(tab) = self.tabs.get_mut(index) else { return };
        if tab.handled_changes > 0 {
            tab.handled_changes -= 1;
            return;
        }
        self.apply_note_change(index, source, cx);
    }

    pub(super) fn note_changed_before_event(&mut self, index: usize, source: &Entity<Editor>, cx: &mut Context<Self>) {
        if let Some(tab) = self.tabs.get_mut(index) {
            tab.handled_changes += 1;
        }
        self.apply_note_change(index, source, cx);
    }

    fn apply_note_change(&mut self, index: usize, source: &Entity<Editor>, cx: &mut Context<Self>) {
        let Some(target) = self.tabs.get(index).map(|tab| tab.target.clone()) else { return };
        for tab in self.tabs.iter_mut().filter(|tab| tab.target == target) {
            let TabKind::Note(peer) = &tab.kind else { continue };
            if peer != source
                && let Some(edit) = difference(peer.read(cx).text(), source.read(cx).text())
                && peer.update(cx, |editor, cx| editor.edit(&edit, cx))
            {
                // The editor emits Changed again when GPUI flushes this host edit.
                tab.handled_changes += 1;
            }
        }
        self.edited(index, cx);
        if self.active == Some(index) && self.toolbar.config.ai.inline_after_pause {
            self.inline_typed(cx);
        }
    }

    pub(super) fn has_other_copy(&self, index: usize) -> bool {
        self.tabs.get(index).is_some_and(|tab| {
            self.tabs
                .iter()
                .enumerate()
                .any(|(other, copy)| other != index && tab.target == copy.target && !copy.parked())
        })
    }

    pub(super) fn dirty_documents(&self) -> Vec<usize> {
        let mut seen = HashSet::new();
        self.tabs
            .iter()
            .enumerate()
            .filter_map(|(index, tab)| (tab.save.dirty && seen.insert(&tab.target)).then_some(index))
            .collect()
    }

    pub(super) fn update_save_state(&mut self, target: &Target, mut update: impl FnMut(&mut SaveState)) {
        for tab in self.tabs.iter_mut().filter(|tab| &tab.target == target && !tab.parked()) {
            update(&mut tab.save);
        }
    }

    pub(super) fn update_other_save_states(&mut self, index: usize) {
        if let Some(tab) = self.tabs.get(index) {
            let (target, save) = (tab.target.clone(), tab.save.clone());
            self.update_save_state(&target, |state| state.clone_from(&save));
        }
    }

    pub(super) fn open_file_paths(&self) -> Vec<VaultPath> {
        let mut seen = HashSet::new();
        self.tabs
            .iter()
            .filter(|tab| !tab.parked())
            .filter_map(Tab::path)
            .filter(|path| seen.insert(*path))
            .cloned()
            .collect()
    }

    pub(super) fn close_path_tabs(&mut self, path: &VaultPath, window: &mut Window, cx: &mut Context<Self>) {
        let doomed: Vec<_> = self
            .tabs
            .iter()
            .rev()
            .filter(|tab| tab.path().is_some_and(|file| below(file, path)))
            .map(|tab| (tab.group, tab.target.clone()))
            .collect();
        for (group, target) in doomed {
            if let Some(index) = self.index_in_group(group, &target) {
                self.close(index, window, cx);
            }
        }
    }

    pub(super) fn reload_note_copies(&mut self, path: &VaultPath, text: &str, cx: &mut Context<Self>) {
        for tab in &mut self.tabs {
            if tab.path() == Some(path)
                && let TabKind::Note(view) = &tab.kind
            {
                view.update(cx, |view, cx| view.set_text(text.to_owned(), cx));
                tab.save.edits += 1;
            }
        }
    }
}

#[cfg(test)]
impl Workspace {
    pub(crate) fn note_views_for_test(&self) -> Vec<Entity<Editor>> {
        self.tabs
            .iter()
            .filter_map(|tab| match &tab.kind {
                TabKind::Note(view) => Some(view.clone()),
                _ => None,
            })
            .collect()
    }

    pub(crate) fn note_writes_for_test(&self) -> usize {
        self.note_writes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splice_endpoints_are_grapheme_boundaries() {
        for (old, new, range, replacement) in [
            ("abc", "abxc", 2..2, "x"),
            ("xé!", "xĩ!", 1..3, "ĩ"),
            ("axc", "abc", 1..2, "b"),
            ("one é two", "one ê two", 4..6, "ê"),
            ("xy\u{301}z", "xa\u{301}z", 1..4, "a\u{301}"),
            ("xy\u{301}z", "xyz", 1..4, "y"),
            ("x\r\ny", "x\ry", 1..3, "\r"),
            ("x👩‍💻!", "x👩‍🍳!", 1..12, "👩‍🍳"),
            ("🇳🇱🇪🇸", "🇳🇪🇸", 0..16, "🇳🇪🇸"),
            ("🇳🇱🇪🇸🇬🇧!", "🇳🇪🇸🇬🇧!", 0..24, "🇳🇪🇸🇬🇧"),
        ] {
            let edit = difference(old, new).unwrap();
            assert_eq!(edit.range, range);
            assert_eq!(edit.text, replacement);
        }
        assert!(difference("same", "same").is_none());
    }
}
