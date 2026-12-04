//! Small drawings on buttons and in front of text.

use super::style::CLOCK;
use crate::render::{Painter, Rgba};

/// Small clock face for the limit countdown, centered on (`cx`, `cy`).
pub(super) fn draw_clock(p: &mut Painter, cx: f32, cy: f32, c: Rgba) {
    let r = CLOCK / 2.0 - 0.75;
    p.ring(cx, cy, r, 1.4, c);
    p.rrect(cx - 0.6, cy - r + 2.2, 1.2, r - 1.6, 0.6, Some(c), None);
    p.rrect(cx - 0.6, cy - 0.6, r - 1.8, 1.2, 0.6, Some(c), None);
}

/// The message button: a speech bubble with three dots, brighter with a soft backdrop on hover.
pub(super) fn draw_bubble(p: &mut Painter, cx: f32, cy: f32, hover: bool) {
    if hover {
        p.circle(cx, cy, 10.0, p.pal.text.a(0.10));
    }
    let c = if hover { p.pal.text } else { p.pal.subtle };
    let (bw, bh) = (13.0, 9.5);
    let (x, y) = (cx - bw / 2.0, cy - bh / 2.0 - 1.0);
    p.rrect(x, y, bw, bh, 3.5, Some(c), None);
    // The tail, under the bubble's left side.
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + 2.5, y + bh - 0.5);
    pb.line_to(x + 2.5, y + bh + 3.0);
    pb.line_to(x + 6.5, y + bh - 0.5);
    pb.close();
    if let Some(path) = pb.finish() {
        p.fill_shape(&path, c);
    }
    for k in -1..=1 {
        p.circle(cx + k as f32 * 3.2, y + bh / 2.0, 0.95, p.pal.background);
    }
}

/// The settings cog: eight teeth around a hollow hub, brighter with a soft backdrop on hover.
pub(super) fn draw_cog(p: &mut Painter, cx: f32, cy: f32, hover: bool) {
    if hover {
        p.circle(cx, cy, 9.5, p.pal.text.a(0.09));
    }
    let c = if hover { p.pal.text } else { p.pal.faint };
    let (outer, inner, teeth) = (6.2, 4.6, 8);
    let mut pb = tiny_skia::PathBuilder::new();
    let step = std::f32::consts::TAU / teeth as f32;
    for k in 0..teeth {
        let a = k as f32 * step;
        // Each tooth: a flat top over its middle 40%, sloping down to the body between teeth.
        let pts =
            [(a - step * 0.30, inner), (a - step * 0.16, outer), (a + step * 0.16, outer), (a + step * 0.30, inner)];
        for (i, (ang, r)) in pts.into_iter().enumerate() {
            let (x, y) = (cx + ang.cos() * r, cy + ang.sin() * r);
            if k == 0 && i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
    }
    pb.close();
    if let Some(path) = pb.finish() {
        p.fill_shape(&path, c);
    }
    p.circle(cx, cy, 2.1, p.pal.background);
}

/// Sound waves going out to the right from (`x`, `y`): an answer waits to be heard, or plays.
/// `size` 1 is as in the panel. They pulse, faster while the answer plays.
pub(super) fn draw_waves(p: &mut Painter, x: f32, y: f32, size: f32, c: Rgba, t: f32, playing: bool) {
    let speed = if playing { 2.2 } else { 0.8 };
    for k in 0..3 {
        let k = k as f32;
        // Each wave brightens in turn, from the inside out.
        let u = (t * speed - k * 0.22).rem_euclid(1.0);
        let a = 0.35 + 0.65 * (1.0 - u).powi(2);
        let r = (2.2 + k * 2.4) * size;
        p.arc(x, y, r, -0.75, 1.5, 1.2 * size.max(0.8), c.a(a));
    }
}

/// The listen button: a speaker, or a stop square while the answer plays, brighter with a soft
/// backdrop on hover.
pub(super) fn draw_speaker(p: &mut Painter, cx: f32, cy: f32, hover: bool, playing: bool) {
    if hover {
        p.circle(cx, cy, 10.0, p.pal.text.a(0.10));
    }
    let c = if hover { p.pal.text } else { p.pal.subtle };
    if playing {
        p.rrect(cx - 3.6, cy - 3.6, 7.2, 7.2, 1.5, Some(c), None);
        return;
    }
    // The box and the cone, then two waves.
    let x = cx - 5.0;
    p.rrect(x, cy - 2.0, 3.0, 4.0, 0.6, Some(c), None);
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + 2.5, cy - 2.0);
    pb.line_to(x + 6.0, cy - 5.0);
    pb.line_to(x + 6.0, cy + 5.0);
    pb.line_to(x + 2.5, cy + 2.0);
    pb.close();
    if let Some(path) = pb.finish() {
        p.fill_shape(&path, c);
    }
    for r in [3.2, 6.0] {
        p.arc(x + 6.5, cy, r, -0.8, 1.6, 1.3, c);
    }
}
