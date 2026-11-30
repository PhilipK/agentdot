//! A session's mood and how full its belly is. Purely for show: the mood never changes what a status
//! looks like, and drifts back to content on its own.

use serde::{Deserialize, Serialize};

/// Cheer a critter starts with and drifts back to.
const REST: f32 = 0.55;
/// Time for a swing in cheer to fade to about a third.
const FADE_MS: f32 = 45.0 * 60_000.0;
/// Answering a question this fast cheers the critter up. Slower answers cost nothing.
const QUICK_MS: u64 = 60_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mood {
    Cheerful,
    Content,
    Grumpy,
}

/// Something that happened to a session, as its critter takes it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// A finished turn.
    Meal,
    /// A finished turn that also finished the task list.
    Treat,
    /// The user answered its question after this many millis.
    Answered(u64),
    /// The turn failed.
    Failed,
    /// Auto mode refused a tool call.
    Denied,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pet {
    /// 0 to 1 as of `at`; read it through `cheer`.
    pub(super) cheer: f32,
    /// Unix millis `cheer` was last set.
    pub(super) at: u64,
    /// Percent of the context window in use, when the status line said.
    pub context: Option<u8>,
    /// Unix millis of the last compaction, for the burp.
    #[serde(skip)]
    pub burped: u64,
}

impl Default for Pet {
    fn default() -> Self {
        Pet { cheer: REST, at: 0, context: None, burped: 0 }
    }
}

impl Pet {
    /// Cheer now, faded towards content since it last changed.
    pub fn cheer(&self, now: u64) -> f32 {
        let fade = (-(now.saturating_sub(self.at) as f32) / FADE_MS).exp();
        REST + (self.cheer - REST) * fade
    }

    pub fn mood(&self, now: u64) -> Mood {
        match self.cheer(now) {
            c if c >= 0.72 => Mood::Cheerful,
            c if c <= 0.36 => Mood::Grumpy,
            _ => Mood::Content,
        }
    }

    pub fn feel(&mut self, moment: Moment, now: u64) {
        let by = match moment {
            Moment::Meal => 0.1,
            Moment::Treat => 0.25,
            Moment::Answered(ms) if ms <= QUICK_MS => 0.1,
            Moment::Answered(_) => return,
            Moment::Failed => -0.3,
            Moment::Denied => -0.1,
        };
        self.cheer = (self.cheer(now) + by).clamp(0.0, 1.0);
        self.at = now;
    }

    /// The context was compacted: the belly empties, its new size unknown until the next status
    /// line update.
    pub fn burp(&mut self, now: u64) {
        self.context = None;
        self.burped = now;
    }

    /// How round the belly is, 0 to 1. Flat until 20% of the context is used.
    pub fn belly(&self) -> f32 {
        self.context.map_or(0.0, |c| ((c as f32 - 20.0) / 70.0).clamp(0.0, 1.0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mood_swings_and_fades_back() {
        let mut p = Pet::default();
        assert_eq!(p.mood(0), Mood::Content);
        p.feel(Moment::Treat, 1_000);
        assert_eq!(p.mood(1_000), Mood::Cheerful);
        assert_eq!(p.mood(1_000 + 3 * 3_600_000), Mood::Content);
        let mut p = Pet::default();
        p.feel(Moment::Failed, 1_000);
        assert_eq!(p.mood(1_000), Mood::Grumpy);
        assert_eq!(p.mood(1_000 + 3 * 3_600_000), Mood::Content);
    }

    #[test]
    fn slow_answers_never_cost_anything() {
        let mut p = Pet::default();
        p.feel(Moment::Answered(8 * 3_600_000), 1_000);
        assert_eq!(p, Pet::default());
        p.feel(Moment::Answered(5_000), 1_000);
        assert!(p.cheer(1_000) > REST);
    }

    #[test]
    fn cheer_stays_in_range() {
        let mut p = Pet::default();
        (0..20).for_each(|_| p.feel(Moment::Treat, 5));
        assert_eq!(p.cheer(5), 1.0);
        (0..20).for_each(|_| p.feel(Moment::Failed, 5));
        assert_eq!(p.cheer(5), 0.0);
    }

    #[test]
    fn belly_follows_context_and_empties_on_burp() {
        let mut p = Pet::default();
        assert_eq!(p.belly(), 0.0);
        p.context = Some(10);
        assert_eq!(p.belly(), 0.0);
        p.context = Some(55);
        assert!((p.belly() - 0.5).abs() < 0.01);
        p.context = Some(100);
        assert_eq!(p.belly(), 1.0);
        p.burp(9);
        assert_eq!((p.belly(), p.burped), (0.0, 9));
    }
}
