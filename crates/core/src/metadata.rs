//! The game's IL2CPP metadata, `global-metadata.dat`: its string literals, the constant strings
//! in the game's code. The launcher changes a few of them: addresses the game would otherwise
//! reach (see [`crate::game`]).
//!
//! The header starts with the magic number and the format version, then the offset and size of
//! every section, as pairs of i32, up to where the first section (the literal table) starts.
//! The literal table comes first, then the literal data. Each table entry is 8 bytes: the
//! literal's length in bytes (u32) and where its UTF-8 bytes start in the data (i32). A literal
//! is shortened where it stands; a longer one goes at the end of the literal data, which grows,
//! and every section after it moves up by as much, so the file always matches its header.

use std::collections::BTreeMap;

use crate::error::{Error, Result};

const MAGIC: u32 = 0xFAB1_1BAF;
/// The format versions with this header and table layout.
pub const VERSIONS: std::ops::RangeInclusive<i32> = 24..=31;
const ENTRY: usize = 8;
/// Magic, version, and the literal table's and the literal data's offset and size.
const HEADER: usize = 24;
/// The literal table's offset and size in the header.
const TABLE_FIELD: usize = 8;
/// The literal data's offset and size in the header.
const DATA_FIELD: usize = 16;
/// The literal data grows in steps of this, so the sections after it keep their alignment.
const GROWTH_STEP: usize = 8;

/// Where one literal's table entry is, and what it says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Literal {
    /// The literal's number, its place in the table.
    pub index: usize,
    pub length: u32,
    pub data_index: i32,
}

/// A view of the literals in a metadata file.
pub struct Metadata<'a> {
    bytes: &'a [u8],
    table: usize,
    count: usize,
    data: usize,
    data_size: usize,
}

impl<'a> Metadata<'a> {
    pub fn parse(bytes: &'a [u8]) -> Result<Self> {
        let wrong = |reason: &str| Error::Metadata(reason.to_owned());
        if bytes.len() < HEADER {
            return Err(wrong("the file is shorter than its header"));
        }
        if u32_at(bytes, 0) != MAGIC {
            return Err(wrong("not an IL2CPP metadata file"));
        }
        let version = i32_at(bytes, 4);
        if !VERSIONS.contains(&version) {
            return Err(Error::Metadata(format!("unsupported version {version}")));
        }
        let table =
            offset(i32_at(bytes, TABLE_FIELD)).ok_or_else(|| wrong("bad literal table offset"))?;
        let table_size = offset(i32_at(bytes, TABLE_FIELD + 4))
            .ok_or_else(|| wrong("bad literal table size"))?;
        let data =
            offset(i32_at(bytes, DATA_FIELD)).ok_or_else(|| wrong("bad literal data offset"))?;
        let data_size =
            offset(i32_at(bytes, DATA_FIELD + 4)).ok_or_else(|| wrong("bad literal data size"))?;
        if table < HEADER || !table.is_multiple_of(ENTRY) {
            return Err(wrong(
                "the header does not end where the literal table starts",
            ));
        }
        if !table_size.is_multiple_of(ENTRY)
            || table
                .checked_add(table_size)
                .is_none_or(|end| end > bytes.len())
            || data
                .checked_add(data_size)
                .is_none_or(|end| end > bytes.len())
        {
            return Err(wrong("the literal table or data is outside the file"));
        }
        Ok(Metadata {
            bytes,
            table,
            count: table_size / ENTRY,
            data,
            data_size,
        })
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn is_empty(&self) -> bool {
        self.count == 0
    }

    pub fn entry(&self, index: usize) -> Option<Literal> {
        (index < self.count).then(|| {
            let at = self.table + index * ENTRY;
            Literal {
                index,
                length: u32_at(self.bytes, at),
                data_index: i32_at(self.bytes, at + 4),
            }
        })
    }

    /// The literal's bytes, as the game reads them; `None` when the entry points outside the
    /// file.
    pub fn value(&self, index: usize) -> Option<&'a [u8]> {
        let entry = self.entry(index)?;
        let start = self.data.checked_add(offset(entry.data_index)?)?;
        self.bytes
            .get(start..start.checked_add(entry.length as usize)?)
    }

    /// The literals whose bytes are exactly `text`.
    pub fn find(&self, text: &str) -> Vec<Literal> {
        (0..self.count)
            .filter(|&i| self.value(i) == Some(text.as_bytes()))
            .filter_map(|i| self.entry(i))
            .collect()
    }

    /// The header's section fields: the offset of each (offset, size) pair after the version.
    fn section_fields(&self) -> impl Iterator<Item = usize> {
        (TABLE_FIELD..self.table).step_by(8)
    }
}

/// A copy of `bytes` in which each literal of `changes` (its number, its new text) reads its
/// new text and every other literal and section reads as before. Each literal may be named
/// once.
pub fn rewrite(bytes: &[u8], changes: &[(usize, &str)]) -> Result<Vec<u8>> {
    let metadata = Metadata::parse(bytes)?;
    let mut by_index = BTreeMap::new();
    for &(index, text) in changes {
        if by_index.insert(index, text).is_some() {
            return Err(Error::Metadata(format!("literal {index} named twice")));
        }
    }
    let mut out = bytes.to_vec();
    let mut grown = Vec::new();
    for (index, text) in by_index {
        let entry = metadata
            .entry(index)
            .ok_or_else(|| Error::Metadata(format!("no literal {index}")))?;
        metadata
            .value(index)
            .ok_or_else(|| Error::Metadata(format!("literal {index} is outside the file")))?;
        let length = u32::try_from(text.len())
            .map_err(|_| Error::Metadata("the new literal is too long".into()))?;
        let data_index = if length <= entry.length {
            let start = metadata.data + offset(entry.data_index).expect("checked by value()");
            out[start..start + text.len()].copy_from_slice(text.as_bytes());
            entry.data_index
        } else {
            let at = metadata.data_size + grown.len();
            grown.extend_from_slice(text.as_bytes());
            i32::try_from(at)
                .map_err(|_| Error::Metadata("the file is too large to grow".into()))?
        };
        let at = metadata.table + index * ENTRY;
        out[at..at + 4].copy_from_slice(&length.to_le_bytes());
        out[at + 4..at + 8].copy_from_slice(&data_index.to_le_bytes());
    }
    if grown.is_empty() {
        return Ok(out);
    }
    grown.resize(grown.len().next_multiple_of(GROWTH_STEP), 0);
    let data_end = metadata.data + metadata.data_size;
    let moved = |value: usize| {
        value
            .checked_add(grown.len())
            .and_then(|v| i32::try_from(v).ok())
            .ok_or_else(|| Error::Metadata("the file is too large to grow".into()))
    };
    set_i32(&mut out, DATA_FIELD + 4, moved(metadata.data_size)?);
    for field in metadata.section_fields().filter(|&f| f != DATA_FIELD) {
        if let Some(start) = offset(i32_at(bytes, field)).filter(|&s| s >= data_end) {
            set_i32(&mut out, field, moved(start)?);
        }
    }
    out.splice(data_end..data_end, grown);
    Ok(out)
}

fn offset(value: i32) -> Option<usize> {
    usize::try_from(value).ok()
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"))
}

fn i32_at(bytes: &[u8], at: usize) -> i32 {
    i32::from_le_bytes(bytes[at..at + 4].try_into().expect("4 bytes"))
}

fn set_i32(bytes: &mut [u8], at: usize, value: i32) {
    bytes[at..at + 4].copy_from_slice(&value.to_le_bytes());
}
