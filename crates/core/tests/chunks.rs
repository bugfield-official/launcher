//! Putting the game's files together from chunks.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use launcher_core::chunks::{CHUNKS, Gathering, covering};
use launcher_core::install::{FileList, GAME_EXE, GameFile, Install, PART};
use launcher_core::receive::Receiving;
use launcher_core::testing::game_chunks;
use launcher_core::{Error, Result};

const BUILD: &str = "2026-10-24-12-00-58";

/// In chunks of 10: `a` fills the first but for 2 bytes, `b` runs over three more, `c` and the
/// executable share the last.
const GAME: &[(&str, &str)] = &[
    ("a", "aaaaaaaa"),
    ("data/empty", ""),
    ("data/b", "bbBBBBBBBBBBbbbbbbbbbbbb"),
    ("c", "cc"),
    (GAME_EXE, "game"),
];

struct Build {
    list: FileList,
    chunks: Vec<Vec<u8>>,
    root: PathBuf,
}

fn build(name: &str) -> Build {
    let root = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("chunks")
        .join(name);
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    let files: Vec<(&str, Vec<u8>)> = (GAME.iter())
        .map(|(path, data)| (*path, data.as_bytes().to_vec()))
        .collect();
    let (text, chunks) = game_chunks(BUILD, &files, 10);
    Build {
        list: FileList::parse(&text).unwrap(),
        chunks: chunks.into_iter().map(|(_, data)| data).collect(),
        root,
    }
}

impl Build {
    fn file(&self, path: &str) -> &GameFile {
        let found = self.list.files().iter().find(|f| f.path() == path);
        found.unwrap()
    }

    fn gather(&self, paths: &[&str]) -> Gathering<'_> {
        let files: Vec<&GameFile> = paths.iter().map(|p| self.file(p)).collect();
        Install::of(&self.root).gather(&self.list, &files).unwrap()
    }

    fn gather_all(&self) -> Gathering<'_> {
        self.gather(&GAME.map_paths())
    }

    /// Downloads one stretch, and says it came.
    fn bring(&self, gathering: &Gathering, number: usize) -> Result<()> {
        self.download(gathering, number)?;
        gathering.came(number)
    }

    fn download(&self, gathering: &Gathering, number: usize) -> Result<()> {
        let stretch = gathering.stretch(number);
        let from = stretch.from() as usize;
        let bytes = &self.chunks[stretch.chunk()][from..from + stretch.size() as usize];
        let mut incoming = gathering.receive(number)?;
        let kept = incoming.received() as usize;
        incoming.write_all(&bytes[kept..]).unwrap();
        incoming.finish()
    }

    fn holds(&self, path: &str) -> bool {
        let want = GAME.iter().find(|(p, _)| *p == path).unwrap().1;
        fs::read(self.root.join(path)).is_ok_and(|data| data == want.as_bytes())
    }

    /// The names in the folder of chunks.
    fn waiting(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(self.root.join(CHUNKS)) else {
            return Vec::new();
        };
        let name = |e: std::io::Result<fs::DirEntry>| e.unwrap().file_name();
        let mut names: Vec<String> = entries.map(|e| name(e).into_string().unwrap()).collect();
        names.sort();
        names
    }
}

trait Paths {
    fn map_paths(&self) -> Vec<&'static str>;
}

impl Paths for [(&'static str, &'static str)] {
    fn map_paths(&self) -> Vec<&'static str> {
        self.iter().map(|(path, _)| *path).collect()
    }
}

/// `(chunk, first byte, bytes)` of each stretch.
fn stretches(b: &Build, paths: &[&str]) -> Vec<(usize, u64, u64)> {
    let files: Vec<&GameFile> = paths.iter().map(|p| b.file(p)).collect();
    (covering(&b.list, &files).iter())
        .map(|s| (s.chunk(), s.from(), s.size()))
        .collect()
}

#[test]
fn each_chunk_is_asked_for_once_and_only_where_it_is_needed() {
    let b = build("covering");
    let whole = [(0, 0, 10), (1, 0, 10), (2, 0, 10), (3, 0, 8)];
    assert_eq!(stretches(&b, &GAME.map_paths()), whole);
    assert_eq!(stretches(&b, &["a"]), [(0, 0, 8)]);
    assert_eq!(
        stretches(&b, &["data/b"]),
        [(0, 8, 2), (1, 0, 10), (2, 0, 10), (3, 0, 2)]
    );
    assert_eq!(stretches(&b, &[GAME_EXE]), [(3, 4, 4)]);
    // What lies between two files comes along.
    assert_eq!(stretches(&b, &["data/b", GAME_EXE])[3], (3, 0, 8));
    assert_eq!(stretches(&b, &["data/empty"]), []);
    assert_eq!(stretches(&b, &[]), []);
}

#[test]
fn files_take_their_place_as_their_last_chunk_comes() {
    let b = build("order");
    let gathering = b.gather_all();
    assert!(b.holds("data/empty"), "it needs no chunk");
    assert_eq!(
        (gathering.to_come(), gathering.here()),
        (vec![0, 1, 2, 3], vec![])
    );
    assert_eq!(gathering.size_to_come(), 38);
    b.bring(&gathering, 3).unwrap();
    assert!(b.holds("c") && !b.holds("a"));
    b.bring(&gathering, 0).unwrap();
    b.bring(&gathering, 2).unwrap();
    assert!(b.holds("a") && !b.root.join("data/b").exists());
    b.bring(&gathering, 1).unwrap();
    assert!(b.holds("data/b"));
    assert!(gathering.left().is_empty());
    // Every chunk is used up; the executable waits for the end.
    assert_eq!(b.waiting(), [GAME_EXE]);
    assert!(!b.root.join(GAME_EXE).exists());
    gathering.finish().unwrap();
    assert!(b.holds(GAME_EXE));
    assert!(!b.root.join(CHUNKS).exists());
}

#[test]
fn a_chunk_goes_once_every_file_in_it_is_in_its_place() {
    let b = build("used");
    let gathering = b.gather_all();
    b.bring(&gathering, 0).unwrap();
    assert_eq!(b.waiting().len(), 1, "the next file still needs its end");
    let gathering = b.gather(&["a"]);
    b.bring(&gathering, 0).unwrap();
    assert!(b.holds("a"));
}

#[test]
fn several_workers_put_the_game_together() {
    let b = build("workers");
    let gathering = b.gather_all();
    std::thread::scope(|scope| {
        for number in gathering.to_come() {
            let (b, gathering) = (&b, &gathering);
            scope.spawn(move || b.bring(gathering, number).unwrap());
        }
    });
    gathering.finish().unwrap();
    assert!(GAME.iter().all(|(path, _)| b.holds(path)));
}

#[test]
fn whole_chunks_and_parts_are_gone_on_from() {
    let b = build("resume");
    let install = Install::of(&b.root);
    let all: Vec<&GameFile> = b.list.files().iter().collect();
    assert_eq!(install.kept(&b.list, &all).unwrap(), 0);
    let gathering = b.gather_all();
    b.bring(&gathering, 1).unwrap();
    let mut part = gathering.receive(2).unwrap();
    assert_eq!((part.received(), part.wanted()), (0, 10));
    part.write_all(&b.chunks[2][..4]).unwrap();
    part.keep();
    gathering.receive(0).unwrap().keep();
    drop(gathering);
    assert_eq!(b.waiting().len(), 2, "a part holding nothing goes");
    assert_eq!(install.kept(&b.list, &all).unwrap(), 14);
    assert_eq!(
        install.kept(&b.list, &[b.file("a")]).unwrap(),
        0,
        "another chunk's"
    );

    let gathering = b.gather_all();
    assert_eq!(
        (gathering.here(), gathering.to_come()),
        (vec![1], vec![0, 2, 3])
    );
    assert_eq!(gathering.size_to_come(), 28);
    gathering.came(1).unwrap();
    assert_eq!(gathering.receive(2).unwrap().received(), 4);
    for number in gathering.to_come() {
        b.bring(&gathering, number).unwrap();
    }
    gathering.finish().unwrap();
    assert!(GAME.iter().all(|(path, _)| b.holds(path)));
}

#[test]
fn an_executable_put_together_before_is_kept_unless_damaged() {
    let b = build("ready");
    let gathering = b.gather(&[GAME_EXE]);
    b.bring(&gathering, 0).unwrap();
    drop(gathering);
    let gathering = b.gather(&[GAME_EXE]);
    assert!(gathering.to_come().is_empty() && gathering.left().is_empty());
    drop(gathering);
    fs::write(b.root.join(CHUNKS).join(GAME_EXE), "GAME").unwrap();
    let gathering = b.gather(&[GAME_EXE]);
    assert_eq!(gathering.to_come().len(), 1);
    b.bring(&gathering, 0).unwrap();
    gathering.finish().unwrap();
    assert!(b.holds(GAME_EXE));
}

#[test]
fn a_larger_stretch_from_before_serves_a_smaller_one() {
    let b = build("larger");
    let gathering = b.gather_all();
    b.download(&gathering, 3).unwrap();
    drop(gathering);
    let gathering = b.gather(&[GAME_EXE]);
    assert_eq!(gathering.here(), [0]);
    gathering.came(0).unwrap();
    gathering.finish().unwrap();
    assert!(b.holds(GAME_EXE));
    // A smaller one does not serve a larger.
    let gathering = b.gather(&["c"]);
    b.download(&gathering, 0).unwrap();
    drop(gathering);
    assert_eq!(b.gather(&["c", GAME_EXE]).to_come(), [0]);
}

#[test]
fn a_wrong_chunk_is_thrown_away() {
    let b = build("wrong-chunk");
    let gathering = b.gather_all();
    for bytes in [b"0123456789" as &[u8], b"short"] {
        let mut incoming = gathering.receive(1).unwrap();
        incoming.write_all(bytes).unwrap();
        assert!(matches!(incoming.finish(), Err(Error::FileMismatch(_))));
        assert!(b.waiting().is_empty());
    }
    let mut incoming = gathering.receive(1).unwrap();
    assert!(incoming.write_all(b"longer than it").is_err());
    incoming.restart().unwrap();
    assert_eq!(incoming.received(), 0);
    incoming.abandon();
    assert!(b.waiting().is_empty());
    assert!(!gathering.drop_wrong(), "no file was put together wrong");
}

#[test]
fn a_part_longer_than_its_chunk_starts_over() {
    let b = build("long-part");
    let gathering = b.gather_all();
    let mut part = gathering.receive(1).unwrap();
    part.write_all(b"0123").unwrap();
    part.keep();
    let name = b.waiting().remove(0);
    assert!(name.ends_with(PART));
    fs::write(b.root.join(CHUNKS).join(name), "much longer than the chunk").unwrap();
    assert_eq!(gathering.receive(1).unwrap().received(), 0);
}

#[test]
fn a_file_with_wrong_bytes_never_takes_its_place_and_is_asked_for_again() {
    let b = build("wrong-file");
    fs::write(b.root.join("c"), "??").unwrap();
    let gathering = b.gather(&["a", "c"]);
    b.bring(&gathering, 0).unwrap();
    // A stretch that is no whole chunk has no checksum of its own.
    let mut incoming = gathering.receive(1).unwrap();
    incoming.write_all(b"CC").unwrap();
    incoming.finish().unwrap();
    assert!(matches!(gathering.came(1), Err(Error::FileMismatch(f)) if f == "c"));
    assert_eq!(fs::read(b.root.join("c")).unwrap(), b"??", "left as it was");
    assert!(gathering.drop_wrong());
    assert!(b.waiting().is_empty());
    let left = gathering.left();
    assert_eq!(left, [b.file("c")]);
    let again = Install::of(&b.root).gather(&b.list, &left).unwrap();
    assert_eq!(again.to_come(), [0]);
    b.bring(&again, 0).unwrap();
    again.finish().unwrap();
    assert!(b.holds("c"));
}

#[test]
fn other_things_in_the_folder_are_not_taken_for_chunks() {
    let b = build("others");
    let folder = b.root.join(CHUNKS);
    fs::create_dir_all(&folder).unwrap();
    let sum = &b.list.chunks()[1];
    for (name, data) in [
        ("notes.txt".to_owned(), "x"),
        (format!("{sum}-0-10"), "too short"),
        (format!("{sum}-0"), "0123456789"),
        (format!("{sum}-0-10-1"), "0123456789"),
        (format!("{}-0-10", &sum[1..]), "0123456789"),
        (format!("{sum}-0-18446744073709551616"), "0123456789"),
    ] {
        fs::write(folder.join(name), data).unwrap();
    }
    assert!(b.gather_all().here().is_empty());
}
