//! Flowers for what got done: one for each finished turn, a larger one for a finished task list, and
//! one in the color of its coat for an animal that said goodbye.

use super::Animal;
use serde::{Deserialize, Serialize};

/// After this long with nothing new it was night, and the next day starts with bare grass.
const NIGHT_MS: u64 = 6 * 3_600_000;
/// More than any meadow has room for.
const MOST: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Bloom {
    Turn,
    Tasks,
    Farewell(Animal),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Flower {
    pub bloom: Bloom,
    /// Unix millis it was planted.
    pub at: u64,
}

/// A day's flowers, in the order they were planted.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Garden(Vec<Flower>);

impl Garden {
    pub fn plant(&mut self, bloom: Bloom, now: u64) {
        if self.flowers(now).is_empty() {
            self.0.clear();
        }
        self.0.push(Flower { bloom, at: now });
        let over = self.0.len().saturating_sub(MOST);
        self.0.drain(..over);
    }

    /// Those that stand now.
    pub fn flowers(&self, now: u64) -> &[Flower] {
        match self.0.last() {
            Some(last) if now.saturating_sub(last.at) < NIGHT_MS => &self.0,
            _ => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const HOUR: u64 = 3_600_000;

    #[test]
    fn a_garden_grows_over_the_day_and_starts_over_after_the_night() {
        let mut g = Garden::default();
        assert!(g.flowers(0).is_empty());
        g.plant(Bloom::Turn, HOUR);
        g.plant(Bloom::Tasks, 4 * HOUR);
        g.plant(Bloom::Farewell(Animal::Owl), 9 * HOUR);
        assert_eq!(g.flowers(10 * HOUR).len(), 3);
        assert!(g.flowers(16 * HOUR).is_empty());
        g.plant(Bloom::Turn, 20 * HOUR);
        assert_eq!(g.flowers(20 * HOUR), [Flower { bloom: Bloom::Turn, at: 20 * HOUR }]);
        let back: Garden = serde_json::from_str(&serde_json::to_string(&g).unwrap()).unwrap();
        assert_eq!(back, g);
    }

    #[test]
    fn the_oldest_flowers_make_room() {
        let mut g = Garden::default();
        (0..MOST as u64 + 5).for_each(|i| g.plant(Bloom::Turn, i));
        let flowers = g.flowers(MOST as u64 + 5);
        assert_eq!((flowers.len(), flowers[0].at), (MOST, 5));
    }
}
