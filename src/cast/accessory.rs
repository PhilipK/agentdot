//! What animals wear to be told apart.

use serde::{Deserialize, Serialize};

/// Tells sessions of the same animal apart. Going plain is one of the looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accessory {
    #[default]
    Plain,
    Scarf,
    Bow,
    Glasses,
    TopHat,
    Headphones,
    Balloon,
    Eyepatch,
    Cape,
    Flower,
    Crown,
    Headband,
}

impl Accessory {
    pub const ALL: [Accessory; 12] = [
        Accessory::Plain,
        Accessory::Scarf,
        Accessory::Bow,
        Accessory::Glasses,
        Accessory::TopHat,
        Accessory::Headphones,
        Accessory::Balloon,
        Accessory::Eyepatch,
        Accessory::Cape,
        Accessory::Flower,
        Accessory::Crown,
        Accessory::Headband,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Accessory::Plain => "plain",
            Accessory::Scarf => "scarf",
            Accessory::Bow => "bow",
            Accessory::Glasses => "glasses",
            Accessory::TopHat => "top hat",
            Accessory::Headphones => "headphones",
            Accessory::Balloon => "balloon",
            Accessory::Eyepatch => "eyepatch",
            Accessory::Cape => "cape",
            Accessory::Flower => "flower",
            Accessory::Crown => "crown",
            Accessory::Headband => "headband",
        }
    }

    /// One of the least worn (so an unworn one while any is left), chosen by `seed`, never one of `banned`.
    pub fn pick(worn: &[Accessory], seed: u64, banned: &[Accessory]) -> Accessory {
        let count = |a: Accessory| worn.iter().filter(|&&w| w == a).count();
        let allowed: Vec<Accessory> = Accessory::ALL.into_iter().filter(|a| !banned.contains(a)).collect();
        let least = allowed.iter().map(|&a| count(a)).min().unwrap_or(0);
        let free: Vec<Accessory> = allowed.into_iter().filter(|&a| count(a) == least).collect();
        free[(seed % free.len() as u64) as usize]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn accessories_go_round() {
        // Alone, any look can come up.
        let n = Accessory::ALL.len() as u64;
        assert_eq!((0..n).map(|seed| Accessory::pick(&[], seed, &[])).collect::<Vec<_>>(), Accessory::ALL);
        // No look comes twice before all are worn.
        let mut worn = Vec::new();
        for i in 0..n {
            let a = Accessory::pick(&worn, crate::cast::seed(&format!("s{i}")), &[]);
            assert!(!worn.contains(&a));
            worn.push(a);
        }
        worn.push(Accessory::Plain);
        assert!((0..n).all(|seed| Accessory::pick(&worn, seed, &[]) != Accessory::Plain));
    }

    #[test]
    fn banned_accessories_are_never_picked() {
        let n = Accessory::ALL.len() as u64;
        assert!((0..n).all(|seed| Accessory::pick(&[], seed, &[Accessory::Bow]) != Accessory::Bow));
        assert!(crate::cast::Animal::Frog.banned().contains(&Accessory::Bow));
        assert!(crate::cast::Animal::Fox.banned().contains(&Accessory::Scarf));
    }
}
