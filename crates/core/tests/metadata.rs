//! The metadata's string literals: reading them as the game does, and changing some without
//! touching any other literal or section.

mod common;

use common::{
    METADATA_HEADER, NEIGHBOURS, NEXT_SECTION_FIELD, SDK_LITERAL, TRAILER, literal_as_game_reads,
    metadata, metadata_with,
};
use launcher_core::metadata::{Metadata, VERSIONS, rewrite};
use launcher_core::{Error, OFFICIAL_SDK_URL};

const LONG: &str = "http://a-much-longer-host-name.bugfield.example.net:18881";

fn all_as_game_reads(bytes: &[u8]) -> Vec<String> {
    let count = Metadata::parse(bytes).unwrap().len();
    (0..count)
        .map(|i| literal_as_game_reads(bytes, i).unwrap())
        .collect()
}

fn int(bytes: &[u8], at: usize) -> usize {
    i32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize
}

/// The section a header field names, as the game finds it: offset and size from the header.
fn section(bytes: &[u8], field: usize) -> &[u8] {
    let (offset, size) = (int(bytes, field), int(bytes, field + 4));
    &bytes[offset..offset + size]
}

fn refused(bytes: &[u8]) -> String {
    match Metadata::parse(bytes) {
        Err(Error::Metadata(reason)) => reason,
        Err(other) => panic!("wrong error {other}"),
        Ok(_) => panic!("accepted"),
    }
}

fn rewrite_refused(bytes: &[u8], changes: &[(usize, &str)]) -> String {
    match rewrite(bytes, changes) {
        Err(Error::Metadata(reason)) => reason,
        other => panic!("{changes:?}: {:?}", other.map(|b| b.len())),
    }
}

/// Every literal but those in `changed` reads as in `before`.
fn others_unchanged(before: &[u8], after: &[u8], changed: &[usize]) {
    let (b, a) = (all_as_game_reads(before), all_as_game_reads(after));
    assert_eq!(b.len(), a.len());
    for i in (0..b.len()).filter(|i| !changed.contains(i)) {
        assert_eq!(a[i], b[i], "literal {i}");
    }
}

#[test]
fn literals_read_as_the_game_reads_them() {
    let bytes = metadata();
    let m = Metadata::parse(&bytes).unwrap();
    assert_eq!(m.len(), 11);
    assert!(!m.is_empty());
    for i in 0..m.len() {
        assert_eq!(
            m.value(i).map(|v| String::from_utf8(v.to_vec()).unwrap()),
            literal_as_game_reads(&bytes, i)
        );
    }
    assert_eq!(m.value(11), None, "past the table");
    assert_eq!(m.entry(11), None);
    assert!(Metadata::parse(&metadata_with(31, &[])).unwrap().is_empty());
}

#[test]
fn the_sdk_address_is_found_by_its_value() {
    let bytes = metadata();
    let found = Metadata::parse(&bytes).unwrap().find(OFFICIAL_SDK_URL);
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].index, SDK_LITERAL);
    assert_eq!(found[0].length as usize, OFFICIAL_SDK_URL.len());
    let m = Metadata::parse(&bytes).unwrap();
    assert!(
        m.find("https://sdkapi-of-global.inutan.co").is_empty(),
        "exact only"
    );
    assert!(m.find("").is_empty());
}

#[test]
fn a_literal_listed_twice_is_found_twice() {
    let bytes = metadata_with(31, &["a", OFFICIAL_SDK_URL, OFFICIAL_SDK_URL]);
    assert_eq!(
        Metadata::parse(&bytes)
            .unwrap()
            .find(OFFICIAL_SDK_URL)
            .len(),
        2
    );
}

#[test]
fn a_shorter_or_equal_text_takes_the_literals_place() {
    let bytes = metadata();
    for text in [
        "http://10.0.0.5:18881",
        "",
        "https://sdkapi-of-global.inutan.xyz",
    ] {
        let changed = rewrite(&bytes, &[(SDK_LITERAL, text)]).unwrap();
        assert_eq!(
            changed.len(),
            bytes.len(),
            "{text:?}: the file keeps its size"
        );
        assert_eq!(all_as_game_reads(&changed)[SDK_LITERAL], text);
        others_unchanged(&bytes, &changed, &[SDK_LITERAL]);
        assert_eq!(
            changed[..METADATA_HEADER],
            bytes[..METADATA_HEADER],
            "{text:?}: the header"
        );
        assert_eq!(section(&changed, NEXT_SECTION_FIELD), TRAILER);
    }
}

#[test]
fn a_longer_text_grows_the_literal_data_and_moves_what_follows() {
    let bytes = metadata();
    assert!(LONG.len() > OFFICIAL_SDK_URL.len());
    let changed = rewrite(&bytes, &[(SDK_LITERAL, LONG)]).unwrap();
    let grown = LONG.len().next_multiple_of(8);
    assert_eq!(changed.len(), bytes.len() + grown);
    assert_eq!(all_as_game_reads(&changed)[SDK_LITERAL], LONG);
    others_unchanged(&bytes, &changed, &[SDK_LITERAL]);

    // The literal data names its new size and holds the text at its end, padded with zeros.
    let (data, data_size) = (int(&changed, 16), int(&changed, 20));
    assert_eq!(data, int(&bytes, 16), "the data stays where it was");
    assert_eq!(data_size, int(&bytes, 20) + grown);
    let old_end = data + int(&bytes, 20);
    assert_eq!(&changed[old_end..old_end + LONG.len()], LONG.as_bytes());
    assert!(
        changed[old_end + LONG.len()..old_end + grown]
            .iter()
            .all(|&b| b == 0)
    );
    // The next section moved up by as much and reads as before; the unused pair stays unused.
    assert_eq!(
        int(&changed, NEXT_SECTION_FIELD),
        int(&bytes, NEXT_SECTION_FIELD) + grown
    );
    assert_eq!(section(&changed, NEXT_SECTION_FIELD), TRAILER);
    assert_eq!(
        changed[NEXT_SECTION_FIELD + 8..METADATA_HEADER],
        bytes[NEXT_SECTION_FIELD + 8..METADATA_HEADER]
    );
    // The literal table stays where it was.
    assert_eq!(changed[8..16], bytes[8..16]);
    // Nothing between the header and the old data's end changed but the literal's own entry.
    let entry = METADATA_HEADER + SDK_LITERAL * 8..METADATA_HEADER + SDK_LITERAL * 8 + 8;
    let differs: Vec<usize> = (METADATA_HEADER..old_end)
        .filter(|&i| changed[i] != bytes[i])
        .collect();
    assert!(differs.iter().all(|i| entry.contains(i)), "{differs:?}");
}

#[test]
fn the_sections_after_keep_their_alignment() {
    let bytes = metadata();
    for length in [36, 43, 44, 100] {
        let text = "x".repeat(length);
        let changed = rewrite(&bytes, &[(SDK_LITERAL, &text)]).unwrap();
        let moved = int(&changed, NEXT_SECTION_FIELD) - int(&bytes, NEXT_SECTION_FIELD);
        assert_eq!(moved % 8, 0, "{length} bytes");
        assert!(moved >= length && moved < length + 8, "{length} bytes");
    }
}

#[test]
fn several_literals_change_in_one_pass() {
    let bytes = metadata();
    let changes = [
        (SDK_LITERAL, LONG),
        (0, "short"),
        (3, "a longer neighbour than one byte"),
    ];
    assert_eq!(NEIGHBOURS[2].len(), 1);
    let changed = rewrite(&bytes, &changes).unwrap();
    let read = all_as_game_reads(&changed);
    for (index, text) in changes {
        assert_eq!(read[index], text);
    }
    others_unchanged(&bytes, &changed, &[SDK_LITERAL, 0, 3]);
    let grown = (LONG.len() + changes[2].1.len()).next_multiple_of(8);
    assert_eq!(changed.len(), bytes.len() + grown);
    assert_eq!(section(&changed, NEXT_SECTION_FIELD), TRAILER);
    // The order the changes are given in does not matter.
    let mut reversed = changes;
    reversed.reverse();
    assert_eq!(rewrite(&bytes, &reversed).unwrap(), changed);
}

#[test]
fn no_change_is_the_same_file() {
    let bytes = metadata();
    assert_eq!(rewrite(&bytes, &[]).unwrap(), bytes);
    assert_eq!(
        rewrite(&bytes, &[(SDK_LITERAL, OFFICIAL_SDK_URL)]).unwrap(),
        bytes
    );
}

#[test]
fn text_length_counts_bytes_not_characters() {
    let bytes = metadata();
    let long = format!("http://{}", "é".repeat(40));
    for text in ["http://例え.example", long.as_str()] {
        let changed = rewrite(&bytes, &[(SDK_LITERAL, text)]).unwrap();
        assert_eq!(
            literal_as_game_reads(&changed, SDK_LITERAL).as_deref(),
            Some(text)
        );
    }
}

#[test]
fn rewriting_needs_each_literal_once_and_inside_the_file() {
    let bytes = metadata();
    assert!(rewrite_refused(&bytes, &[(11, "x")]).contains("no literal 11"));
    let twice = rewrite_refused(&bytes, &[(SDK_LITERAL, "a"), (SDK_LITERAL, "b")]);
    assert!(twice.contains("named twice"), "{twice}");
    // Entry 0 pointing past the data.
    let mut broken = bytes.clone();
    broken[METADATA_HEADER + 4..METADATA_HEADER + 8].copy_from_slice(&i32::MAX.to_le_bytes());
    assert_eq!(Metadata::parse(&broken).unwrap().value(0), None);
    assert!(rewrite_refused(&broken, &[(0, "x")]).contains("outside"));
    // A negative data index.
    let mut negative = bytes.clone();
    negative[METADATA_HEADER + 4..METADATA_HEADER + 8].copy_from_slice(&(-1i32).to_le_bytes());
    assert_eq!(Metadata::parse(&negative).unwrap().value(0), None);
    assert!(rewrite_refused(&negative, &[(0, "x")]).contains("outside"));
}

#[test]
fn only_versions_with_this_layout_are_read() {
    for version in VERSIONS {
        assert!(
            Metadata::parse(&metadata_with(version, &["a"])).is_ok(),
            "{version}"
        );
    }
    for version in [*VERSIONS.start() - 1, *VERSIONS.end() + 1, -1] {
        let reason = refused(&metadata_with(version, &["a"]));
        assert!(reason.contains("version"), "{version}: {reason}");
    }
}

#[test]
fn files_that_are_not_metadata_are_refused() {
    assert!(refused(b"").contains("shorter"));
    assert!(refused(&[0; 23]).contains("shorter"));
    let mut magic = metadata();
    magic[0] ^= 1;
    assert!(refused(&magic).contains("not an IL2CPP"));
}

#[test]
fn a_table_or_data_outside_the_file_is_refused() {
    let set = |field: usize, value: i32| {
        let mut bytes = metadata();
        bytes[field * 4..field * 4 + 4].copy_from_slice(&value.to_le_bytes());
        bytes
    };
    let len = metadata().len() as i32;
    for (field, value) in [
        (2, -1),       // Table offset
        (2, len),      // Table past the end
        (3, -8),       // Table size
        (3, 12),       // Not whole entries
        (3, len),      // Table too long
        (4, -1),       // Data offset
        (4, len),      // Data past the end
        (5, -1),       // Data size
        (5, len),      // Data too long
        (2, i32::MAX), // Overflow
        (2, 16),       // The table inside the header
        (2, 252),      // The header not ending on a whole field
    ] {
        assert!(
            Metadata::parse(&set(field, value)).is_err(),
            "field {field} = {value}"
        );
    }
}
