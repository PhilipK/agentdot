//! Sessions drawn as small creatures. Each session shape maps to its own body; status decides
//! color, fill and pose, so the meaning reads the same as with plain dots.

use crate::pet::Mood;
use crate::render::{Painter, Rgba};
use crate::shapes::{self, Shape};
use crate::state::{Session, Status};
use std::f32::consts::{PI, TAU};
use tiny_skia::{Path, PathBuilder, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Base {
    Round,
    Square,
    Heart,
    Drop,
    Star,
    Ghost,
    Wide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Topper {
    Bare,
    Ears,
    Bunny,
    Antenna,
    Sprout,
    Horns,
}

/// The creature a session shape turns into. Shapes that can hold a face stay what they are.
fn body(shape: Shape) -> (Base, Topper) {
    match shape {
        Shape::Circle => (Base::Round, Topper::Bare),
        Shape::Square => (Base::Square, Topper::Bare),
        Shape::Diamond => (Base::Round, Topper::Ears),
        Shape::Triangle => (Base::Square, Topper::Ears),
        Shape::TriangleDown => (Base::Ghost, Topper::Horns),
        Shape::Arrow => (Base::Round, Topper::Antenna),
        Shape::Cross => (Base::Square, Topper::Antenna),
        Shape::Star => (Base::Star, Topper::Bare),
        Shape::Plus => (Base::Round, Topper::Sprout),
        Shape::Heart => (Base::Heart, Topper::Bare),
        Shape::Crescent => (Base::Ghost, Topper::Bare),
        Shape::Teardrop => (Base::Drop, Topper::Bare),
        Shape::Hourglass => (Base::Wide, Topper::Bunny),
        Shape::Bolt => (Base::Wide, Topper::Antenna),
        Shape::Capsule => (Base::Wide, Topper::Bare),
    }
}

/// Outline in unit space, y down.
fn outline(base: Base) -> Vec<(f32, f32)> {
    const N: usize = 48;
    let round = |f: &dyn Fn(f32) -> (f32, f32)| (0..N).map(|i| f(i as f32 / N as f32 * TAU)).collect();
    let squircle = move |n: f32, w: f32, h: f32| {
        move |a: f32| {
            let f = |v: f32| v.signum() * v.abs().powf(2.0 / n);
            (f(a.sin()) * w, -f(a.cos()) * h)
        }
    };
    match base {
        Base::Round => round(&|a| (a.sin() * 0.93, -a.cos() * 0.93)),
        Base::Square => round(&squircle(5.0, 0.87, 0.87)),
        Base::Wide => round(&squircle(2.7, 1.02, 0.78)),
        Base::Heart => round(&|a| {
            let y = 13.0 * a.cos() - 5.0 * (2.0 * a).cos() - 2.0 * (3.0 * a).cos() - (4.0 * a).cos();
            (a.sin().powi(3), -y / 16.2 - 0.06)
        }),
        Base::Drop => round(&|a| (a.sin() * (a / 2.0).sin() * 1.08, -a.cos() * 0.98)),
        Base::Star => round(&|a| {
            let seg = (a / (TAU / 5.0)).fract();
            let r = 0.66 + 0.42 * (seg * 2.0 - 1.0).abs().powf(1.15);
            (a.sin() * r, -a.cos() * r)
        }),
        Base::Ghost => {
            let mut v: Vec<(f32, f32)> =
                (0..=24).map(|i| PI + i as f32 / 24.0 * PI).map(|a| (a.cos() * 0.88, a.sin() * 0.88 - 0.05)).collect();
            // Wavy hem, right to left.
            v.extend((0..=24).map(|i| 1.0 - i as f32 / 12.0).map(|x| (x * 0.88, 0.8 + 0.12 * (x * 3.0 * PI).cos())));
            v
        }
    }
}

/// How far below the center the face sits, and half the gap between the eyes.
fn face(base: Base) -> (f32, f32) {
    match base {
        Base::Heart => (-0.14, 0.33),
        Base::Drop => (0.24, 0.3),
        Base::Star => (0.06, 0.28),
        Base::Ghost => (-0.1, 0.34),
        Base::Wide => (-0.06, 0.4),
        Base::Round | Base::Square => (0.0, 0.34),
    }
}

/// Lowest point of the belly patch, and half its width when full.
fn belly_room(base: Base) -> (f32, f32) {
    match base {
        Base::Round => (0.84, 0.52),
        Base::Square => (0.8, 0.62),
        Base::Heart => (0.6, 0.34),
        Base::Drop => (0.88, 0.5),
        Base::Star => (0.58, 0.36),
        Base::Ghost => (0.68, 0.56),
        Base::Wide => (0.7, 0.66),
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Eyes {
    Open,
    /// Wide open, asking.
    Big,
    Happy,
    Shut,
    Cross,
    /// Squeezed tight.
    Squint,
    /// Half closed under a frown.
    Grumpy,
    /// Mid blink, or staring into space.
    Flat,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mouth {
    Smile,
    Flat,
    Frown,
    Open,
}

/// What a critter in the den says above its head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Say {
    Zzz,
    Question,
    Heart,
    Burp,
}

/// A critter's stance in one frame. Offsets in radii.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    dx: f32,
    dy: f32,
    sx: f32,
    sy: f32,
    pub eyes: Eyes,
    pub gaze: (f32, f32),
    pub mouth: Mouth,
    pub say: Option<Say>,
}

/// What else is going on that critters look at: positions in logical px.
#[derive(Clone, Copy, Debug, Default)]
pub struct Scene {
    pub pointer: Option<(f32, f32)>,
    /// Where something just happened, and to which session (by index).
    pub news: Option<(usize, f32)>,
}

const EGG_SECS: f32 = 1.1;
/// Movements start this late, so a backend waking up from a slow tick still shows them whole.
const LATE: f32 = 0.15;

fn secs(since: u64, now: u64) -> f32 {
    now.saturating_sub(since) as f32 / 1000.0
}

/// True while something is moving fast enough to want a high frame rate.
pub fn lively(s: &Session, now: u64) -> bool {
    secs(s.since, now) < 2.2 || secs(s.started, now) < 2.2 || secs(s.pet.burped, now) < 1.6
}

/// The session something happened to most recently, if that was just now.
pub fn news(sessions: &[Session], now: u64) -> Option<usize> {
    let fresh = |s: &Session| secs(s.since, now) < 1.6 + LATE;
    let (i, _) = sessions.iter().enumerate().filter(|(_, s)| fresh(s)).max_by_key(|(_, s)| s.since)?;
    Some(i)
}

/// Keeps critters from moving in step.
fn phase(id: &str) -> f32 {
    id.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) as f32 % 89.0 / 89.0
}

fn spring(t: f32) -> f32 {
    if t <= 0.0 { 0.0 } else { 1.0 - (-7.0 * t).exp() * (13.0 * t).cos() }
}

/// Two quick bumps every 2.6 s, then quiet: 0 to 1.
fn knock(e: f32) -> f32 {
    let u = e % 2.6;
    let bump = |at: f32| {
        let x = (u - at) / 0.18;
        if (0.0..1.0).contains(&x) { (x * PI).sin() } else { 0.0 }
    };
    bump(0.02).max(bump(0.26))
}

pub fn pose(s: &Session, now: u64, t: f32) -> Pose {
    let e = (secs(s.since, now) - LATE).max(0.0);
    let ph = phase(&s.id);
    let mood = s.pet.mood(now);
    let rest = match mood {
        Mood::Cheerful => Mouth::Smile,
        Mood::Content => Mouth::Flat,
        Mood::Grumpy => Mouth::Frown,
    };
    let mut p = Pose { dx: 0.0, dy: 0.0, sx: 1.0, sy: 1.0, eyes: Eyes::Open, gaze: (0.0, 0.0), mouth: rest, say: None };
    match s.status {
        Status::Working if s.compacting.is_some() => {
            let q = 0.5 + 0.5 * (t * 5.0).sin();
            (p.sx, p.sy) = (1.0 - 0.12 * q, 1.0 + 0.06 * q);
            (p.eyes, p.mouth) = (Eyes::Squint, Mouth::Flat);
        }
        Status::Working if s.quiet_since.is_some() => {
            (p.eyes, p.mouth) = (Eyes::Flat, Mouth::Flat);
        }
        Status::Working => {
            // Reading: along the line, then a quick jump back.
            let speed = if s.awaiting_background() { 0.3 } else { 0.55 };
            let u = (t * speed + ph).fract();
            let x = if u < 0.82 { u / 0.82 * 2.0 - 1.0 } else { 1.0 - (u - 0.82) / 0.18 * 2.0 };
            p.gaze = (x, 0.35);
        }
        Status::Done => {
            let hop = e / 0.42;
            let high = [0.46, 0.28, 0.14].get(hop as usize).copied().unwrap_or(0.0);
            if high > 0.0 && !s.seen {
                let f = hop.fract();
                p.dy = -(f * PI).sin() * high;
                let q = (f * TAU).cos() * 0.12 * high / 0.46;
                (p.sx, p.sy) = (1.0 + q, 1.0 - q);
            }
            if !s.seen && (e < 6.0 || mood == Mood::Cheerful) {
                p.eyes = Eyes::Happy;
            }
            if !s.seen {
                p.mouth = Mouth::Smile;
                p.say = (e < 4.0).then_some(Say::Heart);
            } else if mood == Mood::Grumpy {
                p.eyes = Eyes::Grumpy;
            }
        }
        Status::NeedsInput => {
            (p.eyes, p.mouth, p.say) = (Eyes::Big, Mouth::Open, Some(Say::Question));
            if !s.seen {
                let k = knock(e);
                p.dy = -0.32 * k;
                (p.sx, p.sy) = (1.0 - 0.07 * k, 1.0 + 0.1 * k);
            }
        }
        Status::Error if s.limited => {
            (p.eyes, p.say) = (Eyes::Shut, Some(Say::Zzz));
        }
        Status::Error => {
            let q = 1.0 - (-6.0 * e).exp();
            (p.sx, p.sy) = (1.0 + 0.06 * q, 1.0 - 0.14 * q);
            if e < 0.9 {
                p.dx = (e * 30.0).sin() * 0.26 * (-4.0 * e).exp();
            }
            (p.eyes, p.mouth) = (Eyes::Cross, Mouth::Frown);
        }
        Status::Idle => {
            let b = (t * 1.5 + ph * TAU).sin() * 0.035;
            (p.sx, p.sy) = (1.0 - b * 0.6, 1.0 + b);
            (p.eyes, p.say) = (Eyes::Shut, Some(Say::Zzz));
        }
    }
    let burp = secs(s.pet.burped, now) - LATE;
    if s.pet.burped > 0 && (0.0..1.2).contains(&burp) {
        let k = (-4.0 * burp).exp() * (burp * 18.0).cos();
        (p.sx, p.sy) = (p.sx + 0.14 * k, p.sy - 0.12 * k);
        (p.mouth, p.say) = (Mouth::Open, Some(Say::Burp));
    }
    let blink = (t * 0.23 + ph).fract() < 0.04;
    if blink && matches!(p.eyes, Eyes::Open | Eyes::Big) {
        p.eyes = Eyes::Flat;
    }
    p
}

/// Look at the pointer, else at whoever just had something happen.
fn look(pose: &mut Pose, i: usize, cx: f32, cy: f32, scene: &Scene, asking: bool) {
    if let Some((x, y)) = scene.pointer {
        let (dx, dy) = (x - cx, y - cy);
        let d = dx.hypot(dy).max(8.0);
        pose.gaze = (dx / d, dy / d);
    } else if let Some((j, x)) = scene.news
        && j != i && !asking {
            pose.gaze = ((x - cx).signum(), -0.1);
        }
}

/// `c` laid over `bg` at `a`, as one opaque color, so overlapping parts do not show through.
fn over(bg: Rgba, c: Rgba, a: f32) -> Rgba {
    let m = |b: u8, f: u8| (b as f32 + (f as f32 - b as f32) * a).round() as u8;
    Rgba(m(bg.0, c.0), m(bg.1, c.1), m(bg.2, c.2), c.3)
}

/// Unit space to the canvas for one critter: squashed against the ground, belly swelling out.
struct Place {
    cx: f32,
    cy: f32,
    r: f32,
    sx: f32,
    sy: f32,
    belly: f32,
}

const GROUND: f32 = 0.92;

impl Place {
    fn at(&self, x: f32, y: f32) -> (f32, f32) {
        let low = ((y + 0.35) / 0.9).clamp(0.0, 1.0);
        let bx = x * (1.0 + 0.2 * self.belly * low);
        (self.cx + bx * self.r * self.sx, self.cy + (GROUND - (GROUND - y) * self.sy) * self.r)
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

fn draw_topper(p: &mut Painter, pl: &Place, topper: Topper, c: Rgba) {
    let w = pl.r * 0.17;
    for d in [-1.0f32, 1.0] {
        match topper {
            Topper::Ears => {
                let ear = [(0.18 * d, -0.78), (0.72 * d, -1.28), (0.86 * d, -0.35)];
                fill(p, pl.poly(&ear, true), c);
            }
            Topper::Bunny => fill(p, pl.oval(0.36 * d, -1.02, 0.19, 0.46), c),
            Topper::Horns => {
                let horn = [(0.3 * d, -0.75), (0.74 * d, -1.22), (0.68 * d, -0.55)];
                fill(p, pl.poly(&horn, true), c);
            }
            Topper::Sprout => {
                stroke(p, pl.poly(&[(0.0, -0.85), (0.0, -1.1)], false), w, c);
                fill(p, pl.oval(0.24 * d, -1.22, 0.24, 0.14), c);
            }
            Topper::Antenna if d > 0.0 => {
                stroke(p, pl.poly(&[(0.0, -0.7), (0.12, -1.12)], false), w, c);
                fill(p, pl.oval(0.14, -1.24, 0.18, 0.18), c);
            }
            Topper::Antenna | Topper::Bare => {}
        }
    }
}

fn draw_eyes(p: &mut Painter, x: f32, y: f32, r: f32, gap: f32, pose: &Pose, c: Rgba) {
    let w = (r * 0.17).max(1.0);
    let q = r * 0.18;
    for d in [-1.0f32, 1.0] {
        let ex = x + d * r * gap + pose.gaze.0 * r * 0.15;
        let ey = y + pose.gaze.1 * r * 0.15;
        let mut pb = PathBuilder::new();
        match pose.eyes {
            Eyes::Open | Eyes::Big => {
                let (rx, ry) = if pose.eyes == Eyes::Big { (r * 0.18, r * 0.33) } else { (r * 0.15, r * 0.25) };
                let oval = Rect::from_xywh(ex - rx, ey - ry, rx * 2.0, ry * 2.0);
                fill(p, oval.and_then(PathBuilder::from_oval), c);
                continue;
            }
            Eyes::Happy => {
                pb.move_to(ex - q, ey + q * 0.6);
                pb.quad_to(ex, ey - q * 1.5, ex + q, ey + q * 0.6);
            }
            Eyes::Shut => {
                pb.move_to(ex - q, ey);
                pb.quad_to(ex, ey + q * 1.1, ex + q, ey);
            }
            Eyes::Cross => {
                pb.move_to(ex - q, ey - q);
                pb.line_to(ex + q, ey + q);
                pb.move_to(ex + q, ey - q);
                pb.line_to(ex - q, ey + q);
            }
            Eyes::Squint => {
                pb.move_to(ex + d * q, ey - q);
                pb.line_to(ex - d * q, ey);
                pb.line_to(ex + d * q, ey + q);
            }
            Eyes::Grumpy => {
                pb.move_to(ex - d * q, ey + q * 0.5);
                pb.line_to(ex + d * q, ey - q * 0.5);
            }
            Eyes::Flat => {
                pb.move_to(ex - q * 0.9, ey);
                pb.line_to(ex + q * 0.9, ey);
            }
        }
        stroke(p, pb.finish(), w, c);
    }
}

fn draw_mouth(p: &mut Painter, x: f32, y: f32, r: f32, mouth: Mouth, c: Rgba) {
    let w = r * 0.13;
    let q = r * 0.16;
    let mut pb = PathBuilder::new();
    match mouth {
        Mouth::Smile => {
            pb.move_to(x - q, y);
            pb.quad_to(x, y + q * 1.4, x + q, y);
        }
        Mouth::Flat => {
            pb.move_to(x - q, y);
            pb.line_to(x + q, y);
        }
        Mouth::Frown => {
            pb.move_to(x - q, y + q * 0.7);
            pb.quad_to(x, y - q * 0.6, x + q, y + q * 0.7);
        }
        Mouth::Open => {
            p.circle(x, y + q * 0.3, q * 0.75, c);
            return;
        }
    }
    stroke(p, pb.finish(), w, c);
}

fn draw_egg(p: &mut Painter, cx: f32, cy: f32, r: f32, age: f32) {
    let wobble = (age * 16.0).sin() * 0.09 * (age / EGG_SECS);
    let shell = over(p.pal.background, p.pal.text, 0.85);
    let pl = Place { cx: cx + wobble * r, cy, r, sx: 1.0, sy: 1.0, belly: 0.0 };
    let pts: Vec<(f32, f32)> = (0..40)
        .map(|i| i as f32 / 40.0 * TAU)
        .map(|a| (a.sin() * (0.72 - 0.1 * a.cos()) + wobble * a.cos(), -a.cos() * 0.92))
        .collect();
    fill(p, pl.poly(&pts, true), shell);
    let spots = p.pal.working;
    for (x, y, s) in [(-0.28, -0.1, 0.14), (0.24, 0.28, 0.17), (0.16, -0.46, 0.1)] {
        fill(p, pl.oval(x, y, s, s), spots);
    }
    if age > EGG_SECS * 0.55 {
        let crack = [(-0.62, 0.05), (-0.3, -0.12), (-0.05, 0.1), (0.25, -0.1), (0.62, 0.06)];
        let line = p.pal.background;
        stroke(p, pl.poly(&crack, false), r * 0.12, line);
    }
}

/// Draw session `i`'s critter around (`cx`, `cy`) with body radius `r`, in its status color `c`.
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, cx: f32, cy: f32, r: f32, i: usize, s: &Session, c: Rgba, now: u64, t: f32, scene: &Scene) {
    let age = secs(s.started, now);
    if age < EGG_SECS {
        draw_egg(p, cx, cy, r, age);
        return;
    }
    let grow = if age < EGG_SECS + 1.0 { spring(age - EGG_SECS).max(0.05) } else { 1.0 };
    let r = r * grow;
    let mut pose = pose(s, now, t);
    if matches!(pose.eyes, Eyes::Open | Eyes::Big) && s.quiet_since.is_none() {
        look(&mut pose, i, cx, cy, scene, s.status == Status::NeedsInput);
    }
    let (base, topper) = body(s.shape());
    let pl = Place {
        cx: cx + pose.dx * r,
        cy: cy + pose.dy * r,
        r,
        sx: pose.sx,
        sy: pose.sy,
        belly: s.pet.belly(),
    };
    let bg = p.pal.background;
    let quiet = s.status == Status::Working && s.quiet_since.is_some();
    // Filled once it is the user's turn, hollow otherwise, as with plain dots.
    let (skin, ink, solid) = match s.status {
        Status::Working => (over(bg, c, if quiet { 0.12 } else { 0.22 }), over(bg, p.pal.text, if quiet { 0.5 } else { 0.95 }), false),
        Status::Idle => (over(bg, c, 0.2), p.pal.subtle, false),
        Status::Done if s.seen => (over(bg, c, 0.6), bg, true),
        _ => (c, bg, true),
    };
    let edge = match s.status {
        Status::Working => over(bg, c, if quiet { 0.3 } else { 0.42 }),
        Status::Idle => over(bg, c, 0.9),
        _ => skin,
    };
    let Some(path) = pl.poly(&outline(base), true) else { return };
    if solid && !s.seen {
        p.stroke_shape(&path, r * 0.5, c.a(0.18));
    }
    if r >= 9.0 && !matches!(base, Base::Heart | Base::Ghost | Base::Star) {
        for d in [-1.0, 1.0] {
            fill(p, pl.oval(0.4 * d, 0.88, 0.22, 0.14), edge);
        }
    }
    draw_topper(p, &pl, topper, edge);
    p.fill_shape(&path, skin);
    // The belly: a lighter patch that grows with the context in use.
    let full = pl.belly;
    if full > 0.0 {
        let patch = over(skin, p.pal.text, if solid { 0.4 } else { 0.22 });
        let (bottom, width) = belly_room(base);
        let h = 0.1 + 0.2 * full;
        fill(p, pl.oval(0.0, bottom - h, width * (0.5 + 0.5 * full), h), patch);
    }
    if !solid {
        let w = (r * 0.2).max(1.2);
        p.stroke_shape(&path, w, edge);
        if s.status == Status::Working && s.compacting.is_none() {
            let len = shapes::outline_len(&path);
            let (piece, speed) = match () {
                _ if quiet => (c.a(0.5), 0.3),
                _ if s.awaiting_background() => (c, 0.6),
                _ => (c, 1.0),
            };
            let offset = -(t * 0.7 * speed).fract() * len;
            p.stroke_dash(&path, w, len * 0.3, len * 0.7, offset, piece);
        }
    }
    let (fy, gap) = face(base);
    // A full belly pushes the face up, where there is head left above it.
    let push = if matches!(base, Base::Heart | Base::Ghost | Base::Star) { 0.06 } else { 0.2 };
    let (fx, fy) = pl.at(0.0, fy - push * full);
    draw_eyes(p, fx, fy, r, gap, &pose, ink);
    if r >= 9.0 {
        draw_mouth(p, fx, fy + r * 0.38, r, pose.mouth, ink);
    }
}

/// The bubble over a den critter's head, top center at (`x`, `y`).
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
        Some(Say::Question) => {
            p.text("?", x + 7.0, y + 8.0, 12.0, true, pal.attention);
        }
        Some(Say::Heart) => {
            let u = (secs(s.since, now) - LATE).clamp(0.0, 4.0) / 4.0;
            let heart = shapes::path(Shape::Heart, x + 10.0, y + 8.0 - u * 7.0, 3.6);
            p.fill_shape(&heart, pal.error.a((u * PI).sin()));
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

/// Running subagents as ducklings in a row to the left of a den critter standing on `ground`.
pub fn draw_ducklings(p: &mut Painter, x: f32, ground: f32, n: usize, t: f32) {
    let c = over(p.pal.background, p.pal.working, 0.8);
    let eye = p.pal.background;
    for i in 0..n {
        let hop = ((t * 1.6 - i as f32 * 0.22).fract() * PI).sin() * 1.6;
        let (dx, dy) = (x - i as f32 * 7.0, ground - 2.6 - hop);
        p.circle(dx, dy, 2.6, c);
        p.circle(dx - 0.2, dy - 0.5, 0.5, eye);
        p.circle(dx + 1.4, dy - 0.5, 0.5, eye);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_shape_has_its_own_body() {
        let set: std::collections::HashSet<_> = shapes::ALL.iter().map(|&s| body(s)).collect();
        assert_eq!(set.len(), shapes::ALL.len());
    }

    #[test]
    fn outlines_fit_a_dot() {
        for s in shapes::ALL {
            for (x, y) in outline(body(s).0) {
                assert!(x.abs() <= 1.1 && y.abs() <= 1.1, "{s:?} {x} {y}");
            }
        }
    }

    #[test]
    fn knocks_twice_then_rests() {
        assert!(knock(0.11) > 0.9);
        assert!(knock(0.35) > 0.9);
        assert_eq!(knock(1.5), 0.0);
        assert!(knock(2.6 + 0.11) > 0.9);
    }
}
