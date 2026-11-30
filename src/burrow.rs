//! The burrow style: every session is a hole in the ground, and how far its animal has come out
//! says what the session is up to. Asleep shows the top of a head, working peeks over the rim,
//! done stands up, asking climbs out and waves, failed is feet in the air. The sky above shows the
//! 5 hour usage as one day.

use crate::animals::{Animal, Coat, Pen, cub, head, lower_half};
use crate::busy::Busy;
use crate::critters::{Accessory, Den, EGG_SECS, Eyes, LATE, LEAVE_SECS, Mouth, Pose, Scene, look, over, pose, secs, spring};
use crate::render::{Fonts, Painter, Palette, Rgba};
use crate::state::{Session, Status};
use crate::tiles;
use std::cell::RefCell;
use std::f32::consts::{PI, TAU};
use tiny_skia::{FillRule, Mask, PathBuilder, Pixmap, PixmapPaint, Transform};

const PIT: Rgba = Rgba::hex(0x0a0706);
const RIM: Rgba = Rgba::hex(0x6e8a5c);
const SOIL: Rgba = Rgba::hex(0x6b4a33);
/// Rim of a hole whose animal edits the same files as another.
pub(crate) const TOGETHER: Rgba = Rgba::hex(0xf9e2af);
const EARTH: Rgba = Rgba::hex(0x1f2d1c);
const GRASS: Rgba = Rgba::hex(0x4d6b3e);
const STICK: Rgba = Rgba::hex(0xe8dcc6);

/// Size of the badge of one at work, and where it is, in radii of its place.
const TOOL: f32 = 1.05;
const TOOL_X: f32 = 1.2;
const TOOL_Y: f32 = -0.05;
const THOUGHT_Y: f32 = -0.4;

/// How far the middle of the head is above the ground, in head radii.
const ASLEEP: f32 = -0.52;
const STUCK: f32 = 0.08;
const PEEK: f32 = 0.34;
const SEEN: f32 = 0.8;
const UP: f32 = 1.12;
const OUT: f32 = 1.62;
const GONE: f32 = -2.2;
/// Highest point an animal may reach.
const CEILING: f32 = 3.3;

/// Head radius of an animal in a place `r` in radius, and how far below its middle the ground is.
const HEAD: f32 = 8.0 / 9.0;
pub(crate) const GROUND: f32 = 0.95;

/// Where an animal of this session stands, and where it came from.
fn lifts(s: &Session) -> (f32, f32) {
    match s.status {
        Status::Idle => (SEEN, ASLEEP),
        Status::Working if s.quiet_since.is_some() => (PEEK, STUCK),
        Status::Working => (ASLEEP, PEEK),
        Status::Done if s.seen => (PEEK, SEEN),
        Status::Done => (PEEK, UP),
        Status::NeedsInput => (PEEK, OUT),
        Status::Error if s.limited => (PEEK, ASLEEP),
        Status::Error => (PEEK, PEEK),
    }
}

/// What of a session shows in how its animal is drawn.
struct Look {
    animal: Animal,
    worn: Accessory,
    status: Status,
    seen: bool,
    quiet: bool,
    /// Feet in the air.
    feet: bool,
    belly: f32,
    /// Young in front of it.
    cubs: usize,
    /// In the shade, as someone else calls.
    hush: bool,
    /// Someone else edits the same checkout.
    shares: bool,
    den: Option<Den>,
    /// How much of its task list is done.
    done: f32,
}

impl Look {
    fn of(s: &Session) -> Look {
        Look {
            animal: s.animal(),
            worn: s.critter.as_ref().map(|c| c.accessory).unwrap_or_default(),
            status: s.status,
            seen: s.seen,
            quiet: s.status == Status::Working && s.quiet_since.is_some(),
            feet: s.status == Status::Error && !s.limited,
            belly: s.pet.belly(),
            cubs: s.running_subagents().min(3),
            hush: false,
            shares: s.shares.is_some(),
            den: None,
            done: s.task_progress().map_or(0.0, |(done, total)| done as f32 / total as f32),
        }
    }

    /// Wants the user, who has not looked yet.
    fn calls(&self) -> bool {
        self.status.is_urgent() && !self.seen
    }

    /// Color of the sign it puts up, if it has something to say.
    fn sign(&self, pal: &Palette) -> Option<Rgba> {
        match self.status {
            Status::NeedsInput => Some(pal.attention),
            Status::Error if self.feet => Some(pal.error),
            Status::Done if !self.seen => Some(Rgba::hex(0xffffff)),
            _ => None,
        }
    }
}

/// Draw session `i`'s animal in its hole, in a place of radius `r` around (`cx`, `cy`).
#[allow(clippy::too_many_arguments)]
pub(crate) fn draw(p: &mut Painter, cx: f32, cy: f32, r: f32, i: usize, s: &Session, now: u64, t: f32, scene: &Scene) {
    let mut who = Look::of(s);
    let (head_r, gy) = (r * HEAD, cy + r * GROUND);
    if let Some(exit) = s.left {
        let e = (secs(exit.at, now) - LATE).max(0.0);
        let mut pose = Pose::still(if exit.dismissed { Eyes::Shut } else { Eyes::Happy });
        if !exit.dismissed {
            pose.mouth = Mouth::Smile;
        }
        // A last hop for one that is done for good, then down it goes and the hole closes.
        let hop = if exit.dismissed { 0.0 } else { 0.6 * ((e / 0.3).min(1.0) * PI).sin() };
        let down = ((e - if exit.dismissed { 0.0 } else { 0.25 }) / 0.4).clamp(0.0, 1.0);
        let from = lifts(s).1;
        let lift = from + hop + (GONE - from) * down * down;
        let hole = 1.0 - ((e - 0.6) / (LEAVE_SECS - LATE - 0.6)).clamp(0.0, 1.0);
        stand(p, cx, gy, head_r, &who, lift, hole, &pose, false, t);
        return;
    }
    let age = secs(s.started, now);
    if age < EGG_SECS {
        mound(p, cx, gy, head_r, age);
        return;
    }
    who.hush = scene.hush && !who.calls() && (s.status != Status::Done || s.seen);
    who.den = scene.den;
    let mut pose = pose(s, now, t);
    let e = secs(s.since, now) - LATE;
    let (from, to) = lifts(s);
    let mut lift = from + (to - from) * spring(e * 1.2);
    if age < EGG_SECS + 1.0 {
        lift = GONE + (lift - GONE) * spring(age - EGG_SECS);
    }
    // Hops and knocks go up from where it stands, breathing goes both ways.
    lift -= pose.dy * 0.6 + (pose.sy - 1.0) * 0.5;
    if matches!(pose.eyes, Eyes::Open | Eyes::Big) && s.quiet_since.is_none() {
        look(&mut pose, i, cx, gy - lift * head_r, scene, s.status == Status::NeedsInput);
    }
    stand(p, cx + pose.dx * r, gy, head_r, &who, lift, 1.0, &pose, true, t);
    for k in 0..who.cubs {
        let n = who.cubs as f32;
        let x = cx + (k as f32 - (n - 1.0) / 2.0) * head_r * 0.72;
        let hop = ((t * 1.6 + k as f32 * 0.3).fract() * PI).sin() * head_r * 0.14;
        let y = gy + head_r * 0.42 - hop;
        // Apart from each other and from their parent.
        p.circle(x, y, head_r * 0.38, EARTH);
        cub(p, who.animal, x, y, head_r * 0.3);
    }
}

/// Soil being pushed up where a session is about to appear.
fn mound(p: &mut Painter, cx: f32, gy: f32, r: f32, age: f32) {
    let u = age / EGG_SECS;
    let shake = (age * 22.0).sin() * 0.06 * u;
    let mut pen = Pen { p, x: cx + shake * r, y: gy, r, sx: 1.0, sy: 1.0, dim: 0.0 };
    let high = 0.15 + 0.5 * u;
    let hill: Vec<(f32, f32)> =
        (0..=20).map(|i| i as f32 / 20.0 * PI).map(|a| (-a.cos() * (0.5 + 0.5 * u), 0.1 - a.sin() * high)).collect();
    pen.poly(&hill, SOIL);
    for (x, at) in [(-0.45, 0.3), (0.1, 0.45), (0.5, 0.6)] {
        if u > at {
            let k = (u - at) / (1.0 - at);
            pen.oval(x * (1.0 + 0.6 * k), -high - 0.5 * (k * PI).sin(), 0.11, 0.11, SOIL);
        }
    }
}

/// An animal in its hole on the ground at (`gx`, `gy`), its head `lift` radii up.
#[allow(clippy::too_many_arguments)]
fn stand(
    p: &mut Painter,
    gx: f32,
    gy: f32,
    r: f32,
    s: &Look,
    lift: f32,
    hole: f32,
    pose: &Pose,
    here: bool,
    t: f32,
) {
    let pal = p.pal;
    let animal = s.animal;
    let Coat { main, dark, light, .. } = animal.coat();
    let dim = if s.quiet { 0.4 } else if s.hush { 0.36 } else { 0.0 };
    let asking = here && s.status == Status::NeedsInput;
    let feet = here && s.feet;
    let light_c = match s.status {
        Status::NeedsInput if here => Some(pal.attention),
        Status::Error if feet => Some(pal.error),
        _ => None,
    };
    let lift = lift.min(CEILING - animal.top());
    if let Some(c) = light_c.filter(|_| s.calls()) {
        beam(p, gx, gy, r, c, t);
    }
    let mut pen = Pen { p, x: gx, y: gy, r, sx: hole, sy: hole, dim: 0.0 };
    match s.den {
        // The first one digs it.
        Some(d) if d.from < d.left => {
            pen.x = (d.left + d.right) / 2.0;
            pen.oval(0.0, 0.06, wide(d, r), DEEP, PIT);
        }
        Some(_) => {}
        None => pen.oval(0.0, 0.06, 1.28, 0.34, PIT),
    }
    // What shows above ground and in the mouth of the hole, on a layer of its own.
    let (left, up, down) = (1.9 * r, (CEILING + 0.4) * r, 0.5 * r);
    let scale = p.scale;
    let (w, h) = ((2.0 * left * scale).ceil() as u32, ((up + down) * scale).ceil() as u32);
    let (Some(mut pix), Some(mut mask)) = (Pixmap::new(w.max(1), h.max(1)), Mask::new(w.max(1), h.max(1))) else { return };
    {
        let mut q = Painter { pix: &mut pix, scale, fonts: p.fonts, pal };
        // A full belly shows in the cheeks.
        let sx = pose.sx * (1.0 + 0.14 * s.belly);
        let mut pen = Pen { p: &mut q, x: left, y: up, r, sx, sy: 1.0, dim };
        if feet {
            pen.oval(0.0, 0.35, 0.95, 0.8, main);
            pen.oval(0.0, 0.5, 0.6, 0.5, light);
            let kick = if s.seen { 0.0 } else { (t * 4.0).sin() * 0.08 };
            let sole = if animal == Animal::Duck { dark } else { light };
            for d in [-1.0, 1.0] {
                pen.line(&[(0.42 * d, -0.2), (0.58 * d + kick, -1.02)], 0.4, main);
                pen.oval(0.62 * d + kick, -1.16, 0.36, 0.24, sole);
            }
        } else {
            if lift > 0.6 {
                pen.rounded(-0.82, -lift + 0.5, 1.64, 2.6, 0.6, main);
                pen.oval(0.0, -lift + 1.35, 0.52, 0.6, light);
            }
            if asking {
                let wave = if s.seen { 0.0 } else { (t * 9.0).sin() * 0.16 * (0.4 - pose.dy * 1.8) };
                pen.line(&[(0.72, -lift + 1.05), (1.34 + wave, -lift + 0.12)], 0.38, main);
                pen.oval(1.38 + wave, -lift - 0.02, 0.27, 0.27, light);
                pen.line(&[(-0.72, -lift + 1.05), (-1.05, -lift + 1.55)], 0.36, main);
            }
            let mut at = Pen { p: &mut *pen.p, x: left, y: up - lift * r, r, sx, sy: 1.0, dim };
            head(&mut at, animal, pose, s.worn);
        }
    }
    let rim = 0.06 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(0.0, 0.0);
    pb.line_to(2.0 * left, 0.0);
    pb.line_to(2.0 * left, up + rim);
    lower_half(left, up + rim, 1.24 * r * hole, 0.3 * r * hole).for_each(|(x, y)| pb.line_to(x, y));
    pb.line_to(0.0, up + rim);
    pb.close();
    if let Some(path) = pb.finish() {
        mask.fill_path(&path, FillRule::Winding, true, Transform::from_scale(scale, scale));
        pix.apply_mask(&mask);
    }
    let (x, y) = (((gx - left) * scale).round() as i32, ((gy - up) * scale).round() as i32);
    p.pix.draw_pixmap(x, y, pix.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
    let mut pen = Pen { p, x: gx, y: gy, r, sx: hole, sy: hole, dim };
    if here && !feet && s.cubs == 0 && (0.2..1.4).contains(&lift) {
        let paw = if animal == Animal::Owl { Rgba::hex(0xf2a33a) } else { light };
        [-0.82, 0.82].into_iter().for_each(|x| pen.oval(x, 0.06, 0.3, 0.2, paw));
    }
    pen.dim = 0.0;
    if let Some(c) = s.sign(&pal).filter(|_| here) {
        // Held up by one that asks, put up beside the others.
        let (x, y) = match s.status {
            Status::NeedsInput => {
                let wave = if s.seen { 0.0 } else { (t * 9.0).sin() * 0.16 * (0.4 - pose.dy * 1.8) };
                (1.3 + wave, -(lift + 0.5).min(CEILING - 0.65))
            }
            Status::Error => (1.22, -1.5),
            _ => (1.28, -(lift * 0.55 + 0.3)),
        };
        pen.line(&[(1.3, if asking { -lift } else { 0.05 }), (x, y)], 0.16, STICK);
        tiles::sign(pen.p, gx + x * r, gy + y * r, r * 0.52, s.status, c);
    }
    let rim = light_c.unwrap_or(if s.shares { TOGETHER } else { RIM });
    if let Some(d) = s.den {
        let mid = ((d.left + d.right) / 2.0 - gx) / r;
        let part = (d.from - gx) / r..=(d.to - gx) / r;
        let front: Vec<(f32, f32)> = arc(mid, wide(d, r), DEEP, 1.0).filter(|(x, _)| part.contains(x)).collect();
        pen.line(&front, 0.2, rim);
    } else if hole > 0.1 {
        let front = |part: f32| arc(0.0, 1.28, 0.34, part).collect::<Vec<_>>();
        pen.line(&front(1.0), 0.2, rim);
        if s.done > 0.0 && light_c.is_none() && !s.shares {
            pen.line(&front(s.done), 0.22, pal.done);
        }
    }
}

/// How deep a hole for several looks, and how far it reaches from its middle, in head radii.
const DEEP: f32 = 0.4;

fn wide(d: Den, r: f32) -> f32 {
    1.28 + (d.right - d.left) / 2.0 / r
}

/// The front of a hole's rim, or the first `part` of it from the left.
fn arc(x: f32, rx: f32, ry: f32, part: f32) -> impl Iterator<Item = (f32, f32)> {
    let (from, to) = (15.0 / 16.0, 15.0 / 16.0 - 14.0 / 16.0 * part);
    (0..=40).map(move |i| (from + (to - from) * i as f32 / 40.0) * PI).map(move |a| (x + a.cos() * rx, 0.06 + a.sin() * ry))
}

/// What one at work is busy with, on a stick beside it like the other signs, or in a thought.
pub(crate) fn tool(p: &mut Painter, cx: f32, cy: f32, r: f32, t: f32, what: Busy) {
    let k = r / 9.0 * TOOL;
    let x = cx + r * TOOL_X;
    let thought = matches!(what, Busy::Think | Busy::Quiet);
    let y = cy + r * if thought { THOUGHT_Y } else { TOOL_Y };
    if !thought {
        let foot = cy + r * GROUND;
        p.rrect(x - r * 0.07, y, r * 0.14, foot - y, r * 0.07, Some(STICK), None);
    }
    crate::busy::draw(p, x, y, k, t, what, -1.0);
}

/// Light from above on one that calls.
fn beam(p: &mut Painter, gx: f32, gy: f32, r: f32, c: Rgba, t: f32) {
    let glow = 0.3 + 0.1 * (t * 3.4).sin();
    for (wide, a) in [(1.0, 0.7), (0.72, 1.0)] {
        let mut pen = Pen { p, x: gx, y: gy, r, sx: wide, sy: 1.0, dim: 0.0 };
        pen.shade(&[(-0.9, -CEILING - 0.1), (0.9, -CEILING - 0.1), (1.62, 0.1), (-1.62, 0.1)], c.a(glow * a));
    }
}

/// How much of the plan is used, as the sky shows it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Sky {
    /// Nothing known: an even light.
    Plain,
    /// From sunrise at 0 to dusk at 1, in changing colors or not.
    Day { used: f32, levels: bool },
    /// The limit is hit.
    Night,
}

/// Colors at the top and bottom of the sky over a day.
const DAY: [(f32, u32, u32); 5] = [
    (0.0, 0x2b4a6b, 0x3f6f86),
    (0.45, 0x27567a, 0x4a8595),
    (0.75, 0x4b3a67, 0x8a5a5f),
    (0.92, 0x2a2348, 0x5a3550),
    (1.0, 0x0d1024, 0x171a33),
];

impl Sky {
    fn colors(self) -> (Rgba, Rgba) {
        let u = match self {
            Sky::Plain | Sky::Day { levels: false, .. } => 0.2,
            Sky::Day { used, .. } => used.clamp(0.0, 0.98),
            Sky::Night => 1.0,
        };
        let i = DAY.iter().rposition(|d| d.0 <= u).unwrap_or(0).min(DAY.len() - 2);
        let (a, b) = (DAY[i], DAY[i + 1]);
        let k = (u - a.0) / (b.0 - a.0);
        (over(Rgba::hex(a.1), Rgba::hex(b.1), k), over(Rgba::hex(a.2), Rgba::hex(b.2), k))
    }
}

pub(crate) const CORNER: f32 = 11.0;

/// All that a landscape looks like, but for the stars that twinkle at night.
#[derive(Clone, PartialEq)]
struct View {
    scale: f32,
    size: (f32, f32),
    long: f32,
    sky: Sky,
    middle: f32,
    r: f32,
    rows: Option<Vec<f32>>,
    hush: bool,
}

/// The pill's and the panel's, which are both drawn while one turns into the other.
const VIEWS: usize = 2;

thread_local! {
    /// Landscapes as last drawn, the latest first: they stand still while the animals move.
    static DRAWN: RefCell<Vec<(View, Pixmap)>> = const { RefCell::new(Vec::new()) };
}

/// The pill as a landscape, `w` x `h`, its animals taking up the first `long` along it: sky, sun or
/// moon, hills, and the ground the holes are in, or with `rows` (the middles of the places down a
/// column, `r` in radius) a ledge for each but the last, which stands on the ground. `at` is its
/// top left corner in `p`.
#[allow(clippy::too_many_arguments)]
pub(crate) fn landscape(p: &mut Painter, at: (f32, f32), size: (f32, f32), long: f32, sky: Sky, middle: f32, r: f32, rows: Option<&[f32]>, t: f32, alpha: f32, hush: bool) {
    let scale = p.scale;
    let view = View { scale, size, long, sky, middle, r, rows: rows.map(<[f32]>::to_vec), hush };
    let paint = PixmapPaint { opacity: alpha, ..PixmapPaint::default() };
    let (x, y) = ((at.0 * scale).round() as i32, (at.1 * scale).round() as i32);
    let mut show = |pix: &Pixmap| p.pix.draw_pixmap(x, y, pix.as_ref(), &paint, Transform::identity(), None);
    if sky == Sky::Night {
        if let Some(pix) = scenery(&view, p.fonts, p.pal, t) {
            show(&pix);
        }
        return;
    }
    DRAWN.with_borrow_mut(|drawn| {
        match drawn.iter().position(|(v, _)| *v == view) {
            Some(i) => drawn[..=i].rotate_right(1),
            None => {
                let Some(pix) = scenery(&view, p.fonts, p.pal, t) else { return };
                drawn.insert(0, (view, pix));
                drawn.truncate(VIEWS);
            }
        }
        show(&drawn[0].1);
    });
}

fn scenery(view: &View, fonts: &mut Fonts, pal: Palette, t: f32) -> Option<Pixmap> {
    let &View { scale, size: (w, h), long, sky, middle, r, hush, .. } = view;
    let rows = view.rows.as_deref();
    let (pw, ph) = ((w * scale).ceil() as u32 + 1, (h * scale).ceil() as u32 + 1);
    let (mut pix, mut mask) = (Pixmap::new(pw, ph)?, Mask::new(pw, ph)?);
    {
        let mut q = Painter { pix: &mut pix, scale, fonts, pal };
        let (top, bottom) = sky.colors();
        // A column's sky ends at the ground under its last animal.
        let floor = |mid: f32| mid + r * GROUND - 0.5;
        let sky_h = rows.and_then(|rows| rows.last()).map_or(h, |&mid| floor(mid));
        let bands = sky_h.ceil() as usize;
        for i in 0..bands {
            let c = over(top, bottom, i as f32 / bands as f32);
            q.rrect(0.0, i as f32, w, 1.0 + 0.5 / scale, 0.0, Some(c), None);
        }
        match sky {
            Sky::Night => {
                for i in 0..(w.max(sky_h) / 8.0) as usize {
                    let (x, y) = (i as f32 * 37.0 % w, (i as f32 * 13.0) % (sky_h - 14.0).max(1.0) + 3.0);
                    q.rrect(x.floor(), y.floor(), 1.0, 1.0, 0.0, Some(Rgba(255, 255, 255, 0.4 + 0.35 * (t * 2.0 + i as f32).sin())), None);
                }
                orb(&mut q, sky, sky_h, long);
            }
            Sky::Day { .. } => orb(&mut q, sky, sky_h, long),
            Sky::Plain => {}
        }
        let ground = floor(middle);
        match rows {
            None => {
                let mut pb = PathBuilder::new();
                pb.move_to(0.0, ground - 2.5);
                pb.quad_to(w * 0.3, ground - 8.5, w * 0.55, ground - 2.5);
                pb.quad_to(w * 0.8, ground - 6.5, w, ground - 3.5);
                pb.line_to(w, h);
                pb.line_to(0.0, h);
                pb.close();
                if let Some(path) = pb.finish() {
                    q.fill_shape(&path, over(bottom, Rgba::hex(0x0c120c), 0.55));
                }
                q.rrect(0.0, ground, w, h - ground, 0.0, Some(EARTH), None);
                q.rrect(0.0, ground, w, 1.1, 0.0, Some(GRASS), None);
            }
            // A ledge sticking out of the cliff for each animal but the last, which is on the ground.
            Some(rows) => {
                if let Some((last, ledges)) = rows.split_last() {
                    for &mid in ledges {
                        let y = floor(mid);
                        q.rrect(3.0, y + 2.0, w - 6.0, 3.5, 1.75, Some(Rgba(0, 0, 0, 0.22)), None);
                        ledge(&mut q, 2.0, y, w - 2.0);
                    }
                    let y = floor(*last);
                    q.rrect(0.0, y, w, h - y, 0.0, Some(EARTH), None);
                    q.rrect(0.0, y, w, 1.1, 0.0, Some(GRASS), None);
                }
            }
        }
        if hush {
            q.rrect(0.0, 0.0, w, h, 0.0, Some(Rgba(8, 8, 18, 0.45)), None);
        }
    }
    let mut pb = PathBuilder::new();
    let (x0, y0, x1, y1, c) = (0.5, 0.5, w - 0.5, h - 0.5, CORNER.min(w / 2.0));
    pb.move_to(x0 + c, y0);
    for (x, y, a) in [(x1 - c, y0 + c, -0.25), (x1 - c, y1 - c, 0.0), (x0 + c, y1 - c, 0.25), (x0 + c, y0 + c, 0.5)] {
        for i in 0..=8 {
            let a = (a + i as f32 / 8.0 * 0.25) * TAU;
            pb.line_to(x + a.cos() * c, y + a.sin() * c);
        }
    }
    pb.close();
    if let Some(path) = pb.finish() {
        mask.fill_path(&path, FillRule::Winding, true, Transform::from_scale(scale, scale));
        pix.apply_mask(&mask);
    }
    Some(pix)
}

const SUN: f32 = 3.4;

fn sun_color(used: f32) -> Rgba {
    if used > 0.8 { Rgba::hex(0xff9a5a) } else { Rgba::hex(0xffdf8a) }
}

/// Where the sun is, so much of the way over the first `long` of the sky.
fn on_course(u: f32, long: f32) -> (f32, f32) {
    let u = u.clamp(0.0, 1.0);
    (7.0 + (long - 14.0) * u, 6.5 + (u - 0.45).abs() * 9.0)
}

/// The sun over what stands in front of the sky, and a ring where it would be had it kept `pace`
/// with the time.
pub(crate) fn sun(p: &mut Painter, sky: Sky, pace: Option<f32>, long: f32, alpha: f32) {
    let Sky::Day { used, .. } = sky else { return };
    if let Some(pace) = pace {
        let (x, y) = on_course(pace, long);
        p.ring(x, y, SUN + 0.1, 1.0, Rgba(255, 255, 255, alpha));
    }
    let (x, y) = on_course(used, long);
    p.circle(x, y, SUN, sun_color(used).a(alpha));
}

/// The sun or moon of a landscape whose sky is `h` high, crossing the first `long` of it.
pub(crate) fn orb(p: &mut Painter, sky: Sky, h: f32, long: f32) {
    let (top, bottom) = sky.colors();
    match sky {
        Sky::Night => {
            let (x, y) = (long - 12.0, 8.0);
            p.circle(x, y, 4.0, Rgba::hex(0xf2ecd0));
            p.circle(x + 1.8, y - 1.0, 3.4, over(top, bottom, 8.0 / h));
        }
        Sky::Day { used, .. } => {
            let (x, y) = on_course(used, long);
            p.circle(x, y, 6.5, Rgba(255, 214, 120, 0.22));
            p.circle(x, y, SUN, sun_color(used));
        }
        Sky::Plain => {}
    }
}

/// A ledge of earth from `x0` to `x1` with grass on top at `y`, rounded at the ends.
pub(crate) fn ledge(p: &mut Painter, x0: f32, y: f32, x1: f32) {
    p.rrect(x0, y, x1 - x0, 4.5, 2.25, Some(EARTH), None);
    p.rrect(x0, y, x1 - x0 - 1.0, 1.1, 0.55, Some(GRASS), None);
}

/// The landscape's edge.
pub(crate) fn border(p: &mut Painter, w: f32, h: f32, c: Rgba, width: f32) {
    let i = width / 2.0;
    p.rrect(i, i, w - 2.0 * i, h - 2.0 * i, CORNER - i, None, Some((c, width)));
}

/// A fox in its hole on a 64 px square.
pub(crate) fn icon(p: &mut Painter) {
    p.rrect(0.0, 0.0, 64.0, 64.0, 15.0, Some(Rgba::hex(0x3f7f95)), None);
    p.rrect(0.0, 40.0, 64.0, 24.0, 15.0, Some(EARTH), None);
    p.rrect(0.0, 46.0, 64.0, 3.0, 0.0, Some(GRASS), None);
    p.rrect(0.0, 40.0, 64.0, 6.0, 0.0, Some(Rgba::hex(0x3f7f95)), None);
    let who = Look {
        animal: Animal::Fox,
        worn: Accessory::Plain,
        status: Status::Working,
        seen: false,
        quiet: false,
        feet: false,
        belly: 0.0,
        cubs: 0,
        hush: false,
        shares: false,
        den: None,
        done: 0.0,
    };
    stand(p, 32.0, 47.0, 20.0, &who, 0.5, 1.0, &Pose::still(Eyes::Open), true, 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sky_darkens_over_the_day() {
        let light = |sky: Sky| {
            let (a, b) = sky.colors();
            [a, b].iter().map(|c| c.0 as u32 + c.1 as u32 + c.2 as u32).sum::<u32>()
        };
        let at = |used| light(Sky::Day { used, levels: true });
        assert!(at(0.45) > at(0.9) && at(0.9) > light(Sky::Night));
        // One steady color with levels off, whatever is used.
        let flat = |used| Sky::Day { used, levels: false }.colors();
        assert_eq!(flat(0.1), flat(0.99));
        // Off the scale is fine.
        assert_eq!(Sky::Day { used: 3.0, levels: true }.colors(), Sky::Day { used: 0.98, levels: true }.colors());
    }
}
