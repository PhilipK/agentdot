//! Session shapes: each live session's dot gets its own outline so sessions can be told apart.

use serde::{Deserialize, Serialize};
use std::f32::consts::{FRAC_PI_2, PI, TAU};
use tiny_skia::{Path, PathBuilder};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Shape {
    Circle,
    Square,
    Diamond,
    Triangle,
    TriangleDown,
    Pentagon,
    Hexagon,
    Star,
    Plus,
    Heart,
    Crescent,
    Teardrop,
    Hourglass,
    Bolt,
    Capsule,
}

pub const ALL: [Shape; 15] = [
    Shape::Circle,
    Shape::Square,
    Shape::Diamond,
    Shape::Triangle,
    Shape::TriangleDown,
    Shape::Pentagon,
    Shape::Hexagon,
    Shape::Star,
    Shape::Plus,
    Shape::Heart,
    Shape::Crescent,
    Shape::Teardrop,
    Shape::Hourglass,
    Shape::Bolt,
    Shape::Capsule,
];

/// A shape among the least used in `in_use` (so an unused one while any is left), chosen by
/// `seed`.
pub fn pick(in_use: &[Shape], seed: u64) -> Shape {
    let count = |s: Shape| in_use.iter().filter(|&&u| u == s).count();
    let least = ALL.iter().map(|&s| count(s)).min().unwrap_or(0);
    let candidates: Vec<Shape> = ALL.iter().copied().filter(|&s| count(s) == least).collect();
    candidates[(seed % candidates.len() as u64) as usize]
}

/// A seed for `pick` from a session id and a time.
pub fn seed(key: &str, ts: u64) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    key.hash(&mut h);
    ts.hash(&mut h);
    h.finish()
}

/// Outline built in unit space (fits the unit circle), then placed and scaled.
struct Unit {
    pb: PathBuilder,
    cx: f32,
    cy: f32,
    r: f32,
    started: bool,
}

impl Unit {
    fn point(&mut self, x: f32, y: f32) {
        let (px, py) = (self.cx + x * self.r, self.cy + y * self.r);
        if self.started {
            self.pb.line_to(px, py);
        } else {
            self.pb.move_to(px, py);
            self.started = true;
        }
    }

    fn points(&mut self, pts: &[(f32, f32)]) {
        for &(x, y) in pts {
            self.point(x, y);
        }
    }

    /// Regular polygon with `n` corners on radius `rad`, the first at angle `a0`.
    fn polygon(&mut self, n: usize, rad: f32, a0: f32) {
        for i in 0..n {
            let a = a0 + TAU * i as f32 / n as f32;
            self.point(rad * a.cos(), rad * a.sin());
        }
    }

    /// Arc around (`x`, `y`) from angle `a0` to `a1`, sampled.
    fn arc(&mut self, x: f32, y: f32, rad: f32, a0: f32, a1: f32) {
        let steps = ((a1 - a0).abs() / (PI / 16.0)).ceil().max(2.0) as usize;
        for i in 0..=steps {
            let a = a0 + (a1 - a0) * i as f32 / steps as f32;
            self.point(x + rad * a.cos(), y + rad * a.sin());
        }
    }

    fn cubic(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (cx, cy, r) = (self.cx, self.cy, self.r);
        self.pb.cubic_to(cx + x1 * r, cy + y1 * r, cx + x2 * r, cy + y2 * r, cx + x * r, cy + y * r);
    }

    fn finish(mut self) -> Path {
        self.pb.close();
        self.pb.finish().expect("shape outline is never empty")
    }
}

/// Closed outline of `shape` centered on (`cx`, `cy`) inside the circle of radius `r`, sized so
/// the shapes look about equally heavy.
pub fn path(shape: Shape, cx: f32, cy: f32, r: f32) -> Path {
    if shape == Shape::Circle {
        return PathBuilder::from_circle(cx, cy, r * 0.9).expect("positive radius");
    }
    let mut u = Unit { pb: PathBuilder::new(), cx, cy, r, started: false };
    let up = -FRAC_PI_2;
    match shape {
        Shape::Circle => unreachable!(),
        Shape::Square => u.polygon(4, 0.8 * 2f32.sqrt(), PI / 4.0),
        Shape::Diamond => u.polygon(4, 1.0, up),
        Shape::Triangle => u.points(&[(0.0, -0.95), (0.98, 0.75), (-0.98, 0.75)]),
        Shape::TriangleDown => u.points(&[(0.0, 0.95), (-0.98, -0.75), (0.98, -0.75)]),
        Shape::Pentagon => u.polygon(5, 0.98, up),
        Shape::Hexagon => u.polygon(6, 0.95, up),
        Shape::Star => {
            for i in 0..10 {
                let a = up + PI * i as f32 / 5.0;
                let rad = if i % 2 == 0 { 1.0 } else { 0.45 };
                u.point(rad * a.cos(), rad * a.sin());
            }
        }
        Shape::Plus => {
            let (w, e) = (0.32, 0.92);
            u.points(&[
                (-w, -e), (w, -e), (w, -w), (e, -w), (e, w), (w, w),
                (w, e), (-w, e), (-w, w), (-e, w), (-e, -w), (-w, -w),
            ]);
        }
        Shape::Heart => {
            u.point(0.0, 0.92);
            u.cubic(-0.35, 0.55, -1.0, 0.15, -0.95, -0.3);
            u.cubic(-0.9, -0.85, -0.2, -0.95, 0.0, -0.45);
            u.cubic(0.2, -0.95, 0.9, -0.85, 0.95, -0.3);
            u.cubic(1.0, 0.15, 0.35, 0.55, 0.0, 0.92);
        }
        Shape::Crescent => {
            // The outer disc minus a disc shifted up and right.
            let (big, small, d, dir) = (0.95f32, 0.78f32, 0.5f32, -PI / 6.0);
            let a = (d * d + big * big - small * small) / (2.0 * d);
            let h = (big * big - a * a).sqrt();
            let alpha = h.atan2(a);
            let beta = h.atan2(a - d);
            let (sx, sy) = (d * dir.cos(), d * dir.sin());
            u.arc(0.0, 0.0, big, dir + alpha, dir + TAU - alpha);
            u.arc(sx, sy, small, dir + TAU - beta, dir + beta);
        }
        Shape::Teardrop => {
            // Round bottom, tangent lines up to a point.
            let (c, rho, tip) = (0.3f32, 0.65f32, 0.95f32);
            let theta = (rho / (c + tip)).acos();
            u.point(0.0, -tip);
            u.arc(0.0, c, rho, up + theta, up + TAU - theta);
        }
        Shape::Hourglass => u.points(&[(-0.75, -0.9), (0.75, -0.9), (0.12, 0.0), (0.75, 0.9), (-0.75, 0.9), (-0.12, 0.0)]),
        Shape::Bolt => u.points(&[(0.42, -0.95), (-0.78, 0.16), (-0.02, 0.16), (-0.42, 0.95), (0.78, -0.16), (0.02, -0.16)]),
        Shape::Capsule => {
            let (hw, hh) = (0.95f32, 0.62f32);
            let x = hw - hh;
            u.arc(x, 0.0, hh, up, up + PI);
            u.arc(-x, 0.0, hh, FRAC_PI_2, FRAC_PI_2 + PI);
        }
    }
    u.finish()
}

/// Length of an outline, counting curves by their control polygon (a little long, which is
/// fine for spacing a dash).
pub fn outline_len(path: &Path) -> f32 {
    let pts = path.points();
    let mut len: f32 = pts.windows(2).map(|w| ((w[1].x - w[0].x).powi(2) + (w[1].y - w[0].y).powi(2)).sqrt()).sum();
    if let (Some(a), Some(b)) = (pts.first(), pts.last()) {
        len += ((a.x - b.x).powi(2) + (a.y - b.y).powi(2)).sqrt();
    }
    len
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pick_prefers_unused() {
        for seed in 0..40 {
            assert_eq!(pick(&ALL[..14], seed), ALL[14]);
        }
    }

    #[test]
    fn pick_spreads_over_unused() {
        let got: std::collections::HashSet<Shape> = (0..15).map(|seed| pick(&[], seed)).collect();
        assert_eq!(got.len(), 15);
    }

    #[test]
    fn pick_least_used_when_full() {
        let in_use: Vec<Shape> = ALL.iter().chain(ALL[..14].iter()).copied().collect();
        for seed in 0..40 {
            assert_eq!(pick(&in_use, seed), ALL[14]);
        }
    }

    #[test]
    fn paths_fit_radius() {
        for s in ALL {
            let b = path(s, 10.0, 10.0, 5.0).bounds();
            assert!(b.left() >= 4.9 && b.top() >= 4.9 && b.right() <= 15.1 && b.bottom() <= 15.1, "{s:?} {b:?}");
            assert!(b.width() >= 6.0 && b.height() >= 6.0, "{s:?} {b:?}");
        }
    }

    #[test]
    fn square_outline_len() {
        let len = outline_len(&path(Shape::Square, 0.0, 0.0, 5.0));
        assert!((len - 32.0).abs() < 0.01, "{len}");
    }

    #[test]
    fn shape_serde_roundtrip() {
        let text = serde_json::to_string(&Shape::Bolt).unwrap();
        assert_eq!(serde_json::from_str::<Shape>(&text).unwrap(), Shape::Bolt);
    }
}
