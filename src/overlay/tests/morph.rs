use super::*;

#[test]
fn the_pill_grows_into_the_panel_and_back() {
    let mut core = pill_core(3);
    core.cfg.critters = true;
    let pill = core.desired_size();
    core.set_expanded(true);
    let panel = core.panel_size(&core.lineup());
    // On its way the window has room for both, and nothing in it can be clicked.
    assert_eq!(core.desired_size(), (pill.0.max(panel.0), pill.1.max(panel.1)));
    assert!(core.morph.is_some() && core.hit(5.0, 5.0).is_none());
    let (w, h) = core.desired_size();
    assert!(core.render(w, h, 1.0).is_some());
    // Half way it turns back, from where it got to.
    core.morph = Some(Morph { at: Instant::now(), from: 0.5 });
    core.set_expanded(false);
    let back = core.openness().unwrap_or_default();
    assert!(back > 0.4 && back < 0.51, "{back}");
    // Once there, the window fits the pill again.
    core.morph = Some(Morph { at: Instant::now() - Duration::from_secs(1), from: 1.0 });
    core.tick();
    assert!(core.morph.is_none());
    assert_eq!(core.desired_size(), pill);
}

#[test]
fn the_outline_runs_from_the_pill_to_the_panel_in_the_corner() {
    let pill = Rect { x: 200.0, y: 0.0, w: 100.0, h: 34.0 };
    let panel = Rect { x: 0.0, y: 0.0, w: 300.0, h: 200.0 };
    let at = |e| Between { pill, round: 11.0, panel, e }.outline();
    assert_eq!(at(0.0), (pill, 11.0));
    assert_eq!(at(1.0), (panel, PANEL_R));
    let (mid, _) = at(0.5);
    // Anchored top right: the right edge stays put.
    assert_eq!((mid.x + mid.w, mid.y), (300.0, 0.0));
    assert!(mid.contains(250.0, 20.0) && !mid.contains(10.0, 150.0));
}

#[test]
fn a_pointer_beside_a_shrinking_panel_does_not_open_it_again() {
    let mut core = pill_core(2);
    core.set_expanded(true);
    core.morph = None;
    core.set_expanded(false);
    // Most of the way back to the pill.
    core.morph = Some(Morph { at: Instant::now(), from: 0.1 });
    let (w, h) = core.desired_size();
    // Where the panel was, now the empty end of the window.
    core.pointer_enter(5.0, h as f64 - 5.0);
    core.hover_since = Some(Instant::now() - Duration::from_secs(1));
    core.tick();
    assert!(!core.expanded, "{w}x{h}");
}

#[test]
fn dragging_the_panel_shuts_it_and_holds_the_pill_by_its_middle() {
    let screen = (1920.0, 1080.0);
    let mut core = pill_core(2);
    core.expanded = true;
    core.pointer_enter(200.0, 120.0);
    core.press(Button::Left, Some((1500.0, 300.0)));
    // Holding still does not open or close anything.
    core.tick();
    assert!(core.expanded);
    core.drag((1000.0, 300.0), screen);
    assert!(!core.expanded);
    let (w, h) = core.desired_size();
    let at = crate::config::origin(core.cfg.corner, core.cfg.gaps(), (w as f64, h as f64), screen);
    assert_eq!(core.cfg.corner, Corner::TopRight);
    assert!((at.0 + w as f64 / 2.0 - 1000.0).abs() <= 0.5 && (at.1 + h as f64 / 2.0 - 300.0).abs() <= 0.5);
    core.release();
    // The pill does not pop open under the pointer right after the drop.
    core.tick();
    assert!(!core.expanded);
}
