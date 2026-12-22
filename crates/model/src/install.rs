//! Installing the whole game from a server's update host: `<host>/Game/<build>/` holds the list of
//! its files ([`launcher_core::install`]) and the chunks they come in ([`launcher_core::chunks`]).
//! The host is the one the server's dispatch names for update files, the build the one it serves.
//! The content the server serves comes along ([`crate::update`]), so an installed game is up to
//! date. A game already there is brought up to date ([`update`]) or mended ([`repair`]) from the
//! same lists.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use launcher_core::chunks::Gathering;
use launcher_core::content::{Bundle, Content, check_version};
use launcher_core::install::{FileList, GameFile, Install, LIST_FILE, chunk_file};
use launcher_core::{GameFolder, SET_UP};

use crate::account::Served;
use crate::i18n::Text;
use crate::launcher_update::host_of;
use crate::msg;
use crate::transfer::{self, Lost, Place, Progress, agent, fetch};
use crate::update::{self, Offer, UpdateError, size_text};

/// Room left on the disk beside the game: for the chunks on their way, and to spare.
const SPARE: u64 = 1024 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
pub enum InstallError {
    /// The server's update host does not offer the game.
    #[error("the server does not offer the game: {0}")]
    NotOffered(String),
    #[error("{need} bytes are needed and {free} are free")]
    NoRoom { need: u64, free: u64 },
    #[error("{} holds other files", .0.display())]
    FolderInUse(PathBuf),
    /// The game to mend is another build than the server's.
    #[error("the game is {game}, the server has {server}")]
    OtherBuild { game: String, server: String },
    #[error(transparent)]
    Download(#[from] UpdateError),
}

impl InstallError {
    pub fn text(&self) -> Text {
        match self {
            InstallError::NotOffered(_) => msg::install_not_offered(),
            InstallError::NoRoom { need, free } => {
                msg::install_no_room(size_text(*need), size_text(*free))
            }
            InstallError::FolderInUse(folder) => {
                msg::install_folder_in_use(folder.display().to_string())
            }
            InstallError::OtherBuild { game, server } => msg::error_version_differs(game, server),
            InstallError::Download(UpdateError::Stopped) => msg::install_paused(),
            InstallError::Download(UpdateError::Unreachable(why)) => msg::install_unreachable(why),
            InstallError::Download(UpdateError::Bundle { name, .. }) => msg::update_bad_file(name),
            InstallError::Download(e) => e.text(),
        }
    }

    /// As [`Self::text`], for an [`update`].
    pub fn update_text(&self) -> Text {
        match self {
            InstallError::NoRoom { need, free } => {
                msg::update_no_room(size_text(*need), size_text(*free))
            }
            InstallError::Download(e) => e.text(),
            other => other.text(),
        }
    }

    /// As [`Self::text`], for a [`repair`].
    pub fn repair_text(&self) -> Text {
        match self {
            InstallError::NotOffered(_) => msg::repair_not_offered(),
            InstallError::NoRoom { need, free } => {
                msg::repair_no_room(size_text(*need), size_text(*free))
            }
            InstallError::Download(UpdateError::Stopped) => msg::repair_stopped(),
            other => other.text(),
        }
    }
}

impl From<launcher_core::Error> for InstallError {
    fn from(e: launcher_core::Error) -> Self {
        match e {
            launcher_core::Error::FolderInUse(folder) => InstallError::FolderInUse(folder),
            other => InstallError::Download(other.into()),
        }
    }
}

/// A game build as an update host offers it, with the content the server serves.
#[derive(Debug, Clone)]
pub struct Source {
    files: String,
    list: FileList,
    /// The server's content with the bundles the build does not bring; `None` when the server
    /// names no content.
    content: Option<Offer>,
}

impl Source {
    /// Asks the update host `served` names for the list of the build it serves, and for the list
    /// of its content.
    pub fn fetch(served: &Served, timeout: Duration) -> Result<Source, InstallError> {
        let offered = |why: &str| InstallError::NotOffered(why.to_owned());
        let (Some(build), Some(updates)) = (&served.build, &served.updates) else {
            return Err(offered("no build or update address"));
        };
        check_version(build).map_err(|e| InstallError::NotOffered(e.to_string()))?;
        let host = host_of(updates).ok_or_else(|| offered(updates))?;
        let files = format!("{host}/Game/{build}");
        let bytes = match fetch(&agent(timeout), &format!("{files}/{LIST_FILE}")) {
            Err(UpdateError::Reply(why)) => return Err(InstallError::NotOffered(why)),
            other => other?,
        };
        let list = FileList::parse(&String::from_utf8_lossy(&bytes))?;
        if list.build() != build {
            return Err(InstallError::NotOffered(format!(
                "the list is for {}",
                list.build()
            )));
        }
        let content = match served.content {
            Some(_) => {
                let mut offer = Offer::fetch(served, timeout)?;
                let mut brought: HashSet<(String, u64)> = (list.files().iter())
                    .map(|f| (f.path().to_owned(), f.size()))
                    .collect();
                offer.only(|b| brought.insert((b.shipped_path(), b.size)));
                Some(offer)
            }
            None => None,
        };
        Ok(Source {
            files,
            list,
            content,
        })
    }

    pub fn build(&self) -> &str {
        self.list.build()
    }

    /// Refuses a game of another build than this one.
    fn check_build(&self, version: Option<&str>) -> Result<(), InstallError> {
        match version.filter(|v| *v != self.build()) {
            Some(game) => Err(InstallError::OtherBuild {
                game: game.to_owned(),
                server: self.build().to_owned(),
            }),
            None => Ok(()),
        }
    }

    /// Bytes of the whole game, its newer content included.
    pub fn size(&self) -> u64 {
        let newer = |o: &Offer| o.manifest().bundles.iter().map(|b| b.size).sum();
        self.list.size() + self.content.as_ref().map_or(0, newer)
    }
}

/// Puts the game into `folder`, or goes on with an install under way there. `free` is what the
/// disk has left ([`free_space`]). The progress counts the whole game, the files already there
/// included. The server's content follows the build's files, and the executable comes last, once
/// everything else is in its place.
pub fn install(
    folder: &Path,
    source: &Source,
    free: u64,
    progress: &Progress,
    timeout: Duration,
) -> Result<(), InstallError> {
    let list = &source.list;
    let at = Install::of(folder);
    let missing = at.missing(list);
    let content = Content::of(folder);
    let wants = Wants {
        files: missing,
        bundles: (source.content.as_ref()).map_or(Vec::new(), |o| content.missing(o.manifest())),
    };
    let need = wants.room(&at, list, &content)?;
    if need > free {
        return Err(InstallError::NoRoom { need, free });
    }
    let at = Install::begin(folder, list.build())?;
    bring(source, &at, &wants, Some(source.size()), progress, timeout)?;
    at.finish()?;
    Ok(())
}

/// Brings the game in `folder` (of build `version`, where known) to the content `served` names.
/// Files of the build that are absent or of another size come along; those the launcher set up
/// stay as they are. A server that does not offer the game gives its content only. `free` as for
/// [`install`].
pub fn update(
    folder: &Path,
    version: Option<&str>,
    served: &Served,
    free: u64,
    progress: &Progress,
    timeout: Duration,
) -> Result<(), InstallError> {
    let source = match Source::fetch(served, timeout) {
        Err(InstallError::NotOffered(_)) => {
            let plan = update::plan(folder, served, timeout)?;
            return Ok(update::download(folder, &plan, progress, timeout)?);
        }
        other => other?,
    };
    source.check_build(version)?;
    let (at, content) = (Install::of(folder), Content::of(folder));
    let set_up = |f: &GameFile| SET_UP.contains(&f.path()) && folder.join(f.path()).is_file();
    let wants = Wants {
        files: (at.missing(&source.list).into_iter())
            .filter(|f| !set_up(f))
            .collect(),
        bundles: (source.content.as_ref()).map_or(Vec::new(), |o| content.missing(o.manifest())),
    };
    if !wants.files.is_empty() {
        let need = wants.room(&at, &source.list, &content)?;
        if need > free {
            return Err(InstallError::NoRoom { need, free });
        }
    }
    bring(&source, &at, &wants, None, progress, timeout)
}

/// Mends the game in `folder` (of build `version`, where known): the launcher's changes are taken
/// out, every file and bundle is read against the server's lists, and those absent or with other
/// bytes are downloaded, the executable last. Returns how many were. The game is then as
/// installed: to be set up for a server again. Stopped part way, what was mended stays so.
pub fn repair(
    folder: &Path,
    version: Option<&str>,
    source: &Source,
    free: u64,
    progress: &Progress,
    timeout: Duration,
) -> Result<usize, InstallError> {
    source.check_build(version)?;
    // What does not go back from the launcher's own copies is found damaged and downloaded.
    let _ = GameFolder::open(folder).and_then(|game| game.restore());
    let (at, content) = (Install::of(folder), Content::of(folder));
    progress.begin_check(source.size());
    let stopped = || InstallError::from(UpdateError::Stopped);
    let files = at
        .damaged(&source.list, |n| progress.read(n))?
        .ok_or_else(stopped)?;
    let bundles = match &source.content {
        Some(offer) => content
            .damaged(offer.manifest(), |n| progress.read(n))?
            .ok_or_else(stopped)?,
        None => Vec::new(),
    };
    let wants = Wants { files, bundles };
    let damaged = wants.files.len() + wants.bundles.len();
    if damaged == 0 {
        return Ok(0);
    }
    let need = wants.room(&at, &source.list, &content)?;
    if need > free {
        return Err(InstallError::NoRoom { need, free });
    }
    bring(source, &at, &wants, None, progress, timeout)?;
    Ok(damaged)
}

/// What a game lacks: files of its build, and bundles of the server's content.
struct Wants<'s> {
    files: Vec<&'s GameFile>,
    bundles: Vec<&'s Bundle>,
}

impl Wants<'_> {
    /// Bytes the disk must have free for them, less what came of them already.
    fn room(&self, at: &Install, list: &FileList, content: &Content) -> Result<u64, InstallError> {
        let files: u64 = self.files.iter().map(|f| f.size()).sum();
        let here = at.kept(list, &self.files)?;
        Ok(files.saturating_sub(here) + content.left(&self.bundles) + SPARE)
    }
}

/// Downloads what the game at `at` lacks and puts it on the server's content; the game's
/// executable takes its place last of all. The progress counts up to `total` (by default, what is
/// to be downloaded).
fn bring(
    source: &Source,
    at: &Install,
    wants: &Wants,
    total: Option<u64>,
    progress: &Progress,
    timeout: Duration,
) -> Result<(), InstallError> {
    let agent = agent(timeout);
    let newer: u64 = wants.bundles.iter().map(|b| b.size).sum();
    let mut gathering = at.gather(&source.list, &wants.files)?;
    let to_come = gathering.size_to_come() + newer;
    let total = total.unwrap_or(to_come);
    progress.begin(total - to_come, total);
    if let Err(e) = download(source, &gathering, &agent, progress) {
        // A file put together wrong: its bytes are asked for once more.
        if !gathering.drop_wrong() {
            return Err(e);
        }
        gathering = at.gather(&source.list, &gathering.left())?;
        // More than before when an earlier download left the wrong bytes.
        let to_come = gathering.size_to_come() + newer;
        let total = total.max(to_come);
        progress.begin(total - to_come, total);
        download(source, &gathering, &agent, progress)?;
    }
    if let Some(offer) = &source.content {
        let content = Content::of(at.root());
        offer.receive(&content, &wants.bundles, &agent, progress)?;
        offer.settle(&content)?;
    }
    gathering.finish()?;
    Ok(())
}

/// Downloads every stretch of chunks `gathering` waits for; files take their place as theirs come.
fn download(
    source: &Source,
    gathering: &Gathering,
    agent: &ureq::Agent,
    progress: &Progress,
) -> Result<(), InstallError> {
    let came = |number: usize| {
        gathering.came(number).map_err(|e| match e {
            launcher_core::Error::FileMismatch(name) => UpdateError::Bundle {
                detail: "damaged".into(),
                name,
            },
            other => other.into(),
        })
    };
    for number in gathering.here() {
        came(number)?;
    }
    transfer::all(&gathering.to_come(), progress, |&number| {
        let stretch = gathering.stretch(number);
        let name = chunk_file(&source.list.chunks()[stretch.chunk()]);
        let place = Place {
            url: format!("{}/{name}", source.files),
            from: (!gathering.is_whole_chunk(stretch)).then(|| stretch.from()),
        };
        let open = || gathering.receive(number);
        transfer::one(agent, &place, &name, progress, Lost::KeepTrying, open)?;
        came(number)
    })?;
    Ok(())
}

/// Bytes free for the player on the disk `folder` is on, or will be on once it is made.
pub fn free_space(folder: &Path) -> std::io::Result<u64> {
    let there = folder
        .ancestors()
        .find(|p| p.is_dir())
        .ok_or(std::io::ErrorKind::NotFound)?;
    disk::free(there)
}

#[cfg(unix)]
mod disk {
    pub fn free(folder: &std::path::Path) -> std::io::Result<u64> {
        let disk = rustix::fs::statvfs(folder)?;
        Ok(disk.f_bavail.saturating_mul(disk.f_frsize))
    }
}

#[cfg(windows)]
mod disk {
    use std::os::windows::ffi::OsStrExt;

    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;

    pub fn free(folder: &std::path::Path) -> std::io::Result<u64> {
        let name: Vec<u16> = folder.as_os_str().encode_wide().chain([0]).collect();
        let mut free = 0;
        // SAFETY: `name` ends in a zero and outlives the call; the two totals are left out.
        let ok = unsafe {
            GetDiskFreeSpaceExW(
                name.as_ptr(),
                &mut free,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
            )
        };
        if ok == 0 {
            return Err(std::io::Error::last_os_error());
        }
        Ok(free)
    }
}
