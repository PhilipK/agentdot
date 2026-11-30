//! Sizes of the pill, the menu bar strip and the panel.

use super::panel::{FOLDED_H, answerable, folded, sub_rows, title};
use crate::art::{self, Look, Scene, dots};
use crate::config::{Config, Layout};
use crate::render::Rgba;
use crate::session::{Session, Status};
use std::collections::{HashMap, HashSet};

pub const PILL_H: f32 = 22.0;
pub(super) const PAD: f32 = 7.0;
pub(super) const GAP: f32 = 6.0;
pub const PANEL_W: f32 = 300.0;
pub(super) const ROW_H: f32 = 38.0;
pub(super) const PANEL_PAD: f32 = 4.0;

/// Radius of the panel's corners.
pub(super) const PANEL_R: f32 = 11.0;

/// Edges: of a burrow, and how strong the text color is in the edge of a plain pill and panel.
pub(super) const BURROW_EDGE: Rgba = Rgba(255, 255, 255, 0.14);
pub(super) const PILL_EDGE: f32 = 0.10;
pub(super) const PANEL_EDGE: f32 = 0.12;

/// Footer at the bottom of the panel: the usage limit line and the settings cog.
pub(super) const FOOT_H: f32 = 22.0;

/// Clock icon in front of the countdown.
pub(super) const CLOCK: f32 = 9.0;
pub(super) const LABEL_SIZE: f32 = 11.5;

/// Subagent rows under a session: where they start within its row, their height, and the cap.
pub(super) const SUB_TOP: f32 = 35.0;
pub(super) const SUB_H: f32 = 16.0;
pub(super) const SUB_PAD: f32 = 4.0;

/// Center of a session's dot in the panel.
pub(super) const DOT_X: f32 = 16.0;

/// Menu bar strip: side padding, dots shown before "+N", label cap, usage glyph diameter.
pub(super) const STRIP_PAD: f32 = 4.0;

/// With critters on: the pill and its dots are larger, to leave room for faces and hops.
pub(super) const CRITTER_PILL_H: f32 = 34.0;
pub(super) const CRITTER_DOT: f32 = 18.0;
pub(super) const CRITTER_GAP: f32 = 8.0;

/// Pill critters stand this far below the middle: ears and hops reach up.
pub(super) const CRITTER_LOW: f32 = 2.5;

/// Critters in the macOS menu bar, small enough to hop inside a 22 px bar.
pub(super) const STRIP_CRITTER: f32 = 13.0;
pub(super) const STRIP_CRITTER_LOW: f32 = 1.0;

/// Panel rows with critters on: row height, critter radius and center, and where text starts.
pub(super) const CRITTER_ROW_H: f32 = 46.0;
pub(super) const CRITTER_ROW_R: f32 = 11.5;
pub(super) const CRITTER_ROW_X: f32 = 20.0;
pub(super) const CRITTER_TEXT_X: f32 = 42.0;

/// Plain dots in a column: space between them, for task bars.
pub(super) const COL_GAP: f32 = 9.0;

/// Critters in a column: space between them and above the first for ears and hops, and below the
/// last.
pub(super) const CRITTER_COL_GAP: f32 = 13.0;
pub(super) const CRITTER_COL_TOP: f32 = 11.0;
pub(super) const CRITTER_COL_END: f32 = 9.0;

/// More sky above the first animal in a burrow column, for the sun to cross.
pub(super) const BURROW_COL_SKY: f32 = 9.0;

/// How much larger a large pill is drawn. A large panel keeps its text size, but its critters match
/// those in a large pill, and it is wider by what they take.
pub(super) const LARGE: f32 = 2.0;

/// Space at the ends of a large row of critters, to keep task bars clear of the rounded border.
pub(super) const LARGE_PAD: f32 = 12.0;
pub(super) const LARGE_ROW_H: f32 = 62.0;
pub(super) const LARGE_ROW_R: f32 = CRITTER_DOT / 2.0 * LARGE;
pub(super) const LARGE_ROW_X: f32 = 28.0;
pub(super) const LARGE_TEXT_X: f32 = 58.0;

/// Sizes of the collapsed dots and the panel's rows, and what drawing a dot needs to know besides
/// its session.
#[derive(Clone)]
pub(super) struct Style {
    pub(super) look: Look,
    /// Hovered rows offer a message bubble.
    pub(super) messages: bool,
    /// The pill is a column: lengths along it go down rather than right.
    pub(super) vertical: bool,
    /// How thick the pill is.
    pub(super) pill_h: f32,
    /// Space in the pill or strip before the first dot and after whatever is last.
    pub(super) start: f32,
    pub(super) end: f32,
    pub(super) dot: f32,
    pub(super) gap: f32,
    /// How far dots sit below the middle of a pill or strip that is a row.
    pub(super) low: f32,
    pub(super) panel_w: f32,
    pub(super) row_h: f32,
    /// Radius of a critter in the panel.
    pub(super) row_r: f32,
    /// Center of a session's dot in the panel.
    pub(super) row_x: f32,
    pub(super) text_x: f32,
    pub(super) now: u64,
    pub(super) scene: Scene,
    /// Extra room before the label and the countdown, which stand on boards in a burrow.
    pub(super) sign: f32,
    /// What urgent sessions say in the panel, by id, wrapped to its width.
    pub(super) asks: HashMap<String, Vec<String>>,
    /// See `shares`.
    pub(super) shares: HashMap<String, String>,
    /// Sessions folded for want of room, by id.
    pub(super) small: HashSet<String>,
    /// Leave the critters and dots out: they are on their way between the pill and the panel,
    /// drawn over both.
    pub(super) ghost: bool,
}

impl Style {
    pub(super) fn new(cfg: &Config, strip: bool) -> Style {
        let vertical = cfg.layout == Layout::Vertical && !strip;
        let look = if strip { Look::of(cfg).in_strip() } else { Look::of(cfg) };
        let critters = look.animals();
        let (dot, low) = match (critters, strip) {
            (false, _) => (dots::SIZE, 0.0),
            (true, false) => (CRITTER_DOT, CRITTER_LOW),
            (true, true) => (STRIP_CRITTER, STRIP_CRITTER_LOW),
        };
        let pill_h = if critters { CRITTER_PILL_H } else { PILL_H };
        let (start, end, gap) = match (critters, vertical) {
            (true, true) if look == Look::Burrow => (CRITTER_COL_TOP + BURROW_COL_SKY, CRITTER_COL_END, CRITTER_COL_GAP),
            (true, true) => (CRITTER_COL_TOP, CRITTER_COL_END, CRITTER_COL_GAP),
            (false, true) => (PAD, PAD, COL_GAP),
            (true, false) => {
                let pad = match (strip, cfg.large.pill()) {
                    (true, _) => STRIP_PAD,
                    (false, true) => LARGE_PAD,
                    (false, false) => PAD,
                };
                // The last one's sign keeps off the edge.
                (pad, if look == Look::Burrow { pad + 1.0 } else { pad }, CRITTER_GAP)
            }
            (false, false) => {
                let pad = if strip { STRIP_PAD } else { PAD };
                (pad, pad, GAP)
            }
        };
        let (row_h, row_r, row_x, text_x) = match (critters, cfg.large.panel()) {
            (false, _) => (ROW_H, dots::SIZE / 2.0, DOT_X, 30.0),
            (true, false) => (CRITTER_ROW_H, CRITTER_ROW_R, CRITTER_ROW_X, CRITTER_TEXT_X),
            (true, true) => (LARGE_ROW_H, LARGE_ROW_R, LARGE_ROW_X, LARGE_TEXT_X),
        };
        let panel_w = PANEL_W + if critters { text_x - CRITTER_TEXT_X } else { 0.0 };
        Style {
            look,
            messages: cfg.messages,
            vertical,
            pill_h,
            start,
            end,
            dot,
            gap,
            low,
            panel_w,
            row_h,
            row_r,
            row_x,
            text_x,
            now: 0,
            sign: if look == Look::Burrow { 6.0 } else { 0.0 },
            scene: Scene { look, ..Scene::default() },
            asks: HashMap::new(),
            shares: HashMap::new(),
            small: HashSet::new(),
            ghost: false,
        }
    }

    /// Window size of a pill `len` long.
    pub(super) fn pill(&self, len: f32) -> (f32, f32) {
        if self.vertical { (self.pill_h, len) } else { (len, self.pill_h) }
    }

    /// Extra space above a row's text compared to plain rows.
    pub(super) fn lead(&self) -> f32 {
        (self.row_h - ROW_H) / 2.0
    }

    pub(super) fn sub_top(&self) -> f32 {
        SUB_TOP + self.lead()
    }

    /// Middle of a session's dot below the top of its row.
    pub(super) fn row_y(&self) -> f32 {
        self.row_h / 2.0 + if self.look.animals() { 2.0 } else { 0.0 }
    }

    /// The lines of an urgent session's question or failure, minus the one that takes the place of
    /// a missing title.
    pub(super) fn ask(&self, s: &Session) -> &[String] {
        let lines = self.asks.get(&s.id).map(Vec::as_slice).unwrap_or_default();
        lines.get(usize::from(title(s).is_none())..).unwrap_or_default()
    }

    /// Whether a session has a third line: its branch, its activity when it has a title, or both.
    pub(super) fn has_detail(&self, s: &Session) -> bool {
        s.branch.is_some() || (title(s).is_some() && !self.asks.contains_key(&s.id))
    }

    /// Lines under a session's first two, before its subagents: its branch and activity, its
    /// question with a way to answer, who else edits there, task progress, then auto mode denials.
    pub(super) fn info_lines(&self, s: &Session) -> usize {
        usize::from(self.has_detail(s))
            + self.ask(s).len()
            + usize::from(answerable(s))
            + usize::from(self.shares.contains_key(&s.id))
            + usize::from(s.task_progress().is_some())
            + usize::from(!s.denials.is_empty())
    }

    /// Takes a single line in the panel: nothing to tell, or no room for it.
    pub(super) fn folded(&self, s: &Session) -> bool {
        folded(s) || self.small.contains(&s.id)
    }

    /// Fold sessions until the panel's rows are no more than `room` high: those looked at first,
    /// then those at work, then finished ones, each the one that has been so longest. Those that
    /// call stay whole.
    pub(super) fn fit(&mut self, sessions: &[&Session], room: f32) {
        let mut rows: f32 = sessions.iter().map(|s| self.session_h(s)).sum();
        let mut spare: Vec<&&Session> = sessions.iter().filter(|s| !s.status.is_urgent() && !folded(s)).collect();
        spare.sort_by_key(|s| (s.status == Status::Done && !s.seen, s.status == Status::Working, s.since));
        for s in spare {
            if rows <= room {
                return;
            }
            rows -= self.session_h(s);
            self.small.insert(s.id.clone());
            rows += self.session_h(s);
        }
    }

    /// Panel height of a session including its task, denial and subagent rows.
    pub(super) fn session_h(&self, s: &Session) -> f32 {
        if self.folded(s) {
            return FOLDED_H * art::room(s, self.now);
        }
        let (rows, more) = sub_rows(s);
        let lines = self.info_lines(s) + rows.len() + usize::from(more > 0);
        let full = if lines == 0 { self.row_h } else { self.sub_top() + lines as f32 * SUB_H + SUB_PAD };
        full * art::room(s, self.now)
    }

    /// Length of a dot's place with the gap after it, narrower as a leaving one's closes up.
    pub(super) fn slot(&self, s: &Session) -> f32 {
        (self.dot + self.gap) * art::room(s, self.now)
    }

    /// Length of a row or column of dots, at least that of one.
    pub(super) fn dots_len<'a>(&self, sessions: impl IntoIterator<Item = &'a Session>) -> f32 {
        (sessions.into_iter().map(|s| self.slot(s)).sum::<f32>() - self.gap).max(self.dot)
    }

    /// Centers of dots along the pill or strip, starting at `at`.
    pub(super) fn dots_at(&self, sessions: &[Session], mut at: f32) -> Vec<f32> {
        let place = |s: &Session| {
            let slot = self.slot(s);
            let center = at + self.dot / 2.0 * art::room(s, self.now);
            at += slot;
            center
        };
        sessions.iter().map(place).collect()
    }
}
