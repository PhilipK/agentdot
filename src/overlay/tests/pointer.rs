use super::*;

#[test]
fn critters_pace_frames_by_what_moves() {
    let mut core = pill_core(1);
    core.cfg.critters = true;
    let now = now_ms();
    let set = |core: &mut Core, status, since| {
        let s = core.state.sessions.get_mut("s0").unwrap();
        (s.status, s.since) = (status, since);
    };
    set(&mut core, Status::Done, now);
    assert_eq!(core.interval(), Duration::from_millis(33));
    set(&mut core, Status::Done, now - 60_000);
    assert_eq!(core.interval(), Duration::from_millis(200));
    set(&mut core, Status::Working, now - 60_000);
    assert_eq!(core.interval(), Duration::from_millis(50));
    core.cfg.critters = false;
    set(&mut core, Status::Done, now);
    assert_eq!(core.interval(), Duration::from_millis(500));
}

#[test]
fn the_mouse_does_not_set_the_pace_of_drawing() {
    let mut core = pill_core(1);
    core.cfg.critters = true;
    let (w, h) = core.desired_size();
    assert!(core.needs_draw());
    core.render(w, h, 1.0).unwrap();
    assert!(!core.needs_draw());
    // Enough to look at the pointer soon, but not for every step it takes.
    core.pointer_motion(5.0, 5.0);
    assert!(!core.needs_draw());
    assert_eq!(core.interval(), Duration::from_millis(33));
    core.drawn = Instant::now().checked_sub(Duration::from_millis(33));
    assert!(core.needs_draw());
    core.render(w, h, 1.0).unwrap();
    assert!(!core.moved);
    // What changes shows right away.
    core.changed();
    assert!(core.needs_draw());
}

#[test]
fn a_pointer_passing_over_the_pill_leaves_it_at_rest() {
    let mut core = pill_core(1);
    core.cfg.critters = true;
    let s = core.state.sessions.get_mut("s0").unwrap();
    (s.status, s.since) = (Status::Done, now_ms() - 60_000);
    core.pointer_enter(5.0, 5.0);
    core.pointer_leave();
    assert_eq!(core.interval(), Duration::from_millis(50));
    core.left_at = Instant::now().checked_sub(Duration::from_secs(1));
    core.tick();
    assert_eq!(core.interval(), Duration::from_millis(200));
}

#[test]
fn dragging_the_pill_moves_it_to_the_nearest_corner() {
    let screen = (1920.0, 1080.0);
    let mut core = pill_core(2);
    let (w, h) = core.desired_size();
    // Top right pill, held at its left end.
    let origin = crate::config::origin(core.cfg.corner, core.cfg.gaps(), (w as f64, h as f64), screen);
    core.pointer_enter(5.0, 10.0);
    let start = (origin.0 + 5.0, origin.1 + 10.0);
    core.press(Button::Left, Some(start));
    // A wobble is still a click.
    core.drag((start.0 + 2.0, start.1 + 1.0), screen);
    assert!(!core.dragging());
    assert_eq!(core.cfg.offset, None);
    // Down to the bottom left quarter.
    core.drag((305.0, 810.0), screen);
    assert!(core.dragging());
    assert!(!core.hidden());
    assert_eq!(core.cfg.corner, Corner::BottomLeft);
    let o = core.cfg.offset.unwrap();
    assert_eq!((o.x, o.y), (300, 1080 - 800 - h as i32));
    let at = crate::config::origin(core.cfg.corner, core.cfg.gaps(), (w as f64, h as f64), screen);
    assert_eq!(at, (300.0, 800.0));
    core.release();
    assert!(!core.pressed());
    // The position stays after the drop.
    assert_eq!(core.cfg.offset, Some(o));
}

#[test]
fn dragging_onto_another_display_moves_the_pill_there() {
    let screen = (1920.0, 1080.0);
    let mut core = pill_core(2);
    core.pointer_enter(5.0, 10.0);
    core.press(Button::Left, Some((1700.0, 30.0)));
    // A click does not pick a display.
    core.drag_monitor(r"\\.\DISPLAY2");
    assert_eq!(core.cfg.monitor, None);
    core.drag((1500.0, 300.0), screen);
    assert!(core.dragging());
    core.drag_monitor(r"\\.\DISPLAY2");
    assert_eq!(core.cfg.monitor.as_deref(), Some(r"\\.\DISPLAY2"));
    // And back again.
    core.drag_monitor(r"\\.\DISPLAY1");
    assert_eq!(core.cfg.monitor.as_deref(), Some(r"\\.\DISPLAY1"));
    core.release();
    assert_eq!(core.cfg.monitor.as_deref(), Some(r"\\.\DISPLAY1"));
}

/// A core with critters whose panel has opened under a pointer on the `i`th of `n` animals.
fn opened_on(i: usize, n: usize) -> (Core, (f64, f64)) {
    let mut core = pill_core(n);
    core.cfg.critters = true;
    let st = core.style();
    let x = st.dots_at(&core.cast(), st.start)[i] as f64;
    let pill = core.desired_size();
    core.pointer_enter(x, 17.0);
    core.hover_since = Some(Instant::now() - Duration::from_secs(1));
    core.tick();
    assert!(core.expanded);
    // Where the pointer is in the window, which has grown: anchored at its top right.
    (core, (x + PANEL_W as f64 - pill.0 as f64, 17.0))
}

#[test]
fn a_click_goes_to_the_animal_the_panel_opened_under() {
    for i in 0..4 {
        let (mut core, at) = opened_on(i, 4);
        let id = Some(format!("s{i}"));
        let hit = |core: &Core| core.hover.and_then(|(x, y)| hit_id(core, x, y));
        // Already while it opens, before and after the compositor tells where the pointer is now.
        assert_eq!(hit(&core), id);
        core.pointer_motion(at.0, at.1);
        assert_eq!(hit(&core), id);
        core.morph = None;
        assert_eq!(hit(&core), id);
        // A hand is not that steady.
        core.pointer_motion(at.0 - 2.0, at.1 + 2.0);
        assert_eq!(hit(&core), id);
        // Moved off, it is about the rows, and stays so on the way back.
        core.pointer_motion(at.0 - 30.0, at.1);
        assert_eq!(hit(&core), Some("s0".into()));
        core.pointer_motion(at.0, at.1);
        assert_eq!(hit(&core), Some("s0".into()));
    }
}

#[test]
fn the_animal_aimed_at_is_forgotten_as_the_panel_shuts_or_it_leaves() {
    let (mut core, at) = opened_on(2, 3);
    core.pointer_motion(at.0, at.1);
    core.morph = None;
    core.state.sessions.remove("s2");
    assert_eq!(hit_id(&core, at.0, at.1), Some("s0".into()));
    let (mut core, _) = opened_on(1, 3);
    core.set_expanded(false);
    assert!(core.aim.is_none());
    // Opened by command, there is none.
    core.set_expanded(true);
    assert!(core.aim.is_none());
}

#[test]
fn an_animal_in_the_pill_can_be_clicked_before_the_panel_opens() {
    let mut core = pill_core(3);
    core.cfg.critters = true;
    let st = core.style();
    let x = st.dots_at(&core.cast(), st.start)[1] as f64;
    core.pointer_enter(x, 17.0);
    // A short rest on the way to an animal leaves the pill as it is.
    core.hover_since = Some(Instant::now() - Duration::from_millis(300));
    core.tick();
    assert!(!core.expanded);
    assert_eq!(hit_id(&core, x, 17.0), Some("s1".into()));
    core.click(Button::Right);
    assert!(core.dismissed.contains_key("s1"));
    // Clicked, the panel stays shut however long the pointer rests or moves about.
    core.pointer_motion(x + 1.0, 17.0);
    core.hover_since = Some(Instant::now() - Duration::from_secs(1));
    core.tick();
    assert!(!core.expanded);
    // Once it has left and come back, resting opens it again.
    core.pointer_leave();
    core.pointer_enter(x, 17.0);
    core.hover_since = Some(Instant::now() - Duration::from_secs(1));
    core.tick();
    assert!(core.expanded);
}

#[test]
fn without_the_panel_on_hover_the_pill_has_a_cog_for_the_settings() {
    let mut core = pill_core(2);
    core.cfg.critters = true;
    let (w, h) = core.desired_size();
    core.cfg.panel_on_hover = false;
    // Room for the cog at the end, the same with the pointer on it or not.
    assert_eq!(core.desired_size(), (w + (GAP + super::super::pill::COG) as u32, h));
    let (cx, cy) = core.pill_cog_spot().unwrap();
    assert_eq!(core.hit(cx as f64, cy as f64), Some(Target::Settings));
    let st = core.style();
    let x = st.dots_at(&core.cast(), st.start)[1] as f64;
    assert_eq!(hit_id(&core, x, 17.0), Some("s1".into()));
    // Resting on the pill opens nothing, and the animals stay clickable.
    core.pointer_enter(x, 17.0);
    core.hover_since = Some(Instant::now() - Duration::from_secs(2));
    core.tick();
    assert!(!core.expanded);
    let (w, h) = core.desired_size();
    assert!(core.render(w, h, 1.0).is_some());
}

#[test]
fn an_empty_pill_without_the_panel_on_hover_has_its_cog_in_the_middle() {
    let mut core = pill_core(0);
    core.cfg.hide_when_empty = false;
    let size = core.desired_size();
    core.cfg.panel_on_hover = false;
    assert_eq!(core.desired_size(), size);
    let (cx, cy) = core.pill_cog_spot().unwrap();
    assert_eq!((cx, cy), (size.0 as f32 / 2.0, size.1 as f32 / 2.0));
    assert_eq!(core.hit(cx as f64, cy as f64), Some(Target::Settings));
}

#[test]
fn the_menu_bar_opens_the_panel_on_hover_whatever_the_setting() {
    let mut core = bar_core(2);
    core.cfg.panel_on_hover = false;
    assert!(core.opens_on_hover());
    assert!(core.pill_cog_spot().is_none());
    core.set_bar(false);
    assert!(!core.opens_on_hover());
}
