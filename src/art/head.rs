//! The animals' heads. They keep the color of their coat whatever their session is up to; `burrow` and
//! `tiles` put them somewhere.

use super::pose::{Eyes, Mouth, Pose};
use super::wear::{self, Dye};
use super::{Place, over};
use crate::cast::Accessory;
use crate::cast::Animal::{self, *};
use crate::render::{Painter, Rgba};
use std::f32::consts::{PI, TAU};
use tiny_skia::{Path, PathBuilder, Point, Rect, Transform};

impl Animal {
    pub(super) fn coat(self) -> Coat {
        let coat = |main, dark, light, ink, ground| Coat {
            main: Rgba::hex(main),
            dark: Rgba::hex(dark),
            light: Rgba::hex(light),
            ink: Rgba::hex(ink),
            ground: Rgba::hex(ground),
        };
        match self {
            Fox => coat(0xee7f3c, 0xb7521f, 0xfff1e0, 0x2a1508, 0x2c5a57),
            Frog => coat(0x86cc4e, 0x4f9230, 0xd9f2a8, 0x16240c, 0x6b3f78),
            Owl => coat(0xa98258, 0x6d4d30, 0xf6e7c8, 0x2a1a0e, 0x274a7d),
            Rabbit => coat(0xf1e8e3, 0xe79aa8, 0xffffff, 0x3b2a30, 0x7a4a5c),
            Duck => coat(0xf8d347, 0xf08a24, 0xfff3b8, 0x33260a, 0x2f6a94),
            Bear => coat(0x9a6642, 0x6b4228, 0xe3bd92, 0x1f1009, 0x4d7348),
            Pig => coat(0xf6aebd, 0xd97a91, 0xffd3dc, 0x3d1a24, 0x5b4fa3),
            Octopus => coat(0xa77bea, 0x6f45b5, 0xd6c0fb, 0x1d0f38, 0x1f6f6b),
            Mouse => coat(0xaab7c6, 0xe9a5b0, 0xe6edf4, 0x1b222b, 0x8a4b3a),
            Crab => coat(0xea5a47, 0xa9331f, 0xffb3a1, 0x2b0a05, 0x2d5f84),
            Hedgehog => coat(0xe0b98f, 0x5d473c, 0xf5dcbf, 0x1f140d, 0x7d6a2c),
            Cat => coat(0x7387a6, 0x4a5b78, 0xdfe7f2, 0x10161f, 0x8f3f55),
            Whale => coat(0x3f78c9, 0x26508f, 0xcfe4f6, 0x0b1830, 0xa65a2e),
        }
    }

    /// How far the top of its head, ears and all, is above the middle of it.
    pub(super) fn top(self) -> f32 {
        match self {
            Rabbit => 1.95,
            Fox => 1.5,
            Hedgehog => 1.4,
            Crab => 1.35,
            Cat => 1.34,
            Mouse => 1.32,
            Owl => 1.3,
            Duck | Octopus => 1.25,
            Pig => 1.2,
            Frog => 1.15,
            Bear | Whale => 1.1,
        }
    }

    /// Where its right cheek is.
    fn cheek(self) -> (f32, f32) {
        match self {
            Frog => (0.74, 0.14),
            Duck => (0.74, 0.08),
            Crab => (0.66, 0.16),
            Hedgehog => (0.58, 0.4),
            Mouse => (0.56, 0.3),
            Whale => (0.82, 0.24),
            _ => (0.68, 0.28),
        }
    }

    /// Height of its eyes and half the gap between them.
    fn eyes(self) -> (f32, f32) {
        match self {
            Fox => (-0.04, 0.44),
            Frog => (-0.68, 0.52),
            Owl => (-0.08, 0.42),
            Rabbit => (-0.06, 0.42),
            Duck => (-0.2, 0.42),
            Bear => (-0.1, 0.44),
            Pig => (-0.16, 0.5),
            Octopus => (0.0, 0.42),
            Mouse => (-0.02, 0.36),
            Crab => (-1.06, 0.42),
            Hedgehog => (0.12, 0.38),
            Cat => (-0.1, 0.44),
            Whale => (0.0, 0.56),
        }
    }
}

/// An animal's colors; `ground` is what it is shown on in a tile.
#[derive(Clone, Copy)]
pub(super) struct Coat {
    pub main: Rgba,
    pub dark: Rgba,
    pub light: Rgba,
    pub ink: Rgba,
    pub ground: Rgba,
}

pub(super) const BEAK: Rgba = Rgba::hex(0xf2a33a);
pub(super) const WHITE: Rgba = Rgba::hex(0xffffff);
pub(super) const DUSK: Rgba = Rgba::hex(0x1b1c24);
const BLUSH: Rgba = Rgba::hex(0xff6078);

/// Draws in units of `r` around (`x`, `y`), y down.
pub(super) struct Pen<'a, 'f> {
    pub p: &'a mut Painter<'f>,
    pub x: f32,
    pub y: f32,
    pub r: f32,
    /// Stretch sideways and upwards.
    pub sx: f32,
    pub sy: f32,
    /// How far colors fade into the dusk, 0 to 1.
    pub dim: f32,
    /// What it draws is turned by this, on the canvas.
    pub turn: Transform,
}

/// `path` as `turn` has it.
pub(super) fn turned(path: Option<Path>, turn: Transform) -> Option<Path> {
    if turn.is_identity() { path } else { path?.transform(turn) }
}

impl Pen<'_, '_> {
    /// Turn what is drawn from here on around (`x`, `y`), clockwise by `angle` radians. Returns how it
    /// was turned before.
    pub fn lean(&mut self, x: f32, y: f32, angle: f32) -> Transform {
        let before = self.turn;
        if angle != 0.0 {
            let (x, y) = self.at(x, y);
            self.turn = before.pre_concat(Transform::from_rotate_at(angle.to_degrees(), x, y));
        }
        before
    }

    pub fn tone(&self, c: Rgba) -> Rgba {
        over(c, DUSK, self.dim).a(1.0)
    }

    pub fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.r * self.sx, self.y + y * self.r * self.sy)
    }

    pub fn oval(&mut self, x: f32, y: f32, rx: f32, ry: f32, c: Rgba) {
        let (cx, cy) = self.at(x, y);
        let (rx, ry) = (rx * self.r * self.sx, ry * self.r * self.sy);
        let c = self.tone(c);
        let oval = Rect::from_xywh(cx - rx, cy - ry, rx * 2.0, ry * 2.0);
        if let Some(path) = turned(oval.and_then(PathBuilder::from_oval), self.turn) {
            self.p.fill_shape(&path, c);
        }
    }

    pub fn poly(&mut self, pts: &[(f32, f32)], c: Rgba) {
        let mut pb = PathBuilder::new();
        for (i, &(x, y)) in pts.iter().enumerate() {
            let (x, y) = self.at(x, y);
            if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        pb.close();
        let c = self.tone(c);
        if let Some(path) = turned(pb.finish(), self.turn) {
            self.p.fill_shape(&path, c);
        }
    }

    /// A see through spot.
    pub fn blot(&mut self, x: f32, y: f32, rx: f32, ry: f32, c: Rgba) {
        let (cx, cy) = self.at(x, y);
        let (rx, ry) = (rx * self.r * self.sx, ry * self.r * self.sy);
        let oval = Rect::from_xywh(cx - rx, cy - ry, rx * 2.0, ry * 2.0);
        if let Some(path) = turned(oval.and_then(PathBuilder::from_oval), self.turn) {
            self.p.fill_shape(&path, c);
        }
    }

    /// A see through shape.
    pub fn shade(&mut self, pts: &[(f32, f32)], c: Rgba) {
        let mut pb = PathBuilder::new();
        for (i, &(x, y)) in pts.iter().enumerate() {
            let (x, y) = self.at(x, y);
            if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        pb.close();
        if let Some(path) = turned(pb.finish(), self.turn) {
            self.p.fill_shape(&path, c);
        }
    }

    pub fn line(&mut self, pts: &[(f32, f32)], w: f32, c: Rgba) {
        let mut pb = PathBuilder::new();
        for (i, &(x, y)) in pts.iter().enumerate() {
            let (x, y) = self.at(x, y);
            if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        self.stroke(pb, w, c);
    }

    pub fn curve(&mut self, a: (f32, f32), bend: (f32, f32), b: (f32, f32), w: f32, c: Rgba) {
        let mut pb = PathBuilder::new();
        let (a, bend, b) = (self.at(a.0, a.1), self.at(bend.0, bend.1), self.at(b.0, b.1));
        pb.move_to(a.0, a.1);
        pb.quad_to(bend.0, bend.1, b.0, b.1);
        self.stroke(pb, w, c);
    }

    fn stroke(&mut self, pb: PathBuilder, w: f32, c: Rgba) {
        let c = self.tone(c);
        if let Some(path) = turned(pb.finish(), self.turn) {
            // One long dash: a plain stroke with round caps.
            self.p.stroke_dash(&path, w * self.r, 1000.0, 1.0, 0.0, c);
        }
    }

    pub fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) {
        let (px, py) = self.at(x, y);
        let c = self.tone(c);
        let (w, h) = (w * self.r * self.sx, h * self.r * self.sy);
        if self.turn.is_identity() {
            self.p.rrect(px, py, w, h, r * self.r, Some(c), None);
        } else if let Some(path) = turned(crate::render::rrect_path(px, py, w, h, r * self.r), self.turn) {
            self.p.fill_shape(&path, c);
        }
    }

    /// The outline of a circle.
    pub fn ring(&mut self, x: f32, y: f32, r: f32, w: f32, c: Rgba) {
        let (x, y) = self.at(x, y);
        let mut mid = Point::from_xy(x, y);
        self.turn.map_point(&mut mid);
        let c = self.tone(c);
        self.p.ring(mid.x, mid.y, r * self.r, w * self.r, c);
    }

    /// A star of `n` points.
    pub fn star(&mut self, x: f32, y: f32, r: f32, n: usize, c: Rgba) {
        let point = |i: usize| {
            let a = i as f32 / n as f32 * PI - PI / 2.0;
            let r = if i % 2 == 1 { r * 0.42 } else { r };
            (x + a.cos() * r, y + a.sin() * r)
        };
        let pts: Vec<(f32, f32)> = (0..n * 2).map(point).collect();
        self.poly(&pts, c);
    }
}

/// How much larger eyes are on one drawn large, and how much lower those in its face are.
const SHINY: f32 = 1.2;

/// Height of its eyes as drawn and half the gap between them.
pub(super) fn gaze(animal: Animal, fine: bool) -> (f32, f32) {
    let (y, gap) = animal.eyes();
    let low = fine && !matches!(animal, Frog | Crab);
    (if low { y + 0.06 } else { y }, gap)
}

fn eyes(pen: &mut Pen, animal: Animal, pose: &Pose, one: bool) {
    let (y, gap) = gaze(animal, pose.fine);
    let ink = animal.coat().ink;
    // What shows around a pupil.
    let (white, s) = match animal {
        Octopus => (Some(WHITE), 1.0),
        Cat => (Some(Rgba::hex(0xf5e17a)), 1.0),
        Owl => (None, 1.25),
        Crab => (None, 0.9),
        _ => (None, 1.0),
    };
    let s = if pose.fine { s * SHINY } else { s };
    // Light catches on the side the sun is on.
    let glint = |pen: &mut Pen, x: f32, y: f32| {
        let d = if pose.sun < 0.0 { -1.0 } else { 1.0 };
        pen.oval(x + 0.06 * d * s, y - 0.07 * s, 0.065 * s, 0.075 * s, WHITE);
        pen.oval(x - 0.06 * d * s, y + 0.08 * s, 0.03 * s, 0.03 * s, WHITE);
    };
    let q = 0.2 * s;
    for d in [-1.0f32, 1.0].into_iter().take(if one { 1 } else { 2 }) {
        let x = d * gap;
        let (gx, gy) = (pose.gaze.0 * 0.09, pose.gaze.1 * 0.09);
        match pose.eyes {
            Eyes::Open => {
                if let Some(white) = white {
                    pen.oval(x, y, 0.24 * s, 0.26 * s, white);
                }
                pen.oval(x + gx, y + gy, 0.15 * s, 0.18 * s, ink);
                if pose.fine {
                    glint(pen, x + gx, y + gy);
                }
            }
            Eyes::Big => {
                let s = if pose.fine { s / 1.08 } else { s };
                pen.oval(x, y, 0.29 * s, 0.33 * s, WHITE);
                pen.oval(x + gx, y + gy, 0.17 * s, 0.2 * s, ink);
                if pose.fine {
                    glint(pen, x + gx, y + gy);
                }
            }
            Eyes::Happy => pen.curve((x - q, y + q * 0.5), (x, y - q * 1.5), (x + q, y + q * 0.5), 0.17, ink),
            Eyes::Shut => pen.curve((x - q, y), (x, y + q * 1.1), (x + q, y), 0.16, ink),
            Eyes::Cross => {
                pen.line(&[(x - q, y - q), (x + q, y + q)], 0.16, ink);
                pen.line(&[(x + q, y - q), (x - q, y + q)], 0.16, ink);
            }
            Eyes::Squint => pen.line(&[(x + d * q, y - q), (x - d * q, y), (x + d * q, y + q)], 0.16, ink),
            Eyes::Grumpy => pen.line(&[(x - d * q, y + q * 0.5), (x + d * q, y - q * 0.5)], 0.16, ink),
            Eyes::Flat => pen.line(&[(x - q, y), (x + q, y)], 0.16, ink),
            Eyes::Dizzy => {
                if animal == Crab {
                    pen.oval(x, y, 0.28, 0.28, WHITE);
                }
                let turn = |i: usize| (i as f32 * 0.55 + pose.spin, i as f32 * 0.012);
                let pts: Vec<(f32, f32)> = (0..22).map(turn).map(|(a, r)| (x + a.cos() * r, y + a.sin() * r)).collect();
                pen.line(&pts, 0.09, ink);
            }
        }
    }
}

fn mouth(pen: &mut Pen, pose: &Pose, y: f32, c: Rgba) {
    match pose.mouth {
        Mouth::Open => pen.oval(0.0, y + 0.04, 0.13, 0.16, c),
        Mouth::Smile => pen.curve((-0.18, y), (0.0, y + 0.26), (0.18, y), 0.12, c),
        Mouth::Frown => pen.curve((-0.18, y + 0.12), (0.0, y - 0.12), (0.18, y + 0.12), 0.12, c),
        Mouth::Flat => {}
    }
}

/// A head around the pen's spot, about a unit in radius, `worn` and all.
pub(super) fn head(pen: &mut Pen, animal: Animal, pose: &Pose, worn: Accessory) {
    let Coat { main, dark, light, ink, .. } = animal.coat();
    let asleep = pose.eyes == Eyes::Shut;
    let lid = if asleep { dark } else { WHITE };
    let sides = [-1.0f32, 1.0];
    let (eye_y, gap) = gaze(animal, pose.fine);
    let before = pen.lean(0.0, 0.0, pose.tilt);
    let place = Place { cx: pen.x, cy: pen.y, r: pen.r, sx: pen.sx, sy: pen.sy, turn: pen.turn };
    let dye = Dye { dim: pen.dim, fine: pose.fine };
    match worn {
        Accessory::Cape => {
            let collar = [(-0.5, -0.3), (0.5, -0.3), (1.5, -0.2), (1.1, 0.6), (-1.1, 0.6), (-1.5, -0.2)];
            pen.poly(&collar, wear::CLOTH);
            wear::cape(pen.p, &place, dye);
        }
        Accessory::Balloon => wear::balloon(pen.p, &place, dye),
        _ => {}
    }
    // An ear, which hangs from (`x`, `y`) on its side of the head.
    let ear = |pen: &mut Pen, d: f32, x: f32, y: f32, draw: &dyn Fn(&mut Pen)| {
        let hang = if d < 0.0 { pose.ears.0 } else { pose.ears.1 };
        let before = pen.lean(x * d, y, hang * d);
        draw(pen);
        pen.turn = before;
    };
    match animal {
        Fox => {
            for d in sides {
                ear(pen, d, 0.6, -0.5, &|pen| {
                    pen.poly(&[(0.1 * d, -0.62), (0.82 * d, -1.5), (0.98 * d, -0.2)], main);
                    pen.poly(&[(0.44 * d, -0.82), (0.76 * d, -1.22), (0.84 * d, -0.55)], dark);
                });
            }
            // Tufts of fur behind a face that narrows to the chin, and a mask over its lower half.
            for d in sides {
                pen.poly(
                    &[(0.84 * d, -0.2), (1.16 * d, 0.3), (0.92 * d, 0.3), (0.98 * d, 0.56), (0.5 * d, 0.7)],
                    light,
                );
            }
            let face =
                [(0.0, -0.88), (0.52, -0.78), (0.93, -0.36), (0.98, 0.04), (0.7, 0.48), (0.36, 0.8), (0.0, 0.98)];
            let mask = [(0.0, 0.36), (0.2, 0.36), (0.5, 0.2), (0.9, 0.16), (0.69, 0.48), (0.35, 0.79), (0.0, 0.97)];
            pen.poly(&rounded(&face), main);
            pen.poly(&rounded(&mask), light);
            pen.oval(0.0, 0.46, 0.2, 0.15, ink);
            mouth(pen, pose, 0.68, ink);
        }
        Frog => {
            sides.into_iter().for_each(|d| pen.oval(0.52 * d, -0.68, 0.46, 0.46, main));
            pen.oval(0.0, 0.08, 1.06, 0.84, main);
            pen.oval(0.0, 0.5, 0.78, 0.4, light);
            sides.into_iter().for_each(|d| pen.oval(0.52 * d, -0.68, 0.32, 0.32, lid));
            let y = if pose.mouth == Mouth::Frown { 0.44 } else { 0.2 };
            pen.line(&[(-0.62, y), (-0.3, 0.32), (0.3, 0.32), (0.62, y)], 0.12, dark);
            if pose.mouth == Mouth::Open {
                pen.oval(0.0, 0.42, 0.24, 0.2, dark);
            }
        }
        Owl => {
            for d in sides {
                ear(pen, d, 0.6, -0.5, &|pen| pen.poly(&[(0.2 * d, -0.75), (0.98 * d, -1.3), (0.95 * d, -0.2)], dark));
            }
            pen.oval(0.0, 0.0, 1.0, 1.0, main);
            sides.into_iter().for_each(|d| pen.oval(0.42 * d, -0.1, 0.48, 0.5, light));
            pen.poly(&[(-0.2, 0.16), (0.2, 0.16), (0.0, 0.6)], BEAK);
        }
        Rabbit => {
            for d in sides {
                ear(pen, d, 0.4, -0.7, &|pen| {
                    pen.oval(0.4 * d, -1.25, 0.26, 0.72, main);
                    pen.oval(0.4 * d, -1.2, 0.12, 0.5, dark);
                });
            }
            pen.oval(0.0, 0.04, 0.98, 0.9, main);
            sides.into_iter().for_each(|d| pen.oval(0.62 * d, 0.3, 0.22, 0.15, dark));
            pen.oval(0.0, 0.3, 0.13, 0.1, dark);
            mouth(pen, pose, 0.46, ink);
        }
        Duck => {
            pen.line(&[(0.0, -0.8), (0.06, -1.22)], 0.2, main);
            pen.line(&[(0.0, -0.8), (0.36, -1.12)], 0.18, main);
            pen.oval(0.0, 0.0, 0.95, 0.95, main);
            pen.oval(0.0, 0.36, 0.64, 0.28, dark);
            match pose.mouth {
                Mouth::Open => pen.oval(0.0, 0.46, 0.36, 0.16, Rgba::hex(0x8c3d08)),
                _ => pen.line(&[(-0.42, 0.38), (0.42, 0.38)], 0.08, Rgba::hex(0xa8530f)),
            }
        }
        Bear => {
            for d in sides {
                ear(pen, d, 0.5, -0.3, &|pen| {
                    pen.oval(0.72 * d, -0.72, 0.4, 0.4, main);
                    pen.oval(0.72 * d, -0.72, 0.2, 0.2, dark);
                });
            }
            pen.oval(0.0, 0.0, 1.0, 0.95, main);
            pen.oval(0.0, 0.42, 0.48, 0.4, light);
            pen.oval(0.0, 0.26, 0.2, 0.14, ink);
            mouth(pen, pose, 0.5, ink);
        }
        Pig => {
            for d in sides {
                ear(pen, d, 0.65, -0.5, &|pen| pen.poly(&[(0.28 * d, -0.72), (d, -1.2), (0.96 * d, -0.28)], dark));
            }
            pen.oval(0.0, 0.0, 1.0, 0.94, main);
            pen.oval(0.0, 0.34, 0.48, 0.32, dark);
            sides.into_iter().for_each(|d| pen.oval(0.18 * d, 0.34, 0.1, 0.16, ink));
            mouth(pen, pose, 0.72, ink);
        }
        Octopus => {
            let mut dome: Vec<(f32, f32)> =
                (0..=24).map(|i| PI + i as f32 / 24.0 * PI).map(|a| (a.cos(), a.sin() * 1.05 - 0.2)).collect();
            dome.extend([(1.0, 0.75), (-1.0, 0.75)]);
            pen.poly(&dome, main);
            pen.oval(-0.45, -0.78, 0.2, 0.14, light);
            [-0.75, -0.25, 0.25, 0.75].into_iter().for_each(|x| pen.oval(x, 0.75, 0.27, 0.3, main));
            mouth(pen, pose, 0.42, ink);
        }
        Mouse => {
            for d in sides {
                ear(pen, d, 0.5, -0.2, &|pen| {
                    pen.oval(0.82 * d, -0.72, 0.6, 0.6, main);
                    pen.oval(0.82 * d, -0.7, 0.38, 0.4, dark);
                });
            }
            pen.oval(0.0, 0.1, 0.86, 0.82, main);
            pen.oval(0.0, 0.44, 0.18, 0.15, dark);
            mouth(pen, pose, 0.62, ink);
        }
        Crab => {
            for d in sides {
                pen.line(&[(0.36 * d, -0.4), (0.42 * d, -0.95)], 0.18, main);
                pen.oval(0.42 * d, -1.06, 0.3, 0.3, lid);
            }
            pen.oval(0.0, 0.12, 1.1, 0.72, main);
            sides.into_iter().for_each(|d| pen.oval(0.6 * d, -0.12, 0.2, 0.1, light));
            mouth(pen, pose, 0.28, ink);
        }
        Hedgehog => {
            let mut spikes: Vec<(f32, f32)> = (0..=16)
                .map(|i| (PI * 1.02 + i as f32 / 16.0 * PI * 0.96, if i % 2 == 1 { 1.08 } else { 1.42 }))
                .map(|(a, r)| (a.cos() * r, a.sin() * r + 0.05))
                .collect();
            spikes.extend([(0.9, 0.6), (-0.9, 0.6)]);
            pen.poly(&spikes, dark);
            pen.oval(0.0, 0.28, 0.84, 0.66, main);
            pen.oval(0.0, 0.42, 0.18, 0.15, ink);
            mouth(pen, pose, 0.6, ink);
        }
        Cat => {
            for d in sides {
                ear(pen, d, 0.6, -0.5, &|pen| {
                    pen.poly(&[(0.22 * d, -0.7), (0.8 * d, -1.34), (0.95 * d, -0.25)], main);
                    pen.poly(&[(0.5 * d, -0.82), (0.74 * d, -1.1), (0.82 * d, -0.6)], light);
                });
            }
            pen.oval(0.0, 0.0, 1.0, 0.92, main);
            [-0.28, 0.0, 0.28].into_iter().for_each(|x| pen.line(&[(x, -0.84), (x * 0.8, -0.52)], 0.13, dark));
            pen.oval(0.0, 0.46, 0.42, 0.32, light);
            pen.oval(0.0, 0.32, 0.13, 0.1, Rgba::hex(0xd9788c));
            sides.into_iter().for_each(|d| pen.line(&[(0.6 * d, 0.34), (1.06 * d, 0.26)], 0.07, light));
            mouth(pen, pose, 0.48, ink);
        }
        Whale => {
            // A spout of water out of the blowhole, falling to both sides.
            for d in sides {
                pen.curve((0.0, -0.84), (0.1 * d, -1.28), (0.42 * d, -1.0), 0.13, light);
                pen.oval(0.48 * d, -0.9, 0.08, 0.08, light);
            }
            pen.oval(0.0, 0.08, 1.1, 0.86, main);
            // A pale throat with grooves down it.
            let throat: Vec<(f32, f32)> = lower_half(0.0, 0.3, 0.86, 0.6).collect();
            pen.poly(&throat, light);
            [-0.44, -0.15, 0.15, 0.44].into_iter().for_each(|x| pen.line(&[(x, 0.56), (x * 0.9, 0.76)], 0.06, main));
            pen.oval(0.0, -0.74, 0.12, 0.06, dark);
            sides.into_iter().for_each(|d| pen.oval(0.86 * d, 0.24, 0.12, 0.08, Rgba::hex(0xe98fa0)));
            mouth(pen, pose, 0.3, ink);
        }
    }
    if pose.blush > 0.0 {
        let (x, y) = animal.cheek();
        for d in sides {
            let soft = pen.tone(BLUSH).a(0.6 * pose.blush);
            pen.blot(x * d, y, 0.2, 0.13, soft);
        }
    }
    eyes(pen, animal, pose, worn == Accessory::Eyepatch);
    // Scarves go over the nose: what is below it is mostly underground.
    let muffler = Place { cy: pen.y - 0.22 * pen.r, ..place };
    match worn {
        Accessory::Scarf => wear::scarf(pen.p, &muffler, dye),
        Accessory::Headband => wear::headband(pen.p, &place, 0.0, dye),
        Accessory::Bow => wear::bow(pen.p, &place, dye),
        Accessory::Glasses => wear::glasses(pen, eye_y, gap, dye),
        Accessory::TopHat => wear::top_hat(pen.p, &place, dye),
        Accessory::Headphones => wear::headphones(pen.p, &place, 0.0, dye),
        Accessory::Eyepatch => {
            let shifted = Place { cy: pen.y + eye_y * pen.r, ..place };
            wear::eyepatch(pen.p, &shifted, 0.0, gap, dye);
        }
        Accessory::Flower => wear::flower(pen.p, &place, WHITE, dye),
        Accessory::Crown => wear::crown(pen.p, &place, dye),
        Accessory::Plain | Accessory::Balloon | Accessory::Cape => {}
    }
    if pose.hurt {
        pen.lean(-0.36, -0.5, -0.5);
        pen.rounded(-0.68, -0.61, 0.64, 0.23, 0.1, Rgba::hex(0xf3d3a4));
        pen.oval(-0.36, -0.5, 0.1, 0.07, Rgba::hex(0xc99a62));
    }
    pen.turn = before;
}

/// A subagent drawn large: a small head of its parent's kind, all of it.
pub(super) fn young(p: &mut Painter, animal: Animal, x: f32, y: f32, r: f32, blinks: bool) {
    let pose = Pose { fine: true, ..Pose::still(if blinks { Eyes::Flat } else { Eyes::Open }) };
    let mut pen = Pen { p, x, y, r, sx: 1.0, sy: 1.0, dim: 0.0, turn: Transform::identity() };
    head(&mut pen, animal, &pose, Accessory::Plain);
}

/// A subagent: a small head of its parent's kind around (`x`, `y`).
pub(crate) fn cub(p: &mut Painter, animal: Animal, x: f32, y: f32, r: f32) {
    let Coat { main, ink, light, .. } = animal.coat();
    p.circle(x, y, r, main);
    if r >= 3.0 {
        p.circle(x, y + r * 0.45, r * 0.4, light);
    }
    for d in [-1.0, 1.0] {
        p.circle(x + d * r * 0.4, y - r * 0.1, (r * 0.2).max(0.5), ink);
    }
}

/// A closed curve through these points, from the top to the bottom of the right half, and their mirror
/// images.
fn rounded(half: &[(f32, f32)]) -> Vec<(f32, f32)> {
    const STEPS: usize = 6;
    let left = half.iter().rev().filter(|p| p.0 != 0.0).map(|&(x, y)| (-x, y));
    let pts: Vec<(f32, f32)> = half.iter().copied().chain(left).collect();
    let n = pts.len();
    let between = |i: usize, k: usize| {
        let [a, b, c, d] = [n - 1, 0, 1, 2].map(|j| pts[(i + j) % n]);
        let u = k as f32 / STEPS as f32;
        let along = |a: f32, b: f32, c: f32, d: f32| {
            let bend = (2.0 * a - 5.0 * b + 4.0 * c - d) * u * u + (3.0 * b - a - 3.0 * c + d) * u * u * u;
            b + 0.5 * ((c - a) * u + bend)
        };
        (along(a.0, b.0, c.0, d.0), along(a.1, b.1, c.1, d.1))
    };
    (0..n).flat_map(|i| (0..STEPS).map(move |k| (i, k))).map(|(i, k)| between(i, k)).collect()
}

/// Half of an oval below `y`, right to left.
pub(super) fn lower_half(x: f32, y: f32, rx: f32, ry: f32) -> impl Iterator<Item = (f32, f32)> {
    (0..=16).map(move |i| i as f32 / 16.0 * TAU / 2.0).map(move |a| (x + a.cos() * rx, y + a.sin() * ry))
}
