use super::*;

#[test]
fn critters_grow_the_pill() {
    let mut core = pill_core(3);
    let plain = core.desired_size();
    core.cfg.critters = true;
    let (w, h) = core.desired_size();
    assert!(w > plain.0 && h == CRITTER_PILL_H as u32);
    // Each critter is hit at its own center.
    for i in 0..3 {
        let x = PAD + CRITTER_DOT / 2.0 + i as f32 * (CRITTER_DOT + CRITTER_GAP);
        assert_eq!(hit_id(&core, x as f64, 17.0), Some(format!("s{i}")));
    }
}

#[test]
fn vertical_pill_is_a_column() {
    let mut core = pill_core(3);
    for critters in [false, true] {
        core.cfg.critters = critters;
        core.cfg.layout = Layout::Horizontal;
        let row = core.desired_size();
        core.cfg.layout = Layout::Vertical;
        let (w, h) = core.desired_size();
        assert!(w == row.1 && h > 2 * w, "{w}x{h}");
        let st = core.style();
        for i in 0..3 {
            let y = st.start + st.dot / 2.0 + i as f32 * (st.dot + st.gap);
            assert_eq!(hit_id(&core, 1.0, y as f64), Some(format!("s{i}")));
            assert_eq!(hit_id(&core, w as f64 - 1.0, y as f64), Some(format!("s{i}")));
        }
        // The label and the countdown make it longer, not wider.
        core.state.sessions.get_mut("s1").unwrap().status = Status::NeedsInput;
        let (lw, lh) = core.desired_size();
        assert!(lw == w && lh > h);
        assert!(core.render(lw, lh, 1.0).is_some());
        core.state.sessions.get_mut("s1").unwrap().status = Status::Working;
    }
}

#[test]
fn large_doubles_the_pill() {
    let mut core = pill_core(3);
    for (critters, layout) in [(true, Layout::Horizontal), (true, Layout::Vertical), (false, Layout::Horizontal)] {
        (core.cfg.critters, core.cfg.layout, core.cfg.large) = (critters, layout, Large::Off);
        let small = core.desired_size();
        core.cfg.large = Large::Panel;
        assert_eq!(core.desired_size(), small);
        core.cfg.large = Large::Both;
        let both = core.desired_size();
        core.cfg.large = Large::Pill;
        let (w, h) = core.desired_size();
        assert_eq!((w, h), both);
        let pads = if critters && layout == Layout::Horizontal { 4.0 * (LARGE_PAD - PAD) } else { 0.0 };
        assert_eq!((w, h), (small.0 * 2 + pads as u32, small.1 * 2));
        assert!(core.render(w, h, 1.0).is_some());
        let st = core.style();
        for i in 0..3 {
            let at = ((st.start + st.dot / 2.0 + i as f32 * (st.dot + st.gap)) * LARGE) as f64;
            let (x, y) = if st.vertical { (10.0, at) } else { (at, 10.0) };
            assert_eq!(hit_id(&core, x, y), Some(format!("s{i}")));
        }
    }
    // Hidden stays hidden.
    core.state.sessions.clear();
    assert_eq!(core.desired_size(), (1, 1));
}

#[test]
fn borders_tell_failures_and_usage_from_questions() {
    let pal = Palette::default();
    let mut a = session(0);
    let mut b = session(1);
    a.status = Status::NeedsInput;
    assert_eq!(urgent_color(&pal, &[a.clone(), b.clone()]), pal.attention);
    // The color of the one the label names.
    b.status = Status::Error;
    let name = most_urgent([&a, &b]).unwrap().project();
    assert_eq!((name, urgent_color(&pal, &[a, b])), ("p1".into(), pal.error));
    let lv = LimitView { levels: true, ..LimitView::default() };
    assert_eq!([50.0, 94.0, 95.0].map(|pct| lv.ring_color(&pal, pct)), [pal.usage, pal.usage, pal.error]);
}

#[test]
fn pace_compares_what_is_used_with_the_time_gone() {
    const MIN: u64 = 60_000;
    let lv = |used: f32, left_min: u64| LimitView {
        session: Some(used),
        resets_in: Some(left_min * MIN),
        ..LimitView::default()
    };
    // 166 of 300 minutes gone.
    assert!((lv(85.0, 134).pace().unwrap() - 166.0 / 300.0).abs() < 0.001);
    // 85% in 166 minutes leaves 29 for the rest.
    assert_eq!(lv(85.0, 134).runs_out_in().map(|ms| ms / MIN), Some(29));
    // It lasts, or only just does not.
    assert_eq!(lv(40.0, 134).runs_out_in(), None);
    assert_eq!(lv(56.0, 134).runs_out_in(), None);
    // Too early to tell, not known, used up, or past its end.
    assert_eq!((lv(9.0, 285).pace(), lv(9.0, 285).runs_out_in()), (None, None));
    assert_eq!(LimitView { session: Some(50.0), ..LimitView::default() }.pace(), None);
    assert_eq!(lv(100.0, 134).runs_out_in(), None);
    assert_eq!(LimitView { resets_in: Some(100 * MIN), ..LimitView::default() }.pace(), None);
    assert_eq!(lv(50.0, 400).pace(), None);
}
