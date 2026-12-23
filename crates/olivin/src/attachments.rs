//! Pasted and dropped files in a note.

#[cfg(test)]
#[path = "attachments_tests.rs"]
mod tests;

use std::path::PathBuf;

use gpui::{Context, Entity};
use olivin_core::VaultPath;
use olivin_editor::{Attachment, Editor};
use olivin_index::NewLink;
use olivin_vault::{Vault, VaultEvent};

use super::Workspace;

impl Workspace {
    fn attachment_link(
        &mut self,
        editor: &Entity<Editor>,
        note: &VaultPath,
        path: VaultPath,
        prefix: &str,
        cx: &mut Context<Self>,
    ) {
        let link = NewLink { embed: crate::embeds::picture(&path), ..self.new_link() };
        let markup = self.session.index().link_markup(&path, note, &link);
        let text = format!("{prefix}{markup}");
        editor.update(cx, |editor, cx| editor.insert(&text, cx));
    }

    fn index_attachment(&mut self, path: &VaultPath, cx: &mut Context<Self>) -> bool {
        match self.session.apply(&VaultEvent::Changed(path.clone())) {
            Ok(change) => {
                self.changed(change, cx);
                true
            }
            Err(error) => {
                self.report(format!("{path}: {error}"), cx);
                false
            }
        }
    }

    pub(super) fn pasted_attachment(
        &mut self,
        editor: &Entity<Editor>,
        note: &VaultPath,
        attachment: &Attachment,
        cx: &mut Context<Self>,
    ) {
        let vault = self.session.vault();
        let result = vault
            .attachment_path(note, &attachment.name, &self.session.config().attachments)
            .and_then(|path| vault.write_bytes(&path, &attachment.bytes).map(|()| path));
        match result {
            Ok(path) => {
                if self.index_attachment(&path, cx) {
                    self.attachment_link(editor, note, path, "", cx);
                }
            }
            Err(error) => self.report(format!("{}: {error}", attachment.name), cx),
        }
    }

    pub(super) fn dropped_attachments(
        &mut self,
        editor: &Entity<Editor>,
        note: &VaultPath,
        paths: &[PathBuf],
        cx: &mut Context<Self>,
    ) {
        let root = self.session.vault().root().to_path_buf();
        let place = self.session.config().attachments.clone();
        let note = note.clone();
        let editor = editor.clone();
        let paths = paths.to_vec();
        cx.spawn(async move |this, cx| {
            let mut inserted = false;
            for source in paths {
                let name = source.file_name().unwrap_or_default().to_string_lossy().into_owned();
                this.update(cx, |workspace, cx| workspace.report(format!("Importing {name}…"), cx)).ok();
                let root = root.clone();
                let note_for_copy = note.clone();
                let place = place.clone();
                let result = cx
                    .background_executor()
                    .spawn(async move {
                        let metadata = std::fs::metadata(&source).map_err(|error| error.to_string())?;
                        if !metadata.is_file() {
                            return Err("not a file".to_string());
                        }
                        let vault = Vault::open(root).map_err(|error| error.to_string())?;
                        vault.import_file(&source, &note_for_copy, &place).map_err(|error| error.to_string())
                    })
                    .await;
                this.update(cx, |workspace, cx| {
                    if workspace.status.as_deref() == Some(&format!("Importing {name}…")) {
                        workspace.status = None;
                        cx.notify();
                    }
                    match result {
                        Ok(path) => {
                            if !workspace.index_attachment(&path, cx) {
                                return;
                            }
                            if workspace
                                .tabs
                                .iter()
                                .any(|tab| matches!(&tab.kind, super::TabKind::Note(open) if open == &editor))
                            {
                                workspace.attachment_link(&editor, &note, path, if inserted { "\n" } else { "" }, cx);
                                inserted = true;
                            } else {
                                workspace.report(format!("{name} imported, its note is closed"), cx);
                            }
                        }
                        Err(error) => workspace.report(format!("{name}: {error}"), cx),
                    }
                })
                .ok();
            }
        })
        .detach();
    }
}
