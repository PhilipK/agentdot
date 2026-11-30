//! One frame: how large it is, when it is due, and painting it.

use super::Core;
use super::lineup::{View, shares};
use super::panel::{ASK_MAX, ASK_SIZE, draw_panel};
use super::pill::{draw_flash, draw_pill};
use super::style::{CLOCK, FOOT_H, GAP, LABEL_SIZE, LARGE, PAD, PANEL_PAD, ROW_H, Style};
use super::usage::stable_width;
use crate::art;
use crate::render::Painter;
use crate::session::Status;
use std::time::Duration;
use tiny_skia::Pixmap;

/// Premultiplied RGBA (tiny-skia) to premultiplied BGRA, the byte order of Wayland ARGB8888,
/// Win32 DIBs and CoreGraphics 32 bit little endian.
pub fn to_bgra(src: &[u8], dst: &mut [u8]) {
    for (d, s) in dst.as_chunks_mut::<4>().0.iter_mut().zip(src.as_chunks::<4>().0) {
        d[0] = s[2];
        d[1] = s[1];
        d[2] = s[0];
        d[3] = s[3];
    }
}

impl Core {
    pub(super) fn style(&self) -> Style {
        self.style_for(self.expanded)
    }

    /// The style of the panel when `open`, or of the pill.
    pub(super) fn style_for(&self, open: bool) -> Style {
        let mut st = Style { now: self.clock.now_ms(), ..Style::new(&self.cfg, self.bar) };
        if open {
            let room = st.panel_w - 12.0 - st.text_x;
            let sessions = self.lineup().sessions;
            st.shares = shares(&sessions);
            for s in &sessions {
                let asks = matches!(s.status, Status::NeedsInput | Status::Error) && !s.limited;
                if asks && !s.activity.is_empty() {
                    st.asks.insert(s.id.clone(), self.fonts.wrap(&s.activity, ASK_SIZE, false, room, ASK_MAX));
                }
            }
            if let Some(h) = self.screen_h {
                // The far end keeps the same distance from the edge as a pill in the corner.
                let gap = if self.bar { 0 } else { self.cfg.gaps().1 };
                st.fit(&sessions, h - (gap + self.cfg.margin) as f32 - PANEL_PAD * 2.0 - FOOT_H);
            }
        }
        st
    }

    /// How much larger than its nominal size the window's content is drawn right now.
    pub(super) fn zoom(&self) -> f32 {
        self.zoom_for(self.expanded)
    }

    /// How much larger than nominal the panel when `open`, or the pill, is drawn.
    pub(super) fn zoom_for(&self, open: bool) -> f32 {
        if self.cfg.large.pill() && !open && !self.bar { LARGE } else { 1.0 }
    }

    /// Window size in logical px. While the pill grows into the panel or shrinks back, the window
    /// has room for both.
    pub fn desired_size(&self) -> (u32, u32) {
        let view = self.lineup();
        if self.openness().is_some() {
            let (a, b) = (self.panel_size(&view), self.pill_size(&view));
            return (a.0.max(b.0), a.1.max(b.1));
        }
        if self.expanded {
            return self.panel_size(&view);
        }
        self.pill_size(&view)
    }

    /// Size of the panel in logical px.
    pub(super) fn panel_size(&self, view: &View) -> (u32, u32) {
        let st = self.style_for(true);
        let rows: f32 = view.sessions.iter().map(|s| st.session_h(s)).sum();
        let h = PANEL_PAD * 2.0 + rows.max(ROW_H) + FOOT_H;
        (st.panel_w as u32, h.ceil() as u32)
    }

    /// Size of the pill, or of what stands in for it, in logical px.
    pub(super) fn pill_size(&self, view: &View) -> (u32, u32) {
        let n = view.sessions.len();
        let lv = self.limit_view(self.clock.now_ms());
        if self.bar {
            return (1, 1);
        }
        if self.flash.is_none() && !self.dragging() && self.pill_hidden(view) {
            return (1, 1);
        }
        let st = self.style_for(false);
        let zoom = self.zoom_for(false);
        let sized = |(w, h): (f32, f32)| ((w * zoom).ceil() as u32, (h * zoom).ceil() as u32);
        if let Some((_, text)) = self.flash {
            return sized((PAD * 2.0 + 4.0 + self.fonts.measure(text, LABEL_SIZE, true), st.pill_h));
        }
        let countdown = lv.countdown().map(|c| CLOCK + 4.0 + stable_width(&self.fonts, &c, LABEL_SIZE));
        if n == 0 {
            return sized(st.pill(countdown.map_or(st.pill_h, |len| PAD * 2.0 + len)));
        }
        let mut len = st.start + st.dots_len(view.sessions.iter().copied()) + st.end;
        if let Some(label) = self.urgent_label(view) {
            len += GAP + st.sign + self.fonts.measure(&label, LABEL_SIZE, true).min(120.0);
        }
        if let Some(c) = countdown {
            len += GAP + st.sign + c;
        }
        sized(st.pill(len))
    }

    pub(super) fn animating(&self) -> bool {
        if self.morph.is_some() {
            return true;
        }
        // Critters always breathe, blink or look around.
        if self.cfg.critters && !self.hidden() && !(self.state.sessions.is_empty() && self.leaving.is_empty()) {
            return true;
        }
        self.busy()
    }

    /// Some dot's status calls for motion.
    pub(super) fn busy(&self) -> bool {
        if self.hidden() {
            return false;
        }
        self.state.sessions.values().any(|s| match s.status {
            Status::Working => true,
            Status::NeedsInput => true,
            Status::Error => !s.seen,
            _ => false,
        })
    }

    /// True when it is time for the next `render`, as something changed or is to move on. Motion
    /// keeps to the pace of `interval`, however often the backend asks: the mouse and the hooks
    /// wake it far more often.
    pub fn needs_draw(&self) -> bool {
        if self.dirty {
            return true;
        }
        // Timers are not exact: one that is a little early must not cost a frame.
        let due = || self.drawn.is_none_or(|at| self.clock.since(at) >= self.interval() * 3 / 4);
        (self.moved || self.animating()) && due()
    }

    /// How long the backend may sleep before the next `tick`.
    pub fn interval(&self) -> Duration {
        let pace = self.pace();
        if self.moved { pace.min(Duration::from_millis(33)) } else { pace }
    }

    pub(super) fn pace(&self) -> Duration {
        // macOS polls the pointer while the button is held.
        if self.press.is_some() || self.morph.is_some() {
            return Duration::from_millis(16);
        }
        if self.cfg.critters && !self.hidden() {
            let now = self.clock.now_ms();
            if !self.leaving.is_empty() || self.state.sessions.values().any(|s| art::lively(s, now)) {
                return Duration::from_millis(33);
            }
        }
        if self.busy() || self.hover_since.is_some() || self.left_at.is_some() {
            Duration::from_millis(50)
        } else if self.animating() {
            // Nothing but breathing and blinking: go easy on the CPU while only the pill shows.
            Duration::from_millis(if self.expanded { 66 } else { 200 })
        } else {
            Duration::from_millis(500)
        }
    }

    pub(super) fn start_frame(&mut self) {
        self.dirty = false;
        self.moved = false;
        self.drawn = Some(self.clock.now());
    }

    /// Paint a frame of logical size `w` x `h` at `scale` device px per logical px.
    pub fn render(&mut self, w: u32, h: u32, scale: f32) -> Option<Pixmap> {
        self.start_frame();
        if let Some(b) = self.between(&self.lineup()) {
            return self.render_between(w, h, scale, &b);
        }
        self.paint(self.expanded, w, h, scale, false)
    }

    /// Paint the panel when `open`, or the pill, `w` x `h` logical px. With `ghost` the critters
    /// are left out.
    pub(super) fn paint(&mut self, open: bool, w: u32, h: u32, scale: f32, ghost: bool) -> Option<Pixmap> {
        let bw = (w as f32 * scale).round().max(1.0) as u32;
        let bh = (h as f32 * scale).round().max(1.0) as u32;
        let mut pix = Pixmap::new(bw, bh)?;
        let t = self.clock.since(self.start).as_secs_f32();

        // Take what we need out of self so the painter can borrow fonts mutably.
        let expanded = open;
        let opacity = self.cfg.opacity;
        let now_ms = self.clock.now_ms();
        let hit = self.hover.and_then(|(x, y)| self.hit(x, y));
        let sessions = self.cast();
        let label = self.urgent_label(&View { sessions: sessions.iter().collect() });
        let hidden = self.hidden();
        let flash = self.flash.map(|(_, text)| text);
        let lv = self.limit_view(now_ms);
        let mut st = Style { ghost, ..self.style_for(open) };
        let zoom = self.zoom_for(open);
        if !self.hover_strip {
            st.scene.pointer = self.hover.map(|(x, y)| (x as f32 / zoom, y as f32 / zoom));
        }
        // What is drawn below knows nothing of the zoom.
        let (w, h) = (w as f32 / zoom, h as f32 / zoom);
        let mut p = Painter { pix: &mut pix, scale: scale * zoom, fonts: &mut self.fonts, pal: self.cfg.colors };
        p.clear();
        if expanded {
            draw_panel(&mut p, w, h, &sessions, hit.as_ref(), t, &lv, st);
        } else if self.bar {
            // The strip carries the collapsed view.
        } else if let Some(text) = flash {
            draw_flash(&mut p, w, st.pill_h, text, opacity);
        } else if !hidden {
            draw_pill(&mut p, (w, h), &sessions, label.as_deref(), t, opacity, &lv, st);
        }
        Some(pix)
    }
}
