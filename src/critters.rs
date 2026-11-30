//! Sessions drawn as animals. The repository decides which, an accessory tells sessions of one
//! animal apart, and status decides the pose.

use crate::animals::Animal;
use crate::config::Art;
use crate::pet::Mood;
use crate::render::{Painter, Rgba};
use crate::state::{Exit, Session, Status};
use serde::{Deserialize, Serialize};
use std::f32::consts::{PI, TAU};
use tiny_skia::{Path, PathBuilder, Rect};

/// Tells sessions of the same animal apart. Going plain is one of the looks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Accessory {
    #[default]
    Plain,
    Scarf,
    Bow,
    Glasses,
    TopHat,
    Headphones,
    Balloon,
    Eyepatch,
    Cape,
    Flower,
    Crown,
    Headband,
}

impl Accessory {
    pub const ALL: [Accessory; 12] = [
        Accessory::Plain,
        Accessory::Scarf,
        Accessory::Bow,
        Accessory::Glasses,
        Accessory::TopHat,
        Accessory::Headphones,
        Accessory::Balloon,
        Accessory::Eyepatch,
        Accessory::Cape,
        Accessory::Flower,
        Accessory::Crown,
        Accessory::Headband,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Accessory::Plain => "plain",
            Accessory::Scarf => "scarf",
            Accessory::Bow => "bow",
            Accessory::Glasses => "glasses",
            Accessory::TopHat => "top hat",
            Accessory::Headphones => "headphones",
            Accessory::Balloon => "balloon",
            Accessory::Eyepatch => "eyepatch",
            Accessory::Cape => "cape",
            Accessory::Flower => "flower",
            Accessory::Crown => "crown",
            Accessory::Headband => "headband",
        }
    }

    /// One of the least worn (so an unworn one while any is left), chosen by `seed`, never one of `banned`.
    pub fn pick(worn: &[Accessory], seed: u64, banned: &[Accessory]) -> Accessory {
        let count = |a: Accessory| worn.iter().filter(|&&w| w == a).count();
        let allowed: Vec<Accessory> = Accessory::ALL.into_iter().filter(|a| !banned.contains(a)).collect();
        let least = allowed.iter().map(|&a| count(a)).min().unwrap_or(0);
        let free: Vec<Accessory> = allowed.into_iter().filter(|&a| count(a) == least).collect();
        free[(seed % free.len() as u64) as usize]
    }
}

/// The animal a session is, fixed when it starts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "SavedCritter")]
pub struct Critter {
    /// `Repo::key` of the repository it started in.
    pub repo: String,
    pub animal: Animal,
    pub accessory: Accessory,
    /// The only one of its animal when it came. It leaves its accessory off, so that its look does
    /// not change when others of its kind come and go.
    pub alone: bool,
}

/// A critter as any version wrote it down. Up to 0.9 they had a species too, and before 0.7
/// nothing else.
#[derive(Deserialize)]
struct SavedCritter {
    repo: String,
    animal: Option<Animal>,
    species: Option<Animal>,
    #[serde(default)]
    accessory: Accessory,
    #[serde(default)]
    alone: bool,
}

impl From<SavedCritter> for Critter {
    fn from(c: SavedCritter) -> Critter {
        Critter { repo: c.repo, animal: Animal::saved(c.animal, c.species), accessory: c.accessory, alone: c.alone }
    }
}

/// A number that stays the same for a name, to pick things by.
pub fn seed(name: &str) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    name.hash(&mut h);
    h.finish()
}

impl Session {
    /// Its animal, or one to stand in until it has one.
    pub(crate) fn animal(&self) -> Animal {
        match &self.critter {
            Some(c) => c.animal,
            None => Animal::ALL[(seed(&self.id) % Animal::ALL.len() as u64) as usize],
        }
    }
}

/// Points around a circle as large as a head, in unit space, y down.
fn round() -> Vec<(f32, f32)> {
    around(|a| (a.sin() * 0.93, -a.cos() * 0.93))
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

/// What a critter in a panel row says above its head.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Say {
    Zzz,
    Heart,
    Burp,
}

/// A critter's stance in one frame. Offsets in radii.
#[derive(Clone, Copy, Debug)]
pub struct Pose {
    pub dx: f32,
    pub dy: f32,
    pub sx: f32,
    pub sy: f32,
    pub eyes: Eyes,
    pub gaze: (f32, f32),
    pub mouth: Mouth,
    pub say: Option<Say>,
}

impl Pose {
    /// Standing still, for one on its way out.
    pub(crate) fn still(eyes: Eyes) -> Pose {
        Pose { dx: 0.0, dy: 0.0, sx: 1.0, sy: 1.0, eyes, gaze: (0.0, 0.0), mouth: Mouth::Flat, say: None }
    }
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
    pub art: Art,
    /// Someone calls for the user: everyone else steps back.
    pub hush: bool,
    pub pointer: Option<(f32, f32)>,
    /// Something just happened to this session (by index), here.
    pub news: Option<(usize, f32, f32)>,
    /// The hole the next one drawn shares with its neighbours.
    pub den: Option<Den>,
}

pub(crate) const EGG_SECS: f32 = 1.1;
/// Movements start this late, so a backend waking up from a slow tick still shows them whole.
pub(crate) const LATE: f32 = 0.15;

pub(crate) fn secs(since: u64, now: u64) -> f32 {
    now.saturating_sub(since) as f32 / 1000.0
}

/// True while something is moving fast enough to want a high frame rate.
pub fn lively(s: &Session, now: u64) -> bool {
    secs(s.since, now) < 2.2 || secs(s.started, now) < 2.2 || secs(s.pet.burped, now) < 1.6
}

/// How long a critter takes to leave, until its place has closed up.
pub(crate) const LEAVE_SECS: f32 = LATE + 1.0;
/// When, after `LATE`, a leaving critter's place starts closing.
const CLOSE_AT: f32 = 0.65;

/// Done leaving: nothing of it is left to draw.
pub fn gone(s: &Session, now: u64) -> bool {
    s.left.is_some_and(|x| secs(x.at, now) >= LEAVE_SECS)
}

/// How much of its place a session still takes up: 1, closing to 0 at the end of leaving.
pub fn room(s: &Session, now: u64) -> f32 {
    let Some(Exit { at, .. }) = s.left else { return 1.0 };
    let u = ((secs(at, now) - LATE - CLOSE_AT) / (LEAVE_SECS - LATE - CLOSE_AT)).clamp(0.0, 1.0);
    1.0 - u * u * (3.0 - 2.0 * u)
}

/// How visible the text beside a critter still is: one that leaves fades out before its row closes.
pub fn fade(s: &Session, now: u64) -> f32 {
    s.left.map_or(1.0, |x| 1.0 - ((secs(x.at, now) - LATE) / CLOSE_AT).clamp(0.0, 1.0))
}

/// The session to look at: one that is leaving, else the one something happened to most recently,
/// if that was just now.
pub fn news(sessions: &[Session], now: u64) -> Option<usize> {
    if let Some(i) = sessions.iter().position(|s| s.left.is_some()) {
        return Some(i);
    }
    let fresh = |s: &Session| secs(s.since, now) < 1.6 + LATE;
    let (i, _) = sessions.iter().enumerate().filter(|(_, s)| fresh(s)).max_by_key(|(_, s)| s.since)?;
    Some(i)
}

/// Keeps critters from moving in step.
fn phase(id: &str) -> f32 {
    id.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) as f32 % 89.0 / 89.0
}

pub(crate) fn spring(t: f32) -> f32 {
    if t <= 0.0 { 0.0 } else { 1.0 - (-7.0 * t).exp() * (13.0 * t).cos() }
}

/// Two quick bumps every 2.6 s, then quiet: 0 to 1.
pub(crate) fn knock(e: f32) -> f32 {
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
            (p.eyes, p.mouth) = (Eyes::Big, Mouth::Open);
            let k = knock(e);
            p.dy = -0.32 * k;
            (p.sx, p.sy) = (1.0 - 0.07 * k, 1.0 + 0.1 * k);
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
pub(crate) fn look(pose: &mut Pose, i: usize, cx: f32, cy: f32, scene: &Scene, asking: bool) {
    let mut towards = |x: f32, y: f32| {
        let (dx, dy) = (x - cx, y - cy);
        let d = dx.hypot(dy).max(8.0);
        pose.gaze = (dx / d, dy / d);
    };
    if let Some((x, y)) = scene.pointer {
        towards(x, y);
    } else if let Some((j, x, y)) = scene.news
        && j != i && !asking {
            towards(x, y);
        }
}

/// `c` laid over `bg` at `a`, as one opaque color, so overlapping parts do not show through.
pub(crate) fn over(bg: Rgba, c: Rgba, a: f32) -> Rgba {
    let m = |b: u8, f: u8| (b as f32 + (f as f32 - b as f32) * a).round() as u8;
    Rgba(m(bg.0, c.0), m(bg.1, c.1), m(bg.2, c.2), c.3)
}

/// Unit space to the canvas for what one critter wears: squashed against the ground.
pub(crate) struct Place {
    pub cx: f32,
    pub cy: f32,
    pub r: f32,
    pub sx: f32,
    pub sy: f32,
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

/// Size of the working badge: 15 px across on a critter of radius 9.
const BADGE: f32 = 1.5;

/// Draw session `i`'s critter in a place of radius `r` around (`cx`, `cy`).
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, cx: f32, cy: f32, r: f32, i: usize, s: &Session, now: u64, t: f32, scene: &Scene) {
    match scene.art {
        Art::Burrow => crate::burrow::draw(p, cx, cy, r, i, s, now, t, scene),
        Art::Tiles => crate::tiles::draw(p, cx, cy, r, i, s, now, t, scene),
    }
    if s.left.is_none() && s.status == Status::Working && secs(s.started, now) >= EGG_SECS + 1.0 {
        let what = crate::busy::Busy::of(s);
        if scene.art == Art::Burrow {
            crate::burrow::tool(p, cx, cy, r, t, what);
            return;
        }
        // Big enough to tell what it is doing from across the room, and on the side away from a
        // flower so it does not hide it.
        let k = r / 9.0 * BADGE;
        let flower = s.critter.as_ref().is_some_and(|c| c.accessory == Accessory::Flower);
        let side = if flower { 1.0 } else { -1.0 };
        crate::busy::draw(p, cx + side * r * 0.62, cy - r * 0.66, k, t, what, -side);
    }
}

pub(crate) fn draw_scarf(p: &mut Painter, pl: &Place, c: Rgba) {
    // Height on the body, and half the body's width there.
    let (y, w) = (0.6, 0.68);
    let band: Vec<(f32, f32)> = (-4..=4).map(|i| i as f32 / 4.0).map(|u| (u * w, y + 0.08 * (1.0 - u * u))).collect();
    stroke(p, pl.poly(&band, false), pl.r * 0.2, c);
    stroke(p, pl.poly(&[(w * 0.55, y + 0.05), (w * 0.72, y + 0.36)], false), pl.r * 0.2, c);
}

pub(crate) fn draw_bow(p: &mut Painter, pl: &Place, c: Rgba) {
    let (x, y) = (0.54, -0.68);
    for d in [-1.0f32, 1.0] {
        fill(p, pl.poly(&[(x, y), (x + 0.42 * d, y - 0.3), (x + 0.42 * d, y + 0.3)], true), c);
    }
    fill(p, pl.oval(x, y, 0.15, 0.15), c);
}

pub(crate) fn draw_glasses(p: &mut Painter, x: f32, y: f32, r: f32, gap: f32, c: Rgba) {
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

pub(crate) fn draw_top_hat(p: &mut Painter, pl: &Place, c: Rgba) {
    let (y, w) = HAT_SEAT;
    let top = y - 0.66;
    fill(p, pl.poly(&[(-w * 0.72, y), (-w * 0.82, top), (w * 0.82, top), (w * 0.72, y)], true), c);
    stroke(p, pl.poly(&[(-w * 1.3, y), (w * 1.3, y)], false), pl.r * 0.2, c);
}

pub(crate) fn draw_crown(p: &mut Painter, pl: &Place, c: Rgba) {
    let (y, w) = HAT_SEAT;
    let (y, top) = (y + 0.08, y - 0.58);
    let dip = y - 0.26;
    let pts =
        [(-w, y), (-w * 1.25, top), (-w * 0.5, dip), (0.0, top), (w * 0.5, dip), (w * 1.25, top), (w, y)];
    fill(p, pl.poly(&pts, true), c);
}

pub(crate) fn draw_headphones(p: &mut Painter, pl: &Place, face_y: f32, c: Rgba) {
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

pub(crate) fn draw_balloon(p: &mut Painter, pl: &Place, c: Rgba) {
    let hand = (-half_width(0.3) + 0.06, 0.3);
    stroke(p, pl.poly(&[hand, (-1.1, -0.1), (-1.06, -0.7)], false), (pl.r * 0.09).max(0.8), c);
    fill(p, pl.oval(-1.06, -0.96, 0.33, 0.4), c);
}

pub(crate) fn draw_eyepatch(p: &mut Painter, pl: &Place, face_y: f32, gap: f32, c: Rgba) {
    // The strap clears the left eye, however wide open.
    let (up, down) = ((face_y - 0.6).max(head_top() + 0.14), face_y + 0.06);
    let strap = [(-half_width(up) + 0.05, up), (gap, face_y - 0.16), (half_width(down) - 0.05, down)];
    stroke(p, pl.poly(&strap, false), pl.r * 0.13, c);
    fill(p, pl.oval(gap, face_y, 0.29, 0.32), c);
}

pub(crate) fn draw_cape(p: &mut Painter, pl: &Place, c: Rgba) {
    let cape = [(-0.5, -0.4), (0.5, -0.4), (0.95, 0.1), (1.28, 0.98), (0.0, 0.86), (-1.28, 0.98), (-0.95, 0.1)];
    fill(p, pl.poly(&cape, true), c);
}

pub(crate) fn draw_flower(p: &mut Painter, pl: &Place, skin: Rgba, c: Rgba) {
    // On the other side than the bow.
    let (x, y) = (-0.6, -0.74);
    for a in (0..5).map(|i| i as f32 / 5.0 * TAU) {
        fill(p, pl.oval(x + a.sin() * 0.25, y - a.cos() * 0.25, 0.19, 0.19), c);
    }
    fill(p, pl.oval(x, y, 0.14, 0.14), skin);
}

pub(crate) fn draw_headband(p: &mut Painter, pl: &Place, face_y: f32, c: Rgba) {
    let y = (face_y - 0.48).max(head_top() + 0.2);
    let w = half_width(y).max(0.3) - 0.04;
    let band: Vec<(f32, f32)> = (-4..=4).map(|i| i as f32 / 4.0).map(|u| (u * w, y - 0.05 * (1.0 - u * u))).collect();
    stroke(p, pl.poly(&band, false), pl.r * 0.2, c);
    // The knot's two tails.
    for (dx, dy) in [(0.36, -0.16), (0.32, 0.22)] {
        stroke(p, pl.poly(&[(w, y), (w + dx, y + dy)], false), pl.r * 0.16, c);
    }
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
    fn accessories_go_round() {
        // Alone, any look can come up.
        let n = Accessory::ALL.len() as u64;
        assert_eq!((0..n).map(|seed| Accessory::pick(&[], seed, &[])).collect::<Vec<_>>(), Accessory::ALL);
        // No look comes twice before all are worn.
        let mut worn = Vec::new();
        for i in 0..n {
            let a = Accessory::pick(&worn, seed(&format!("s{i}")), &[]);
            assert!(!worn.contains(&a));
            worn.push(a);
        }
        worn.push(Accessory::Plain);
        assert!((0..n).all(|seed| Accessory::pick(&worn, seed, &[]) != Accessory::Plain));
    }

    #[test]
    fn banned_accessories_are_never_picked() {
        let n = Accessory::ALL.len() as u64;
        assert!((0..n).all(|seed| Accessory::pick(&[], seed, &[Accessory::Bow]) != Accessory::Bow));
        assert!(Animal::Frog.banned().contains(&Accessory::Bow));
    }

    #[test]
    fn critters_of_earlier_versions_load() {
        let load = |json: &str| serde_json::from_str::<Critter>(json).unwrap();
        let c = load(r#"{"repo": "/a", "species": "star", "accessory": "Bow", "animal": "owl", "alone": true}"#);
        assert_eq!(c, Critter { repo: "/a".into(), animal: Animal::Owl, accessory: Accessory::Bow, alone: true });
        // The animal that stood in for its species.
        assert_eq!(load(r#"{"repo": "/a", "species": "star"}"#).animal, Animal::Duck);
        assert_eq!(load(&serde_json::to_string(&c).unwrap()), c);
    }

    #[test]
    fn knocks_twice_then_rests() {
        assert!(knock(0.11) > 0.9);
        assert!(knock(0.35) > 0.9);
        assert_eq!(knock(1.5), 0.0);
        assert!(knock(2.6 + 0.11) > 0.9);
    }
}
