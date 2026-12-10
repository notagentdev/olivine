use std::fmt::Write as _;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::access::{Otherwise, Profile};
use crate::fs_util::atomic_write;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Agents {
    #[serde(default)]
    pub enabled: bool,
    #[serde(default)]
    pub profiles: Vec<Profile>,
}

impl Agents {
    /// `<config dir>/olivin/agents.json`, found as `VaultRegistry::load` finds `vaults.json`.
    pub fn default_file() -> PathBuf {
        dirs::config_dir().map_or_else(|| PathBuf::from("agents.json"), |dir| dir.join("olivin").join("agents.json"))
    }

    /// A missing file, or one that is not this JSON: not enabled, no profile. Every profile is kept as written.
    pub fn load_from(file: &Path) -> Agents {
        fs::read(file).ok().and_then(|bytes| serde_json::from_slice(&bytes).ok()).unwrap_or_default()
    }

    /// Writes a temporary file in the same folder and renames it. Makes the folder. On Unix the file has mode 0600.
    pub fn save_to(&self, file: &Path) -> io::Result<()> {
        let json = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        atomic_write(file, &json, true)
    }

    /// The first profile with this token that has no `problem`.
    /// The comparison runs over the full length of every token, so its time does not tell how many characters fit.
    pub fn profile_of(&self, token: &str) -> Option<&Profile> {
        let mut matched: Option<&Profile> = None;
        for profile in &self.profiles {
            let same = constant_time_eq(profile.token.as_bytes(), token.as_bytes());
            if same && matched.is_none() && profile.problem().is_none() {
                matched = Some(profile);
            }
        }
        matched
    }

    pub(crate) fn profile_of_mut(&mut self, token: &str) -> Option<&mut Profile> {
        let mut matched_index: Option<usize> = None;
        for (index, profile) in self.profiles.iter().enumerate() {
            let same = constant_time_eq(profile.token.as_bytes(), token.as_bytes());
            if same && matched_index.is_none() && profile.problem().is_none() {
                matched_index = Some(index);
            }
        }
        matched_index.and_then(|index| self.profiles.get_mut(index))
    }

    /// What the first switch-on writes: enabled, one profile `default` with `allow: ["@read"]`,
    /// `otherwise: ask` and a new token.
    pub fn starter() -> io::Result<Agents> {
        Ok(Agents {
            enabled: true,
            profiles: vec![Profile {
                name: "default".to_string(),
                token: new_token()?,
                allow: vec!["@read".to_string()],
                ask: Vec::new(),
                deny: Vec::new(),
                otherwise: Otherwise::Ask,
            }],
        })
    }
}

/// 32 bytes from the random source of the system, as 64 hex digits.
pub fn new_token() -> io::Result<String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|err| io::Error::other(err.to_string()))?;
    let mut hex = String::with_capacity(64);
    for byte in bytes {
        let _ = write!(hex, "{byte:02x}");
    }
    Ok(hex)
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    let mut diff = a.len() ^ b.len();
    let max_len = a.len().max(b.len());
    for i in 0..max_len {
        let x = a.get(i).copied().unwrap_or(0);
        let y = b.get(i).copied().unwrap_or(0);
        diff |= usize::from(x ^ y);
    }
    diff == 0
}
