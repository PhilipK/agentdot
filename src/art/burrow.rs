//! The burrow style: every session is a hole in the ground, and how far its animal has come out
//! says what the session is up to. Asleep shows the top of a head, working peeks over the rim,
//! done stands up, asking climbs out and waves, failed is feet in the air. The sky above shows the
//! 5 hour usage as one day.

use super::head::{Coat, Pen, WHITE, cub, head, lower_half, young};
use super::meadow::{self, Meadow};
use super::pose::{EGG_SECS, Eyes, LATE, Mouth, Pose, brings, flesh_out, leave_secs, phase, pose, secs, spring, watch};
use super::{Den, Figure, Light, Scene, over, prop, tiles};
use crate::cast::{Accessory, Animal};
use crate::render::{Fonts, Painter, Palette, Rgba};
use crate::session::{Busy, Session, Status, Stood};
use std::cell::RefCell;
use std::f32::consts::{PI, TAU};
use tiny_skia::{
    BlendMode, FillRule, GradientStop, LinearGradient, Mask, Paint, PathBuilder, Pixmap, PixmapPaint, Point,
    SpreadMode, Transform,
};

const PIT: Rgba = Rgba::hex(0x0a0706);
const RIM: Rgba = Rgba::hex(0x6e8a5c);
const SOIL: Rgba = Rgba::hex(0x6b4a33);
/// Rim of a hole whose animal edits the same files as another.
pub(crate) const TOGETHER: Rgba = Rgba::hex(0xf9e2af);
const EARTH: Rgba = Rgba::hex(0x1f2d1c);
/// Earth in a landscape with more to it.
const LOAM: Rgba = Rgba::hex(0x2a3f22);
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
/// Drawn large, one asleep has its chin on the rim, one at work is up far enough to hold things, and
/// one that failed hangs over the edge.
const DOZE: f32 = 0.0;
const HOLD: f32 = 0.6;
const HANG: f32 = 0.5;
/// Up to wave goodbye.
const WAVE: f32 = 1.4;
/// Highest point an animal may reach.
const CEILING: f32 = 3.3;

/// Head radius of an animal in a place `r` in radius, and how far below its middle the ground is.
const HEAD: f32 = 8.0 / 9.0;
pub(crate) const GROUND: f32 = 0.95;

/// How far up an animal stands.
fn lift_of(s: Stood, fine: bool) -> f32 {
    let (rest, work) = if fine { (DOZE, HOLD) } else { (ASLEEP, PEEK) };
    match s.status {
        Status::Idle => rest,
        Status::Working => work,
        Status::Done if s.seen => SEEN,
        Status::Done => UP,
        Status::NeedsInput => OUT,
        Status::Error if s.limited => rest,
        Status::Error if fine => HANG,
        Status::Error => PEEK,
    }
}

/// Where an animal of this session stands, and where it came from.
fn lifts(s: &Session, fine: bool) -> (f32, f32) {
    let before = |status| Stood { status, seen: true, limited: false };
    // What it did last is not known after a restart: most likely this.
    let was = s.was.unwrap_or(before(match s.status {
        Status::Idle => Status::Done,
        Status::Working => Status::Idle,
        _ => Status::Working,
    }));
    let stuck = s.status == Status::Working && s.quiet_since.is_some();
    (lift_of(was, fine), if stuck { STUCK } else { lift_of(s.stands(), fine) })
}

/// What of a session shows in how its animal is drawn.
struct Who {
    animal: Animal,
    worn: Accessory,
    status: Status,
    seen: bool,
    quiet: bool,
    /// Failed: feet in the air, or dizzy where there is room for a face.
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
    /// Large enough for all of the following.
    fine: bool,
    /// What it works with, in its paws, and how far up that is.
    held: Option<(Busy, f32)>,
    light: Option<Light>,
    /// Waving goodbye.
    waving: bool,
    /// How far the snail has come while it is stuck, 0 to 1.
    snail: f32,
}

/// The snail is past the hole after this many secs.
const SNAIL_SECS: f32 = 40.0 * 60.0;

impl Who {
    fn of(s: &Session) -> Who {
        Who {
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
            fine: false,
            held: None,
            light: None,
            waving: false,
            snail: 0.0,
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
            Status::Done if !self.seen => Some(WHITE),
            _ => None,
        }
    }
}

/// Draw a session's animal in its hole.
pub(crate) fn draw(p: &mut Painter, f: &Figure, scene: &Scene) {
    let &Figure { s, i, x: cx, y: cy, r, now, t } = f;
    let mut who = Who::of(s);
    let (head_r, gy) = (r * HEAD, cy + r * GROUND);
    let fine = scene.detail;
    (who.fine, who.light) = (fine, scene.light);
    if let Some(exit) = s.left {
        let e = (secs(exit.at, now) - LATE).max(0.0);
        let mut pose = Pose::still(if exit.dismissed { Eyes::Shut } else { Eyes::Happy });
        if !exit.dismissed {
            pose.mouth = Mouth::Smile;
        }
        // A last hop for one that is done for good, then down it goes and the hole closes.
        let hop = if exit.dismissed { 0.0 } else { 0.6 * ((e / 0.3).min(1.0) * PI).sin() };
        let from = lifts(s, fine).1;
        let secs_left = leave_secs(&exit) - LATE;
        if exit.waves && fine {
            // Up for a wave first, and a flower where it lived.
            let up = spring(e * 1.2) * (1.0 - ((e - 1.2) / 0.4).clamp(0.0, 1.0).powi(2));
            let down = ((e - 1.2) / 0.4).clamp(0.0, 1.0);
            let lift = from + (WAVE.max(from) - from) * up + (GONE - from) * down * down;
            let hole = 1.0 - ((e - 1.6) / 0.3).clamp(0.0, 1.0);
            who.waving = e < 1.4;
            (pose.fine, pose.blush, pose.ears) = (true, 1.0, (-0.1, -0.1));
            stand(p, cx, gy, head_r, &who, lift, hole, &pose, false, t);
            let up = ((e - 1.7) / 0.5).clamp(0.0, 1.0) * ((secs_left - e) / 0.35).clamp(0.0, 1.0);
            if up > 0.0 {
                meadow::keepsake(p, (cx, gy + 0.6), who.animal, up);
            }
            return;
        }
        let down = ((e - if exit.dismissed { 0.0 } else { 0.25 }) / 0.4).clamp(0.0, 1.0);
        let lift = from + hop + (GONE - from) * down * down;
        let hole = 1.0 - ((e - 0.6) / (secs_left - 0.6)).clamp(0.0, 1.0);
        stand(p, cx, gy, head_r, &who, lift, hole, &pose, false, t);
        return;
    }
    let age = secs(s.started, now);
    if age < EGG_SECS {
        mound(p, cx, gy, head_r, age);
        return;
    }
    let listens = s.walkie == Some(crate::session::Walk::Listening);
    who.hush = scene.hush && !who.calls() && !listens && (s.status != Status::Done || s.seen);
    who.den = scene.den;
    let mut pose = pose(s, now, t);
    if fine {
        flesh_out(&mut pose, s, now, t, true);
        pose.sun = scene.light.map_or(0.0, |l| ((l.x - cx) / 30.0).clamp(-1.0, 1.0));
        let works = s.status == Status::Working && age >= EGG_SECS + 1.0;
        who.held = works.then(|| s.seen_at(now)).filter(|h| prop::can_hold(h.0));
        who.snail = s.quiet_since.map_or(0.0, |q| secs(q, now) / SNAIL_SECS);
    }
    let e = secs(s.since, now) - LATE;
    let (from, to) = lifts(s, fine);
    let mut lift = from + (to - from) * spring(e * 1.2);
    if age < EGG_SECS + 1.0 {
        lift = GONE + (lift - GONE) * spring(age - EGG_SECS);
    }
    // Hops and knocks go up from where it stands, breathing goes both ways.
    lift -= pose.dy * 0.6 + (pose.sy - 1.0) * 0.5;
    if matches!(pose.eyes, Eyes::Open | Eyes::Big) && s.quiet_since.is_none() {
        watch(&mut pose, i, cx, gy - lift * head_r, scene, s.status == Status::NeedsInput);
    }
    stand(p, cx + pose.dx * r, gy, head_r, &who, lift, 1.0, &pose, true, if fine { t + phase(&s.id) * 4.0 } else { t });
    if fine {
        litter(p, f, &who, head_r, gy);
        return;
    }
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

/// Its young on either side of it, and those that come running with what they found.
fn litter(p: &mut Painter, f: &Figure, who: &Who, r: f32, gy: f32) {
    let &Figure { s, x, now, t, .. } = f;
    let back = s.subagents.iter().filter_map(|a| brings(a, now));
    let all = std::iter::repeat_n(None, who.cubs).chain(back.map(Some)).take(3);
    for (k, found) in all.enumerate() {
        let (dx, dy) = [(-1.12, 0.3), (1.12, 0.3), (0.0, 0.5)][k];
        let hop = match found {
            None => ((t * 1.6 + k as f32 * 0.3).fract() * PI).sin() * 0.14,
            Some(u) => (u * PI).sin() * 0.55,
        };
        let (cx, cy) = (x + dx * r, gy + (dy - hop) * r);
        p.circle(cx, cy, r * 0.44, EARTH);
        young(p, who.animal, cx, cy, r * 0.37, (t * 0.3 + k as f32 * 0.31).fract() < 0.05);
        if found.is_some() {
            let mut pen = Pen { p, x: cx, y: cy, r, sx: 1.0, sy: 1.0, dim: 0.0, turn: Transform::identity() };
            prop::acorn(&mut pen, 0.0, -0.36 - who.animal.top() * 0.2);
        }
    }
}

/// Soil being pushed up where a session is about to appear.
fn mound(p: &mut Painter, cx: f32, gy: f32, r: f32, age: f32) {
    let u = age / EGG_SECS;
    let shake = (age * 22.0).sin() * 0.06 * u;
    let mut pen = Pen { p, x: cx + shake * r, y: gy, r, sx: 1.0, sy: 1.0, dim: 0.0, turn: Transform::identity() };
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
fn stand(p: &mut Painter, gx: f32, gy: f32, r: f32, s: &Who, lift: f32, hole: f32, pose: &Pose, here: bool, t: f32) {
    let pal = p.pal;
    let animal = s.animal;
    let Coat { main, dark, light, .. } = animal.coat();
    let dim = if s.quiet {
        0.4
    } else if s.hush {
        0.36
    } else {
        0.0
    };
    let asking = here && s.status == Status::NeedsInput;
    let (feet, dizzy) = (here && s.feet && !s.fine, here && s.feet && s.fine);
    let light_c = match s.status {
        Status::NeedsInput if here => Some(pal.attention),
        Status::Error if feet || dizzy => Some(pal.error),
        _ => None,
    };
    let lift = lift.min(CEILING - animal.top());
    if let Some(c) = light_c.filter(|_| s.calls()) {
        beam(p, gx, gy, r, c, t);
    }
    let mut pen = Pen { p, x: gx, y: gy, r, sx: hole, sy: hole, dim: 0.0, turn: Transform::identity() };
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
    let (Some(mut pix), Some(mut mask)) = (Pixmap::new(w.max(1), h.max(1)), Mask::new(w.max(1), h.max(1))) else {
        return;
    };
    {
        let mut q = Painter { pix: &mut pix, scale, fonts: p.fonts, pal };
        // A full belly shows in the cheeks.
        let sx = pose.sx * (1.0 + 0.14 * s.belly);
        let mut pen = Pen { p: &mut q, x: left, y: up, r, sx, sy: 1.0, dim, turn: Transform::identity() };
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
            // Large ones work right at that height, where it must not come and go.
            if s.fine || lift > 0.6 {
                pen.rounded(-0.82, -lift + 0.5, 1.64, 2.6, 0.6, main);
                pen.oval(0.0, -lift + 1.35, 0.52, 0.6, light);
            }
            if asking || s.waving {
                let wave = if s.seen && asking {
                    0.0
                } else {
                    (t * 9.0).sin() * 0.16 * (if s.waving { 1.0 } else { 0.4 - pose.dy * 1.8 })
                };
                pen.line(&[(0.72, -lift + 1.05), (1.34 + wave, -lift + 0.12)], 0.38, main);
                pen.oval(1.38 + wave, -lift - 0.02, 0.27, 0.27, light);
                pen.line(&[(-0.72, -lift + 1.05), (-1.05, -lift + 1.55)], 0.36, main);
            }
            let mut at =
                Pen { p: &mut *pen.p, x: left, y: up - lift * r, r, sx, sy: 1.0, dim, turn: Transform::identity() };
            head(&mut at, animal, pose, s.worn);
            if let Some((what, part)) = s.held {
                // Up out of the hole with its head, and down into it.
                let below = (1.0 - part * (2.0 - part)) * 0.9 + (HOLD - lift).max(0.0);
                let mut pen = Pen {
                    p: &mut q,
                    x: left,
                    y: up + below * r,
                    r,
                    sx: 1.0,
                    sy: 1.0,
                    dim,
                    turn: Transform::identity(),
                };
                prop::draw(&mut pen, animal, what, lift, pose, pal.working.a(1.0), t);
            }
        }
    }
    if let Some(light) = s.light.filter(|_| s.fine && !feet) {
        let way = ((light.x - gx) / 30.0).clamp(-1.0, 1.0);
        sunlight(&mut pix, (left * scale, (up - lift * r) * scale), r * scale, way, light.strength * (1.0 - dim));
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
    let mut pen = Pen { p, x: gx, y: gy, r, sx: hole, sy: hole, dim, turn: Transform::identity() };
    let paw = if animal == Animal::Owl { Rgba::hex(0xf2a33a) } else { light };
    // Not let go of the rim on the way up.
    let low = if s.fine && !s.quiet { -0.2 } else { 0.2 };
    if here && s.fine && pose.eyes == Eyes::Shut {
        // Its chin on them.
        [-0.5, 0.5].into_iter().for_each(|x| pen.oval(x, 0.14, 0.3, 0.2, paw));
    } else if here && !feet && (s.fine || s.cubs == 0) && s.held.is_none() && (low..1.4).contains(&lift) {
        // Further out on one that is low, clear of its eyes.
        let x = 0.82 + if s.fine { (0.3 - lift).clamp(0.0, 0.3) * 0.7 } else { 0.0 };
        [-x, x].into_iter().for_each(|x| pen.oval(x, 0.06, 0.3, 0.2, paw));
    }
    pen.dim = 0.0;
    if let Some(c) = s.sign(&pal).filter(|_| here) {
        // Held up by one that asks, put up beside the others.
        let (x, y) = match s.status {
            Status::NeedsInput => {
                let wave = if s.seen { 0.0 } else { (t * 9.0).sin() * 0.16 * (0.4 - pose.dy * 1.8) };
                (1.3 + wave, -(lift + 0.5).min(CEILING - 0.65))
            }
            Status::Error => (if dizzy { 1.5 } else { 1.22 }, -1.5),
            _ => (1.28, -(lift * 0.55 + 0.3)),
        };
        pen.line(&[(1.3, if asking { -lift } else { 0.05 }), (x, y)], 0.16, STICK);
        tiles::sign(pen.p, gx + x * r, gy + y * r, r * 0.52, s.status, c);
    }
    if dizzy {
        // Stars going round its head.
        let top = -lift - animal.top() * 0.8;
        for a in (0..3).map(|k| pose.spin * 0.8 + k as f32 / 3.0 * TAU) {
            pen.star(a.cos() * 0.85, top + a.sin() * 0.22, 0.2, 5, Rgba::hex(0xffe07a));
        }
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
    if here && s.fine && pose.eyes == Eyes::Shut && !s.hush {
        // A bubble on its nose that comes and goes with its breath.
        let q = 0.15 + 0.11 * (0.5 + 0.5 * (t * 1.5).sin());
        pen.blot(0.34, 0.2 - lift, q, q, Rgba(200, 232, 255, 0.6));
        pen.blot(0.34 - q * 0.3, 0.2 - lift - q * 0.35, q * 0.24, q * 0.24, WHITE);
    }
    if here && s.fine && s.quiet {
        prop::snail(&mut pen, s.snail);
    }
}

/// Light on the side of what is in `pix` that faces the sun, `way` to the right of it, and shade on the
/// other, around a head at `mid` and `r` in radius. All in device px.
fn sunlight(pix: &mut Pixmap, mid: (f32, f32), r: f32, way: f32, strength: f32) {
    let stop = |at: f32, c: Rgba, a: f32| GradientStop::new(at, c.a(a * strength).color());
    let (sun, shade) = (Rgba(255, 244, 205, 1.0), Rgba(20, 14, 50, 1.0));
    let stops = vec![stop(0.0, sun, 0.4), stop(0.36, sun, 0.0), stop(0.6, shade, 0.0), stop(1.0, shade, 0.32)];
    let from = Point::from_xy(mid.0 + way * r, mid.1 - 0.85 * r);
    let to = Point::from_xy(mid.0 - way * 0.95 * r, mid.1 + 0.95 * r);
    let Some(shader) = LinearGradient::new(from, to, stops, SpreadMode::Pad, Transform::identity()) else { return };
    let paint = Paint { shader, blend_mode: BlendMode::SourceAtop, ..Paint::default() };
    let (w, h) = (pix.width() as f32, pix.height() as f32);
    if let Some(all) = tiny_skia::Rect::from_xywh(0.0, 0.0, w, h) {
        pix.fill_rect(all, &paint, Transform::identity(), None);
    }
}

/// Where a bubble over the head of one drawn large starts.
pub(crate) fn over_head(f: &Figure) -> (f32, f32) {
    let r = f.r * HEAD;
    let lift = lifts(f.s, true).1 + f.s.animal().top() * 0.7;
    (f.x, f.y + f.r * GROUND - lift * r)
}

/// How deep a hole for several looks, and how far it reaches from its middle, in head radii.
const DEEP: f32 = 0.4;

fn wide(d: Den, r: f32) -> f32 {
    1.28 + (d.right - d.left) / 2.0 / r
}

/// The front of a hole's rim, or the first `part` of it from the left.
fn arc(x: f32, rx: f32, ry: f32, part: f32) -> impl Iterator<Item = (f32, f32)> {
    let (from, to) = (15.0 / 16.0, 15.0 / 16.0 - 14.0 / 16.0 * part);
    (0..=40)
        .map(move |i| (from + (to - from) * i as f32 / 40.0) * PI)
        .map(move |a| (x + a.cos() * rx, 0.06 + a.sin() * ry))
}

/// What one at work is busy with, on a stick beside it like the other signs, or in a thought.
pub(super) fn tool(p: &mut Painter, cx: f32, cy: f32, r: f32, t: f32, what: Busy, fine: bool) {
    let k = r / 9.0 * TOOL;
    let thought = matches!(what, Busy::Think | Busy::Quiet);
    // Clear of a head that is up further.
    let x = cx + r * if fine { TOOL_X + 0.12 } else { TOOL_X };
    let high = if fine && what == Busy::Think { 0.4 } else { 0.0 };
    let y = cy + r * (if thought { THOUGHT_Y } else { TOOL_Y } - high);
    if !thought {
        let foot = cy + r * GROUND;
        p.rrect(x - r * 0.07, y, r * 0.14, foot - y, r * 0.07, Some(STICK), None);
    }
    super::badge::draw(p, x, y, k, t, what, -1.0);
}

/// Light from above on one that calls.
fn beam(p: &mut Painter, gx: f32, gy: f32, r: f32, c: Rgba, t: f32) {
    let glow = 0.3 + 0.1 * (t * 3.4).sin();
    for (wide, a) in [(1.0, 0.7), (0.72, 1.0)] {
        let mut pen = Pen { p, x: gx, y: gy, r, sx: wide, sy: 1.0, dim: 0.0, turn: Transform::identity() };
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

/// The same in a landscape with more to it: from blue to dusk by way of lilac rather than of gray.
const FINE_DAY: [(f32, u32, u32); 6] =
    [DAY[0], (0.45, 0x2a6190, 0x55a0b4), (0.6, 0x4560a6, 0x9a80cc), (0.75, 0x54387a, 0xb0687e), DAY[3], DAY[4]];

impl Sky {
    fn colors(self) -> (Rgba, Rgba) {
        self.among(&DAY)
    }

    fn among(self, day: &[(f32, u32, u32)]) -> (Rgba, Rgba) {
        let u = match self {
            Sky::Plain | Sky::Day { levels: false, .. } => 0.2,
            Sky::Day { used, .. } => used.clamp(0.0, 0.98),
            Sky::Night => 1.0,
        };
        let i = day.iter().rposition(|d| d.0 <= u).unwrap_or(0).min(day.len() - 2);
        let (a, b) = (day[i], day[i + 1]);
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
    grown: Option<meadow::Grown>,
}

/// The pill's and the panel's, which are both drawn while one turns into the other.
const VIEWS: usize = 2;

thread_local! {
    /// Landscapes as last drawn, the latest first: they stand still while the animals move.
    static DRAWN: RefCell<Vec<(View, Scenery)>> = const { RefCell::new(Vec::new()) };
}

/// A landscape without the stars.
struct Scenery {
    /// All of it by day, the sky at night.
    back: Pixmap,
    /// What is in front of the stars at night.
    front: Option<Pixmap>,
}

impl Scenery {
    /// All of it at night, the stars twinkling. They and what is in front of them keep to the shape of
    /// the sky.
    fn at_night(&self, front: &Pixmap, view: &View, t: f32) -> Pixmap {
        let (mut pix, scale, w, sky_h) = (self.back.clone(), view.scale, view.size.0, view.sky_h());
        let mut paint = Paint { blend_mode: BlendMode::SourceAtop, anti_alias: true, ..Paint::default() };
        for i in 0..(w.max(sky_h) / 8.0) as usize {
            let (x, y) = (i as f32 * 37.0 % w, (i as f32 * 13.0) % (sky_h - 14.0).max(1.0) + 3.0);
            paint.set_color(Rgba(255, 255, 255, 0.4 + 0.35 * (t * 2.0 + i as f32).sin()).color());
            if let Some(star) = tiny_skia::Rect::from_xywh(x.floor(), y.floor(), 1.0, 1.0) {
                pix.fill_rect(star, &paint, Transform::from_scale(scale, scale), None);
            }
        }
        let atop = PixmapPaint { blend_mode: BlendMode::SourceAtop, ..PixmapPaint::default() };
        pix.draw_pixmap(0, 0, front.as_ref(), &atop, Transform::identity(), None);
        pix
    }
}

impl View {
    /// Where the ground is under a place whose middle is at `mid`.
    fn floor(&self, mid: f32) -> f32 {
        mid + self.r * GROUND - 0.5
    }

    /// A column's sky ends at the ground under its last animal.
    fn sky_h(&self) -> f32 {
        self.rows.as_ref().and_then(|rows| rows.last()).map_or(self.size.1, |&mid| self.floor(mid))
    }
}

/// The pill as a landscape, `w` x `h`, its animals taking up the first `long` along it: sky, sun or
/// moon, hills, and the ground the holes are in, or with `rows` (the middles of the places down a
/// column, `r` in radius) a ledge for each but the last, which stands on the ground. `at` is its
/// top left corner in `p`. With a `meadow` there is more to it.
#[allow(clippy::too_many_arguments)]
pub(crate) fn landscape(
    p: &mut Painter,
    at: (f32, f32),
    size: (f32, f32),
    long: f32,
    sky: Sky,
    middle: f32,
    r: f32,
    rows: Option<&[f32]>,
    t: f32,
    alpha: f32,
    hush: bool,
    meadow: Option<&Meadow>,
) {
    let scale = p.scale;
    let view = View {
        scale,
        size,
        long,
        sky,
        middle,
        r,
        rows: rows.map(<[f32]>::to_vec),
        hush,
        grown: meadow.map(Meadow::grown),
    };
    let paint = PixmapPaint { opacity: alpha, ..PixmapPaint::default() };
    let (x, y) = ((at.0 * scale).round() as i32, (at.1 * scale).round() as i32);
    let mut show = |pix: &Pixmap| p.pix.draw_pixmap(x, y, pix.as_ref(), &paint, Transform::identity(), None);
    DRAWN.with_borrow_mut(|drawn| {
        match drawn.iter().position(|(v, _)| *v == view) {
            Some(i) => drawn[..=i].rotate_right(1),
            None => {
                let Some(pix) = scenery(&view, p.fonts, p.pal) else { return };
                drawn.insert(0, (view, pix));
                drawn.truncate(VIEWS);
            }
        }
        let (view, scenery) = &drawn[0];
        match &scenery.front {
            Some(front) => show(&scenery.at_night(front, view, t)),
            None => show(&scenery.back),
        }
    });
}

fn scenery(view: &View, fonts: &mut Fonts, pal: Palette) -> Option<Scenery> {
    let &View { scale, size: (w, h), long, sky, middle, hush, .. } = view;
    let rows = view.rows.as_deref();
    let (pw, ph) = ((w * scale).ceil() as u32 + 1, (h * scale).ceil() as u32 + 1);
    let (mut pix, mut mask) = (Pixmap::new(pw, ph)?, Mask::new(pw, ph)?);
    let mut front = if sky == Sky::Night { Some(Pixmap::new(pw, ph)?) } else { None };
    {
        let mut q = Painter { pix: &mut pix, scale, fonts, pal };
        let (top, bottom) = if view.grown.is_some() { sky.among(&FINE_DAY) } else { sky.colors() };
        let floor = |mid: f32| view.floor(mid);
        let sky_h = view.sky_h();
        // Thin enough not to show.
        let band = if view.grown.is_some() { 0.5 } else { 1.0 };
        let bands = (sky_h / band).ceil() as usize;
        for i in 0..bands {
            let c = over(top, bottom, i as f32 / bands as f32);
            q.rrect(0.0, i as f32 * band, w, band + 0.5 / scale, 0.0, Some(c), None);
        }
        if let (Some(_), Sky::Day { used, .. }) = (&view.grown, sky) {
            let (x, y) = on_course(used, long);
            meadow::glow(&mut q, x, y, (w, sky_h), bottom);
        }
        if let Some(front) = &mut front {
            // The whole shape, for what goes in front to keep to.
            q.rrect(0.0, sky_h, w, h - sky_h, 0.0, Some(EARTH), None);
            q.pix = front;
        }
        orb(&mut q, sky, sky_h, long);
        let ground = floor(middle);
        match rows {
            None if view.grown.is_some() => {
                meadow::hills(&mut q, w, h, ground, bottom);
                q.rrect(0.0, ground, w, h - ground, 0.0, Some(LOAM), None);
                q.rrect(0.0, ground, w, 1.1, 0.0, Some(GRASS), None);
                meadow::stones(&mut q, 0.0, w, ground);
            }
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
        if let Some(grown) = &view.grown {
            meadow::flowers(&mut q, grown);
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
    Some(Scenery { back: pix, front })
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

/// Where the light on animals under the sky comes from, the sun crossing the first `long` of it.
pub(crate) fn light(sky: Sky, long: f32) -> Light {
    match sky {
        Sky::Day { used, .. } => {
            let (x, y) = on_course(used, long);
            Light { x, y, strength: 1.0 }
        }
        Sky::Night => Light { x: long - 12.0, y: 8.0, strength: 0.5 },
        Sky::Plain => Light { x: long / 2.0, y: 0.0, strength: 0.7 },
    }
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
pub(super) fn icon(p: &mut Painter) {
    p.rrect(0.0, 0.0, 64.0, 64.0, 15.0, Some(Rgba::hex(0x3f7f95)), None);
    p.rrect(0.0, 40.0, 64.0, 24.0, 15.0, Some(EARTH), None);
    p.rrect(0.0, 46.0, 64.0, 3.0, 0.0, Some(GRASS), None);
    p.rrect(0.0, 40.0, 64.0, 6.0, 0.0, Some(Rgba::hex(0x3f7f95)), None);
    let who = Who {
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
        fine: false,
        held: None,
        light: None,
        waving: false,
        snail: 0.0,
    };
    stand(p, 32.0, 47.0, 20.0, &who, 0.5, 1.0, &Pose::still(Eyes::Open), true, 0.0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_part_of_a_large_animal_flickers_as_it_starts_working() {
        let (mut fonts, pal) = (Fonts::load(), Palette::default());
        let mut at = |animal, lift: f32| {
            let s = Session { status: Status::Working, ..Session::new("s", "/src", 0) };
            let who = Who { animal, fine: true, ..Who::of(&s) };
            let mut pix = Pixmap::new(120, 120).unwrap();
            let mut p = Painter { pix: &mut pix, scale: 2.0, fonts: &mut fonts, pal };
            let pose = Pose { fine: true, ..Pose::still(Eyes::Open) };
            stand(&mut p, 30.0, 45.0, 8.0, &who, lift, 1.0, &pose, true, 0.0);
            pix
        };
        for animal in Animal::ALL {
            // It swings around this height for a while when it starts working.
            let (a, b) = (at(animal, HOLD - 0.001), at(animal, HOLD + 0.001));
            let far = |a: &tiny_skia::PremultipliedColorU8, b: &tiny_skia::PremultipliedColorU8| {
                a.red().abs_diff(b.red()).max(a.green().abs_diff(b.green())).max(a.blue().abs_diff(b.blue())) > 30
            };
            let n = a.pixels().iter().zip(b.pixels()).filter(|(a, b)| far(a, b)).count();
            assert!(n < 12, "{animal:?}: {n}");
        }
    }

    #[test]
    fn animals_move_from_where_they_stood() {
        let mut s = Session { status: Status::Working, ..Session::new("s", "/src", 0) };
        // Most likely asleep, when nobody knows.
        assert_eq!(lifts(&s, true), (DOZE, HOLD));
        assert_eq!(lifts(&s, false), (ASLEEP, PEEK));
        s.was = Some(Stood { status: Status::Done, seen: true, limited: false });
        assert_eq!(lifts(&s, true), (SEEN, HOLD));
        s.was = Some(Stood { status: Status::NeedsInput, seen: false, limited: false });
        assert_eq!(lifts(&s, false), (OUT, PEEK));
    }

    #[test]
    fn the_sky_of_a_large_landscape_is_never_gray() {
        for used in 0..=98 {
            let sky = Sky::Day { used: used as f32 / 100.0, levels: true };
            for c in <[Rgba; 2]>::from(sky.among(&FINE_DAY)) {
                let (hi, lo) = (c.0.max(c.1).max(c.2), c.0.min(c.1).min(c.2));
                assert!((hi - lo) as f32 > 0.25 * hi as f32, "{used}%: {c:?}");
            }
        }
    }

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
