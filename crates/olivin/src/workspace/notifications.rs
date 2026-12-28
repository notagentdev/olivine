//! What Olivine tells the operating system: a task reminder that came due, an alert of a widget, and a question
//! the agent API waits for. Contract: `docs/contracts.md`, "The alerts" (the list of the bell) and the reminders of
//! `olivin-tasks`; the sentence of a reminder is the one the status bar says (`task_tab.rs`, `task_tick`).
//!
//! A notification says that something happened, never what it holds: no name of a note, no text of a task, no
//! question of a client and no rule of a profile. The switch of each kind is off until a person turns it on
//! (`settings.rs`, "notifications"), so a stranger's program cannot make windows pop up on the screen. The switches
//! are read at the moment a notification goes out: no copy of them lives here, so a switch takes effect at once.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use gpui::Context;
use olivin_agent_api::Ask;
use olivin_core::VaultPath;
use olivin_tasks::time::Delivery;

use super::Workspace;

/// The name a notification has in the operating system.
const TITLE: &str = "Olivine";

/// A notification with the same key as one shown this long ago is not shown again: a widget that tells the same
/// thing every second is one notification, and a task reminder caught up twice is one too.
const DEDUPE: Duration = Duration::from_secs(60);

/// From this many keys on the times of the older ones are looked at and dropped.
const SEEN_LIMIT: usize = 256;

/// A kind of notification. Its switch in the settings has the same name, in the plural.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A reminder of a task line came due (`task_tab.rs`).
    Reminder,
    /// A widget told the user something (`widget_alerts.rs`).
    Alert,
    /// An agent asked for a permission (`agent_ask.rs`).
    Ask,
}

impl Kind {
    /// The switch of this kind in the settings, under "notifications".
    fn switch(self) -> &'static str {
        match self {
            Self::Reminder => "reminders",
            Self::Alert => "alerts",
            Self::Ask => "asks",
        }
    }
}

/// What the operating system shows: the title of the app and one plain sentence, both always the same for a kind.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Note {
    pub(crate) kind: Kind,
    pub(crate) title: String,
    pub(crate) body: String,
}

impl Note {
    pub(super) fn new(kind: Kind, body: String) -> Self {
        Self { kind, title: TITLE.to_owned(), body }
    }
}

/// The thing that shows a note: the system of the person, or a recorder in a test.
pub(super) trait Backend {
    /// Shows `note`, or says why it could not.
    fn show(&mut self, note: &Note) -> Result<(), String>;
}

/// The system notifications of the operating system, shown on a thread of their own: a window that waits for the
/// notification service must not wait with it.
#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Desktop;

impl Backend for Desktop {
    fn show(&mut self, note: &Note) -> Result<(), String> {
        let title = note.title.clone();
        let body = note.body.clone();
        std::thread::Builder::new()
            .name("olivine-notification".to_owned())
            .spawn(move || {
                // There is no window to tell: a service that refuses the note leaves it at that.
                if let Err(error) = notify_rust::Notification::new().summary(&title).body(&body).show() {
                    eprintln!("cannot show a system notification: {error}");
                }
            })
            .map(|_| ())
            .map_err(|error| format!("cannot start the notification: {error}"))
    }
}

/// The notifications of one window: the backend, and when a key was last shown.
pub(super) struct Notifications {
    backend: Box<dyn Backend>,
    shown: HashMap<String, Instant>,
    /// The switches of a test, in place of the settings file: on, reminders, alerts, asks.
    #[cfg(test)]
    switches: Option<(bool, bool, bool, bool)>,
}

impl Default for Notifications {
    fn default() -> Self {
        Self::with_backend(Box::new(Desktop))
    }
}

impl Notifications {
    pub(super) fn with_backend(backend: Box<dyn Backend>) -> Self {
        Self {
            backend,
            shown: HashMap::new(),
            #[cfg(test)]
            switches: None,
        }
    }

    /// Shows `note` unless the same `subject` of the same kind went out a moment ago. The key stays here: it is a
    /// path or a profile, never part of what the person sees.
    pub(super) fn send(&mut self, subject: &str, note: Note) -> Result<(), String> {
        let key = format!("{}/{subject}", note.kind.switch());
        if self.shown.get(&key).is_some_and(|at| at.elapsed() < DEDUPE) {
            return Ok(());
        }
        if self.shown.len() >= SEEN_LIMIT {
            self.shown.retain(|_, at| at.elapsed() < DEDUPE);
        }
        self.backend.show(&note)?;
        self.shown.insert(key, Instant::now());
        Ok(())
    }

    /// The switches of a test, in place of the settings of a vault.
    #[cfg(test)]
    pub(super) fn set_switches_for_test(&mut self, enabled: bool, reminders: bool, alerts: bool, asks: bool) {
        self.switches = Some((enabled, reminders, alerts, asks));
    }
}

impl Workspace {
    /// Reminders of the task list came due: one notification for the delivery, not one for each task.
    pub(crate) fn notify_reminders(&mut self, delivery: &Delivery, cx: &mut Context<Self>) {
        let count = delivery.notices.len();
        if count == 0 {
            return;
        }
        let body = if delivery.grouped || count > 1 {
            format!("{count} task reminders are due")
        } else {
            "A task reminder is due".to_owned()
        };
        let newest = delivery.notices.iter().map(|notice| notice.at.timestamp_millis()).max().unwrap_or_default();
        self.show_notification(Kind::Reminder, &newest.to_string(), body, cx);
    }

    /// A widget told the user something that is new (`widget_alerts.rs`).
    pub(super) fn notify_widget_alert(&mut self, path: &VaultPath, cx: &mut Context<Self>) {
        self.show_notification(Kind::Alert, path.as_str(), "A widget has something to tell you".to_owned(), cx);
    }

    /// An agent asked for a permission and its dialog waits for the answer (`agent_ask.rs`).
    pub(super) fn notify_agent_ask(&mut self, ask: &Ask, cx: &mut Context<Self>) {
        self.show_notification(
            Kind::Ask,
            &format!("{}/{}", ask.profile(), ask.client()),
            "An agent asks for permission".to_owned(),
            cx,
        );
    }

    fn show_notification(&mut self, kind: Kind, subject: &str, body: String, cx: &mut Context<Self>) {
        if !self.notifications_on(kind) {
            return;
        }
        if let Err(error) = self.notifications.send(subject, Note::new(kind, body)) {
            self.report(format!("cannot show a system notification: {error}"), cx);
        }
    }

    /// Whether the settings ask for this kind of notification: off until a person turns it on, and then each kind
    /// on unless it was turned off.
    fn notifications_on(&self, kind: Kind) -> bool {
        #[cfg(test)]
        {
            if let Some((enabled, reminders, alerts, asks)) = self.notifications.switches {
                return enabled
                    && match kind {
                        Kind::Reminder => reminders,
                        Kind::Alert => alerts,
                        Kind::Ask => asks,
                    };
            }
        }
        let switch = |key: &str| {
            self.settings
                .as_ref()
                .and_then(|(_, settings)| settings.notifications.get(key))
                .and_then(serde_json::Value::as_bool)
        };
        switch("enabled").unwrap_or(false) && switch(kind.switch()).unwrap_or(true)
    }
}

#[cfg(test)]
pub(crate) mod test_support {
    //! A backend that keeps what it was told, and one that fails, for the tests of this module and of the views
    //! that notify.

    use std::sync::{Arc, Mutex};

    use super::{Backend, Note};

    /// Keeps every note it is given, in order.
    #[derive(Clone, Debug, Default)]
    pub(crate) struct Recorder {
        notes: Arc<Mutex<Vec<Note>>>,
    }

    impl Recorder {
        /// The notes it was given, in order.
        pub(crate) fn shown(&self) -> Vec<Note> {
            self.notes.lock().map(|notes| notes.clone()).unwrap_or_default()
        }
    }

    impl Backend for Recorder {
        fn show(&mut self, note: &Note) -> Result<(), String> {
            if let Ok(mut notes) = self.notes.lock() {
                notes.push(note.clone());
            }
            Ok(())
        }
    }

    /// The notification service that is not there.
    #[derive(Clone, Copy, Debug, Default)]
    pub(crate) struct Failure;

    impl Backend for Failure {
        fn show(&mut self, _: &Note) -> Result<(), String> {
            Err("the notification service is not running".to_owned())
        }
    }
}

#[cfg(test)]
impl Workspace {
    /// Sends every notification into a recorder instead of to the system, with the switches as given.
    pub(crate) fn record_notifications_for_test(
        &mut self,
        enabled: bool,
        reminders: bool,
        alerts: bool,
        asks: bool,
    ) -> test_support::Recorder {
        let recorder = test_support::Recorder::default();
        self.notifications = Notifications::with_backend(Box::new(recorder.clone()));
        self.notifications.set_switches_for_test(enabled, reminders, alerts, asks);
        recorder
    }

    /// Sends every notification to a service that refuses them, all switches on: the sentence of a failure.
    pub(crate) fn break_notifications_for_test(&mut self) {
        self.notifications = Notifications::with_backend(Box::new(test_support::Failure));
        self.notifications.set_switches_for_test(true, true, true, true);
    }
}
