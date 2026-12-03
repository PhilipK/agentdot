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
