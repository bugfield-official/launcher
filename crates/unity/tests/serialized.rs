//! Serialized files built by `unity::testing::SerializedSpec`: every supported version and
//! byte order, and refusals.

use unity::testing::{MONO_BEHAVIOUR, SerializedSpec as Spec, TEXTURE, TRANSFORM};
use unity::{Error, ObjectInfo, SerializedFile};

fn parse(spec: &Spec) -> SerializedFile {
    SerializedFile::parse(&spec.build()).expect("a well-formed file")
}

#[test]
fn reads_the_object_table() {
    let f = parse(&Spec::standard());
    assert_eq!(f.version, 22);
    assert_eq!(f.unity_version, "2021.3.45f2c1");
    assert_eq!(
        f.objects,
        vec![
            ObjectInfo {
                path_id: 1,
                offset: 73_376,
                size: 40,
                class_id: TRANSFORM
            },
            ObjectInfo {
                path_id: 2233,
                offset: 73_376 + 11_865_872,
                size: 516,
                class_id: MONO_BEHAVIOUR
            },
            ObjectInfo {
                path_id: -5,
                offset: 73_376 + 11_866_392,
                size: 1024,
                class_id: TEXTURE
            },
            ObjectInfo {
                path_id: 7,
                offset: 73_376 + 11_867_416,
                size: 3,
                class_id: MONO_BEHAVIOUR
            },
        ]
    );
}

/// Each object's size field is where the table holds it, in the file's byte order: written
/// there, the size reads back as written and nothing else in the table changes.
#[test]
fn an_objects_size_field_is_where_the_table_holds_it() {
    for version in 17..=22 {
        for big_endian in [false, true] {
            let spec = Spec {
                version,
                big_endian,
                ..Spec::standard()
            };
            let mut bytes = spec.build();
            let f = SerializedFile::parse(&bytes).unwrap();
            let at = f.size_field(2233).expect("a field") as usize;
            bytes[at..at + 4].copy_from_slice(&f.encode_u32(512));
            let changed = SerializedFile::parse(&bytes).unwrap();
            let mut expected = f.objects.clone();
            expected[1].size = 512;
            assert_eq!(changed.objects, expected, "v{version} big {big_endian}");
        }
    }
    assert_eq!(parse(&Spec::standard()).size_field(99), None);
}

#[test]
fn finds_objects_by_id_and_class() {
    let f = parse(&Spec::standard());
    assert_eq!(f.object(2233).map(|o| o.size), Some(516));
    assert_eq!(f.object(-5).map(|o| o.class_id), Some(TEXTURE));
    assert_eq!(f.object(99), None);
    assert_eq!(
        f.of_class(MONO_BEHAVIOUR)
            .map(|o| o.path_id)
            .collect::<Vec<_>>(),
        vec![2233, 7]
    );
    assert_eq!(f.of_class(1).count(), 0);
}

#[test]
fn every_supported_version_and_byte_order() {
    for version in 17..=22 {
        for big_endian in [false, true] {
            let spec = Spec {
                version,
                big_endian,
                ..Spec::standard()
            };
            let f = SerializedFile::parse(&spec.build())
                .unwrap_or_else(|e| panic!("v{version} big {big_endian}: {e}"));
            assert_eq!(f.version, version);
            assert_eq!(f.objects.len(), 4, "v{version} big {big_endian}");
            assert_eq!(
                f.object(2233).unwrap().offset,
                73_376 + 11_865_872,
                "v{version} big {big_endian}"
            );
            assert_eq!(f.object(-5).unwrap().class_id, TEXTURE);
        }
    }
}

#[test]
fn header_len_covers_the_metadata() {
    for version in [21, 22] {
        let spec = Spec {
            version,
            ..Spec::standard()
        };
        let bytes = spec.build();
        let len = SerializedFile::header_len(&bytes[..48]).unwrap();
        assert_eq!(len, bytes.len(), "v{version}");
        assert!(SerializedFile::parse(&bytes[..len]).is_ok());
        assert!(matches!(
            SerializedFile::parse(&bytes[..len - 1]),
            Err(Error::Truncated {
                what: "metadata",
                ..
            })
        ));
    }
}

#[test]
fn an_empty_table() {
    let f = parse(&Spec {
        types: vec![],
        objects: vec![],
        ..Spec::standard()
    });
    assert!(f.objects.is_empty());
}

#[test]
fn versions_outside_17_to_22_are_unsupported() {
    for version in [9u32, 15, 16, 23, 24] {
        let mut bytes = Spec::standard().build();
        bytes[8..12].copy_from_slice(&version.to_be_bytes());
        assert!(
            matches!(
                SerializedFile::parse(&bytes),
                Err(Error::Unsupported { .. })
            ),
            "v{version}"
        );
        assert!(SerializedFile::header_len(&bytes).is_err());
    }
}

#[test]
fn type_trees_are_unsupported() {
    let spec = Spec {
        type_tree: true,
        ..Spec::standard()
    };
    assert!(matches!(
        SerializedFile::parse(&spec.build()),
        Err(Error::Unsupported { .. })
    ));
}

#[test]
fn a_bad_byte_order_flag_is_invalid() {
    let mut bytes = Spec::standard().build();
    bytes[16] = 2;
    assert!(matches!(
        SerializedFile::parse(&bytes),
        Err(Error::Invalid { .. })
    ));
}

#[test]
fn an_object_of_an_unknown_type_is_invalid() {
    for bad in [3, 99, -1] {
        let mut spec = Spec::standard();
        spec.objects[1].3 = bad;
        assert!(
            matches!(
                SerializedFile::parse(&spec.build()),
                Err(Error::Invalid { .. })
            ),
            "type {bad}"
        );
    }
}

#[test]
fn negative_counts_and_offsets_are_invalid() {
    let mut spec = Spec::standard();
    spec.objects[0].1 = -1;
    assert!(
        matches!(
            SerializedFile::parse(&spec.build()),
            Err(Error::Invalid { .. })
        ),
        "negative offset"
    );

    let spec = Spec::standard();
    let mut bytes = spec.build();
    // The type count follows the version string, platform and type tree flag.
    let at = 48 + 14 + 4 + 1;
    bytes[at..at + 4].copy_from_slice(&(-1i32).to_le_bytes());
    assert!(
        matches!(SerializedFile::parse(&bytes), Err(Error::Invalid { .. })),
        "negative type count"
    );
}

#[test]
fn a_cut_file_is_truncated() {
    let bytes = Spec::standard().build();
    for len in [0, 10, 19, 47] {
        assert!(
            matches!(
                SerializedFile::parse(&bytes[..len]),
                Err(Error::Truncated { .. })
            ),
            "cut at {len}"
        );
    }
}
