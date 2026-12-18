//! A file on its way into the game folder: written to a part file beside its place, checked as it
//! comes, and put in its place only when it is whole and right.

use std::io::{Read, Write};
use std::path::Path;

use crate::error::{Result, io};

pub trait Receiving: Write + Sized {
    /// The file's size when it is whole.
    fn wanted(&self) -> u64;

    /// The bytes already here: from an earlier download, or written since.
    fn received(&self) -> u64;

    /// Starts over: what the part file held is dropped (the host sends the whole file rather
    /// than the rest).
    fn restart(&mut self) -> Result<()>;

    /// Stops for now: the part file stays and the next download goes on from it (the connection
    /// broke, or the player paused); one holding nothing goes.
    fn keep(self);

    /// Gives up: the part file goes (what came is wrong).
    fn abandon(self);

    /// Checks the whole file and puts it in its place; a wrong one is thrown away.
    fn finish(self) -> Result<()>;
}

/// Hands `file` (of `path`) to `piece` from its start to its end; false when `piece` says stop.
pub(crate) fn read_through(
    mut file: impl Read,
    path: &Path,
    mut piece: impl FnMut(&[u8]) -> bool,
) -> Result<bool> {
    let mut buf = vec![0; 256 * 1024];
    loop {
        let n = file.read(&mut buf).map_err(io(path))?;
        if n == 0 {
            return Ok(true);
        }
        if !piece(&buf[..n]) {
            return Ok(false);
        }
    }
}
