use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::error::VaultError;
use crate::vault::atomic_write;

/// A vault the user has opened before.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownVault {
    pub path: PathBuf,
    /// Unix seconds.
    pub last_opened: u64,
}

/// The vaults the user has opened, most recent first, saved as JSON.
#[derive(Debug)]
pub struct VaultRegistry {
    file: PathBuf,
    vaults: Vec<KnownVault>,
}

impl VaultRegistry {
    /// Reads `<config dir>/olivin/vaults.json`.
    pub fn load() -> Self {
        let file = dirs::config_dir()
            .map_or_else(|| PathBuf::from("vaults.json"), |dir| dir.join("olivin").join("vaults.json"));
        Self::load_from(file)
    }

    /// Reads `file`. A missing or unreadable file is an empty registry.
    pub fn load_from(file: PathBuf) -> Self {
        let vaults = fs::read(&file).ok().and_then(|json| serde_json::from_slice(&json).ok()).unwrap_or_default();
        Self { file, vaults }
    }

    pub fn vaults(&self) -> &[KnownVault] {
        &self.vaults
    }

    /// Adds the vault at the front, or moves it there, and saves.
    pub fn touch(&mut self, vault_root: &Path) -> Result<(), VaultError> {
        self.forget_entry(vault_root);
        let last_opened = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs());
        self.vaults.insert(0, KnownVault { path: known(vault_root), last_opened });
        self.save()
    }

    /// Removes the vault and saves.
    pub fn forget(&mut self, vault_root: &Path) -> Result<(), VaultError> {
        self.forget_entry(vault_root);
        self.save()
    }

    fn forget_entry(&mut self, vault_root: &Path) {
        let path = known(vault_root);
        self.vaults.retain(|vault| vault.path != path);
    }

    fn save(&self) -> Result<(), VaultError> {
        let json = serde_json::to_vec_pretty(&self.vaults).map_err(io::Error::other)?;
        Ok(atomic_write(&self.file, &json)?)
    }
}

/// The same folder can be reachable under two names (`/var/…` and
/// `/private/var/…` on macOS), so compare and store the canonical one.
fn known(vault_root: &Path) -> PathBuf {
    vault_root.canonicalize().unwrap_or_else(|_| vault_root.to_path_buf())
}
