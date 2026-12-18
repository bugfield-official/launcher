//! The log the SDK login keeps: it starts over once it is past its size.

use std::fs;
use std::path::PathBuf;

use sdk_login::start_over_past;

/// A log of `bytes` bytes (None: not there) in a folder of its own, gone with the test.
struct Log(PathBuf);

impl Log {
    fn new(test: &str, bytes: Option<usize>) -> Self {
        let dir = std::env::temp_dir().join(format!("sdk-login-{}-{test}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let log = Log(dir.join("bugfield_login.log"));
        if let Some(n) = bytes {
            fs::write(&log.0, vec![b'x'; n]).unwrap();
        }
        log
    }

    fn size(&self) -> Option<u64> {
        fs::metadata(&self.0).ok().map(|m| m.len())
    }
}

impl Drop for Log {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(self.0.parent().unwrap());
    }
}

#[test]
fn a_log_up_to_its_size_stays() {
    for (test, bytes) in [("empty", 0), ("short", 99), ("exact", 100)] {
        let log = Log::new(test, Some(bytes));
        start_over_past(&log.0, 100).unwrap();
        assert_eq!(log.size(), Some(bytes as u64), "{test}");
    }
}

#[test]
fn a_log_past_its_size_goes() {
    let log = Log::new("long", Some(101));
    start_over_past(&log.0, 100).unwrap();
    assert_eq!(log.size(), None);
}

#[test]
fn no_log_yet_is_fine() {
    let log = Log::new("none", None);
    start_over_past(&log.0, 100).unwrap();
    assert_eq!(log.size(), None);
}
