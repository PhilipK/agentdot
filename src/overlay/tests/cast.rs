use super::*;

#[test]
fn alerts_are_in_the_voice_of_the_sessions_animal() {
    let mut core = pill_core(2);
    core.cfg.critters = true;
    for s in core.state.sessions.values_mut() {
        s.critter = None;
    }
    assert_eq!(core.voice_of(Some("s0")), None);
    core.adopt(false);
    let animal = core.state.sessions["s0"].critter.as_ref().unwrap().animal;
    // Whatever it wears.
    for a in Accessory::ALL {
        core.state.sessions.get_mut("s0").unwrap().critter.as_mut().unwrap().accessory = a;
        assert_eq!(core.voice_of(Some("s0")), Some(animal));
    }
    assert_eq!((core.voice_of(None), core.voice_of(Some("gone"))), (None, None));
    core.cfg.critter_sounds = false;
    assert_eq!(core.voice_of(Some("s0")), None);
    (core.cfg.critter_sounds, core.cfg.critters) = (true, false);
    assert_eq!(core.voice_of(Some("s0")), None);
}

#[test]
fn sessions_of_a_repo_share_an_animal() {
    let mut core = pill_core(4);
    core.cfg.critters = true;
    for (id, cwd) in [("s0", "/nowhere/app"), ("s1", "/nowhere/app"), ("s2", "/nowhere/web"), ("s3", "/nowhere/app")] {
        core.state.sessions.get_mut(id).unwrap().cwd = cwd.into();
    }
    core.adopt(false);
    let of = |core: &Core, id: &str| core.state.sessions[id].critter.clone().unwrap();
    assert_eq!(of(&core, "s0").animal, of(&core, "s1").animal);
    assert_ne!(of(&core, "s0").animal, of(&core, "s2").animal);
    let worn = ["s0", "s1", "s3"].map(|id| of(&core, id).accessory);
    assert!(worn[0] != worn[1] && worn[0] != worn[2] && worn[1] != worn[2], "{worn:?}");
    // Moving elsewhere changes nothing.
    let was = of(&core, "s0");
    core.state.sessions.get_mut("s0").unwrap().cwd = "/nowhere/web".into();
    core.adopt(true);
    assert_eq!(of(&core, "s0"), was);
    // The config wins, and dropping it again brings back the repository's own animal.
    // One that may wear anything, so that its sessions dress as before.
    let free = |a: Animal| a != was.animal && a != of(&core, "s2").animal && a.banned().is_empty();
    let other = Animal::ALL.into_iter().find(|&a| free(a)).unwrap();
    core.cfg.repo_critters.insert("App".into(), other);
    core.adopt(true);
    assert_eq!(["s0", "s1", "s3"].map(|id| of(&core, id).animal), [other; 3]);
    assert_eq!(["s0", "s1", "s3"].map(|id| of(&core, id).accessory), worn);
    core.cfg.repo_critters.clear();
    core.adopt(true);
    assert_eq!(of(&core, "s1").animal, was.animal);
}

#[test]
fn animals_keep_their_look_whoever_comes_and_goes() {
    // Other ids pick other accessories, plain among them.
    for n in 0..40 {
        let mut core = pill_core(0);
        core.cfg.critters = true;
        core.cfg.style = Art::Burrow;
        core.cfg.repo_critters.insert("app".into(), Animal::Fox);
        let arrive = |core: &mut Core, i: u64| {
            let mut s = session(i as usize);
            (s.id, s.cwd, s.started) = (format!("{n}-{i}"), "/nowhere/app".into(), i);
            core.state.sessions.insert(s.id.clone(), s);
            core.adopt(false);
        };
        let look = |core: &Core, i: u64| {
            let id = format!("{n}-{i}");
            core.cast().iter().find(|s| s.id == id).unwrap().critter.as_ref().unwrap().accessory
        };
        arrive(&mut core, 0);
        assert_eq!(look(&core, 0), Accessory::Plain);
        arrive(&mut core, 1);
        let second = look(&core, 1);
        assert_eq!(look(&core, 0), Accessory::Plain, "{n}");
        assert_ne!(second, Accessory::Plain, "{n}");
        core.state.sessions.remove(&format!("{n}-0"));
        assert_eq!(look(&core, 1), second, "{n}");
        arrive(&mut core, 2);
        assert_eq!(look(&core, 1), second, "{n}");
        assert_ne!(look(&core, 2), second, "{n}");
    }
}

#[test]
fn animals_dress_up_only_among_their_own() {
    let mut core = pill_core(3);
    core.cfg.critters = true;
    for (id, animal, alone) in [("s0", Animal::Fox, false), ("s1", Animal::Fox, false), ("s2", Animal::Owl, true)] {
        let critter = Critter { repo: String::new(), animal, accessory: Accessory::Crown, alone };
        core.state.sessions.get_mut(id).unwrap().critter = Some(critter);
    }
    let worn = |core: &Core| core.cast().iter().map(|s| s.critter.as_ref().unwrap().accessory).collect::<Vec<_>>();
    assert_eq!(worn(&core), [Accessory::Crown, Accessory::Crown, Accessory::Plain]);
    for style in [Art::Burrow, Art::Tiles] {
        (core.cfg.style, core.cfg.accessories) = (style, false);
        assert_eq!(worn(&core), [Accessory::Plain; 3]);
    }
    // Turned on again, each has its own back.
    core.cfg.accessories = true;
    assert_eq!(worn(&core), [Accessory::Crown, Accessory::Crown, Accessory::Plain]);
}
