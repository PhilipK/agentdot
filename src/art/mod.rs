//! How sessions look. Every look draws the same thing, a session in a place: animals in burrows, their
//! faces on tiles, or plain dots. Nothing here decides what a session is or where it goes.

pub mod badge;
pub(crate) mod burrow;
pub(crate) mod dots;
mod head;
mod pose;
pub(crate) mod tiles;
mod wear;

pub(crate) use head::cub;
pub use pose::{fade, gone, lively, news, room};

use crate::cast::{Accessory, Animal};
use crate::config::{Art, Config};
use crate::render::{Painter, Palette, Rgba};
use crate::session::{Session, Status};
use pose::{EGG_SECS, Eyes, LATE, Pose, Say, phase, pose, secs};
use std::f32::consts::{PI, TAU};
use tiny_skia::{Path, PathBuilder, Rect};

/// What sessions are drawn as.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Look {
    Dots,
    #[default]
    Burrow,
    Tiles,
}

impl Look {
    pub fn of(cfg: &Config) -> Look {
        match (cfg.critters, cfg.style) {
            (false, _) => Look::Dots,
            (true, Art::Burrow) => Look::Burrow,
            (true, Art::Tiles) => Look::Tiles,
        }
    }

    /// The one for a menu bar, which has no room for a burrow.
    pub fn in_strip(self) -> Look {
        if self == Look::Burrow { Look::Tiles } else { self }
    }

    /// Animals rather than dots.
    pub fn animals(self) -> bool {
        self != Look::Dots
    }
}

/// A session to draw, the `i`th of its row, in a place of radius `r` around (`x`, `y`).
#[derive(Clone, Copy)]
pub struct Figure<'a> {
    pub s: &'a Session,
    pub i: usize,
    pub x: f32,
    pub y: f32,
    pub r: f32,
    /// Unix millis.
    pub now: u64,
    /// The animation clock, in seconds.
    pub t: f32,
}

/// One hole for several, from the middle of the leftmost to that of the rightmost.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Den {
    pub left: f32,
    pub right: f32,
    /// This one's part of the rim.
    pub from: f32,
    pub to: f32,
}

/// What else is going on that critters look at: positions in logical px.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    pub look: Look,
    /// Someone calls for the user: everyone else steps back.
    pub hush: bool,
    pub pointer: Option<(f32, f32)>,
    /// Something just happened to this session (by index), here.
    pub news: Option<(usize, f32, f32)>,
    /// The hole the next one drawn shares with its neighbours.
    pub den: Option<Den>,
}

/// What a status is colored in.
pub(crate) fn status_color(pal: &Palette, st: Status) -> Rgba {
    match st {
        Status::Idle => pal.faint,
        Status::Working => pal.working,
        Status::Done => pal.done,
        Status::NeedsInput => pal.attention,
        Status::Error => pal.error,
    }
}

/// Draw a session.
pub fn draw(p: &mut Painter, f: &Figure, scene: &Scene) {
    match scene.look {
        Look::Dots => dots::draw(p, f),
        Look::Burrow => burrow::draw(p, f, scene),
        Look::Tiles => tiles::draw(p, f, scene),
    }
    let &Figure { s, x, y, r, now, t, .. } = f;
    if scene.look.animals() && s.left.is_none() && s.status == Status::Working && secs(s.started, now) >= EGG_SECS + 1.0 {
        match scene.look {
            Look::Burrow => burrow::tool(p, x, y, r, t, s.busy()),
            _ => tiles::tool(p, x, y, r, t, s),
        }
    }
}

/// A running subagent of `parent` in its panel row, around (`x`, `y`).
pub(crate) fn subagent(p: &mut Painter, look: Look, parent: &Session, x: f32, y: f32, t: f32) {
    if look.animals() {
        // Neighbors hop one after the other.
        let hop = ((t * 1.6 - y * 0.02).fract() * PI).sin() * 2.0;
        cub(p, parent.animal(), x - 1.0, y + 1.0 - hop, 4.0);
    } else {
        p.ring(x, y, 3.0, 1.2, p.pal.working.a(0.22));
        p.arc(x, y, 3.0, t * TAU * 0.8, 2.0, 1.2, p.pal.working);
    }
}

/// An animal's face on a rounded square of its own color, asleep or awake, for the field guide.
pub fn portrait(p: &mut Painter, animal: Animal, cx: f32, cy: f32, r: f32, awake: bool) {
    let pose = Pose::still(if awake { Eyes::Open } else { Eyes::Shut });
    let face = tiles::Face { animal, worn: Accessory::Plain, dim: if awake { 0.0 } else { 0.35 }, belly: 0.0 };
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
    burrow::icon(&mut p);
    Some(pix)
}

/// `c` laid over `bg` at `a`, as one opaque color, so overlapping parts do not show through.
pub(crate) fn over(bg: Rgba, c: Rgba, a: f32) -> Rgba {
    let m = |b: u8, f: u8| (b as f32 + (f as f32 - b as f32) * a).round() as u8;
    Rgba(m(bg.0, c.0), m(bg.1, c.1), m(bg.2, c.2), c.3)
}

/// Unit space to the canvas for what one critter wears: squashed against the ground.
struct Place {
    cx: f32,
    cy: f32,
    r: f32,
    sx: f32,
    sy: f32,
}

const GROUND: f32 = 0.92;

impl Place {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        (self.cx + x * self.r * self.sx, self.cy + (GROUND - (GROUND - y) * self.sy) * self.r)
    }

    fn poly(&self, pts: &[(f32, f32)], close: bool) -> Option<Path> {
        let mut pb = PathBuilder::new();
        for (i, &(x, y)) in pts.iter().enumerate() {
            let (x, y) = self.at(x, y);
            if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        if close {
            pb.close();
        }
        pb.finish()
    }

    fn oval(&self, x: f32, y: f32, rx: f32, ry: f32) -> Option<Path> {
        let (cx, cy) = self.at(x, y);
        let (rx, ry) = (rx * self.r * self.sx, ry * self.r * self.sy);
        PathBuilder::from_oval(Rect::from_xywh(cx - rx, cy - ry, rx * 2.0, ry * 2.0)?)
    }
}

fn fill(p: &mut Painter, path: Option<Path>, c: Rgba) {
    if let Some(path) = path {
        p.fill_shape(&path, c);
    }
}

fn stroke(p: &mut Painter, path: Option<Path>, w: f32, c: Rgba) {
    if let Some(path) = path {
        // One long dash: a plain stroke with round caps.
        p.stroke_dash(&path, w, 1000.0, 1.0, 0.0, c);
    }
}

fn heart() -> Vec<(f32, f32)> {
    around(|a| {
        let y = 13.0 * a.cos() - 5.0 * (2.0 * a).cos() - 2.0 * (3.0 * a).cos() - (4.0 * a).cos();
        (a.sin().powi(3), -y / 16.2 - 0.06)
    })
}

fn around(at: impl Fn(f32) -> (f32, f32)) -> Vec<(f32, f32)> {
    const N: usize = 48;
    (0..N).map(|i| at(i as f32 / N as f32 * TAU)).collect()
}

/// The bubble over a panel critter's head, top center at (`x`, `y`).
pub fn draw_say(p: &mut Painter, x: f32, y: f32, s: &Session, now: u64, t: f32) {
    if secs(s.started, now) < EGG_SECS {
        return;
    }
    let pal = p.pal;
    match pose(s, now, t).say {
        Some(Say::Zzz) => {
            for k in 0..2 {
                let u = (t * 0.35 + k as f32 * 0.5 + phase(&s.id)).fract();
                let a = (u * PI).sin() * 0.8;
                p.text("z", x + 6.0 + u * 5.0, y + 10.0 - u * 9.0, 7.0 + u * 3.0, true, pal.subtle.a(a));
            }
        }
        Some(Say::Heart) => {
            let u = (secs(s.since, now) - LATE).clamp(0.0, 4.0) / 4.0;
            let pl = Place { cx: x + 10.0, cy: y + 8.0 - u * 7.0, r: 3.6, sx: 1.0, sy: 1.0 };
            fill(p, pl.poly(&heart(), true), pal.error.a((u * PI).sin()));
        }
        Some(Say::Burp) => {
            let u = (secs(s.pet.burped, now) - LATE).clamp(0.0, 1.2) / 1.2;
            for k in 0..3 {
                let k = k as f32;
                p.ring(x + 8.0 + k * 4.0, y + 10.0 - u * (6.0 + k * 3.0), 1.2 + k * 0.6, 0.9, pal.subtle.a(1.0 - u));
            }
        }
        None => {}
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_faces_show_animal_and_status() {
        assert_eq!(text_face(Animal::Cat, Status::Done), "=^.^=");
        assert_eq!(text_face(Animal::Crab, Status::Error), "Vx-xV");
        let all = [Status::Idle, Status::Working, Status::Done, Status::NeedsInput, Status::Error];
        let faces: std::collections::HashSet<String> =
            Animal::ALL.into_iter().flat_map(|a| all.map(|s| text_face(a, s))).collect();
        assert_eq!(faces.len(), Animal::ALL.len() * all.len());
    }
}
