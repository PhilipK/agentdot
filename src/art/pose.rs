//! What an animal does with itself: its stance, whatever it looks like, and how it comes and goes.

use super::Scene;
use crate::cast::Mood;
use crate::session::{Exit, Session, Status};
use std::f32::consts::{PI, TAU};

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
    pub(super) fn still(eyes: Eyes) -> Pose {
        Pose { dx: 0.0, dy: 0.0, sx: 1.0, sy: 1.0, eyes, gaze: (0.0, 0.0), mouth: Mouth::Flat, say: None }
    }
}

pub(super) const EGG_SECS: f32 = 1.1;
/// Movements start this late, so a backend waking up from a slow tick still shows them whole.
pub(super) const LATE: f32 = 0.15;

pub(super) fn secs(since: u64, now: u64) -> f32 {
    now.saturating_sub(since) as f32 / 1000.0
}

/// True while something is moving fast enough to want a high frame rate.
pub fn lively(s: &Session, now: u64) -> bool {
    secs(s.since, now) < 2.2 || secs(s.started, now) < 2.2 || secs(s.pet.burped, now) < 1.6
}

/// How long a critter takes to leave, until its place has closed up.
pub(super) const LEAVE_SECS: f32 = LATE + 1.0;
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
pub fn news<'a>(sessions: impl IntoIterator<Item = &'a Session>, now: u64) -> Option<usize> {
    let sessions: Vec<&Session> = sessions.into_iter().collect();
    if let Some(i) = sessions.iter().position(|s| s.left.is_some()) {
        return Some(i);
    }
    let fresh = |s: &Session| secs(s.since, now) < 1.6 + LATE;
    let (i, _) = sessions.iter().enumerate().filter(|(_, s)| fresh(s)).max_by_key(|(_, s)| s.since)?;
    Some(i)
}

/// Keeps critters from moving in step.
pub(super) fn phase(id: &str) -> f32 {
    id.bytes().fold(7u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32)) as f32 % 89.0 / 89.0
}

pub(super) fn spring(t: f32) -> f32 {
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
pub(super) fn watch(pose: &mut Pose, i: usize, cx: f32, cy: f32, scene: &Scene, asking: bool) {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn knocks_twice_then_rests() {
        assert!(knock(0.11) > 0.9);
        assert!(knock(0.35) > 0.9);
        assert_eq!(knock(1.5), 0.0);
        assert!(knock(2.6 + 0.11) > 0.9);
    }
}
