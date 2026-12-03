//! The pill growing into the panel, and the panel shrinking back.

use super::Core;
use super::lineup::View;
use super::style::{BURROW_EDGE, PANEL_EDGE, PANEL_R, PILL_EDGE};
use crate::art::{self, Figure, Look, Scene, burrow};
use crate::config::Corner;
use crate::render::Painter;
use std::time::Instant;
use tiny_skia::Pixmap;

/// Time the pill takes to grow all the way into the panel, or the panel to shrink back.
pub(super) const MORPH_SECS: f32 = 0.24;

/// A change between the pill and the panel under way, toward `expanded`.
#[derive(Clone, Copy)]
pub(super) struct Morph {
    pub(super) at: Instant,
    /// How open it was when it set off, 0 for the pill and 1 for the panel.
    pub(super) from: f32,
}

/// Slow at both ends.
pub(super) fn ease(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// A rectangle in window logical px.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Rect {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) w: f32,
    pub(super) h: f32,
}

impl Rect {
    pub(super) fn contains(&self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// The pill and the panel in one window while one turns into the other, `e` of the way to the
/// panel.
pub(super) struct Between {
    pub(super) pill: Rect,
    /// Radius of the pill's corners.
    pub(super) round: f32,
    pub(super) panel: Rect,
    pub(super) e: f32,
}

impl Between {
    /// The shape drawn now, and the radius of its corners: from the pill's to the panel's.
    pub(super) fn outline(&self) -> (Rect, f32) {
        let (a, b, e) = (self.pill, self.panel, self.e);
        let lerp = |a: f32, b: f32| a + (b - a) * e;
        let r = Rect { x: lerp(a.x, b.x), y: lerp(a.y, b.y), w: lerp(a.w, b.w), h: lerp(a.h, b.h) };
        (r, lerp(self.round, PANEL_R).min(r.w.min(r.h) / 2.0))
    }
}

impl Core {
    /// Open the panel or shut it, growing out of the pill or shrinking back into it where the
    /// pill is in view to start from or end at.
    pub(super) fn set_expanded(&mut self, on: bool) {
        if self.expanded == on {
            return;
        }
        let from = self.openness().unwrap_or(if self.expanded { 1.0 } else { 0.0 });
        self.expanded = on;
        self.aim = None;
        let pill = !self.bar && self.flash.is_none() && !self.dragging() && !self.pill_hidden(&self.lineup());
        self.morph = pill.then(|| Morph { at: self.clock.now(), from });
    }

    /// How open the panel is while it grows or shrinks, from 0 for the pill to 1 for the panel,
    /// before easing. None once it has got there.
    pub(super) fn openness(&self) -> Option<f32> {
        let m = self.morph?;
        let to = if self.expanded { 1.0 } else { 0.0 };
        let gone = self.clock.since(m.at).as_secs_f32() / MORPH_SECS;
        let left = (to - m.from).abs() - gone;
        (left > 0.0).then(|| to - left * (to - m.from).signum())
    }

    /// Where the pill and the panel sit in a window with room for both while one turns into the
    /// other, each in the corner the window is anchored by.
    pub(super) fn between(&self, view: &View) -> Option<Between> {
        let u = self.openness()?;
        let (pill, panel) = (self.pill_size(view), self.panel_size(view));
        let (w, h) = (pill.0.max(panel.0) as f32, pill.1.max(panel.1) as f32);
        let corner = self.cfg.corner;
        let right = matches!(corner, Corner::TopRight | Corner::BottomRight);
        let bottom = matches!(corner, Corner::BottomRight | Corner::BottomLeft);
        let place = |(bw, bh): (u32, u32)| {
            let (bw, bh) = (bw as f32, bh as f32);
            Rect { x: if right { w - bw } else { 0.0 }, y: if bottom { h - bh } else { 0.0 }, w: bw, h: bh }
        };
        let pill = place(pill);
        // A pill is round at the ends, a burrow only at the corners.
        let mut round = pill.w.min(pill.h) / 2.0;
        if Look::of(&self.cfg) == Look::Burrow && !view.sessions.is_empty() {
            round = round.min(burrow::CORNER * self.zoom_for(false));
        }
        Some(Between { pill, round, panel: place(panel), e: ease(u) })
    }

    /// The pointer at (`x`, `y`) is over what is drawn, the pill and the panel being whole shapes.
    pub(super) fn on_shape(&self, x: f64, y: f64) -> bool {
        self.between(&self.lineup()).is_none_or(|b| b.outline().0.contains(x as f32, y as f32))
    }

    /// Paint the pill on its way to becoming the panel, or back: the outline grows from the one to
    /// the other with the panel showing through it as the pill fades, and the critters move from
    /// their places in the one to those in the other.
    pub(super) fn render_between(&mut self, w: u32, h: u32, scale: f32, b: &Between) -> Option<Pixmap> {
        let e = b.e;
        let size = |r: &Rect| (r.w.round() as u32, r.h.round() as u32);
        let (pw, ph) = size(&b.pill);
        let (qw, qh) = size(&b.panel);
        let panel = self.paint(true, qw, qh, scale, true)?;
        let pill = self.paint(false, pw, ph, scale, true)?;
        let bw = (w as f32 * scale).round().max(1.0) as u32;
        let bh = (h as f32 * scale).round().max(1.0) as u32;
        let mut pix = Pixmap::new(bw, bh)?;
        let mut mask = tiny_skia::Mask::new(bw, bh)?;
        let (shape, radius) = b.outline();
        let outline = crate::render::rrect_path(shape.x, shape.y, shape.w, shape.h, radius)?;
        let tf = tiny_skia::Transform::from_scale(scale, scale);
        mask.fill_path(&outline, tiny_skia::FillRule::Winding, true, tf);
        let at = |r: &Rect| ((r.x * scale).round() as i32, (r.y * scale).round() as i32);
        let paint = |opacity: f32| tiny_skia::PixmapPaint { opacity, ..Default::default() };
        let id = tiny_skia::Transform::identity();
        let (x, y) = at(&b.panel);
        pix.draw_pixmap(x, y, panel.as_ref(), &paint(1.0), id, Some(&mask));
        let (x, y) = at(&b.pill);
        pix.draw_pixmap(x, y, pill.as_ref(), &paint(1.0 - e), id, Some(&mask));

        // The critters, each from its place in the pill to its row in the panel.
        let t = self.clock.since(self.start).as_secs_f32();
        let sessions = self.cast();
        let st = self.style();
        let zoom = self.zoom_for(false);
        let across = if st.vertical { b.pill.w } else { b.pill.h };
        let mid = across / zoom / 2.0;
        let starts = st.dots_at(&sessions, st.start).into_iter().map(|at| {
            let (x, y) = if st.vertical { (mid, at) } else { (at, mid + st.low) };
            (b.pill.x + x * zoom, b.pill.y + y * zoom, st.dot / 2.0 * zoom)
        });
        let ends = self
            .panel(&sessions.iter().collect::<Vec<_>>())
            .spots()
            .into_iter()
            .map(|(x, y, r)| (b.panel.x + x, b.panel.y + y, r));
        let burrow = st.look == Look::Burrow;
        let sky = self.limit_view(st.now).sky();
        // As what is nearer has them.
        let detail = self.detailed(e >= 0.5);
        let mut p = Painter { pix: &mut pix, scale, fonts: &mut self.fonts, pal: self.cfg.colors };
        // The pill and the panel were drawn without their edges: the outline has one.
        let edge = if burrow { BURROW_EDGE } else { p.pal.text.a(PILL_EDGE + (PANEL_EDGE - PILL_EDGE) * e) };
        let i = if burrow { 0.5 } else { 0.75 };
        p.rrect(shape.x + i, shape.y + i, shape.w - 2.0 * i, shape.h - 2.0 * i, radius - i, None, Some((edge, 1.0)));
        let mut light = burrow::light(sky, shape.w);
        light.x += shape.x;
        let scene = Scene { news: None, pointer: None, hush: false, detail, light: Some(light), ..st.scene };
        for (i, ((s, a), z)) in sessions.iter().zip(starts).zip(ends).enumerate() {
            let lerp = |a: f32, b: f32| a + (b - a) * e;
            let (x, y, r) = (lerp(a.0, z.0), lerp(a.1, z.1), lerp(a.2, z.2));
            art::draw(&mut p, &Figure { s, i, x, y, r, now: st.now, t }, &scene);
        }
        Some(pix)
    }
}
