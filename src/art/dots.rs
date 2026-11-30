//! Plain round dots, colored by status, for those who rather not have faces at work.

use super::{Figure, status_color};
use crate::render::{Painter, Rgba};
use crate::session::{Session, Status};
use std::f32::consts::TAU;

/// How large a dot is across.
pub(crate) const SIZE: f32 = 11.0;

/// Color and speed of a working session's spinner: slower waiting on background agents, dim and
/// slow once the session has gone quiet.
fn spinner(s: &Session, c: Rgba) -> (Rgba, f32) {
    if s.quiet_since.is_some() {
        (c.a(0.45), 0.3)
    } else if s.awaiting_background() {
        (c, 0.6)
    } else {
        (c, 1.0)
    }
}

pub(super) fn draw(p: &mut Painter, f: &Figure) {
    let &Figure { s, x: cx, y: cy, t, .. } = f;
    let c = status_color(&p.pal, s.status);
    let r = SIZE / 2.0;
    match s.status {
        Status::Idle => p.ring(cx, cy, r - 1.0, 1.3, c),
        Status::Working if s.compacting.is_some() => {
            // Compacting: rings that squeeze in onto a solid core.
            for k in 0..2 {
                let phase = (t * 0.9 + k as f32 * 0.5).fract();
                let rr = r + 1.5 - phase * (r + 0.5);
                p.ring(cx, cy, rr.max(1.5), 1.3, c.a(0.25 + 0.6 * phase));
            }
            p.circle(cx, cy, 1.8, c);
        }
        Status::Working => {
            p.ring(cx, cy, r - 1.0, 1.8, c.a(0.22));
            let (c, speed) = spinner(s, c);
            let a0 = t * TAU * 0.8 * speed;
            p.arc(cx, cy, r - 1.0, a0, 2.0, 1.8, c);
        }
        Status::Done => {
            if !s.seen {
                p.circle(cx, cy, r + 2.0, c.a(0.18));
            }
            p.circle(cx, cy, r - 0.5, if s.seen { c.a(0.55) } else { c });
        }
        Status::NeedsInput | Status::Error => {
            if s.status == Status::NeedsInput || !s.seen {
                let phase = (t * 1.1).fract();
                p.circle(cx, cy, r + 0.5 + phase * 5.0, c.a(0.45 * (1.0 - phase)));
            }
            p.circle(cx, cy, r - 0.5, c);
        }
    }
}

/// What a dot in the pill shows besides its status.
pub(crate) fn extras(p: &mut Painter, f: &Figure) {
    satellites(p, f.x, f.y, f.r, f.s.running_subagents(), f.t);
    marks(p, f.x, f.y, f.r, f.s);
}

/// Marks on a session's dot in the pill: a red corner badge when auto mode refused a call this
/// turn, and a thin bar underneath filling up as the task list gets done.
fn marks(p: &mut Painter, cx: f32, cy: f32, r: f32, s: &Session) {
    if let Some((done, total)) = s.task_progress().filter(|(d, t)| d < t) {
        let (x, y, w) = (cx - r, cy + r + 1.8, r * 2.0);
        p.rrect(x, y, w, 1.6, 0.8, Some(p.pal.text.a(0.16)), None);
        if done > 0 {
            p.rrect(x, y, (w * done as f32 / total as f32).max(1.6), 1.6, 0.8, Some(p.pal.done), None);
        }
    }
    if !s.denials.is_empty() {
        let (bx, by) = (cx + r * 0.8, cy - r * 0.8);
        p.circle(bx, by, 2.4, p.pal.background);
        p.circle(bx, by, 1.6, p.pal.error);
    }
}

/// Tiny dots slowly orbiting a session's dot, one per running subagent (at most 3).
fn satellites(p: &mut Painter, cx: f32, cy: f32, r: f32, n: usize, t: f32) {
    let n = n.min(3);
    let r = r + 2.5;
    for i in 0..n {
        let a = t * TAU * 0.25 + i as f32 * TAU / n as f32;
        p.circle(cx + a.cos() * r, cy + a.sin() * r, 1.2, p.pal.working.a(0.85));
    }
}
