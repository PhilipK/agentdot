use super::*;
use crate::cast::Bloom;

/// As if `ms` had passed since the critters that are leaving left.
fn age_leavers(core: &mut Core, ms: u64) {
    core.leaving.iter_mut().for_each(|s| s.left = s.left.map(|x| Exit { at: x.at - ms, ..x }));
}

#[test]
fn critters_say_goodbye_before_their_place_closes() {
    let mut core = pill_core(3);
    core.cfg.critters = true;
    let full = core.desired_size();
    core.parting(|c| c.state.sessions.remove("s1"));
    assert_eq!(core.interval(), Duration::from_millis(33));
    // It keeps its place for now, but cannot be clicked, and the others stay where they were.
    assert_eq!(core.desired_size(), full);
    let x = |i: usize| (PAD + CRITTER_DOT / 2.0 + i as f32 * (CRITTER_DOT + CRITTER_GAP)) as f64;
    assert_eq!([0, 1, 2].map(|i| hit_id(&core, x(i), 17.0)), [Some("s0".into()), None, Some("s2".into())]);
    for ms in [0, 300, 300, 200, 200] {
        age_leavers(&mut core, ms);
        for expanded in [false, true] {
            core.expanded = expanded;
            let (w, h) = core.desired_size();
            assert!(core.render(w, h, 1.0).is_some());
        }
        core.expanded = false;
    }
    // Closing, however long the frames above took.
    let at = now_ms() - 1_000;
    core.leaving.iter_mut().for_each(|s| s.left = s.left.map(|x| Exit { at, ..x }));
    let part = core.desired_size().0;
    age_leavers(&mut core, 500);
    let closed = core.desired_size().0;
    assert!(closed < part && part < full.0, "{closed} {part} {}", full.0);
    assert_eq!(closed, full.0 - (CRITTER_DOT + CRITTER_GAP) as u32);
    assert_eq!(hit_id(&core, x(1), 17.0), Some("s2".into()));
    core.tick();
    assert!(core.leaving.is_empty() && core.needs_draw());
}

#[test]
fn the_last_critter_is_seen_off_before_the_pill_hides() {
    let mut core = pill_core(1);
    core.cfg.critters = true;
    core.cfg.hide_when_empty = true;
    core.parting(|c| c.state.sessions.clear());
    assert!(!core.hidden());
    age_leavers(&mut core, 2_000);
    assert!(core.hidden());
}

#[test]
fn a_goodbye_does_not_bring_back_the_auto_hidden_pill() {
    let mut core = pill_core(2);
    core.cfg.critters = true;
    core.auto_hide = true;
    assert!(core.hidden());
    core.parting(|c| c.state.sessions.remove("s0"));
    assert!(core.hidden());
}

#[test]
fn dismissed_critters_leave_and_can_come_back() {
    let mut core = pill_core(2);
    core.cfg.critters = true;
    let since = core.state.sessions["s0"].since;
    core.parting(|c| c.dismissed.insert("s0".into(), since));
    let exits = |core: &Core| core.leaving.iter().map(|s| s.left.unwrap().dismissed).collect::<Vec<_>>();
    assert_eq!(core.lineup().sessions.iter().filter(|s| s.left.is_some()).count(), 1);
    assert_eq!(exits(&core), [true]);
    // Its status changes while it is on its way out.
    core.parting(|c| c.state.sessions.get_mut("s0").unwrap().since += 1);
    assert!(core.leaving.is_empty() && core.lineup().sessions.len() == 2);
    // An urgent one that leaves is not called out any more.
    let s = core.state.sessions.get_mut("s0").unwrap();
    (s.status, s.seen) = (Status::NeedsInput, false);
    assert!(core.urgent_label(&core.lineup()).is_some());
    core.parting(|c| c.state.sessions.remove("s0"));
    assert_eq!(exits(&core), [false]);
    assert_eq!(core.urgent_label(&core.lineup()), None);
}

#[test]
fn plain_dots_go_at_once() {
    let mut core = pill_core(2);
    core.parting(|c| c.state.sessions.remove("s0"));
    assert!(core.leaving.is_empty() && core.lineup().sessions.len() == 1);
}

/// `pill_core` with critters, its sessions asking since `ago` millis, None for one at work.
fn asking(ago: &[Option<u64>]) -> Core {
    let mut core = pill_core(ago.len());
    core.cfg.critters = true;
    for (i, ago) in ago.iter().enumerate() {
        let s = core.state.sessions.get_mut(&format!("s{i}")).unwrap();
        if let Some(ago) = ago {
            (s.status, s.since) = (Status::NeedsInput, s.since - ago);
        }
    }
    core
}

#[test]
fn jump_goes_where_the_label_says() {
    let mut core = asking(&[None, Some(5_000), Some(90_000)]);
    assert_eq!(core.urgent_label(&core.view()).as_deref(), Some("p2"));
    assert_eq!(core.next_call().as_deref(), Some("s2"));
    // Both follow on to the next.
    assert!(core.answer_call().is_some());
    assert_eq!(core.urgent_label(&core.view()).as_deref(), Some("p1"));
    assert_eq!(core.next_call().as_deref(), Some("s1"));
    // A failure comes before questions, however long those wait.
    core.state.sessions.get_mut("s0").unwrap().status = Status::Error;
    assert_eq!(core.urgent_label(&core.view()).as_deref(), Some("p0"));
    assert_eq!(core.next_call().as_deref(), Some("s0"));
}

#[test]
fn jump_takes_turns_among_those_already_looked_at() {
    let mut core = asking(&[Some(9_000), Some(5_000), None, Some(1_000)]);
    core.state.sessions.get_mut("s3").unwrap().status = Status::Done;
    let mut went = Vec::new();
    for _ in 0..6 {
        went.extend(core.next_call());
        core.answer_call();
    }
    // The finished one is done with once looked at; the questions still wait.
    assert_eq!(went, ["s0", "s1", "s3", "s0", "s1", "s0"]);
    let mut core = asking(&[None]);
    assert_eq!((core.next_call(), core.answer_call().is_none()), (None, true));
}

#[test]
fn jump_leaves_one_stopped_by_the_limit_for_last() {
    let mut core = asking(&[Some(1_000), None]);
    let s = core.state.sessions.get_mut("s1").unwrap();
    (s.status, s.limited, s.since) = (Status::Error, true, s.since - 60_000);
    core.state.limits.hit = Some(Hit { until: now_ms() + 600_000, weekly: false, at: 0 });
    assert_eq!(core.next_call().as_deref(), Some("s0"));
}

#[test]
fn sessions_editing_the_same_checkout_know_of_each_other() {
    let shared = |core: &Core| core.cast().iter().map(|s| s.shares.clone()).collect::<Vec<_>>();
    let mut core = editing(&[0, 2]);
    core.state.sessions.get_mut("s2").unwrap().title = Some("Fix login".into());
    assert_eq!(shared(&core), [Some("Fix login".into()), None, Some("p0".into())]);
    // Both must be in the middle of a turn.
    for (status, yes) in
        [(Status::NeedsInput, true), (Status::Done, false), (Status::Idle, false), (Status::Error, false)]
    {
        core.state.sessions.get_mut("s2").unwrap().status = status;
        assert_eq!(shared(&core)[0].is_some(), yes, "{status:?}");
    }
    // Different worktrees are fine.
    let mut core = editing(&[0, 1]);
    core.state.sessions.get_mut("s1").unwrap().wrote = vec!["/src/app/.git/worktrees/a".into()];
    assert_eq!(shared(&core), [None, None, None]);
}

#[test]
fn one_that_is_done_for_good_waves_and_leaves_a_flower() {
    for (large, waves) in [(Large::Off, false), (Large::Pill, true)] {
        let mut core = burrow_core(&[Animal::Fox, Animal::Owl], 20.0, 0);
        core.cfg.large = large;
        core.parting(|c| c.state.sessions.remove("s0"));
        let exit = core.leaving[0].left.unwrap();
        assert_eq!((exit.waves, exit.dismissed), (waves, false));
        // Waving takes longer.
        assert_eq!(art::gone(&core.leaving[0], exit.at + 1_500), !waves);
        assert!(art::gone(&core.leaving[0], exit.at + 3_000));
        let flowers = core.state.book.garden.flowers(now_ms());
        assert_eq!(flowers.iter().map(|f| f.bloom).collect::<Vec<_>>(), [Bloom::Farewell(Animal::Fox)]);
        // One that is only out of sight does neither.
        let since = core.state.sessions["s1"].since;
        core.parting(|c| c.dismissed.insert("s1".into(), since));
        assert!(core.leaving.iter().any(|s| s.left.is_some_and(|x| x.dismissed && !x.waves)));
        assert_eq!(core.state.book.garden.flowers(now_ms()).len(), 1);
    }
}
