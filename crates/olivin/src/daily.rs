//! Daily note navigation and date insertion.

use gpui::{AppContext, Context, Focusable, Window};
use olivin_core::VaultPath;
use olivin_vault::{Date, Moment, daily_note_date, daily_note_path, fill, format, now};

use super::{TabKind, Workspace};

#[cfg(test)]
thread_local! {
    static TEST_MOMENT: std::cell::Cell<Option<Moment>> = const { std::cell::Cell::new(None) };
}

fn moment() -> Moment {
    #[cfg(test)]
    if let Some(moment) = TEST_MOMENT.get() {
        return moment;
    }
    now()
}

fn nearest<'a>(
    daily: &olivin_vault::DailyNotes,
    paths: impl Iterator<Item = &'a VaultPath>,
    day: Date,
    next: bool,
) -> Option<VaultPath> {
    let candidates = paths
        .filter_map(|path| daily_note_date(daily, path).map(|date| (date, path)))
        .filter(|(date, _)| if next { *date > day } else { *date < day });
    if next { candidates.min_by_key(|(date, _)| *date) } else { candidates.max_by_key(|(date, _)| *date) }
        .map(|(_, path)| path.clone())
}

impl Workspace {
    pub(super) fn insert_template(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(note) = self.active_note() else { return };
        let Some(folder) = self.session.config().templates.folder.clone() else {
            return self.report("Set a templates folder first", cx);
        };
        let root = self.session.vault().root().to_path_buf();
        cx.spawn_in(window, async move |this, cx| {
            let result = cx
                .background_executor()
                .spawn(async move { olivin_vault::Vault::open(root).and_then(|vault| vault.templates(&folder)) })
                .await;
            this.update_in(cx, |this, window, cx| {
                if this.active_note().as_ref() != Some(&note) || this.palette.is_some() || this.switcher.is_some() {
                    return;
                }
                let paths = match result {
                    Ok(paths) if !paths.is_empty() => paths,
                    Ok(_) => return this.report("No templates found in the templates folder", cx),
                    Err(error) => return this.report(format!("Cannot list templates: {error}"), cx),
                };
                let switcher = cx.new(crate::switcher::Switcher::templates);
                cx.subscribe_in(
                    &switcher,
                    window,
                    move |this, switcher, event: &crate::switcher::SwitcherEvent, window, cx| match event {
                        crate::switcher::SwitcherEvent::Query(query) => {
                            let query = query.to_lowercase();
                            let rows = paths
                                .iter()
                                .filter(|path| path.stem().to_lowercase().contains(&query))
                                .map(|path| crate::FileMatch { path: path.clone(), positions: Vec::new() })
                                .collect();
                            switcher.update(cx, |switcher, cx| switcher.set_matches(rows, cx));
                        }
                        crate::switcher::SwitcherEvent::Open(path) => {
                            let path = path.clone();
                            this.dismiss_modal(window, cx);
                            let Some(note) = this.active_note() else { return };
                            match this.session.vault().read(&path) {
                                Ok(text) => {
                                    let text = fill(&text, note.stem(), &moment(), &this.session.config().templates);
                                    if let Some(TabKind::Note(editor)) =
                                        this.active.and_then(|index| this.tabs.get(index)).map(|tab| &tab.kind)
                                    {
                                        editor.update(cx, |editor, cx| editor.insert(&text, cx));
                                    }
                                }
                                Err(error) => this.report(format!("{path}: {error}"), cx),
                            }
                        }
                        crate::switcher::SwitcherEvent::Dismiss => this.dismiss_modal(window, cx),
                        crate::switcher::SwitcherEvent::Create(_) | crate::switcher::SwitcherEvent::OpenRight(_) => {}
                    },
                )
                .detach();
                let handle = switcher.focus_handle(cx);
                this.switcher = Some(switcher);
                window.focus(&handle);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    pub(super) fn configured_note_folder(&self) -> Option<VaultPath> {
        match &self.session.config().new_notes {
            olivin_vault::NewNotePlace::VaultRoot => None,
            olivin_vault::NewNotePlace::SameFolder => self.active_note().and_then(|path| path.parent()),
            olivin_vault::NewNotePlace::Folder(path) => Some(path.clone()),
        }
    }

    pub(super) fn create_default_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.configured_note_folder();
        self.create_note(folder.as_ref(), "Untitled", window, cx);
    }

    pub(super) fn daily_today(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let config = self.session.config().clone();
        let moment = moment();
        let Some(path) = daily_note_path(&config.daily, moment.date) else {
            return self.report("Invalid daily note path", cx);
        };
        match path.to_fs(self.session.vault().root()).try_exists() {
            Ok(true) => self.open_path(&path, window, cx),
            Err(error) => self.report(format!("{path}: {error}"), cx),
            Ok(false) => {
                let text = config
                    .daily
                    .template
                    .as_ref()
                    .map(|template| match self.session.vault().read(template) {
                        Ok(text) => fill(&text, path.stem(), &moment, &config.templates),
                        Err(error) => {
                            self.report(format!("{template}: {error}"), cx);
                            String::new()
                        }
                    })
                    .unwrap_or_default();
                // shortcut: another process can create the note between this check and the write; upgrade when exact create-new is available.
                match path.to_fs(self.session.vault().root()).try_exists() {
                    Ok(true) => return self.open_path(&path, window, cx),
                    Err(error) => return self.report(format!("{path}: {error}"), cx),
                    Ok(false) => {}
                }
                match self.session.save_note(&path, &text) {
                    Ok(change) => {
                        self.changed(change, cx);
                        self.open_path(&path, window, cx);
                    }
                    Err(error) => self.report(format!("{path}: {error}"), cx),
                }
            }
        }
    }

    pub(super) fn daily_step(&mut self, next: bool, window: &mut Window, cx: &mut Context<Self>) {
        let daily = &self.session.config().daily;
        let day = self.active_note().and_then(|path| daily_note_date(daily, &path)).unwrap_or_else(|| moment().date);
        let paths = self.session.entries().iter().filter(|entry| !entry.is_dir).map(|entry| &entry.path);
        match nearest(daily, paths, day, next) {
            Some(path) => self.open_path(&path, window, cx),
            None => self.report(if next { "No next daily note" } else { "No previous daily note" }, cx),
        }
    }

    pub(super) fn insert_datetime(&mut self, time: bool, cx: &mut Context<Self>) {
        let Some(TabKind::Note(editor)) = self.active.and_then(|index| self.tabs.get(index)).map(|tab| &tab.kind)
        else {
            return;
        };
        let settings = &self.session.config().templates;
        let pattern = if time { &settings.time_format } else { &settings.date_format };
        let text = format(&moment(), pattern);
        editor.update(cx, |editor, cx| editor.insert(&text, cx));
    }
}

#[cfg(test)]
#[path = "daily_tests.rs"]
mod tests;
