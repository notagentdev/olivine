use std::fmt;
use std::io;
use std::path::PathBuf;

use olivin_core::VaultPath;

/// Everything that can go wrong while working with a vault on disk.
#[derive(Debug)]
pub enum VaultError {
    /// The file system refused an operation.
    Io(io::Error),
    /// A vault root does not exist or is not a folder.
    NotADirectory(PathBuf),
    /// A rename or creation target is already taken.
    AlreadyExists(VaultPath),
    /// A replacement found a different version on disk.
    Changed(VaultPath),
    /// A note name that cannot be a file name.
    InvalidName(String),
}

impl fmt::Display for VaultError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::NotADirectory(path) => write!(f, "not a directory: {}", path.display()),
            Self::AlreadyExists(path) => write!(f, "already exists: {path}"),
            Self::Changed(path) => write!(f, "{path} changed on disk"),
            Self::InvalidName(name) => write!(f, "invalid note name: {name:?}"),
        }
    }
}

impl std::error::Error for VaultError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io(error) => Some(error),
            _ => None,
        }
    }
}

impl From<io::Error> for VaultError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}
