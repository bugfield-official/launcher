//! The object table of a serialized file (a `.assets` file): which objects it holds, of which
//! class, and where each one's bytes are. Versions 17 to 22 (Unity 2017 to 2021), stored
//! without type trees, as players ship them.

use crate::error::{Error, Format, Result, invalid, unsupported};
use crate::read::{Order, Reader};

const VERSIONS: std::ops::RangeInclusive<u32> = 17..=22;
const MONO_BEHAVIOUR: i32 = 114;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ObjectInfo {
    pub path_id: i64,
    /// Offset of the object's bytes from the start of the serialized file.
    pub offset: u64,
    pub size: u32,
    pub class_id: i32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SerializedFile {
    pub version: u32,
    pub unity_version: String,
    pub objects: Vec<ObjectInfo>,
    /// Where each object's size is written in the file, in `objects`' order.
    size_fields: Vec<u64>,
    big_endian: bool,
}

impl SerializedFile {
    /// How many leading bytes of the file `parse` needs: the header and the metadata.
    /// `start` is at least the first 48 bytes of the file.
    pub fn header_len(start: &[u8]) -> Result<usize> {
        let header = Header::parse(start)?;
        Ok(header.metadata_start + header.metadata_size)
    }

    /// Reads the object table from the file's first bytes (see `header_len`).
    pub fn parse(bytes: &[u8]) -> Result<Self> {
        let header = Header::parse(bytes)?;
        let end = header.metadata_start + header.metadata_size;
        if bytes.len() < end {
            return Err(Error::Truncated {
                what: "metadata",
                at: header.metadata_start,
                need: header.metadata_size,
                have: bytes.len() - header.metadata_start,
            });
        }
        let mut r = Reader::new(&bytes[..end], header.order);
        r.take(header.metadata_start, "header")?;

        let unity_version = r.cstr("unity version")?;
        r.i32("target platform")?;
        if r.u8("type tree flag")? != 0 {
            return Err(unsupported(Format::SerializedFile, "type trees are stored"));
        }
        let type_count = count(r.i32("type count")?, "types")?;
        let mut classes = Vec::with_capacity(type_count.min(end));
        for _ in 0..type_count {
            let class_id = r.i32("class id")?;
            r.u8("stripped flag")?;
            r.i16("script index")?;
            if class_id == MONO_BEHAVIOUR {
                r.take(16, "script hash")?;
            }
            r.take(16, "type hash")?;
            classes.push(class_id);
        }

        let object_count = count(r.i32("object count")?, "objects")?;
        let mut objects = Vec::with_capacity(object_count.min(end));
        let mut size_fields = Vec::with_capacity(object_count.min(end));
        for _ in 0..object_count {
            r.align(4, "object alignment")?;
            let path_id = r.i64("path id")?;
            let offset = if header.version >= 22 {
                r.i64("object offset")?
            } else {
                i64::from(r.u32("object offset")?)
            };
            size_fields.push(r.pos() as u64);
            let size = r.u32("object size")?;
            let type_index = r.i32("type index")?;
            let class_id = usize::try_from(type_index)
                .ok()
                .and_then(|i| classes.get(i).copied())
                .ok_or_else(|| {
                    invalid(
                        Format::SerializedFile,
                        format!("object {path_id} names type {type_index} of {type_count}"),
                    )
                })?;
            let offset = u64::try_from(offset)
                .ok()
                .and_then(|o| o.checked_add(header.data_offset))
                .ok_or_else(|| {
                    invalid(
                        Format::SerializedFile,
                        format!("object {path_id} at {offset}"),
                    )
                })?;
            objects.push(ObjectInfo {
                path_id,
                offset,
                size,
                class_id,
            });
        }
        Ok(SerializedFile {
            version: header.version,
            unity_version,
            objects,
            size_fields,
            big_endian: header.order == Order::Big,
        })
    }

    pub fn object(&self, path_id: i64) -> Option<&ObjectInfo> {
        self.objects.iter().find(|o| o.path_id == path_id)
    }

    /// Where the object's size is written, from the start of the file: four bytes in the
    /// file's byte order ([`Self::encode_u32`]).
    pub fn size_field(&self, path_id: i64) -> Option<u64> {
        let index = self.objects.iter().position(|o| o.path_id == path_id)?;
        self.size_fields.get(index).copied()
    }

    /// `value` as the file's table writes it.
    pub fn encode_u32(&self, value: u32) -> [u8; 4] {
        if self.big_endian {
            value.to_be_bytes()
        } else {
            value.to_le_bytes()
        }
    }

    pub fn of_class(&self, class_id: i32) -> impl Iterator<Item = &ObjectInfo> {
        self.objects.iter().filter(move |o| o.class_id == class_id)
    }
}

fn count(n: i32, what: &str) -> Result<usize> {
    usize::try_from(n).map_err(|_| invalid(Format::SerializedFile, format!("{n} {what}")))
}

struct Header {
    version: u32,
    order: Order,
    metadata_start: usize,
    metadata_size: usize,
    data_offset: u64,
}

impl Header {
    /// The header is big-endian; its last byte before the metadata says the metadata's order.
    fn parse(bytes: &[u8]) -> Result<Self> {
        let mut r = Reader::new(bytes, Order::Big);
        let old_metadata_size = r.u32("metadata size")?;
        r.u32("file size")?;
        let version = r.u32("version")?;
        let old_data_offset = r.u32("data offset")?;
        if !VERSIONS.contains(&version) {
            return Err(unsupported(
                Format::SerializedFile,
                format!("version {version}"),
            ));
        }
        let order = match r.u8("byte order")? {
            0 => Order::Little,
            1 => Order::Big,
            other => {
                return Err(invalid(
                    Format::SerializedFile,
                    format!("byte order flag {other}"),
                ));
            }
        };
        r.take(3, "reserved")?;
        let (metadata_size, data_offset) = if version >= 22 {
            let metadata_size = r.u32("metadata size")?;
            r.i64("file size")?;
            let data_offset = r.i64("data offset")?;
            r.i64("reserved")?;
            let data_offset = u64::try_from(data_offset).map_err(|_| {
                invalid(Format::SerializedFile, format!("data offset {data_offset}"))
            })?;
            (metadata_size, data_offset)
        } else {
            (old_metadata_size, u64::from(old_data_offset))
        };
        Ok(Header {
            version,
            order,
            metadata_start: r.pos(),
            metadata_size: metadata_size as usize,
            data_offset,
        })
    }
}
