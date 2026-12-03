//! The tile style: an animal's face filling a rounded square of its own color. A badge with a shape
//! of its own says what the session wants. Used in the macOS menu bar too, where there is no room
//! for a burrow.

use super::head::{Coat, DUSK, Pen, WHITE, head};
use super::pose::{EGG_SECS, Eyes, LATE, Pose, flesh_out, leave_secs, pose, secs, spring, watch};
use super::{Figure, Scene, badge as busy_badge, over};
use crate::cast::{Accessory, Animal};
use crate::render::{Painter, Rgba};
use crate::session::{Session, Status};
use tiny_skia::{FillRule, Mask, PathBuilder, Pixmap, PixmapPaint, Transform};

/// Size of the working badge: 15 px across on a tile of radius 9.
const TOOL: f32 = 1.5;

/// Draw a session's tile.
pub(super) fn draw(p: &mut Painter, f: &Figure, scene: &Scene) {
    let &Figure { s, i, x: cx, y: cy, r, now, t } = f;
    let (mut size, mut pose) = (r, Pose::still(Eyes::Shut));
    if let Some(exit) = s.left {
        let e = (secs(exit.at, now) - LATE).max(0.0) / (leave_secs(&exit) - LATE);
        size *= (1.0 - e).max(0.0);
        if !exit.dismissed {
            pose.eyes = Eyes::Happy;
        }
    } else {
        size *= spring((secs(s.started, now) - EGG_SECS * 0.3).max(0.0));
        pose = self::pose(s, now, t);
        if scene.detail {
            flesh_out(&mut pose, s, now, t, false);
        }
        if matches!(pose.eyes, Eyes::Open | Eyes::Big) && s.quiet_since.is_none() {
            watch(&mut pose, i, cx, cy, scene, s.status == Status::NeedsInput);
        }
    }
    if size < r * 0.1 {
        return;
    }
    let (cx, cy) = (cx + pose.dx * r, cy + pose.dy * r * 0.5);
    let off = s.status == Status::Idle || (s.status == Status::Working && s.quiet_since.is_some());
    let worn = s.critter.as_ref().map(|c| c.accessory).unwrap_or_default();
    let face_of = Face { animal: s.animal(), worn, dim: if off { 0.55 } else { 0.0 }, belly: s.pet.belly() };
    // How far along the working light is.
    let speed = if s.quiet_since.is_some() {
        0.15
    } else if s.awaiting_background() {
        0.35
    } else {
        0.6
    };
    let busy = (s.status == Status::Working && s.left.is_none()).then(|| (t * speed).fract());
    face(p, cx, cy, size, &face_of, &pose, busy);
    if s.left.is_none() {
        badge(p, cx, cy, size, s);
    }
}

/// What one at work is busy with: big enough to tell from across the room, and on the side away from
/// a flower so it does not hide it.
pub(super) fn tool(p: &mut Painter, cx: f32, cy: f32, r: f32, t: f32, s: &Session) {
    let flower = s.critter.as_ref().is_some_and(|c| c.accessory == Accessory::Flower);
    let side = if flower { 1.0 } else { -1.0 };
    busy_badge::draw(p, cx + side * r * 0.62, cy - r * 0.66, r / 9.0 * TOOL, t, s.busy(), -side);
}

/// What a tile shows.
pub(super) struct Face {
    pub animal: Animal,
    pub worn: Accessory,
    pub dim: f32,
    pub belly: f32,
}

/// The face in its square, with a light running along the bottom, `busy` of the way, for work.
pub(super) fn face(p: &mut Painter, cx: f32, cy: f32, r: f32, of: &Face, pose: &Pose, busy: Option<f32>) {
    let &Face { animal, worn, dim, belly } = of;
    let Coat { ground, .. } = animal.coat();
    let scale = p.scale;
    let side = r * 2.0;
    let n = ((side * scale).round() as u32).max(1);
    let (Some(mut pix), Some(mut mask)) = (Pixmap::new(n, n), Mask::new(n, n)) else { return };
    {
        let mut q = Painter { pix: &mut pix, scale, fonts: p.fonts, pal: p.pal };
        q.rrect(0.0, 0.0, side + 1.0, side + 1.0, 0.0, Some(over(ground, DUSK, dim)), None);
        // As large as fits with its ears.
        let k = (1.95 / (animal.top() + 0.9)).max(0.8) * 0.86;
        let (sx, sy) = (pose.sx * (1.0 + 0.1 * belly), 1.0);
        let mut pen = Pen { p: &mut q, x: r, y: r * 1.31, r: r * k, sx, sy, dim, turn: Transform::identity() };
        head(&mut pen, animal, pose, worn);
        if let Some(u) = busy {
            let h = r * 0.24;
            q.rrect(0.0, side - h, side + 1.0, h + 1.0, 0.0, Some(Rgba(0, 0, 0, 0.45)), None);
            let x = u * side * 1.35 - r * 0.7;
            q.rrect(x, side - h, r * 0.7, h + 1.0, 0.0, Some(WHITE.a(if dim > 0.0 { 0.4 } else { 1.0 })), None);
        }
    }
    // Rounded off.
    let c = r * 0.5;
    let mut pb = PathBuilder::new();
    pb.move_to(c, 0.0);
    for (x, y, a) in [(side - c, c, -90.0f32), (side - c, side - c, 0.0), (c, side - c, 90.0), (c, c, 180.0)] {
        for i in 0..=6 {
            let a = (a + i as f32 * 15.0).to_radians();
            pb.line_to(x + a.cos() * c, y + a.sin() * c);
        }
    }
    pb.close();
    if let Some(path) = pb.finish() {
        mask.fill_path(&path, FillRule::Winding, true, Transform::from_scale(scale, scale));
        pix.apply_mask(&mask);
    }
    let (x, y) = (((cx - r) * scale).round() as i32, ((cy - r) * scale).round() as i32);
    p.pix.draw_pixmap(x, y, pix.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

/// A frame and a shape for what the session wants: a tick, an exclamation mark or a cross.
fn badge(p: &mut Painter, cx: f32, cy: f32, r: f32, s: &Session) {
    let pal = p.pal;
    let c = match s.status {
        Status::NeedsInput => pal.attention,
        Status::Error => pal.error,
        Status::Done if !s.seen => WHITE,
        _ => return,
    };
    if s.status != Status::Done {
        p.rrect(cx - r * 1.1, cy - r * 1.1, r * 2.2, r * 2.2, r * 0.6, None, Some((c, r * 0.2)));
    }
    sign(p, cx + r * 0.84, cy - r * 0.8, r * 0.46, s.status, c);
}

/// What a status looks like as a shape in color `c`, about `q` in radius: an exclamation mark on a
/// disc, a cross on a diamond, or a tick on a disc.
pub(super) fn sign(p: &mut Painter, x: f32, y: f32, q: f32, status: Status, c: Rgba) {
    let back = Rgba::hex(0x11111b);
    p.circle(x, y, q * 1.28, back);
    let mut pen = Pen { p, x, y, r: q, sx: 1.0, sy: 1.0, dim: 0.0, turn: Transform::identity() };
    match status {
        Status::NeedsInput => {
            pen.oval(0.0, 0.0, 1.0, 1.0, c);
            pen.line(&[(0.0, -0.5), (0.0, 0.1)], 0.36, back);
            pen.oval(0.0, 0.55, 0.2, 0.2, back);
        }
        Status::Error => {
            pen.poly(&[(0.0, -1.1), (1.1, 0.0), (0.0, 1.1), (-1.1, 0.0)], c);
            pen.line(&[(-0.34, -0.34), (0.34, 0.34)], 0.28, back);
            pen.line(&[(0.34, -0.34), (-0.34, 0.34)], 0.28, back);
        }
        _ => {
            pen.oval(0.0, 0.0, 1.0, 1.0, c);
            pen.line(&[(-0.45, 0.0), (-0.1, 0.38), (0.48, -0.38)], 0.32, back);
        }
    }
}
