//! What grows and drifts in the landscape of a large pill: hills, clouds, grass, and a flower for
//! each turn that finished today.

use super::{burrow, over, prop};
use crate::cast::{Bloom, Flower};
use crate::render::{Painter, Rgba};
use std::f32::consts::TAU;
use tiny_skia::{BlendMode, GradientStop, Paint, PathBuilder, Point, RadialGradient, Rect, SpreadMode, Transform};

const STALK: Rgba = Rgba::hex(0x5f9a4a);
const BLADE: Rgba = Rgba::hex(0x63924c);
const YOLK: Rgba = Rgba::hex(0xffe07a);
const PETALS: [Rgba; 5] =
    [Rgba::hex(0xff8fb3), Rgba::hex(0xffd45e), Rgba::hex(0xb9a2ff), Rgba::hex(0xffffff), Rgba::hex(0xff9d5c)];
const SHADE: Rgba = Rgba(8, 8, 18, 1.0);

/// How long a flower takes to come up.
const GROW_MS: u64 = 1200;

/// Where a flower can stand: the foot of its stalk.
pub(crate) type Spot = (f32, f32);

/// A meadow as it is now.
#[derive(Clone)]
pub(crate) struct Meadow {
    /// The ground: from, to and height of each stretch of it.
    pub ground: Vec<(f32, f32, f32)>,
    /// Places for flowers, filled in this order, over and over.
    pub spots: Vec<Spot>,
    pub flowers: Vec<Flower>,
    pub now: u64,
}

/// The part of a meadow that stands still.
#[derive(Clone, PartialEq)]
pub(super) struct Grown(Vec<(Spot, usize, Bloom)>);

impl Meadow {
    /// Flowers that have a place, with how far up they are. Each later one takes the place of an
    /// earlier one once all are taken.
    fn placed(&self) -> impl Iterator<Item = (Spot, usize, Bloom, f32)> + '_ {
        let n = self.spots.len();
        let from = self.flowers.len().saturating_sub(n);
        self.flowers.iter().enumerate().skip(from).map(move |(i, f)| {
            let up = self.now.saturating_sub(f.at) as f32 / GROW_MS as f32;
            (self.spots[i % n], i, f.bloom, up.min(1.0))
        })
    }

    pub(super) fn grown(&self) -> Grown {
        Grown(self.placed().filter(|f| f.3 >= 1.0).map(|(spot, i, bloom, _)| (spot, i, bloom)).collect())
    }
}

/// Places for flowers in front of the hills: between the holes in the middles of a row, starting
/// next to them and then closer and closer together.
pub(crate) fn row_spots(middles: &[f32], place: f32, ground: f32) -> Vec<Spot> {
    let Some((&first, &last)) = middles.first().zip(middles.last()) else { return Vec::new() };
    let mut gaps = vec![first - place / 2.0];
    gaps.extend(middles.windows(2).map(|w| (w[0] + w[1]) / 2.0));
    gaps.push(last + place / 2.0);
    // Not left to right, so that a few flowers are spread out.
    let order: Vec<usize> = (0..gaps.len()).step_by(2).chain((1..gaps.len()).step_by(2)).collect();
    let mut spots = Vec::new();
    for (round, dx) in [0.0f32, -3.6, 3.6, -1.8, 1.8].into_iter().enumerate() {
        for &g in &order {
            let wobble = ((g * 7 + round * 3) % 5) as f32 * 0.3 - 0.6;
            spots.push((gaps[g] + dx + wobble, ground + 0.6));
        }
    }
    spots
}

/// Places for flowers on the ledges of a column `w` wide, at both ends of each.
pub(crate) fn column_spots(heights: &[f32], w: f32) -> Vec<Spot> {
    let side = |x: f32| heights.iter().map(move |&y| (x, y + 0.6));
    side(w - 4.6).chain(side(4.6)).collect()
}

/// The sky around the sun, brighter in the color it has there: yellow mixed into blue would be gray.
pub(super) fn glow(p: &mut Painter, x: f32, y: f32, size: (f32, f32), sky: Rgba) {
    let top = sky.0.max(sky.1).max(sky.2).max(1) as f32;
    let full = |v: u8| (v as f32 * 255.0 / top) as u8;
    let bright = Rgba(full(sky.0), full(sky.1), full(sky.2), 1.0);
    let warm = |a: f32| GradientStop::new(1.0 - a, bright.a(0.36 * a).color());
    let mid = Point::from_xy(x, y);
    let shader =
        RadialGradient::new(mid, 0.0, mid, 42.0, vec![warm(1.0), warm(0.0)], SpreadMode::Pad, Transform::identity());
    if let Some((shader, rect)) = shader.zip(Rect::from_xywh(0.0, 0.0, size.0, size.1)) {
        let paint = Paint { shader, blend_mode: BlendMode::Screen, ..Paint::default() };
        p.pix.fill_rect(rect, &paint, Transform::from_scale(p.scale, p.scale), None);
    }
}

/// Two rows of hills down to `ground`, the far one paler, under a sky that ends in `sky`.
pub(super) fn hills(p: &mut Painter, w: f32, h: f32, ground: f32, sky: Rgba) {
    for (low, high, pace, c, a) in [(3.0, 7.0, 0.045, 0x3a6f6a, 0.5), (1.0, 5.0, 0.07, 0x2d5a3c, 0.65)] {
        let mut pb = PathBuilder::new();
        pb.move_to(0.0, h);
        let mut x = 0.0;
        while x < w + 2.0 {
            pb.line_to(x, ground - low - high * (0.5 + 0.5 * (x * pace + low * 2.0).sin()));
            x += 2.0;
        }
        pb.line_to(w + 2.0, h);
        pb.close();
        if let Some(path) = pb.finish() {
            p.fill_shape(&path, over(sky, Rgba::hex(c), a));
        }
    }
}

/// Stones in the earth from `x0` to `x1`, under the ground at `y`.
pub(super) fn stones(p: &mut Painter, x0: f32, x1: f32, y: f32) {
    for i in 0..((x1 - x0) / 14.0) as usize {
        let x = x0 + 5.0 + i as f32 * 14.0 + (i * i % 5) as f32;
        p.rrect(x, y + 3.2 + (i % 3) as f32 * 0.7, 1.5, 0.9, 0.45, Some(Rgba(0, 0, 0, 0.28)), None);
    }
}

/// Flowers that are all the way up.
pub(super) fn flowers(p: &mut Painter, grown: &Grown) {
    for &(spot, i, bloom) in &grown.0 {
        flower(p, spot, i, bloom, 1.0);
    }
}

fn flower(p: &mut Painter, (x, y): Spot, i: usize, bloom: Bloom, up: f32) {
    // Up past its height, and back.
    let up = if up < 1.0 { up * (1.0 + 0.7 * (1.0 - up)) } else { 1.0 };
    let (size, tall) = match bloom {
        Bloom::Turn => (4.2 + (i % 3) as f32 * 0.5, 3.6 + (i * 5 % 4) as f32),
        Bloom::Tasks => (6.2, 8.5),
        Bloom::Farewell(_) => (4.6, 5.2),
    };
    let (size, top) = (size * up, y - tall * up);
    p.rrect(x - 0.3, top, 0.6, y - top, 0.3, Some(STALK), None);
    let around = |p: &mut Painter, n: usize, out: f32, r: f32, c: Rgba| {
        for a in (0..n).map(|k| k as f32 / n as f32 * TAU) {
            p.circle(x + a.sin() * out * size, top - a.cos() * out * size, r * size, c);
        }
    };
    match bloom {
        Bloom::Turn => {
            around(p, 5, 0.29, 0.23, PETALS[i % PETALS.len()]);
            p.circle(x, top, 0.19 * size, YOLK);
        }
        Bloom::Tasks => {
            around(p, 10, 0.32, 0.13, Rgba::hex(0xffb92e));
            p.circle(x, top, 0.27 * size, Rgba::hex(0x6b4423));
            p.circle(x - 0.06 * size, top - 0.06 * size, 0.13 * size, Rgba::hex(0x8a5a2f));
        }
        Bloom::Farewell(animal) => {
            // A tulip.
            let mut pb = PathBuilder::new();
            let at = |u: f32, v: f32| (x + u * size, top + v * size);
            let pts = [
                (-0.36, -0.42),
                (-0.16, -0.2),
                (0.0, -0.5),
                (0.16, -0.2),
                (0.36, -0.42),
                (0.32, 0.12),
                (0.0, 0.3),
                (-0.32, 0.12),
            ];
            for (k, (u, v)) in pts.into_iter().enumerate() {
                let (x, y) = at(u, v);
                if k == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
            }
            pb.close();
            if let Some(path) = pb.finish() {
                p.fill_shape(&path, prop::petals(animal));
            }
        }
    }
}

/// A flower in an animal's color where it stood, `up` of the way up.
pub(super) fn keepsake(p: &mut Painter, at: Spot, animal: crate::cast::Animal, up: f32) {
    flower(p, at, 0, Bloom::Farewell(animal), up);
}

/// What moves, over the landscape and behind the animals: clouds under the sky's edge `sky_h`, swaying
/// grass and flowers on their way up.
pub(crate) fn alive(p: &mut Painter, m: &Meadow, (w, sky_h): (f32, f32), night: bool, t: f32, alpha: f32, hush: bool) {
    let shade = |c: Rgba| if hush { over(c, SHADE, 0.45) } else { c };
    let c = if night { Rgba(160, 170, 210, 0.18) } else { Rgba(255, 255, 255, 0.28) };
    for (k, (speed, y, s)) in [(0.9, 7.0, 0.8), (0.6, 5.0, 0.6), (1.3, 10.0, 0.7)].into_iter().enumerate() {
        if y + 5.0 > sky_h || w < 60.0 && k > 0 {
            continue;
        }
        // Coming up at one end and fading away at the other, clear of the round corners.
        let u = (t * speed / w + k as f32 * 0.37 + 0.15).fract();
        let x = burrow::CORNER + (w - 2.0 * burrow::CORNER) * u;
        let seen = (u.min(1.0 - u) * 8.0).min(1.0) * alpha * if hush { 0.4 } else { 1.0 };
        let mut pb = PathBuilder::new();
        for (dx, dy, r) in [(-5.0, 0.0, 3.0), (0.0, -1.4, 4.0), (5.0, 0.0, 3.2)] {
            pb.push_circle(x + dx * s, y + dy * s, r * s);
        }
        if let Some(path) = pb.finish() {
            p.fill_shape(&path, c.a(c.3 * seen));
        }
    }
    let mut pb = PathBuilder::new();
    for &(x0, x1, y) in &m.ground {
        for i in 0..((x1 - x0) / 4.6) as usize {
            let x = x0 + 2.0 + i as f32 * 4.6 + (i * i % 3) as f32;
            let high = 1.5 + (i * 7 % 3) as f32 * 0.6;
            pb.move_to(x, y + 0.6);
            pb.line_to(x + 0.45 * (t * 1.2 + x).sin(), y - high);
        }
    }
    if let Some(path) = pb.finish() {
        p.stroke_shape(&path, 0.6, shade(BLADE).a(alpha));
    }
    for (spot, i, bloom, up) in m.placed().filter(|f| f.3 < 1.0) {
        flower(p, spot, i, bloom, up);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flowers_come_up_and_the_latest_have_the_places() {
        let spots = row_spots(&[20.0, 46.0], 26.0, 28.0);
        let n = spots.len();
        assert!(n >= 10);
        let flowers = (0..n + 3).map(|i| Flower { bloom: Bloom::Turn, at: i as u64 }).collect();
        let m = Meadow { ground: vec![(0.0, 60.0, 28.0)], spots, flowers, now: n as u64 + 2 + GROW_MS / 2 };
        let placed: Vec<_> = m.placed().collect();
        assert_eq!(placed.len(), n);
        assert_eq!((placed[0].1, placed[n - 1].1), (3, n + 2));
        // All of them still on their way.
        assert!(m.grown().0.is_empty() && placed.iter().all(|f| f.3 > 0.4 && f.3 < 1.0));
        assert_eq!(Meadow { now: m.now + GROW_MS, ..m }.grown().0.len(), n);
        assert!(row_spots(&[], 26.0, 28.0).is_empty());
    }
}
