//! The game's product name, in `PlayerSettings` (globalgamemanagers, inside data.unity3d).
//! Unity takes three things from it: the window's title, the game's data folder
//! (`LocalLow/<company>/<product>`) and its settings key (`Software\<company>\<product>`). The
//! launcher names the game [`PRODUCT_NAME`], so its window says so and its data stays apart
//! from an OverField install's.
//!
//! `PlayerSettings` is stored without a type tree. Its names are found as the one place in the
//! object where the company name is followed by another name, both Unity strings (a 32-bit
//! length, the UTF-8 bytes, zeros to a multiple of 4). A new name takes no more room than the
//! one shipped: the object keeps its place in the file, its size in the file's table shrinks,
//! and the bytes it gives up become zeros, as between objects. The file stays the same length.

use unity::{Bundle, SerializedFile};

use crate::error::{Error, Result};

/// The name the launcher gives the game.
pub const PRODUCT_NAME: &str = "Bugfield";
/// The company name the shipped game has, before its product name.
const COMPANY: &str = "Inutan";
const GLOBAL_MANAGERS: &str = "globalgamemanagers";
const PLAYER_SETTINGS: i32 = 129;
/// The smallest serialized file header.
const SERIALIZED_HEADER: usize = 48;

/// Where the product name is in a bundle, and what it is.
pub(crate) struct Located {
    pub name: String,
    /// The object, from the start of the bundle's data.
    object_offset: u64,
    object: Vec<u8>,
    /// The object's size field in the file's table, from the start of the bundle's data.
    size_field: u64,
    table: SerializedFile,
    /// The product name within the object: where its length starts, and how many bytes it
    /// takes with its padding.
    at: usize,
    room: usize,
}

/// A Unity string as stored: little-endian length, bytes, zeros to a multiple of 4.
fn encode(s: &str) -> Vec<u8> {
    let mut out = (s.len() as u32).to_le_bytes().to_vec();
    out.extend_from_slice(s.as_bytes());
    out.resize(out.len().next_multiple_of(4), 0);
    out
}

/// The string stored at `at` in `bytes`, and how many bytes it takes with its padding.
fn decode(bytes: &[u8], at: usize) -> Option<(String, usize)> {
    let len = u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?) as usize;
    let text = bytes.get(at + 4..at.checked_add(4)?.checked_add(len)?)?;
    let text = String::from_utf8(text.to_vec()).ok()?;
    Some((text, (4 + len).next_multiple_of(4)))
}

pub(crate) fn locate(bundle: &Bundle) -> Result<Located> {
    let missing = |what: &str| Error::ProductName(what.to_owned());
    let node = bundle
        .node(GLOBAL_MANAGERS)
        .ok_or_else(|| missing("no globalgamemanagers"))?;
    if node.size < SERIALIZED_HEADER as u64 {
        return Err(missing("globalgamemanagers is too short"));
    }
    let len = SerializedFile::header_len(&bundle.read_node(node, 0, SERIALIZED_HEADER)?)?;
    let table = SerializedFile::parse(&bundle.read_node(node, 0, len)?)?;
    let settings: Vec<_> = table.of_class(PLAYER_SETTINGS).copied().collect();
    let [info] = settings[..] else {
        return Err(missing("not one PlayerSettings"));
    };
    let object = bundle.read_node(node, info.offset, info.size as usize)?;
    let company = encode(COMPANY);
    let places: Vec<usize> = object
        .windows(company.len())
        .enumerate()
        .filter(|(_, w)| *w == company.as_slice())
        .map(|(i, _)| i + company.len())
        .collect();
    let [at] = places[..] else {
        return Err(missing("the company name is not there once"));
    };
    let (name, room) = decode(&object, at).ok_or_else(|| missing("no name after the company"))?;
    let size_field = table
        .size_field(info.path_id)
        .ok_or_else(|| missing("no size for PlayerSettings"))?;
    Ok(Located {
        name,
        object_offset: node.offset + info.offset,
        object,
        size_field: node.offset + size_field,
        table,
        at,
        room,
    })
}

/// The bundle with the product name `name`, or `None` when it already has it.
pub(crate) fn renamed(bundle: &Bundle, name: &str) -> Result<Option<Vec<u8>>> {
    let found = locate(bundle)?;
    if found.name == name {
        return Ok(None);
    }
    let new_name = encode(name);
    if new_name.len() > found.room {
        return Err(Error::ProductNameTooLong {
            name: name.to_owned(),
            need: new_name.len(),
            room: found.room,
        });
    }
    let mut object = found.object[..found.at].to_vec();
    object.extend_from_slice(&new_name);
    object.extend_from_slice(&found.object[found.at + found.room..]);
    let size = object.len() as u32;
    object.resize(found.object.len(), 0);
    let with_object = bundle.patched(found.object_offset, &object)?;
    let renamed =
        Bundle::parse(with_object)?.patched(found.size_field, &found.table.encode_u32(size))?;
    verify(&renamed, name, size)?;
    Ok(Some(renamed))
}

/// Checks that the new file reads the name that was meant, with the object's new size.
fn verify(bytes: &[u8], name: &str, size: u32) -> Result<()> {
    let wrong = |e: Error| Error::Verify(format!("the product name: {e}"));
    let found =
        locate(&Bundle::parse(bytes.to_vec()).map_err(|e| wrong(e.into()))?).map_err(wrong)?;
    if found.name != name || found.object.len() != size as usize {
        return Err(Error::Verify(format!(
            "the product name reads {:?} in {} bytes",
            found.name,
            found.object.len()
        )));
    }
    Ok(())
}
