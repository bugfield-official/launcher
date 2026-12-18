//! UnityFS bundles: the header, the block table and the directory of files ("nodes") inside.
//!
//! The data of every node is one stream cut into blocks, each compressed on its own. A
//! bundle reads any range of that stream, and writes a copy of itself with a range replaced
//! by bytes of the same length: only the blocks the range touches change, and they are stored
//! uncompressed; every other block is copied as it is.

use std::borrow::Cow;
use std::ops::Range;

use crate::error::{Error, Format, Result, invalid, unsupported};
use crate::read::{Order, Reader};

const SIGNATURE: &str = "UnityFS";
const FORMATS: std::ops::RangeInclusive<u32> = 6..=8;

/// Header flags.
const COMPRESSION_MASK: u32 = 0x3f;
const BLOCKS_INFO_AT_END: u32 = 0x80;
const BLOCKS_INFO_PADDING: u32 = 0x200;

/// Block flags.
const BLOCK_COMPRESSION_MASK: u16 = 0x3f;

/// How a block (or the block table) is stored.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Compression {
    None,
    /// LZ4 or LZ4HC: one block format.
    Lz4,
    /// Any other kind (LZMA, LZHAM): read as unsupported.
    Other(u32),
}

impl Compression {
    fn from_bits(bits: u32) -> Self {
        match bits {
            0 => Compression::None,
            // 3 is LZ4HC: the same block format, compressed harder.
            2 | 3 => Compression::Lz4,
            other => Compression::Other(other),
        }
    }
}

/// A file inside the bundle: where its bytes sit in the data stream.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Node {
    pub offset: u64,
    pub size: u64,
    pub flags: u32,
    pub path: String,
}

/// What the block table says about one block.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BlockInfo {
    pub uncompressed: u32,
    pub compressed: u32,
    pub flags: u16,
}

impl BlockInfo {
    pub fn compression(&self) -> Compression {
        Compression::from_bits(u32::from(self.flags & BLOCK_COMPRESSION_MASK))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Block {
    uncompressed: u32,
    compressed: u32,
    flags: u16,
    /// Where its stored bytes start in the file.
    file_offset: usize,
    /// Where its bytes start in the data stream.
    data_offset: u64,
}

impl Block {
    fn data_range(&self) -> Range<u64> {
        self.data_offset..self.data_offset + u64::from(self.uncompressed)
    }

    fn compression(&self) -> Compression {
        Compression::from_bits(u32::from(self.flags & BLOCK_COMPRESSION_MASK))
    }
}

#[derive(Debug, Clone)]
pub struct Bundle {
    bytes: Vec<u8>,
    format: u32,
    player_version: String,
    engine_version: String,
    flags: u32,
    data_hash: [u8; 16],
    blocks: Vec<Block>,
    nodes: Vec<Node>,
}

impl Bundle {
    pub fn parse(bytes: Vec<u8>) -> Result<Self> {
        let mut r = Reader::new(&bytes, Order::Big);
        let signature = r.cstr("signature")?;
        if signature != SIGNATURE {
            return Err(invalid(
                Format::Bundle,
                format!("signature {signature:?}, not {SIGNATURE:?}"),
            ));
        }
        let format = r.u32("format")?;
        if !FORMATS.contains(&format) {
            return Err(unsupported(Format::Bundle, format!("format {format}")));
        }
        let player_version = r.cstr("player version")?;
        let engine_version = r.cstr("engine version")?;
        let total = r.i64("file size")?;
        if total != bytes.len() as i64 {
            return Err(invalid(
                Format::Bundle,
                format!("header says {total} bytes, the file has {}", bytes.len()),
            ));
        }
        let info_compressed = r.u32("blocks info size")? as usize;
        let info_uncompressed = r.u32("blocks info size")? as usize;
        let flags = r.u32("flags")?;
        if flags & BLOCKS_INFO_PADDING != 0 && !padding_flag_means_padding(&engine_version) {
            return Err(unsupported(
                Format::Bundle,
                format!("encrypted (flag 0x200 from engine {engine_version})"),
            ));
        }
        if format >= 7 {
            r.align(16, "header padding")?;
        }

        let at_end = flags & BLOCKS_INFO_AT_END != 0;
        let stored_info = if at_end {
            let start = bytes
                .len()
                .checked_sub(info_compressed)
                .ok_or(Error::Truncated {
                    what: "blocks info",
                    at: 0,
                    need: info_compressed,
                    have: bytes.len(),
                })?;
            &bytes[start..]
        } else {
            r.take(info_compressed, "blocks info")?
        };
        let info = decompress(
            stored_info,
            info_uncompressed,
            Compression::from_bits(flags & COMPRESSION_MASK),
        )
        .map_err(|reason| invalid(Format::Bundle, format!("blocks info: {reason}")))?;
        if flags & BLOCKS_INFO_PADDING != 0 {
            r.align(16, "blocks info padding")?;
        }
        let data_start = r.pos();
        let data_end = if at_end {
            bytes.len() - info_compressed
        } else {
            bytes.len()
        };

        let (data_hash, blocks, nodes) = parse_info(&info, data_start, data_end)?;
        Ok(Bundle {
            bytes,
            format,
            player_version,
            engine_version,
            flags,
            data_hash,
            blocks,
            nodes,
        })
    }

    pub fn engine_version(&self) -> &str {
        &self.engine_version
    }

    pub fn format(&self) -> u32 {
        self.format
    }

    /// The header's flags: block table compression and placement.
    pub fn flags(&self) -> u32 {
        self.flags
    }

    pub fn data_hash(&self) -> [u8; 16] {
        self.data_hash
    }

    pub fn blocks(&self) -> impl ExactSizeIterator<Item = BlockInfo> + '_ {
        self.blocks.iter().map(|b| BlockInfo {
            uncompressed: b.uncompressed,
            compressed: b.compressed,
            flags: b.flags,
        })
    }

    /// Block `index` as stored in the file, before decompression.
    pub fn stored_block(&self, index: usize) -> Option<&[u8]> {
        let b = self.blocks.get(index)?;
        Some(&self.bytes[b.file_offset..b.file_offset + b.compressed as usize])
    }

    pub fn nodes(&self) -> &[Node] {
        &self.nodes
    }

    pub fn node(&self, path: &str) -> Option<&Node> {
        self.nodes.iter().find(|n| n.path == path)
    }

    /// Bytes in the data stream, all blocks uncompressed.
    pub fn data_len(&self) -> u64 {
        self.blocks.last().map_or(0, |b| b.data_range().end)
    }

    /// `len` bytes of the data stream from `offset`.
    pub fn read(&self, offset: u64, len: usize) -> Result<Vec<u8>> {
        let want = self.check_range(offset, len)?;
        let mut out = Vec::with_capacity(len);
        for (i, block) in self.blocks_over(&want) {
            let data = self.block_data(i)?;
            let r = block.data_range();
            let from = (want.start.max(r.start) - r.start) as usize;
            let to = (want.end.min(r.end) - r.start) as usize;
            out.extend_from_slice(&data[from..to]);
        }
        Ok(out)
    }

    /// `len` bytes of a node from `offset` within it.
    pub fn read_node(&self, node: &Node, offset: u64, len: usize) -> Result<Vec<u8>> {
        let end = offset
            .checked_add(len as u64)
            .filter(|&end| end <= node.size);
        match end {
            Some(_) => self.read(node.offset + offset, len),
            None => Err(Error::OutOfRange {
                start: offset,
                end: offset.saturating_add(len as u64),
                len: node.size,
            }),
        }
    }

    /// The whole file again, with the data stream's bytes from `offset` replaced by
    /// `replacement` (same length). Blocks the range touches are stored uncompressed.
    pub fn patched(&self, offset: u64, replacement: &[u8]) -> Result<Vec<u8>> {
        let want = self.check_range(offset, replacement.len())?;
        let mut blocks = self.blocks.clone();
        let mut new_data: Vec<Option<Vec<u8>>> = vec![None; blocks.len()];
        for (i, block) in self.blocks_over(&want) {
            let mut data = self.block_data(i)?.into_owned();
            let r = block.data_range();
            let from = want.start.max(r.start);
            let to = want.end.min(r.end);
            data[(from - r.start) as usize..(to - r.start) as usize].copy_from_slice(
                &replacement[(from - want.start) as usize..(to - want.start) as usize],
            );
            blocks[i].compressed = block.uncompressed;
            blocks[i].flags = block.flags & !BLOCK_COMPRESSION_MASK;
            new_data[i] = Some(data);
        }
        Ok(self.write(&blocks, &new_data))
    }

    fn check_range(&self, offset: u64, len: usize) -> Result<Range<u64>> {
        let data_len = self.data_len();
        match offset.checked_add(len as u64) {
            Some(end) if end <= data_len => Ok(offset..end),
            _ => Err(Error::OutOfRange {
                start: offset,
                end: offset.saturating_add(len as u64),
                len: data_len,
            }),
        }
    }

    fn blocks_over<'s>(&'s self, want: &Range<u64>) -> impl Iterator<Item = (usize, &'s Block)> {
        let want = want.clone();
        self.blocks.iter().enumerate().filter(move |(_, b)| {
            let r = b.data_range();
            !want.is_empty() && !r.is_empty() && r.start < want.end && want.start < r.end
        })
    }

    fn block_data(&self, index: usize) -> Result<Cow<'_, [u8]>> {
        let block = &self.blocks[index];
        let stored = &self.bytes[block.file_offset..block.file_offset + block.compressed as usize];
        decompress(stored, block.uncompressed as usize, block.compression()).map_err(|reason| {
            match block.compression() {
                Compression::Other(kind) => unsupported(
                    Format::Bundle,
                    format!("block {index} uses compression {kind}"),
                ),
                _ => Error::Decompress {
                    block: index,
                    reason,
                },
            }
        })
    }

    fn write(&self, blocks: &[Block], new_data: &[Option<Vec<u8>>]) -> Vec<u8> {
        let info = encode_info(&self.data_hash, blocks, &self.nodes);
        let flags = self.flags & !COMPRESSION_MASK;
        let at_end = flags & BLOCKS_INFO_AT_END != 0;

        let mut out = Vec::with_capacity(
            self.bytes.len() + new_data.iter().flatten().map(Vec::len).sum::<usize>(),
        );
        put_cstr(&mut out, SIGNATURE);
        out.extend_from_slice(&self.format.to_be_bytes());
        put_cstr(&mut out, &self.player_version);
        put_cstr(&mut out, &self.engine_version);
        let size_at = out.len();
        out.extend_from_slice(&0i64.to_be_bytes());
        out.extend_from_slice(&(info.len() as u32).to_be_bytes());
        out.extend_from_slice(&(info.len() as u32).to_be_bytes());
        out.extend_from_slice(&flags.to_be_bytes());
        if self.format >= 7 {
            pad_to(&mut out, 16);
        }
        if !at_end {
            out.extend_from_slice(&info);
        }
        if flags & BLOCKS_INFO_PADDING != 0 {
            pad_to(&mut out, 16);
        }
        for (old, new) in self.blocks.iter().zip(new_data) {
            match new {
                Some(data) => out.extend_from_slice(data),
                None => out.extend_from_slice(
                    &self.bytes[old.file_offset..old.file_offset + old.compressed as usize],
                ),
            }
        }
        if at_end {
            out.extend_from_slice(&info);
        }
        let total = out.len() as i64;
        out[size_at..size_at + 8].copy_from_slice(&total.to_be_bytes());
        out
    }
}

/// Engines before these versions used flag 0x200 for encryption, not for padding.
fn padding_flag_means_padding(engine: &str) -> bool {
    let mut parts = engine
        .split(|c: char| !c.is_ascii_digit())
        .filter(|p| !p.is_empty())
        .map(|p| p.parse::<u32>().unwrap_or(0));
    let version = (
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
        parts.next().unwrap_or(0),
    );
    match version.0 {
        0..2020 => false,
        2020 => version >= (2020, 3, 34),
        2021 => version >= (2021, 3, 2),
        2022 => version >= (2022, 1, 1),
        _ => true,
    }
}

fn decompress(
    stored: &[u8],
    size: usize,
    compression: Compression,
) -> std::result::Result<Cow<'_, [u8]>, String> {
    match compression {
        Compression::None if stored.len() == size => Ok(Cow::Borrowed(stored)),
        Compression::None => Err(format!(
            "stored {} bytes uncompressed, expected {size}",
            stored.len()
        )),
        Compression::Lz4 => {
            let data = lz4_flex::block::decompress(stored, size).map_err(|e| e.to_string())?;
            if data.len() == size {
                Ok(Cow::Owned(data))
            } else {
                Err(format!("inflated to {} bytes, expected {size}", data.len()))
            }
        }
        Compression::Other(kind) => Err(format!("compression {kind} is not supported")),
    }
}

type Info = ([u8; 16], Vec<Block>, Vec<Node>);

fn parse_info(info: &[u8], data_start: usize, data_end: usize) -> Result<Info> {
    let mut r = Reader::new(info, Order::Big);
    let data_hash: [u8; 16] = r.take(16, "data hash")?.try_into().expect("16 bytes");
    let count = r.i32("block count")?;
    let count =
        usize::try_from(count).map_err(|_| invalid(Format::Bundle, format!("{count} blocks")))?;
    let mut blocks = Vec::with_capacity(count.min(info.len() / 10));
    let (mut file_offset, mut data_offset) = (data_start, 0u64);
    for _ in 0..count {
        let uncompressed = r.u32("block size")?;
        let compressed = r.u32("block size")?;
        let flags = r.u16("block flags")?;
        blocks.push(Block {
            uncompressed,
            compressed,
            flags,
            file_offset,
            data_offset,
        });
        file_offset += compressed as usize;
        data_offset += u64::from(uncompressed);
    }
    if file_offset > data_end {
        return Err(invalid(
            Format::Bundle,
            format!(
                "blocks need {} bytes, the file has {}",
                file_offset - data_start,
                data_end - data_start
            ),
        ));
    }
    let count = r.i32("node count")?;
    let count =
        usize::try_from(count).map_err(|_| invalid(Format::Bundle, format!("{count} nodes")))?;
    let mut nodes = Vec::with_capacity(count.min(info.len() / 21));
    for _ in 0..count {
        let offset = r.i64("node offset")?;
        let size = r.i64("node size")?;
        let flags = r.u32("node flags")?;
        let path = r.cstr("node path")?;
        let (Ok(offset), Ok(size)) = (u64::try_from(offset), u64::try_from(size)) else {
            return Err(invalid(
                Format::Bundle,
                format!("node {path:?} at {offset} with {size} bytes"),
            ));
        };
        let node = Node {
            offset,
            size,
            flags,
            path,
        };
        if node
            .offset
            .checked_add(node.size)
            .is_none_or(|end| end > data_offset)
        {
            return Err(invalid(
                Format::Bundle,
                format!(
                    "node {:?} ends past the data ({data_offset} bytes)",
                    node.path
                ),
            ));
        }
        nodes.push(node);
    }
    Ok((data_hash, blocks, nodes))
}

fn encode_info(data_hash: &[u8; 16], blocks: &[Block], nodes: &[Node]) -> Vec<u8> {
    let mut out = Vec::with_capacity(
        24 + blocks.len() * 10 + nodes.iter().map(|n| 21 + n.path.len()).sum::<usize>(),
    );
    out.extend_from_slice(data_hash);
    out.extend_from_slice(&(blocks.len() as i32).to_be_bytes());
    for b in blocks {
        out.extend_from_slice(&b.uncompressed.to_be_bytes());
        out.extend_from_slice(&b.compressed.to_be_bytes());
        out.extend_from_slice(&b.flags.to_be_bytes());
    }
    out.extend_from_slice(&(nodes.len() as i32).to_be_bytes());
    for n in nodes {
        out.extend_from_slice(&(n.offset as i64).to_be_bytes());
        out.extend_from_slice(&(n.size as i64).to_be_bytes());
        out.extend_from_slice(&n.flags.to_be_bytes());
        put_cstr(&mut out, &n.path);
    }
    out
}

fn put_cstr(out: &mut Vec<u8>, s: &str) {
    out.extend_from_slice(s.as_bytes());
    out.push(0);
}

fn pad_to(out: &mut Vec<u8>, n: usize) {
    out.resize(out.len().next_multiple_of(n), 0);
}
