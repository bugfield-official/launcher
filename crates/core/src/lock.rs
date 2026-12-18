//! One action at a time on a game folder's files, from this launcher or another. A change
//! holds the folder's lock alone, while reading what the files are set up for shares it, so a
//! reading never sees a change half made and two changes never interleave.
//!
//! The lock is the operating system's lock on [`LOCK_FILE`] in the game folder, let go when the
//! file is closed, so a launcher that stops for any reason never leaves the folder locked. The
//! file itself stays (empty): removing it could let two launchers each lock a different one.

use std::fs::{File, OpenOptions};
use std::path::Path;

use crate::error::{Result, io};

/// The lock's file, in the game folder beside the game's executable.
pub const LOCK_FILE: &str = ".bugfield-lock";

/// The folder's lock, held until dropped.
pub(crate) struct FolderLock(#[allow(dead_code)] File);

impl FolderLock {
    /// Waits until no other action holds the folder, then holds it alone.
    pub fn exclusive(root: &Path) -> Result<Self> {
        let (file, path) = open(root)?;
        file.lock().map_err(io(path))?;
        Ok(FolderLock(file))
    }

    /// Waits until no change holds the folder, then holds it with other readings.
    pub fn shared(root: &Path) -> Result<Self> {
        let (file, path) = open(root)?;
        file.lock_shared().map_err(io(path))?;
        Ok(FolderLock(file))
    }
}

fn open(root: &Path) -> Result<(File, std::path::PathBuf)> {
    let path = root.join(LOCK_FILE);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&path)
        .map_err(io(&path))?;
    Ok((file, path))
}
