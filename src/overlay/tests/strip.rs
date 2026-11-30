use super::*;

/// Center x of the `i`th dot in the strip.
fn dot_x(i: usize) -> f64 {
    (STRIP_PAD + dots::SIZE / 2.0 + i as f32 * (dots::SIZE + GAP)) as f64
}

#[test]
fn the_menu_bar_strip_ignores_layout_and_large() {
    let mut core = bar_core(3);
    core.cfg.critters = true;
    let size = core.strip_size(22.0);
    (core.cfg.layout, core.cfg.large) = (Layout::Vertical, Large::Both);
    assert_eq!(core.strip_size(22.0), size);
    let x = STRIP_PAD + STRIP_CRITTER / 2.0 + STRIP_CRITTER + CRITTER_GAP;
    assert_eq!(hit_id(&core, x as f64, 11.0), Some("s1".into()));
}

#[test]
fn strip_critters_fit_a_menu_bar() {
    let mut core = bar_core(2);
    core.cfg.critters = true;
    for i in 0..2 {
        let x = STRIP_PAD + STRIP_CRITTER / 2.0 + i as f32 * (STRIP_CRITTER + CRITTER_GAP);
        assert_eq!(hit_id(&core, x as f64, 11.0), Some(format!("s{i}")));
    }
    // Feet and the task bar below them stay inside a 22 px bar.
    let below = STRIP_CRITTER / 2.0 + 1.8 + 1.6;
    assert!(11.0 + STRIP_CRITTER_LOW + below <= 22.0);
    assert_eq!(core.strip_size(22.0).1, 22);
}

#[test]
fn no_dragging_in_the_menu_bar() {
    let mut core = bar_core(2);
    // Past the dots, so the click it turns into hits nothing.
    core.pointer_enter(1000.0, 10.0);
    core.press(Button::Left, Some((100.0, 10.0)));
    assert!(!core.pressed());
}

#[test]
fn bar_mode_keeps_window_for_the_panel_only() {
    let mut core = bar_core(2);
    assert_eq!(core.desired_size(), (1, 1));
    assert!(core.window_hidden());
    core.expanded = true;
    assert!(!core.window_hidden());
    assert_eq!(core.desired_size().0, PANEL_W as u32);
}

#[test]
fn strip_caps_dots_and_hits_only_shown_ones() {
    let mut core = bar_core(STRIP_MAX + 2);
    let ids: Vec<String> = core.view().sessions.iter().map(|s| s.id.clone()).collect();
    assert_eq!(hit_id(&core, dot_x(0), 5.0).as_deref(), Some(ids[0].as_str()));
    assert_eq!(hit_id(&core, dot_x(STRIP_MAX - 1), 5.0).as_deref(), Some(ids[STRIP_MAX - 1].as_str()));
    assert_eq!(hit_id(&core, dot_x(STRIP_MAX), 5.0), None);
    // Ten sessions draw no wider than eight dots plus the "+2".
    let (w, h) = core.strip_size(22.0);
    assert_eq!(h, 22);
    let eight = STRIP_PAD * 2.0 + 8.0 * dots::SIZE + 7.0 * GAP;
    assert!((w as f32) > eight && (w as f32) < eight + 40.0, "{w}");
    assert!(core.render_strip(w, h, 2.0, true).is_some());
}

#[test]
fn strip_hits_dots_while_the_panel_is_open() {
    let mut core = bar_core(3);
    core.expanded = true;
    let first = core.view().sessions[0].id.clone();
    // Over the strip the x position picks a dot, not a panel row.
    core.pointer_on_strip(true);
    assert_eq!(hit_id(&core, dot_x(0), 5.0), Some(first.clone()));
    assert_eq!(hit_id(&core, dot_x(1), 5.0).as_deref(), Some(core.view().sessions[1].id.as_str()));
    // Over the panel the y position picks the row.
    core.pointer_on_strip(false);
    assert_eq!(hit_id(&core, 5.0, (PANEL_PAD + 2.0) as f64), Some(first));
}

#[test]
fn light_bar_swaps_only_default_colors() {
    let pal = Palette { done: Rgba::hex(0x123456), ..Palette::default() };
    let light = pal.on_light();
    assert_eq!(light.done, Rgba::hex(0x123456));
    assert_eq!(light.working, Palette::latte().working);
}
