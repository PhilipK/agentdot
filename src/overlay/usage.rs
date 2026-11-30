//! Plan usage, as one frame shows it.

use super::Core;
use crate::art::burrow::Sky;
use crate::limits::{self, Hit};
use crate::render::{Fonts, Painter, Palette, Rgba};

/// Usage level: done color, then warning from 50%, attention from 80%, error from 95%.
pub(super) fn level_color(pal: &Palette, pct: f32) -> Rgba {
    match pct {
        p if p >= 95.0 => pal.error,
        p if p >= 80.0 => pal.attention,
        p if p >= 50.0 => pal.warning,
        _ => pal.done,
    }
}

/// Width of a ticking text, measured with all digits as 0 so the pill does not jitter.
pub(super) fn stable_width(fonts: &Fonts, text: &str, size: f32) -> f32 {
    let zeros: String = text.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
    fonts.measure(&zeros, size, true).max(fonts.measure(text, size, true))
}

/// Less than this into the 5 hours, the pace says little.
pub(super) const EARLY_MS: u64 = 20 * 60_000;

/// Running out this close to the reset is not worth a word.
pub(super) const SLACK_MS: u64 = 10 * 60_000;

/// Usage limit data one frame needs.
#[derive(Clone, Copy, Default)]
pub(super) struct LimitView {
    /// 5 hour usage percent, when known and enabled.
    pub(super) session: Option<f32>,
    pub(super) week: Option<f32>,
    /// Millis until the 5 hour window resets.
    pub(super) resets_in: Option<u64>,
    /// Active limit hit and millis until it lifts.
    pub(super) blocked: Option<(Hit, u64)>,
    /// Color usage by level instead of the steady `usage` color.
    pub(super) levels: bool,
}

impl LimitView {
    pub(super) fn color(&self, pal: &Palette, pct: f32) -> Rgba {
        if self.levels { level_color(pal, pct) } else { pal.usage }
    }

    /// Color of the ring around the pill, which keeps clear of the colors sessions are called out
    /// in until the limit is close.
    pub(super) fn ring_color(&self, pal: &Palette, pct: f32) -> Rgba {
        if self.levels && pct >= 95.0 { pal.error } else { pal.usage }
    }

    /// How much of the 5 hours has gone by, 0 to 1, once enough has to say something of the pace.
    pub(super) fn pace(&self) -> Option<f32> {
        self.session?;
        let gone = limits::SESSION_MS.checked_sub(self.resets_in?)?;
        (gone >= EARLY_MS).then(|| gone as f32 / limits::SESSION_MS as f32)
    }

    /// Millis until the 5 hour limit is hit at the pace so far, when that is well before it resets.
    pub(super) fn runs_out_in(&self) -> Option<u64> {
        let (used, pace, left) = (self.session?, self.pace()?, self.resets_in?);
        if !(1.0..100.0).contains(&used) {
            return None;
        }
        let gone = pace as f64 * limits::SESSION_MS as f64;
        let lasts = (gone * (100.0 - used as f64) / used as f64) as u64;
        (lasts + SLACK_MS < left).then_some(lasts)
    }

    pub(super) fn sky(&self) -> Sky {
        match (self.blocked, self.session) {
            (Some(_), _) => Sky::Night,
            (None, Some(pct)) => Sky::Day { used: pct / 100.0, levels: self.levels },
            (None, None) => Sky::Plain,
        }
    }

    pub(super) fn countdown(&self) -> Option<String> {
        self.blocked.map(|(_, left)| limits::countdown(left))
    }
}

/// Usage line at the bottom of the panel: 5 hour usage with a bar, or the countdown while limited.
/// `w` is where the line has to end, left of the cog.
pub(super) fn draw_limit_row(p: &mut Painter, w: f32, top: f32, lv: &LimitView) {
    let (x, right) = (14.0, w - 4.0);
    let base = top + 14.5;
    if let Some((hit, left)) = lv.blocked {
        let what = if hit.weekly { "Weekly limit" } else { "Usage limit" };
        p.text(what, x, base, 11.0, true, p.pal.error);
        let c = format!("resumes in {}", limits::countdown(left));
        let cw = p.fonts.measure(&c, 11.0, true);
        p.text(&c, right - cw, base, 11.0, true, p.pal.text);
        return;
    }
    let Some(pct) = lv.session else { return };
    let num = format!("{pct:.0}%");
    let nw = p.text(&num, x, base, 11.0, true, lv.color(&p.pal, pct));
    let bx = x + nw.max(p.fonts.measure("100%", 11.0, true)) + 6.0;
    let bar_w = 60.0;
    let by = base - 5.5;
    p.rrect(bx, by, bar_w, 3.0, 1.5, Some(p.pal.text.a(0.10)), None);
    if pct > 0.0 {
        p.rrect(bx, by, (bar_w * pct / 100.0).max(3.0), 3.0, 1.5, Some(lv.color(&p.pal, pct)), None);
    }
    let mut info = Vec::new();
    let lasts = lv.runs_out_in().map(|ms| format!("lasts {}", limits::short(ms)));
    if let Some(r) = lv.resets_in {
        let word = if lasts.is_some() { "of" } else { "resets" };
        info.push(format!("{word} {}", limits::short(r)));
    }
    if let Some(wk) = lv.week {
        info.push(format!("week {wk:.0}%"));
    }
    let info = info.join(" · ");
    let avail = right - (bx + bar_w + 8.0);
    let info = p.fonts.fit(&info, 10.5, false, avail);
    let iw = p.fonts.measure(&info, 10.5, false);
    p.text(&info, right - iw, base, 10.5, false, p.pal.faint);
    if let Some(lasts) = lasts {
        let lw = p.fonts.measure(&lasts, 10.5, false);
        let c = if lv.levels { p.pal.attention } else { p.pal.subtle };
        p.text(&lasts, right - iw - 4.0 - lw, base, 10.5, false, c);
    }
}

impl Core {
    pub(super) fn limit_view(&self, now: u64) -> LimitView {
        let l = &self.state.limits;
        let show = self.cfg.show_session_limit;
        LimitView {
            session: l.session_used(now).filter(|_| show),
            week: l.seven_day.map(|w| w.used_at(now)).filter(|_| show),
            resets_in: l.five_hour.map(|w| w.resets_at).filter(|&r| r > now).map(|r| r - now),
            blocked: l.blocked(now).map(|h| (h, h.until - now)),
            levels: self.cfg.session_limit_levels,
        }
    }
}
