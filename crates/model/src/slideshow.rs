//! When the news banner moves on by itself: after a set time without a change, never while the
//! player has the pointer on it, and counting again from any change the player makes.

use std::time::{Duration, Instant};

#[derive(Debug, Clone)]
pub struct Slideshow {
    interval: Duration,
    since: Instant,
    paused: bool,
}

impl Slideshow {
    pub fn new(interval: Duration, now: Instant) -> Self {
        Slideshow {
            interval,
            since: now,
            paused: false,
        }
    }

    /// Paused while the pointer is on the banner; the count starts again when it leaves.
    pub fn set_paused(&mut self, paused: bool, now: Instant) {
        if self.paused && !paused {
            self.since = now;
        }
        self.paused = paused;
    }

    pub fn is_paused(&self) -> bool {
        self.paused
    }

    /// The banner changed (by the player or by the show): count from now.
    pub fn changed(&mut self, now: Instant) {
        self.since = now;
    }

    /// Time to move on.
    pub fn is_due(&self, now: Instant) -> bool {
        !self.paused && now.saturating_duration_since(self.since) >= self.interval
    }

    /// How long to wait before looking again: until the next change is due, or a whole
    /// interval while paused.
    pub fn wait(&self, now: Instant) -> Duration {
        if self.paused {
            return self.interval;
        }
        self.interval
            .saturating_sub(now.saturating_duration_since(self.since))
    }
}
