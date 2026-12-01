//! Who sessions are: the animal of their repository, what it wears and how it feels.
//! What it looks like is up to `art`, and its voice to `sound`.

mod accessory;
mod animal;
mod book;
mod garden;
mod pet;

pub use accessory::Accessory;
pub use animal::Animal;
pub use book::{Book, Home, Kept, Pins, pinned};
pub use garden::{Bloom, Flower, Garden};
pub use pet::{Moment, Mood, Pet};

use serde::{Deserialize, Serialize};

/// The animal a session is, fixed when it starts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "SavedCritter")]
pub struct Critter {
    /// `Repo::key` of the repository it started in.
    pub repo: String,
    pub animal: Animal,
    pub accessory: Accessory,
    /// The only one of its animal when it came. It leaves its accessory off, so that its look does
    /// not change when others of its kind come and go.
    pub alone: bool,
}

/// A critter as any version wrote it down. Up to 0.9 they had a species too, and before 0.7
/// nothing else.
#[derive(Deserialize)]
struct SavedCritter {
    repo: String,
    animal: Option<Animal>,
    species: Option<Animal>,
    #[serde(default)]
    accessory: Accessory,
    #[serde(default)]
    alone: bool,
}

impl From<SavedCritter> for Critter {
    fn from(c: SavedCritter) -> Critter {
        Critter { repo: c.repo, animal: Animal::saved(c.animal, c.species), accessory: c.accessory, alone: c.alone }
    }
}

/// A number that stays the same for a name, to pick things by.
pub fn seed(name: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn critters_of_earlier_versions_load() {
        let load = |json: &str| serde_json::from_str::<Critter>(json).unwrap();
        let c = load(r#"{"repo": "/a", "species": "star", "accessory": "Bow", "animal": "owl", "alone": true}"#);
        assert_eq!(c, Critter { repo: "/a".into(), animal: Animal::Owl, accessory: Accessory::Bow, alone: true });
        // The animal that stood in for its species.
        assert_eq!(load(r#"{"repo": "/a", "species": "star"}"#).animal, Animal::Duck);
        assert_eq!(load(&serde_json::to_string(&c).unwrap()), c);
    }
}
