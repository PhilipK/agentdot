//! Accessories, drawn on a head.

use super::head::{DUSK, Pen, WHITE};
use super::{Place, around, fill, over, stroke};
use crate::render::{Painter, Rgba};
use std::f32::consts::{PI, TAU};
use tiny_skia::Point;

/// Accessories, a color no coat has.
pub(super) const CLOTH: Rgba = Rgba::hex(0xff3d9a);
/// What else is on them where there is room to see it, next to the pink or on a coat of any color.
const DEEP: Rgba = Rgba::hex(0xa31566);
const PALE: Rgba = Rgba::hex(0xffc2de);
const PLUM: Rgba = Rgba::hex(0x35244f);
const GOLD: Rgba = Rgba::hex(0xffcf4a);
const BRASS: Rgba = Rgba::hex(0x9a6a12);
const TEAL: Rgba = Rgba::hex(0x1f8f84);

/// How cloth looks on the one who wears it.
#[derive(Clone, Copy)]
pub(super) struct Dye {
    /// How far colors fade into the dusk, 0 to 1.
    pub dim: f32,
    /// Large enough for more than the one color.
    pub fine: bool,
}

impl Dye {
    fn of(self, c: Rgba) -> Rgba {
        over(c, DUSK, self.dim).a(1.0)
    }

    fn cloth(self) -> Rgba {
        self.of(CLOTH)
    }

    /// This color where there is room for it, else that of all cloth.
    fn or_cloth(self, c: Rgba) -> Rgba {
        self.of(if self.fine { c } else { CLOTH })
    }
}

/// Points around a circle as large as a head, in unit space, y down.
fn round() -> Vec<(f32, f32)> {
    around(|a| (a.sin() * 0.93, -a.cos() * 0.93))
}

pub(super) fn scarf(p: &mut Painter, pl: &Place, dye: Dye) {
    let c = dye.cloth();
    // Height on the body, and half the body's width there.
    let (y, w) = (0.6, 0.68);
    let band: Vec<(f32, f32)> = (-4..=4).map(|i| i as f32 / 4.0).map(|u| (u * w, y + 0.08 * (1.0 - u * u))).collect();
    stroke(p, pl.poly(&band, false), pl.r * 0.2, c);
    stroke(p, pl.poly(&[(w * 0.55, y + 0.05), (w * 0.72, y + 0.36)], false), pl.r * 0.2, c);
    if dye.fine {
        // Stripes.
        for u in [-0.72, -0.24, 0.24] {
            let at = y + 0.08 * (1.0 - u * u);
            stroke(p, pl.poly(&[(u * w, at - 0.06), (u * w, at + 0.06)], false), pl.r * 0.09, dye.of(PALE));
        }
        stroke(p, pl.poly(&[(w * 0.58, y + 0.27), (w * 0.8, y + 0.25)], false), pl.r * 0.08, dye.of(PALE));
    }
}

pub(super) fn bow(p: &mut Painter, pl: &Place, dye: Dye) {
    let c = dye.cloth();
    let (x, y) = (0.54, -0.68);
    for d in [-1.0f32, 1.0] {
        fill(p, pl.poly(&[(x, y), (x + 0.42 * d, y - 0.3), (x + 0.42 * d, y + 0.3)], true), c);
    }
    if dye.fine {
        for d in [-1.0f32, 1.0] {
            stroke(p, pl.poly(&[(x + 0.1 * d, y), (x + 0.3 * d, y - 0.08)], false), pl.r * 0.06, dye.of(DEEP));
            stroke(p, pl.poly(&[(x + 0.1 * d, y), (x + 0.3 * d, y + 0.08)], false), pl.r * 0.06, dye.of(DEEP));
        }
    }
    fill(p, pl.oval(x, y, 0.15, 0.15), dye.or_cloth(DEEP));
}

pub(super) fn glasses(pen: &mut Pen, y: f32, gap: f32, dye: Dye) {
    let ((x, y), r) = (pen.at(0.0, y), pen.r);
    let w = (r * 0.1).max(0.8);
    let rim = r * (gap - 0.04).min(0.32);
    for d in [-1.0, 1.0] {
        let mut mid = Point::from_xy(x + d * r * gap, y);
        pen.turn.map_point(&mut mid);
        if dye.fine {
            pen.p.circle(mid.x, mid.y, rim, WHITE.a(0.16));
            let c = dye.cloth();
            let (ax, ay) = (mid.x + d * rim, mid.y);
            pen.p.rrect(ax.min(ax + d * r * 0.3), ay - w / 2.0, r * 0.3, w, w / 2.0, Some(c), None);
        }
        pen.p.ring(mid.x, mid.y, rim, w, dye.cloth());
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

pub(super) fn top_hat(p: &mut Painter, pl: &Place, dye: Dye) {
    let c = dye.cloth();
    let (y, w) = HAT_SEAT;
    let top = y - 0.66;
    let felt = dye.or_cloth(PLUM);
    fill(p, pl.poly(&[(-w * 0.72, y), (-w * 0.82, top), (w * 0.82, top), (w * 0.72, y)], true), felt);
    if dye.fine {
        let (a, b) = (y - 0.08, y - 0.32);
        fill(p, pl.poly(&[(-w * 0.73, a), (-w * 0.77, b), (w * 0.77, b), (w * 0.73, a)], true), c);
    }
    stroke(p, pl.poly(&[(-w * 1.3, y), (w * 1.3, y)], false), pl.r * 0.2, felt);
}

pub(super) fn crown(p: &mut Painter, pl: &Place, dye: Dye) {
    let c = dye.cloth();
    let (y, w) = HAT_SEAT;
    let (y, top) = (y + 0.08, y - 0.58);
    let dip = y - 0.26;
    let pts =
        [(-w, y), (-w * 1.25, top), (-w * 0.5, dip), (0.0, top), (w * 0.5, dip), (w * 1.25, top), (w, y)];
    if dye.fine {
        stroke(p, pl.poly(&pts, true), pl.r * 0.12, dye.of(BRASS));
    }
    fill(p, pl.poly(&pts, true), dye.or_cloth(GOLD));
    if dye.fine {
        stroke(p, pl.poly(&[(-w * 0.9, y - 0.07), (w * 0.9, y - 0.07)], false), pl.r * 0.13, c);
        for (x, y) in [(-w * 1.25, top), (0.0, top), (w * 1.25, top)] {
            fill(p, pl.oval(x, y, 0.1, 0.1), c);
        }
    }
}

pub(super) fn headphones(p: &mut Painter, pl: &Place, face_y: f32, dye: Dye) {
    let c = dye.cloth();
    let w = half_width(face_y).max(0.6) + 0.04;
    let top = head_top() - 0.1;
    let band: Vec<(f32, f32)> = (0..=16)
        .map(|i| i as f32 / 16.0 * PI)
        .map(|a| (-a.cos() * w, face_y + (top - face_y) * a.sin()))
        .collect();
    stroke(p, pl.poly(&band, false), pl.r * 0.16, dye.or_cloth(TEAL));
    for d in [-1.0, 1.0] {
        fill(p, pl.oval(w * d, face_y, 0.23, 0.36), c);
        if dye.fine {
            fill(p, pl.oval((w + 0.03) * d, face_y, 0.11, 0.22), dye.of(TEAL));
        }
    }
}

pub(super) fn balloon(p: &mut Painter, pl: &Place, dye: Dye) {
    let c = dye.cloth();
    let hand = (-half_width(0.3) + 0.06, 0.3);
    stroke(p, pl.poly(&[hand, (-1.1, -0.1), (-1.06, -0.7)], false), (pl.r * 0.09).max(0.8), c);
    fill(p, pl.oval(-1.06, -0.96, 0.33, 0.4), c);
    if dye.fine {
        fill(p, pl.oval(-1.16, -1.1, 0.08, 0.12), dye.of(PALE));
        fill(p, pl.poly(&[(-1.06, -0.6), (-1.15, -0.48), (-0.97, -0.48)], true), c);
    }
}

pub(super) fn eyepatch(p: &mut Painter, pl: &Place, face_y: f32, gap: f32, dye: Dye) {
    let c = dye.cloth();
    // The strap clears the left eye, however wide open.
    let (up, down) = ((face_y - 0.6).max(head_top() + 0.14), face_y + 0.06);
    let strap = [(-half_width(up) + 0.05, up), (gap, face_y - 0.16), (half_width(down) - 0.05, down)];
    stroke(p, pl.poly(&strap, false), pl.r * 0.13, c);
    fill(p, pl.oval(gap, face_y, 0.29, 0.32), dye.or_cloth(PLUM));
    if dye.fine {
        // A heart of the same pink as the strap.
        let pl = Place { cx: pl.cx + gap * pl.r * pl.sx, cy: pl.cy + face_y * pl.r, r: pl.r * 0.15, ..*pl };
        fill(p, pl.poly(&super::heart(), true), c);
    }
}

pub(super) fn cape(p: &mut Painter, pl: &Place, dye: Dye) {
    let c = dye.cloth();
    let cape = [(-0.5, -0.4), (0.5, -0.4), (0.95, 0.1), (1.28, 0.98), (0.0, 0.86), (-1.28, 0.98), (-0.95, 0.1)];
    fill(p, pl.poly(&cape, true), c);
    if dye.fine {
        for d in [-1.0f32, 1.0] {
            stroke(p, pl.poly(&[(0.9 * d, 0.15), (0.98 * d, 0.86)], false), pl.r * 0.08, dye.of(DEEP));
        }
    }
}

pub(super) fn flower(p: &mut Painter, pl: &Place, skin: Rgba, dye: Dye) {
    let c = dye.cloth();
    // On the other side than the bow.
    let (x, y) = (-0.6, -0.74);
    for a in (0..5).map(|i| i as f32 / 5.0 * TAU) {
        fill(p, pl.oval(x + a.sin() * 0.25, y - a.cos() * 0.25, 0.19, 0.19), c);
        if dye.fine {
            fill(p, pl.oval(x + a.sin() * 0.3, y - a.cos() * 0.3, 0.08, 0.08), dye.of(PALE));
        }
    }
    fill(p, pl.oval(x, y, 0.14, 0.14), if dye.fine { dye.of(GOLD) } else { skin });
}

pub(super) fn headband(p: &mut Painter, pl: &Place, face_y: f32, dye: Dye) {
    let c = dye.cloth();
    let y = (face_y - 0.48).max(head_top() + 0.2);
    let w = half_width(y).max(0.3) - 0.04;
    let band: Vec<(f32, f32)> = (-4..=4).map(|i| i as f32 / 4.0).map(|u| (u * w, y - 0.05 * (1.0 - u * u))).collect();
    stroke(p, pl.poly(&band, false), pl.r * 0.2, c);
    if dye.fine {
        let mid: Vec<(f32, f32)> = band.iter().map(|&(x, y)| (x * 0.94, y)).collect();
        stroke(p, pl.poly(&mid, false), pl.r * 0.06, dye.of(PALE));
    }
    // The knot's two tails.
    for (dx, dy) in [(0.36, -0.16), (0.32, 0.22)] {
        stroke(p, pl.poly(&[(w, y), (w + dx, y + dy)], false), pl.r * 0.16, c);
    }
}
