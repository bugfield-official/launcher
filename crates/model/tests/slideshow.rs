use std::time::{Duration, Instant};

use launcher_model::slideshow::Slideshow;

const INTERVAL: Duration = Duration::from_secs(10);

fn s(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

#[test]
fn moves_on_once_the_interval_has_passed() {
    let start = Instant::now();
    let show = Slideshow::new(INTERVAL, start);
    assert!(!show.is_due(start));
    assert_eq!(show.wait(start), INTERVAL);
    assert!(!show.is_due(start + s(9)));
    assert_eq!(show.wait(start + s(9)), s(1));
    assert!(show.is_due(start + INTERVAL));
    assert_eq!(show.wait(start + INTERVAL), Duration::ZERO);
    assert!(show.is_due(start + s(25)));
    assert_eq!(show.wait(start + s(25)), Duration::ZERO);
}

#[test]
fn a_change_counts_from_then() {
    let start = Instant::now();
    let mut show = Slideshow::new(INTERVAL, start);
    show.changed(start + s(8));
    assert!(!show.is_due(start + s(12)));
    assert_eq!(show.wait(start + s(12)), s(6));
    assert!(show.is_due(start + s(18)));
}

#[test]
fn nothing_moves_while_paused() {
    let start = Instant::now();
    let mut show = Slideshow::new(INTERVAL, start);
    show.set_paused(true, start + s(5));
    assert!(show.is_paused());
    assert!(!show.is_due(start + s(60)));
    assert_eq!(show.wait(start + s(60)), INTERVAL);
}

#[test]
fn leaving_starts_the_count_again() {
    let start = Instant::now();
    let mut show = Slideshow::new(INTERVAL, start);
    show.set_paused(true, start + s(5));
    show.set_paused(false, start + s(60));
    assert!(!show.is_paused());
    assert!(!show.is_due(start + s(61)));
    assert_eq!(show.wait(start + s(61)), s(9));
    assert!(show.is_due(start + s(70)));
}

#[test]
fn repeated_pause_or_resume_changes_nothing() {
    let start = Instant::now();
    let mut show = Slideshow::new(INTERVAL, start);
    // Resuming when not paused keeps the count.
    show.set_paused(false, start + s(9));
    assert!(show.is_due(start + INTERVAL));
    // Pausing twice keeps one pause; resuming counts from the resume.
    show.set_paused(true, start + s(1));
    show.set_paused(true, start + s(30));
    show.set_paused(false, start + s(40));
    assert!(!show.is_due(start + s(49)));
    assert!(show.is_due(start + s(50)));
}

#[test]
fn a_time_before_the_last_change_is_not_due() {
    let start = Instant::now() + s(100);
    let show = Slideshow::new(INTERVAL, start);
    let earlier = start - s(50);
    assert!(!show.is_due(earlier));
    assert_eq!(show.wait(earlier), INTERVAL);
}
