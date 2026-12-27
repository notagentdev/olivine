//! A vault: a folder of notes on disk. See `docs/contracts.md` for the public API this crate provides.

mod config;
mod daily;
mod dates;
mod error;
mod git;
mod registry;
mod snapshots;
mod synthetic;
mod templates;
mod vault;
mod watch;

#[cfg(test)]
mod config_tests;
#[cfg(test)]
mod dates_tests;
#[cfg(test)]
mod git_tests;
#[cfg(test)]
mod snapshots_tests;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod vault_files_tests;

pub use config::{AttachmentPlace, DailyNotes, GitSync, NewNotePlace, Recovery, Templates, UniqueNotes, VaultConfig};
pub use daily::{daily_note_date, daily_note_path};
pub use dates::{Date, Moment, days_in_month, format, moment_at, now, parse_date};
pub use error::VaultError;
pub use git::{
    ASKPASS, Ask, AskKind, AskServer, Blame, BlameCommit, Branch, ChangeKind, CloneProgress, Commit, Credential,
    FileCommit, Git, GitChange, GitError, GitStatus, NOT_COMMITTED, Staging, Submodule, SubmoduleState, Synced,
    askpass_client, askpass_env, clone, patch,
};
pub use registry::{KnownVault, VaultRegistry};
pub use snapshots::{Snapshot, Snapshots};
pub use synthetic::{GenSummary, generate_vault};
pub use templates::fill;
pub use vault::{Entry, ReadVersion, Times, Trash, Vault, same_file};
pub use watch::{VaultEvent, Watcher};
