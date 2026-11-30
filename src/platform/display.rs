//! Placing the pill on one of several displays: the geometry shared by the Wayland and macOS
//! backends.

use crate::config::{self, Corner};

/// A display's place among the others, in logical px.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// Which of `rects` a point is in, or nearest to.
pub fn nearest(rects: &[Rect], point: (f64, f64)) -> Option<usize> {
    let inside = |r: &Rect| point.0 >= r.x && point.0 < r.x + r.w && point.1 >= r.y && point.1 < r.y + r.h;
    let away = |r: &Rect| {
        let dx = point.0 - point.0.clamp(r.x, r.x + r.w);
        let dy = point.1 - point.1.clamp(r.y, r.y + r.h);
        dx.hypot(dy)
    };
    rects
        .iter()
        .position(inside)
        .or_else(|| (0..rects.len()).min_by(|&a, &b| away(&rects[a]).total_cmp(&away(&rects[b]))))
}

#[cfg(any(target_os = "linux", test))]
/// Gaps from `home`'s top left that put a window of `size` where `corner` and `gaps` place it on
/// `target`. Negative or past `home`'s edges when the displays sit apart.
pub fn across(home: Rect, target: Rect, corner: Corner, gaps: (i32, i32), size: (f64, f64)) -> (i32, i32) {
    let (x, y) = config::origin(corner, gaps, size, (target.w, target.h));
    ((target.x + x - home.x).round() as i32, (target.y + y - home.y).round() as i32)
}

#[cfg(any(target_os = "macos", test))]
/// Top left, in AppKit's y up points, of a window of `size` placed by `corner` and `gaps` in the
/// `visible` frame of a screen.
pub fn top_left_y_up(visible: Rect, corner: Corner, gaps: (i32, i32), size: (f64, f64)) -> (f64, f64) {
    let (x, y) = config::origin(corner, gaps, size, (visible.w, visible.h));
    (visible.x + x, visible.y + visible.h - y)
}

#[cfg(any(target_os = "macos", test))]
/// A y up point measured y down from the top left of `visible`.
pub fn from_top_left_y_up(visible: Rect, point: (f64, f64)) -> (f64, f64) {
    (point.0 - visible.x, visible.y + visible.h - point.1)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: Rect = Rect { x: 0.0, y: 0.0, w: 1920.0, h: 1080.0 };
    const RIGHT: Rect = Rect { x: 1920.0, y: 200.0, w: 1280.0, h: 720.0 };

    #[test]
    fn nearest_finds_the_display_holding_the_point() {
        assert_eq!(nearest(&[LEFT, RIGHT], (10.0, 10.0)), Some(0));
        assert_eq!(nearest(&[LEFT, RIGHT], (2000.0, 300.0)), Some(1));
    }

    #[test]
    fn nearest_gives_the_shared_edge_to_the_display_it_starts() {
        assert_eq!(nearest(&[LEFT, RIGHT], (1919.5, 300.0)), Some(0));
        assert_eq!(nearest(&[LEFT, RIGHT], (1920.0, 300.0)), Some(1));
    }

    #[test]
    fn nearest_outside_every_display_takes_the_closest() {
        // Above RIGHT, which starts lower than LEFT, but still closer to it.
        assert_eq!(nearest(&[LEFT, RIGHT], (2500.0, 150.0)), Some(1));
        assert_eq!(nearest(&[LEFT, RIGHT], (-50.0, 5000.0)), Some(0));
        assert_eq!(nearest(&[], (0.0, 0.0)), None);
    }

    #[test]
    fn across_reaches_past_the_home_display() {
        let size = (100.0, 20.0);
        assert_eq!(across(LEFT, RIGHT, Corner::TopLeft, (10, 14), size), (1930, 214));
        assert_eq!(across(LEFT, RIGHT, Corner::BottomRight, (10, 14), size), (3090, 886));
        assert_eq!(across(RIGHT, LEFT, Corner::TopLeft, (10, 14), size), (-1910, -186));
    }

    #[test]
    fn y_up_corners_keep_to_the_visible_frame() {
        // A screen above and left of the primary one.
        let v = Rect { x: -1000.0, y: 900.0, w: 1000.0, h: 600.0 };
        let size = (100.0, 20.0);
        assert_eq!(top_left_y_up(v, Corner::TopLeft, (10, 14), size), (-990.0, 1486.0));
        assert_eq!(top_left_y_up(v, Corner::TopRight, (10, 14), size), (-110.0, 1486.0));
        assert_eq!(top_left_y_up(v, Corner::BottomLeft, (10, 14), size), (-990.0, 934.0));
        assert_eq!(top_left_y_up(v, Corner::BottomRight, (10, 14), size), (-110.0, 934.0));
    }

    #[test]
    fn y_up_points_measure_from_the_top_left() {
        let v = Rect { x: -1000.0, y: 900.0, w: 1000.0, h: 600.0 };
        assert_eq!(from_top_left_y_up(v, (-990.0, 1486.0)), (10.0, 14.0));
    }
}
