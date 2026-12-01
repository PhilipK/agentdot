//! What an animal at work holds where it is drawn large: the thing it works with, rather than a sign
//! that says so.

use super::head::{BEAK, Coat, Pen, WHITE, gaze};
use super::over;
use super::pose::Pose;
use crate::cast::Animal;
use crate::render::Rgba;
use crate::session::Busy;
use std::f32::consts::{PI, TAU};

/// Whether paws can hold something for it. The rest stays a thought or a sign.
pub(super) fn can_hold(what: Busy) -> bool {
    !matches!(what, Busy::Think | Busy::Compact | Busy::Quiet)
}

const SIDES: [f32; 2] = [-1.0, 1.0];
const WOOD: Rgba = Rgba::hex(0xf3e2c0);
const NIGHT: Rgba = Rgba::hex(0x1a1030);

/// The color of the soles of its paws.
pub(super) fn paw_color(animal: Animal) -> Rgba {
    if animal == Animal::Owl { BEAK } else { animal.coat().light }
}

fn paw(pen: &mut Pen, animal: Animal, x: f32, y: f32) {
    pen.oval(x, y, 0.26, 0.2, paw_color(animal));
}

/// Draw what `animal` is busy with into its paws, the pen on the ground in the middle of its hole and
/// its head `lift` up. `c` is the color of work.
pub(super) fn draw(pen: &mut Pen, animal: Animal, what: Busy, lift: f32, pose: &Pose, c: Rgba, t: f32) {
    let (page, dark) = (over(c, WHITE, 0.72), over(c, NIGHT, 0.45));
    match what {
        Busy::Read => {
            for d in SIDES {
                pen.poly(&[(0.0, -0.12), (d * 1.0, -0.38), (d * 1.0, 0.34), (0.0, 0.5)], dark);
            }
            for d in SIDES {
                pen.poly(&[(0.0, -0.2), (d * 0.9, -0.42), (d * 0.9, 0.26), (0.0, 0.42)], page);
                for y in [-0.14, 0.04] {
                    pen.line(&[(d * 0.2, y + 0.07), (d * 0.7, y - 0.05)], 0.06, over(c, dark, 0.3));
                }
            }
            // Now and then a page turns over.
            let u = (t * 0.35).fract() / 0.3;
            if u < 1.0 {
                let (x, up) = (0.9 * (u * PI).cos(), 0.3 * (u * PI).sin());
                pen.poly(&[(0.0, -0.2), (x, -0.42 - up), (x, 0.26 - up), (0.0, 0.42)], over(page, c, 0.4));
            }
            SIDES.into_iter().for_each(|d| paw(pen, animal, 0.95 * d, 0.02));
        }
        Busy::Write => {
            pen.poly(&[(-0.74, -0.3), (0.64, -0.3), (0.76, 0.5), (-0.86, 0.5)], page);
            pen.rounded(-0.78, -0.38, 1.46, 0.15, 0.06, dark);
            let u = ((t * 0.5).fract() / 0.85).min(1.0);
            let wave = |x: f32| 0.04 + 0.06 * (x * 16.0).sin();
            let x = -0.5 + 0.95 * u;
            let pts: Vec<(f32, f32)> = (0..20).map(|i| -0.5 + (x + 0.5) * i as f32 / 19.0).map(|x| (x, wave(x))).collect();
            pen.line(&pts, 0.08, dark);
            let y = wave(x);
            let a = 0.95 + 0.12 * (t * 9.0).sin();
            let (dx, dy) = (a.cos(), -a.sin());
            let along = |d: f32, side: f32| (x + dx * d - dy * side, y + dy * d + dx * side);
            pen.poly(&[along(0.0, 0.0), along(0.22, 0.1), along(0.22, -0.1)], WOOD);
            pen.poly(&[along(0.22, 0.1), along(0.82, 0.1), along(0.82, -0.1), along(0.22, -0.1)], c);
            pen.poly(&[along(0.82, 0.1), along(0.96, 0.1), along(0.96, -0.1), along(0.82, -0.1)], Rgba::hex(0xf38ba8));
            paw(pen, animal, x + 0.34, y - 0.14);
            paw(pen, animal, -0.84, -0.02);
        }
        Busy::Search => {
            // Held to one eye, which looks huge through it.
            let (eye, gap) = gaze(animal, true);
            let (x, y) = (gap + 0.03 * (t * 2.0).sin(), eye - lift + 0.04 * (t * 2.6).cos());
            pen.line(&[(x + 0.28, y + 0.3), (0.92, 0.04)], 0.16, dark);
            pen.oval(x, y, 0.4, 0.4, over(c, WHITE, 0.85));
            let (px, py) = (x + pose.gaze.0 * 0.1, y + pose.gaze.1 * 0.08);
            pen.oval(px, py, 0.24, 0.28, animal.coat().ink);
            pen.oval(px + 0.09 * pose.sun.signum(), py - 0.1, 0.08, 0.09, WHITE);
            pen.ring(x, y, 0.42, 0.13, c);
            paw(pen, animal, 0.9, 0.08);
            paw(pen, animal, -0.82, 0.04);
        }
        Busy::Run => {
            let lid = over(c, NIGHT, 0.6);
            pen.poly(&[(-0.68, -0.44), (0.68, -0.44), (0.76, 0.4), (-0.76, 0.4)], lid);
            pen.poly(&[(-0.6, -0.36), (0.6, -0.36), (0.66, 0.4), (-0.66, 0.4)], dark);
            pen.star(0.0, -0.06, 0.2, 4, c);
            for d in SIDES {
                let tap = (t * 11.0 + d * 1.6).sin().max(0.0) * 0.1;
                paw(pen, animal, 0.88 * d, 0.06 - tap);
            }
        }
        Busy::Web => {
            let (x, y, r) = (0.0, -0.05, 0.5);
            pen.oval(x, y, r, r, c);
            for (dy, half) in [(-0.24, 0.43), (0.0, 0.5), (0.24, 0.43)] {
                pen.line(&[(x - half, y + dy), (x + half, y + dy)], 0.06, dark);
            }
            // Meridians coming round.
            for k in 0..3 {
                let a = (t * 0.35 + k as f32 / 3.0).fract() * PI;
                let w = r * a.cos();
                let pts: Vec<(f32, f32)> =
                    (0..=10).map(|i| (i as f32 / 10.0 - 0.5) * PI).map(|b| (x + w * b.cos(), y + r * b.sin())).collect();
                pen.line(&pts, 0.06, dark);
            }
            SIDES.into_iter().for_each(|d| paw(pen, animal, 0.6 * d, 0.1));
        }
        Busy::Plan => {
            pen.rounded(-0.6, -0.42, 1.2, 1.0, 0.1, dark);
            pen.rounded(-0.52, -0.34, 1.04, 0.9, 0.06, page);
            pen.rounded(-0.2, -0.5, 0.4, 0.16, 0.06, c);
            let u = (t * 0.4).fract();
            for i in 0..3 {
                let y = -0.16 + i as f32 * 0.2;
                pen.line(&[(-0.14, y), (0.4, y)], 0.06, over(c, dark, 0.3));
                if u > 0.15 + i as f32 * 0.22 {
                    pen.line(&[(-0.4, y), (-0.34, y + 0.06), (-0.22, y - 0.08)], 0.07, dark);
                } else {
                    pen.oval(-0.32, y, 0.05, 0.05, over(c, dark, 0.3));
                }
            }
            SIDES.into_iter().for_each(|d| paw(pen, animal, 0.72 * d, 0.06));
        }
        Busy::Wait => {
            pen.ring(0.42, -0.06, 0.16, 0.1, c);
            pen.poly(&[(-0.42, -0.3), (0.4, -0.3), (0.3, 0.3), (-0.32, 0.3)], c);
            pen.oval(-0.01, -0.3, 0.41, 0.08, dark);
            for k in 0..3 {
                let u = (t * 0.45 + k as f32 / 3.0).fract();
                let x = [-0.2, 0.0, 0.2][k] + 0.08 * (u * TAU + k as f32).sin();
                pen.blot(x, -0.36 - u * 0.55, 0.09, 0.09, WHITE.a(0.6 * (u * PI).sin()));
            }
            paw(pen, animal, -0.5, -0.02);
            paw(pen, animal, 0.62, 0.06);
        }
        Busy::Tool => {
            // A wand.
            let a = -0.5 + 0.16 * (t * 2.6).sin();
            let (dx, dy) = (a.sin(), -a.cos());
            let hand = (0.78, 0.04);
            let tip = (hand.0 + dx * 0.95, hand.1 + dy * 0.95);
            pen.line(&[(hand.0 - dx * 0.2, hand.1 - dy * 0.2), tip], 0.13, dark);
            pen.star(tip.0, tip.1, 0.36 + 0.05 * (t * 5.0).sin(), 5, c);
            for k in 0..2 {
                let u = (t * 0.7 + k as f32 * 0.5).fract();
                let at = (tip.0 - 0.25 + 0.45 * k as f32, tip.1 + 0.25 + u * 0.4);
                pen.star(at.0, at.1, 0.13 * (u * PI).sin(), 4, page);
            }
            paw(pen, animal, hand.0, hand.1);
            paw(pen, animal, -0.82, 0.04);
        }
        Busy::Think => {
            paw(pen, animal, 0.36, 0.0);
            paw(pen, animal, -0.82, 0.04);
        }
        Busy::Compact | Busy::Quiet => {}
    }
}

/// A snail that has come `u` of the way past the hole, 0 to 1.
pub(super) fn snail(pen: &mut Pen, u: f32) {
    const BODY: Rgba = Rgba::hex(0xe0c9a0);
    let k = 0.19;
    let (x, y) = (-1.15 + 2.2 * u.clamp(0.0, 1.0), 0.4);
    let at = |dx: f32, dy: f32| (x + dx * k, y + dy * k);
    pen.line(&[at(-1.6, 0.5), at(1.5, 0.5), at(2.0, -0.5)], 0.8 * k, BODY);
    pen.line(&[at(2.0, -0.6), at(2.3, -1.4)], 0.24 * k, BODY);
    let (sx, sy) = at(-0.3, -0.6);
    pen.oval(sx, sy, 1.25 * k, 1.25 * k, Rgba::hex(0xc47b4a));
    pen.ring(sx, sy, 0.62 * k, 0.36 * k, Rgba::hex(0x8d4f2b));
}

/// An acorn around (`x`, `y`).
pub(super) fn acorn(pen: &mut Pen, x: f32, y: f32) {
    pen.oval(x, y + 0.05, 0.14, 0.18, Rgba::hex(0xd99a4e));
    pen.oval(x, y - 0.07, 0.17, 0.09, Rgba::hex(0x7a4d25));
}

/// The color of what is planted in its name: its coat's, a little paler.
pub(super) fn petals(animal: Animal) -> Rgba {
    let Coat { main, .. } = animal.coat();
    over(main, WHITE, 0.25)
}
