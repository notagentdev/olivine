//! Bounded file reads shared by video tabs and note embeds.

use std::fs::{self, File};
use std::io::{self, Read};
use std::path::Path;

use olivin_core::VaultPath;
use olivin_vault::Vault;

pub(crate) const MAX_BYTES: u64 = super::avi::MAX_FILE_SIZE as u64;

#[derive(Debug)]
pub(crate) enum ReadError {
    TooLarge,
    Io(io::Error),
}

/// Check before opening as well as on the handle: opening a named pipe can block.
fn check(metadata: &fs::Metadata, limit: u64) -> Result<(), ReadError> {
    if !metadata.is_file() {
        return Err(ReadError::Io(io::Error::new(io::ErrorKind::InvalidInput, "not a regular file")));
    }
    if metadata.len() > limit {
        return Err(ReadError::TooLarge);
    }
    Ok(())
}

fn bounded(reader: impl Read, limit: u64) -> Result<Vec<u8>, ReadError> {
    let mut bytes = Vec::new();
    reader.take(limit.saturating_add(1)).read_to_end(&mut bytes).map_err(ReadError::Io)?;
    if bytes.len() as u64 > limit {
        return Err(ReadError::TooLarge);
    }
    Ok(bytes)
}

pub(crate) fn read(root: &Path, path: &VaultPath) -> Result<Vec<u8>, ReadError> {
    let vault = Vault::open(root).map_err(|error| ReadError::Io(io::Error::other(error)))?;
    let path = path.to_fs(vault.root());
    check(&fs::metadata(&path).map_err(ReadError::Io)?, MAX_BYTES)?;
    let file = File::open(&path).map_err(ReadError::Io)?;
    check(&file.metadata().map_err(ReadError::Io)?, MAX_BYTES)?;
    let bytes = bounded(file, MAX_BYTES)?;
    if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("mp4")) {
        super::transcode::mp4(bytes).map_err(ReadError::Io)
    } else {
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_read_accepts_limit_and_rejects_growth() {
        assert_eq!(bounded(&b"1234"[..], 4).unwrap(), b"1234");
        assert!(matches!(bounded(&b"12345"[..], 4), Err(ReadError::TooLarge)));
        assert!(bounded(&b""[..], 0).unwrap().is_empty());
        assert!(matches!(bounded(&b"1"[..], 0), Err(ReadError::TooLarge)));
    }

    #[test]
    fn file_reader_rejects_directories_and_oversized_files() {
        let dir = tempfile::tempdir().unwrap();
        let folder = VaultPath::new("folder.avi").unwrap();
        fs::create_dir(folder.to_fs(dir.path())).unwrap();
        assert!(matches!(read(dir.path(), &folder), Err(ReadError::Io(_))));
        let path = VaultPath::new("large.avi").unwrap();
        File::create(path.to_fs(dir.path())).unwrap().set_len(MAX_BYTES + 1).unwrap();
        assert!(matches!(read(dir.path(), &path), Err(ReadError::TooLarge)));
    }
}
