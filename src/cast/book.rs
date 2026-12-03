//! What outlives a session: its mood for when it is resumed, and which animal each repository is.

use super::{Animal, Garden, Pet, seed};
use crate::repo::Repo;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// A critter kept for when its session is resumed.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Kept {
    pub pet: Pet,
    /// Unix millis it was last written down.
    pub saved: u64,
}

/// A repository's animal.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "SavedHome")]
pub struct Home {
    pub animal: Animal,
    /// Unix millis a session last started there.
    pub seen: u64,
}

/// A home as any version wrote it down, see `cast::SavedCritter`.
#[derive(Deserialize)]
struct SavedHome {
    animal: Option<Animal>,
    species: Option<Animal>,
    seen: u64,
}

impl From<SavedHome> for Home {
    fn from(h: SavedHome) -> Home {
        Home { animal: Animal::saved(h.animal, h.species), seen: h.seen }
    }
}

/// Critters by session id, so a resumed session gets its own back, and animals by `Repo::key`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Book {
    sessions: BTreeMap<String, Kept>,
    repos: BTreeMap<String, Home>,
    pub garden: Garden,
}

/// Critters and repositories kept; the longest untouched ones go first.
const BOOK_MAX: usize = 200;
const REPOS_MAX: usize = 500;

/// Animals picked in the config, by what their repository is called.
pub type Pins = BTreeMap<String, Animal>;

/// The pin a repository goes by, and its animal. Its path is its alone, names may be shared.
pub fn pinned<'a>(pins: &'a Pins, repo: &Repo) -> Option<(&'a String, Animal)> {
    let named = || pins.iter().find(|(name, _)| repo.is_called(name));
    pins.get_key_value(&repo.key).or_else(named).map(|(name, &a)| (name, a))
}

impl Book {
    pub fn path() -> PathBuf {
        crate::config::path().with_file_name("critters.json")
    }

    pub fn load() -> Book {
        let text = std::fs::read_to_string(Book::path()).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    pub fn save(&self) {
        let path = Book::path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("json.tmp");
        if let Ok(json) = serde_json::to_vec(self)
            && std::fs::write(&tmp, json).is_ok()
        {
            let _ = std::fs::rename(tmp, path);
        }
    }

    /// Repositories by full path with their animal, most recently used first.
    pub fn repos(&self) -> Vec<(&str, Animal)> {
        let mut v: Vec<(&String, &Home)> = self.repos.iter().collect();
        v.sort_by_key(|(_, h)| std::cmp::Reverse(h.seen));
        v.into_iter().map(|(key, h)| (key.as_str(), h.animal)).collect()
    }

    pub fn get(&self, id: &str) -> Option<Kept> {
        self.sessions.get(id).copied()
    }

    /// Write a critter down. Returns true when that changed anything worth saving.
    pub fn keep(&mut self, id: &str, pet: Pet, now: u64) -> bool {
        let same = |k: &Kept| (k.pet.cheer, k.pet.at, k.pet.context) == (pet.cheer, pet.at, pet.context);
        if self.sessions.get(id).is_some_and(same) {
            return false;
        }
        self.sessions.insert(id.to_string(), Kept { pet, saved: now });
        while self.sessions.len() > BOOK_MAX {
            let Some(oldest) = self.sessions.iter().min_by_key(|(_, k)| k.saved).map(|(id, _)| id.clone()) else {
                break;
            };
            self.sessions.remove(&oldest);
        }
        true
    }

    /// The animal of a repository. A new one gets one that the fewest others have, by the `pins` or
    /// by themselves, preferably none of the `running` ones, and keeps it.
    pub fn animal_for(&mut self, repo: &str, pins: &Pins, running: &[Animal], now: u64) -> Animal {
        if let Some(home) = self.repos.get_mut(repo) {
            home.seen = now;
            return home.animal;
        }
        // A pinned repository has the pinned animal, not the one it once got.
        let pinned = |key: &str| {
            !pins.is_empty() && {
                let repo = Repo::of(Path::new(key));
                pins.keys().any(|name| repo.is_called(name))
            }
        };
        let others = self.repos.iter().filter(|(key, _)| !pinned(key)).map(|(_, h)| h.animal);
        let taken: Vec<Animal> = others.chain(pins.values().copied()).collect();
        let animal = rarest(&taken, running, seed(repo));
        self.repos.insert(repo.to_string(), Home { animal, seen: now });
        while self.repos.len() > REPOS_MAX {
            let Some(oldest) = self.repos.iter().min_by_key(|(_, h)| h.seen).map(|(r, _)| r.clone()) else { break };
            self.repos.remove(&oldest);
        }
        animal
    }
}

/// One of the animals `taken` the least, then not `running`, chosen by `seed`.
fn rarest(taken: &[Animal], running: &[Animal], seed: u64) -> Animal {
    let rank = |a: &Animal| (taken.iter().filter(|&t| t == a).count(), running.contains(a));
    let best = Animal::ALL.iter().map(rank).min().unwrap_or_default();
    let free: Vec<Animal> = Animal::ALL.into_iter().filter(|a| rank(a) == best).collect();
    free[(seed % free.len() as u64) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn books_from_before_animals_keep_who_was_who() {
        let old = r#"{"repos":{"/a":{"species":"fox","seen":1},"/b":{"species":"lynx","seen":1},"/c":{"species":"hare","animal":"mouse","seen":1}}}"#;
        let mut b: Book = serde_json::from_str(old).unwrap();
        let mut of = |repo| b.animal_for(repo, &Pins::new(), &[], 2);
        assert_eq!(["/a", "/b", "/c"].map(&mut of), [Animal::Fox, Animal::Cat, Animal::Mouse]);
    }

    #[test]
    fn repos_get_their_own_animal_for_good() {
        let pins = Pins::new();
        let mut b = Book::default();
        let first = b.animal_for("/src/a", &pins, &[], 1);
        assert_eq!(b.animal_for("/src/a", &pins, &[first], 2), first);
        // All different until the cast runs out.
        let n = Animal::ALL.len();
        let got: std::collections::HashSet<Animal> =
            (1..n).map(|i| b.animal_for(&format!("/src/{i}"), &pins, &[], 3)).chain([first]).collect();
        assert_eq!(got.len(), n);
        // Then shared, but not with one that is running.
        for i in 0..n - 1 {
            assert_ne!(b.clone().animal_for(&format!("/more/{i}"), &pins, &[first], 4), first);
        }
        let mut back: Book = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(back.animal_for("/src/a", &pins, &[], 5), first);
    }

    #[test]
    fn pinned_animals_are_taken_and_free_the_old_one() {
        let mut b = Book::default();
        let own = b.animal_for("/src/glance", &Pins::new(), &[], 1);
        let pin = Animal::ALL.into_iter().find(|&a| a != own).unwrap();
        let pins = Pins::from([("Glance".to_string(), pin)]);
        let n = Animal::ALL.len();
        let got: std::collections::HashSet<Animal> =
            (1..n).map(|i| b.animal_for(&format!("/src/{i}"), &pins, &[], 2)).collect();
        assert_eq!(got.len(), n - 1);
        assert!(!got.contains(&pin) && got.contains(&own));
    }

    #[test]
    fn a_full_path_says_more_than_a_name() {
        let repo = Repo { key: "/src/.files".into(), names: vec![".files".into()] };
        let pins = Pins::from([(".files".to_string(), Animal::Owl), ("/src/.files".to_string(), Animal::Crab)]);
        assert_eq!(pinned(&pins, &repo), Some((&"/src/.files".to_string(), Animal::Crab)));
    }

    #[test]
    fn repos_are_capped_by_last_use() {
        let pins = Pins::new();
        let mut b = Book::default();
        b.animal_for("/old", &pins, &[], 1);
        for i in 0..REPOS_MAX {
            b.animal_for(&format!("/r{i}"), &pins, &[], 2 + i as u64);
        }
        assert_eq!(b.repos.len(), REPOS_MAX);
        assert!(!b.repos.contains_key("/old"));
    }

    #[test]
    fn book_keeps_changes_and_caps() {
        let mut b = Book::default();
        let pet = Pet::default();
        assert!(b.keep("a", pet, 1));
        assert!(!b.keep("a", pet, 2));
        assert!(b.keep("a", Pet { context: Some(40), ..pet }, 3));
        for i in 0..BOOK_MAX {
            b.keep(&format!("n{i}"), pet, 10 + i as u64);
        }
        assert_eq!(b.sessions.len(), BOOK_MAX);
        assert_eq!(b.get("a"), None);
        let back: Book = serde_json::from_str(&serde_json::to_string(&b).unwrap()).unwrap();
        assert_eq!(back, b);
    }
}
