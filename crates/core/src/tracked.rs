//! A game file the launcher may replace, and the records that let it put the file back.
//!
//! Beside `<file>` the launcher keeps:
//! - `<file>.bugfield-original`: the file as it was before the launcher first changed it;
//! - `<file>.bugfield-patched`: the SHA-256 of the file the launcher last wrote, one per line
//!   (while a write is under way, the old file's too).
//!
//! A file whose hash is not recorded is not the launcher's (the game was installed or updated
//! since): it counts as the original, and restoring leaves it alone. Every file is written
//! beside its place and renamed over it, so a crash leaves either the old file or the new one,
//! and the record names both until the new one is in place. Callers hold the game folder's
//! lock (crate::lock), so the fixed temporary name is never shared.

use std::fs;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::client::Restored;
use crate::error::{Error, Result, io};

const ORIGINAL_SUFFIX: &str = ".bugfield-original";
const PATCHED_SUFFIX: &str = ".bugfield-patched";
const TEMP_SUFFIX: &str = ".bugfield-tmp";

pub(crate) struct Tracked {
    path: PathBuf,
}

impl Tracked {
    pub fn new(path: PathBuf) -> Self {
        Tracked { path }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub fn read(&self) -> Result<Vec<u8>> {
        read(&self.path)
    }

    /// `bytes` (the file as it is now) is one the launcher wrote.
    pub fn is_ours(&self, bytes: &[u8]) -> Result<bool> {
        let record = self.with_suffix(PATCHED_SUFFIX);
        match fs::read_to_string(&record) {
            Ok(recorded) => {
                let hash = sha256(bytes);
                Ok(recorded.lines().any(|line| line.trim() == hash))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
            Err(e) => Err(io(record)(e)),
        }
    }

    /// The file as the game shipped it: the saved original when the launcher changed it,
    /// else `current` itself.
    pub fn original(&self, current: &[u8]) -> Result<Vec<u8>> {
        if self.is_ours(current)? {
            read(&self.with_suffix(ORIGINAL_SUFFIX))
        } else {
            Ok(current.to_vec())
        }
    }

    /// Replaces the file (now `current`) with `new`, saving the original first if the
    /// launcher has not changed it yet.
    ///
    /// Until `new` is in place, the record also names `current` when it is the launcher's. So
    /// if a write fails or stops part way (a game holding the file open, a crash), whichever
    /// file is there counts as the launcher's: it is never taken for the original, and the
    /// saved original is never overwritten.
    pub fn write(&self, current: &[u8], new: &[u8]) -> Result<()> {
        let record = self.with_suffix(PATCHED_SUFFIX);
        let mut hashes = sha256(new);
        if self.is_ours(current)? {
            hashes.push('\n');
            hashes.push_str(&sha256(current));
        } else {
            write_atomic(&self.with_suffix(ORIGINAL_SUFFIX), current)?;
        }
        write_atomic(&record, hashes.as_bytes())?;
        write_atomic(&self.path, new)?;
        // `new` is in place: the record names it alone. Should that fail, a record still
        // naming the old file as well does no harm.
        let _ = write_atomic(&record, sha256(new).as_bytes());
        Ok(())
    }

    /// Puts the original back if the file is the launcher's. `check` must accept the saved
    /// original before it is written back.
    pub fn restore(&self, check: impl FnOnce(&[u8]) -> Result<()>) -> Result<Restored> {
        let current = self.read()?;
        if !self.is_ours(&current)? {
            return Ok(Restored::NothingToRestore);
        }
        let original_path = self.with_suffix(ORIGINAL_SUFFIX);
        let original = read(&original_path)?;
        check(&original).map_err(|e| Error::Verify(format!("the saved original: {e}")))?;
        write_atomic(&self.path, &original)?;
        remove(&self.with_suffix(PATCHED_SUFFIX))?;
        remove(&original_path)?;
        Ok(Restored::Restored)
    }

    fn with_suffix(&self, suffix: &str) -> PathBuf {
        let mut name = self.path.clone().into_os_string();
        name.push(suffix);
        name.into()
    }
}

fn sha256(bytes: &[u8]) -> String {
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

fn read(path: &Path) -> Result<Vec<u8>> {
    fs::read(path).map_err(io(path))
}

fn remove(path: &Path) -> Result<()> {
    match fs::remove_file(path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(io(path)(e)),
        _ => Ok(()),
    }
}

/// Writes beside `path`, flushes, and renames over it.
pub(crate) fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut temp = path.to_owned().into_os_string();
    temp.push(TEMP_SUFFIX);
    let temp = PathBuf::from(temp);
    let result = (|| {
        let mut file = fs::File::create(&temp)?;
        std::io::Write::write_all(&mut file, bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    result.map_err(|e| {
        let _ = fs::remove_file(&temp);
        io(path)(e)
    })
}
