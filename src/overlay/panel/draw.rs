//! Painting the panel.

use super::super::icons::{draw_bubble, draw_cog, draw_speaker, draw_waves};
use super::super::messages::can_message;
use super::super::pointer::Target;
use super::super::style::{BURROW_EDGE, CRITTER_ROW_R, FOOT_H, PANEL_EDGE, PANEL_PAD, PANEL_R, ROW_H, Style};
use super::super::usage::{LimitView, draw_limit_row};
use super::{ASK_SIZE, BUBBLE_ROOM, COG_HIT, COG_X, FOLDED_H, Line, Panel, Row, answerable, listens, title};
use crate::art::burrow::{self, Sky};
use crate::art::{self, Figure, Look, Scene, status_color};
use crate::limits;
use crate::render::{Painter, Rgba};
use crate::session::{Agent, Denial, Session, Speech, Status, Subagent};
use std::f32::consts::{FRAC_PI_2, TAU};

const ANSWER: &str = "Answer in terminal";
/// Between the branch and the activity after it, with a dot in the middle.
const DETAIL_GAP: f32 = 11.0;
/// Space right of the text.
const RIGHT: f32 = 12.0;
/// How far lines with a mark in front are indented.
const INDENT: f32 = 10.0;

pub(in crate::overlay) fn draw_panel(
    p: &mut Painter,
    (w, h): (f32, f32),
    mut panel: Panel,
    hit: Option<&Target>,
    t: f32,
    lv: &LimitView,
) {
    let sessions: Vec<&Session> = panel.rows.iter().map(|r| r.s).collect();
    let news = art::news(sessions, panel.st.now);
    panel.st.scene.news = news.map(|i| (i, panel.st.row_x, panel.rows[i].top + panel.st.row_y()));
    panel.st.scene.light = Some(burrow::light(lv.sky(), w));
    let (st, rows) = (&panel.st, &panel.rows);
    let burrow = st.look == Look::Burrow && !rows.is_empty();
    if burrow {
        draw_landscape(p, w, h, &panel, t, lv);
    } else {
        let edge = (!st.ghost).then_some((p.pal.text.a(PANEL_EDGE), 1.0));
        p.rrect(0.75, 0.75, w - 1.5, h - 1.5, PANEL_R, Some(p.pal.background.a(0.95)), edge);
    }
    if rows.is_empty() {
        p.text("No agent sessions running", 14.0, PANEL_PAD + ROW_H / 2.0 + 4.0, 12.0, false, p.pal.subtle);
    }
    for (i, row) in rows.iter().enumerate() {
        draw_row(p, st, row, i, hit, t, lv);
    }
    let foot = h - PANEL_PAD - FOOT_H;
    if !burrow {
        p.rrect(PANEL_PAD + 6.0, foot, w - 2.0 * (PANEL_PAD + 6.0), 1.0, 0.5, Some(p.pal.text.a(0.08)), None);
    }
    draw_limit_row(p, w - COG_HIT, foot, lv);
    draw_cog(p, w - COG_X, foot + FOOT_H / 2.0 + 0.5, hit == Some(&Target::Settings));
}

fn draw_row(p: &mut Painter, st: &Style, row: &Row, i: usize, hit: Option<&Target>, t: f32, lv: &LimitView) {
    let (s, now) = (row.s, st.now);
    let on_bubble = hit == Some(&Target::Message(s.id.clone()));
    let on_listen = hit == Some(&Target::Listen(s.id.clone()));
    let hovered = on_bubble || on_listen || hit == Some(&Target::Session(s.id.clone()));
    let call = (s.status.is_urgent() && !s.seen && s.left.is_none()).then(|| status_color(&p.pal, s.status));
    if hovered || call.is_some() {
        let fill = call.map_or(p.pal.text.a(0.07), |c| c.a(if hovered { 0.17 } else { 0.11 }));
        p.rrect(PANEL_PAD, row.top + 1.0, st.panel_w - PANEL_PAD * 2.0, row.h - 2.0, 8.0, Some(fill), None);
    }
    let (x, y, r) = row.spot(st);
    let f = Figure { s, i, x, y, r, now, t };
    let scene = Scene { detail: st.scene.detail && !row.small, ..st.scene };
    // Beside a critter saying goodbye the row fades, then closes.
    let fade = art::fade(s, now);
    if s.left.is_none() && !st.ghost {
        art::draw(p, &f, &scene);
        // Animals ask with their arms.
        if st.look.animals() && !answerable(s) {
            // Beside the top of its head, however large that is.
            let out = (r - CRITTER_ROW_R) * 0.6;
            art::draw_say(p, (x + 2.0 + out, y - r - 9.0), 1.0, p.pal.subtle, s, now, t);
        }
        if let Some(speech @ (Speech::Unheard | Speech::Playing)) = s.speech {
            draw_waves(p, x + r + 1.0, y - r * 0.75, 1.0, p.pal.text, t, speech == Speech::Playing);
        }
    }
    if fade > 0.0 {
        if row.small {
            draw_folded(p, st, row);
        } else {
            draw_header(p, st, row, hovered, (on_bubble, on_listen));
            draw_activity(p, st, row, lv);
            draw_lines(p, st, row, hovered, t);
        }
        if s.left.is_some() {
            let veil = p.pal.background.a(1.0 - fade);
            p.rrect(PANEL_PAD, row.top, st.panel_w - PANEL_PAD * 2.0, row.h, 0.0, Some(veil), None);
        }
    }
    // One that leaves goes over its fading row.
    if s.left.is_some() && !st.ghost {
        art::draw(p, &f, &scene);
    }
}

/// The baselines of a row's first two lines of text.
fn baselines(st: &Style, row: &Row) -> (f32, f32) {
    (row.top + st.lead() + 16.0, row.top + st.lead() + 30.5)
}

/// What a session's question, failure or activity is written in.
fn ink(p: &Painter, s: &Session) -> Rgba {
    match s.status {
        Status::Working | Status::Idle => p.pal.subtle,
        other => status_color(&p.pal, other),
    }
}

/// Project, title and how long it has been so, with a bubble at the end of the first line of a
/// hovered row that can take a message, or a speaker for one with an answer to hear.
fn draw_header(p: &mut Painter, st: &Style, row: &Row, hovered: bool, (on_bubble, on_listen): (bool, bool)) {
    let (s, x, right) = (row.s, st.text_x, st.panel_w - RIGHT);
    let (l1, l2) = baselines(st, row);
    let time = ago(st.now.saturating_sub(s.since));
    let time_right = if st.messages && hovered && s.left.is_none() && can_message(s) {
        let (bx, by) = row.bubble(st);
        draw_bubble(p, bx, by, on_bubble);
        right - BUBBLE_ROOM
    } else if hovered && listens(s) {
        let (bx, by) = row.bubble(st);
        draw_speaker(p, bx, by, on_listen, s.speech == Some(Speech::Playing));
        right - BUBBLE_ROOM
    } else {
        right
    };
    let tw = p.fonts.measure(&time, 10.5, false);
    p.text(&time, time_right - tw, l1, 10.5, false, p.pal.faint);

    let avail = time_right - tw - 8.0 - x;
    let name = p.fonts.fit(&s.project(), 12.5, true, avail);
    let used = p.text(&name, x, l1, 12.5, true, p.pal.text);
    let rest = avail - used - 4.0;
    match title(s) {
        Some(title) => {
            let title = p.fonts.fit(title, 11.5, false, right - x);
            p.text(&title, x, l2, 11.5, false, p.pal.text);
        }
        None if s.origin.agent == Agent::Copilot && rest > 40.0 => {
            let agent = p.fonts.fit("· Copilot", 11.5, false, rest);
            p.text(&agent, x + used + 4.0, l1, 11.5, false, p.pal.subtle);
        }
        None => {}
    }
}

/// Branch and activity. With a title they share the third line, else the activity is on the second.
/// A question or failure has lines of its own, the first one in place of a missing title.
fn draw_activity(p: &mut Painter, st: &Style, row: &Row, lv: &LimitView) {
    let (s, x, right) = (row.s, st.text_x, st.panel_w - RIGHT);
    let (sx, detail, l2) = (x + INDENT, row.line_y(st, 0), baselines(st, row).1);
    let titled = title(s).is_some();
    let (act_y, size) = if titled { (detail + 3.5, 10.5) } else { (l2, 11.5) };
    let mut act_right = right;
    if let Some(q) = s.quiet_since.filter(|_| s.status == Status::Working) {
        let quiet = format!("quiet {}", ago(st.now.saturating_sub(q)));
        let qw = p.fonts.measure(&quiet, 10.5, false);
        p.text(&quiet, right - qw, act_y, 10.5, false, p.pal.warning);
        act_right = right - qw - 8.0;
    }
    let activity = match (s.limited, lv.blocked) {
        (true, Some((_, left))) => format!("Usage limit · resumes in {}", limits::countdown(left)),
        (true, None) => "Usage limit lifted · ready to resume".into(),
        _ => s.activity.clone(),
    };
    let mut act_x = x;
    if let Some(branch) = &s.branch {
        if titled && row.ask.is_none() {
            // A long branch leaves the activity at least half of the line.
            let act_w = p.fonts.measure(&activity, size, false) + DETAIL_GAP;
            let room = act_right - sx;
            let used = draw_branch(p, sx, detail, sx + (room - act_w).max(room / 2.0), branch);
            p.text("·", sx + used + 4.0, act_y, size, false, p.pal.subtle);
            act_x = sx + used + DETAIL_GAP;
        } else {
            draw_branch(p, sx, detail, right, branch);
        }
    }
    let c = ink(p, s);
    match &row.ask {
        None => {
            let act = p.fonts.fit(&activity, size, false, act_right - act_x);
            p.text(&act, act_x, act_y, size, false, c);
        }
        Some(ask) => {
            if let (false, Some(first)) = (titled, ask.first()) {
                p.text(first, x, l2, ASK_SIZE, false, c);
            }
        }
    }
}

/// Everything under that.
fn draw_lines(p: &mut Painter, st: &Style, row: &Row, hovered: bool, t: f32) {
    let (s, x, right) = (row.s, st.text_x, st.panel_w - RIGHT);
    let sx = x + INDENT;
    if row.lines.iter().any(Line::hangs) {
        // Faint guide from the session's dot down to the last line that hangs on it.
        let (_, y, r) = row.spot(st);
        let (y0, y1) = (y + r + 3.0, row.line_y(st, row.lines.len() - 1));
        p.rrect(st.row_x - 0.5, y0, 1.0, y1 - y0, 0.5, Some(p.pal.text.a(0.10)), None);
    }
    for (j, line) in row.lines.iter().enumerate() {
        let cy = row.line_y(st, j);
        match line {
            // With the activity.
            Line::Detail => {}
            Line::Ask(k) => {
                let c = ink(p, s);
                if let Some(text) = row.ask.as_ref().and_then(|ask| ask.get(*k)) {
                    p.text(text, x, cy + 3.5, ASK_SIZE, false, c);
                }
            }
            Line::Answer => draw_answer(p, x, cy, hovered),
            Line::Shares => {
                let Some(other) = &row.shares else { continue };
                p.circle(x + 4.0, cy, 2.5, burrow::TOGETHER);
                let text = p.fonts.fit(&format!("Same checkout as {other}"), 10.5, false, right - sx);
                p.text(&text, sx, cy + 3.5, 10.5, false, burrow::TOGETHER);
            }
            Line::Tasks => draw_tasks(p, sx, cy, right, s),
            Line::Denials => draw_denials(p, sx, cy, right, &s.denials, st.now),
            Line::Subagent(a) => draw_subagent(p, (sx, cy), a, s, t, st),
            Line::More(n) => {
                p.text(&format!("+{n} more"), sx, cy + 3.5, 10.0, false, p.pal.faint);
            }
        }
    }
}

fn draw_answer(p: &mut Painter, x: f32, cy: f32, hovered: bool) {
    let long = p.fonts.measure(ANSWER, 10.5, true);
    let (fill, ink) = match hovered {
        true => (p.pal.attention, p.pal.background),
        false => (p.pal.attention.a(0.18), p.pal.attention),
    };
    p.rrect(x, cy - 7.0, long + 14.0, 16.0, 5.0, Some(fill), None);
    p.text(ANSWER, x + 7.0, cy + 4.8, 10.5, true, ink);
}

fn ago(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        _ => format!("{}h{:02}", s / 3600, (s % 3600) / 60),
    }
}

/// One compact subagent row centered on `cy`, text starting at `x`.
fn draw_subagent(p: &mut Painter, (x, cy): (f32, f32), a: &Subagent, parent: &Session, t: f32, st: &Style) {
    let (now, right) = (st.now, st.panel_w - RIGHT);
    let dx = x - 8.0;
    if a.running() {
        art::subagent(p, &st.scene, parent, dx, cy, t);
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
fn draw_folded(p: &mut Painter, st: &Style, row: &Row) {
    let (s, now, x, y, right) = (row.s, st.now, st.text_x, row.top + FOLDED_H / 2.0 + 4.0, st.panel_w - RIGHT);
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
fn draw_branch(p: &mut Painter, x: f32, cy: f32, right: f32, branch: &str) -> f32 {
    let (dx, c) = (x - 8.0, p.pal.subtle);
    p.rrect(dx - 2.9, cy - 2.6, 1.0, 5.2, 0.5, Some(c), None);
    p.arc(dx - 2.4, cy - 2.2, 4.6, 0.25, FRAC_PI_2 - 0.25, 1.0, c);
    for (x, y) in [(dx - 2.4, cy - 3.2), (dx - 2.4, cy + 3.2), (dx + 2.4, cy - 2.2)] {
        p.circle(x, y, 1.5, c);
    }
    let name = p.fonts.fit(branch, 10.5, false, right - x);
    p.text(&name, x, cy + 3.5, 10.5, false, c)
}

/// Task list line: a progress pie, "done/total", and the task in progress (or next up).
fn draw_tasks(p: &mut Painter, x: f32, cy: f32, right: f32, s: &Session) {
    let Some((done, total)) = s.task_progress() else { return };
    let dx = x - 8.0;
    let frac = done as f32 / total as f32;
    p.ring(dx, cy, 3.0, 1.2, p.pal.done.a(0.25));
    if done > 0 {
        p.arc(dx, cy, 3.0, -FRAC_PI_2, frac * TAU, 1.2, p.pal.done);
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
fn draw_denials(p: &mut Painter, x: f32, cy: f32, right: f32, denials: &[Denial], now: u64) {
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

/// The burrow landscape behind the whole panel, as in the pill: sky with the sun showing the usage,
/// a ledge for each critter to stand on, and the ground under the footer. The sky dims behind the
/// text so it reads.
fn draw_landscape(p: &mut Painter, w: f32, h: f32, panel: &Panel, t: f32, lv: &LimitView) {
    let (st, foot) = (&panel.st, h - PANEL_PAD - FOOT_H);
    let r = st.row_r;
    let ground = foot + 1.0;
    burrow::landscape(
        p,
        (0.0, 0.0),
        (w, h),
        w,
        lv.sky(),
        ground - r * burrow::GROUND + 0.5,
        r,
        None,
        t,
        1.0,
        false,
        None,
    );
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
    for (_, y, sr) in panel.spots() {
        burrow::ledge(p, -4.0, y + sr * burrow::GROUND - 0.5, ledge + 4.0);
    }
    if !st.ghost {
        burrow::border(p, w, h, BURROW_EDGE, 1.0);
    }
}
