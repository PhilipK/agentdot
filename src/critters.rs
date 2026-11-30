//! Sessions drawn as small creatures. The repository decides the species, an accessory tells
//! sessions of one species apart, and status decides color, fill and pose, so the meaning reads
//! the same as with plain dots.

use crate::animals::Animal;
use crate::config::Art;
use crate::pet::Mood;
use crate::render::{Painter, Rgba};
use crate::state::{Exit, Session, Status};
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::f32::consts::{PI, TAU};
use tiny_skia::{Path, PathBuilder, PathSegment, Point, Rect};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Base {
    Round,
    Square,
    Heart,
    Drop,
    Star,
    Ghost,
    Wide,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum Topper {
    Bare,
    Ears,
    Bunny,
    Antenna,
    Sprout,
    Horns,
}

/// Every species by the name `repo_critters` uses. Toppers only go on bodies that can carry them.
const CAST: [(&str, Base, Topper); 32] = [
    ("blob", Base::Round, Topper::Bare),
    ("cat", Base::Round, Topper::Ears),
    ("bunny", Base::Round, Topper::Bunny),
    ("alien", Base::Round, Topper::Antenna),
    ("sprout", Base::Round, Topper::Sprout),
    ("imp", Base::Round, Topper::Horns),
    ("block", Base::Square, Topper::Bare),
    ("fox", Base::Square, Topper::Ears),
    ("hare", Base::Square, Topper::Bunny),
    ("robot", Base::Square, Topper::Antenna),
    ("planter", Base::Square, Topper::Sprout),
    ("bull", Base::Square, Topper::Horns),
    ("bun", Base::Wide, Topper::Bare),
    ("lynx", Base::Wide, Topper::Ears),
    ("hopper", Base::Wide, Topper::Bunny),
    ("bug", Base::Wide, Topper::Antenna),
    ("radish", Base::Wide, Topper::Sprout),
    ("ox", Base::Wide, Topper::Horns),
    ("ghost", Base::Ghost, Topper::Bare),
    ("bat", Base::Ghost, Topper::Ears),
    ("phantom", Base::Ghost, Topper::Bunny),
    ("jelly", Base::Ghost, Topper::Antenna),
    ("spirit", Base::Ghost, Topper::Sprout),
    ("demon", Base::Ghost, Topper::Horns),
    ("heart", Base::Heart, Topper::Bare),
    ("kitty", Base::Heart, Topper::Ears),
    ("honey", Base::Heart, Topper::Bunny),
    ("devil", Base::Heart, Topper::Horns),
    ("star", Base::Star, Topper::Bare),
    ("starfruit", Base::Star, Topper::Sprout),
    ("drop", Base::Drop, Topper::Bare),
    ("seed", Base::Drop, Topper::Sprout),
];

/// One of the cast; stored by name.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Species(u8);

impl Species {
    pub fn all() -> impl Iterator<Item = Species> {
        (0..CAST.len() as u8).map(Species)
    }

    pub fn by_name(name: &str) -> Option<Species> {
        Species::all().find(|s| s.name().eq_ignore_ascii_case(name.trim()))
    }

    pub fn name(self) -> &'static str {
        CAST[self.0 as usize].0
    }

    /// Hard to tell from another species at its size in the pill.
    pub(crate) fn has_twin(self) -> bool {
        !["blob", "honey", "seed", "phantom", "radish", "star", "hare", "lynx", "ghost", "cat"].contains(&self.name())
    }

    pub(crate) fn body(self) -> (Base, Topper) {
        let (_, base, topper) = CAST[self.0 as usize];
        (base, topper)
    }
}

impl Serialize for Species {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(self.name())
    }
}

impl<'de> Deserialize<'de> for Species {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let name = String::deserialize(d)?;
        Species::by_name(&name).ok_or_else(|| {
            let known: Vec<&str> = Species::all().map(Species::name).collect();
            serde::de::Error::custom(format!("unknown critter \"{name}\", use one of: {}", known.join(", ")))
        })
    }
}

/// Tells sessions of the same species apart. Going plain is one of the looks.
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

/// The creature a session is, fixed when it starts.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Critter {
    /// `Repo::key` of the repository it started in.
    pub repo: String,
    pub species: Species,
    #[serde(default)]
    pub accessory: Accessory,
    /// What it is in the burrow and tile styles; older state files have none.
    #[serde(default)]
    pub animal: Option<Animal>,
    /// The only one of its animal when it came. As an animal it leaves its accessory off, so that
    /// its look does not change when others of its kind come and go.
    #[serde(default)]
    pub alone: bool,
}

impl Critter {
    /// Its animal, or the one standing in for its species.
    pub(crate) fn animal(&self) -> Animal {
        self.animal.unwrap_or_else(|| Animal::of(self.species))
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
            Some(c) => c.animal(),
            None => Animal::ALL[(seed(&self.id) % Animal::ALL.len() as u64) as usize],
        }
    }
}

/// Stand in until a session has its critter: one by its id.
fn stand_in(id: &str) -> Species {
    Species((seed(id) % CAST.len() as u64) as u8)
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

/// Length of an outline made of straight pieces, as `Place::poly` makes them.
fn outline_len(path: &Path) -> f32 {
    let (mut len, mut cur, mut start) = (0.0, Point::zero(), Point::zero());
    for seg in path.segments() {
        let to = match seg {
            PathSegment::MoveTo(p) => {
                (cur, start) = (p, p);
                continue;
            }
            PathSegment::LineTo(p) | PathSegment::QuadTo(_, p) | PathSegment::CubicTo(_, _, p) => p,
            PathSegment::Close => start,
        };
        len += cur.distance(to);
        cur = to;
    }
    len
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

/// What a critter in a panel row says above its head.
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
/// When, after `LATE`, a leaving critter jumps and goes up in a puff, and its place starts closing.
const JUMP_AT: f32 = 0.22;
const PUFF_AT: f32 = 0.5;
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
            (p.eyes, p.mouth, p.say) = (Eyes::Big, Mouth::Open, Some(Say::Question));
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

/// Unit space to the canvas for one critter: squashed against the ground, belly swelling out.
pub(crate) struct Place {
    pub cx: f32,
    pub cy: f32,
    pub r: f32,
    pub sx: f32,
    pub sy: f32,
    pub belly: f32,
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
                stroke(p, pl.poly(&[(0.0, -0.7), (0.0, -1.1)], false), w, c);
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

/// Both eyes, or just the left one.
#[allow(clippy::too_many_arguments)]
fn draw_eyes(p: &mut Painter, x: f32, y: f32, r: f32, gap: f32, pose: &Pose, one: bool, c: Rgba) {
    let w = (r * 0.17).max(1.0);
    let q = r * 0.18;
    for d in [-1.0f32, 1.0].into_iter().take(if one { 1 } else { 2 }) {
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

/// Size of the working badge: 15 px across on a critter of radius 9.
const BADGE: f32 = 1.5;

/// Draw session `i`'s critter around (`cx`, `cy`) with body radius `r`, in its status color `c`.
#[allow(clippy::too_many_arguments)]
pub fn draw(p: &mut Painter, cx: f32, cy: f32, r: f32, i: usize, s: &Session, c: Rgba, now: u64, t: f32, scene: &Scene) {
    draw_art(p, cx, cy, r, i, s, c, now, t, scene);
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

#[allow(clippy::too_many_arguments)]
fn draw_art(p: &mut Painter, cx: f32, cy: f32, r: f32, i: usize, s: &Session, c: Rgba, now: u64, t: f32, scene: &Scene) {
    match scene.art {
        Art::Classic => {}
        Art::Burrow => return crate::burrow::draw(p, cx, cy, r, i, s, now, t, scene),
        Art::Tiles => return crate::tiles::draw(p, cx, cy, r, i, s, now, t, scene),
    }
    if let Some(exit) = s.left {
        match exit.dismissed {
            true => draw_hiding(p, cx, cy, r, s, c, exit.at, now, t),
            false => draw_leaving(p, cx, cy, r, s, c, exit.at, now, t),
        }
        return;
    }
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
    draw_body(p, cx, cy, r, s, c, &pose, t);
}

/// A critter going into hiding since `at`, its session still running: it stretches, shuts its eyes
/// and sinks into the ground.
#[allow(clippy::too_many_arguments)]
fn draw_hiding(p: &mut Painter, cx: f32, cy: f32, r: f32, s: &Session, c: Rgba, at: u64, now: u64, t: f32) {
    let e = (secs(at, now) - LATE).max(0.0);
    let stretch = 0.1 * ((e / JUMP_AT).min(1.0) * PI).sin();
    let sink = ((e - JUMP_AT) / (CLOSE_AT - JUMP_AT)).clamp(0.0, 1.0);
    let sink = sink * sink * (3.0 - 2.0 * sink);
    let size = r * (1.0 - sink);
    if size < r * 0.15 {
        return;
    }
    // Down to its feet.
    let y = cy + GROUND * (r - size);
    if secs(s.started, at) < EGG_SECS {
        draw_egg(p, cx, y, size, 0.0);
        return;
    }
    let pose = Pose {
        dx: 0.0,
        dy: 0.0,
        sx: 1.0 - stretch + 0.25 * sink,
        sy: 1.0 + stretch - 0.25 * sink,
        eyes: Eyes::Shut,
        gaze: (0.0, 0.0),
        mouth: Mouth::Flat,
        say: None,
    };
    draw_body(p, cx, y, size, s, c, &pose, t);
}

/// A critter whose session ended at `at`: it ducks, jumps while shrinking, and goes up in a puff.
#[allow(clippy::too_many_arguments)]
fn draw_leaving(p: &mut Painter, cx: f32, cy: f32, r: f32, s: &Session, c: Rgba, at: u64, now: u64, t: f32) {
    let e = (secs(at, now) - LATE).max(0.0);
    let duck = (e / JUMP_AT).min(1.0);
    let jump = ((e - JUMP_AT) / (PUFF_AT + 0.1 - JUMP_AT)).clamp(0.0, 1.0);
    let high = 0.6 * (jump * PI / 2.0).sin();
    if jump < 1.0 {
        let size = r * (1.0 - jump * jump);
        let squash = duck * (1.0 - (jump * 4.0).min(1.0));
        let y = cy - high * r;
        if secs(s.started, at) < EGG_SECS {
            draw_egg(p, cx, y, size, 0.0);
        } else {
            let stretch = 0.15 * (jump * PI).sin();
            let pose = Pose {
                dx: 0.0,
                dy: 0.0,
                sx: 1.0 + 0.16 * squash - stretch,
                sy: 1.0 - 0.24 * squash + stretch,
                eyes: Eyes::Happy,
                gaze: (0.0, 0.0),
                mouth: Mouth::Smile,
                say: None,
            };
            draw_body(p, cx, y, size, s, c, &pose, t);
        }
    }
    let u = (e - PUFF_AT) / (LEAVE_SECS - LATE - PUFF_AT);
    if (0.0..1.0).contains(&u) {
        let out = 1.0 - (1.0 - u).powi(3);
        let puff = over(p.pal.background, p.pal.text, 0.7).a(1.0 - u * u);
        p.circle(cx, cy - 0.45 * r, r * 0.4 * (1.0 - 2.0 * u).max(0.0), puff);
        for a in (0..6).map(|i| i as f32 / 6.0 * TAU + 0.3) {
            let d = r * (0.15 + 0.75 * out);
            p.circle(cx + a.cos() * d, cy - 0.45 * r + a.sin() * d, r * 0.32 * (1.0 - 0.8 * u), puff);
        }
    }
}

/// Draw a critter in `pose`, whatever it is up to.
#[allow(clippy::too_many_arguments)]
fn draw_body(p: &mut Painter, cx: f32, cy: f32, r: f32, s: &Session, c: Rgba, pose: &Pose, t: f32) {
    let critter = s.critter.as_ref();
    let (base, topper) = critter.map_or_else(|| stand_in(&s.id), |c| c.species).body();
    let accessory = critter.map(|c| c.accessory).unwrap_or_default();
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
        Status::Working => (over(bg, c, if quiet { 0.15 } else { 0.4 }), over(bg, p.pal.text, if quiet { 0.5 } else { 0.95 }), false),
        Status::Idle => (over(bg, c, 0.2), p.pal.subtle, false),
        Status::Done if s.seen => (over(bg, c, 0.6), bg, true),
        _ => (c, bg, true),
    };
    let edge = match s.status {
        Status::Working => over(bg, c, if quiet { 0.35 } else { 0.8 }),
        Status::Idle => over(bg, c, 0.9),
        _ => skin,
    };
    let wool = cloth(solid);
    let Some(path) = pl.poly(&outline(base), true) else { return };
    if solid && !s.seen {
        p.stroke_shape(&path, r * 0.5, c.a(0.18));
    }
    match accessory {
        Accessory::Cape => draw_cape(p, &pl, wool),
        Accessory::Balloon => draw_balloon(p, &pl, base, wool),
        _ => {}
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
            let len = outline_len(&path);
            let (piece, speed) = match () {
                _ if quiet => (c.a(0.5), 0.3),
                _ if s.awaiting_background() => (c, 0.6),
                _ => (over(c, p.pal.text, 0.75), 1.0),
            };
            let offset = -(t * 0.7 * speed).fract() * len;
            p.stroke_dash(&path, w, len * 0.3, len * 0.7, offset, piece);
        }
    }
    let (fy, gap) = face(base);
    // A full belly pushes the face up, where there is head left above it.
    let push = if matches!(base, Base::Heart | Base::Ghost | Base::Star) { 0.06 } else { 0.2 };
    let face_y = fy - push * full;
    let (fx, fy) = pl.at(0.0, face_y);
    match accessory {
        Accessory::Scarf => draw_scarf(p, &pl, base, wool),
        Accessory::Headband => draw_headband(p, &pl, base, face_y, wool),
        _ => {}
    }
    draw_eyes(p, fx, fy, r, gap, pose, accessory == Accessory::Eyepatch, ink);
    if r >= 9.0 {
        draw_mouth(p, fx, fy + r * 0.38, r, pose.mouth, ink);
    }
    match accessory {
        Accessory::Bow => draw_bow(p, &pl, base, wool),
        Accessory::Glasses => draw_glasses(p, fx, fy, r, gap, ink),
        Accessory::TopHat => draw_top_hat(p, &pl, base, wool),
        Accessory::Headphones => draw_headphones(p, &pl, base, face_y, wool),
        Accessory::Eyepatch => draw_eyepatch(p, &pl, base, face_y, gap, wool),
        Accessory::Flower => draw_flower(p, &pl, base, skin, wool),
        Accessory::Crown => draw_crown(p, &pl, base, wool),
        Accessory::Plain | Accessory::Scarf | Accessory::Balloon | Accessory::Cape | Accessory::Headband => {}
    }
}

/// Blue means no status. Deep on filled bodies, light on hollow ones.
fn cloth(solid: bool) -> Rgba {
    if solid { Rgba::hex(0x1e66f5) } else { Rgba::hex(0x89b4fa) }
}

pub(crate) fn draw_scarf(p: &mut Painter, pl: &Place, base: Base, c: Rgba) {
    // Height on the body, and half the body's width there.
    let (y, w) = match base {
        Base::Round => (0.6, 0.68),
        Base::Square => (0.58, 0.84),
        Base::Heart => (0.42, 0.54),
        Base::Drop => (0.78, 0.6),
        Base::Star => (0.58, 0.56),
        Base::Ghost => (0.5, 0.86),
        Base::Wide => (0.52, 0.8),
    };
    let band: Vec<(f32, f32)> = (-4..=4).map(|i| i as f32 / 4.0).map(|u| (u * w, y + 0.08 * (1.0 - u * u))).collect();
    stroke(p, pl.poly(&band, false), pl.r * 0.2, c);
    stroke(p, pl.poly(&[(w * 0.55, y + 0.05), (w * 0.72, y + 0.36)], false), pl.r * 0.2, c);
}

pub(crate) fn draw_bow(p: &mut Painter, pl: &Place, base: Base, c: Rgba) {
    let (x, y) = match base {
        Base::Star => (0.68, -0.36),
        Base::Drop => (0.32, -0.42),
        Base::Wide => (0.56, -0.62),
        _ => (0.54, -0.68),
    };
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
fn half_width(base: Base, y: f32) -> f32 {
    let pts = outline(base);
    let ends = pts.iter().zip(pts.iter().cycle().skip(1));
    ends.filter(|(a, b)| (a.1 <= y) != (b.1 <= y))
        .map(|(a, b)| (a.0 + (b.0 - a.0) * (y - a.1) / (b.1 - a.1)).abs())
        .fold(0.0, f32::max)
}

fn head_top(base: Base) -> f32 {
    outline(base).iter().map(|q| q.1).fold(0.0, f32::min)
}

/// Where a hat sits: its height, and half its width.
fn hat_seat(base: Base) -> (f32, f32) {
    match base {
        Base::Round | Base::Ghost => (-0.76, 0.5),
        Base::Square => (-0.78, 0.5),
        Base::Wide => (-0.68, 0.52),
        Base::Heart => (-0.6, 0.5),
        Base::Drop => (-0.6, 0.4),
        Base::Star => (-0.68, 0.4),
    }
}

pub(crate) fn draw_top_hat(p: &mut Painter, pl: &Place, base: Base, c: Rgba) {
    let (y, w) = hat_seat(base);
    let top = y - 0.66;
    fill(p, pl.poly(&[(-w * 0.72, y), (-w * 0.82, top), (w * 0.82, top), (w * 0.72, y)], true), c);
    stroke(p, pl.poly(&[(-w * 1.3, y), (w * 1.3, y)], false), pl.r * 0.2, c);
}

pub(crate) fn draw_crown(p: &mut Painter, pl: &Place, base: Base, c: Rgba) {
    let (y, w) = hat_seat(base);
    let (y, top) = (y + 0.08, y - 0.58);
    let dip = y - 0.26;
    let pts =
        [(-w, y), (-w * 1.25, top), (-w * 0.5, dip), (0.0, top), (w * 0.5, dip), (w * 1.25, top), (w, y)];
    fill(p, pl.poly(&pts, true), c);
}

pub(crate) fn draw_headphones(p: &mut Painter, pl: &Place, base: Base, face_y: f32, c: Rgba) {
    let w = half_width(base, face_y).max(0.6) + 0.04;
    let top = head_top(base) - 0.1;
    let band: Vec<(f32, f32)> = (0..=16)
        .map(|i| i as f32 / 16.0 * PI)
        .map(|a| (-a.cos() * w, face_y + (top - face_y) * a.sin()))
        .collect();
    stroke(p, pl.poly(&band, false), pl.r * 0.16, c);
    for d in [-1.0, 1.0] {
        fill(p, pl.oval(w * d, face_y, 0.23, 0.36), c);
    }
}

pub(crate) fn draw_balloon(p: &mut Painter, pl: &Place, base: Base, c: Rgba) {
    let hand = (-half_width(base, 0.3) + 0.06, 0.3);
    stroke(p, pl.poly(&[hand, (-1.1, -0.1), (-1.06, -0.7)], false), (pl.r * 0.09).max(0.8), c);
    fill(p, pl.oval(-1.06, -0.96, 0.33, 0.4), c);
}

pub(crate) fn draw_eyepatch(p: &mut Painter, pl: &Place, base: Base, face_y: f32, gap: f32, c: Rgba) {
    // The strap clears the left eye, however wide open.
    let (up, down) = ((face_y - 0.6).max(head_top(base) + 0.14), face_y + 0.06);
    let strap = [(-half_width(base, up) + 0.05, up), (gap, face_y - 0.16), (half_width(base, down) - 0.05, down)];
    stroke(p, pl.poly(&strap, false), pl.r * 0.13, c);
    fill(p, pl.oval(gap, face_y, 0.29, 0.32), c);
}

pub(crate) fn draw_cape(p: &mut Painter, pl: &Place, c: Rgba) {
    let cape = [(-0.5, -0.4), (0.5, -0.4), (0.95, 0.1), (1.28, 0.98), (0.0, 0.86), (-1.28, 0.98), (-0.95, 0.1)];
    fill(p, pl.poly(&cape, true), c);
}

pub(crate) fn draw_flower(p: &mut Painter, pl: &Place, base: Base, skin: Rgba, c: Rgba) {
    // On the other side than the bow.
    let (x, y) = match base {
        Base::Star => (-0.62, -0.5),
        Base::Drop => (-0.42, -0.46),
        Base::Wide => (-0.64, -0.68),
        _ => (-0.6, -0.74),
    };
    for a in (0..5).map(|i| i as f32 / 5.0 * TAU) {
        fill(p, pl.oval(x + a.sin() * 0.25, y - a.cos() * 0.25, 0.19, 0.19), c);
    }
    fill(p, pl.oval(x, y, 0.14, 0.14), skin);
}

pub(crate) fn draw_headband(p: &mut Painter, pl: &Place, base: Base, face_y: f32, c: Rgba) {
    let y = (face_y - 0.48).max(head_top(base) + 0.2);
    let w = half_width(base, y).max(0.3) - 0.04;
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
        Some(Say::Question) => {
            p.text("?", x + 7.0, y + 8.0, 12.0, true, pal.attention);
        }
        Some(Say::Heart) => {
            let u = (secs(s.since, now) - LATE).clamp(0.0, 4.0) / 4.0;
            let pl = Place { cx: x + 10.0, cy: y + 8.0 - u * 7.0, r: 3.6, sx: 1.0, sy: 1.0, belly: 0.0 };
            fill(p, pl.poly(&outline(Base::Heart), true), pal.error.a((u * PI).sin()));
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

/// A running subagent in its panel row: a hopping duckling around (`x`, `cy`).
pub fn draw_duckling(p: &mut Painter, x: f32, cy: f32, t: f32) {
    let c = over(p.pal.background, p.pal.working, 0.8);
    let eye = p.pal.background;
    // Neighbors hop one after the other.
    let hop = ((t * 1.6 - cy * 0.02).fract() * PI).sin().abs() * 2.0;
    let y = cy + 1.2 - hop;
    p.circle(x, y, 3.4, c);
    p.circle(x - 0.3, y - 0.7, 0.6, eye);
    p.circle(x + 1.7, y - 0.7, 0.6, eye);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::animals::Animal;

    #[test]
    fn the_cast_has_distinct_names_and_bodies() {
        let names: std::collections::HashSet<_> = Species::all().map(Species::name).collect();
        let bodies: std::collections::HashSet<_> = Species::all().map(Species::body).collect();
        assert_eq!((names.len(), bodies.len()), (CAST.len(), CAST.len()));
    }

    #[test]
    fn outlines_are_measured_closed() {
        let pl = Place { cx: 0.0, cy: 0.0, r: 5.0, sx: 1.0, sy: 1.0, belly: 0.0 };
        let square = pl.poly(&[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)], true).unwrap();
        assert!((outline_len(&square) - 20.0).abs() < 0.01);
    }

    #[test]
    fn species_go_by_name() {
        let ghost = Species::by_name(" Ghost").unwrap();
        assert_eq!(serde_json::to_string(&ghost).unwrap(), "\"ghost\"");
        assert_eq!(serde_json::from_str::<Species>("\"ghost\"").unwrap(), ghost);
        let err = serde_json::from_str::<Species>("\"gohst\"").unwrap_err().to_string();
        assert!(err.contains("gohst") && err.contains("starfruit"), "{err}");
    }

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
    fn outlines_fit_a_dot() {
        for s in Species::all() {
            for (x, y) in outline(s.body().0) {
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
