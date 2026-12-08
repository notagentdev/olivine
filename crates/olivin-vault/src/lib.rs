//! A vault: a folder of notes on disk. See `docs/contracts.md` for the public API this crate provides.

mod config;
mod daily;
mod dates;
mod error;
mod registry;
mod synthetic;
mod templates;
mod vault;
mod watch;

#[cfg(test)]
mod config_tests;
#[cfg(test)]
mod dates_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod vault_files_tests;

pub use config::{AttachmentPlace, DailyNotes, NewNotePlace, Templates, VaultConfig};
pub use daily::{daily_note_date, daily_note_path};
pub use dates::{Date, Moment, format, now, parse_date};
pub use error::VaultError;
pub use registry::{KnownVault, VaultRegistry};
pub use synthetic::{GenSummary, generate_vault};
pub use templates::fill;
pub use vault::{Entry, Vault};
pub use watch::{VaultEvent, Watcher};
