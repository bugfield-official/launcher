//! Writing a file so that a crash leaves either the old file or the new one. Each write has a
//! temporary file of its own (named for the process and the write), so two launchers saving
//! the same file at once each rename only what they wrote: the file ends as one of them wrote
//! it, never mixed.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

/// Writes made by this process so far, for the temporary files' names.
static WRITES: AtomicU64 = AtomicU64::new(0);

/// The temporary path for one write: `<path>.<process>-<write>.tmp`
fn temp_path(path: &Path) -> PathBuf {
    let n = WRITES.fetch_add(1, Ordering::Relaxed);
    let mut temp = path.to_owned().into_os_string();
    temp.push(format!(".{}-{n}.tmp", std::process::id()));
    temp.into()
}

/// Writes beside `path` (creating its folder), flushes, and renames over it.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> io::Result<()> {
    write_with(path, bytes, &OpenOptions::new())
}

/// As [`write`], for a file only this user may read: on Unix it is made with mode 0600 (on
/// Windows the user's own data folder already keeps others out).
pub(crate) fn write_private(path: &Path, bytes: &[u8]) -> io::Result<()> {
    #[cfg(unix)]
    let options = {
        let mut options = OpenOptions::new();
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options
    };
    #[cfg(not(unix))]
    let options = OpenOptions::new();
    write_with(path, bytes, &options)
}

fn write_with(path: &Path, bytes: &[u8], options: &OpenOptions) -> io::Result<()> {
    if let Some(parent) = path.parent().filter(|p| !p.as_os_str().is_empty()) {
        fs::create_dir_all(parent)?;
    }
    let temp = temp_path(path);
    let result = (|| {
        // One left by an earlier process with the same id would keep its old mode: start
        // afresh.
        let _ = fs::remove_file(&temp);
        let mut file = options.clone().write(true).create_new(true).open(&temp)?;
        file.write_all(bytes)?;
        file.sync_all()?;
        fs::rename(&temp, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&temp);
    }
    result
}
