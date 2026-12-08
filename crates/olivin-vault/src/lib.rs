//! A vault: a folder of notes on disk. See `docs/contracts.md` for the public API this crate provides.

mod error;
mod registry;
mod vault;
mod watch;

#[cfg(test)]
mod tests;

pub use error::VaultError;
pub use registry::{KnownVault, VaultRegistry};
pub use vault::{Entry, Vault};
pub use watch::{VaultEvent, Watcher};
