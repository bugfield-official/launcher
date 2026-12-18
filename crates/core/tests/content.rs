//! The game's content: reading its manifest, which bundles it lacks, and filling its cache.

mod common;

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use common::scratch;
use launcher_core::Error;
use launcher_core::content::{Content, Manifest, VERSION_FILE, cache_info};
use launcher_core::receive::Receiving;
use launcher_core::testing::{TestBundle, content_manifest, ship_content};

const SHIPPED: &str = "2026-10-24-12-00-58";
const NEWER: &str = "2026-11-25-12-00-00";
const CACHE: &str = "launcher_Data/yoo/DefaultPackage/CacheFiles";
const MANIFESTS: &str = "launcher_Data/yoo/DefaultPackage/ManifestFiles";

fn bundles() -> Vec<TestBundle> {
    vec![
        TestBundle::new("ui.bundle", b"the UI bundle".to_vec()),
        TestBundle::new("codepatch.bundle", b"the code patch".to_vec()),
        TestBundle::new("map.bundle", vec![7u8; 70_000]),
    ]
}

fn names(list: &[&launcher_core::content::Bundle]) -> Vec<String> {
    list.iter().map(|b| b.name.clone()).collect()
}

fn entry(root: &Path, b: &TestBundle) -> PathBuf {
    let hash = b.record().hash;
    root.join(CACHE).join(&hash[..2]).join(hash)
}

/// Puts `b` in the game's cache as the game itself would.
fn cache(root: &Path, b: &TestBundle) {
    let dir = entry(root, b);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("__data"), &b.data).unwrap();
    fs::write(dir.join("__info"), cache_info(&b.record())).unwrap();
}

// Reading a manifest.

#[test]
fn a_manifest_reads_to_its_last_byte_with_every_bundle_record() {
    let all = bundles();
    let manifest = Manifest::parse(&content_manifest(NEWER, &all)).unwrap();
    assert_eq!(manifest.version, NEWER);
    let want: Vec<_> = all.iter().map(TestBundle::record).collect();
    assert_eq!(manifest.bundles, want);
    // An empty content is a manifest too.
    let empty = Manifest::parse(&content_manifest(NEWER, &[])).unwrap();
    assert!(empty.bundles.is_empty());
}

#[test]
fn the_cache_info_is_the_crc_text_and_the_size() {
    let b = TestBundle::new("x.bundle", b"abc".to_vec());
    let record = b.record();
    // CRC-32 of "abc" is 0x352441c2; the game writes its little-endian bytes.
    assert_eq!(record.crc, "c2412435");
    assert_eq!(
        cache_info(&record),
        [&[8u8, 0][..], b"c2412435", &3u64.to_le_bytes()].concat()
    );
}

#[test]
fn a_manifest_that_is_not_one_is_refused() {
    let good = content_manifest(NEWER, &bundles());
    let refused = |bytes: &[u8]| matches!(Manifest::parse(bytes), Err(Error::Manifest(_)));
    assert!(refused(b""));
    assert!(refused(b"PK\x03\x04 a zip"));
    // Cut anywhere, it ends early.
    for cut in [3, 8, 40, good.len() / 2, good.len() - 1] {
        assert!(refused(&good[..cut]), "cut at {cut}");
    }
    // Bytes after the last bundle.
    assert!(refused(&[&good[..], b"x"].concat()));
    // Another format, another package.
    let swap = |from: &str, to: &str| {
        let text = good.clone();
        let at = text
            .windows(from.len())
            .position(|w| w == from.as_bytes())
            .unwrap();
        let mut out = text[..at].to_vec();
        out.extend_from_slice(to.as_bytes());
        out.extend_from_slice(&text[at + from.len()..]);
        out
    };
    assert!(refused(&swap("2.0.0", "3.0.0")));
    assert!(refused(&swap("DefaultPackage", "OtherPackage__")));
}

#[test]
fn hashes_and_versions_that_would_name_other_files_are_refused() {
    let one = [TestBundle::new("ui.bundle", b"x".to_vec())];
    for version in ["../../x", "a/b", "", "2026 11", &"9".repeat(65)] {
        assert!(
            matches!(
                Manifest::parse(&content_manifest(version, &one)),
                Err(Error::Manifest(_))
            ),
            "{version:?}"
        );
    }
    // A record whose hash is not 32 lowercase hex digits (here, its letters capitalised).
    let good = content_manifest(NEWER, &one);
    let hash = one[0].record().hash;
    let at = good.windows(32).position(|w| w == hash.as_bytes()).unwrap();
    let mut upper = good.clone();
    upper[at..at + 32].copy_from_slice(hash.to_uppercase().as_bytes());
    if upper != good {
        assert!(matches!(Manifest::parse(&upper), Err(Error::Manifest(_))));
    }
    let mut dots = good;
    dots[at..at + 6].copy_from_slice(b"../../");
    assert!(matches!(Manifest::parse(&dots), Err(Error::Manifest(_))));
}

#[test]
fn file_names_and_the_hash_file() {
    assert_eq!(
        Manifest::file_name(NEWER),
        "PackageManifest_DefaultPackage_2026-11-25-12-00-00.bytes"
    );
    assert_eq!(
        Manifest::hash_file_name(NEWER),
        "PackageManifest_DefaultPackage_2026-11-25-12-00-00.hash"
    );
    // md5("abc")
    assert_eq!(
        Manifest::hash_of(b"abc"),
        "900150983cd24fb0d6963f7d28e17f72"
    );
}

// The game's content version.

#[test]
fn the_version_is_the_cached_one_else_the_shipped_one() {
    let root = scratch("content-version");
    let content = Content::of(&root);
    assert_eq!(content.version().unwrap(), None);
    ship_content(&root, SHIPPED, &[]).unwrap();
    assert_eq!(content.version().unwrap().as_deref(), Some(SHIPPED));
    fs::create_dir_all(root.join(MANIFESTS)).unwrap();
    fs::write(
        root.join(MANIFESTS).join(VERSION_FILE),
        format!("{NEWER}\n"),
    )
    .unwrap();
    assert_eq!(content.version().unwrap().as_deref(), Some(NEWER));
    fs::write(root.join(MANIFESTS).join(VERSION_FILE), "../x").unwrap();
    assert!(matches!(content.version(), Err(Error::Manifest(_))));
}

// Which bundles the game lacks.

#[test]
fn shipped_and_cached_bundles_are_not_missing() {
    let root = scratch("content-missing");
    let [ui, patch, map] = <[TestBundle; 3]>::try_from(bundles()).ok().unwrap();
    ship_content(&root, SHIPPED, std::slice::from_ref(&ui)).unwrap();
    cache(&root, &patch);
    let manifest = Manifest::parse(&content_manifest(
        NEWER,
        &[
            TestBundle::new(ui.name, ui.data.clone()),
            TestBundle::new(patch.name, patch.data.clone()),
            TestBundle::new(map.name, map.data.clone()),
        ],
    ))
    .unwrap();
    let content = Content::of(&root);
    assert_eq!(names(&content.missing(&manifest)), ["map.bundle"]);
}

/// Spoils a cache entry, given its folder.
type Spoil = fn(&Path);

#[test]
fn a_cache_entry_that_does_not_match_its_record_is_missing() {
    let b = TestBundle::new("p.bundle", b"the code patch".to_vec());
    let manifest = Manifest::parse(&content_manifest(NEWER, std::slice::from_ref(&b))).unwrap();
    let cases: [(&str, Spoil); 4] = [
        ("data shorter", |dir| {
            fs::write(dir.join("__data"), b"short").unwrap()
        }),
        ("no info", |dir| {
            fs::remove_file(dir.join("__info")).unwrap()
        }),
        ("info of another file", |dir| {
            let other = TestBundle::new("o", b"another file!!".to_vec()).record();
            fs::write(dir.join("__info"), cache_info(&other)).unwrap()
        }),
        ("data is a folder", |dir| {
            fs::remove_file(dir.join("__data")).unwrap();
            fs::create_dir(dir.join("__data")).unwrap();
        }),
    ];
    for (i, (what, spoil)) in cases.into_iter().enumerate() {
        let root = scratch(&format!("content-spoilt-{i}"));
        cache(&root, &b);
        assert!(Content::of(&root).missing(&manifest).is_empty(), "{what}");
        spoil(&entry(&root, &b));
        assert_eq!(
            names(&Content::of(&root).missing(&manifest)),
            ["p.bundle"],
            "{what}"
        );
    }
    // A shipped file of another size is not the one listed.
    let root = scratch("content-shipped-other-size");
    ship_content(&root, SHIPPED, std::slice::from_ref(&b)).unwrap();
    let shipped = root
        .join("launcher_Data/StreamingAssets/yoo/DefaultPackage")
        .join(format!("{}.bundle", b.record().hash));
    fs::write(shipped, b"cut").unwrap();
    assert_eq!(names(&Content::of(&root).missing(&manifest)), ["p.bundle"]);
}

#[test]
fn a_bundle_listed_twice_is_missing_once() {
    let b = TestBundle::new("a.bundle", b"same bytes".to_vec());
    let twin = TestBundle::new("b.bundle", b"same bytes".to_vec());
    let manifest = Manifest::parse(&content_manifest(NEWER, &[b, twin])).unwrap();
    assert_eq!(
        Content::of(scratch("content-twice"))
            .missing(&manifest)
            .len(),
        1
    );
}

// Filling the cache.

fn receive(root: &Path, b: &TestBundle, bytes: &[u8]) -> launcher_core::Result<()> {
    let record = b.record();
    let mut incoming = Content::of(root).receive(&record)?;
    for chunk in bytes.chunks(4096) {
        incoming
            .write_all(chunk)
            .map_err(|e| Error::Verify(e.to_string()))?;
    }
    incoming.finish()
}

#[test]
fn a_whole_bundle_becomes_the_cache_entry_the_game_reads() {
    let root = scratch("content-receive");
    let all = bundles();
    let manifest = Manifest::parse(&content_manifest(NEWER, &all)).unwrap();
    for b in &all {
        receive(&root, b, &b.data).unwrap();
        let dir = entry(&root, b);
        assert_eq!(fs::read(dir.join("__data")).unwrap(), b.data);
        assert_eq!(
            fs::read(dir.join("__info")).unwrap(),
            cache_info(&b.record())
        );
        assert!(!dir.join("__data.part").exists());
    }
    assert!(Content::of(&root).missing(&manifest).is_empty());
}

#[test]
fn a_bundle_unlike_its_record_is_thrown_away() {
    let b = TestBundle::new("p.bundle", b"the code patch".to_vec());
    let mut flipped = b.data.clone();
    flipped[0] ^= 1;
    for (what, bytes) in [
        ("other bytes", flipped),
        ("cut short", b.data[..5].to_vec()),
        ("nothing", Vec::new()),
    ] {
        let root = scratch(&format!("content-bad-{}", what.len()));
        match receive(&root, &b, &bytes) {
            Err(Error::BundleMismatch { name, .. }) => assert_eq!(name, "p.bundle", "{what}"),
            other => panic!("{what}: {other:?}"),
        }
        let dir = entry(&root, &b);
        assert!(!dir.join("__data").exists(), "{what}");
        assert!(!dir.join("__info").exists(), "{what}");
        assert!(!dir.join("__data.part").exists(), "{what}");
    }
    // Longer than listed: refused while it comes.
    let root = scratch("content-bad-long");
    let longer = [&b.data[..], b"more"].concat();
    assert!(receive(&root, &b, &longer).is_err());
    assert!(!entry(&root, &b).join("__data").exists());
}

#[test]
fn a_spoilt_cache_entry_is_replaced_and_a_failed_one_leaves_it_missing() {
    let root = scratch("content-replace");
    let b = TestBundle::new("p.bundle", b"the code patch".to_vec());
    let manifest = Manifest::parse(&content_manifest(NEWER, std::slice::from_ref(&b))).unwrap();
    cache(&root, &b);
    fs::write(entry(&root, &b).join("__data"), b"spoilt").unwrap();
    // A failed try takes the old __info away with nothing in its place: still missing.
    let mut wrong = b.data.clone();
    wrong[3] ^= 1;
    assert!(receive(&root, &b, &wrong).is_err());
    assert_eq!(Content::of(&root).missing(&manifest).len(), 1);
    receive(&root, &b, &b.data).unwrap();
    assert!(Content::of(&root).missing(&manifest).is_empty());
}

#[test]
fn an_abandoned_bundle_leaves_no_part_file() {
    let root = scratch("content-abandon");
    let b = TestBundle::new("p.bundle", b"the code patch".to_vec());
    let record = b.record();
    let mut incoming = Content::of(&root).receive(&record).unwrap();
    incoming.write_all(b"the").unwrap();
    incoming.abandon();
    let dir = entry(&root, &b);
    assert!(!dir.join("__data.part").exists());
    assert!(!dir.join("__data").exists());
}

// Going on from a part file.

#[test]
fn a_kept_part_is_gone_on_from_and_checked_whole() {
    let root = scratch("content-keep");
    let b = TestBundle::new("p.bundle", b"the code patch, in two goes".to_vec());
    let record = b.record();
    let mut first = Content::of(&root).receive(&record).unwrap();
    assert_eq!(first.received(), 0);
    first.write_all(&b.data[..10]).unwrap();
    assert_eq!(first.received(), 10);
    first.keep();
    let part = entry(&root, &b).join("__data.part");
    assert_eq!(fs::read(&part).unwrap(), &b.data[..10], "kept as it came");
    assert!(
        !entry(&root, &b).join("__data").exists(),
        "not in the cache yet"
    );

    let mut second = Content::of(&root).receive(&record).unwrap();
    assert_eq!(second.received(), 10, "goes on from the part");
    second.write_all(&b.data[10..]).unwrap();
    second.finish().unwrap();
    assert_eq!(fs::read(entry(&root, &b).join("__data")).unwrap(), b.data);
    assert!(!part.exists());
}

#[test]
fn a_kept_part_with_wrong_bytes_fails_whole_and_is_thrown_away() {
    let root = scratch("content-keep-wrong");
    let b = TestBundle::new("p.bundle", b"the code patch".to_vec());
    let record = b.record();
    let dir = entry(&root, &b);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("__data.part"), b"THE").unwrap(); // Not the bundle's first bytes
    let mut incoming = Content::of(&root).receive(&record).unwrap();
    assert_eq!(incoming.received(), 3);
    incoming.write_all(&b.data[3..]).unwrap();
    assert!(matches!(
        incoming.finish(),
        Err(Error::BundleMismatch { .. })
    ));
    assert!(
        !dir.join("__data.part").exists(),
        "the next try starts over"
    );
    assert!(!dir.join("__data").exists());
    receive(&root, &b, &b.data).unwrap();
}

#[test]
fn a_part_longer_than_the_bundle_or_restarted_starts_over() {
    let root = scratch("content-keep-long");
    let b = TestBundle::new("p.bundle", b"the code patch".to_vec());
    let record = b.record();
    let dir = entry(&root, &b);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("__data.part"), vec![1u8; b.data.len() + 1]).unwrap();
    let incoming = Content::of(&root).receive(&record).unwrap();
    assert_eq!(incoming.received(), 0, "longer than the bundle");
    assert_eq!(fs::metadata(dir.join("__data.part")).unwrap().len(), 0);
    incoming.keep();
    assert!(
        !dir.join("__data.part").exists(),
        "a part holding nothing goes"
    );

    // Restarted: what the part held goes, the bundle comes whole.
    let mut half = Content::of(&root).receive(&record).unwrap();
    half.write_all(&b.data[..4]).unwrap();
    half.keep();
    let mut incoming = Content::of(&root).receive(&record).unwrap();
    assert_eq!(incoming.received(), 4);
    incoming.restart().unwrap();
    assert_eq!(incoming.received(), 0);
    incoming.write_all(&b.data).unwrap();
    incoming.finish().unwrap();
    assert_eq!(fs::read(dir.join("__data")).unwrap(), b.data);
}

#[test]
fn a_whole_part_needs_no_more_bytes() {
    let root = scratch("content-keep-whole");
    let b = TestBundle::new("p.bundle", b"the code patch".to_vec());
    let record = b.record();
    let dir = entry(&root, &b);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("__data.part"), &b.data).unwrap();
    let incoming = Content::of(&root).receive(&record).unwrap();
    assert_eq!(incoming.received(), b.data.len() as u64);
    incoming.finish().unwrap();
    assert_eq!(fs::read(dir.join("__data")).unwrap(), b.data);
}

#[test]
fn the_manifest_goes_in_with_its_hash_and_names_the_version_last() {
    let root = scratch("content-put-manifest");
    ship_content(&root, SHIPPED, &[]).unwrap();
    let bytes = content_manifest(NEWER, &bundles());
    let content = Content::of(&root);
    assert_eq!(content.put_manifest(&bytes).unwrap(), NEWER);
    let dir = root.join(MANIFESTS);
    assert_eq!(
        fs::read(dir.join(Manifest::file_name(NEWER))).unwrap(),
        bytes
    );
    assert_eq!(
        fs::read_to_string(dir.join(Manifest::hash_file_name(NEWER))).unwrap(),
        Manifest::hash_of(&bytes)
    );
    assert_eq!(content.version().unwrap().as_deref(), Some(NEWER));
    // A manifest that does not read writes nothing, and the version stays.
    let other = scratch("content-put-bad");
    ship_content(&other, SHIPPED, &[]).unwrap();
    assert!(Content::of(&other).put_manifest(b"not a manifest").is_err());
    assert!(!other.join(MANIFESTS).exists());
    assert_eq!(
        Content::of(&other).version().unwrap().as_deref(),
        Some(SHIPPED)
    );
}

// The real client (read only), when OVERFIELD_DATA_UNITY3D names its launcher_Data/data.unity3d.

fn real_install() -> Option<PathBuf> {
    let Some(path) = std::env::var_os("OVERFIELD_DATA_UNITY3D") else {
        eprintln!("OVERFIELD_DATA_UNITY3D is not set: skipped");
        return None;
    };
    Some(PathBuf::from(path).parent()?.parent()?.to_owned())
}

#[test]
fn the_real_clients_manifests_read_and_its_cache_is_whole() {
    let Some(root) = real_install() else {
        return;
    };
    let content = Content::of(&root);
    let version = content.version().unwrap().expect("a content version");
    let shipped_dir = root.join("launcher_Data/StreamingAssets/yoo/DefaultPackage");
    let shipped_version = fs::read_to_string(shipped_dir.join(VERSION_FILE)).unwrap();
    let shipped = Manifest::parse(
        &fs::read(shipped_dir.join(Manifest::file_name(&shipped_version))).unwrap(),
    )
    .unwrap();
    assert!(shipped.bundles.len() > 1000);
    assert!(
        content.missing(&shipped).is_empty(),
        "everything it shipped"
    );
    let current = Manifest::parse(
        &fs::read(root.join(MANIFESTS).join(Manifest::file_name(&version))).unwrap(),
    )
    .unwrap();
    assert_eq!(current.version, version);
    assert!(
        content.missing(&current).is_empty(),
        "its cache holds the rest"
    );
}

#[test]
fn a_check_of_the_cache_reads_its_bundles_through() {
    let root = scratch("content-damaged");
    let all = bundles();
    let manifest = Manifest::parse(&content_manifest(NEWER, &all)).unwrap();
    let content = Content::of(&root);
    for b in &all {
        cache(&root, b);
    }
    let mut read = 0;
    let found = content.damaged(&manifest, |n| {
        read += n;
        true
    });
    assert_eq!(found.unwrap(), Some(vec![]));
    assert_eq!(read, all.iter().map(|b| b.data.len() as u64).sum::<u64>());
    // The same size, other bytes: only the check finds it; one that is gone needs no reading.
    fs::write(entry(&root, &all[2]).join("__data"), vec![8u8; 70_000]).unwrap();
    fs::remove_dir_all(entry(&root, &all[0])).unwrap();
    assert_eq!(names(&content.missing(&manifest)), ["ui.bundle"]);
    let found = content.damaged(&manifest, |_| true).unwrap().unwrap();
    assert_eq!(names(&found), ["ui.bundle", "map.bundle"]);
    assert_eq!(content.damaged(&manifest, |_| false).unwrap(), None);
}

#[test]
fn a_bundle_listed_twice_is_checked_once() {
    let root = scratch("content-damaged-twice");
    let map = &bundles()[2];
    let twice = [
        TestBundle::new("map.bundle", map.data.clone()),
        TestBundle::new("map.bundle", map.data.clone()),
    ];
    let manifest = Manifest::parse(&content_manifest(NEWER, &twice)).unwrap();
    cache(&root, map);
    fs::write(entry(&root, map).join("__data"), vec![8u8; 70_000]).unwrap();
    let found = Content::of(&root).damaged(&manifest, |_| true).unwrap();
    assert_eq!(names(&found.unwrap()), ["map.bundle"]);
}
