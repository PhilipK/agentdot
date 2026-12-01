//! The animals sessions can be.

use super::Accessory;
use serde::{Deserialize, Deserializer, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Animal {
    Fox,
    Frog,
    Owl,
    Rabbit,
    Duck,
    Bear,
    Pig,
    Octopus,
    Mouse,
    Crab,
    Hedgehog,
    Cat,
    Whale,
}

use Animal::*;

/// The species of versions up to 0.9 and the animals that stand in for them, in the config and in
/// what those versions wrote down.
const CLASSIC: [(&str, Animal); 32] = [
    ("blob", Whale),
    ("cat", Cat),
    ("bunny", Rabbit),
    ("alien", Frog),
    ("sprout", Frog),
    ("imp", Fox),
    ("block", Bear),
    ("fox", Fox),
    ("hare", Rabbit),
    ("robot", Mouse),
    ("planter", Hedgehog),
    ("bull", Bear),
    ("bun", Duck),
    ("lynx", Cat),
    ("hopper", Frog),
    ("bug", Duck),
    ("radish", Pig),
    ("ox", Pig),
    ("ghost", Owl),
    ("bat", Owl),
    ("phantom", Owl),
    ("jelly", Octopus),
    ("spirit", Owl),
    ("demon", Crab),
    ("heart", Pig),
    ("kitty", Cat),
    ("honey", Rabbit),
    ("devil", Fox),
    ("star", Duck),
    ("starfruit", Crab),
    ("drop", Frog),
    ("seed", Hedgehog),
];

impl<'de> Deserialize<'de> for Animal {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Animal, D::Error> {
        let name = String::deserialize(d)?;
        let classic = || CLASSIC.iter().find(|(n, _)| n.eq_ignore_ascii_case(name.trim())).map(|c| c.1);
        Animal::by_name(&name).or_else(classic).ok_or_else(|| {
            let known = Animal::ALL.map(Animal::name).join(", ");
            serde::de::Error::custom(format!("unknown animal \"{name}\", use one of: {known}"))
        })
    }
}

impl Animal {
    pub const ALL: [Animal; 13] = [Fox, Frog, Owl, Rabbit, Duck, Bear, Pig, Octopus, Mouse, Crab, Hedgehog, Cat, Whale];

    pub fn name(self) -> &'static str {
        match self {
            Fox => "fox",
            Frog => "frog",
            Owl => "owl",
            Rabbit => "rabbit",
            Duck => "duck",
            Bear => "bear",
            Pig => "pig",
            Octopus => "octopus",
            Mouse => "mouse",
            Crab => "crab",
            Hedgehog => "hedgehog",
            Cat => "cat",
            Whale => "whale",
        }
    }

    pub fn by_name(name: &str) -> Option<Animal> {
        Animal::ALL.into_iter().find(|a| a.name().eq_ignore_ascii_case(name.trim()))
    }

    /// An animal as any version wrote it down: before there were animals, by the species it was.
    pub(super) fn saved(animal: Option<Animal>, species: Option<Animal>) -> Animal {
        animal.or(species).unwrap_or(Cat)
    }

    /// Five characters that stand for the animal in plain text, `E` where its eyes go.
    pub fn face(self) -> &'static str {
        match self {
            Fox => ">E.E<",
            Frog => "@E_E@",
            Owl => "{EvE}",
            Rabbit => "(E:E)",
            Duck => "cE=Eɔ",
            Bear => "(EwE)",
            Pig => "[E8E]",
            Octopus => "~EuE~",
            Mouse => "BE.E8",
            Crab => "VE-EV",
            Hedgehog => "^E.E^",
            Cat => "=E.E=",
            Whale => "<E~E>",
        }
    }

    /// Accessories that do not fit this animal's body, so it never gets them.
    pub fn banned(self) -> &'static [Accessory] {
        match self {
            Frog => &[Accessory::Bow],
            Fox => &[Accessory::Scarf],
            _ => &[],
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animals_go_by_name() {
        for a in Animal::ALL {
            assert_eq!(Animal::by_name(&format!(" {} ", a.name().to_uppercase())), Some(a));
            assert_eq!(serde_json::to_string(&a).unwrap(), format!("\"{}\"", a.name()));
            assert_eq!(a.face().chars().count(), 5);
        }
    }

    #[test]
    fn classic_species_become_animals() {
        let read = |name: &str| serde_json::from_value::<Animal>(name.into());
        for (name, animal) in CLASSIC {
            assert_eq!(read(name).unwrap(), animal);
        }
        for a in Animal::ALL {
            assert_eq!(read(&a.name().to_uppercase()).unwrap(), a);
        }
        let err = read("gohst").unwrap_err().to_string();
        assert!(err.contains("gohst") && err.contains("hedgehog"), "{err}");
    }
}
