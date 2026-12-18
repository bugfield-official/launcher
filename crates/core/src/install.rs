//! Installing the whole game into a folder: the list of its files, as the update host serves it,
//! and the folder they go into.
//!
//! The list is plain text: `bugfield-game 2 <build> <chunk size>`, then `<sha256> <size> <path>`
//! for every file, then `chunk <sha256>` for every chunk, then `end <files> <chunks>`, so a list
//! cut short is told from a whole one. Paths are relative, with `/` between folders. The files lie
//! end to end in the list's order, cut into chunks of the chunk size, the last one shorter
//! ([`crate::chunks`]).
//!
//! While an install is under way the folder holds [`MARKER`], naming the build, and files on
//! their way end in [`PART`]. The game's executable goes in last: a folder that has it has
//! everything.

use std::collections::HashSet;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use sha2::{Digest, Sha256};

use crate::chunks::CHUNKS;
use crate::content::check_version;
use crate::error::{Error, Result, io};
use crate::lock::LOCK_FILE;
use crate::receive::read_through;
use crate::tracked::write_atomic;

/// The list's file, in the build's folder on the update host.
pub const LIST_FILE: &str = "files.txt";
/// The file that marks a folder with an install under way; it holds the build.
pub const MARKER: &str = ".bugfield-install";
/// What a file on its way ends in.
pub const PART: &str = ".bugfield-part";
/// The game's executable.
pub const GAME_EXE: &str = "launcher.exe";
/// The folder made for the game inside a chosen folder that holds other things.
pub const GAME_DIR: &str = "OverField";

const HEADER: &str = "bugfield-game 2 ";
/// The largest chunk taken.
const LARGEST_CHUNK: u64 = 512 * 1024 * 1024;
/// The longest path taken: with a folder of its own in front it stays within Windows' 260.
const LONGEST_PATH: usize = 200;
/// Names Windows keeps for devices, with any extension.
const DEVICES: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// One file of the game.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GameFile {
    path: String,
    size: u64,
    sha256: String,
    start: u64,
}

impl GameFile {
    /// The path in the game folder, with `/` between folders.
    pub fn path(&self) -> &str {
        &self.path
    }

    pub fn size(&self) -> u64 {
        self.size
    }

    pub(crate) fn sha256(&self) -> &str {
        &self.sha256
    }

    /// Where its first byte lies among the bytes of all files.
    pub(crate) fn start(&self) -> u64 {
        self.start
    }
}

/// Every file of a game build, and the chunks they come in.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileList {
    build: String,
    files: Vec<GameFile>,
    size: u64,
    chunk_size: u64,
    chunks: Vec<String>,
}

impl FileList {
    /// Reads a list and refuses one that is cut short, names a file twice (in any letter case,
    /// as Windows tells files apart), lacks the game's executable, names a path outside the game
    /// folder, or has another number of chunks than its files fill.
    pub fn parse(text: &str) -> Result<FileList> {
        let mut lines = text.lines();
        let (build, chunk_size) = lines
            .next()
            .and_then(|l| l.strip_prefix(HEADER)?.split_once(' '))
            .ok_or_else(|| bad("not a list of game files"))?;
        check_version(build).map_err(|_| bad(format!("build {build:?}")))?;
        let chunk_size = (chunk_size.parse().ok())
            .filter(|size| (1..=LARGEST_CHUNK).contains(size))
            .ok_or_else(|| bad(format!("chunks of {chunk_size:?} bytes")))?;
        let mut list = FileList {
            build: build.to_owned(),
            files: Vec::new(),
            size: 0,
            chunk_size,
            chunks: Vec::new(),
        };
        let mut seen = HashSet::new();
        let mut ended = false;
        for line in lines {
            if ended {
                return Err(bad("more after its end"));
            }
            if let Some(counts) = line.strip_prefix("end ") {
                if counts != format!("{} {}", list.files.len(), list.chunks.len()) {
                    return Err(bad(format!("{} files of {counts}", list.files.len())));
                }
                ended = true;
            } else if let Some(sum) = line.strip_prefix("chunk ") {
                if !is_sha256(sum) {
                    return Err(bad(format!("the line {line:?}")));
                }
                list.chunks.push(sum.to_owned());
            } else {
                let file = (list.chunks.is_empty())
                    .then(|| parse_line(line, list.size))
                    .flatten()
                    .ok_or_else(|| bad(format!("the line {line:?}")))?;
                if !seen.insert(file.path.to_lowercase()) {
                    return Err(bad(format!("{} twice", file.path)));
                }
                list.size = file.start + file.size;
                list.files.push(file);
            }
        }
        if !ended {
            return Err(bad("it is cut short"));
        }
        if list.size.div_ceil(chunk_size) != list.chunks.len() as u64 {
            return Err(bad(format!("{} chunks for its files", list.chunks.len())));
        }
        if !list.files.iter().any(|f| f.path == GAME_EXE) {
            return Err(bad(format!("{GAME_EXE} is missing")));
        }
        Ok(list)
    }

    pub fn build(&self) -> &str {
        &self.build
    }

    pub fn files(&self) -> &[GameFile] {
        &self.files
    }

    /// Bytes of the whole game.
    pub fn size(&self) -> u64 {
        self.size
    }

    pub fn chunk_size(&self) -> u64 {
        self.chunk_size
    }

    /// The chunks' checksums (SHA-256), in order.
    pub fn chunks(&self) -> &[String] {
        &self.chunks
    }
}

/// A chunk's file beside the list, by its checksum.
pub fn chunk_file(sum: &str) -> String {
    format!("{sum}.chunk")
}

/// The file a line names, which starts at byte `start` of all.
fn parse_line(line: &str, start: u64) -> Option<GameFile> {
    let (sha256, rest) = line.split_once(' ')?;
    let (size, path) = rest.split_once(' ')?;
    let size = size.parse().ok()?;
    start.checked_add(size)?;
    (is_sha256(sha256) && is_safe(path)).then(|| GameFile {
        path: path.to_owned(),
        size,
        sha256: sha256.to_owned(),
        start,
    })
}

fn is_sha256(text: &str) -> bool {
    let hex = |b: u8| b.is_ascii_digit() || (b'a'..=b'f').contains(&b);
    text.len() == 64 && text.bytes().all(hex)
}

/// A path that stays in the game folder and that Windows takes as written, and that is none of
/// the launcher's own files there.
fn is_safe(path: &str) -> bool {
    let plain = |part: &str| {
        let stem = part.split('.').next().unwrap_or_default().to_lowercase();
        !part.is_empty()
            && !part.ends_with(['.', ' '])
            && !part.contains(['\\', ':', '*', '?', '"', '<', '>', '|'])
            && !part.chars().any(char::is_control)
            && !DEVICES.contains(&stem.as_str())
    };
    path.len() <= LONGEST_PATH
        && path.split('/').all(plain)
        && path.split('/').next() != Some(CHUNKS)
        && path != MARKER
        && path != LOCK_FILE
        && !path.ends_with(PART)
}

/// Where the game goes for the folder the player chose: that folder when it is empty, or already
/// has an install under way; else [`GAME_DIR`] inside it, on the same terms.
pub fn place_for(chosen: &Path) -> Result<PathBuf> {
    for place in [chosen.to_owned(), chosen.join(GAME_DIR)] {
        if is_free(&place)? {
            return Ok(place);
        }
    }
    Err(Error::FolderInUse(chosen.join(GAME_DIR)))
}

fn is_free(folder: &Path) -> Result<bool> {
    if folder.join(MARKER).is_file() {
        return Ok(true);
    }
    match fs::read_dir(folder) {
        Ok(mut entries) => Ok(entries.next().is_none()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(true),
        Err(e) => Err(io(folder)(e)),
    }
}

/// The build being installed in `folder`, if an install is under way there.
pub fn under_way(folder: &Path) -> Option<String> {
    let build = fs::read_to_string(folder.join(MARKER)).ok()?;
    let build = build.trim();
    check_version(build).is_ok().then(|| build.to_owned())
}

/// A game folder being filled, or mended, from a list ([`Install::gather`]).
#[derive(Debug, Clone)]
pub struct Install {
    root: PathBuf,
}

impl Install {
    /// Begins installing `build` in `folder` (made if it is missing), or goes on with it.
    pub fn begin(folder: &Path, build: &str) -> Result<Install> {
        fs::create_dir_all(folder).map_err(io(folder))?;
        write_atomic(&folder.join(MARKER), build.as_bytes())?;
        Ok(Install::of(folder))
    }

    /// The game already in `folder`, to mend.
    pub fn of(folder: &Path) -> Install {
        Install {
            root: folder.to_owned(),
        }
    }

    /// The files of `list` that are absent or of another size, the game's executable last.
    pub fn missing<'l>(&self, list: &'l FileList) -> Vec<&'l GameFile> {
        let there = |f: &GameFile| {
            fs::metadata(self.path_of(f)).is_ok_and(|m| m.is_file() && m.len() == f.size)
        };
        executable_last(list.files.iter().filter(|f| !there(f)))
    }

    /// The files of `list` that are absent or whose bytes differ, the game's executable last.
    /// `checked` is told how many bytes were read; when it answers false the check ends as
    /// `None`.
    pub fn damaged<'l>(
        &self,
        list: &'l FileList,
        mut checked: impl FnMut(u64) -> bool,
    ) -> Result<Option<Vec<&'l GameFile>>> {
        let mut found = Vec::new();
        for file in &list.files {
            let path = self.path_of(file);
            let same = match fs::File::open(&path) {
                Ok(opened) => {
                    let whole = opened.metadata().map_err(io(&path))?.len() == file.size;
                    let mut sum = Sha256::new();
                    let read = whole && {
                        let whole = read_through(opened, &path, |piece| {
                            sum.update(piece);
                            checked(piece.len() as u64)
                        })?;
                        if !whole {
                            return Ok(None);
                        }
                        true
                    };
                    read && hex(&sum.finalize()) == file.sha256
                }
                Err(e) if e.kind() == io::ErrorKind::NotFound => false,
                Err(e) => return Err(io(&path)(e)),
            };
            if !same {
                found.push(file);
            }
        }
        Ok(Some(executable_last(found.into_iter())))
    }

    /// Ends the install: the folder is a game from now on.
    pub fn finish(self) -> Result<()> {
        let marker = self.root.join(MARKER);
        match fs::remove_file(&marker) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(io(&marker)(e)),
            _ => Ok(()),
        }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn path_of(&self, file: &GameFile) -> PathBuf {
        file.path
            .split('/')
            .fold(self.root.clone(), |at, part| at.join(part))
    }
}

fn executable_last<'l>(files: impl Iterator<Item = &'l GameFile>) -> Vec<&'l GameFile> {
    let (exe, mut rest): (Vec<_>, Vec<_>) = files.partition(|f| f.path == GAME_EXE);
    rest.extend(exe);
    rest
}

fn bad(detail: impl Into<String>) -> Error {
    Error::FileList(detail.into())
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}
