//! Game files on their way in chunks. The update host holds the game's files end to end as one
//! stream, cut into chunks of one size ([`FileList`]); the launcher asks once for each chunk it
//! needs, for the stretch that covers the files it lacks, and puts every file together as soon as
//! the last of its stretches is here.
//!
//! Stretches wait in [`CHUNKS`] inside the game folder and go when every file in them is in its
//! place, so few are there at a time. The game's executable waits there whole until
//! [`Gathering::finish`].

use std::collections::{BTreeMap, HashSet};
use std::fs;
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use sha2::{Digest, Sha256};

use crate::error::{Error, Result, io};
use crate::install::{FileList, GAME_EXE, GameFile, Install, PART, hex};
use crate::receive::{Receiving, read_through};

/// The folder in the game folder that holds what came of the chunks.
pub const CHUNKS: &str = ".bugfield-chunks";

/// The bytes `from..to` of one chunk.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Stretch {
    chunk: usize,
    from: u64,
    to: u64,
}

impl Stretch {
    /// The chunk's place in its list.
    pub fn chunk(&self) -> usize {
        self.chunk
    }

    /// Where in the chunk it starts.
    pub fn from(&self) -> u64 {
        self.from
    }

    pub fn size(&self) -> u64 {
        self.to - self.from
    }
}

/// The stretches that cover `files`, one for each chunk with any of their bytes, in order.
pub fn covering(list: &FileList, files: &[&GameFile]) -> Vec<Stretch> {
    let mut spans: BTreeMap<usize, (u64, u64)> = BTreeMap::new();
    for file in files {
        for piece in pieces(list, file) {
            let span = spans.entry(piece.chunk).or_insert((piece.from, piece.to));
            *span = (span.0.min(piece.from), span.1.max(piece.to));
        }
    }
    (spans.into_iter())
        .map(|(chunk, (from, to))| Stretch { chunk, from, to })
        .collect()
}

/// Where `file` lies: its bytes in each chunk it crosses, in order.
fn pieces(list: &FileList, file: &GameFile) -> Vec<Stretch> {
    let (size, end) = (list.chunk_size(), file.start() + file.size());
    let mut at = file.start();
    let mut found = Vec::new();
    while at < end {
        let chunk = at / size;
        let stop = end.min((chunk + 1) * size);
        found.push(Stretch {
            chunk: chunk as usize,
            from: at - chunk * size,
            to: stop - chunk * size,
        });
        at = stop;
    }
    found
}

/// Files being put together from stretches of chunks, by several workers at once.
pub struct Gathering<'l> {
    install: Install,
    list: &'l FileList,
    files: Vec<Wanted<'l>>,
    stretches: Vec<Needed>,
    /// The files whose bytes were wrong.
    wrong: Mutex<Vec<usize>>,
}

struct Wanted<'l> {
    file: &'l GameFile,
    /// Its stretches, by place in [`Gathering::stretches`].
    stretches: Vec<usize>,
    /// How many of them are still to come.
    waiting: AtomicUsize,
    done: AtomicBool,
}

struct Needed {
    stretch: Stretch,
    /// Where its bytes are, or will be, and the byte of the chunk they start at.
    path: PathBuf,
    starts: u64,
    held: bool,
    /// The files with bytes in it, by place in [`Gathering::files`].
    files: Vec<usize>,
    /// How many of them are not in their place yet.
    users: AtomicUsize,
}

impl Install {
    /// Begins putting `files` of `list` together, with what an earlier download left. Those that
    /// need no more bytes are put in their place at once.
    pub fn gather<'l>(&self, list: &'l FileList, files: &[&'l GameFile]) -> Result<Gathering<'l>> {
        let folder = self.root().join(CHUNKS);
        fs::create_dir_all(&folder).map_err(io(&folder))?;
        let files: Vec<&GameFile> = (files.iter().copied())
            .filter(|f| f.path() != GAME_EXE || !is_whole(&folder.join(GAME_EXE), f))
            .collect();
        let here = held(&folder)?;
        let mut stretches: Vec<Needed> = covering(list, &files)
            .into_iter()
            .map(|stretch| {
                let sum = list.chunks()[stretch.chunk].as_str();
                let covers = |h: &&Held| {
                    h.sum == sum && h.from <= stretch.from && stretch.to <= h.from + h.size
                };
                let found = here.iter().find(covers);
                Needed {
                    path: found.map_or_else(
                        || folder.join(format!("{sum}-{}-{}", stretch.from, stretch.to)),
                        |h| h.path.clone(),
                    ),
                    starts: found.map_or(stretch.from, |h| h.from),
                    held: found.is_some(),
                    files: Vec::new(),
                    users: AtomicUsize::new(0),
                    stretch,
                }
            })
            .collect();
        let files: Vec<Wanted> = (files.into_iter().enumerate())
            .map(|(number, file)| {
                let own: Vec<usize> = pieces(list, file)
                    .iter()
                    .filter_map(|p| {
                        stretches
                            .binary_search_by_key(&p.chunk, |s| s.stretch.chunk)
                            .ok()
                    })
                    .collect();
                for &i in &own {
                    stretches[i].files.push(number);
                    *stretches[i].users.get_mut() += 1;
                }
                Wanted {
                    file,
                    waiting: AtomicUsize::new(own.len()),
                    stretches: own,
                    done: AtomicBool::new(false),
                }
            })
            .collect();
        let gathering = Gathering {
            install: self.clone(),
            list,
            files,
            stretches,
            wrong: Mutex::default(),
        };
        for (number, wanted) in gathering.files.iter().enumerate() {
            if wanted.stretches.is_empty() {
                gathering.put_together(number)?;
            }
        }
        Ok(gathering)
    }

    /// Bytes an earlier download left towards `files`: whole stretches and parts alike.
    pub fn kept(&self, list: &FileList, files: &[&GameFile]) -> Result<u64> {
        let folder = self.root().join(CHUNKS);
        let wanted: HashSet<&str> = (covering(list, files).iter())
            .map(|s| list.chunks()[s.chunk].as_str())
            .collect();
        let entries = match fs::read_dir(&folder) {
            Ok(entries) => entries,
            Err(e) if e.kind() == io::ErrorKind::NotFound => return Ok(0),
            Err(e) => return Err(io(&folder)(e)),
        };
        let mut kept = 0;
        for entry in entries {
            let entry = entry.map_err(io(&folder))?;
            let name = entry.file_name();
            let chunk = name.to_str().and_then(|n| n.split('-').next());
            if chunk.is_some_and(|sum| wanted.contains(sum)) {
                kept += entry.metadata().map_err(io(entry.path()))?.len();
            }
        }
        Ok(kept)
    }
}

impl<'l> Gathering<'l> {
    /// The stretches still to be downloaded, by number, in the order of the game's files.
    pub fn to_come(&self) -> Vec<usize> {
        self.numbers(false)
    }

    /// The stretches an earlier download left whole, by number: each is to be told
    /// [`Self::came`] as if it had just come.
    pub fn here(&self) -> Vec<usize> {
        self.numbers(true)
    }

    fn numbers(&self, held: bool) -> Vec<usize> {
        (self.stretches.iter().enumerate())
            .filter(|(_, s)| s.held == held)
            .map(|(number, _)| number)
            .collect()
    }

    pub fn stretch(&self, number: usize) -> &Stretch {
        &self.stretches[number].stretch
    }

    /// Bytes of the stretches still to be downloaded, their parts included.
    pub fn size_to_come(&self) -> u64 {
        (self.stretches.iter())
            .filter(|s| !s.held)
            .map(|s| s.stretch.size())
            .sum()
    }

    /// Starts writing a stretch, or goes on with what an earlier download left of it.
    pub fn receive(&self, number: usize) -> Result<IncomingStretch<'_>> {
        let Needed { stretch, path, .. } = &self.stretches[number];
        let part = part_of(path);
        let mut incoming = IncomingStretch {
            stretch,
            chunk_sum: self.is_whole_chunk(stretch).then(|| self.sum_of(stretch)),
            out: (fs::OpenOptions::new().create(true).append(true))
                .open(&part)
                .map_err(io(&part))?,
            path,
            part,
            sum: Sha256::new(),
            size: 0,
        };
        let kept = incoming.out.metadata().map_err(io(&incoming.part))?.len();
        if kept > stretch.size() {
            incoming.restart()?;
            return Ok(incoming);
        }
        let earlier = fs::File::open(&incoming.part).map_err(io(&incoming.part))?;
        read_through(earlier, &incoming.part, |piece| {
            incoming.sum.update(piece);
            true
        })?;
        incoming.size = kept;
        Ok(incoming)
    }

    /// The stretch is here: every file it completes is put together, checked, and takes its
    /// place. One whose bytes are wrong is an [`Error::FileMismatch`].
    pub fn came(&self, number: usize) -> Result<()> {
        for &file in &self.stretches[number].files {
            if self.files[file].waiting.fetch_sub(1, Ordering::AcqRel) == 1 {
                self.put_together(file)?;
            }
        }
        Ok(())
    }

    /// The files not put together yet.
    pub fn left(&self) -> Vec<&'l GameFile> {
        (self.files.iter())
            .filter(|w| !w.done.load(Ordering::Acquire))
            .map(|w| w.file)
            .collect()
    }

    /// Throws away the stretches that gave wrong files, to be downloaded again; whether there
    /// were any. Called once no worker uses them.
    pub fn drop_wrong(&self) -> bool {
        let mut wrong = self.wrong.lock().expect("no worker panics holding it");
        for &file in wrong.iter() {
            for &i in &self.files[file].stretches {
                let _ = fs::remove_file(&self.stretches[i].path);
            }
        }
        !std::mem::take(&mut *wrong).is_empty()
    }

    /// Puts the executable in its place, the last of the files, and clears up.
    pub fn finish(self) -> Result<()> {
        let folder = self.install.root().join(CHUNKS);
        let (ready, place) = (folder.join(GAME_EXE), self.install.root().join(GAME_EXE));
        if ready.exists() {
            fs::rename(&ready, &place).map_err(io(&place))?;
        }
        fs::remove_dir_all(&folder).map_err(io(&folder))
    }

    /// Whether `stretch` is all of its chunk.
    pub fn is_whole_chunk(&self, stretch: &Stretch) -> bool {
        let first = stretch.chunk as u64 * self.list.chunk_size();
        let size = self.list.chunk_size().min(self.list.size() - first);
        stretch.from == 0 && stretch.to == size
    }

    fn sum_of(&self, stretch: &Stretch) -> &str {
        &self.list.chunks()[stretch.chunk]
    }

    /// Writes a file from its stretches beside its place, checks it and moves it there (the
    /// executable: to where [`Self::finish`] takes it from).
    fn put_together(&self, number: usize) -> Result<()> {
        let Wanted {
            file, stretches, ..
        } = &self.files[number];
        let place = match file.path() {
            GAME_EXE => self.install.root().join(CHUNKS).join(GAME_EXE),
            _ => self.install.path_of(file),
        };
        if let Some(folder) = place.parent() {
            fs::create_dir_all(folder).map_err(io(folder))?;
        }
        let part = part_of(&place);
        let mut out = fs::File::create(&part).map_err(io(&part))?;
        let mut sum = Sha256::new();
        let mut size = 0;
        for (piece, &i) in pieces(self.list, file).iter().zip(stretches) {
            let Needed { path, starts, .. } = &self.stretches[i];
            let mut from = fs::File::open(path).map_err(io(path))?;
            from.seek(SeekFrom::Start(piece.from - starts))
                .map_err(io(path))?;
            let mut written = Ok(());
            read_through(from.take(piece.size()), path, |bytes| {
                sum.update(bytes);
                size += bytes.len() as u64;
                written = out.write_all(bytes);
                written.is_ok()
            })?;
            written.map_err(io(&part))?;
        }
        if size != file.size() || hex(&sum.finalize()) != file.sha256() {
            drop(out);
            let _ = fs::remove_file(&part);
            let mut wrong = self.wrong.lock().expect("no worker panics holding it");
            wrong.push(number);
            return Err(Error::FileMismatch(file.path().to_owned()));
        }
        out.sync_all().map_err(io(&part))?;
        drop(out);
        fs::rename(&part, &place).map_err(io(&place))?;
        self.files[number].done.store(true, Ordering::Release);
        for &i in stretches {
            if self.stretches[i].users.fetch_sub(1, Ordering::AcqRel) == 1 {
                let path = &self.stretches[i].path;
                fs::remove_file(path).map_err(io(path))?;
            }
        }
        Ok(())
    }
}

/// A stretch an earlier download left whole: `<chunk's sha256>-<from>-<to>`.
struct Held {
    path: PathBuf,
    sum: String,
    from: u64,
    size: u64,
}

fn held(folder: &Path) -> Result<Vec<Held>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder).map_err(io(folder))? {
        let entry = entry.map_err(io(folder))?;
        let name = entry.file_name();
        let Some((sum, from, to)) = name.to_str().and_then(read_name) else {
            continue;
        };
        let size = entry.metadata().map_err(io(entry.path()))?.len();
        if from.checked_add(size) == Some(to) {
            found.push(Held {
                path: entry.path(),
                sum: sum.to_owned(),
                from,
                size,
            });
        }
    }
    Ok(found)
}

fn read_name(name: &str) -> Option<(&str, u64, u64)> {
    let mut parts = name.split('-');
    let (sum, from, to) = (parts.next()?, parts.next()?, parts.next()?);
    let whole = parts.next().is_none();
    (whole && sum.len() == 64).then_some((sum, from.parse().ok()?, to.parse().ok()?))
}

fn is_whole(path: &Path, file: &GameFile) -> bool {
    let Ok(opened) = fs::File::open(path) else {
        return false;
    };
    let mut sum = Sha256::new();
    let read = read_through(opened, path, |piece| {
        sum.update(piece);
        true
    });
    read.is_ok() && hex(&sum.finalize()) == file.sha256()
}

fn part_of(path: &Path) -> PathBuf {
    let mut part = path.as_os_str().to_owned();
    part.push(PART);
    part.into()
}

/// A stretch of a chunk on its way. A whole chunk is checked when it is here; the files in any
/// other stretch are checked as they are put together.
pub struct IncomingStretch<'g> {
    stretch: &'g Stretch,
    /// The chunk's checksum, when the stretch is the whole chunk.
    chunk_sum: Option<&'g str>,
    path: &'g Path,
    part: PathBuf,
    out: fs::File,
    sum: Sha256,
    size: u64,
}

impl Write for IncomingStretch<'_> {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        if self.size + buf.len() as u64 > self.stretch.size() {
            return Err(io::Error::other("longer than the list says"));
        }
        let n = self.out.write(buf)?;
        self.sum.update(&buf[..n]);
        self.size += n as u64;
        Ok(n)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.out.flush()
    }
}

impl Receiving for IncomingStretch<'_> {
    fn wanted(&self) -> u64 {
        self.stretch.size()
    }

    fn received(&self) -> u64 {
        self.size
    }

    fn restart(&mut self) -> Result<()> {
        self.out.set_len(0).map_err(io(&self.part))?;
        self.sum = Sha256::new();
        self.size = 0;
        Ok(())
    }

    fn keep(self) {
        if self.size == 0 {
            return self.abandon();
        }
        let _ = self.out.sync_all();
    }

    fn abandon(self) {
        drop(self.out);
        let _ = fs::remove_file(&self.part);
    }

    fn finish(self) -> Result<()> {
        drop(self.out);
        let found = hex(&self.sum.finalize());
        if self.size != self.stretch.size() || self.chunk_sum.is_some_and(|sum| sum != found) {
            let _ = fs::remove_file(&self.part);
            return Err(Error::FileMismatch(format!("chunk {}", self.stretch.chunk)));
        }
        fs::rename(&self.part, self.path).map_err(io(self.path))
    }
}
