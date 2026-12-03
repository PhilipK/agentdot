use super::*;
use crate::cast::Bloom;
use crate::session::Busy;

#[test]
fn every_accessory_shows_on_every_animal() {
    let (mut s, mut fonts) = (session(0), Fonts::load());
    for (look, animal) in LOOKS.into_iter().flat_map(|look| Animal::ALL.map(|a| (look, a))) {
        // Standing up, so that all of it is above ground.
        s.status = Status::Done;
        let fits = || Accessory::ALL.into_iter().filter(|a| !animal.banned().contains(a));
        let looks: Vec<_> = fits()
            .map(|accessory| {
                s.critter = Some(Critter { repo: String::new(), animal, accessory, alone: false });
                let pix = |detail| portrait(&s, look, detail, &mut fonts);
                [false, true].map(pix)
            })
            .collect();
        for k in [0, 1] {
            let all: std::collections::HashSet<_> = looks.iter().map(|l| &l[k]).collect();
            assert_eq!(all.len(), fits().count(), "{look:?} {animal:?} {k}");
        }
    }
}

const LOOKS: [Look; 2] = [Look::Burrow, Look::Tiles];

/// What is drawn of `s` in its share of the pill, as a map from pixel to color.
fn portrait(s: &Session, look: Look, detail: bool, fonts: &mut Fonts) -> Vec<[u8; 4]> {
    let pal = Palette::default();
    let (w, h) = (CRITTER_DOT + CRITTER_GAP, CRITTER_PILL_H);
    let mut pix = Pixmap::new(w as u32, h as u32).unwrap();
    pix.fill(tiny_skia::Color::from_rgba8(17, 17, 27, 255));
    let mut p = Painter { pix: &mut pix, scale: 1.0, fonts, pal };
    let scene = Scene { look, detail, ..Scene::default() };
    let f =
        Figure { s, i: 0, x: w / 2.0, y: h / 2.0 + CRITTER_LOW, r: CRITTER_DOT / 2.0, now: s.since + 60_000, t: 0.3 };
    art::draw(&mut p, &f, &scene);
    pix.data().as_chunks::<4>().0.to_vec()
}

fn pixels_apart(a: &[[u8; 4]], b: &[[u8; 4]]) -> usize {
    let far = |(x, y): (&[u8; 4], &[u8; 4])| (0..3).any(|k| x[k].abs_diff(y[k]) > 30);
    a.iter().zip(b).filter(|&p| far(p)).count()
}

#[test]
fn animals_and_states_are_told_apart_at_a_glance() {
    let (mut s, mut fonts) = (session(0), Fonts::load());
    let wear = |s: &mut Session, animal: Animal| {
        s.critter = Some(Critter { repo: String::new(), animal, accessory: Accessory::Plain, alone: false });
    };
    for (look, detail) in LOOKS.into_iter().flat_map(|look| [(look, false), (look, true)]) {
        let cast: Vec<_> = Animal::ALL
            .into_iter()
            .map(|animal| {
                wear(&mut s, animal);
                portrait(&s, look, detail, &mut fonts)
            })
            .collect();
        for i in 0..cast.len() {
            for j in 0..i {
                let n = pixels_apart(&cast[i], &cast[j]);
                assert!(n >= 60, "{look:?} {:?} {:?}: {n}", Animal::ALL[i], Animal::ALL[j]);
            }
        }
        for animal in Animal::ALL {
            wear(&mut s, animal);
            let states = [
                (Status::Idle, true),
                (Status::Working, false),
                (Status::Done, false),
                (Status::NeedsInput, false),
                (Status::Error, false),
            ];
            let looks = states.map(|(status, seen)| {
                (s.status, s.seen) = (status, seen);
                portrait(&s, look, detail, &mut fonts)
            });
            (s.status, s.seen) = (Status::Working, false);
            for i in 0..looks.len() {
                for j in 0..i {
                    let n = pixels_apart(&looks[i], &looks[j]);
                    assert!(n >= 40, "{look:?} {animal:?} {:?} {:?}: {n}", states[i], states[j]);
                }
            }
        }
    }
}

#[test]
fn every_style_draws_every_state_everywhere() {
    let mut core = pill_core(5);
    core.cfg.critters = true;
    let all = [Status::Idle, Status::Working, Status::Done, Status::NeedsInput, Status::Error];
    for (i, status) in all.into_iter().enumerate() {
        let s = core.state.sessions.get_mut(&format!("s{i}")).unwrap();
        (s.status, s.activity) =
            (status, "Allow? Bash · Run database migration: npm run migrate on staging now".into());
    }
    for style in [Art::Burrow, Art::Tiles] {
        for (layout, large, expanded) in [
            (Layout::Horizontal, Large::Off, false),
            (Layout::Vertical, Large::Off, false),
            (Layout::Horizontal, Large::Both, true),
        ] {
            (core.cfg.style, core.cfg.layout, core.cfg.large, core.expanded) = (style, layout, large, expanded);
            let (w, h) = core.desired_size();
            for scale in [1.0, 1.25, 2.0] {
                assert!(core.render(w, h, scale).is_some());
            }
        }
        core.expanded = false;
        core.set_bar(true);
        let (w, h) = core.strip_size(22.0);
        assert!(core.render_strip(w, h, 2.0, true).is_some());
        core.set_bar(false);
    }
}

#[test]
fn whoever_calls_stands_out_in_a_burrow() {
    let mut core = pill_core(3);
    core.cfg.critters = true;
    for (id, animal) in [("s0", Animal::Rabbit), ("s1", Animal::Duck), ("s2", Animal::Bear)] {
        let critter = Critter { repo: String::new(), animal, accessory: Accessory::Plain, alone: false };
        let s = core.state.sessions.get_mut(id).unwrap();
        (s.critter, s.since) = (Some(critter), s.since - 60_000);
    }
    let (w, h) = core.desired_size();
    // How bright a place is, on average.
    let light = |core: &mut Core, i: usize| {
        let pix = core.render(w, h, 1.0).unwrap();
        let x0 = PAD as u32 + i as u32 * (CRITTER_DOT + CRITTER_GAP) as u32;
        let at =
            |x: u32, y: u32| pix.pixel(x0 + x, y).map_or(0, |p| p.red() as u32 + p.green() as u32 + p.blue() as u32);
        (2..CRITTER_DOT as u32 * 30).map(|k| at(k % 18, 2 + k / 18)).sum::<u32>()
    };
    let calm = [0, 1, 2].map(|i| light(&mut core, i));
    core.state.sessions.get_mut("s1").unwrap().status = Status::NeedsInput;
    let called = [0, 1, 2].map(|i| light(&mut core, i));
    assert!(called[0] < calm[0] * 8 / 10 && called[2] < calm[2] * 8 / 10, "{calm:?} {called:?}");
    assert!(called[1] > calm[1], "{calm:?} {called:?}");
    // Once looked at, the others come back, and the sign stays up.
    core.state.sessions.get_mut("s1").unwrap().seen = true;
    let seen = [0, 1, 2].map(|i| light(&mut core, i));
    assert!(seen[0] > called[0] && seen[2] > called[2]);
}

#[test]
fn large_animals_hold_what_they_work_with_and_show_their_eyes() {
    let mut fonts = Fonts::load();
    let mut s = burrow_core(&[Animal::Fox], 20.0, 0).state.sessions.remove("s0").unwrap();
    let mut paint = |s: &Session| portrait(s, Look::Burrow, true, &mut fonts);
    let ink = |pix: &[[u8; 4]]| {
        let dark = |c: &&[u8; 4]| c[..3].iter().map(|&v| v as u32).sum::<u32>() < 200 && c[0] != 17;
        // Above the ground, where the eyes are.
        pix[..(CRITTER_DOT + CRITTER_GAP) as usize * 26].iter().filter(dark).count()
    };
    let busy =
        [Busy::Read, Busy::Write, Busy::Search, Busy::Run, Busy::Web, Busy::Plan, Busy::Wait, Busy::Tool, Busy::Think];
    for animal in Animal::ALL {
        s.critter.as_mut().unwrap().animal = animal;
        s.subagents = vec![crate::session::Subagent::default()];
        let looks = busy.map(|b| {
            s.busy = b;
            paint(&s)
        });
        for i in 0..looks.len() {
            assert!(ink(&looks[i]) >= 4, "{animal:?} {:?}", busy[i]);
            for j in 0..i {
                let n = pixels_apart(&looks[i], &looks[j]);
                assert!(n >= 10, "{animal:?} {:?} {:?}: {n}", busy[i], busy[j]);
            }
        }
    }
}

#[test]
fn a_large_one_that_failed_still_shows_who_it_is() {
    let mut fonts = Fonts::load();
    let mut s = burrow_core(&[Animal::Fox], 20.0, 0).state.sessions.remove("s0").unwrap();
    s.status = Status::Error;
    let mut paint = |animal, detail| {
        s.critter.as_mut().unwrap().animal = animal;
        portrait(&s, Look::Burrow, detail, &mut fonts)
    };
    // Still under its sign.
    let error = Palette::default().error;
    let cross = paint(Animal::Cat, true).iter().filter(|c| c[..3] == [error.0, error.1, error.2]).count();
    assert!(cross > 15, "{cross}");
    // Two of about the same color.
    let mut apart = |detail| pixels_apart(&paint(Animal::Mouse, detail), &paint(Animal::Cat, detail));
    assert!(apart(true) > apart(false) * 3 / 2, "{} {}", apart(true), apart(false));
}

#[test]
fn a_flower_grows_for_each_finished_turn_in_a_large_burrow() {
    // The middles of flowers.
    let yolk = |core: &mut Core| count(&shot(core, 4.0), Rgba::hex(0xffe07a));
    let planted = |n: u64| {
        let mut core = burrow_core(&FOUR, 20.0, 0);
        core.cfg.large = Large::Pill;
        let now = now_ms() - 60_000;
        (0..n).for_each(|_| core.state.book.garden.plant(Bloom::Turn, now));
        core
    };
    let bare = yolk(&mut planted(0));
    let (few, many) = (yolk(&mut planted(2)), yolk(&mut planted(6)));
    assert!(bare + 40 < few && few + 40 < many, "{bare} {few} {many}");
    let mut off = planted(6);
    off.cfg.garden = false;
    assert_eq!(yolk(&mut off), bare);
    // No room for it in a small one.
    let mut small = planted(6);
    small.cfg.large = Large::Off;
    assert_eq!(yolk(&mut small), 0);
    // Every other way of drawing it works too.
    for (layout, expanded, used) in
        [(Layout::Vertical, false, 20.0), (Layout::Horizontal, true, 20.0), (Layout::Vertical, false, 100.0)]
    {
        let mut core = planted(9);
        (core.cfg.layout, core.cfg.large, core.expanded) = (layout, Large::Both, expanded);
        if used >= 100.0 {
            core.state.limits.hit = Some(Hit { until: now_ms() + 60_000, weekly: false, at: now_ms() });
        }
        assert!(shot(&mut core, 2.0).width() > 0);
    }
}

fn shot(core: &mut Core, scale: f32) -> Pixmap {
    let (w, h) = core.desired_size();
    core.demo_pose(core.expanded, None, None, 0.4);
    core.render(w, h, scale).unwrap()
}

/// Pixels of about this color.
fn count(pix: &Pixmap, c: Rgba) -> usize {
    let near = |a: u8, b: u8| a.abs_diff(b) < 8;
    pix.pixels().iter().filter(|p| near(p.red(), c.0) && near(p.green(), c.1) && near(p.blue(), c.2)).count()
}

const FOUR: [Animal; 4] = [Animal::Fox, Animal::Duck, Animal::Bear, Animal::Owl];

#[test]
fn the_sun_is_in_front_of_the_animals() {
    for layout in [Layout::Horizontal, Layout::Vertical] {
        for used in (5..=95).step_by(10) {
            let mut core = burrow_core(&FOUR, used as f32, 0);
            core.cfg.layout = layout;
            core.state.limits.five_hour = Some(Window { used: used as f32, resets_at: 0 });
            let pix = shot(&mut core, 4.0);
            let sun = if used > 80 { Rgba::hex(0xff9a5a) } else { Rgba::hex(0xffdf8a) };
            let disc = std::f32::consts::PI * (3.4f32 * 4.0).powi(2);
            let seen = count(&pix, sun) as f32 / disc;
            assert!(seen > 0.85, "{layout:?} {used}%: {seen}");
        }
    }
}

#[test]
fn a_ring_marks_the_pace_in_the_sky() {
    let white = Rgba(255, 255, 255, 1.0);
    let ring = |core: &mut Core| count(&shot(core, 4.0), white);
    let mut core = burrow_core(&FOUR, 85.0, 134 * 60_000);
    // The badges have no white in them.
    assert!(ring(&mut core) > 150, "{}", ring(&mut core));
    core.state.limits.five_hour = Some(Window { used: 85.0, resets_at: 0 });
    assert_eq!(ring(&mut core), 0);
    // It steps aside for one that calls, as does the sun.
    let mut core = burrow_core(&FOUR, 85.0, 134 * 60_000);
    let s = core.state.sessions.get_mut("s1").unwrap();
    s.status = Status::NeedsInput;
    let with = shot(&mut core, 4.0);
    core.state.limits.five_hour = Some(Window { used: 85.0, resets_at: 0 });
    // But for what an arm waving at another moment covers.
    assert!(count(&with, white).abs_diff(count(&shot(&mut core, 4.0), white)) < 50);
}

#[test]
fn stars_twinkle_behind_a_night_that_stands_still() {
    for (layout, large) in
        [(Layout::Horizontal, Large::Off), (Layout::Horizontal, Large::Pill), (Layout::Vertical, Large::Pill)]
    {
        let mut core = burrow_core(&FOUR, 100.0, 0);
        (core.cfg.layout, core.cfg.large) = (layout, large);
        core.state.limits.hit = Some(Hit { until: now_ms() + 60_000, weekly: false, at: now_ms() });
        let (w, h) = core.desired_size();
        let mut sky = |t: f32| {
            core.demo_pose(false, None, None, t);
            core.render(w, h, 1.0).unwrap()
        };
        let (a, b) = (sky(0.4), sky(1.9));
        // Above the animals and the label, stars change. The corners stay round.
        let row = |pix: &Pixmap, y: u32| (0..w).map(|x| pix.pixel(x, y).unwrap()).collect::<Vec<_>>();
        assert!((0..h / 4).any(|y| row(&a, y) != row(&b, y)), "{layout:?} {large:?}");
        for pix in [&a, &b] {
            assert_eq!(
                [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].map(|(x, y)| pix.pixel(x, y).unwrap().alpha()),
                [0; 4]
            );
            assert_eq!(pix.pixel(w / 2, h - 3).unwrap().alpha(), 255);
        }
    }
}

#[test]
fn the_rim_fills_as_tasks_get_done() {
    let mint = Palette::default().done;
    let rim = |done: usize, status: Status| {
        let mut core = burrow_core(&[Animal::Fox], 20.0, 0);
        let s = core.state.sessions.get_mut("s0").unwrap();
        let state = |i| if i < done { TaskState::Done } else { TaskState::Pending };
        s.tasks = (0..5).map(|i| Task { state: state(i), ..Task::default() }).collect();
        s.status = status;
        let pix = shot(&mut core, 4.0);
        let x = |k: usize| k % pix.width() as usize;
        let near = |p: &tiny_skia::PremultipliedColorU8| {
            p.red().abs_diff(mint.0) < 8 && p.green().abs_diff(mint.1) < 8 && p.blue().abs_diff(mint.2) < 8
        };
        let lit: Vec<usize> = pix.pixels().iter().enumerate().filter(|(_, p)| near(p)).map(|(k, _)| x(k)).collect();
        (lit.len(), lit.into_iter().max().unwrap_or_default())
    };
    let steps = [0, 1, 3, 5].map(|d| rim(d, Status::Working));
    assert_eq!(steps[0].0, 0);
    // More of it each time, from left to right.
    assert!(steps.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1), "{steps:?}");
    assert!(rim(5, Status::Done).0 > 0);
    // A rim that calls keeps its color.
    assert_eq!((rim(3, Status::NeedsInput).0, rim(3, Status::Error).0), (0, 0));
}

#[test]
fn the_badge_leaves_the_animal_to_be_seen() {
    let pal = Palette::default();
    let mut fonts = Fonts::load();
    let mut s = burrow_core(&[Animal::Fox], 20.0, 0).state.sessions.remove("s0").unwrap();
    let scene = Scene { look: Look::Burrow, ..Scene::default() };
    let (w, h, r) = (40.0f32, CRITTER_PILL_H, CRITTER_DOT / 2.0);
    let now = now_ms();
    let mut paint = |s: &Session, badge: bool| {
        let mut pix = Pixmap::new(w as u32 * 4, h as u32 * 4).unwrap();
        let mut p = Painter { pix: &mut pix, scale: 4.0, fonts: &mut fonts, pal };
        let f = Figure { s, i: 0, x: w / 2.0, y: h / 2.0 + CRITTER_LOW, r, now, t: 0.4 };
        match badge {
            true => art::draw(&mut p, &f, &scene),
            false => burrow::draw(&mut p, &f, &scene),
        }
        pix
    };
    let ground = ((h / 2.0 + CRITTER_LOW + r * burrow::GROUND) * 4.0) as usize * w as usize * 4;
    let mut total = 0.0;
    for animal in Animal::ALL {
        s.critter.as_mut().unwrap().animal = animal;
        let (bare, with) = (paint(&s, false), paint(&s, true));
        let body: Vec<usize> = (0..ground).filter(|&i| bare.pixels()[i].alpha() > 200).collect();
        let hidden = body.iter().filter(|&&i| bare.pixels()[i] != with.pixels()[i]).count() as f32 / body.len() as f32;
        assert!(bare.pixels() != with.pixels(), "{animal:?} has no badge");
        assert!(hidden < 0.18, "{animal:?} {hidden}");
        total += hidden;
    }
    let mean = total / Animal::ALL.len() as f32;
    assert!(mean < 0.07, "{mean}");
}

#[test]
fn neighbours_in_the_same_checkout_share_a_hole() {
    // How much of the ground between the first two animals is dark.
    let pit = |core: &mut Core| {
        let pix = shot(core, 4.0);
        let x0 = (PAD + CRITTER_DOT + CRITTER_GAP / 2.0) * 4.0;
        let y = ((CRITTER_PILL_H / 2.0 + CRITTER_LOW + CRITTER_DOT / 2.0 * burrow::GROUND) * 4.0) as u32;
        let dark = |x: u32, y: u32| {
            pix.pixel(x, y).is_some_and(|p| (p.red() as u32 + p.green() as u32 + p.blue() as u32) < 60)
        };
        (0..100).filter(|k| dark(x0 as u32 - 5 + k % 10, y - 5 + k / 10)).count()
    };
    assert!(pit(&mut editing(&[])) < 10);
    assert!(pit(&mut editing(&[0, 1])) > 60, "{}", pit(&mut editing(&[0, 1])));
    // Not next to each other: holes of their own, with the rim to tell.
    assert!(pit(&mut editing(&[0, 2])) < 10);
    let rims = |who: &[usize]| count(&shot(&mut editing(who), 4.0), burrow::TOGETHER);
    assert_eq!(rims(&[]), 0);
    assert!(rims(&[0, 2]) > 100 && rims(&[0, 1, 2]) > rims(&[0, 1]));
    // Every other way of drawing it still works, all three in one hole too.
    for style in [Art::Burrow, Art::Tiles] {
        for (layout, large, expanded) in [
            (Layout::Horizontal, Large::Both, false),
            (Layout::Vertical, Large::Off, false),
            (Layout::Horizontal, Large::Off, true),
        ] {
            let mut core = editing(&[0, 1, 2]);
            (core.cfg.style, core.cfg.layout, core.cfg.large, core.expanded) = (style, layout, large, expanded);
            shot(&mut core, 2.0);
        }
    }
}
