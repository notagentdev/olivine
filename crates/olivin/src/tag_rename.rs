//! Rename or delete a tag and its descendants across the vault.

use gpui::{Context, Entity, EventEmitter, FocusHandle, IntoElement, Render, Window, div, prelude::*, px};
use olivin_core::{Edit, FileKind, VaultPath};
use olivin_index::TagCount;
use olivin_markdown::{remove_tag, rename_tag};
use olivin_ui::{FONT_UI_SMALL, RADIUS_L, theme};
use olivin_vault::{Snapshots, Vault, VaultEvent};

use super::{Target, Workspace, note_menu::menu_item};
use crate::modal::{Modal, ModalChrome};
use crate::named;
use crate::switcher::{DismissSwitcher, OpenMarked, SelectNext, SelectPrevious};

#[derive(Default)]
pub(super) struct TagRename {
    pub(super) dialog: Option<Entity<TagDialog>>,
    running: bool,
    #[cfg(test)]
    hold: Option<async_channel::Receiver<()>>,
}

pub(super) struct TagDialog {
    modal: Modal<String>,
    tags: Vec<TagCount>,
    from: Option<String>,
    delete: bool,
    focus: FocusHandle,
}

enum Event {
    Input(String),
    Pick(String),
    Submit,
    Dismiss,
}

impl EventEmitter<Event> for TagDialog {}

impl TagDialog {
    fn filter(&mut self, query: &str, cx: &mut Context<Self>) {
        let query = query.trim_start_matches('#').to_lowercase();
        let rows = self.tags.iter().filter(|t| t.tag.to_lowercase().contains(&query)).map(|t| t.tag.clone()).collect();
        self.modal.set_rows(rows, cx);
    }

    fn target(&self, cx: &gpui::App) -> Option<String> {
        let input = self.modal.query(cx);
        let name = input.strip_prefix('#').unwrap_or(&input);
        (self.from.as_deref() != Some(name)
            && name.split('/').all(|part| !part.is_empty())
            && name.chars().all(|c| c.is_alphanumeric() || matches!(c, '_' | '-' | '/'))
            && name.chars().any(|c| !c.is_numeric()))
        .then(|| name.to_owned())
    }
}

impl Render for TagDialog {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let colors = theme(cx);
        let dialog = if let Some(from) = &self.from {
            let notes = self.tags.iter().find(|t| t.tag == *from).map_or(0, |t| t.notes);
            if self.delete {
                let width = f32::from(window.viewport_size().width - px(32.)).min(crate::modal::WIDTH);
                named(div().flex().flex_col().w(px(width)).p_2(), "tag-delete")
                    .track_focus(&self.focus)
                    .key_context(crate::switcher::CONTEXT)
                    .bg(colors.background)
                    .text_color(colors.text)
                    .text_size(FONT_UI_SMALL)
                    .border_1()
                    .border_color(colors.border)
                    .rounded(RADIUS_L)
                    .child(div().p_2().child(format!("Delete #{from} from {notes} notes? Nested tags go too.")))
                    .child(
                        menu_item("tag-cancel".into(), "Cancel", colors.text, colors)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Dismiss))),
                    )
                    .child(
                        menu_item("tag-confirm-delete".into(), "Delete", colors.error, colors)
                            .on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Submit))),
                    )
            } else {
                let target = self.target(cx);
                let mut question = format!("Rename #{from} in {notes} notes");
                if let Some(to) = &target
                    && from.to_lowercase() != to.to_lowercase()
                    && self.tags.iter().any(|t| t.tag.to_lowercase() == to.to_lowercase())
                {
                    question.push_str("\nNotes that have both tags keep one.");
                }
                let color = if target.is_some() { colors.text } else { colors.text_faint };
                self.modal
                    .render_with(
                        ModalChrome {
                            name: "tag-rename",
                            question: Some(question),
                            footer: vec!["↵ to rename".into(), "esc to close".into()],
                        },
                        |_| Event::Submit,
                        |row, _, _| row,
                        window,
                        cx,
                    )
                    .child(
                        menu_item("tag-confirm-rename".into(), "Rename", color, colors)
                            .when(target.is_some(), |button| {
                                button.on_click(cx.listener(|_, _, _, cx| cx.emit(Event::Submit)))
                            }),
                    )
            }
        } else {
            self.modal
                .render(
                    "tag-picker",
                    "↵ to choose",
                    |tag| Event::Pick(tag.clone()),
                    |row, tag, _| row.child(format!("#{tag}")),
                    window,
                    cx,
                )
                .on_action(cx.listener(|this, _: &SelectNext, _, cx| this.modal.navigate(true, cx)))
                .on_action(cx.listener(|this, _: &SelectPrevious, _, cx| this.modal.navigate(false, cx)))
        };
        dialog
            .on_action(cx.listener(|this, _: &OpenMarked, _, cx| {
                if this.from.is_none() {
                    if let Some(tag) = this.modal.selected() {
                        cx.emit(Event::Pick(tag.clone()));
                    }
                } else if !this.delete {
                    cx.emit(Event::Submit);
                }
            }))
            .on_action(cx.listener(|_, _: &DismissSwitcher, _, cx| cx.emit(Event::Dismiss)))
    }
}

#[derive(Clone)]
struct Change {
    from: String,
    to: Option<String>,
}

enum Outcome {
    Disk,
    Open(String, Edit),
    Unchanged,
}

type ResultOfNote = Result<Outcome, String>;

#[test]
fn tag_changes_reject_non_notes_without_editing_them() {
    let fixture = crate::ui_tests::Fixture::new(&[("a.txt", "#before")]);
    let vault = Vault::open(&fixture.root).unwrap();
    let change = Change { from: "before".into(), to: Some("after".into()) };
    let path = VaultPath::new("a.txt").unwrap();
    assert_eq!(change.apply(&vault, &path, false, None).err().as_deref(), Some("not a regular vault file"));
    assert_eq!(crate::ui_tests::disk(&fixture, "a.txt"), "#before");
}

impl Change {
    fn apply(&self, vault: &Vault, path: &VaultPath, open: bool, snapshot: Option<(&Snapshots, u64)>) -> ResultOfNote {
        let file = path.to_fs(vault.root());
        if path.kind() != FileKind::Note || file.canonicalize().map_err(|e| e.to_string())? != file || !file.is_file() {
            return Err("not a regular vault file".into());
        }
        let text = vault.read(path).map_err(|e| e.to_string())?;
        let edits = match &self.to {
            Some(to) => rename_tag(&text, &self.from, to),
            None => remove_tag(&text, &self.from),
        };
        let (Some(first), Some(last)) = (edits.first(), edits.last()) else { return Ok(Outcome::Unchanged) };
        // One contiguous edit gives the editor a single undo step.
        let range = first.range.start..last.range.end;
        let mut replacement = String::new();
        let mut pos = range.start;
        for edit in edits {
            replacement.push_str(text.get(pos..edit.range.start).ok_or("invalid tag range")?);
            replacement.push_str(&edit.text);
            pos = edit.range.end;
        }
        let edit = Edit { range, text: replacement };
        if let Some((store, now)) = snapshot {
            store.take_forced(path, &text, now).map_err(|e| e.to_string())?;
        }
        if open {
            return Ok(Outcome::Open(text, edit));
        }
        let new = edit.apply(&text).ok_or("invalid tag edit")?;
        vault.replace(path, &text, &new).map_err(|e| e.to_string())?;
        Ok(Outcome::Disk)
    }
}

impl Workspace {
    #[cfg(test)]
    pub(crate) fn hold_tag_change(&mut self, receiver: async_channel::Receiver<()>) {
        self.tag_rename.hold = Some(receiver);
    }

    pub(super) fn tag_dialog(&mut self, from: Option<&str>, delete: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.tag_rename.running {
            return self.report("A tag change is already in progress", cx);
        }
        self.dismiss_modal(window, cx);
        let tags = self.session.index().tags();
        let dialog = cx.new(|cx| {
            let modal = Modal::with_text(from.unwrap_or_default().into(), "Tag name", Event::Input, cx);
            let focus = if delete && from.is_some() { cx.focus_handle() } else { modal.focus_handle(cx) };
            let mut dialog = TagDialog { modal, tags, from: from.map(str::to_owned), delete, focus };
            if from.is_none() {
                dialog.filter("", cx);
            } else if !delete {
                dialog.modal.select_all(cx);
            }
            dialog
        });
        cx.subscribe_in(&dialog, window, move |this, dialog, event, window, cx| match event {
            Event::Input(query) => dialog.update(cx, |dialog, cx| {
                if dialog.from.is_none() {
                    dialog.filter(query, cx);
                } else {
                    cx.notify();
                }
            }),
            Event::Dismiss => this.dismiss_modal(window, cx),
            Event::Pick(tag) => this.tag_dialog(Some(tag), delete, window, cx),
            Event::Submit => {
                let dialog = dialog.read(cx);
                let Some(from) = dialog.from.clone() else { return };
                let to = dialog.target(cx);
                if delete || to.is_some() {
                    this.change_tags(Change { from, to }, window, cx);
                }
            }
        })
        .detach();
        window.focus(&dialog.read(cx).focus);
        self.tag_rename.dialog = Some(dialog);
        cx.notify();
    }

    fn change_tags(&mut self, change: Change, window: &mut Window, cx: &mut Context<Self>) {
        if self.tag_rename.running || !self.save_before_leaving(cx) || self.tabs.iter().any(|tab| tab.save.dirty) {
            return;
        }
        self.dismiss_modal(window, cx);
        let paths: Vec<_> = self.session.index().tagged(&change.from).into_iter().cloned().collect();
        self.tag_rename.running = true;
        self.report("Updating tags…", cx);
        #[cfg(test)]
        let hold = self.tag_rename.hold.take();
        cx.spawn(async move |this, cx| {
            #[cfg(test)]
            if let Some(hold) = hold {
                let _ = hold.recv().await;
            }
            let mut count = 0;
            let mut failed = 0;
            let mut first = None;
            for path in paths {
                let Ok(job) = this.update(cx, |this, cx| this.tag_job(change.clone(), path.clone(), cx)) else {
                    return;
                };
                let result = match job.await {
                    Ok(Outcome::Unchanged) => continue,
                    Ok(Outcome::Disk) => {
                        if this
                            .update(cx, |this, cx| this.apply_events(vec![VaultEvent::Changed(path.clone())], cx))
                            .is_err()
                        {
                            return;
                        }
                        Ok(())
                    }
                    Ok(Outcome::Open(text, edit)) => {
                        let Ok(edited) = this.update(cx, |this, cx| {
                            this.open_editor(&path).is_some_and(|view| {
                                view.read(cx).text() == text
                                    && this.session.vault().read(&path).is_ok_and(|current| current == text)
                                    && view.update(cx, |view, cx| view.edit(&edit, cx))
                            })
                        }) else {
                            return;
                        };
                        // Let the editor's Changed event mark the tab dirty before saving.
                        if edited
                            && this
                                .update(cx, |this, cx| {
                                    this.index_of(&Target::File(path.clone())).is_some_and(|index| {
                                        this.save(index, cx);
                                        this.tabs.get(index).is_some_and(|tab| !tab.save.dirty)
                                    })
                                })
                                .unwrap_or(false)
                        {
                            Ok(())
                        } else {
                            Err("note changed or could not be saved".into())
                        }
                    }
                    Err(error) => Err(error),
                };
                match result {
                    Ok(()) => count += 1,
                    Err(error) => {
                        failed += 1;
                        first.get_or_insert_with(|| format!("{}: {error}", path.as_str()));
                    }
                }
            }
            this.update(cx, |this, cx| {
                this.tag_rename.running = false;
                let from = change.from;
                let mut notice = match change.to {
                    Some(to) => format!("Renamed #{from} to #{to} in {count} notes"),
                    None => format!("Deleted #{from} from {count} notes"),
                };
                if let Some(error) = first {
                    notice.push_str(&format!("; {failed} failed: {error}"));
                }
                this.report(notice, cx);
            })
            .ok();
        })
        .detach();
    }

    fn tag_job(&self, change: Change, path: VaultPath, cx: &mut Context<Self>) -> gpui::Task<ResultOfNote> {
        let root = self.session.vault().root().to_owned();
        let open = self.open_editor(&path).is_some();
        let work = move |snapshot: Option<(&Snapshots, u64)>| {
            let vault = Vault::open(root).map_err(|e| e.to_string())?;
            change.apply(&vault, &path, open, snapshot)
        };
        if !self.session.config().recovery.on {
            return cx.background_spawn(async move { work(None) });
        }
        let job = self.recovery.before_bulk_edit(move |store, now| work(Some((store, now))));
        cx.spawn(async move |_, _| {
            job.ok_or("file recovery unavailable")?
                .recv()
                .await
                .map_err(|e| e.to_string())?
                .map_err(|e| e.to_string())?
        })
    }
}
