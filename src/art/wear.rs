//! Accessories, drawn on a head.

use super::{Place, around, fill, stroke};
use crate::render::{Painter, Rgba};
use std::f32::consts::{PI, TAU};

/// Points around a circle as large as a head, in unit space, y down.
fn round() -> Vec<(f32, f32)> {
    around(|a| (a.sin() * 0.93, -a.cos() * 0.93))
}

/// A scarf `w` wide on either side of the middle, whose ends are at height `y`, with its tail hanging
/// from `tail` of the way out.
pub(super) fn scarf(p: &mut Painter, pl: &Place, (y, w, tail): (f32, f32, f32), c: Rgba) {
    let band: Vec<(f32, f32)> = (-4..=4).map(|i| i as f32 / 4.0).map(|u| (u * w, y + 0.08 * (1.0 - u * u))).collect();
    stroke(p, pl.poly(&band, false), pl.r * 0.2, c);
    stroke(p, pl.poly(&[(w * tail, y + 0.05), (w * (tail + 0.17), y + 0.36)], false), pl.r * 0.2, c);
}

pub(super) fn bow(p: &mut Painter, pl: &Place, c: Rgba) {
    let (x, y) = (0.54, -0.68);
    for d in [-1.0f32, 1.0] {
        fill(p, pl.poly(&[(x, y), (x + 0.42 * d, y - 0.3), (x + 0.42 * d, y + 0.3)], true), c);
    }
    fill(p, pl.oval(x, y, 0.15, 0.15), c);
}

pub(super) fn glasses(p: &mut Painter, x: f32, y: f32, r: f32, gap: f32, c: Rgba) {
    let w = (r * 0.1).max(0.8);
    let rim = r * (gap - 0.04).min(0.32);
    for d in [-1.0, 1.0] {
        p.ring(x + d * r * gap, y, rim, w, c);
    }
}

/// Half the body's width at height `y`.
fn half_width(y: f32) -> f32 {
    let pts = round();
    let ends = pts.iter().zip(pts.iter().cycle().skip(1));
    ends.filter(|(a, b)| (a.1 <= y) != (b.1 <= y))
        .map(|(a, b)| (a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1)).abs())
        .fold(0.0, f32::max)
}

fn head_top() -> f32 {
    round().iter().map(|q| q.1).fold(0.0, f32::min)
}

/// Where a hat sits: its height, and half its width.
const HAT_SEAT: (f32, f32) = (-0.76, 0.5);

pub(super) fn top_hat(p: &mut Painter, pl: &Place, c: Rgba) {
    let (y, w) = HAT_SEAT;
    let top = y - 0.66;
    fill(p, pl.poly(&[(-w * 0.72, y), (-w * 0.82, top), (w * 0.82, top), (w * 0.72, y)], true), c);
    stroke(p, pl.poly(&[(-w * 1.3, y), (w * 1.3, y)], false), pl.r * 0.2, c);
}

pub(super) fn crown(p: &mut Painter, pl: &Place, c: Rgba) {
    let (y, w) = HAT_SEAT;
    let (y, top) = (y + 0.08, y - 0.58);
    let dip = y - 0.26;
    let pts =
        [(-w, y), (-w * 1.25, top), (-w * 0.5, dip), (0.0, top), (w * 0.5, dip), (w * 1.25, top), (w, y)];
    fill(p, pl.poly(&pts, true), c);
}

pub(super) fn headphones(p: &mut Painter, pl: &Place, face_y: f32, c: Rgba) {
    let w = half_width(face_y).max(0.6) + 0.04;
    let top = head_top() - 0.1;
    let band: Vec<(f32, f32)> = (0..=16)
        .map(|i| i as f32 / 16.0 * PI)
        .map(|a| (-a.cos() * w, face_y + (top - face_y) * a.sin()))
        .collect();
    stroke(p, pl.poly(&band, false), pl.r * 0.16, c);
    for d in [-1.0, 1.0] {
        fill(p, pl.oval(w * d, face_y, 0.23, 0.36), c);
    }
}

pub(super) fn balloon(p: &mut Painter, pl: &Place, c: Rgba) {
    let hand = (-half_width(0.3) + 0.06, 0.3);
    stroke(p, pl.poly(&[hand, (-1.1, -0.1), (-1.06, -0.7)], false), (pl.r * 0.09).max(0.8), c);
    fill(p, pl.oval(-1.06, -0.96, 0.33, 0.4), c);
}

pub(super) fn eyepatch(p: &mut Painter, pl: &Place, face_y: f32, gap: f32, c: Rgba) {
    // The strap clears the left eye, however wide open.
    let (up, down) = ((face_y - 0.6).max(head_top() + 0.14), face_y + 0.06);
    let strap = [(-half_width(up) + 0.05, up), (gap, face_y - 0.16), (half_width(down) - 0.05, down)];
    stroke(p, pl.poly(&strap, false), pl.r * 0.13, c);
    fill(p, pl.oval(gap, face_y, 0.29, 0.32), c);
}

pub(super) fn cape(p: &mut Painter, pl: &Place, c: Rgba) {
    let cape = [(-0.5, -0.4), (0.5, -0.4), (0.95, 0.1), (1.28, 0.98), (0.0, 0.86), (-1.28, 0.98), (-0.95, 0.1)];
    fill(p, pl.poly(&cape, true), c);
}

pub(super) fn flower(p: &mut Painter, pl: &Place, skin: Rgba, c: Rgba) {
    // On the other side than the bow.
    let (x, y) = (-0.6, -0.74);
    for a in (0..5).map(|i| i as f32 / 5.0 * TAU) {
        fill(p, pl.oval(x + a.sin() * 0.25, y - a.cos() * 0.25, 0.19, 0.19), c);
    }
    fill(p, pl.oval(x, y, 0.14, 0.14), skin);
}

pub(super) fn headband(p: &mut Painter, pl: &Place, face_y: f32, c: Rgba) {
    let y = (face_y - 0.48).max(head_top() + 0.2);
    let w = half_width(y).max(0.3) - 0.04;
    let band: Vec<(f32, f32)> = (-4..=4).map(|i| i as f32 / 4.0).map(|u| (u * w, y - 0.05 * (1.0 - u * u))).collect();
    stroke(p, pl.poly(&band, false), pl.r * 0.2, c);
    // The knot's two tails.
    for (dx, dy) in [(0.36, -0.16), (0.32, 0.22)] {
        stroke(p, pl.poly(&[(w, y), (w + dx, y + dy)], false), pl.r * 0.16, c);
    }
}
