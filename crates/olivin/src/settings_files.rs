//! The settings page "Files".

use gpui::{Context, Div, Stateful, Window, div, prelude::*};
use olivin_index::LinkFormat;
use olivin_vault::Trash;

use super::{FieldId, Item, Place, SettingsEvent, SettingsView, button_group};
use crate::settings::{Feature, link_format_name};
use crate::workspace::pdf_tab::{DEFAULT_PALETTE, palette};

/// The key of "Adapt PDFs to the theme" in `Settings::pdf`.
pub(crate) const PDF_ADAPT_TO_THEME: &str = "adapt_to_theme";

impl SettingsView {
    pub(super) fn files_items(&self, window: &Window, cx: &mut Context<Self>) -> Vec<Item> {
        let stack = |buttons: Div, field: Option<Stateful<Div>>| {
            div().flex().flex_col().items_end().gap_2().child(buttons).children(field)
        };
        let place = self.new_place;
        let new = vec![
            self.button(
                "settings-new-vault",
                "Vault folder",
                place == Place::Vault,
                |this, _, cx| this.choose_new(Place::Vault, cx),
                cx,
            ),
            self.button(
                "settings-new-same",
                "Same folder as current file",
                place == Place::Same,
                |this, _, cx| this.choose_new(Place::Same, cx),
                cx,
            ),
            self.button(
                "settings-new-folder",
                "A folder",
                place == Place::Folder,
                |this, _, cx| this.choose_new(Place::Folder, cx),
                cx,
            ),
        ];
        let place = self.attachment_place;
        let attachments = vec![
            self.button(
                "settings-attachments-vault",
                "Vault folder",
                place == Place::Vault,
                |this, _, cx| this.choose_attachments(Place::Vault, cx),
                cx,
            ),
            self.button(
                "settings-attachments-same",
                "Same folder as current file",
                place == Place::Same,
                |this, _, cx| this.choose_attachments(Place::Same, cx),
                cx,
            ),
            self.button(
                "settings-attachments-sub",
                "Subfolder under current folder",
                place == Place::Sub,
                |this, _, cx| this.choose_attachments(Place::Sub, cx),
                cx,
            ),
            self.button(
                "settings-attachments-folder",
                "A folder",
                place == Place::Folder,
                |this, _, cx| this.choose_attachments(Place::Folder, cx),
                cx,
            ),
        ];
        let new_field = (self.new_place == Place::Folder).then(|| self.field(FieldId::NewFolder, window, cx));
        let attachment_field = match self.attachment_place {
            Place::Sub => Some(self.field(FieldId::AttachSub, window, cx)),
            Place::Folder => Some(self.field(FieldId::AttachFolder, window, cx)),
            _ => None,
        };
        let deleted = [
            ("settings-deleted-vault", "Olivine trash (.trash folder)", Trash::Vault),
            ("settings-deleted-system", "System trash", Trash::System),
            ("settings-deleted-permanent", "Permanently delete", Trash::Permanent),
        ]
        .into_iter()
        .map(|(key, label, trash)| {
            self.button(
                key,
                label,
                self.deleted_files == trash,
                move |this, _, cx| this.set_deleted_files(trash, cx),
                cx,
            )
        })
        .collect::<Vec<_>>();
        let formats = [
            ("Shortest", LinkFormat::Shortest),
            ("Relative", LinkFormat::Relative),
            ("Absolute", LinkFormat::Absolute),
        ]
        .into_iter()
        .map(|(label, format)| {
            self.button(
                &format!("settings-link-format-{}", link_format_name(format)),
                label,
                self.link_format == format,
                move |_, _, cx| cx.emit(SettingsEvent::LinkFormat(format)),
                cx,
            )
        })
        .collect();
        vec![
            Item::row(
                "new-note-location",
                "Default location for new notes",
                "Where a new note is made.",
                stack(button_group(new), new_field),
            ),
            Item::row(
                "attachment-location",
                "Default location for new attachments",
                "Where pasted and dropped files are put.",
                stack(button_group(attachments), attachment_field),
            ),
            Item::row(
                "link-format",
                "New link format",
                "How the app writes a link it makes: the shortest name that works, the path from the note, or the path from the vault folder.",
                button_group(formats),
            ),
            Item::row(
                "update-links",
                "Automatically update internal links",
                "Rewrite the links to a file when it is renamed or moved.",
                self.switch(
                    "settings-update-links",
                    self.update_links,
                    |this, _, cx| cx.emit(SettingsEvent::UpdateLinks(!this.update_links)),
                    cx,
                ),
            ),
            Item::row(
                "use-wikilinks",
                "Use Wikilinks",
                "Write the links the app makes as `[[wikilinks]]`. Off: as Markdown links.",
                self.switch(
                    "settings-use-wikilinks",
                    self.use_wikilinks,
                    |this, _, cx| cx.emit(SettingsEvent::UseWikilinks(!this.use_wikilinks)),
                    cx,
                ),
            ),
            Item::row(
                "excluded-files",
                "Excluded files",
                "Folders and files to keep out of search, the graph and unlinked mentions: paths from the vault folder, separated by commas.",
                self.field(FieldId::ExcludedFiles, window, cx),
            ),
            Item::row(
                "all-file-types",
                "Show all file types",
                "List files Olivine cannot open in the file tree, quick switcher and link suggestions.",
                self.switch(
                    "settings-all-file-types",
                    self.all_file_types,
                    |this, _, cx| cx.emit(SettingsEvent::AllFileTypes(!this.all_file_types)),
                    cx,
                ),
            ),
            Item::row(
                "confirm-delete",
                "Confirm file deletion",
                "Ask before a file or a folder is deleted.",
                self.switch(
                    "settings-confirm-delete",
                    self.confirm_delete,
                    |this, _, cx| this.toggle_confirm_delete(cx),
                    cx,
                ),
            ),
            Item::row("deleted-files", "Deleted files", "Where a deleted file goes.", button_group(deleted)),
            Item::row(
                "web-pictures",
                "Load pictures from the web",
                "The server of a picture learns that the note was opened.",
                self.switch(
                    "settings-web-pictures",
                    self.load_web_pictures,
                    |this, _, cx| this.toggle_web_pictures(cx),
                    cx,
                ),
            ),
            Item::row(
                "web-viewer-links",
                "Open web links in the web viewer",
                "Open web pages in a tab instead of in the default browser.",
                self.switch(
                    "settings-web-viewer-links",
                    self.web_viewer_links,
                    |this, _, cx| this.toggle_web_viewer_links(cx),
                    cx,
                ),
            ),
            Item::row(
                "pdf-adapt-to-theme",
                "Adapt PDFs to the theme",
                "Darken the pages of PDFs in the dark theme.",
                self.switch(
                    "settings-pdf-adapt-to-theme",
                    self.pdf_flag(PDF_ADAPT_TO_THEME),
                    |this, _, cx| {
                        let on = !this.pdf_flag(PDF_ADAPT_TO_THEME);
                        this.set_feature(Feature::Pdf, PDF_ADAPT_TO_THEME, on.into(), cx);
                    },
                    cx,
                ),
            ),
            Item::row(
                "pdf-highlight-all",
                "Highlight all PDF search results",
                "Show every match, not just the current one.",
                self.switch(
                    "settings-pdf-highlight-all",
                    self.pdf_flag("highlight_all"),
                    |this, _, cx| {
                        this.set_feature(Feature::Pdf, "highlight_all", (!this.pdf_flag("highlight_all")).into(), cx);
                    },
                    cx,
                ),
            ),
            Item::row(
                "pdf-colored-only",
                "Only highlight colored PDF links",
                "Hide highlights without a registered color.",
                self.switch(
                    "settings-pdf-colored-only",
                    self.pdf_flag("colored_only"),
                    |this, _, cx| {
                        this.set_feature(Feature::Pdf, "colored_only", (!this.pdf_flag("colored_only")).into(), cx);
                    },
                    cx,
                ),
            ),
            Item::row(
                "pdf-palette",
                "PDF highlight colors",
                "Copy the palette to edit it, then paste names and colors like Yellow=#FFDC42, Red=#FF6060. The first is the default.",
                button_group(vec![
                    self.button(
                        "settings-pdf-copy",
                        "Copy",
                        false,
                        |this, _, cx| {
                            let text = this
                                .feature(Feature::Pdf)
                                .get("palette")
                                .and_then(serde_json::Value::as_str)
                                .unwrap_or(DEFAULT_PALETTE);
                            cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.to_owned()));
                        },
                        cx,
                    ),
                    self.button(
                        "settings-pdf-paste",
                        "Paste",
                        false,
                        |this, _, cx| {
                            if let Some(text) = cx
                                .read_from_clipboard()
                                .and_then(|item| item.text())
                                .filter(|text| palette(text).is_some())
                            {
                                this.set_feature(Feature::Pdf, "palette", text.into(), cx);
                            }
                        },
                        cx,
                    ),
                    self.button(
                        "settings-pdf-reset",
                        "Reset",
                        false,
                        |this, _, cx| {
                            this.set_feature(Feature::Pdf, "palette", DEFAULT_PALETTE.into(), cx);
                        },
                        cx,
                    ),
                ]),
            ),
            Item::row(
                "rebuild-index",
                "Rebuild vault index",
                "Build the index of the vault again from its files. Unsaved tabs are written first.",
                self.button(
                    "settings-rebuild-index",
                    "Rebuild",
                    false,
                    |_, _, cx| cx.emit(SettingsEvent::RebuildIndex),
                    cx,
                ),
            ),
        ]
    }

    /// A switch of the PDF settings.
    fn pdf_flag(&self, key: &str) -> bool {
        self.feature(Feature::Pdf).get(key).and_then(serde_json::Value::as_bool).unwrap_or(false)
    }
}
