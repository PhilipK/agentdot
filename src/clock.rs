//! What time it is, for the overlay. A demo core can stop its clock, so that the same scene always
//! draws the same frame.

use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// Unix millis now.
pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_millis() as u64)
}

pub enum Clock {
    Running,
    /// Always the same moment, as an instant and in unix millis.
    Stopped(Instant, u64),
}

impl Clock {
    /// A clock that always says `ms`.
    pub fn stopped(ms: u64) -> Clock {
        Clock::Stopped(Instant::now(), ms)
    }

    pub fn now(&self) -> Instant {
        match self {
            Clock::Running => Instant::now(),
            Clock::Stopped(at, _) => *at,
        }
    }

    /// Unix millis now.
    pub fn now_ms(&self) -> u64 {
        match self {
            Clock::Running => now_ms(),
            Clock::Stopped(_, ms) => *ms,
        }
    }

    /// Time gone by since `at`.
    pub fn since(&self, at: Instant) -> Duration {
        self.now().saturating_duration_since(at)
    }
}
