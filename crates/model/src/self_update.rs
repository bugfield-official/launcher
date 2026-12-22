//! Updating the launcher itself with one click: the newer launcher ([`NewLauncher`], which the
//! release key signed) is downloaded whole and checked, then put in place of this one, which
//! closes.
//!
//! - An AppImage is one file: the new one is written beside it and moved over it, and started.
//! - On Windows the download is the installer. Started with `/UPDATE` it waits until the launcher
//!   has closed, goes over the folder the launcher is in, and opens it again
//!   (tools/package/windows.nsi).
//!
//! A launcher that came neither way (built from its source) is not replaced.
//!
//! The player may keep things of their own beside the launcher: an update writes the launcher's
//! files and removes only what it made itself, each by its name, NEVER a folder or a pattern.

use std::ffi::{OsStr, OsString};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use launcher_core::Error;
use launcher_core::receive::Receiving;
use sha2::{Digest, Sha256};

use crate::launcher_update::NewLauncher;
use crate::paths::Platform;
use crate::transfer::{self, Lost, Place, Progress};
use crate::update::UpdateError;

/// The installer, in the launcher's data folder while it is needed.
const SETUP: &str = "Bugfield-Launcher-setup.exe";
/// What the installer leaves in the launcher's folder: a launcher it put there.
const UNINSTALLER: &str = "uninstall.exe";

/// How this launcher got here, which says how it is replaced.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Installed {
    /// The AppImage file.
    AppImage(PathBuf),
    /// The folder the installer put it in.
    Folder(PathBuf),
}

impl Installed {
    /// How the launcher whose program is `exe` got here; `None` when neither way. An AppImage is
    /// named by its `APPIMAGE` variable, which the programs an AppImage starts inherit: the
    /// launcher's own program is inside that AppImage's `APPDIR`.
    pub fn of(
        platform: Platform,
        exe: &Path,
        var: impl Fn(&str) -> Option<OsString>,
    ) -> Option<Installed> {
        match platform {
            Platform::Windows => {
                let folder = exe.parent()?;
                (folder.join(UNINSTALLER).is_file()).then(|| Installed::Folder(folder.to_owned()))
            }
            Platform::Unix => {
                let inside = var("APPDIR").filter(|d| !d.is_empty() && exe.starts_with(d));
                let image = inside.and(var("APPIMAGE")).map(PathBuf::from)?;
                (image.is_absolute() && image.is_file()).then_some(Installed::AppImage(image))
            }
        }
    }

    /// [`Installed::of`] for this process.
    pub fn here() -> Option<Installed> {
        let exe = std::env::current_exe().ok()?;
        Installed::of(Platform::current(), &exe, |name| std::env::var_os(name))
    }
}

/// Downloads `new` and checks it against the size and checksum signed with it.
pub fn download(
    new: &NewLauncher,
    progress: &Progress,
    timeout: Duration,
) -> Result<Vec<u8>, UpdateError> {
    progress.begin(0, new.size);
    let kept = Mutex::new(Vec::new());
    let place = Place::whole(new.url.clone());
    transfer::one(
        &transfer::agent(timeout),
        &place,
        &new.file,
        progress,
        Lost::GiveUp,
        || Ok(Incoming::of(new, &kept)),
    )?;
    Ok(kept.into_inner().unwrap_or_else(PoisonError::into_inner))
}

/// The newer launcher on its way, in memory; `kept` has what came of it between two tries, and
/// the whole of it in the end.
struct Incoming<'a> {
    new: &'a NewLauncher,
    bytes: Vec<u8>,
    kept: &'a Mutex<Vec<u8>>,
}

impl<'a> Incoming<'a> {
    fn of(new: &'a NewLauncher, kept: &'a Mutex<Vec<u8>>) -> Self {
        let bytes = std::mem::take(&mut *kept.lock().unwrap_or_else(PoisonError::into_inner));
        Incoming { new, bytes, kept }
    }
}

impl Write for Incoming<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if (self.bytes.len() + buf.len()) as u64 > self.new.size {
            return Err(io::Error::other(format!(
                "{}: more than {} bytes",
                self.new.file, self.new.size
            )));
        }
        self.bytes.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl Receiving for Incoming<'_> {
    fn wanted(&self) -> u64 {
        self.new.size
    }

    fn received(&self) -> u64 {
        self.bytes.len() as u64
    }

    fn restart(&mut self) -> launcher_core::Result<()> {
        self.bytes.clear();
        Ok(())
    }

    fn keep(self) {
        *self.kept.lock().unwrap_or_else(PoisonError::into_inner) = self.bytes;
    }

    fn abandon(self) {}

    fn finish(self) -> launcher_core::Result<()> {
        let sum: String = (Sha256::digest(&self.bytes).iter())
            .map(|b| format!("{b:02x}"))
            .collect();
        if self.received() != self.new.size || sum != self.new.sha256 {
            return Err(Error::FileMismatch(self.new.file.clone()));
        }
        self.keep();
        Ok(())
    }
}

/// What to start once this launcher closes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Next {
    pub program: PathBuf,
    /// The rest of the command line, as it is: the installer reads its folder, which comes last,
    /// without quotes around it.
    pub args: OsString,
}

impl Next {
    pub fn start(&self) -> io::Result<()> {
        let mut command = Command::new(&self.program);
        #[cfg(windows)]
        std::os::windows::process::CommandExt::raw_arg(&mut command, &self.args);
        command.spawn().map(drop)
    }
}

/// Puts the checked launcher `bytes` where this one is, or ready to go there. `data` is the
/// launcher's data folder.
pub fn put(installed: &Installed, bytes: &[u8], data: &Path) -> Result<Next, UpdateError> {
    match installed {
        Installed::AppImage(image) => {
            replace(image, bytes).map_err(|e| failed(image, &e))?;
            Ok(Next {
                program: image.clone(),
                args: OsString::new(),
            })
        }
        Installed::Folder(folder) => {
            let setup = data.join(SETUP);
            crate::atomic::write(&setup, bytes).map_err(|e| failed(&setup, &e))?;
            let mut args = OsString::from("/UPDATE /D=");
            args.push(folder);
            Ok(Next {
                program: setup,
                args,
            })
        }
    }
}

/// The installer of an update that is done goes.
pub fn tidy(data: &Path) {
    let _ = fs::remove_file(data.join(SETUP));
}

/// `bytes` in place of the program `image` (of the file itself, where `image` is a link to it),
/// which keeps its permissions: written beside it and moved over it, so there is a whole launcher
/// at every moment. A file that has the name of the one beside it is the player's: an error.
fn replace(image: &Path, bytes: &[u8]) -> io::Result<()> {
    let image = &fs::canonicalize(image)?;
    let permissions = fs::metadata(image)?.permissions();
    let mut beside = image
        .file_name()
        .unwrap_or(OsStr::new("launcher"))
        .to_owned();
    beside.push(".new");
    let beside = image.with_file_name(beside);
    let mut file = (OpenOptions::new().write(true).create_new(true)).open(&beside)?;
    let result = (|| {
        file.write_all(bytes)?;
        file.set_permissions(permissions)?;
        file.sync_all()?;
        fs::rename(&beside, image)
    })();
    if result.is_err() {
        let _ = fs::remove_file(&beside);
    }
    result
}

fn failed(path: &Path, e: &io::Error) -> UpdateError {
    match e.kind() {
        io::ErrorKind::PermissionDenied | io::ErrorKind::ReadOnlyFilesystem => {
            UpdateError::Protected(path.display().to_string())
        }
        _ => UpdateError::Game(format!("{}: {e}", path.display())),
    }
}
