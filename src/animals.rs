//! The cast of the burrow and tile styles: thirteen animals that keep the color of their coat
//! whatever their session is up to. Only heads are drawn here; `burrow` and `tiles` put them
//! somewhere.

use crate::critters::{Accessory, Base, Eyes, Mouth, Place, Pose, Species, over};
use crate::critters::{draw_balloon, draw_bow, draw_cape, draw_crown, draw_eyepatch, draw_flower, draw_glasses};
use crate::critters::{draw_headband, draw_headphones, draw_scarf, draw_top_hat};
use crate::render::{Painter, Rgba};
use crate::state::Status;
use crate::tiles::{self, Face};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};
use tiny_skia::{PathBuilder, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Animal {
    Fox,
    Frog,
    Owl,
    Rabbit,
    Duck,
    Bear,
    Pig,
    Octopus,
    Mouse,
    Crab,
    Hedgehog,
    Cat,
    Whale,
}

use Animal::*;

impl Animal {
    pub const ALL: [Animal; 13] = [Fox, Frog, Owl, Rabbit, Duck, Bear, Pig, Octopus, Mouse, Crab, Hedgehog, Cat, Whale];

    pub fn name(self) -> &'static str {
        match self {
            Fox => "fox",
            Frog => "frog",
            Owl => "owl",
            Rabbit => "rabbit",
            Duck => "duck",
            Bear => "bear",
            Pig => "pig",
            Octopus => "octopus",
            Mouse => "mouse",
            Crab => "crab",
            Hedgehog => "hedgehog",
            Cat => "cat",
            Whale => "whale",
        }
    }

    pub fn by_name(name: &str) -> Option<Animal> {
        Animal::ALL.into_iter().find(|a| a.name().eq_ignore_ascii_case(name.trim()))
    }

    /// The classic species that stands in for this animal.
    pub fn species(self) -> Species {
        let name = match self {
            Fox => "fox",
            Frog => "drop",
            Owl => "ghost",
            Rabbit => "bunny",
            Duck => "bug",
            Bear => "imp",
            Pig => "ox",
            Octopus => "seed",
            Mouse => "hare",
            Crab => "planter",
            Hedgehog => "honey",
            Cat => "cat",
            Whale => "blob",
        };
        Species::by_name(name).expect("a species of the cast")
    }

    /// The animal that stands in for a classic species.
    pub fn of(species: Species) -> Animal {
        match species.name() {
            "fox" | "devil" | "imp" => Fox,
            "alien" | "sprout" | "hopper" | "drop" => Frog,
            "ghost" | "bat" | "phantom" | "spirit" => Owl,
            "bunny" | "hare" | "honey" => Rabbit,
            "star" | "bun" | "bug" => Duck,
            "bull" | "block" => Bear,
            "ox" | "heart" | "radish" => Pig,
            "jelly" => Octopus,
            "blob" => Whale,
            "robot" => Mouse,
            "demon" | "starfruit" => Crab,
            "planter" | "seed" => Hedgehog,
            _ => Cat,
        }
    }

    /// Five characters that stand for the animal in plain text, `E` where its eyes go.
    pub fn face(self) -> &'static str {
        match self {
            Fox => ">E.E<",
            Frog => "@E_E@",
            Owl => "{EvE}",
            Rabbit => "(E:E)",
            Duck => "cE=Eɔ",
            Bear => "(EwE)",
            Pig => "[E8E]",
            Octopus => "~EuE~",
            Mouse => "BE.E8",
            Crab => "VE-EV",
            Hedgehog => "^E.E^",
            Cat => "=E.E=",
            Whale => "<E~E>",
        }
    }

    pub(crate) fn coat(self) -> Coat {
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
    pub(crate) fn top(self) -> f32 {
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

    /// Accessories that do not fit this animal's body, so it never gets them.
    pub fn banned(self) -> &'static [Accessory] {
        match self {
            Frog => &[Accessory::Bow],
            _ => &[],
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
pub(crate) struct Coat {
    pub main: Rgba,
    pub dark: Rgba,
    pub light: Rgba,
    pub ink: Rgba,
    pub ground: Rgba,
}

const BEAK: Rgba = Rgba::hex(0xf2a33a);
const WHITE: Rgba = Rgba::hex(0xffffff);
const DUSK: Rgba = Rgba::hex(0x1b1c24);
/// Accessories, a color no coat has.
const CLOTH: Rgba = Rgba::hex(0xff3d9a);

/// Draws in units of `r` around (`x`, `y`), y down.
pub(crate) struct Pen<'a, 'f> {
    pub p: &'a mut Painter<'f>,
    pub x: f32,
    pub y: f32,
    pub r: f32,
    /// Stretch sideways and upwards.
    pub sx: f32,
    pub sy: f32,
    /// How far colors fade into the dusk, 0 to 1.
    pub dim: f32,
}

impl Pen<'_, '_> {
    fn tone(&self, c: Rgba) -> Rgba {
        over(c, DUSK, self.dim).a(1.0)
    }

    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.x + x * self.r * self.sx, self.y + y * self.r * self.sy)
    }

    pub fn oval(&mut self, x: f32, y: f32, rx: f32, ry: f32, c: Rgba) {
        let (cx, cy) = self.at(x, y);
        let (rx, ry) = (rx * self.r * self.sx, ry * self.r * self.sy);
        let c = self.tone(c);
        let oval = Rect::from_xywh(cx - rx, cy - ry, rx * 2.0, ry * 2.0);
        if let Some(path) = oval.and_then(PathBuilder::from_oval) {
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
        if let Some(path) = pb.finish() {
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
        if let Some(path) = pb.finish() {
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

    fn curve(&mut self, a: (f32, f32), bend: (f32, f32), b: (f32, f32), w: f32, c: Rgba) {
        let mut pb = PathBuilder::new();
        let (a, bend, b) = (self.at(a.0, a.1), self.at(bend.0, bend.1), self.at(b.0, b.1));
        pb.move_to(a.0, a.1);
        pb.quad_to(bend.0, bend.1, b.0, b.1);
        self.stroke(pb, w, c);
    }

    fn stroke(&mut self, pb: PathBuilder, w: f32, c: Rgba) {
        let c = self.tone(c);
        if let Some(path) = pb.finish() {
            // One long dash: a plain stroke with round caps.
            self.p.stroke_dash(&path, w * self.r, 1000.0, 1.0, 0.0, c);
        }
    }

    pub fn rounded(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, c: Rgba) {
        let (px, py) = self.at(x, y);
        let c = self.tone(c);
        let (w, h) = (w * self.r * self.sx, h * self.r * self.sy);
        self.p.rrect(px, py, w, h, r * self.r, Some(c), None);
    }
}

fn eyes(pen: &mut Pen, animal: Animal, pose: &Pose, one: bool) {
    let (y, gap) = animal.eyes();
    let ink = animal.coat().ink;
    // What shows around a pupil.
    let (white, s) = match animal {
        Octopus => (Some(WHITE), 1.0),
        Cat => (Some(Rgba::hex(0xf5e17a)), 1.0),
        Owl => (None, 1.25),
        Crab => (None, 0.9),
        _ => (None, 1.0),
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
            }
            Eyes::Big => {
                pen.oval(x, y, 0.29 * s, 0.33 * s, WHITE);
                pen.oval(x + gx, y + gy, 0.17 * s, 0.2 * s, ink);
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
pub(crate) fn head(pen: &mut Pen, animal: Animal, pose: &Pose, worn: Accessory) {
    let Coat { main, dark, light, ink, .. } = animal.coat();
    let asleep = pose.eyes == Eyes::Shut;
    let lid = if asleep { dark } else { WHITE };
    let sides = [-1.0f32, 1.0];
    let (eye_y, gap) = animal.eyes();
    let place = Place { cx: pen.x, cy: pen.y, r: pen.r, sx: pen.sx, sy: pen.sy, belly: 0.0 };
    let cloth = pen.tone(CLOTH);
    match worn {
        Accessory::Cape => {
            let collar = [(-0.5, -0.3), (0.5, -0.3), (1.5, -0.2), (1.1, 0.6), (-1.1, 0.6), (-1.5, -0.2)];
            pen.poly(&collar, CLOTH);
            draw_cape(pen.p, &place, cloth);
        }
        Accessory::Balloon => draw_balloon(pen.p, &place, Base::Round, cloth),
        _ => {}
    }
    match animal {
        Fox => {
            for d in sides {
                pen.poly(&[(0.1 * d, -0.62), (0.82 * d, -1.5), (0.98 * d, -0.2)], main);
                pen.poly(&[(0.44 * d, -0.82), (0.76 * d, -1.22), (0.84 * d, -0.55)], dark);
            }
            pen.oval(0.0, 0.0, 1.0, 0.9, main);
            sides.into_iter().for_each(|d| pen.oval(0.5 * d, 0.42, 0.48, 0.42, light));
            pen.poly(&[(-0.4, 0.4), (0.4, 0.4), (0.0, 1.0)], light);
            pen.oval(0.0, 0.5, 0.2, 0.15, ink);
            mouth(pen, pose, 0.74, ink);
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
            sides.into_iter().for_each(|d| pen.poly(&[(0.2 * d, -0.75), (0.98 * d, -1.3), (0.95 * d, -0.2)], dark));
            pen.oval(0.0, 0.0, 1.0, 1.0, main);
            sides.into_iter().for_each(|d| pen.oval(0.42 * d, -0.1, 0.48, 0.5, light));
            pen.poly(&[(-0.2, 0.16), (0.2, 0.16), (0.0, 0.6)], BEAK);
        }
        Rabbit => {
            for d in sides {
                pen.oval(0.4 * d, -1.25, 0.26, 0.72, main);
                pen.oval(0.4 * d, -1.2, 0.12, 0.5, dark);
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
                pen.oval(0.72 * d, -0.72, 0.4, 0.4, main);
                pen.oval(0.72 * d, -0.72, 0.2, 0.2, dark);
            }
            pen.oval(0.0, 0.0, 1.0, 0.95, main);
            pen.oval(0.0, 0.42, 0.48, 0.4, light);
            pen.oval(0.0, 0.26, 0.2, 0.14, ink);
            mouth(pen, pose, 0.5, ink);
        }
        Pig => {
            sides.into_iter().for_each(|d| pen.poly(&[(0.28 * d, -0.72), (d, -1.2), (0.96 * d, -0.28)], dark));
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
                pen.oval(0.82 * d, -0.72, 0.6, 0.6, main);
                pen.oval(0.82 * d, -0.7, 0.38, 0.4, dark);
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
                pen.poly(&[(0.22 * d, -0.7), (0.8 * d, -1.34), (0.95 * d, -0.25)], main);
                pen.poly(&[(0.5 * d, -0.82), (0.74 * d, -1.1), (0.82 * d, -0.6)], light);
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
    eyes(pen, animal, pose, worn == Accessory::Eyepatch);
    // Scarves go over the nose: what is below it is mostly underground.
    let muffler = Place { cy: pen.y - 0.22 * pen.r, ..place };
    match worn {
        Accessory::Scarf => draw_scarf(pen.p, &muffler, Base::Round, cloth),
        Accessory::Headband => draw_headband(pen.p, &place, Base::Round, 0.0, cloth),
        Accessory::Bow => draw_bow(pen.p, &place, Base::Round, cloth),
        Accessory::Glasses => {
            let (x, y) = pen.at(0.0, eye_y);
            draw_glasses(pen.p, x, y, pen.r, gap, cloth);
        }
        Accessory::TopHat => draw_top_hat(pen.p, &place, Base::Round, cloth),
        Accessory::Headphones => draw_headphones(pen.p, &place, Base::Round, 0.0, cloth),
        Accessory::Eyepatch => {
            let shifted = Place { cy: pen.y + eye_y * pen.r, ..place };
            draw_eyepatch(pen.p, &shifted, Base::Round, 0.0, gap, cloth);
        }
        Accessory::Flower => draw_flower(pen.p, &place, Base::Round, WHITE, cloth),
        Accessory::Crown => draw_crown(pen.p, &place, Base::Round, cloth),
        Accessory::Plain | Accessory::Balloon | Accessory::Cape => {}
    }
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

/// An animal's face on a rounded square of its own color, asleep or awake, for the field guide.
pub(crate) fn portrait(p: &mut Painter, animal: Animal, cx: f32, cy: f32, r: f32, awake: bool) {
    let pose = Pose::still(if awake { Eyes::Open } else { Eyes::Shut });
    let face = Face { animal, worn: Accessory::Plain, dim: if awake { 0.0 } else { 0.35 }, belly: 0.0 };
    tiles::face(p, cx, cy, r, &face, &pose, None);
}

/// An animal in plain text, its eyes telling what it is up to.
pub fn text_face(animal: Animal, status: Status) -> String {
    let eye = match status {
        Status::Idle => "-",
        Status::Working => "o",
        Status::Done => "^",
        Status::NeedsInput => "O",
        Status::Error => "x",
    };
    animal.face().replace('E', eye)
}

/// The app's icon, `size` px square: a fox looking out of its hole.
pub fn icon(size: u32) -> Option<tiny_skia::Pixmap> {
    let mut pix = tiny_skia::Pixmap::new(size, size)?;
    let mut fonts = crate::render::Fonts::load();
    let scale = size as f32 / 64.0;
    let mut p = Painter { pix: &mut pix, scale, fonts: &mut fonts, pal: Default::default() };
    crate::burrow::icon(&mut p);
    Some(pix)
}

/// Half of an oval below `y`, right to left.
pub(crate) fn lower_half(x: f32, y: f32, rx: f32, ry: f32) -> impl Iterator<Item = (f32, f32)> {
    (0..=16).map(move |i| i as f32 / 16.0 * TAU / 2.0).map(move |a| (x + a.cos() * rx, y + a.sin() * ry))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn animals_go_by_name_and_have_a_species_of_their_own() {
        let species: std::collections::HashSet<Species> = Animal::ALL.map(Animal::species).into_iter().collect();
        assert_eq!(species.len(), Animal::ALL.len());
        for a in Animal::ALL {
            assert_eq!(Animal::by_name(&format!(" {} ", a.name().to_uppercase())), Some(a));
            assert_eq!(serde_json::to_string(&a).unwrap(), format!("\"{}\"", a.name()));
            assert_eq!(a.face().chars().count(), 5);
        }
    }

    #[test]
    fn text_faces_show_animal_and_status() {
        assert_eq!(text_face(Animal::Cat, Status::Done), "=^.^=");
        assert_eq!(text_face(Animal::Crab, Status::Error), "Vx-xV");
        let all = [Status::Idle, Status::Working, Status::Done, Status::NeedsInput, Status::Error];
        let faces: std::collections::HashSet<String> =
            Animal::ALL.into_iter().flat_map(|a| all.map(|s| text_face(a, s))).collect();
        assert_eq!(faces.len(), Animal::ALL.len() * all.len());
    }

    #[test]
    fn classic_species_that_are_animals_stay_what_they_are() {
        for a in Animal::ALL {
            if let Some(species) = Species::by_name(a.name()) {
                assert_eq!((Animal::of(species), a.species()), (a, species));
            }
        }
        // And every animal stands in for some species.
        let used: std::collections::HashSet<Animal> = Species::all().map(Animal::of).collect();
        assert_eq!(used.len(), Animal::ALL.len());
    }
}
