//! Against a real OverField client's `launcher_Data/data.unity3d`, named by
//! `OVERFIELD_DATA_UNITY3D` (read only; patched copies stay in memory). Without it these
//! tests say so and pass, as the client is not part of this repository.

use unity::{Bundle, SerializedFile};

const INIT_CONFIG_PATH_ID: i64 = 2233;
const MONO_BEHAVIOUR: i32 = 114;

fn client() -> Option<Bundle> {
    let Some(path) = std::env::var_os("OVERFIELD_DATA_UNITY3D") else {
        eprintln!("OVERFIELD_DATA_UNITY3D is not set: skipped");
        return None;
    };
    let bytes = std::fs::read(&path).unwrap_or_else(|e| panic!("{}: {e}", path.to_string_lossy()));
    Some(Bundle::parse(bytes).expect("the client's bundle parses"))
}

fn table(bundle: &Bundle) -> SerializedFile {
    let node = bundle
        .node("resources.assets")
        .expect("resources.assets")
        .clone();
    let start = bundle.read_node(&node, 0, 48).unwrap();
    let len = SerializedFile::header_len(&start).unwrap();
    SerializedFile::parse(&bundle.read_node(&node, 0, len).unwrap()).unwrap()
}

#[test]
fn reads_the_client_bundle() {
    let Some(bundle) = client() else { return };
    assert_eq!(bundle.engine_version(), "2021.3.45f2c1");
    let names: Vec<_> = bundle.nodes().iter().map(|n| n.path.as_str()).collect();
    for name in [
        "globalgamemanagers.assets",
        "level0",
        "resources.assets",
        "resources.assets.resS",
    ] {
        assert!(names.contains(&name), "{name} in {names:?}");
    }
    let last = bundle
        .nodes()
        .iter()
        .map(|n| n.offset + n.size)
        .max()
        .unwrap();
    assert_eq!(last, bundle.data_len(), "the nodes fill the data");
}

#[test]
fn finds_the_init_config_object() {
    let Some(bundle) = client() else { return };
    let table = table(&bundle);
    assert_eq!(table.version, 22);
    assert_eq!(table.unity_version, "2021.3.45f2c1");
    assert_eq!(table.objects.len(), 2796);
    let object = *table.object(INIT_CONFIG_PATH_ID).unwrap();
    assert_eq!((object.class_id, object.size), (MONO_BEHAVIOUR, 516));
    assert_eq!(
        object.offset, 11_865_872,
        "from the start of resources.assets"
    );
    let node = bundle.node("resources.assets").unwrap().clone();
    let bytes = bundle
        .read_node(&node, object.offset, object.size as usize)
        .unwrap();
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("InitConfigAsset"));
    assert!(text.contains("http://dsp-global-of.inutan.com:18881"));
}

#[test]
fn a_patched_client_reads_back() {
    let Some(bundle) = client() else { return };
    let node = bundle.node("resources.assets").unwrap().clone();
    let object = *table(&bundle).object(INIT_CONFIG_PATH_ID).unwrap();
    let at = node.offset + object.offset;
    let mut bytes = bundle.read(at, object.size as usize).unwrap();
    let marker = b"Bugfield";
    bytes[100..100 + marker.len()].copy_from_slice(marker);

    let patched = Bundle::parse(bundle.patched(at, &bytes).unwrap()).unwrap();
    assert_eq!(patched.read(at, bytes.len()).unwrap(), bytes);
    assert_eq!(patched.nodes(), bundle.nodes());
    // Around the object: a block's worth each side is the same as before.
    let around = 256 * 1024;
    assert_eq!(
        patched.read(at - around, around as usize).unwrap(),
        bundle.read(at - around, around as usize).unwrap()
    );
    let after = at + bytes.len() as u64;
    assert_eq!(
        patched.read(after, around as usize).unwrap(),
        bundle.read(after, around as usize).unwrap()
    );
    // The other nodes' first and last bytes too.
    for n in bundle.nodes().iter().filter(|n| n.size > 0) {
        let edge = n.size.min(4096) as usize;
        assert_eq!(
            patched.read_node(n, 0, edge).unwrap(),
            bundle.read_node(n, 0, edge).unwrap(),
            "{}",
            n.path
        );
        assert_eq!(
            patched.read_node(n, n.size - edge as u64, edge).unwrap(),
            bundle.read_node(n, n.size - edge as u64, edge).unwrap(),
            "{}",
            n.path
        );
    }
    assert_eq!(table(&patched).object(INIT_CONFIG_PATH_ID), Some(&object));
}
