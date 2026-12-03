use super::*;

#[test]
fn large_grows_the_panels_critters() {
    let mut core = pill_core(3);
    core.expanded = true;
    core.cfg.critters = true;
    let (w, h) = core.desired_size();
    core.cfg.large = Large::Pill;
    assert_eq!(core.desired_size(), (w, h));
    core.cfg.large = Large::Both;
    let both = core.desired_size();
    core.cfg.large = Large::Panel;
    let large = core.desired_size();
    assert_eq!(large, both);
    assert_eq!(large, (w + (LARGE_TEXT_X - CRITTER_TEXT_X) as u32, h + 3 * (LARGE_ROW_H - CRITTER_ROW_H) as u32));
    for i in 0..3 {
        let y = PANEL_PAD + (i as f32 + 0.5) * LARGE_ROW_H;
        assert_eq!(hit_id(&core, LARGE_ROW_X as f64, y as f64), Some(format!("s{i}")));
    }
    let cog = (large.0 as f64 - COG_X as f64, large.1 as f64 - 12.0);
    assert_eq!(core.hit(cog.0, cog.1), Some(Target::Settings));
    assert!(core.render(large.0, large.1, 1.0).is_some());
}

#[test]
fn critter_rows_are_taller_and_hit_where_drawn() {
    let mut core = pill_core(3);
    core.expanded = true;
    let plain = core.desired_size().1;
    core.cfg.critters = true;
    assert_eq!(core.desired_size().1, plain + 3 * (CRITTER_ROW_H - ROW_H) as u32);
    for i in 0..3 {
        let y = PANEL_PAD + (i as f32 + 0.5) * CRITTER_ROW_H;
        assert_eq!(hit_id(&core, CRITTER_ROW_X as f64, y as f64), Some(format!("s{i}")));
    }
}

#[test]
fn branch_takes_a_line_unless_turned_off() {
    let dir = std::env::temp_dir().join(format!("agentimals-line-{}", std::process::id()));
    std::fs::create_dir_all(dir.join(".git")).unwrap();
    std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
    let mut core = pill_core(2);
    core.expanded = true;
    core.cfg.critters = true;
    let plain = core.desired_size().1;
    core.state.sessions.get_mut("s0").unwrap().cwd = dir.to_string_lossy().into_owned();
    core.find_branches();
    let grown = core.desired_size().1 - plain;
    assert_eq!(grown as f32, core.style().sub_top() + SUB_H + SUB_PAD - CRITTER_ROW_H);
    // The session below moved down with it.
    let y = PANEL_PAD + CRITTER_ROW_H + grown as f32;
    assert_eq!(hit_id(&core, 100.0, y as f64 - 1.0), Some("s0".into()));
    assert_eq!(hit_id(&core, 100.0, y as f64 + 1.0), Some("s1".into()));
    core.cfg.show_branch = false;
    core.find_branches();
    assert_eq!(core.desired_size().1, plain);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn title_moves_the_activity_to_the_branch_line() {
    let mut core = pill_core(2);
    core.expanded = true;
    let plain = core.desired_size().1;
    let s0 = |core: &mut Core, title: Option<&str>, branch: Option<&str>| {
        let s = core.state.sessions.get_mut("s0").unwrap();
        s.title = title.map(Into::into);
        s.branch = branch.map(Into::into);
        core.desired_size().1
    };
    let branch = s0(&mut core, None, Some("main"));
    assert!(branch > plain);
    // They share the line, and the activity keeps it without a branch.
    assert_eq!(s0(&mut core, Some("Fix the login"), Some("main")), branch);
    assert_eq!(s0(&mut core, Some("Fix the login"), None), branch);
    assert_eq!(s0(&mut core, Some(""), None), plain);
}

#[test]
fn the_panel_keeps_the_pills_order_whatever_happens() {
    let mut core = pill_core(4);
    let ids = |core: &Core| core.lineup().sessions.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
    let order = ["s0", "s1", "s2", "s3"];
    for (id, status) in [("s0", Status::Idle), ("s2", Status::NeedsInput), ("s3", Status::Error), ("s1", Status::Done)]
    {
        core.state.sessions.get_mut(id).unwrap().status = status;
        for (expanded, hover) in [(false, None), (true, None), (true, Some((10.0, 10.0)))] {
            (core.expanded, core.hover) = (expanded, hover);
            assert_eq!(ids(&core), order);
        }
    }
    // Rows are hit in that order, the first one from the top.
    assert_eq!(hit_id(&core, 50.0, (PANEL_PAD + 5.0) as f64), Some("s0".into()));
}

#[test]
fn questions_wrap_and_idle_sessions_fold() {
    let mut core = pill_core(2);
    core.expanded = true;
    core.cfg.critters = true;
    let plain = core.desired_size().1 as f32;
    core.state.sessions.get_mut("s1").unwrap().status = Status::Idle;
    assert_eq!(core.desired_size().1 as f32, plain - CRITTER_ROW_H + FOLDED_H);
    let folded = core.desired_size().1 as f32;
    let s = core.state.sessions.get_mut("s0").unwrap();
    (s.status, s.title) = (Status::NeedsInput, Some("Add rate limiting".into()));
    s.activity = "Allow? Bash · Run database migration: npm run migrate on the staging database".into();
    let st = core.style();
    let ask = placed(&core).swap_remove(0).ask;
    let lines = ask.len();
    assert!(lines >= 2 && ask.iter().all(|l| !l.ends_with('…')));
    let grown = core.desired_size().1 as f32 - folded;
    assert_eq!(grown, st.sub_top() + (lines + 1) as f32 * SUB_H + SUB_PAD - CRITTER_ROW_H);
    // Nothing to answer about one that failed.
    core.state.sessions.get_mut("s0").unwrap().status = Status::Error;
    assert_eq!(core.desired_size().1 as f32, folded + grown - SUB_H);
}

#[test]
fn the_panel_fits_the_screen() {
    let mut core = pill_core(16);
    core.cfg.critters = true;
    for s in core.state.sessions.values_mut() {
        (s.title, s.branch) = (Some("Title".into()), Some("main".into()));
    }
    for (id, status, seen) in [
        ("s3", Status::NeedsInput, true),
        ("s4", Status::Error, false),
        ("s5", Status::Done, true),
        ("s6", Status::Done, false),
    ] {
        let s = core.state.sessions.get_mut(id).unwrap();
        (s.status, s.seen) = (status, seen);
    }
    core.expanded = true;
    let full = core.desired_size().1;
    // Plenty of room: every row is whole.
    core.set_screen_height(Some(4000.0));
    assert_eq!(core.desired_size().1, full);
    core.set_screen_height(Some(800.0));
    let h = core.desired_size().1;
    let margins = 2 * core.cfg.margin as u32;
    assert!(h < full && h + margins <= 800, "{h} of {full}");
    // Those that call keep all of theirs, and what is read goes before what is at work.
    let small = |core: &Core| placed(core).into_iter().filter(|r| r.small).map(|r| r.id).collect::<Vec<_>>();
    let folded = |id: &str| small(&core).iter().any(|s| s == id);
    assert!(!folded("s3") && !folded("s4") && !folded("s6") && folded("s5"));
    core.set_screen_height(Some(full as f32 + margins as f32 - 10.0));
    assert_eq!(small(&core), ["s5"]);
    // The bubble is not drawn on a folded row, so it is not there to click.
    core.cfg.messages = true;
    core.set_screen_height(Some(300.0));
    let first = placed(&core).swap_remove(0);
    let (x, y) = first.bubble;
    assert!(first.small);
    assert!(!matches!(core.hit(x as f64, y as f64), Some(Target::Message(_))));
    let (w, h) = core.desired_size();
    assert!(core.render(w, h, 1.0).is_some());
}

#[test]
fn the_panel_says_who_else_edits_there() {
    let height = |who: &[usize]| {
        let mut core = editing(who);
        core.expanded = true;
        core.desired_size().1 as f32
    };
    // A line each, under rows that had none.
    assert!(height(&[0, 1]) - height(&[]) >= 2.0 * SUB_H - 8.0, "{} {}", height(&[0, 1]), height(&[]));
}

#[test]
fn rows_fill_the_panel_without_gaps() {
    let mut core = pill_core(4);
    core.expanded = true;
    let s = core.state.sessions.get_mut("s1").unwrap();
    (s.status, s.activity) =
        (Status::NeedsInput, "Allow? Bash · a rather long command that takes more than a single line".into());
    core.state.sessions.get_mut("s2").unwrap().status = Status::Idle;
    core.state.sessions.get_mut("s3").unwrap().branch = Some("main".into());
    for height in [None, Some(150.0)] {
        core.set_screen_height(height);
        let view = core.lineup();
        let panel = core.panel(&view.sessions);
        for pair in panel.rows.windows(2) {
            assert_eq!(pair[0].top + pair[0].h, pair[1].top);
        }
        let last = panel.rows.last().unwrap();
        assert!((last.top + last.h - panel.foot()).abs() < 1.0);
        // Whatever is drawn in a row is hit as that row.
        for row in &panel.rows {
            let (x, y, r) = row.spot(&panel.st);
            for y in [y - r * 0.5, y + r * 0.5] {
                assert_eq!(panel.hit(x, y), Some(Target::Session(row.s.id.clone())));
            }
        }
    }
}
