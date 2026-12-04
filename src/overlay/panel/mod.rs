//! The panel: a row for each session, with all there is to tell about it. Where everything goes is
//! worked out here once, for its size, what a click hits and what `draw` paints.

mod draw;

pub(super) use draw::draw_panel;

use super::lineup::shares;
use super::messages::can_message;
use super::pointer::Target;
use super::style::{FOOT_H, PANEL_PAD, ROW_H, SUB_H, SUB_PAD, Style};
use crate::art;
use crate::render::Fonts;
use crate::session::{Session, Status, Subagent};

/// Settings cog: its center's distance from the panel's right edge, and the click target size.
pub(super) const COG_X: f32 = 17.0;
pub(super) const COG_HIT: f32 = 24.0;

/// Room the speech bubble takes beside a hovered row's time, and its click target size.
pub(super) const BUBBLE_ROOM: f32 = 20.0;
pub(super) const BUBBLE_HIT: f32 = 22.0;

pub(super) const SUB_MAX: usize = 4;

/// Row of a folded session, and the radius of its critter.
pub(super) const FOLDED_H: f32 = 26.0;
pub(super) const FOLDED_R: f32 = 8.0;

/// Most lines a question takes, and its size.
pub(super) const ASK_MAX: usize = 4;
pub(super) const ASK_SIZE: f32 = 11.5;
/// A line of a row under its first two.
#[derive(Debug)]
pub(super) enum Line<'a> {
    /// The branch, the activity of a session with a title, or both.
    Detail,
    /// A line of the question or failure, by its place in `Row::ask`.
    Ask(usize),
    /// A way to answer the question.
    Answer,
    /// Who else edits there.
    Shares,
    Tasks,
    Denials,
    Subagent(&'a Subagent),
    /// So many more subagents.
    More(usize),
}

impl Line<'_> {
    /// Hangs on the guide down from the session's dot.
    fn hangs(&self) -> bool {
        matches!(self, Line::Tasks | Line::Denials | Line::Subagent(_) | Line::More(_))
    }
}

/// A session's place in the panel.
pub(super) struct Row<'a> {
    pub(super) s: &'a Session,
    pub(super) top: f32,
    pub(super) h: f32,
    /// Takes a single line: nothing to tell, or no room for it.
    pub(super) small: bool,
    /// What an urgent session says, wrapped to the panel's width. The first line takes the place of
    /// a missing title.
    pub(super) ask: Option<Vec<String>>,
    /// What another session editing the same checkout is called.
    pub(super) shares: Option<String>,
    /// All it has to tell, unless it is small.
    pub(super) lines: Vec<Line<'a>>,
}

impl<'a> Row<'a> {
    fn new(s: &'a Session, ask: Option<Vec<String>>, shares: Option<String>) -> Row<'a> {
        let mut lines = Vec::new();
        if s.branch.is_some() || (title(s).is_some() && ask.is_none()) {
            lines.push(Line::Detail);
        }
        let from = usize::from(title(s).is_none());
        lines.extend((from..ask.as_ref().map_or(0, Vec::len)).map(Line::Ask));
        lines.extend(answerable(s).then_some(Line::Answer));
        lines.extend(shares.is_some().then_some(Line::Shares));
        lines.extend(s.task_progress().map(|_| Line::Tasks));
        lines.extend((!s.denials.is_empty()).then_some(Line::Denials));
        let (subs, more) = sub_rows(s);
        lines.extend(subs.into_iter().map(Line::Subagent));
        lines.extend((more > 0).then_some(Line::More(more)));
        Row { s, top: 0.0, h: 0.0, small: folded(s), ask, shares, lines }
    }

    /// Its height, less as a session that left closes up.
    fn height(&self, st: &Style) -> f32 {
        let full = match self.lines.len() {
            _ if self.small => FOLDED_H,
            0 => st.row_h,
            n => st.sub_top() + n as f32 * SUB_H + SUB_PAD,
        };
        full * art::room(self.s, st.now)
    }

    /// Middle of its `j`th line.
    fn line_y(&self, st: &Style, j: usize) -> f32 {
        self.top + st.sub_top() + (j as f32 + 0.5) * SUB_H
    }

    /// Where its session is drawn: the middle and radius of the place.
    pub(super) fn spot(&self, st: &Style) -> (f32, f32, f32) {
        let (middle, r) = match self.small {
            true => (FOLDED_H / 2.0 - 1.0, st.row_r.min(FOLDED_R)),
            false => (st.row_y(), st.row_r),
        };
        (st.row_x, self.top + middle * art::room(self.s, st.now), r)
    }

    /// Center of its speech bubble, at the right end of its first line.
    pub(super) fn bubble(&self, st: &Style) -> (f32, f32) {
        (st.panel_w - 12.0 - 7.0, self.top + st.lead() + 12.0)
    }
}

/// The panel as it is laid out for one frame.
pub(super) struct Panel<'a> {
    pub(super) st: Style,
    pub(super) rows: Vec<Row<'a>>,
    pub(super) h: f32,
}

impl<'a> Panel<'a> {
    /// Lay out `sessions`, the panel no more than `max_h` high if that can be.
    pub(super) fn new(st: Style, sessions: &[&'a Session], fonts: &Fonts, max_h: Option<f32>) -> Panel<'a> {
        let mut shares = shares(sessions);
        let room = st.panel_w - 12.0 - st.text_x;
        let ask = |s: &Session| {
            let asks = s.status.is_urgent() && !s.limited && !s.activity.is_empty();
            asks.then(|| fonts.wrap(&s.activity, ASK_SIZE, false, room, ASK_MAX))
        };
        let rows = sessions.iter().map(|s| Row::new(s, ask(s), shares.remove(&s.id))).collect();
        let mut panel = Panel { st, rows, h: 0.0 };
        if let Some(h) = max_h {
            panel.fit(h - PANEL_PAD * 2.0 - FOOT_H);
        }
        let mut top = PANEL_PAD;
        for row in &mut panel.rows {
            (row.top, row.h) = (top, row.height(&panel.st));
            top += row.h;
        }
        panel.h = (PANEL_PAD * 2.0 + panel.rows.iter().map(|r| r.h).sum::<f32>().max(ROW_H) + FOOT_H).ceil();
        panel
    }

    /// Fold sessions until the rows are no more than `room` high: those looked at first, then those
    /// at work, then finished ones, each the one that has been so longest. Those that call stay
    /// whole.
    fn fit(&mut self, room: f32) {
        let mut rows: f32 = self.rows.iter().map(|r| r.height(&self.st)).sum();
        let mut spare: Vec<&mut Row> = self.rows.iter_mut().filter(|r| !r.s.status.is_urgent() && !r.small).collect();
        spare.sort_by_key(|r| (r.s.status == Status::Done && !r.s.seen, r.s.status == Status::Working, r.s.since));
        for row in spare {
            if rows <= room {
                return;
            }
            rows -= row.height(&self.st);
            row.small = true;
            rows += row.height(&self.st);
        }
    }

    /// Size in logical px.
    pub(super) fn size(&self) -> (u32, u32) {
        (self.st.panel_w as u32, self.h as u32)
    }

    /// Where the footer starts.
    pub(super) fn foot(&self) -> f32 {
        self.h - PANEL_PAD - FOOT_H
    }

    /// Where each session is drawn, see `Row::spot`.
    pub(super) fn spots(&self) -> Vec<(f32, f32, f32)> {
        self.rows.iter().map(|row| row.spot(&self.st)).collect()
    }

    /// What is at (`x`, `y`).
    pub(super) fn hit(&self, x: f32, y: f32) -> Option<Target> {
        let near = |a: f32, b: f32, size: f32| (a - b).abs() <= size / 2.0;
        if y >= self.foot() {
            return near(x, self.st.panel_w - COG_X, COG_HIT).then_some(Target::Settings);
        }
        let row = self.rows.iter().find(|r| y >= r.top && y < r.top + r.h)?;
        // One on its way out cannot be clicked any more.
        if row.s.left.is_some() {
            return None;
        }
        let (bx, by) = row.bubble(&self.st);
        let bubble = self.st.messages && can_message(row.s) && !row.small;
        if near(x, bx, BUBBLE_HIT) && near(y, by, BUBBLE_HIT) {
            if bubble {
                return Some(Target::Message(row.s.id.clone()));
            }
            if listens(row.s) && !row.small {
                return Some(Target::Listen(row.s.id.clone()));
            }
        }
        Some(Target::Session(row.s.id.clone()))
    }
}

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

/// Has an answer read aloud to play, in place of the message bubble.
pub(super) fn listens(s: &Session) -> bool {
    s.speech.is_some() && s.left.is_none() && !can_message(s)
}

/// Waits for an answer in its terminal.
pub(super) fn answerable(s: &Session) -> bool {
    s.status == Status::NeedsInput && s.left.is_none()
}

/// An idle session with nothing to tell takes a single line in the panel.
pub(super) fn folded(s: &Session) -> bool {
    s.status == Status::Idle && s.subagents.is_empty() && s.denials.is_empty() && s.task_progress().is_none()
}
