//! What a working session is seen to be at. Several tool calls can start within a blink, so each
//! stays in its hands long enough to be seen before what came last takes its place.

use super::Busy;

/// How long something stays in hand at least.
const HOLD_MS: u64 = 800;
/// How long it takes to come up.
const RISE_MS: f32 = 220.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct Hands {
    on: Busy,
    /// Unix millis it was taken up.
    at: u64,
    /// What comes once that has been seen.
    next: Busy,
}

impl Hands {
    fn at_time(self, now: u64) -> Hands {
        let seen = self.at + HOLD_MS;
        if self.next != self.on && now >= seen { Hands { on: self.next, at: seen, next: self.next } } else { self }
    }

    /// The session is up to `busy` from `now` on.
    pub(super) fn turn_to(&mut self, busy: Busy, now: u64) {
        *self = self.at_time(now);
        self.next = busy;
        if busy != self.on && now >= self.at + HOLD_MS {
            *self = Hands { on: busy, at: now, next: busy };
        }
    }

    /// What one that is up to `busy` is seen to be at, and how far up that is, 0 to 1.
    pub(super) fn seen(self, busy: Busy, now: u64) -> (Busy, f32) {
        let h = self.at_time(now);
        // Not told of, such as when it is stuck.
        if busy != h.next {
            return (busy, 1.0);
        }
        (h.on, (now.saturating_sub(h.at) as f32 / RISE_MS).min(1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn short_tool_calls_stay_in_sight() {
        let mut h = Hands::default();
        h.turn_to(Busy::Run, 10_000);
        assert_eq!(h.seen(Busy::Run, 10_000), (Busy::Run, 0.0));
        assert_eq!(h.seen(Busy::Run, 10_500), (Busy::Run, 1.0));
        // Three more in no time: the last one takes over once the first was seen.
        h.turn_to(Busy::Read, 10_100);
        h.turn_to(Busy::Search, 10_150);
        h.turn_to(Busy::Read, 10_200);
        assert_eq!(h.seen(Busy::Read, 10_700), (Busy::Run, 1.0));
        assert_eq!(h.seen(Busy::Read, 10_800), (Busy::Read, 0.0));
        // The same again takes it up from where it is.
        h.turn_to(Busy::Read, 11_500);
        assert_eq!(h.seen(Busy::Read, 11_500), (Busy::Read, 1.0));
        // Later ones do not wait.
        h.turn_to(Busy::Write, 20_000);
        assert_eq!(h.seen(Busy::Write, 20_000), (Busy::Write, 0.0));
        // And whatever it was not told of is just there.
        assert_eq!(h.seen(Busy::Quiet, 20_000), (Busy::Quiet, 1.0));
        assert_eq!(Hands::default().seen(Busy::Think, 5).0, Busy::Think);
    }
}
