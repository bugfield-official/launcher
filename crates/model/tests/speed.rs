//! The player's download limit: what they type, how it is saved, and the pace it keeps.

use std::time::{Duration, Instant};

use launcher_model::speed::{DownloadLimit, SpeedLimit};

const MB: u64 = 1024 * 1024;

#[test]
fn a_limit_is_typed_in_mb_a_second() {
    for (text, bytes) in [
        ("5", 5 * MB),
        (" 5 ", 5 * MB),
        ("2.5", 5 * MB / 2),
        ("2,5", 5 * MB / 2),
        ("0.5", MB / 2),
        ("1000", 1000 * MB),
    ] {
        let limit = DownloadLimit::parse(text).unwrap_or_else(|| panic!("{text:?}"));
        assert_eq!(limit.bytes(), bytes, "{text:?}");
    }
}

#[test]
fn what_is_no_limit_is_refused() {
    let refused = [
        "", " ", "fast", "5 MB", "0", "-5", "0.49", "1000.1", "1e9", "NaN", "inf", "1.2.3",
        "1,000.5",
    ];
    for text in refused {
        assert_eq!(DownloadLimit::parse(text), None, "{text:?}");
    }
}

#[test]
fn a_limit_reads_back_as_typed() {
    for text in ["5", "2.5", "0.5", "0.7", "12.25", "100", "1000"] {
        let limit = DownloadLimit::parse(text).unwrap();
        assert_eq!(limit.text(), text);
        assert_eq!(DownloadLimit::parse(&limit.text()), Some(limit));
    }
    assert_eq!(DownloadLimit::default().text(), "5");
    assert_eq!(DownloadLimit::LEAST.text(), "0.5");
    assert_eq!(DownloadLimit::MOST.text(), "1000");
}

#[test]
fn a_saved_limit_stays_in_range() {
    assert_eq!(u64::from(DownloadLimit::default()), 5 * 1024);
    assert_eq!(DownloadLimit::from(5 * 1024), DownloadLimit::default());
    assert_eq!(DownloadLimit::from(0), DownloadLimit::LEAST);
    assert_eq!(DownloadLimit::from(u64::MAX), DownloadLimit::MOST);
}

#[test]
fn without_a_limit_nothing_waits() {
    let now = Instant::now();
    let speed = SpeedLimit::default();
    assert_eq!(speed.came(u64::MAX, now), Duration::ZERO);
    speed.set(Some(0));
    assert_eq!(speed.came(MB, now), Duration::ZERO);
    speed.set(Some(1));
    speed.set(None);
    assert_eq!(speed.came(MB, now), Duration::ZERO);
}

/// Four downloads side by side, each waiting as told, get the limit between them.
#[test]
fn downloads_at_once_share_the_limit() {
    let begun = Instant::now();
    let speed = SpeedLimit::default();
    speed.set(Some(MB));
    let mut ready = [begun; 4];
    for _ in 0..160 {
        let next = ready.iter_mut().min().unwrap();
        *next += speed.came(64 * 1024, *next);
    }
    let took = *ready.iter().max().unwrap() - begun;
    assert!(
        took.abs_diff(Duration::from_secs(10)) < Duration::from_millis(1),
        "10 MB at 1 MB a second took {took:?}"
    );
}

#[test]
fn a_new_limit_counts_at_once() {
    let now = Instant::now();
    let speed = SpeedLimit::default();
    speed.set(Some(MB));
    assert_eq!(speed.came(8 * MB, now), Duration::from_secs(8));
    speed.set(Some(2 * MB));
    assert_eq!(speed.came(2 * MB, now), Duration::from_secs(1));
}

/// A wait that ends late is made up for; a long silence is not.
#[test]
fn only_a_short_delay_is_made_up_for() {
    let begun = Instant::now();
    let speed = SpeedLimit::default();
    speed.set(Some(MB));
    assert_eq!(speed.came(MB, begun), Duration::from_secs(1));
    let late = begun + Duration::from_millis(1020);
    assert_eq!(speed.came(MB, late), Duration::from_millis(980));
    let much_later = begun + Duration::from_secs(60);
    assert_eq!(speed.came(MB, much_later), Duration::from_millis(950));
}
