//! Builders for test files, written from the formats' descriptions. They share no code with
//! the readers, so a misreading on one side cannot hide in the other. Built for this crate's
//! tests, and for other crates with the `testing` feature.

use crate::Bundle;

pub const NONE: u32 = 0;
pub const LZMA: u32 = 1;
pub const LZ4: u32 = 2;
pub const LZ4HC: u32 = 3;
pub const STREAMED: u16 = 0x40;
/// Header flags: block table and directory together, block table at the end, padding before
/// the data.
pub const COMBINED: u32 = 0x40;
pub const AT_END: u32 = 0x80;
pub const PADDING: u32 = 0x200;
/// Where the file size sits with the standard engine string: "UnityFS\0", format, "5.x.x\0",
/// "2021.3.45f2c1\0".
pub const SIZE_AT: usize = 8 + 4 + 6 + 14;

/// Bytes that are neither all alike nor random, so LZ4 has something to do.
pub fn data(len: usize, seed: u32) -> Vec<u8> {
    let mut x = seed.wrapping_mul(2_654_435_761).max(1);
    (0..len)
        .map(|i| {
            x ^= x << 13;
            x ^= x >> 17;
            x ^= x << 5;
            if i % 7 < 3 {
                b'a' + (i % 5) as u8
            } else {
                x as u8
            }
        })
        .collect()
}

/// A UnityFS bundle described field by field.
pub struct BundleSpec {
    pub format: u32,
    pub engine: &'static str,
    pub info_compression: u32,
    pub at_end: bool,
    pub padding: bool,
    /// Each block's uncompressed bytes and its compression.
    pub blocks: Vec<(Vec<u8>, u32)>,
    /// Offset, size, flags, path.
    pub nodes: Vec<(u64, u64, u32, &'static str)>,
}

impl BundleSpec {
    /// Three blocks (LZ4HC, none, LZ4) holding two nodes, as Unity 2021 writes them.
    pub fn standard() -> BundleSpec {
        let blocks = vec![
            (data(4096, 1), LZ4HC),
            (data(1000, 2), NONE),
            (data(3000, 3), LZ4),
        ];
        BundleSpec {
            format: 8,
            engine: "2021.3.45f2c1",
            info_compression: LZ4HC,
            at_end: false,
            padding: true,
            blocks,
            nodes: vec![
                (0, 5000, 4, "resources.assets"),
                (5000, 3096, 0, "resources.assets.resS"),
            ],
        }
    }

    pub fn stream(&self) -> Vec<u8> {
        self.blocks.iter().flat_map(|(d, _)| d.clone()).collect()
    }

    pub fn build(&self) -> Vec<u8> {
        let mut info = vec![7u8; 16];
        let mut stored = Vec::new();
        info.extend_from_slice(&(self.blocks.len() as i32).to_be_bytes());
        for (raw, compression) in &self.blocks {
            let bytes = match *compression {
                NONE => raw.clone(),
                _ => lz4_flex::block::compress(raw),
            };
            info.extend_from_slice(&(raw.len() as u32).to_be_bytes());
            info.extend_from_slice(&(bytes.len() as u32).to_be_bytes());
            info.extend_from_slice(&(*compression as u16 | STREAMED).to_be_bytes());
            stored.push(bytes);
        }
        info.extend_from_slice(&(self.nodes.len() as i32).to_be_bytes());
        for (offset, size, flags, path) in &self.nodes {
            info.extend_from_slice(&offset.to_be_bytes());
            info.extend_from_slice(&size.to_be_bytes());
            info.extend_from_slice(&flags.to_be_bytes());
            info.extend_from_slice(path.as_bytes());
            info.push(0);
        }
        let info_stored = if self.info_compression == NONE {
            info.clone()
        } else {
            lz4_flex::block::compress(&info)
        };

        let mut flags = self.info_compression | COMBINED;
        if self.at_end {
            flags |= AT_END;
        }
        if self.padding {
            flags |= PADDING;
        }
        let mut out = b"UnityFS\0".to_vec();
        out.extend_from_slice(&self.format.to_be_bytes());
        out.extend_from_slice(b"5.x.x\0");
        out.extend_from_slice(self.engine.as_bytes());
        out.push(0);
        let size_at = out.len();
        out.extend_from_slice(&[0; 8]);
        out.extend_from_slice(&(info_stored.len() as u32).to_be_bytes());
        out.extend_from_slice(&(info.len() as u32).to_be_bytes());
        out.extend_from_slice(&flags.to_be_bytes());
        if self.format >= 7 {
            out.resize(out.len().next_multiple_of(16), 0);
        }
        if !self.at_end {
            out.extend_from_slice(&info_stored);
        }
        if self.padding {
            out.resize(out.len().next_multiple_of(16), 0);
        }
        for bytes in &stored {
            out.extend_from_slice(bytes);
        }
        if self.at_end {
            out.extend_from_slice(&info_stored);
        }
        let total = out.len() as i64;
        out[size_at..size_at + 8].copy_from_slice(&total.to_be_bytes());
        out
    }

    /// Where the block table starts, when it is stored plain after the header.
    pub fn info_start(&self) -> usize {
        (8 + 4 + 6 + self.engine.len() + 1 + 8 + 12).next_multiple_of(16)
    }

    /// Where block `index`'s two flag bytes sit, in a plain block table after the header.
    pub fn block_flags_at(&self, index: usize) -> usize {
        self.info_start() + 16 + 4 + index * 10 + 8
    }

    pub fn parse(&self) -> Bundle {
        Bundle::parse(self.build()).expect("a well-formed bundle")
    }
}

pub const TRANSFORM: i32 = 4;
pub const MONO_BEHAVIOUR: i32 = 114;
pub const TEXTURE: i32 = 28;

/// A serialized file's header and object table described field by field.
pub struct SerializedSpec {
    pub version: u32,
    pub big_endian: bool,
    pub type_tree: bool,
    pub data_offset: u64,
    /// Class ids, in type order.
    pub types: Vec<i32>,
    /// Path id, offset from the data, size, type index.
    pub objects: Vec<(i64, i64, u32, i32)>,
}

impl SerializedSpec {
    pub fn standard() -> SerializedSpec {
        SerializedSpec {
            version: 22,
            big_endian: false,
            type_tree: false,
            data_offset: 73_376,
            types: vec![TRANSFORM, MONO_BEHAVIOUR, TEXTURE],
            objects: vec![
                (1, 0, 40, 0),
                (2233, 11_865_872, 516, 1),
                (-5, 11_866_392, 1024, 2),
                (7, 11_867_416, 3, 1),
            ],
        }
    }

    fn metadata(&self) -> Vec<u8> {
        let mut m = Vec::new();
        let int = |m: &mut Vec<u8>, bytes_be: &[u8]| {
            if self.big_endian {
                m.extend_from_slice(bytes_be);
            } else {
                m.extend(bytes_be.iter().rev());
            }
        };
        m.extend_from_slice(b"2021.3.45f2c1\0");
        int(&mut m, &19i32.to_be_bytes());
        m.push(self.type_tree as u8);
        int(&mut m, &(self.types.len() as i32).to_be_bytes());
        for &class_id in &self.types {
            int(&mut m, &class_id.to_be_bytes());
            m.push(0);
            int(&mut m, &(-1i16).to_be_bytes());
            if class_id == MONO_BEHAVIOUR {
                m.extend_from_slice(&[0xaa; 16]);
            }
            m.extend_from_slice(&[0xbb; 16]);
        }
        let start = self.header_len();
        int(&mut m, &(self.objects.len() as i32).to_be_bytes());
        for &(path_id, offset, size, type_index) in &self.objects {
            while !(start + m.len()).is_multiple_of(4) {
                m.push(0);
            }
            int(&mut m, &path_id.to_be_bytes());
            if self.version >= 22 {
                int(&mut m, &offset.to_be_bytes());
            } else {
                int(&mut m, &(offset as u32).to_be_bytes());
            }
            int(&mut m, &size.to_be_bytes());
            int(&mut m, &type_index.to_be_bytes());
        }
        // Externals and the rest follow in a real file; the reader stops before them.
        int(&mut m, &0i32.to_be_bytes());
        m
    }

    pub fn header_len(&self) -> usize {
        if self.version >= 22 { 48 } else { 20 }
    }

    /// The header and metadata, without object bytes.
    pub fn build(&self) -> Vec<u8> {
        let metadata = self.metadata();
        let mut out = Vec::new();
        let old_size = if self.version >= 22 {
            0
        } else {
            metadata.len() as u32
        };
        let old_offset = if self.version >= 22 {
            0
        } else {
            self.data_offset as u32
        };
        out.extend_from_slice(&old_size.to_be_bytes());
        out.extend_from_slice(&0u32.to_be_bytes());
        out.extend_from_slice(&self.version.to_be_bytes());
        out.extend_from_slice(&old_offset.to_be_bytes());
        out.push(self.big_endian as u8);
        out.extend_from_slice(&[0; 3]);
        if self.version >= 22 {
            out.extend_from_slice(&(metadata.len() as u32).to_be_bytes());
            out.extend_from_slice(&0i64.to_be_bytes());
            out.extend_from_slice(&(self.data_offset as i64).to_be_bytes());
            out.extend_from_slice(&0i64.to_be_bytes());
        }
        out.extend_from_slice(&metadata);
        out
    }
}

impl SerializedSpec {
    /// A whole file holding these objects (path id, class id, bytes), each 8-aligned after
    /// the metadata, as a player writes them.
    pub fn with_objects(objects: &[(i64, i32, Vec<u8>)]) -> Vec<u8> {
        let mut types: Vec<i32> = Vec::new();
        for &(_, class_id, _) in objects {
            if !types.contains(&class_id) {
                types.push(class_id);
            }
        }
        let mut spec = SerializedSpec {
            types,
            objects: Vec::new(),
            ..SerializedSpec::standard()
        };
        let mut offset = 0i64;
        for (path_id, class_id, bytes) in objects {
            let index = spec
                .types
                .iter()
                .position(|t| t == class_id)
                .expect("listed") as i32;
            spec.objects
                .push((*path_id, offset, bytes.len() as u32, index));
            offset = (offset as u64 + bytes.len() as u64).next_multiple_of(8) as i64;
        }
        spec.data_offset = 0;
        let head_len = spec.build().len();
        spec.data_offset = head_len.next_multiple_of(16) as u64;
        let mut out = spec.build();
        out.resize(spec.data_offset as usize, 0);
        for (&(_, offset, _, _), (_, _, bytes)) in spec.objects.iter().zip(objects) {
            out.resize(spec.data_offset as usize + offset as usize, 0);
            out.extend_from_slice(bytes);
        }
        out
    }
}

impl BundleSpec {
    /// A bundle of these files (path, bytes, node flags), their bytes one stream cut into
    /// `block_size` blocks of one compression.
    pub fn of_files(
        files: &[(&'static str, Vec<u8>, u32)],
        block_size: usize,
        compression: u32,
    ) -> BundleSpec {
        let mut stream = Vec::new();
        let mut nodes = Vec::new();
        for (path, bytes, flags) in files {
            nodes.push((stream.len() as u64, bytes.len() as u64, *flags, *path));
            stream.extend_from_slice(bytes);
        }
        let blocks = stream
            .chunks(block_size)
            .map(|c| (c.to_vec(), compression))
            .collect();
        BundleSpec {
            blocks,
            nodes,
            ..BundleSpec::standard()
        }
    }
}
