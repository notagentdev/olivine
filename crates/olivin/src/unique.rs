//! A random note, and a note named after the time.

use gpui::{Context, Window};
use olivin_core::{FileKind, VaultPath};
use olivin_vault::{Date, Moment, VaultError, VaultEvent, fill, format, now};

use super::Workspace;

/// The names tried before the search for a free one gives up (a day of minutes).
const TRIES: usize = 1440;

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

/// One minute later.
fn next_minute(at: Moment) -> Moment {
    if at.minute < 59 {
        return Moment { minute: at.minute + 1, ..at };
    }
    if at.hour < 23 {
        return Moment { hour: at.hour + 1, minute: 0, ..at };
    }
    let Date { year, month, day } = at.date;
    let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
    let last = match month {
        2 if leap => 29,
        2 => 28,
        4 | 6 | 9 | 11 => 30,
        _ => 31,
    };
    let date = match (day >= last, month >= 12) {
        (false, _) => Date { year, month, day: day + 1 },
        (true, false) => Date { year, month: month + 1, day: 1 },
        (true, true) => Date { year: year + 1, month: 1, day: 1 },
    };
    Moment { date, hour: 0, minute: 0, ..at }
}

impl Workspace {
    /// Opens a note of the vault other than the open one, each with the same chance.
    pub(super) fn open_random_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let open = self.active_note();
        let mut others =
            self.session.entries().iter().filter(|entry| {
                !entry.is_dir && entry.path.kind() == FileKind::Note && Some(&entry.path) != open.as_ref()
            });
        let count = others.clone().count();
        let Some(path) = (count > 0).then(|| others.nth(fastrand::usize(..count))).flatten().map(|e| e.path.clone())
        else {
            return self.report("No other note", cx);
        };
        self.open_path(&path, window, cx);
    }

    /// Makes a note named after the time now, from the configuration, and opens it.
    pub(super) fn new_unique_note(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let config = self.session.config().clone();
        let folder = config.unique.folder.clone().or_else(|| self.configured_note_folder());
        let created = moment();
        let template = match &config.unique.template {
            Some(template) => self.session.vault().read(template).unwrap_or_else(|error| {
                self.report(format!("{template}: {error}"), cx);
                String::new()
            }),
            None => String::new(),
        };
        let mut at = created;
        for _ in 0..TRIES {
            let file = format!("{}.md", format(&at, &config.unique.format));
            let Some(path) = folder.as_ref().map_or_else(|| VaultPath::new(&file), |folder| folder.join(&file)) else {
                return self.report(format!("cannot create a note called {file}"), cx);
            };
            let text = fill(&template, path.stem(), &created, &config.templates);
            match self.session.vault().create_new(&path, &text) {
                Ok(()) => {
                    self.wrote_file(&path, &text, cx);
                    return match self.session.apply(&VaultEvent::Changed(path.clone())) {
                        Ok(change) => {
                            self.changed(change, cx);
                            self.open_path(&path, window, cx);
                        }
                        Err(error) => self.report(format!("{path}: {error}"), cx),
                    };
                }
                Err(VaultError::AlreadyExists(_)) => at = next_minute(at),
                Err(error) => return self.report(format!("{path}: {error}"), cx),
            }
        }
        self.report("No free name for a unique note", cx);
    }
}

#[cfg(test)]
#[path = "unique_tests.rs"]
mod tests;
