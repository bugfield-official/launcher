//! UnityFS bundles built by `unity::testing::BundleSpec`: every layout, refusals, reads and
//! patches at block edges.

use unity::testing::{
    AT_END, BundleSpec as Spec, COMBINED, LZ4, LZ4HC, LZMA, NONE, PADDING, SIZE_AT, STREAMED,
};
use unity::{BlockInfo, Bundle, Compression, Error, Format, Node};

fn block(b: &Bundle, index: usize) -> BlockInfo {
    b.blocks().nth(index).expect("the block exists")
}

/// Every layout the reader supports: info compression, place, padding, format.
fn layouts() -> Vec<(String, Spec)> {
    let mut out = Vec::new();
    for info_compression in [NONE, LZ4, LZ4HC] {
        for at_end in [false, true] {
            for padding in [false, true] {
                for format in [6, 7, 8] {
                    let spec = Spec {
                        format,
                        info_compression,
                        at_end,
                        padding,
                        ..Spec::standard()
                    };
                    out.push((format!("format {format}, info {info_compression}, at end {at_end}, padding {padding}"), spec));
                }
            }
        }
    }
    out
}

// ---------------------------------------------------------------- reading

#[test]
fn reads_header_and_directory() {
    let b = Spec::standard().parse();
    assert_eq!(b.engine_version(), "2021.3.45f2c1");
    assert_eq!(b.data_len(), 8096);
    assert_eq!(b.nodes().len(), 2);
    assert_eq!(
        b.node("resources.assets"),
        Some(&Node {
            offset: 0,
            size: 5000,
            flags: 4,
            path: "resources.assets".into()
        })
    );
    assert_eq!(
        b.node("resources.assets.resS").map(|n| n.offset),
        Some(5000)
    );
    assert_eq!(b.node("missing"), None);
}

#[test]
fn every_layout_reads_the_same_stream() {
    for (name, spec) in layouts() {
        let b = Bundle::parse(spec.build()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(b.read(0, 8096).unwrap(), spec.stream(), "{name}");
        assert_eq!(b.nodes().len(), 2, "{name}");
    }
}

#[test]
fn reads_inside_one_block_and_across_blocks() {
    let spec = Spec::standard();
    let b = spec.parse();
    let stream = spec.stream();
    for (offset, len) in [
        (0, 1),
        (10, 100),
        (4095, 1),
        (4095, 2),
        (4096, 1000),
        (4000, 2000),
        (3000, 5000),
        (8095, 1),
        (8096, 0),
        (0, 0),
        (0, 8096),
    ] {
        assert_eq!(
            b.read(offset, len).unwrap(),
            stream[offset as usize..offset as usize + len],
            "{offset}+{len}"
        );
    }
}

#[test]
fn reads_past_the_end_are_refused() {
    let b = Spec::standard().parse();
    assert_eq!(
        b.read(8096, 1),
        Err(Error::OutOfRange {
            start: 8096,
            end: 8097,
            len: 8096
        })
    );
    assert_eq!(
        b.read(8000, 97),
        Err(Error::OutOfRange {
            start: 8000,
            end: 8097,
            len: 8096
        })
    );
    assert!(
        matches!(b.read(u64::MAX, 2), Err(Error::OutOfRange { .. })),
        "no overflow"
    );
}

#[test]
fn reads_within_a_node() {
    let spec = Spec::standard();
    let b = spec.parse();
    let res = b.node("resources.assets.resS").unwrap().clone();
    assert_eq!(b.read_node(&res, 0, 10).unwrap(), spec.stream()[5000..5010]);
    assert_eq!(
        b.read_node(&res, 3086, 10).unwrap(),
        spec.stream()[8086..8096]
    );
    assert_eq!(
        b.read_node(&res, 3090, 10),
        Err(Error::OutOfRange {
            start: 3090,
            end: 3100,
            len: 3096
        })
    );
    let assets = b.node("resources.assets").unwrap().clone();
    assert!(
        b.read_node(&assets, 4999, 2).is_err(),
        "a node read stops at the node's end, not the data's"
    );
}

#[test]
fn an_empty_bundle_has_no_data() {
    let spec = Spec {
        blocks: vec![],
        nodes: vec![],
        ..Spec::standard()
    };
    let b = spec.parse();
    assert_eq!(b.data_len(), 0);
    assert_eq!(b.read(0, 0).unwrap(), Vec::<u8>::new());
    assert!(b.read(0, 1).is_err());
}

#[test]
fn an_empty_block_between_others_is_passed_over() {
    let mut spec = Spec::standard();
    spec.blocks.insert(1, (Vec::new(), NONE));
    let b = spec.parse();
    assert_eq!(b.read(4000, 200).unwrap(), spec.stream()[4000..4200]);
    let after = Bundle::parse(b.patched(4000, &[9; 200]).unwrap()).unwrap();
    assert_eq!(block(&after, 1).uncompressed, 0);
    assert_eq!(after.read(4000, 200).unwrap(), vec![9; 200]);
}

#[test]
fn an_lzma_block_fails_only_when_read() {
    // The middle block is stored plain; its flags then claim LZMA, which is not read.
    let spec = Spec {
        info_compression: NONE,
        ..Spec::standard()
    };
    let mut bytes = spec.build();
    bytes[spec.block_flags_at(1) + 1] = LZMA as u8 | STREAMED as u8;
    let b = Bundle::parse(bytes).unwrap();
    assert_eq!(
        b.read(0, 4096).unwrap(),
        spec.stream()[..4096],
        "other blocks still read"
    );
    assert_eq!(b.read(5096, 3000).unwrap(), spec.stream()[5096..]);
    assert!(matches!(b.read(4096, 1), Err(Error::Unsupported { .. })));
    assert!(matches!(
        b.patched(4000, &[0; 200]),
        Err(Error::Unsupported { .. })
    ));
}

// ---------------------------------------------------------------- refusals

#[test]
fn not_a_bundle() {
    let mut bytes = Spec::standard().build();
    bytes[0] = b'X';
    assert!(matches!(
        Bundle::parse(bytes),
        Err(Error::Invalid {
            format: Format::Bundle,
            ..
        })
    ));
    assert!(matches!(
        Bundle::parse(b"UnityWeb\0".to_vec()),
        Err(Error::Invalid { .. })
    ));
    assert!(matches!(
        Bundle::parse(Vec::new()),
        Err(Error::Truncated {
            what: "signature",
            ..
        })
    ));
}

#[test]
fn formats_outside_6_to_8_are_unsupported() {
    for format in [0, 5, 9, 100] {
        let mut bytes = Spec::standard().build();
        bytes[8..12].copy_from_slice(&u32::to_be_bytes(format));
        assert!(
            matches!(Bundle::parse(bytes), Err(Error::Unsupported { .. })),
            "format {format}"
        );
    }
}

#[test]
fn the_size_field_must_match_the_file() {
    let mut bytes = Spec::standard().build();
    bytes.push(0);
    assert!(
        matches!(Bundle::parse(bytes), Err(Error::Invalid { .. })),
        "one byte too many"
    );
    let mut bytes = Spec::standard().build();
    bytes.pop();
    assert!(
        matches!(Bundle::parse(bytes), Err(Error::Invalid { .. })),
        "one byte short"
    );
}

#[test]
fn a_cut_header_is_truncated() {
    let bytes = Spec::standard().build();
    for len in [8, 12, 30, 40, 48] {
        let mut cut = bytes[..len].to_vec();
        if len >= SIZE_AT + 8 {
            cut[SIZE_AT..SIZE_AT + 8].copy_from_slice(&(len as i64).to_be_bytes());
        }
        assert!(Bundle::parse(cut).is_err(), "cut at {len}");
    }
}

#[test]
fn padding_flag_on_old_engines_means_encryption() {
    for (engine, ok) in [
        ("2019.4.40f1", false),
        ("2020.3.33f1", false),
        ("2020.3.34f1", true),
        ("2021.3.1f1", false),
        ("2021.3.2f1", true),
        ("2021.3.45f2c1", true),
        ("2022.1.0f1", false),
        ("2022.1.1f1", true),
        ("2023.2.0f1", true),
        ("6000.0.1f1", true),
    ] {
        let spec = Spec {
            engine,
            ..Spec::standard()
        };
        assert_eq!(Bundle::parse(spec.build()).is_ok(), ok, "{engine}");
        let spec = Spec {
            engine,
            padding: false,
            ..Spec::standard()
        };
        assert!(
            Bundle::parse(spec.build()).is_ok(),
            "{engine} without the flag"
        );
    }
}

#[test]
fn blocks_longer_than_the_file_are_invalid() {
    let spec = Spec {
        info_compression: NONE,
        ..Spec::standard()
    };
    let mut bytes = spec.build();
    let size_at = spec.block_flags_at(2) - 4;
    bytes[size_at..size_at + 4].copy_from_slice(&u32::to_be_bytes(1_000_000));
    assert!(matches!(Bundle::parse(bytes), Err(Error::Invalid { .. })));
}

#[test]
fn a_node_past_the_data_is_invalid() {
    for (offset, size) in [(0, 8097), (8000, 97), (8096, 1)] {
        let spec = Spec {
            nodes: vec![(offset, size, 0, "x")],
            ..Spec::standard()
        };
        assert!(
            matches!(Bundle::parse(spec.build()), Err(Error::Invalid { .. })),
            "{offset}+{size}"
        );
    }
    let spec = Spec {
        nodes: vec![(8096, 0, 0, "empty at the end")],
        ..Spec::standard()
    };
    assert!(Bundle::parse(spec.build()).is_ok());
}

#[test]
fn a_corrupt_lz4_block_fails_to_decompress() {
    let spec = Spec {
        info_compression: NONE,
        ..Spec::standard()
    };
    let mut bytes = spec.build();
    let first = spec.parse().stored_block(0).unwrap()[..20].to_vec();
    let at = bytes.windows(20).position(|w| w == first).unwrap();
    bytes[at..at + 20].fill(0xff);
    let b = Bundle::parse(bytes).unwrap();
    assert!(matches!(
        b.read(0, 10),
        Err(Error::Decompress { block: 0, .. })
    ));
    assert_eq!(
        b.read(4096, 10).unwrap(),
        spec.stream()[4096..4106],
        "other blocks still read"
    );
}

#[test]
fn a_corrupt_blocks_info_is_invalid() {
    let spec = Spec::standard();
    let mut bytes = spec.build();
    let at = spec.info_start();
    bytes[at..at + 12].fill(0xff);
    assert!(Bundle::parse(bytes).is_err());
}

// ---------------------------------------------------------------- patching

fn patch_and_check(spec: &Spec, offset: u64, replacement: &[u8]) -> Bundle {
    let before = spec.parse();
    let patched = Bundle::parse(before.patched(offset, replacement).unwrap()).unwrap();
    let mut want = spec.stream();
    want[offset as usize..offset as usize + replacement.len()].copy_from_slice(replacement);
    assert_eq!(
        patched.read(0, want.len()).unwrap(),
        want,
        "the whole stream, patched at {offset}"
    );
    assert_eq!(patched.nodes(), before.nodes());
    assert_eq!(patched.engine_version(), before.engine_version());
    patched
}

#[test]
fn patches_inside_one_block() {
    let spec = Spec::standard();
    let p = patch_and_check(&spec, 100, b"Bugfield");
    assert_eq!(
        block(&p, 0).compression(),
        Compression::None,
        "the patched block is stored plain"
    );
    assert_eq!(block(&p, 0).compressed, 4096);
    assert_eq!(
        block(&p, 0).flags & !0x3f,
        STREAMED,
        "other block flags are kept"
    );
}

#[test]
fn patches_across_a_block_boundary() {
    let spec = Spec::standard();
    let p = patch_and_check(&spec, 4090, &[0xab; 20]);
    assert_eq!(block(&p, 0).compression(), Compression::None);
    assert_eq!(block(&p, 1).compression(), Compression::None);
    assert_eq!(block(&p, 2).compression(), Compression::Lz4, "untouched");
}

#[test]
fn patches_at_the_edges_of_blocks_and_data() {
    let spec = Spec::standard();
    for (offset, len) in [
        (0, 1),
        (4095, 1),
        (4096, 1),
        (5095, 1),
        (5096, 1),
        (8095, 1),
        (0, 8096),
        (4096, 1000),
    ] {
        patch_and_check(&spec, offset, &vec![0x5a; len]);
    }
}

#[test]
fn untouched_blocks_are_copied_byte_for_byte() {
    let spec = Spec::standard();
    let before = spec.parse();
    let after = Bundle::parse(before.patched(4500, b"xyz").unwrap()).unwrap();
    for i in [0, 2] {
        assert_eq!(block(&before, i), block(&after, i), "block {i}");
        assert_eq!(before.stored_block(i), after.stored_block(i), "block {i}");
    }
}

#[test]
fn every_layout_survives_a_patch() {
    for (name, spec) in layouts() {
        let before = Bundle::parse(spec.build()).unwrap();
        let bytes = before
            .patched(4000, &[1; 300])
            .unwrap_or_else(|e| panic!("{name}: {e}"));
        let after = Bundle::parse(bytes.clone()).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert_eq!(
            i64::from_be_bytes(bytes[SIZE_AT..SIZE_AT + 8].try_into().unwrap()),
            bytes.len() as i64,
            "{name}: size field"
        );
        assert_eq!(after.flags() & AT_END, before.flags() & AT_END, "{name}");
        assert_eq!(after.flags() & PADDING, before.flags() & PADDING, "{name}");
        assert_eq!(
            after.flags() & COMBINED,
            before.flags() & COMBINED,
            "{name}"
        );
        assert_eq!(
            after.flags() & 0x3f,
            0,
            "{name}: the block info is written plain"
        );
        assert_eq!(after.format(), before.format(), "{name}");
        assert_eq!(after.data_hash(), before.data_hash(), "{name}");
        let mut want = spec.stream();
        want[4000..4300].fill(1);
        assert_eq!(after.read(0, want.len()).unwrap(), want, "{name}");
    }
}

#[test]
fn patching_twice_keeps_both_changes() {
    let spec = Spec::standard();
    let once = Bundle::parse(spec.parse().patched(10, b"first").unwrap()).unwrap();
    let twice = Bundle::parse(once.patched(6000, b"second").unwrap()).unwrap();
    assert_eq!(twice.read(10, 5).unwrap(), b"first");
    assert_eq!(twice.read(6000, 6).unwrap(), b"second");
    let again = Bundle::parse(twice.patched(10, b"FIRST").unwrap()).unwrap();
    assert_eq!(
        again.read(10, 5).unwrap(),
        b"FIRST",
        "a plain block patches again"
    );
}

#[test]
fn an_empty_patch_changes_no_data() {
    let spec = Spec::standard();
    let b = spec.parse();
    let after = Bundle::parse(b.patched(100, &[]).unwrap()).unwrap();
    assert_eq!(after.read(0, 8096).unwrap(), spec.stream());
    assert!(after.blocks().eq(b.blocks()), "no block was rewritten");
}

#[test]
fn patches_past_the_end_are_refused() {
    let b = Spec::standard().parse();
    assert!(matches!(
        b.patched(8090, &[0; 7]),
        Err(Error::OutOfRange { .. })
    ));
    assert!(matches!(
        b.patched(9000, &[0]),
        Err(Error::OutOfRange { .. })
    ));
    assert!(matches!(
        b.patched(u64::MAX, &[0, 0]),
        Err(Error::OutOfRange { .. })
    ));
}
