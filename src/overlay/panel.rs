//! The panel: a row for each session, with all there is to tell about it.

use super::icons::{draw_bubble, draw_cog};
use super::messages::can_message;
use super::pointer::Target;
use super::style::{BURROW_EDGE, CRITTER_ROW_R, FOOT_H, PANEL_EDGE, PANEL_PAD, PANEL_R, ROW_H, SUB_H, Style};
use super::usage::{LimitView, draw_limit_row};
use crate::art::{self, Figure, Look, status_color};
use crate::art::burrow::{self, Sky};
use crate::limits;
use crate::render::Painter;
use crate::session::{Agent, Denial, Session, Status, Subagent};

/// Settings cog: its center's distance from the panel's right edge, and the click target size.
pub(super) const COG_X: f32 = 17.0;
pub(super) const COG_HIT: f32 = 24.0;

/// Room the speech bubble takes beside a hovered row's time, and its click target size.
pub(super) const BUBBLE_ROOM: f32 = 20.0;
pub(super) const BUBBLE_HIT: f32 = 22.0;

/// Center of the speech bubble of the row whose block starts at `top`, at the right end of the
/// row's first line.
pub(super) fn bubble_at(panel_w: f32, top: f32, lead: f32) -> (f32, f32) {
    (panel_w - 12.0 - 7.0, top + lead + 12.0)
}

pub(super) const SUB_MAX: usize = 4;

/// Row of a folded session, and the radius of its critter.
pub(super) const FOLDED_H: f32 = 26.0;
pub(super) const FOLDED_R: f32 = 8.0;

/// Most lines a question takes, and its size.
pub(super) const ASK_MAX: usize = 4;
pub(super) const ASK_SIZE: f32 = 11.5;
pub(super) const ANSWER: &str = "Answer in terminal";

/// Between the branch and the activity after it, with a dot in the middle.
pub(super) const DETAIL_GAP: f32 = 11.0;

/// Subagents listed under a session, running first then most recently finished, capped,
/// plus how many did not fit.
pub(super) fn sub_rows(s: &Session) -> (Vec<&Subagent>, usize) {
    let mut v: Vec<&Subagent> = s.subagents.iter().collect();
    v.sort_by_key(|a| (!a.running(), std::cmp::Reverse(a.finished), a.started));
    let more = v.len().saturating_sub(SUB_MAX);
    v.truncate(SUB_MAX);
    (v, more)
}

/// The session's title, if it has one. It takes the line under the project, and the activity moves
/// down next to the branch.
pub(super) fn title(s: &Session) -> Option<&str> {
    s.title.as_deref().filter(|t| !t.is_empty())
}

/// Waits for an answer in its terminal.
pub(super) fn answerable(s: &Session) -> bool {
    s.status == Status::NeedsInput && s.left.is_none()
}

/// An idle session with nothing to tell takes a single line in the panel.
pub(super) fn folded(s: &Session) -> bool {
    s.status == Status::Idle && s.subagents.is_empty() && s.denials.is_empty() && s.task_progress().is_none()
}

pub(super) fn ago(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        _ => format!("{}h{:02}", s / 3600, (s % 3600) / 60),
    }
}

/// One compact subagent row centered on `cy`, text starting at `x`.
pub(super) fn draw_subagent(p: &mut Painter, (x, cy): (f32, f32), right: f32, a: &Subagent, parent: &Session, t: f32, st: &Style) {
    let now = st.now;
    let dx = x - 8.0;
    if a.running() {
        art::subagent(p, st.look, parent, dx, cy, t);
    } else {
        p.circle(dx, cy, 2.2, p.pal.done.a(0.7));
    }
    let end = a.finished.unwrap_or(now);
    let time = ago(end.saturating_sub(a.started));
    let tw = p.fonts.measure(&time, 10.5, false);
    p.text(&time, right - tw, cy + 3.5, 10.5, false, p.pal.faint);

    let avail = right - tw - 8.0 - x;
    let (name_c, act_c) = if a.running() { (p.pal.text.a(0.85), p.pal.subtle) } else { (p.pal.faint, p.pal.faint) };
    let name = p.fonts.fit(a.label(), 10.5, false, avail * 0.55);
    let used = p.text(&name, x, cy + 3.5, 10.5, false, name_c);
    let rest = avail - used - 4.0;
    if rest > 30.0 && !a.activity.is_empty() {
        let act = p.fonts.fit(&format!("· {}", a.activity), 10.5, false, rest);
        p.text(&act, x + used + 4.0, cy + 3.5, 10.5, false, act_c);
    }
}

/// The single line of a session that is idle: its project, title and for how long.
pub(super) fn draw_folded(p: &mut Painter, x: f32, y: f32, right: f32, s: &Session, now: u64) {
    let time = ago(now.saturating_sub(s.since));
    let tw = p.fonts.measure(&time, 10.5, false);
    p.text(&time, right - tw, y, 10.5, false, p.pal.faint);
    let avail = right - tw - 8.0 - x;
    let name = p.fonts.fit(&s.project(), 12.5, true, avail);
    let used = p.text(&name, x, y, 12.5, true, p.pal.subtle);
    let rest = avail - used - 8.0;
    let more = title(s).map_or_else(|| s.activity.clone(), str::to_string);
    if rest > 30.0 {
        let more = p.fonts.fit(&more, 11.5, false, rest);
        p.text(&more, x + used + 8.0, y, 11.5, false, p.pal.faint);
    }
}

/// Branch line: two commits on a trunk with a third branching off, and the name. Returns the width
/// of the name.
pub(super) fn draw_branch(p: &mut Painter, x: f32, cy: f32, right: f32, branch: &str) -> f32 {
    let (dx, c) = (x - 8.0, p.pal.subtle);
    p.rrect(dx - 2.9, cy - 2.6, 1.0, 5.2, 0.5, Some(c), None);
    p.arc(dx - 2.4, cy - 2.2, 4.6, 0.25, std::f32::consts::FRAC_PI_2 - 0.25, 1.0, c);
    for (x, y) in [(dx - 2.4, cy - 3.2), (dx - 2.4, cy + 3.2), (dx + 2.4, cy - 2.2)] {
        p.circle(x, y, 1.5, c);
    }
    let name = p.fonts.fit(branch, 10.5, false, right - x);
    p.text(&name, x, cy + 3.5, 10.5, false, c)
}

/// Task list line: a progress pie, "done/total", and the task in progress (or next up).
pub(super) fn draw_tasks(p: &mut Painter, x: f32, cy: f32, right: f32, s: &Session) {
    let Some((done, total)) = s.task_progress() else { return };
    let dx = x - 8.0;
    let frac = done as f32 / total as f32;
    p.ring(dx, cy, 3.0, 1.2, p.pal.done.a(0.25));
    if done > 0 {
        p.arc(dx, cy, 3.0, -std::f32::consts::FRAC_PI_2, frac * std::f32::consts::TAU, 1.2, p.pal.done);
    }
    let count = format!("{done}/{total}");
    let used = p.text(&count, x, cy + 3.5, 10.5, true, p.pal.done);
    let line = match s.current_task() {
        Some(t) => t.label().to_string(),
        None => "All tasks done".into(),
    };
    let avail = right - x - used - 6.0;
    if avail > 30.0 {
        let line = p.fonts.fit(&line, 10.5, false, avail);
        p.text(&line, x + used + 6.0, cy + 3.5, 10.5, false, p.pal.text.a(0.85));
    }
}

/// Auto mode denial line: a no entry sign, the latest refused call and why.
pub(super) fn draw_denials(p: &mut Painter, x: f32, cy: f32, right: f32, denials: &[Denial], now: u64) {
    let Some(last) = denials.last() else { return };
    let dx = x - 8.0;
    p.ring(dx, cy, 3.0, 1.1, p.pal.error);
    p.rrect(dx - 1.9, cy - 0.55, 3.8, 1.1, 0.5, Some(p.pal.error), None);
    let time = ago(now.saturating_sub(last.at));
    let tw = p.fonts.measure(&time, 10.5, false);
    p.text(&time, right - tw, cy + 3.5, 10.5, false, p.pal.faint);
    let avail = right - tw - 8.0 - x;
    let head = match denials.len() {
        1 => format!("Denied · {}", last.what),
        n => format!("Denied {n}× · {}", last.what),
    };
    // The call matters more than the verdict: the reason gets what is left.
    let head = p.fonts.fit(&head, 10.5, false, if last.reason.is_some() { avail - 40.0 } else { avail });
    let used = p.text(&head, x, cy + 3.5, 10.5, false, p.pal.error);
    let rest = avail - used - 4.0;
    if let Some(reason) = last.reason.as_deref().filter(|_| rest > 30.0) {
        let reason = p.fonts.fit(&format!("· {reason}"), 10.5, false, rest);
        p.text(&reason, x + used + 4.0, cy + 3.5, 10.5, false, p.pal.faint);
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_panel(
    p: &mut Painter,
    w: f32,
    h: f32,
    sessions: &[Session],
    hit: Option<&Target>,
    t: f32,
    lv: &LimitView,
    mut st: Style,
) {
    let now = st.now;
    let news = art::news(sessions, now);
    st.scene.news = news.map(|i| {
        let above: f32 = sessions[..i].iter().map(|s| st.session_h(s)).sum();
        (i, st.row_x, PANEL_PAD + above + st.row_y())
    });
    let spots = panel_spots(&st, sessions);
    let burrow = st.look == Look::Burrow && !sessions.is_empty();
    if burrow {
        draw_panel_landscape(p, w, h, &spots, t, lv, &st);
    } else {
        p.rrect(0.75, 0.75, w - 1.5, h - 1.5, PANEL_R, Some(p.pal.background.a(0.95)), (!st.ghost).then_some((p.pal.text.a(PANEL_EDGE), 1.0)));
    }
    if sessions.is_empty() {
        p.text("No agent sessions running", 14.0, PANEL_PAD + ROW_H / 2.0 + 4.0, 12.0, false, p.pal.subtle);
    }
    let mut next = PANEL_PAD;
    for (i, (s, &(_, dot_y, dot_r))) in sessions.iter().zip(&spots).enumerate() {
        let top = next;
        let block = st.session_h(s);
        next += block;
        let on_bubble = hit == Some(&Target::Message(s.id.clone()));
        let hovered = on_bubble || hit == Some(&Target::Session(s.id.clone()));
        let call = (s.status.is_urgent() && !s.seen && s.left.is_none()).then(|| status_color(&p.pal, s.status));
        if hovered || call.is_some() {
            let fill = call.map_or(p.pal.text.a(0.07), |c| c.a(if hovered { 0.17 } else { 0.11 }));
            p.rrect(PANEL_PAD, top + 1.0, w - PANEL_PAD * 2.0, block - 2.0, 8.0, Some(fill), None);
        }
        let small = st.folded(s);
        // Beside a critter saying goodbye the row fades, then closes.
        let fade = art::fade(s, now);
        let f = Figure { s, i, x: st.row_x, y: dot_y, r: dot_r, now, t };
        let goodbye = |p: &mut Painter| {
            if !st.ghost {
                art::draw(p, &f, &st.scene);
            }
        };
        if fade <= 0.0 {
            goodbye(p);
            continue;
        }
        if s.left.is_some() || st.ghost {
            // Drawn last, over its fading row, or on its way to here.
        } else if st.look.animals() {
            art::draw(p, &f, &st.scene);
            // Beside the top of its head, however large that is.
            let out = (dot_r - CRITTER_ROW_R) * 0.6;
            // Animals ask with their arms.
            if !answerable(s) {
                art::draw_say(p, st.row_x + 2.0 + out, dot_y - dot_r - 9.0, s, now, t);
            }
        } else {
            art::draw(p, &f, &st.scene);
        }

        let x = st.text_x;
        let right = w - 12.0;
        if small {
            draw_folded(p, x, top + FOLDED_H / 2.0 + 4.0, right, s, now);
            if s.left.is_some() {
                let veil = p.pal.background.a(1.0 - fade);
                p.rrect(PANEL_PAD, top, w - PANEL_PAD * 2.0, block, 0.0, Some(veil), None);
                goodbye(p);
            }
            continue;
        }
        let (l1, l2) = (top + st.lead() + 16.0, top + st.lead() + 30.5);
        let time = ago(now.saturating_sub(s.since));
        // With messages on, a hovered row that can take one offers a bubble at the end of its
        // first line.
        let time_right = if st.messages && hovered && s.left.is_none() && can_message(s) {
            let (bx, by) = bubble_at(w, top, st.lead());
            draw_bubble(p, bx, by, on_bubble);
            right - BUBBLE_ROOM
        } else {
            right
        };
        let tw = p.fonts.measure(&time, 10.5, false);
        p.text(&time, time_right - tw, l1, 10.5, false, p.pal.faint);

        let avail = time_right - tw - 8.0 - x;
        let project = s.project();
        let name = p.fonts.fit(&project, 12.5, true, avail);
        let used = p.text(&name, x, l1, 12.5, true, p.pal.text);
        let title = title(s);
        let rest = avail - used - 4.0;
        if title.is_none() && s.origin.agent == Agent::Copilot && rest > 40.0 {
            let tt = p.fonts.fit("· Copilot", 11.5, false, rest);
            p.text(&tt, x + used + 4.0, l1, 11.5, false, p.pal.subtle);
        }
        if let Some(title) = title {
            let tt = p.fonts.fit(title, 11.5, false, right - x);
            p.text(&tt, x, l2, 11.5, false, p.pal.text);
        }

        let act_color = match s.status {
            Status::Working | Status::Idle => p.pal.subtle,
            other => status_color(&p.pal, other),
        };
        let activity = match (s.limited, lv.blocked) {
            (true, Some((_, left))) => format!("Usage limit · resumes in {}", limits::countdown(left)),
            (true, None) => "Usage limit lifted · ready to resume".into(),
            _ => s.activity.clone(),
        };
        let sx = x + 10.0;
        let line_y = |j: usize| top + st.sub_top() + (j as f32 + 0.5) * SUB_H;
        // With a title the activity shares the third line with the branch.
        let (act_y, act_size) = if title.is_some() { (line_y(0) + 3.5, 10.5) } else { (l2, 11.5) };
        let mut act_right = right;
        if let Some(q) = s.quiet_since.filter(|_| s.status == Status::Working) {
            let quiet = format!("quiet {}", ago(now.saturating_sub(q)));
            let qw = p.fonts.measure(&quiet, 10.5, false);
            p.text(&quiet, right - qw, act_y, 10.5, false, p.pal.warning);
            act_right = right - qw - 8.0;
        }
        // A question or failure has lines of its own, the first one in place of a missing title.
        let asks = st.asks.get(&s.id);
        let mut act_x = x;
        if let Some(branch) = &s.branch {
            if title.is_some() && asks.is_none() {
                // A long branch leaves the activity at least half of the line.
                let act_w = p.fonts.measure(&activity, act_size, false) + DETAIL_GAP;
                let room = act_right - sx;
                let used = draw_branch(p, sx, line_y(0), sx + (room - act_w).max(room / 2.0), branch);
                p.text("·", sx + used + 4.0, act_y, act_size, false, p.pal.subtle);
                act_x = sx + used + DETAIL_GAP;
            } else {
                draw_branch(p, sx, line_y(0), right, branch);
            }
        }
        let mut j = usize::from(st.has_detail(s));
        match asks {
            None => {
                let act = p.fonts.fit(&activity, act_size, false, act_right - act_x);
                p.text(&act, act_x, act_y, act_size, false, act_color);
            }
            Some(lines) => {
                if let (None, Some(first)) = (title, lines.first()) {
                    p.text(first, x, l2, ASK_SIZE, false, act_color);
                }
                for line in st.ask(s) {
                    p.text(line, x, line_y(j) + 3.5, ASK_SIZE, false, act_color);
                    j += 1;
                }
            }
        }
        if answerable(s) {
            let cy = line_y(j);
            let long = p.fonts.measure(ANSWER, 10.5, true);
            let (fill, ink) = match hovered {
                true => (p.pal.attention, p.pal.background),
                false => (p.pal.attention.a(0.18), p.pal.attention),
            };
            p.rrect(x, cy - 7.0, long + 14.0, 16.0, 5.0, Some(fill), None);
            p.text(ANSWER, x + 7.0, cy + 4.8, 10.5, true, ink);
            j += 1;
        }

        if let Some(other) = st.shares.get(&s.id) {
            let cy = line_y(j);
            p.circle(x + 4.0, cy, 2.5, burrow::TOGETHER);
            let text = p.fonts.fit(&format!("Same checkout as {other}"), 10.5, false, right - sx);
            p.text(&text, sx, cy + 3.5, 10.5, false, burrow::TOGETHER);
            j += 1;
        }

        let (subs, more) = sub_rows(s);
        let info = st.info_lines(s);
        let lines = info + subs.len() + usize::from(more > 0);
        let below = j;
        if s.task_progress().is_some() {
            draw_tasks(p, sx, line_y(j), right, s);
            j += 1;
        }
        if !s.denials.is_empty() {
            draw_denials(p, sx, line_y(j), right, &s.denials, now);
        }
        if lines > below {
            // Faint guide from the session dot down to its last subagent row.
            let y0 = dot_y + dot_r + 3.0;
            let y1 = top + st.sub_top() + (lines as f32 - 0.5) * SUB_H;
            p.rrect(st.row_x - 0.5, y0, 1.0, y1 - y0, 0.5, Some(p.pal.text.a(0.10)), None);
        }
        for (k, a) in subs.iter().enumerate() {
            draw_subagent(p, (sx, line_y(info + k)), right, a, s, t, &st);
        }
        if more > 0 {
            let cy = line_y(info + subs.len());
            p.text(&format!("+{more} more"), sx, cy + 3.5, 10.0, false, p.pal.faint);
        }
        if s.left.is_some() {
            let veil = p.pal.background.a(1.0 - fade);
            p.rrect(PANEL_PAD, top, w - PANEL_PAD * 2.0, block, 0.0, Some(veil), None);
            goodbye(p);
        }
    }
    let foot = h - PANEL_PAD - FOOT_H;
    if !burrow {
        p.rrect(PANEL_PAD + 6.0, foot, w - 2.0 * (PANEL_PAD + 6.0), 1.0, 0.5, Some(p.pal.text.a(0.08)), None);
    }
    draw_limit_row(p, w - COG_HIT, foot, lv);
    draw_cog(p, w - COG_X, foot + FOOT_H / 2.0 + 0.5, hit == Some(&Target::Settings));
}

/// Where the panel's critters stand: the middle and radius of each session's place.
pub(super) fn panel_spots(st: &Style, sessions: &[Session]) -> Vec<(f32, f32, f32)> {
    let mut top = PANEL_PAD;
    sessions
        .iter()
        .map(|s| {
            let small = st.folded(s);
            let middle = if small { FOLDED_H / 2.0 - 1.0 } else { st.row_y() };
            let r = if small { st.row_r.min(FOLDED_R) } else { st.row_r };
            let spot = (st.row_x, top + middle * art::room(s, st.now), r);
            top += st.session_h(s);
            spot
        })
        .collect()
}

/// The burrow landscape behind the whole panel, as in the pill: sky with the sun showing the usage,
/// a ledge for each critter to stand on, and the ground under the footer. The sky dims behind the
/// text so it reads.
pub(super) fn draw_panel_landscape(p: &mut Painter, w: f32, h: f32, spots: &[(f32, f32, f32)], t: f32, lv: &LimitView, st: &Style) {
    let foot = h - PANEL_PAD - FOOT_H;
    let r = st.row_r;
    let ground = foot + 1.0;
    burrow::landscape(p, (0.0, 0.0), (w, h), w, lv.sky(), ground - r * burrow::GROUND + 0.5, r, None, t, 1.0, false);
    // Behind the text, fading in after the critters.
    let (from, to) = (st.text_x - 10.0, st.text_x + 22.0);
    let c = burrow::CORNER;
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(from, 0.0);
    pb.line_to(w - c, 0.0);
    pb.quad_to(w, 0.0, w, c);
    pb.line_to(w, ground - 7.0);
    pb.line_to(from, ground - 7.0);
    pb.close();
    if let Some(path) = pb.finish() {
        let dim = p.pal.background;
        p.fade_shape(&path, (from, to), dim.a(0.0), dim.a(0.6));
    }
    // The sun stays bright over it. The moon is cut out of the sky's color, so it stays dim.
    if let sky @ Sky::Day { .. } = lv.sky() {
        burrow::orb(p, sky, h, w);
        burrow::sun(p, sky, lv.pace(), w, 1.0);
    }
    let ledge = st.text_x - 10.0;
    for &(_, y, sr) in spots {
        burrow::ledge(p, -4.0, y + sr * burrow::GROUND - 0.5, ledge + 4.0);
    }
    if !st.ghost {
        burrow::border(p, w, h, BURROW_EDGE, 1.0);
    }
}
