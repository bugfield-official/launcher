//! Installing the game: its list of files and the folder it goes into.

use std::fs;
use std::path::{Path, PathBuf};

use launcher_core::Error;
use launcher_core::install::{
    FileList, GAME_DIR, GAME_EXE, Install, LIST_FILE, MARKER, chunk_file, place_for, under_way,
};
use launcher_core::testing::game_chunks;

const BUILD: &str = "2026-10-24-12-00-58";

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join("install")
        .join(name);
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// The list of `files` in chunks of 10 bytes.
fn text(files: &[(&str, &[u8])]) -> String {
    let files: Vec<(&str, Vec<u8>)> = files.iter().map(|(p, d)| (*p, d.to_vec())).collect();
    game_chunks(BUILD, &files, 10).0
}

const GAME: &[(&str, &[u8])] = &[
    (GAME_EXE, b"the game"),
    ("launcher_Data/data.unity3d", b"its data"),
    ("launcher_Data/a b/empty.txt", b""),
];

fn list() -> FileList {
    FileList::parse(&text(GAME)).unwrap()
}

fn paths(files: &[&launcher_core::install::GameFile]) -> Vec<String> {
    files.iter().map(|f| f.path().to_owned()).collect()
}

fn put(install: &Install, path: &str, data: &[u8]) {
    let place = install.root().join(path);
    fs::create_dir_all(place.parent().unwrap()).unwrap();
    fs::write(place, data).unwrap();
}

// The list.

#[test]
fn a_list_names_the_build_and_every_file() {
    let list = list();
    assert_eq!(list.build(), BUILD);
    assert_eq!(list.files().len(), 3);
    assert_eq!(list.size(), 16);
    assert_eq!((list.chunk_size(), list.chunks().len()), (10, 2));
    assert_eq!(LIST_FILE, "files.txt");
    assert_eq!(chunk_file("ab12"), "ab12.chunk");
}

#[test]
fn a_damaged_list_is_refused() {
    let whole = text(GAME);
    let lines: Vec<&str> = whole.lines().collect();
    let without = |n: usize| [&lines[..n], &lines[n + 1..]].concat().join("\n");
    let end = lines.len() - 1;
    let sum = &lines[1][..64];
    for (why, text) in [
        ("empty", String::new()),
        ("no end", without(end)),
        ("cut in a line", whole[..whole.len() - 40].into()),
        ("count of files", whole.replace("end 3 2", "end 4 2")),
        ("count of chunks", whole.replace("end 3 2", "end 3 3")),
        ("no count of chunks", whole.replace("end 3 2", "end 3")),
        ("more after the end", format!("{whole}{}\n", lines[1])),
        ("a file after the chunks", {
            let mut moved = lines.clone();
            moved.swap(3, 4);
            moved.join("\n")
        }),
        (
            "a chunk missing",
            without(end - 1).replace("end 3 2", "end 3 1"),
        ),
        (
            "a chunk too many",
            whole.replace("end 3 2", &format!("chunk {sum}\nend 3 3")),
        ),
        ("another format", whole.replace("game 2", "game 1")),
        (
            "no chunk size",
            whole.replace(&format!("{BUILD} 10"), BUILD),
        ),
        (
            "chunks of nothing",
            whole.replace(&format!("{BUILD} 10"), &format!("{BUILD} 0")),
        ),
        (
            "chunks too large",
            whole.replace(&format!("{BUILD} 10"), &format!("{BUILD} 536870913")),
        ),
        ("build", whole.replace(BUILD, "../up")),
        ("short checksum", whole.replacen(&sum[..8], "", 1)),
        (
            "checksum in capitals",
            whole.replacen(sum, &sum.to_uppercase(), 1),
        ),
        ("chunk's checksum", whole.replace("chunk ", "chunk x")),
        (
            "more bytes than can be counted",
            whole.replacen(" 8 ", &format!(" {} ", u64::MAX), 1),
        ),
    ] {
        assert_ne!(text, whole, "{why}");
        let refused = FileList::parse(&text);
        assert!(matches!(refused, Err(Error::FileList(_))), "{why}");
    }
}

#[test]
fn a_list_stays_in_the_game_folder() {
    let long = "x".repeat(201);
    for path in [
        "../outside",
        "a/../../outside",
        "/etc/passwd",
        "C:/Windows/x",
        "a\\b",
        "a//b",
        "./a",
        "a/",
        "con",
        "a/NUL.txt",
        "com1.dll",
        "name.",
        "name ",
        "a?b",
        "a\tb",
        &long,
        MARKER,
        ".bugfield-lock",
        "data.bugfield-part",
        ".bugfield-chunks/x",
    ] {
        let files = [GAME[0], (path, b"x" as &[u8])];
        assert!(FileList::parse(&text(&files)).is_err(), "{path:?}");
    }
    let fine = "x".repeat(200);
    for path in ["a/b c/d.e.f", "console.txt", "游戏/文件.txt", "..a", &fine] {
        let files = [GAME[0], (path, b"x" as &[u8])];
        assert!(FileList::parse(&text(&files)).is_ok(), "{path:?}");
    }
}

#[test]
fn a_list_needs_the_executable_and_each_file_once() {
    assert!(FileList::parse(&text(&GAME[1..])).is_err());
    let twice = [GAME[0], ("Data/x", b"1" as &[u8]), ("data/X", b"2")];
    assert!(
        FileList::parse(&text(&twice)).is_err(),
        "one file to Windows"
    );
}

// Where the game goes.

#[test]
fn the_game_goes_into_an_empty_folder_itself() {
    let dir = scratch("place-empty");
    assert_eq!(place_for(&dir).unwrap(), dir);
    let new = dir.join("new");
    assert_eq!(
        place_for(&new).unwrap(),
        new,
        "made when the install begins"
    );
}

#[test]
fn beside_other_files_the_game_gets_a_folder_of_its_own() {
    let dir = scratch("place-used");
    fs::write(dir.join("photo.jpg"), "x").unwrap();
    let own = dir.join(GAME_DIR);
    assert_eq!(place_for(&dir).unwrap(), own);
    fs::create_dir(&own).unwrap();
    assert_eq!(place_for(&dir).unwrap(), own, "empty");
    fs::write(own.join("save.dat"), "x").unwrap();
    assert!(matches!(place_for(&dir), Err(Error::FolderInUse(f)) if f == own));
}

#[test]
fn an_install_under_way_is_gone_on_with() {
    let dir = scratch("place-resume");
    assert_eq!(under_way(&dir), None);
    let install = Install::begin(&dir, BUILD).unwrap();
    put(&install, "launcher_Data/data.unity3d", b"its data");
    assert_eq!(place_for(&dir).unwrap(), dir);
    assert_eq!(under_way(&dir).as_deref(), Some(BUILD));
    // Chosen again by the folder around it.
    let around = scratch("place-resume-around");
    fs::write(around.join("other"), "x").unwrap();
    Install::begin(&around.join(GAME_DIR), BUILD).unwrap();
    assert_eq!(place_for(&around).unwrap(), around.join(GAME_DIR));
    fs::write(dir.join(MARKER), "../up").unwrap();
    assert_eq!(under_way(&dir), None, "a marker that names no build");
}

// What is missing, and what is damaged.

#[test]
fn missing_files_are_listed_with_the_executable_last() {
    let dir = scratch("missing");
    let (list, install) = (list(), Install::begin(&dir, BUILD).unwrap());
    let all = install.missing(&list);
    assert_eq!(all.last().unwrap().path(), GAME_EXE);
    assert_eq!(all.len(), 3);
    put(&install, "launcher_Data/data.unity3d", b"its data");
    let left = ["launcher_Data/a b/empty.txt", GAME_EXE];
    assert_eq!(paths(&install.missing(&list)), left);
    fs::write(dir.join(GAME_EXE), "shorter").unwrap();
    assert_eq!(paths(&install.missing(&list)), left, "another size");
}

#[test]
fn a_check_reads_every_byte() {
    let dir = scratch("damaged");
    let (list, install) = (list(), Install::begin(&dir, BUILD).unwrap());
    for (path, data) in GAME {
        put(&install, path, data);
    }
    let mut read = 0;
    let found = install.damaged(&list, |n| {
        read += n;
        true
    });
    assert_eq!(found.unwrap(), Some(vec![]));
    assert_eq!(read, list.size());
    // The same size, other bytes: only the check finds it.
    fs::write(dir.join(GAME_EXE), "THE GAME").unwrap();
    fs::remove_file(dir.join("launcher_Data/a b/empty.txt")).unwrap();
    let found = install.damaged(&list, |_| true).unwrap().unwrap();
    assert_eq!(paths(&found), ["launcher_Data/a b/empty.txt", GAME_EXE]);
    assert_eq!(install.missing(&list).len(), 1);
    assert_eq!(install.damaged(&list, |_| false).unwrap(), None, "stopped");
}

// The end.

#[test]
fn an_ended_install_is_a_game() {
    let dir = scratch("finish");
    let install = Install::begin(&dir, BUILD).unwrap();
    install.finish().unwrap();
    assert!(!dir.join(MARKER).exists());
    Install::of(&dir).finish().unwrap(); // already ended
}
