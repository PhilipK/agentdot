//! The collapsed pill, a row or a column of sessions.

use super::icons::{draw_clock, draw_cog, draw_listening, draw_mic, draw_walkie, draw_waves};
use super::lineup::urgent_color;
use super::style::{BURROW_EDGE, CLOCK, GAP, LABEL_SIZE, PAD, PILL_EDGE, Style};
use super::usage::{LimitView, stable_width};
use crate::art::meadow::{self, Meadow};
use crate::art::{self, Den, Figure, Look, burrow, dots};
use crate::cast::Flower;
use crate::render::{Painter, Rgba};
use crate::session::{Session, Speech, Status, Walk};

pub(super) fn draw_dots(p: &mut Painter, start: f32, mid: f32, sessions: &[Session], t: f32, st: &mut Style) {
    let place = |at: f32| if st.vertical { (mid, at) } else { (at, mid + st.low) };
    let spots: Vec<(f32, f32)> = st.dots_at(sessions, start).into_iter().map(place).collect();
    st.scene.news = art::news(sessions, st.now).map(|i| (i, spots[i].0, spots[i].1));
    if st.ghost {
        return;
    }
    for (i, (s, &(cx, cy))) in sessions.iter().zip(&spots).enumerate() {
        st.scene.den = den(sessions, &spots, i, st);
        let f = Figure { s, i, x: cx, y: cy, r: st.dot / 2.0, now: st.now, t };
        art::draw(p, &f, &st.scene);
        if s.left.is_none() {
            walkie_signs(p, &f, st.look.animals());
        }
        // Animals bring their young, and the panel has the rest.
        if s.left.is_none() && !st.look.animals() {
            dots::extras(p, &f);
        }
    }
    if !st.scene.detail || !st.look.animals() {
        return;
    }
    // Over the neighbours too.
    for (i, (s, &(x, y))) in sessions.iter().zip(&spots).enumerate().filter(|(_, (s, _))| s.left.is_none()) {
        let f = Figure { s, i, x, y, r: st.dot / 2.0, now: st.now, t };
        // Clear of the badge of a tile.
        let (x, y) = if st.look == Look::Burrow { burrow::over_head(&f) } else { (x - 14.0, y - f.r) };
        art::draw_say(p, (x, y - SAY_UP), SAY, p.pal.text, s, st.now, t);
    }
}

/// A sign beside a session for where a spoken reply to it stands, or the waves of an answer to
/// hear: a reply under way goes first.
fn walkie_signs(p: &mut Painter, f: &Figure, animals: bool) {
    let &Figure { s, x, y, r, t, .. } = f;
    let size = (r / 9.0).clamp(0.6, 1.6);
    let k = (r / 21.0).clamp(0.45, 1.0);
    let sign = (x + r * 0.95, y - r * 1.15);
    match s.walkie {
        Some(Walk::Listening) => {
            if animals {
                draw_listening(p, x, y - r * 0.9, r, t);
            }
            draw_mic(p, sign.0, sign.1, k, t, false);
        }
        Some(Walk::Writing) => art::badge::draw(p, sign.0, sign.1, 1.9 * k, t, crate::session::Busy::Write, 1.0),
        Some(Walk::Failed) => draw_mic(p, sign.0, sign.1, k, t, true),
        walk => {
            if let Some(speech @ (Speech::Unheard | Speech::Playing)) = s.speech {
                draw_waves(p, x + r * 0.95, y - r * 0.75, size, p.pal.text, t, speech == Speech::Playing);
            } else if walk == Some(Walk::CanReply) && s.seen {
                draw_walkie(p, sign.0, sign.1, k * 0.8);
            }
        }
    }
}

/// How large what animals say is in a large pill, and how far up it starts.
const SAY: f32 = 0.62;
const SAY_UP: f32 = 5.5;

/// The dots in the pill or strip, starting at `start` along it, whose middle is at `mid` across it.
/// The hole session `i` of a row shares with neighbours that edit the same checkout.
pub(super) fn den(sessions: &[Session], spots: &[(f32, f32)], i: usize, st: &Style) -> Option<Den> {
    if st.vertical || st.look != Look::Burrow {
        return None;
    }
    let joined = |k: usize| sessions[k].edits_with(&sessions[k + 1]);
    let first = (0..i).rev().take_while(|&k| joined(k)).last().unwrap_or(i);
    let last = (i + 1..sessions.len()).take_while(|&k| joined(k - 1)).last().unwrap_or(i);
    let half = (st.dot + st.gap) / 2.0;
    let at = |k: usize| spots[k].0;
    let end = |k: usize, d: f32| if k == i { at(i) + d * 2.0 } else { at(i) + d };
    (first < last).then(|| Den { left: at(first), right: at(last), from: end(first, -half), to: end(last, half) })
}

/// Bold text starting at `at` along a pill or strip whose middle is at `mid` across it, reading
/// down in a column. Returns the length used.
pub(super) fn draw_label(p: &mut Painter, at: f32, mid: f32, text: &str, vertical: bool, c: Rgba) -> f32 {
    if vertical {
        p.text_down(text, mid - 4.0, at, LABEL_SIZE, true, c)
    } else {
        p.text(text, at, mid + 4.0, LABEL_SIZE, true, c)
    }
}

/// Clock plus countdown, placed like `draw_label`. Returns the length used.
pub(super) fn draw_countdown(p: &mut Painter, at: f32, mid: f32, text: &str, vertical: bool, c: Rgba) -> f32 {
    let clock = at + CLOCK / 2.0;
    let (cx, cy) = if vertical { (mid, clock) } else { (clock, mid) };
    draw_clock(p, cx, cy, c);
    CLOCK + 4.0 + draw_label(p, at + CLOCK + 4.0, mid, text, vertical, c)
}

/// The settings cog of a pill that does not open into the panel on hover: its length along the
/// pill, and its click target size.
pub(super) const COG: f32 = 16.0;
pub(super) const COG_HIT: f32 = 20.0;

/// The gap after the cog of a pill, or none when it stands in the middle of an empty one in place
/// of the ring.
pub(super) fn cog_end(st: &Style, empty: bool, countdown: bool) -> Option<f32> {
    match (empty, countdown) {
        (true, false) => None,
        (true, true) => Some(PAD),
        (false, _) => Some(st.end),
    }
}

/// Center of the cog of a pill `len` long whose middle is at `mid` across it.
pub(super) fn cog_spot(len: f32, mid: f32, vertical: bool, end: Option<f32>) -> (f32, f32) {
    let along = end.map_or(len / 2.0, |end| len - end - COG / 2.0);
    if vertical { (mid, along) } else { (along, mid) }
}

/// The cog on a backdrop of its own, clear of the sky and the animals behind it.
fn draw_pill_cog(p: &mut Painter, (x, y): (f32, f32), hot: bool) {
    p.circle(x, y, 8.0, p.pal.background.a(0.85));
    draw_cog(p, x, y, hot);
}

/// A pill `w` x `h`. With `cog` it has the settings cog, lit when `Some(true)`.
#[allow(clippy::too_many_arguments)]
pub(super) fn draw_pill(
    p: &mut Painter,
    (w, h): (f32, f32),
    sessions: &[Session],
    label: Option<&str>,
    t: f32,
    opacity: f32,
    lv: &LimitView,
    garden: &[Flower],
    cog: Option<bool>,
    mut st: Style,
) {
    // Along the pill, and across it.
    let (len, mid) = if st.vertical { (h, w / 2.0) } else { (w, h / 2.0) };
    let urgent = sessions.iter().any(|s| s.status.is_urgent() && !s.seen && s.left.is_none());
    let call = urgent_color(&p.pal, sessions);
    // Critters are drawn for an opaque pill: it only fades while none of them is up to anything.
    let resting = |s: &Session| s.status == Status::Idle || (s.status == Status::Done && s.seen);
    let opacity = if st.look.animals() && !sessions.iter().all(resting) { 1.0 } else { opacity };
    let bg = p.pal.background.a(if sessions.is_empty() { 0.55 } else { 0.86 } * opacity);
    let pulse = 0.55 + 0.45 * (t * std::f32::consts::TAU * 0.55).sin().abs();
    let i = 0.75;
    let (bw, bh, r) = (w - 2.0 * i, h - 2.0 * i, mid - i);
    let burrow = st.look == Look::Burrow && !sessions.is_empty();
    if burrow {
        let rows = st.vertical.then(|| st.dots_at(sessions, st.start));
        // The sun keeps clear of the label and the countdown, and crosses the top of a column.
        let long = if st.vertical { w } else { st.start + st.dots_len(sessions) + st.end };
        let meadow = st.scene.detail.then(|| meadow_of(sessions, &st, (w, h), long, mid, garden));
        burrow::landscape(
            p,
            (0.0, 0.0),
            (w, h),
            long,
            lv.sky(),
            mid + st.low,
            st.dot / 2.0,
            rows.as_deref(),
            t,
            opacity,
            urgent,
            meadow.as_ref(),
        );
        if let Some(m) = &meadow {
            let sky_h = m.ground.first().map_or(h, |g| g.2);
            meadow::alive(p, m, (w, sky_h), lv.sky() == burrow::Sky::Night, t, opacity, urgent);
        }
        st.scene.light = Some(burrow::light(lv.sky(), long));
        // Someone calls, or the user talks to one: the rest step back.
        st.scene.hush = urgent || sessions.iter().any(|s| s.walkie == Some(Walk::Listening));
        match urgent {
            true => burrow::border(p, w, h, call.a(pulse), 1.5),
            false if !st.ghost => burrow::border(p, w, h, BURROW_EDGE, 1.0),
            // The outline on its way draws the edge.
            false => {}
        }
    } else if urgent {
        // A question or failure takes the whole border over until it is seen.
        p.rrect(i, i, bw, bh, r, Some(bg), Some((call.a(pulse), 1.5)));
    } else {
        // The border doubles as the usage ring, a full lap at 100%.
        p.rrect(i, i, bw, bh, r, Some(bg), (!st.ghost).then_some((p.pal.text.a(PILL_EDGE), 1.0)));
        if let Some(pct) = lv.session {
            p.stadium_progress(i, i, bw, bh, pct / 100.0, 1.5, lv.ring_color(&p.pal, pct).a(0.9));
        }
    }
    let countdown = lv.countdown();
    if let Some(hot) = cog {
        let end = cog_end(&st, sessions.is_empty(), countdown.is_some());
        draw_pill_cog(p, cog_spot(len, mid, st.vertical, end), hot);
    }
    if sessions.is_empty() {
        match &countdown {
            Some(c) => {
                draw_countdown(p, PAD, mid, c, st.vertical, p.pal.error);
            }
            // The cog takes its place.
            None if cog.is_some() => {}
            None => p.ring(w / 2.0, h / 2.0, 2.5, 1.1, p.pal.faint.a(0.8)),
        }
        return;
    }
    draw_dots(p, st.start, mid, sessions, t, &mut st);
    if burrow && !urgent {
        let long = if st.vertical { w } else { st.start + st.dots_len(sessions) + st.end };
        burrow::sun(p, lv.sky(), lv.pace(), long, opacity);
    }
    let mut at = st.start + st.dots_len(sessions) + GAP + st.sign;
    if let Some(label) = label {
        let reserve =
            countdown.as_ref().map_or(0.0, |c| GAP + st.sign + CLOCK + 4.0 + stable_width(p.fonts, c, LABEL_SIZE));
        let max = len - at - st.end - reserve;
        let text = p.fonts.fit(label, LABEL_SIZE, true, max);
        let long = p.fonts.measure(&text, LABEL_SIZE, true);
        if burrow {
            draw_sign(p, at, mid, long, &st);
        }
        at += draw_label(p, at, mid, &text, st.vertical, painted(call, &st, burrow)) + GAP + st.sign;
    }
    if let Some(c) = &countdown {
        if burrow {
            draw_sign(p, at, mid, CLOCK + 4.0 + stable_width(p.fonts, c, LABEL_SIZE), &st);
        }
        draw_countdown(p, at, mid, c, st.vertical, painted(p.pal.error, &st, burrow));
    }
}

/// `c` as it is on a board of wood.
fn painted(c: Rgba, st: &Style, burrow: bool) -> Rgba {
    if burrow && st.scene.detail { art::over(c, Rgba(255, 255, 255, 1.0), 0.3) } else { c }
}

/// A dark board behind a text `long` in front of the landscape.
pub(super) fn draw_sign(p: &mut Painter, at: f32, mid: f32, long: f32, st: &Style) {
    let (a, b) = (at - 3.5, long + 7.0);
    let vertical = st.vertical;
    if st.scene.detail {
        // Of wood, on posts in the ground.
        let (frame, wood) = (Rgba::hex(0x43290f), Rgba::hex(0x5a3a1c));
        let (x, y, w, h) = if vertical { (mid - 8.5, a, 17.0, b) } else { (a, mid - 8.5, b, 17.0) };
        if !vertical {
            for post in [x + 5.0, x + w - 7.0] {
                p.rrect(post, y + h - 1.0, 2.0, mid + st.low + 11.0 - (y + h), 0.8, Some(Rgba::hex(0x7d5730)), None);
            }
        }
        p.rrect(x, y, w, h, 3.5, Some(frame), None);
        p.rrect(x + 0.9, y + 0.9, w - 1.8, h - 1.8, 2.7, Some(wood), None);
        for k in [1.0, 2.0] {
            match vertical {
                true => p.rrect(x + w * k / 3.0, y + 3.0, 0.4, h - 6.0, 0.2, Some(frame), None),
                false => p.rrect(x + 3.0, y + h * k / 3.0, w - 6.0, 0.4, 0.2, Some(frame), None),
            }
        }
        return;
    }
    let c = Some(p.pal.background.a(0.92));
    match vertical {
        true => p.rrect(mid - 8.5, a, 17.0, b, 5.0, c, None),
        false => p.rrect(a, mid - 8.5, b, 17.0, 5.0, c, None),
    }
}

/// What grows on the ground and the ledges of a pill `w` x `h`, its animals taking up the first `long`.
fn meadow_of(sessions: &[Session], st: &Style, (w, h): (f32, f32), long: f32, mid: f32, garden: &[Flower]) -> Meadow {
    let at = st.dots_at(sessions, st.start);
    let floor = |middle: f32| middle + st.dot / 2.0 * burrow::GROUND - 0.5;
    let (ground, spots) = match st.vertical {
        true => {
            let heights: Vec<f32> = at.iter().map(|&y| floor(y)).filter(|&y| y < h).collect();
            (heights.iter().map(|&y| (2.0, w - 2.0, y)).collect(), meadow::column_spots(&heights, w))
        }
        false => {
            let y = floor(mid + st.low);
            let mut spots = meadow::row_spots(&at, st.dot + st.gap, y);
            spots.retain(|s| (4.0..long - 2.0).contains(&s.0));
            (vec![(0.0, w, y)], spots)
        }
    };
    Meadow { ground, spots, flowers: garden.to_vec(), now: st.now }
}

pub(super) fn draw_flash(p: &mut Painter, w: f32, h: f32, text: &str, opacity: f32) {
    p.rrect(
        0.75,
        0.75,
        w - 1.5,
        h - 1.5,
        h / 2.0,
        Some(p.pal.background.a(0.86 * opacity)),
        Some((p.pal.text.a(0.10), 1.0)),
    );
    p.text(text, PAD + 2.0, h / 2.0 + 4.0, LABEL_SIZE, true, p.pal.text);
}
