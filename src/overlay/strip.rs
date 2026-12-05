//! The macOS menu bar strip: the pill on the bare menu bar.

use super::Core;
use super::lineup::{View, urgent_color};
use super::pill::{draw_countdown, draw_dots};
use super::style::{CLOCK, GAP, LABEL_SIZE, STRIP_PAD, Style};
use super::usage::{LimitView, stable_width};
use crate::render::Painter;
use crate::session::Session;
use tiny_skia::Pixmap;

pub(super) const STRIP_MAX: usize = 8;
pub(super) const STRIP_LABEL_MAX: f32 = 100.0;
pub(super) const USAGE: f32 = 9.0;

/// What the menu bar strip shows after its dots, measured once for size and drawing.
pub(super) struct StripParts {
    pub(super) shown: usize,
    pub(super) more: usize,
    pub(super) label: Option<String>,
    pub(super) countdown: Option<String>,
    pub(super) usage: Option<f32>,
    pub(super) lv: LimitView,
}

pub(super) fn draw_strip(
    p: &mut Painter,
    w: f32,
    mid: f32,
    sessions: &[Session],
    parts: &StripParts,
    t: f32,
    mut st: Style,
) {
    if sessions.is_empty() && parts.countdown.is_none() {
        p.ring(w / 2.0, mid, 2.5, 1.1, p.pal.faint.a(0.8));
        return;
    }
    let mut x = STRIP_PAD;
    let shown = &sessions[..parts.shown];
    draw_dots(p, x, mid, shown, t, &mut st);
    if !shown.is_empty() {
        x += st.dots_len(shown) + GAP;
    }
    let cy = mid;
    if parts.more > 0 {
        x += p.text(&format!("+{}", parts.more), x, cy + 4.0, LABEL_SIZE, true, p.pal.subtle) + GAP;
    }
    if let Some(label) = &parts.label {
        let text = p.fonts.fit(label, LABEL_SIZE, true, STRIP_LABEL_MAX);
        x += p.text(&text, x, cy + 4.0, LABEL_SIZE, true, urgent_color(&p.pal, sessions)) + GAP;
    }
    if let Some(c) = &parts.countdown {
        x += draw_countdown(p, x, cy, c, st.vertical, p.pal.error) + GAP;
    }
    if let Some(pct) = parts.usage {
        let (ux, r) = (x + USAGE / 2.0, USAGE / 2.0 - 0.75);
        p.ring(ux, cy, r, 1.5, p.pal.text.a(0.18));
        if pct > 0.0 {
            let sweep = (pct / 100.0).min(1.0) * std::f32::consts::TAU;
            p.arc(ux, cy, r, -std::f32::consts::FRAC_PI_2, sweep, 1.5, parts.lv.ring_color(&p.pal, pct));
        }
    }
}

impl Core {
    pub(super) fn strip_parts(&self, view: &View) -> StripParts {
        let lv = self.limit_view(self.clock.now_ms());
        let n = view.sessions.len();
        StripParts {
            shown: n.min(STRIP_MAX),
            more: view.sessions.iter().skip(STRIP_MAX).filter(|s| s.left.is_none()).count(),
            label: self.urgent_label(view),
            countdown: lv.countdown(),
            // The countdown already says the limit is hit.
            usage: lv.session.filter(|_| lv.blocked.is_none()),
            lv,
        }
    }

    /// Size in logical px of the menu bar strip, `h` tall.
    pub fn strip_size(&self, h: f32) -> (u32, u32) {
        let hh = h.ceil() as u32;
        if let Some((_, text)) = &self.flash {
            let w = STRIP_PAD * 2.0 + 2.0 + self.fonts.measure(text, LABEL_SIZE, true);
            return (w.ceil() as u32, hh);
        }
        let view = self.lineup();
        if self.hidden_in(&view) {
            return (1, hh);
        }
        let parts = self.strip_parts(&view);
        let mut items = Vec::new();
        if parts.shown == 0 {
            if parts.countdown.is_none() {
                return (hh, hh);
            }
        } else {
            let st = self.style();
            items.push(st.dots_len(view.sessions[..parts.shown].iter().copied()));
        }
        if parts.more > 0 {
            items.push(self.fonts.measure(&format!("+{}", parts.more), LABEL_SIZE, true));
        }
        if let Some(label) = &parts.label {
            items.push(self.fonts.measure(label, LABEL_SIZE, true).min(STRIP_LABEL_MAX));
        }
        if let Some(c) = &parts.countdown {
            items.push(CLOCK + 4.0 + stable_width(&self.fonts, c, LABEL_SIZE));
        }
        if parts.usage.is_some() {
            items.push(USAGE);
        }
        let gaps = items.len().saturating_sub(1) as f32 * GAP;
        let w = STRIP_PAD * 2.0 + items.iter().sum::<f32>() + gaps;
        (w.ceil() as u32, hh)
    }

    /// Paint the menu bar strip: the pill's dots, label and countdown on the bare menu bar, and
    /// 5 hour usage as a small ring at the end. `light` picks colors that read on a light bar.
    pub fn render_strip(&mut self, w: u32, h: u32, scale: f32, light: bool) -> Option<Pixmap> {
        self.start_frame();
        let bw = (w as f32 * scale).round().max(1.0) as u32;
        let bh = (h as f32 * scale).round().max(1.0) as u32;
        let mut pix = Pixmap::new(bw, bh)?;
        let t = self.clock.since(self.start).as_secs_f32();
        let sessions = self.cast();
        let view = View { sessions: sessions.iter().collect() };
        let hidden = self.hidden_in(&view);
        let parts = self.strip_parts(&view);
        let flash = self.flash.as_ref().map(|(_, text)| text.to_string());
        let pal = if light { self.cfg.colors.on_light() } else { self.cfg.colors };
        let mut st = self.style();
        if self.hover_strip {
            st.scene.pointer = self.hover.map(|(x, y)| (x as f32, y as f32));
        }
        let mut p = Painter { pix: &mut pix, scale, fonts: &mut self.fonts, pal };
        p.clear();
        let (w, cy) = (w as f32, h as f32 / 2.0);
        if let Some(text) = flash {
            p.text(&text, STRIP_PAD + 1.0, cy + 4.0, LABEL_SIZE, true, p.pal.text);
        } else if !hidden {
            draw_strip(&mut p, w, cy, &sessions, &parts, t, st);
        }
        Some(pix)
    }
}
