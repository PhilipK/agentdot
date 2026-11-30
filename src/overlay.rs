//! Platform neutral overlay: session view, hover/click behaviour and drawing. A backend
//! (Wayland, Win32, AppKit) owns the window, feeds pointer and IPC events in, asks for the
//! desired logical size, and presents what `render` paints.

use crate::autohide;
use crate::config::{Config, Corner, Layout};
use crate::animals::{Animal, cub};
use crate::burrow::{self, Sky};
use crate::config::Art;
use crate::critters::{self, Accessory, Critter, Den, Scene, Species};
use crate::focus;
use crate::ipc::{self, Conn, Request};
use crate::limits::{self, Hit};
use crate::pet::Book;
use crate::render::{Fonts, Painter, Palette, Rgba};
use crate::repo::Repo;
use crate::voice::Voice;
use crate::state::{Agent, Alert, Denial, Exit, HookMsg, Origin, Session, State, Status, Subagent};
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

pub const PILL_H: f32 = 22.0;
const PAD: f32 = 7.0;
const DOT: f32 = 11.0;
const GAP: f32 = 6.0;
pub const PANEL_W: f32 = 300.0;
const ROW_H: f32 = 38.0;
const PANEL_PAD: f32 = 4.0;
/// Radius of the panel's corners.
const PANEL_R: f32 = 11.0;
/// Edges: of a burrow, and how strong the text color is in the edge of a plain pill and panel.
const BURROW_EDGE: Rgba = Rgba(255, 255, 255, 0.14);
const PILL_EDGE: f32 = 0.10;
const PANEL_EDGE: f32 = 0.12;
/// Footer at the bottom of the panel: the usage limit line and the settings cog.
const FOOT_H: f32 = 22.0;
/// Settings cog: its center's distance from the panel's right edge, and the click target size.
const COG_X: f32 = 17.0;
const COG_HIT: f32 = 24.0;
/// Room the speech bubble takes beside a hovered row's time, and its click target size.
const BUBBLE_ROOM: f32 = 20.0;
const BUBBLE_HIT: f32 = 22.0;

/// Center of the speech bubble of the row whose block starts at `top`, at the right end of the
/// row's first line.
fn bubble_at(panel_w: f32, top: f32, lead: f32) -> (f32, f32) {
    (panel_w - 12.0 - 7.0, top + lead + 12.0)
}
/// Clock icon in front of the countdown.
const CLOCK: f32 = 9.0;
const LABEL_SIZE: f32 = 11.5;
/// Subagent rows under a session: where they start within its row, their height, and the cap.
const SUB_TOP: f32 = 35.0;
const SUB_H: f32 = 16.0;
const SUB_PAD: f32 = 4.0;
const SUB_MAX: usize = 4;
/// Row of a folded session, and the radius of its critter.
const FOLDED_H: f32 = 26.0;
const FOLDED_R: f32 = 8.0;
/// Most lines a question takes, and its size.
const ASK_MAX: usize = 4;
const ASK_SIZE: f32 = 11.5;
const ANSWER: &str = "Answer in terminal";
/// Between the branch and the activity after it, with a dot in the middle.
const DETAIL_GAP: f32 = 11.0;
/// Center of a session's dot in the panel.
const DOT_X: f32 = 16.0;
/// Menu bar strip: side padding, dots shown before "+N", label cap, usage glyph diameter.
const STRIP_PAD: f32 = 4.0;
const STRIP_MAX: usize = 8;
const STRIP_LABEL_MAX: f32 = 100.0;
const USAGE: f32 = 9.0;

/// With critters on: the pill and its dots are larger, to leave room for faces and hops.
const CRITTER_PILL_H: f32 = 34.0;
const CRITTER_DOT: f32 = 18.0;
const CRITTER_GAP: f32 = 8.0;
/// Pill critters stand this far below the middle: ears and hops reach up.
const CRITTER_LOW: f32 = 2.5;
/// Critters in the macOS menu bar, small enough to hop inside a 22 px bar.
const STRIP_CRITTER: f32 = 13.0;
const STRIP_CRITTER_LOW: f32 = 1.0;
/// Panel rows with critters on: row height, critter radius and center, and where text starts.
const CRITTER_ROW_H: f32 = 46.0;
const CRITTER_ROW_R: f32 = 11.5;
const CRITTER_ROW_X: f32 = 20.0;
const CRITTER_TEXT_X: f32 = 42.0;
/// Plain dots in a column: space between them, for task bars.
const COL_GAP: f32 = 9.0;
/// Critters in a column: space between them and above the first for ears and hops, and below the
/// last.
const CRITTER_COL_GAP: f32 = 13.0;
const CRITTER_COL_TOP: f32 = 11.0;
const CRITTER_COL_END: f32 = 9.0;
/// More sky above the first animal in a burrow column, for the sun to cross.
const BURROW_COL_SKY: f32 = 9.0;

/// How much larger a large pill is drawn. A large panel keeps its text size, but its critters match
/// those in a large pill, and it is wider by what they take.
const LARGE: f32 = 2.0;
/// Space at the ends of a large row of critters, to keep task bars clear of the rounded border.
const LARGE_PAD: f32 = 12.0;
const LARGE_ROW_H: f32 = 62.0;
const LARGE_ROW_R: f32 = CRITTER_DOT / 2.0 * LARGE;
const LARGE_ROW_X: f32 = 28.0;
const LARGE_TEXT_X: f32 = 58.0;

/// Sizes of the collapsed dots and the panel's rows, and what drawing a dot needs to know besides
/// its session.
#[derive(Clone)]
struct Style {
    critters: bool,
    /// Hovered rows offer a message bubble.
    messages: bool,
    /// The pill is a column: lengths along it go down rather than right.
    vertical: bool,
    /// How thick the pill is.
    pill_h: f32,
    /// Space in the pill or strip before the first dot and after whatever is last.
    start: f32,
    end: f32,
    dot: f32,
    gap: f32,
    /// How far dots sit below the middle of a pill or strip that is a row.
    low: f32,
    panel_w: f32,
    row_h: f32,
    /// Radius of a critter in the panel.
    row_r: f32,
    /// Center of a session's dot in the panel.
    row_x: f32,
    text_x: f32,
    now: u64,
    scene: Scene,
    /// Extra room before the label and the countdown, which stand on boards in a burrow.
    sign: f32,
    /// What urgent sessions say in the panel, by id, wrapped to its width.
    asks: HashMap<String, Vec<String>>,
    /// See `shares`.
    shares: HashMap<String, String>,
    /// Sessions folded for want of room, by id.
    small: HashSet<String>,
    /// Leave the critters and dots out: they are on their way between the pill and the panel,
    /// drawn over both.
    ghost: bool,
}

impl Style {
    fn new(cfg: &Config, strip: bool) -> Style {
        let critters = cfg.critters;
        let vertical = cfg.layout == Layout::Vertical && !strip;
        // No room for a burrow in a menu bar.
        let art = if strip && cfg.style == Art::Burrow { Art::Tiles } else { cfg.style };
        let (dot, low) = match (critters, strip) {
            (false, _) => (DOT, 0.0),
            (true, false) => (CRITTER_DOT, CRITTER_LOW),
            (true, true) => (STRIP_CRITTER, STRIP_CRITTER_LOW),
        };
        let pill_h = if critters { CRITTER_PILL_H } else { PILL_H };
        let (start, end, gap) = match (critters, vertical) {
            (true, true) if art == Art::Burrow => (CRITTER_COL_TOP + BURROW_COL_SKY, CRITTER_COL_END, CRITTER_COL_GAP),
            (true, true) => (CRITTER_COL_TOP, CRITTER_COL_END, CRITTER_COL_GAP),
            (false, true) => (PAD, PAD, COL_GAP),
            (true, false) => {
                let pad = match (strip, cfg.large.pill()) {
                    (true, _) => STRIP_PAD,
                    (false, true) => LARGE_PAD,
                    (false, false) => PAD,
                };
                // The last one's sign keeps off the edge.
                (pad, if art == Art::Burrow && !strip { pad + 1.0 } else { pad }, CRITTER_GAP)
            }
            (false, false) => {
                let pad = if strip { STRIP_PAD } else { PAD };
                (pad, pad, GAP)
            }
        };
        let (row_h, row_r, row_x, text_x) = match (critters, cfg.large.panel()) {
            (false, _) => (ROW_H, DOT / 2.0, DOT_X, 30.0),
            (true, false) => (CRITTER_ROW_H, CRITTER_ROW_R, CRITTER_ROW_X, CRITTER_TEXT_X),
            (true, true) => (LARGE_ROW_H, LARGE_ROW_R, LARGE_ROW_X, LARGE_TEXT_X),
        };
        let panel_w = PANEL_W + if critters { text_x - CRITTER_TEXT_X } else { 0.0 };
        Style {
            critters,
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
            sign: if critters && !strip && art == Art::Burrow { 6.0 } else { 0.0 },
            scene: Scene { art, ..Scene::default() },
            asks: HashMap::new(),
            shares: HashMap::new(),
            small: HashSet::new(),
            ghost: false,
        }
    }

    /// Window size of a pill `len` long.
    fn pill(&self, len: f32) -> (f32, f32) {
        if self.vertical { (self.pill_h, len) } else { (len, self.pill_h) }
    }

    /// Extra space above a row's text compared to plain rows.
    fn lead(&self) -> f32 {
        (self.row_h - ROW_H) / 2.0
    }

    fn sub_top(&self) -> f32 {
        SUB_TOP + self.lead()
    }

    /// Middle of a session's dot below the top of its row.
    fn row_y(&self) -> f32 {
        self.row_h / 2.0 + if self.critters { 2.0 } else { 0.0 }
    }

    /// The lines of an urgent session's question or failure, minus the one that takes the place of
    /// a missing title.
    fn ask(&self, s: &Session) -> &[String] {
        let lines = self.asks.get(&s.id).map(Vec::as_slice).unwrap_or_default();
        lines.get(usize::from(title(s).is_none())..).unwrap_or_default()
    }

    /// Whether a session has a third line: its branch, its activity when it has a title, or both.
    fn has_detail(&self, s: &Session) -> bool {
        s.branch.is_some() || (title(s).is_some() && !self.asks.contains_key(&s.id))
    }

    /// Lines under a session's first two, before its subagents: its branch and activity, its
    /// question with a way to answer, who else edits there, task progress, then auto mode denials.
    fn info_lines(&self, s: &Session) -> usize {
        usize::from(self.has_detail(s))
            + self.ask(s).len()
            + usize::from(answerable(s))
            + usize::from(self.shares.contains_key(&s.id))
            + usize::from(s.task_progress().is_some())
            + usize::from(!s.denials.is_empty())
    }

    /// Takes a single line in the panel: nothing to tell, or no room for it.
    fn folded(&self, s: &Session) -> bool {
        folded(s) || self.small.contains(&s.id)
    }

    /// Fold sessions until the panel's rows are no more than `room` high: those looked at first,
    /// then those at work, then finished ones, each the one that has been so longest. Those that
    /// call stay whole.
    fn fit(&mut self, sessions: &[&Session], room: f32) {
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
    fn session_h(&self, s: &Session) -> f32 {
        if self.folded(s) {
            return FOLDED_H * critters::room(s, self.now);
        }
        let (rows, more) = sub_rows(s);
        let lines = self.info_lines(s) + rows.len() + usize::from(more > 0);
        let full = if lines == 0 { self.row_h } else { self.sub_top() + lines as f32 * SUB_H + SUB_PAD };
        full * critters::room(s, self.now)
    }

    /// Length of a dot's place with the gap after it, narrower as a leaving one's closes up.
    fn slot(&self, s: &Session) -> f32 {
        (self.dot + self.gap) * critters::room(s, self.now)
    }

    /// Length of a row or column of dots, at least that of one.
    fn dots_len<'a>(&self, sessions: impl IntoIterator<Item = &'a Session>) -> f32 {
        (sessions.into_iter().map(|s| self.slot(s)).sum::<f32>() - self.gap).max(self.dot)
    }

    /// Centers of dots along the pill or strip, starting at `at`.
    fn dots_at(&self, sessions: &[Session], mut at: f32) -> Vec<f32> {
        let place = |s: &Session| {
            let slot = self.slot(s);
            let center = at + self.dot / 2.0 * critters::room(s, self.now);
            at += slot;
            center
        };
        sessions.iter().map(place).collect()
    }
}

/// Subagents listed under a session, running first then most recently finished, capped,
/// plus how many did not fit.
fn sub_rows(s: &Session) -> (Vec<&Subagent>, usize) {
    let mut v: Vec<&Subagent> = s.subagents.iter().collect();
    v.sort_by_key(|a| (!a.running(), std::cmp::Reverse(a.finished), a.started));
    let more = v.len().saturating_sub(SUB_MAX);
    v.truncate(SUB_MAX);
    (v, more)
}

/// The session's title, if it has one. It takes the line under the project, and the activity moves
/// down next to the branch.
fn title(s: &Session) -> Option<&str> {
    s.title.as_deref().filter(|t| !t.is_empty())
}

/// Waits for an answer in its terminal.
fn answerable(s: &Session) -> bool {
    s.status == Status::NeedsInput && s.left.is_none()
}

/// An idle session with nothing to tell takes a single line in the panel.
fn folded(s: &Session) -> bool {
    s.status == Status::Idle && s.subagents.is_empty() && s.denials.is_empty() && s.task_progress().is_none()
}

/// What the pointer is over.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    /// A session by id: its dot in the pill, its block in the panel.
    Session(String),
    /// The speech bubble on a hovered panel row: write the session a message.
    Message(String),
    /// The cog in the panel footer.
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

fn status_color(pal: &Palette, st: Status) -> Rgba {
    match st {
        Status::Idle => pal.faint,
        Status::Working => pal.working,
        Status::Done => pal.done,
        Status::NeedsInput => pal.attention,
        Status::Error => pal.error,
    }
}

/// What others editing the same checkout are called, by the id of the session they share it with.
fn shares(sessions: &[&Session]) -> HashMap<String, String> {
    let name = |s: &Session| title(s).map_or_else(|| s.project(), str::to_string);
    let with = |s: &&Session| sessions.iter().find(|o| o.id != s.id && o.edits_with(s)).map(|o| (s.id.clone(), name(o)));
    sessions.iter().filter_map(with).collect()
}

/// Order in which sessions call for the user: failures, questions, finished turns, and of the same
/// kind the one that has waited longest.
fn call_order(s: &Session) -> (Reverse<Status>, u64) {
    (Reverse(s.status), s.since)
}

/// The session to call out: the first to call that is not seen yet.
fn most_urgent<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> Option<&'a Session> {
    sessions.into_iter().filter(|s| s.status.is_urgent() && !s.seen && s.left.is_none()).min_by_key(|s| call_order(s))
}

/// The color to call it out in.
fn urgent_color(pal: &Palette, sessions: &[Session]) -> Rgba {
    most_urgent(sessions).map_or(pal.attention, |s| status_color(pal, s.status))
}

/// Usage level: done color, then warning from 50%, attention from 80%, error from 95%.
fn level_color(pal: &Palette, pct: f32) -> Rgba {
    match pct {
        p if p >= 95.0 => pal.error,
        p if p >= 80.0 => pal.attention,
        p if p >= 50.0 => pal.warning,
        _ => pal.done,
    }
}

/// Width of a ticking text, measured with all digits as 0 so the pill does not jitter.
fn stable_width(fonts: &Fonts, text: &str, size: f32) -> f32 {
    let zeros: String = text.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
    fonts.measure(&zeros, size, true).max(fonts.measure(text, size, true))
}

/// Less than this into the 5 hours, the pace says little.
const EARLY_MS: u64 = 20 * 60_000;
/// Running out this close to the reset is not worth a word.
const SLACK_MS: u64 = 10 * 60_000;

/// Usage limit data one frame needs.
#[derive(Clone, Copy, Default)]
struct LimitView {
    /// 5 hour usage percent, when known and enabled.
    session: Option<f32>,
    week: Option<f32>,
    /// Millis until the 5 hour window resets.
    resets_in: Option<u64>,
    /// Active limit hit and millis until it lifts.
    blocked: Option<(Hit, u64)>,
    /// Color usage by level instead of the steady `usage` color.
    levels: bool,
}

impl LimitView {
    fn color(&self, pal: &Palette, pct: f32) -> Rgba {
        if self.levels { level_color(pal, pct) } else { pal.usage }
    }

    /// Color of the ring around the pill, which keeps clear of the colors sessions are called out
    /// in until the limit is close.
    fn ring_color(&self, pal: &Palette, pct: f32) -> Rgba {
        if self.levels && pct >= 95.0 { pal.error } else { pal.usage }
    }

    /// How much of the 5 hours has gone by, 0 to 1, once enough has to say something of the pace.
    fn pace(&self) -> Option<f32> {
        self.session?;
        let gone = limits::SESSION_MS.checked_sub(self.resets_in?)?;
        (gone >= EARLY_MS).then(|| gone as f32 / limits::SESSION_MS as f32)
    }

    /// Millis until the 5 hour limit is hit at the pace so far, when that is well before it resets.
    fn runs_out_in(&self) -> Option<u64> {
        let (used, pace, left) = (self.session?, self.pace()?, self.resets_in?);
        if !(1.0..100.0).contains(&used) {
            return None;
        }
        let gone = pace as f64 * limits::SESSION_MS as f64;
        let lasts = (gone * (100.0 - used as f64) / used as f64) as u64;
        (lasts + SLACK_MS < left).then_some(lasts)
    }

    fn sky(&self) -> Sky {
        match (self.blocked, self.session) {
            (Some(_), _) => Sky::Night,
            (None, Some(pct)) => Sky::Day { used: pct / 100.0, levels: self.levels },
            (None, None) => Sky::Plain,
        }
    }

    fn countdown(&self) -> Option<String> {
        self.blocked.map(|(_, left)| limits::countdown(left))
    }
}

fn ago(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        _ => format!("{}h{:02}", s / 3600, (s % 3600) / 60),
    }
}

pub struct Core {
    pub cfg: Config,
    state: State,
    fonts: Fonts,
    start: Instant,

    hover: Option<(f64, f64)>,
    hover_since: Option<Instant>,
    left_at: Option<Instant>,
    expanded: bool,
    /// Expanded by `agentimals toggle`; stays open until toggled or hovered and left.
    pinned: bool,
    /// Sessions the user dismissed, hidden until their status changes.
    dismissed: HashMap<String, u64>,
    /// Copies of sessions whose critters are saying goodbye, `left` set.
    leaving: Vec<Session>,
    /// Auto hide mode: stay hidden until a session needs the user.
    auto_hide: bool,
    /// `agentimals mute`: silence every sound regardless of the config.
    muted: bool,
    /// Brief text pill confirming an `agentimals autohide` or `agentimals mute` toggle.
    flash: Option<(Instant, &'static str)>,
    /// Seconds left on the drawn limit countdown, to redraw as it ticks.
    countdown_key: Option<u64>,
    /// Drawn 5 hour usage, to redraw when the window resets.
    ring_key: Option<u32>,
    last_reap: Instant,
    dirty: bool,
    /// The pointer moved since the last frame: the critters' eyes and the highlight follow it.
    moved: bool,
    aim: Option<Aim>,
    /// The session last jumped to.
    jumped: Option<String>,
    /// Height of the screen, when the backend knows it.
    screen_h: Option<f32>,
    /// When the last frame was drawn.
    drawn: Option<Instant>,
    /// The settings window started from the cog, so a second click does not open another.
    settings: Option<std::process::Child>,
    /// The message window, while open.
    message: Option<std::process::Child>,
    /// Messages from the box, handed to each session's next Stop hook.
    queued: HashMap<String, Vec<String>>,
    /// The session and key of the message box opened last; a message must bring both.
    message_key: Option<(String, String)>,
    /// macOS menu bar mode: the collapsed dots live in a status item strip (`render_strip`),
    /// the backend window only carries the panel.
    bar: bool,
    /// The pointer is over the strip rather than the backend window.
    hover_strip: bool,
    /// Follow edits to config.json; off for demo cores.
    watch_config: bool,
    /// config.json's modified time as last loaded.
    config_mtime: Option<std::time::SystemTime>,
    /// Left button held on the pill or panel.
    press: Option<Press>,
    /// The pill growing into the panel or the panel shrinking back, while it is on its way.
    morph: Option<Morph>,
}

/// Time the pill takes to grow all the way into the panel, or the panel to shrink back.
const MORPH_SECS: f32 = 0.24;

/// A change between the pill and the panel under way, toward `expanded`.
#[derive(Clone, Copy)]
struct Morph {
    at: Instant,
    /// How open it was when it set off, 0 for the pill and 1 for the panel.
    from: f32,
}

/// Slow at both ends.
fn ease(u: f32) -> f32 {
    let u = u.clamp(0.0, 1.0);
    u * u * (3.0 - 2.0 * u)
}

/// A rectangle in window logical px.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    x: f32,
    y: f32,
    w: f32,
    h: f32,
}

impl Rect {
    fn contains(&self, x: f32, y: f32) -> bool {
        (self.x..self.x + self.w).contains(&x) && (self.y..self.y + self.h).contains(&y)
    }
}

/// The pill and the panel in one window while one turns into the other, `e` of the way to the
/// panel.
struct Between {
    pill: Rect,
    /// Radius of the pill's corners.
    round: f32,
    panel: Rect,
    e: f32,
}

impl Between {
    /// The shape drawn now, and the radius of its corners: from the pill's to the panel's.
    fn outline(&self) -> (Rect, f32) {
        let (a, b, e) = (self.pill, self.panel, self.e);
        let lerp = |a: f32, b: f32| a + (b - a) * e;
        let r = Rect { x: lerp(a.x, b.x), y: lerp(a.y, b.y), w: lerp(a.w, b.w), h: lerp(a.h, b.h) };
        (r, lerp(self.round, PANEL_R).min(r.w.min(r.h) / 2.0))
    }
}

/// The animal the pointer was on as the panel opened over it: what a click means until the pointer
/// moves.
struct Aim {
    id: String,
    /// The pointer, in the window as it was.
    at: (f64, f64),
    gaps: (f64, f64),
}

/// How far (logical px) the pointer may stray and still mean the animal it was on.
const AIM_SLACK: f64 = 6.0;

/// Moving this far (logical px) with the button held turns a click into a drag.
const DRAG_START: f64 = 4.0;

/// A left press: a click when released in place, a drag of the pill once it moves.
struct Press {
    /// Pointer at the press, screen logical px.
    start: (f64, f64),
    /// The point of the window held under the pointer, window logical px.
    grab: (f64, f64),
    dragging: bool,
}

/// A session can be written a message: a Claude Code session in the middle of a turn, whose
/// Stop hook hands the message over when the turn ends. Nothing is ever typed anywhere.
fn can_message(s: &Session) -> bool {
    s.origin.agent == Agent::Claude && matches!(s.status, Status::Working | Status::NeedsInput)
}

/// A key nobody can guess, for one message window.
fn fresh_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    // Each RandomState is seeded from the system's randomness.
    let part = || {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        h.finish()
    };
    format!("{:016x}{:016x}", part(), part())
}

/// Run this binary again with `args`, as a window of its own (settings, message). `input` goes
/// to its stdin, which no other process can read.
fn spawn_self(args: &[&str], input: Option<&str>) -> std::io::Result<std::process::Child> {
    use std::process::Stdio;
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    cmd.args(args).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up when the daemon runs as agentimals.exe.
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn()?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        use std::io::Write;
        stdin.write_all(format!("{input}\n").as_bytes())?;
    }
    Ok(child)
}

fn config_mtime() -> Option<std::time::SystemTime> {
    std::fs::metadata(crate::config::path()).ok()?.modified().ok()
}

/// What the menu bar strip shows after its dots, measured once for size and drawing.
struct StripParts {
    shown: usize,
    more: usize,
    label: Option<String>,
    countdown: Option<String>,
    usage: Option<f32>,
    lv: LimitView,
}

/// What the current frame shows; computed from state, drives size and hit testing.
struct View<'a> {
    sessions: Vec<&'a Session>,
}

impl Core {
    pub fn new(cfg: Config) -> Core {
        let auto_hide = autohide::load(&autohide_path()).unwrap_or(cfg.auto_hide);
        let mut core = Core {
            auto_hide,
            muted: crate::sound::load_muted(&mute_path()),
            flash: None,
            countdown_key: None,
            ring_key: None,
            cfg,
            state: load_state(),
            fonts: Fonts::load(),
            start: Instant::now(),
            hover: None,
            hover_since: None,
            left_at: None,
            expanded: false,
            pinned: false,
            dismissed: HashMap::new(),
            leaving: Vec::new(),
            last_reap: Instant::now(),
            dirty: true,
            moved: false,
            aim: None,
            jumped: None,
            screen_h: None,
            drawn: None,
            settings: None,
            message: None,
            queued: HashMap::new(),
            message_key: None,
            bar: false,
            hover_strip: false,
            watch_config: true,
            config_mtime: config_mtime(),
            press: None,
            morph: None,
        };
        core.adopt(true);
        core
    }

    /// A core over a made up state that touches no files, for `examples/screenshots.rs`.
    #[doc(hidden)]
    pub fn demo(cfg: Config, state: State) -> Core {
        Core {
            auto_hide: false,
            muted: false,
            flash: None,
            countdown_key: None,
            ring_key: None,
            cfg,
            state,
            fonts: Fonts::load(),
            start: Instant::now(),
            hover: None,
            hover_since: None,
            left_at: None,
            expanded: false,
            pinned: false,
            dismissed: HashMap::new(),
            leaving: Vec::new(),
            last_reap: Instant::now(),
            dirty: true,
            moved: false,
            aim: None,
            jumped: None,
            screen_h: None,
            drawn: None,
            settings: None,
            message: None,
            queued: HashMap::new(),
            message_key: None,
            bar: false,
            hover_strip: false,
            watch_config: false,
            config_mtime: None,
            press: None,
            morph: None,
        }
    }

    /// Pose a demo core: panel open or not, pointer position, flash text, and the animation
    /// clock at `t` seconds.
    #[doc(hidden)]
    pub fn demo_pose(&mut self, expanded: bool, hover: Option<(f64, f64)>, flash: Option<&'static str>, t: f32) {
        self.expanded = expanded;
        self.hover = hover;
        self.flash = flash.map(|f| (Instant::now(), f));
        let now = Instant::now();
        self.start = now.checked_sub(Duration::from_secs_f32(t)).unwrap_or(now);
        self.morph = None;
    }

    /// Pose a demo core part way between the pill and the panel: `open` is 0 for the pill and 1
    /// for the panel, on the way there when `expanded` and back otherwise.
    #[doc(hidden)]
    pub fn demo_morph(&mut self, expanded: bool, open: f32) {
        self.expanded = expanded;
        self.morph = Some(Morph { at: Instant::now(), from: open.clamp(0.0, 1.0) });
    }

    /// Open the panel or shut it, growing out of the pill or shrinking back into it where the
    /// pill is in view to start from or end at.
    fn set_expanded(&mut self, on: bool) {
        if self.expanded == on {
            return;
        }
        let from = self.openness().unwrap_or(if self.expanded { 1.0 } else { 0.0 });
        self.expanded = on;
        self.aim = None;
        let pill = !self.bar && self.flash.is_none() && !self.dragging() && !self.pill_hidden(&self.lineup());
        self.morph = pill.then(|| Morph { at: Instant::now(), from });
    }

    /// How open the panel is while it grows or shrinks, from 0 for the pill to 1 for the panel,
    /// before easing. None once it has got there.
    fn openness(&self) -> Option<f32> {
        let m = self.morph?;
        let to = if self.expanded { 1.0 } else { 0.0 };
        let gone = m.at.elapsed().as_secs_f32() / MORPH_SECS;
        let left = (to - m.from).abs() - gone;
        (left > 0.0).then(|| to - left * (to - m.from).signum())
    }

    fn view(&self) -> View<'_> {
        let sessions = self
            .state
            .ordered()
            .into_iter()
            .filter(|s| self.dismissed.get(&s.id) != Some(&s.since))
            .collect();
        View { sessions }
    }

    /// The sessions in view plus those still saying goodbye, in display order.
    fn lineup(&self) -> View<'_> {
        let mut view = self.view();
        if self.cfg.critters {
            let now = ipc::now_ms();
            let live: std::collections::HashSet<&str> = view.sessions.iter().map(|s| s.id.as_str()).collect();
            let going = self.leaving.iter().filter(|s| !critters::gone(s, now) && !live.contains(s.id.as_str()));
            let going: Vec<&Session> = going.collect();
            view.sessions.extend(going);
            view.sessions.sort_by(|a, b| (a.started, &a.id).cmp(&(b.started, &b.id)));
        }
        view
    }

    /// The lineup as it is drawn: accessories, unless turned off, are worn by animals that met
    /// their like when they came, and by every classic creature.
    fn cast(&self) -> Vec<Session> {
        let lineup = self.lineup();
        let shares = shares(&lineup.sessions);
        let mut sessions: Vec<Session> = lineup.sessions.into_iter().cloned().collect();
        for s in &mut sessions {
            s.shares = shares.get(&s.id).cloned();
        }
        for c in sessions.iter_mut().filter_map(|s| s.critter.as_mut()) {
            if !self.cfg.accessories || self.cfg.style != Art::Classic && c.alone {
                c.accessory = Accessory::Plain;
            }
        }
        sessions
    }

    /// Run `change`, and let the critters that drop out of view over it say goodbye.
    fn parting<R>(&mut self, change: impl FnOnce(&mut Core) -> R) -> R {
        if !self.cfg.critters {
            return change(self);
        }
        let before: Vec<Session> = self.view().sessions.into_iter().cloned().collect();
        let out = change(self);
        let now = ipc::now_ms();
        let live: std::collections::HashSet<String> = self.view().sessions.iter().map(|s| s.id.clone()).collect();
        self.leaving.retain(|s| !live.contains(&s.id));
        for s in before.into_iter().filter(|s| !live.contains(&s.id)) {
            let dismissed = self.state.sessions.contains_key(&s.id);
            self.leaving.push(Session { left: Some(Exit { at: now, dismissed }), ..s });
        }
        out
    }

    fn limit_view(&self, now: u64) -> LimitView {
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

    /// The most urgent unseen session, named in the collapsed pill. A session stopped by the
    /// usage limit is left out while the countdown stands in for it.
    fn urgent_label(&self, view: &View) -> Option<String> {
        let blocked = self.state.limits.blocked(ipc::now_ms()).is_some();
        most_urgent(view.sessions.iter().copied().filter(|s| !(blocked && s.limited))).map(|s| s.project())
    }

    /// Nothing to show: the backend should make the window invisible and click through.
    pub fn hidden(&self) -> bool {
        self.hidden_in(&self.lineup())
    }

    fn hidden_in(&self, view: &View) -> bool {
        if self.expanded || self.morph.is_some() || self.flash.is_some() || self.dragging() {
            return false;
        }
        self.pill_hidden(view)
    }

    /// The pill, were it showing, would be hidden.
    fn pill_hidden(&self, view: &View) -> bool {
        // Waiting out a usage limit: keep the countdown in view.
        if self.state.limits.blocked(ipc::now_ms()).is_some() {
            return false;
        }
        if view.sessions.is_empty() {
            return self.cfg.hide_when_empty || self.auto_hide;
        }
        let linger = self.cfg.auto_hide_linger_secs * 1000;
        self.auto_hide && !autohide::should_show(&view.sessions, ipc::now_ms(), linger)
    }

    /// Switch menu bar mode on or off (see `render_strip`).
    pub fn set_bar(&mut self, on: bool) {
        if self.bar != on {
            self.bar = on;
            self.dirty = true;
        }
    }

    pub fn bar(&self) -> bool {
        self.bar
    }

    /// The backend window has nothing to show: hidden, or in menu bar mode with the panel shut.
    pub fn window_hidden(&self) -> bool {
        self.hidden() || (self.bar && !self.expanded)
    }

    /// Tell the core which surface the pointer coordinates belong to: the strip or the window.
    pub fn pointer_on_strip(&mut self, on: bool) {
        if self.hover_strip != on {
            self.hover_strip = on;
            self.dirty = true;
        }
    }

    fn style(&self) -> Style {
        self.style_for(self.expanded)
    }

    /// The style of the panel when `open`, or of the pill.
    fn style_for(&self, open: bool) -> Style {
        let mut st = Style { now: ipc::now_ms(), ..Style::new(&self.cfg, self.bar) };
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
    fn zoom(&self) -> f32 {
        self.zoom_for(self.expanded)
    }

    /// How much larger than nominal the panel when `open`, or the pill, is drawn.
    fn zoom_for(&self, open: bool) -> f32 {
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
    fn panel_size(&self, view: &View) -> (u32, u32) {
        let st = self.style_for(true);
        let rows: f32 = view.sessions.iter().map(|s| st.session_h(s)).sum();
        let h = PANEL_PAD * 2.0 + rows.max(ROW_H) + FOOT_H;
        (st.panel_w as u32, h.ceil() as u32)
    }

    /// Size of the pill, or of what stands in for it, in logical px.
    fn pill_size(&self, view: &View) -> (u32, u32) {
        let n = view.sessions.len();
        let lv = self.limit_view(ipc::now_ms());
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

    fn animating(&self) -> bool {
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
    fn busy(&self) -> bool {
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
        let due = || self.drawn.is_none_or(|at| at.elapsed() >= self.interval() * 3 / 4);
        (self.moved || self.animating()) && due()
    }

    /// How long the backend may sleep before the next `tick`.
    pub fn interval(&self) -> Duration {
        let pace = self.pace();
        if self.moved { pace.min(Duration::from_millis(33)) } else { pace }
    }

    fn pace(&self) -> Duration {
        // macOS polls the pointer while the button is held.
        if self.press.is_some() || self.morph.is_some() {
            return Duration::from_millis(16);
        }
        if self.cfg.critters && !self.hidden() {
            let now = ipc::now_ms();
            if !self.leaving.is_empty() || self.state.sessions.values().any(|s| critters::lively(s, now)) {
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

    /// The voice of a session's critter, unless voices are off.
    fn voice_of(&self, id: Option<&str>) -> Option<Voice> {
        let critter = self.state.sessions.get(id?)?.critter.as_ref()?;
        self.cfg.voice(Some(match self.cfg.style {
            Art::Classic => Voice::Species(critter.species),
            Art::Burrow | Art::Tiles => Voice::Animal(critter.animal.unwrap_or_else(|| Animal::of(critter.species))),
        }))
    }

    /// Sound an alert about the session `id`, or about none in particular.
    fn on_alert(&self, alert: Alert, id: Option<&str>) {
        let on = match alert {
            Alert::NeedsInput | Alert::Failed => self.cfg.sound_needs_input,
            Alert::Done => self.cfg.sound_done,
        };
        if on && !self.muted {
            crate::sound::play(alert, self.voice_of(id), self.cfg.volume);
        }
    }

    /// Take a hook event in. A Stop hook that asks gets the session's messages in the same step:
    /// asking separately could be answered before the event, and a turn that goes on would look
    /// done.
    fn hook(&mut self, msg: HookMsg) -> Option<Vec<String>> {
        let id = crate::state::session_id(&msg.payload).map(str::to_string);
        let takes = msg.takes_messages && ipc::ends_turn(&msg.payload);
        let mut alert = self.parting(|core| core.state.apply(msg));
        let msgs = takes.then(|| id.as_deref().map(|id| self.take_queued(id)).unwrap_or_default());
        if let (Some(id), Some(_)) = (&id, msgs.as_ref().filter(|m| !m.is_empty())) {
            self.carry_on(id);
            alert = alert.filter(|a| *a != Alert::Done);
        }
        self.drop_unsent();
        // Critters first: the alert is in the session's voice.
        self.adopt(false);
        if let Some(alert) = alert {
            self.on_alert(alert, id.as_deref());
        }
        self.changed();
        msgs
    }

    pub fn handle(&mut self, req: Request, conn: Conn) {
        match req {
            Request::Hook(hook) => {
                if let Some(msgs) = self.hook(*hook) {
                    ipc::reply(conn, serde_json::to_vec(&msgs).unwrap_or_default());
                }
            }
            Request::Toggle => {
                self.pinned = !self.pinned;
                self.set_expanded(self.pinned);
                self.left_at = None;
                self.changed();
            }
            Request::Jump => self.jump(),
            Request::AutoHide => {
                self.auto_hide = !self.auto_hide;
                autohide::save(&autohide_path(), self.auto_hide);
                let text = if self.auto_hide { "auto hide on" } else { "auto hide off" };
                self.flash = Some((Instant::now(), text));
                self.changed();
            }
            Request::Mute => {
                self.muted = !self.muted;
                crate::sound::save_muted(&mute_path(), self.muted);
                let text = if self.muted { "sound off" } else { "sound on" };
                self.flash = Some((Instant::now(), text));
                if !self.muted {
                    crate::sound::play(Alert::Done, self.cfg.sample_voice(), self.cfg.volume);
                }
                self.changed();
            }
            Request::Limits(update) => {
                if self.state.limits.update(update, ipc::now_ms()) {
                    self.changed();
                }
            }
            Request::Context { session, used } => {
                if self.state.set_context(&session, used) {
                    self.changed();
                }
            }
            Request::Reload => self.reload(),
            Request::Send { session, text, key } => {
                let (sent, note) = self.send(&session, text, &key);
                ipc::reply(conn, serde_json::to_vec(&ipc::SendReply { sent, note: note.into() }).unwrap_or_default());
            }
            Request::Status => ipc::reply(conn, serde_json::to_vec(&self.state.ordered()).unwrap_or_default()),
            Request::Quit => std::process::exit(0),
        }
    }

    /// Take config.json and the runtime switches again. A config that does not parse (say, saved
    /// halfway through an edit) keeps the last good one rather than falling back to defaults.
    fn reload(&mut self) {
        self.config_mtime = config_mtime();
        match crate::config::try_load() {
            Ok(cfg) => self.cfg = cfg,
            Err(e) => eprintln!("agentimals: bad config, keeping the last good one: {e}"),
        }
        if !self.cfg.messages {
            self.queued.clear();
        }
        self.auto_hide = autohide::load(&autohide_path()).unwrap_or(self.cfg.auto_hide);
        self.muted = crate::sound::load_muted(&mute_path());
        self.adopt(true);
        self.changed();
    }

    /// Give sessions without one their critter: the species of their repository, and an accessory
    /// no other session of that species or animal wears. With `all`, check the others against the config
    /// too, in case their repository's species changed.
    fn adopt(&mut self, all: bool) {
        if !self.cfg.critters {
            return;
        }
        let todo: Vec<String> = self
            .state
            .ordered()
            .into_iter()
            .filter(|s| all || s.critter.is_none())
            .map(|s| s.id.clone())
            .collect();
        let before = self.state.book.clone();
        for id in todo {
            let State { sessions, book, .. } = &mut self.state;
            let others: Vec<Critter> =
                sessions.values().filter(|o| o.id != id).filter_map(|o| o.critter.clone()).collect();
            let Some(sess) = sessions.get_mut(&id) else { continue };
            // Where it started counts, not where it went since.
            let dir = sess.critter.as_ref().map_or(&sess.cwd, |c| &c.repo);
            let repo = Repo::of(std::path::Path::new(dir));
            let picked = self.cfg.repo_critters.iter().find(|(name, _)| repo.is_called(name)).map(|(_, &p)| (p.species, p.animal));
            let running: Vec<(Species, Animal)> = others.iter().map(|o| (o.species, o.animal())).collect();
            let (species, animal) =
                picked.unwrap_or_else(|| book.critter_for(&repo.key, &self.cfg.repo_critters, &running, ipc::now_ms()));
            let alone = others.iter().all(|o| o.animal() != animal);
            let mut worn: Vec<Accessory> =
                others.iter().filter(|o| o.species == species || o.animal() == animal).map(|o| o.accessory).collect();
            // One that came alone looks plain, whatever it wears as a classic creature.
            if others.iter().any(|o| o.alone && o.animal() == animal) {
                worn.push(Accessory::Plain);
            }
            match &mut sess.critter {
                Some(c) if (c.species, c.animal) == (species, Some(animal)) && !animal.banned().contains(&c.accessory) => continue,
                // The accessory stays with one that only its animal changed for, unless this animal bars it
                // or it is worn already.
                Some(c)
                    if c.species == species
                        && !animal.banned().contains(&c.accessory)
                        && (c.alone && alone || !worn.contains(&c.accessory)) =>
                {
                    c.animal = Some(animal);
                    c.alone &= alone;
                    continue;
                }
                _ => {}
            }
            // By id alone, so a resumed session usually finds its own again.
            let accessory = Accessory::pick(&worn, critters::seed(&id), animal.banned());
            sess.critter = Some(Critter { repo: repo.key, species, accessory, animal: Some(animal), alone });
        }
        if self.watch_config && self.state.book != before {
            self.state.book.save();
        }
    }

    /// Look up which branch each session is on, for the panel.
    fn find_branches(&mut self) {
        let show = self.cfg.show_branch;
        for s in self.state.sessions.values_mut() {
            s.branch = if show { s.find_branch() } else { None };
        }
    }

    fn changed(&mut self) {
        self.dirty = true;
        // Demo cores (tests, screenshots) keep their made up sessions out of the real state.
        if !self.watch_config {
            return;
        }
        if self.expanded {
            self.find_branches();
        }
        save_state(&self.state);
        // Write critters down for when their sessions are resumed.
        if self.cfg.critters {
            let now = ipc::now_ms();
            let State { sessions, book, .. } = &mut self.state;
            if sessions.values().fold(false, |acc, s| book.keep(&s.id, s.pet, now) | acc) {
                book.save();
            }
        }
    }

    /// What is under the pointer, if anything.
    fn hit(&self, x: f64, y: f64) -> Option<Target> {
        if let Some(aim) = self.aim.as_ref().filter(|_| self.expanded && !self.hover_strip)
            && self.view().sessions.iter().any(|s| s.id == aim.id) {
                return Some(Target::Session(aim.id.clone()));
            }
        // Nothing holds still to be clicked on its way.
        if self.morph.is_some() && !self.hover_strip {
            return None;
        }
        let view = self.lineup();
        if self.expanded && !self.hover_strip {
            let (x, y) = (x as f32, y as f32);
            let foot = self.desired_size().1 as f32 - PANEL_PAD - FOOT_H;
            if y >= foot {
                let cog = self.style().panel_w - COG_X;
                return ((x - cog).abs() <= COG_HIT / 2.0).then_some(Target::Settings);
            }
            // Subagent rows belong to their session's block.
            let st = self.style();
            let mut top = PANEL_PAD;
            for s in &view.sessions {
                let h = st.session_h(s);
                if y >= top && y < top + h {
                    // One on its way out cannot be clicked any more.
                    if s.left.is_some() {
                        return None;
                    }
                    let (bx, by) = bubble_at(st.panel_w, top, st.lead());
                    if self.cfg.messages && can_message(s) && !st.folded(s) && (x - bx).abs() <= BUBBLE_HIT / 2.0 && (y - by).abs() <= BUBBLE_HIT / 2.0 {
                        return Some(Target::Message(s.id.clone()));
                    }
                    return Some(Target::Session(s.id.clone()));
                }
                top += h;
            }
            return None;
        }
        let st = self.style();
        let at = if st.vertical { y } else { x } as f32 / self.zoom();
        let shown = if self.bar { STRIP_MAX } else { usize::MAX };
        let mut from = st.start - st.gap / 2.0;
        for s in view.sessions.iter().take(shown) {
            let to = from + st.slot(s);
            if (from..to).contains(&at) {
                return s.left.is_none().then(|| Target::Session(s.id.clone()));
            }
            from = to;
        }
        None
    }

    /// Start the settings window as its own process, or raise the one started last if it is still open.
    fn open_settings(&mut self) {
        if let Some(child) = &mut self.settings
            && matches!(child.try_wait(), Ok(None)) {
                // Still open, maybe behind other windows: bring it forward.
                focus::raise_process(child.id());
                return;
            }
        match spawn_self(&["settings"], None) {
            Ok(child) => {
                focus::raise_process(child.id());
                self.settings = Some(child);
            }
            Err(e) => eprintln!("agentimals: could not open settings: {e}"),
        }
    }

    /// Open the message window for a session, closing one still open for another.
    fn open_message(&mut self, id: &str) {
        // Fold the panel away so it does not sit over the box, and keep it shut until the
        // pointer comes back.
        self.expanded = false;
        self.pinned = false;
        self.hover_since = None;
        self.dirty = true;
        // The box proves it is the one we opened with this key, handed over on its stdin. A new
        // box makes any older key useless.
        let key = fresh_key();
        self.message_key = Some((id.to_string(), key.clone()));
        // Demo cores (tests, screenshots) start no windows.
        if !self.watch_config {
            return;
        }
        if let Some(mut child) = self.message.take()
            && matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
                let _ = child.wait();
            }
        // The click came to us, so we may hand the foreground on: the box must get the keys.
        ipc::allow_foreground();
        match spawn_self(&["message", id], Some(&key)) {
            Ok(child) => self.message = Some(child),
            Err(e) => eprintln!("agentimals: could not open the message window: {e}"),
        }
    }

    /// A message from the box opened with `key` for session `id`: kept for the session's Stop
    /// hook, which hands it over when the turn ends. Nothing is typed anywhere, so it cannot land
    /// in the wrong tab, chat or prompt. Returns whether it was kept, and what to tell the user.
    fn send(&mut self, id: &str, text: String, key: &str) -> (bool, &'static str) {
        if !self.cfg.messages {
            return (false, "messages are off");
        }
        // Only the box the daemon opened for this session, once. A program of the user's that wants
        // to badly enough can still take the daemon's place; see the guide.
        match self.message_key.take() {
            Some((for_id, k)) if for_id == id && !k.is_empty() && k == key => {}
            other => {
                self.message_key = other;
                return (false, "open the message box from the bubble");
            }
        }
        let text = crate::message_window::one_line(&text);
        if text.is_empty() {
            return (false, "nothing to send");
        }
        let Some(s) = self.state.sessions.get_mut(id) else { return (false, "that session is gone") };
        if !can_message(s) {
            return (false, "it only takes messages while Claude is working");
        }
        s.mark_seen();
        self.queued.entry(id.to_string()).or_default().push(text);
        self.flash = Some((Instant::now(), "sent when its turn ends"));
        self.changed();
        (true, "Claude reads it when this step ends")
    }

    /// A turn ended with messages waiting: its Stop hook hands them over and the session goes on,
    /// so it is not done yet.
    fn carry_on(&mut self, id: &str) {
        if let Some(s) = self.state.sessions.get_mut(id)
            && s.status == Status::Done {
                s.status = Status::Working;
                s.activity = "Reading your message".into();
            }
    }

    /// Forget messages whose turn ended without taking them (interrupted, failed, session closed),
    /// and say so: at the end of some later turn they could make no sense any more.
    fn drop_unsent(&mut self) {
        let sessions = &self.state.sessions;
        let before = self.queued.len();
        self.queued.retain(|id, _| sessions.get(id).is_some_and(can_message));
        if self.queued.len() < before {
            self.flash = Some((Instant::now(), "message not sent"));
            self.dirty = true;
        }
    }

    /// Hand over the messages queued for a session, forgetting them.
    fn take_queued(&mut self, id: &str) -> Vec<String> {
        let msgs = self.queued.remove(id).unwrap_or_default();
        if !msgs.is_empty() {
            self.dirty = true;
        }
        msgs
    }

    /// Focus the session that most needs the user, the one the label names first.
    fn jump(&mut self) {
        if let Some(origin) = self.answer_call() {
            focus::focus(origin);
        }
    }

    /// Where to jump next: to whoever calls and was not looked at, then by turns to those that
    /// were but still wait. One stopped by the usage limit comes last, as nothing can be done for it.
    fn next_call(&self) -> Option<String> {
        let blocked = self.state.limits.blocked(ipc::now_ms()).is_some();
        let mut calls = self.view().sessions;
        calls.retain(|s| s.status.is_urgent() || (s.status == Status::Done && !s.seen));
        calls.sort_by_key(|s| (blocked && s.limited, s.seen, call_order(s)));
        let first = calls.first()?;
        let last = calls.iter().position(|s| Some(&s.id) == self.jumped.as_ref()).filter(|_| first.seen);
        // After the last one of its kind it is the first one's turn again.
        let next = last.and_then(|i| calls.get(i + 1)).unwrap_or(first);
        Some(next.id.clone())
    }

    /// Mark the next session to jump to as seen. Returns where it is.
    fn answer_call(&mut self) -> Option<Origin> {
        let id = self.next_call()?;
        let s = self.state.sessions.get_mut(&id)?;
        s.mark_seen();
        let origin = s.origin.clone();
        self.jumped = Some(id);
        self.changed();
        Some(origin)
    }

    /// Tell the core how tall the screen it is on is, for the panel to fit.
    pub fn set_screen_height(&mut self, h: Option<f32>) {
        if self.screen_h != h {
            self.screen_h = h;
            self.dirty = true;
        }
    }

    /// The session under the pointer on the pill, to remember while the panel opens over it.
    fn aim(&self) -> Option<Aim> {
        let at = self.hover.filter(|_| !self.bar)?;
        match self.hit(at.0, at.1)? {
            Target::Session(id) => Some(Aim { id, at, gaps: self.corner_gaps(at) }),
            _ => None,
        }
    }

    /// How far a point of the window is from the corner it is anchored by, which stays put as the
    /// window changes size.
    fn corner_gaps(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let (w, h) = self.desired_size();
        let right = matches!(self.cfg.corner, Corner::TopRight | Corner::BottomRight);
        let bottom = matches!(self.cfg.corner, Corner::BottomRight | Corner::BottomLeft);
        (if right { w as f64 - x } else { x }, if bottom { h as f64 - y } else { y })
    }

    /// Forget the animal aimed at once the pointer has moved off it. Until the window has its new
    /// size, the pointer is still reported in the old one.
    fn keep_aim(&mut self) {
        let (Some(aim), Some(at)) = (&self.aim, self.hover) else { return };
        let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1) <= AIM_SLACK;
        if !near(at, aim.at) && !near(self.corner_gaps(at), aim.gaps) {
            self.aim = None;
        }
    }

    pub fn pointer_enter(&mut self, x: f64, y: f64) {
        self.hover = Some((x, y));
        self.keep_aim();
        self.hover_since = Some(Instant::now());
        self.left_at = None;
        self.dirty = true;
    }

    pub fn pointer_motion(&mut self, x: f64, y: f64) {
        // macOS reports where the pointer is, moved or not.
        self.moved |= self.hover != Some((x, y));
        self.hover = Some((x, y));
        self.keep_aim();
        // Moving on after a drop starts the hover dwell again.
        if self.hover_since.is_none() && self.press.is_none() {
            self.hover_since = Some(Instant::now());
        }
    }

    pub fn pointer_leave(&mut self) {
        self.hover = None;
        self.hover_since = None;
        self.left_at = Some(Instant::now());
        self.dirty = true;
    }

    pub fn hovering(&self) -> bool {
        self.hover.is_some()
    }

    /// A button went down at `cursor` (screen logical px, None when the backend cannot tell).
    /// Left waits for `release` to tell a click from a drag; the others click right away.
    pub fn press(&mut self, button: Button, cursor: Option<(f64, f64)>) {
        match (button, cursor, self.hover) {
            (Button::Left, Some(start), Some(grab)) if !self.bar => {
                self.press = Some(Press { start, grab, dragging: false });
            }
            _ => self.click(button),
        }
    }

    /// The pointer moved to `cursor` (screen logical px) on a `screen` of that size. While the
    /// left button is held this drags the pill: its corner and gaps in `cfg` follow, for the
    /// backend to place the window by.
    pub fn drag(&mut self, cursor: (f64, f64), screen: (f64, f64)) {
        let Some(p) = &mut self.press else { return };
        if !p.dragging {
            if (cursor.0 - p.start.0).hypot(cursor.1 - p.start.1) < DRAG_START {
                return;
            }
            p.dragging = true;
            let was_expanded = self.expanded;
            // Drag the dots alone; the panel shuts and stays shut until the drop.
            self.expanded = false;
            self.aim = None;
            self.morph = None;
            self.pinned = false;
            self.left_at = None;
            self.hover_since = None;
            if was_expanded {
                let (w, h) = self.desired_size();
                if let Some(p) = &mut self.press {
                    p.grab = (w as f64 / 2.0, h as f64 / 2.0);
                }
            }
        }
        let Some(p) = &self.press else { return };
        let (w, h) = self.desired_size();
        let at = (cursor.0 - p.grab.0, cursor.1 - p.grab.1);
        let (corner, offset) = crate::config::nearest(at, (w as f64, h as f64), screen);
        if self.cfg.corner != corner || self.cfg.offset != Some(offset) {
            self.cfg.corner = corner;
            self.cfg.offset = Some(offset);
            self.dirty = true;
        }
    }

    /// Mid drag, the pointer is over the display named `name`: the pill moves there, and the
    /// drop keeps it there. `drag`'s cursor and screen are then that display's. Before the drag
    /// starts (a click) this does nothing.
    pub fn drag_monitor(&mut self, name: &str) {
        if self.dragging() && self.cfg.monitor.as_deref() != Some(name) {
            self.cfg.monitor = Some(name.to_string());
            self.dirty = true;
        }
    }

    /// The left button is held since a `press`.
    pub fn pressed(&self) -> bool {
        self.press.is_some()
    }

    /// The pointer is mid drag.
    pub fn dragging(&self) -> bool {
        self.press.as_ref().is_some_and(|p| p.dragging)
    }

    /// The left button went up: click if it stayed put, or keep where a drag left the pill.
    pub fn release(&mut self) {
        let Some(p) = self.press.take() else { return };
        if !p.dragging {
            self.click(Button::Left);
            return;
        }
        self.dirty = true;
        if !self.watch_config {
            return;
        }
        let offset = self.cfg.offset.map(|o| serde_json::json!({ "x": o.x, "y": o.y }));
        let monitor = self.cfg.monitor.clone().map(serde_json::Value::from);
        let saved = crate::config::set("corner", self.cfg.corner.name().into())
            .and_then(|_| crate::config::set("offset", offset.unwrap_or_default()))
            .and_then(|_| crate::config::set("monitor", monitor.unwrap_or_default()));
        match saved {
            Ok(()) => self.config_mtime = config_mtime(),
            Err(e) => eprintln!("agentimals: could not save the position: {e}"),
        }
    }

    /// The press was cut short (the window lost the pointer): keep a drag, drop a click.
    pub fn release_drag(&mut self) {
        if self.dragging() {
            self.release();
        } else {
            self.press = None;
        }
    }

    pub fn click(&mut self, button: Button) {
        let Some((x, y)) = self.hover else { return };
        let id = match self.hit(x, y) {
            Some(Target::Session(id)) => id,
            Some(Target::Message(id)) if button == Button::Left => {
                self.open_message(&id);
                return;
            }
            Some(Target::Message(id)) => id,
            Some(Target::Settings) => {
                if button == Button::Left {
                    self.open_settings();
                }
                return;
            }
            None => return,
        };
        match button {
            Button::Left => {
                if let Some(s) = self.state.sessions.get_mut(&id) {
                    s.mark_seen();
                    focus::focus(s.origin.clone());
                }
            }
            Button::Right | Button::Middle => {
                if let Some(since) = self.state.sessions.get(&id).map(|s| s.since) {
                    self.parting(|core| core.dismissed.insert(id, since));
                }
            }
        }
        self.changed();
    }

    /// Timers: hover intent, reaping dead sessions, interrupt detection.
    pub fn tick(&mut self) {
        let now = Instant::now();
        // Hover intent: expand after a short dwell, collapse after a short grace.
        if let Some(since) = self.hover_since
            && !self.expanded && self.press.is_none() && now.duration_since(since) > Duration::from_millis(120)
            && self.hover.is_some_and(|(x, y)| self.on_shape(x, y)) {
                let aim = self.aim();
                self.set_expanded(true);
                self.aim = aim;
                self.changed();
            }
        if let Some(left) = self.left_at
            && now.duration_since(left) > Duration::from_millis(350) {
                self.left_at = None;
                if self.expanded {
                    self.set_expanded(false);
                    self.pinned = false;
                    self.changed();
                }
            }
        // There: the window fits what it shows again.
        if self.morph.is_some() && self.openness().is_none() {
            self.morph = None;
            self.dirty = true;
        }
        if let Some((at, _)) = self.flash
            && now.duration_since(at) > Duration::from_millis(1500) {
                self.flash = None;
                self.changed();
            }
        self.tick_limits();
        let ms = ipc::now_ms();
        if self.leaving.iter().any(|s| critters::gone(s, ms)) {
            self.leaving.retain(|s| !critters::gone(s, ms));
            self.dirty = true;
        }
        if now.duration_since(self.last_reap) > Duration::from_secs(2) {
            self.last_reap = now;
            let reaped = self.parting(|core| core.state.reap());
            if self.watch_config && config_mtime() != self.config_mtime {
                self.reload();
            }
            let ms = ipc::now_ms();
            let quiet_after = self.cfg.stuck_after_mins.saturating_mul(60_000);
            let news = self.state.check_interrupts(ms)
                | self.state.check_limits(ms)
                | self.state.check_quiet(ms, quiet_after)
                | self.state.check_titles();
            // Reap closed settings and message windows.
            if self.settings.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
                self.settings = None;
            }
            if self.message.as_mut().is_some_and(|c| !matches!(c.try_wait(), Ok(None))) {
                self.message = None;
            }
            let live: std::collections::HashSet<_> = self.state.sessions.keys().cloned().collect();
            self.dismissed.retain(|k, _| live.contains(k));
            self.drop_unsent();
            if reaped || news {
                self.changed();
            }
            // Elapsed times in the panel tick over, and branches get switched without an event.
            if self.expanded {
                if self.watch_config {
                    self.find_branches();
                }
                self.dirty = true;
            }
        }
    }

    /// Tick the limit countdown, announce when the limit lifts, follow the window reset.
    fn tick_limits(&mut self) {
        let now = ipc::now_ms();
        match self.state.limits.blocked(now) {
            Some(hit) => {
                let key = (hit.until - now).div_ceil(1000);
                if self.countdown_key != Some(key) {
                    self.countdown_key = Some(key);
                    self.dirty = true;
                }
            }
            None => {
                if self.state.limits.hit.take().is_some() {
                    if self.countdown_key.is_some() {
                        self.flash = Some((Instant::now(), "limit reset"));
                        self.on_alert(Alert::Done, None);
                    }
                    self.changed();
                }
                self.countdown_key = None;
            }
        }
        let ring = self.state.limits.session_used(now).map(|p| (p * 10.0).round() as u32);
        if ring != self.ring_key {
            self.ring_key = ring;
            self.dirty = true;
        }
    }

    fn start_frame(&mut self) {
        self.dirty = false;
        self.moved = false;
        self.drawn = Some(Instant::now());
    }

    /// Paint a frame of logical size `w` x `h` at `scale` device px per logical px.
    pub fn render(&mut self, w: u32, h: u32, scale: f32) -> Option<Pixmap> {
        self.start_frame();
        if let Some(b) = self.between(&self.lineup()) {
            return self.render_between(w, h, scale, &b);
        }
        self.paint(self.expanded, w, h, scale, false)
    }

    /// Where the pill and the panel sit in a window with room for both while one turns into the
    /// other, each in the corner the window is anchored by.
    fn between(&self, view: &View) -> Option<Between> {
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
        if self.cfg.critters && self.cfg.style == Art::Burrow && !view.sessions.is_empty() {
            round = round.min(burrow::CORNER * self.zoom_for(false));
        }
        Some(Between { pill, round, panel: place(panel), e: ease(u) })
    }

    /// The pointer at (`x`, `y`) is over what is drawn, the pill and the panel being whole shapes.
    fn on_shape(&self, x: f64, y: f64) -> bool {
        self.between(&self.lineup()).is_none_or(|b| b.outline().0.contains(x as f32, y as f32))
    }

    /// Paint the pill on its way to becoming the panel, or back: the outline grows from the one to
    /// the other with the panel showing through it as the pill fades, and the critters move from
    /// their places in the one to those in the other.
    fn render_between(&mut self, w: u32, h: u32, scale: f32, b: &Between) -> Option<Pixmap> {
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
        let t = self.start.elapsed().as_secs_f32();
        let sessions = self.cast();
        let (from, to) = (self.style_for(false), self.style_for(true));
        let zoom = self.zoom_for(false);
        let across = if from.vertical { b.pill.w } else { b.pill.h };
        let mid = across / zoom / 2.0;
        let starts = from.dots_at(&sessions, from.start).into_iter().map(|at| {
            let (x, y) = if from.vertical { (mid, at) } else { (at, mid + from.low) };
            (b.pill.x + x * zoom, b.pill.y + y * zoom, from.dot / 2.0 * zoom)
        });
        let ends = panel_spots(&to, &sessions).into_iter().map(|(x, y, r)| (b.panel.x + x, b.panel.y + y, r));
        let burrow = to.critters && to.scene.art == Art::Burrow;
        let mut p = Painter { pix: &mut pix, scale, fonts: &mut self.fonts, pal: self.cfg.colors };
        // The pill and the panel were drawn without their edges: the outline has one.
        let edge = if burrow { BURROW_EDGE } else { p.pal.text.a(PILL_EDGE + (PANEL_EDGE - PILL_EDGE) * e) };
        let i = if burrow { 0.5 } else { 0.75 };
        p.rrect(shape.x + i, shape.y + i, shape.w - 2.0 * i, shape.h - 2.0 * i, radius - i, None, Some((edge, 1.0)));
        let scene = Scene { news: None, pointer: None, hush: false, ..to.scene };
        for (i, ((s, a), z)) in sessions.iter().zip(starts).zip(ends).enumerate() {
            let lerp = |a: f32, b: f32| a + (b - a) * e;
            let (x, y, r) = (lerp(a.0, z.0), lerp(a.1, z.1), lerp(a.2, z.2));
            if to.critters {
                let c = status_color(&p.pal, s.status);
                critters::draw(&mut p, x, y, r, i, s, c, to.now, t, &scene);
            } else {
                draw_round_dot(&mut p, x, y, s, t);
            }
        }
        Some(pix)
    }

    /// Paint the panel when `open`, or the pill, `w` x `h` logical px. With `ghost` the critters
    /// are left out.
    fn paint(&mut self, open: bool, w: u32, h: u32, scale: f32, ghost: bool) -> Option<Pixmap> {
        let bw = (w as f32 * scale).round().max(1.0) as u32;
        let bh = (h as f32 * scale).round().max(1.0) as u32;
        let mut pix = Pixmap::new(bw, bh)?;
        let t = self.start.elapsed().as_secs_f32();

        // Take what we need out of self so the painter can borrow fonts mutably.
        let expanded = open;
        let opacity = self.cfg.opacity;
        let now_ms = ipc::now_ms();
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

    fn strip_parts(&self, view: &View) -> StripParts {
        let lv = self.limit_view(ipc::now_ms());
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
        if let Some((_, text)) = self.flash {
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
        let t = self.start.elapsed().as_secs_f32();
        let sessions = self.cast();
        let view = View { sessions: sessions.iter().collect() };
        let hidden = self.hidden_in(&view);
        let parts = self.strip_parts(&view);
        let flash = self.flash.map(|(_, text)| text);
        let pal = if light { self.cfg.colors.on_light() } else { self.cfg.colors };
        let mut st = self.style();
        if self.hover_strip {
            st.scene.pointer = self.hover.map(|(x, y)| (x as f32, y as f32));
        }
        let mut p = Painter { pix: &mut pix, scale, fonts: &mut self.fonts, pal };
        p.clear();
        let (w, cy) = (w as f32, h as f32 / 2.0);
        if let Some(text) = flash {
            p.text(text, STRIP_PAD + 1.0, cy + 4.0, LABEL_SIZE, true, p.pal.text);
        } else if !hidden {
            draw_strip(&mut p, w, cy, &sessions, &parts, t, st);
        }
        Some(pix)
    }
}

fn draw_strip(p: &mut Painter, w: f32, mid: f32, sessions: &[Session], parts: &StripParts, t: f32, mut st: Style) {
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

/// Color and speed of a working session's spinner: slower waiting on background agents, dim and
/// slow once the session has gone quiet.
fn spinner(s: &Session, c: Rgba) -> (Rgba, f32) {
    if s.quiet_since.is_some() {
        (c.a(0.45), 0.3)
    } else if s.awaiting_background() {
        (c, 0.6)
    } else {
        (c, 1.0)
    }
}

/// The dots in the pill or strip, starting at `start` along it, whose middle is at `mid` across it.
/// The hole session `i` of a row shares with neighbours that edit the same checkout.
fn den(sessions: &[Session], spots: &[(f32, f32)], i: usize, st: &Style) -> Option<Den> {
    if !st.critters || st.vertical || st.scene.art != Art::Burrow {
        return None;
    }
    let joined = |k: usize| sessions[k].edits_with(&sessions[k + 1]);
    let first = (0..i).rev().take_while(|&k| joined(k)).last().unwrap_or(i);
    let last = (i + 1..sessions.len()).take_while(|&k| joined(k - 1)).last().unwrap_or(i);
    let half = (st.dot + st.gap) / 2.0;
    let at = |k: usize| spots[k].0;
    let end = |k: usize, d: f32| if k == i { at(i) + d * 2.0 } else { at(i) + d };
    (first < last).then(|| Den { left: at(first), right: at(last), from: end(first, -half), to: end(last, half) })
}

fn draw_dots(p: &mut Painter, start: f32, mid: f32, sessions: &[Session], t: f32, st: &mut Style) {
    let place = |at: f32| if st.vertical { (mid, at) } else { (at, mid + st.low) };
    let spots: Vec<(f32, f32)> = st.dots_at(sessions, start).into_iter().map(place).collect();
    st.scene.news = critters::news(sessions, st.now).map(|i| (i, spots[i].0, spots[i].1));
    if st.ghost {
        return;
    }
    for (i, (s, &(cx, cy))) in sessions.iter().zip(&spots).enumerate() {
        st.scene.den = den(sessions, &spots, i, st);
        draw_dot(p, cx, cy, i, s, t, st);
        // Animals bring their young, and the panel has the rest.
        if s.left.is_none() && (!st.critters || st.scene.art == Art::Classic) {
            draw_satellites(p, cx, cy, st.dot / 2.0, s.running_subagents(), t);
            draw_dot_marks(p, cx, cy, st.dot / 2.0, s);
        }
    }
}

fn draw_dot(p: &mut Painter, cx: f32, cy: f32, i: usize, s: &Session, t: f32, st: &Style) {
    if st.critters {
        let c = status_color(&p.pal, s.status);
        critters::draw(p, cx, cy, st.dot / 2.0, i, s, c, st.now, t, &st.scene);
        return;
    }
    draw_round_dot(p, cx, cy, s, t);
}

/// The plain round dot, used with critters off.
fn draw_round_dot(p: &mut Painter, cx: f32, cy: f32, s: &Session, t: f32) {
    let c = status_color(&p.pal, s.status);
    let r = DOT / 2.0;
    match s.status {
        Status::Idle => p.ring(cx, cy, r - 1.0, 1.3, c),
        Status::Working if s.compacting.is_some() => {
            // Compacting: rings that squeeze in onto a solid core.
            for k in 0..2 {
                let phase = (t * 0.9 + k as f32 * 0.5).fract();
                let rr = r + 1.5 - phase * (r + 0.5);
                p.ring(cx, cy, rr.max(1.5), 1.3, c.a(0.25 + 0.6 * phase));
            }
            p.circle(cx, cy, 1.8, c);
        }
        Status::Working => {
            p.ring(cx, cy, r - 1.0, 1.8, c.a(0.22));
            let (c, speed) = spinner(s, c);
            let a0 = t * std::f32::consts::TAU * 0.8 * speed;
            p.arc(cx, cy, r - 1.0, a0, 2.0, 1.8, c);
        }
        Status::Done => {
            if !s.seen {
                p.circle(cx, cy, r + 2.0, c.a(0.18));
            }
            p.circle(cx, cy, r - 0.5, if s.seen { c.a(0.55) } else { c });
        }
        Status::NeedsInput | Status::Error => {
            if s.status == Status::NeedsInput || !s.seen {
                let phase = (t * 1.1).fract();
                p.circle(cx, cy, r + 0.5 + phase * 5.0, c.a(0.45 * (1.0 - phase)));
            }
            p.circle(cx, cy, r - 0.5, c);
        }
    }
}

/// Marks on a session's dot in the pill: a red corner badge when auto mode refused a call this
/// turn, and a thin bar underneath filling up as the task list gets done.
fn draw_dot_marks(p: &mut Painter, cx: f32, cy: f32, r: f32, s: &Session) {
    if let Some((done, total)) = s.task_progress().filter(|(d, t)| d < t) {
        let (x, y, w) = (cx - r, cy + r + 1.8, r * 2.0);
        p.rrect(x, y, w, 1.6, 0.8, Some(p.pal.text.a(0.16)), None);
        if done > 0 {
            p.rrect(x, y, (w * done as f32 / total as f32).max(1.6), 1.6, 0.8, Some(p.pal.done), None);
        }
    }
    if !s.denials.is_empty() {
        let (bx, by) = (cx + r * 0.8, cy - r * 0.8);
        p.circle(bx, by, 2.4, p.pal.background);
        p.circle(bx, by, 1.6, p.pal.error);
    }
}

/// Tiny dots slowly orbiting a session's dot, one per running subagent (at most 3).
fn draw_satellites(p: &mut Painter, cx: f32, cy: f32, r: f32, n: usize, t: f32) {
    let n = n.min(3);
    let r = r + 2.5;
    for i in 0..n {
        let a = t * std::f32::consts::TAU * 0.25 + i as f32 * std::f32::consts::TAU / n as f32;
        p.circle(cx + a.cos() * r, cy + a.sin() * r, 1.2, p.pal.working.a(0.85));
    }
}

/// One compact subagent row centered on `cy`, text starting at `x`.
fn draw_subagent(p: &mut Painter, (x, cy): (f32, f32), right: f32, a: &Subagent, parent: &Session, t: f32, st: &Style) {
    let now = st.now;
    let dx = x - 8.0;
    if a.running() && st.critters && st.scene.art != Art::Classic {
        // Neighbors hop one after the other.
        let hop = ((t * 1.6 - cy * 0.02).fract() * std::f32::consts::PI).sin() * 2.0;
        cub(p, parent.animal(), dx - 1.0, cy + 1.0 - hop, 4.0);
    } else if a.running() && st.critters {
        critters::draw_duckling(p, dx, cy, t);
    } else if a.running() {
        p.ring(dx, cy, 3.0, 1.2, p.pal.working.a(0.22));
        p.arc(dx, cy, 3.0, t * std::f32::consts::TAU * 0.8, 2.0, 1.2, p.pal.working);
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
fn draw_folded(p: &mut Painter, x: f32, y: f32, right: f32, s: &Session, now: u64) {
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
    p.arc(dx - 2.4, cy - 2.2, 4.6, 0.25, std::f32::consts::FRAC_PI_2 - 0.25, 1.0, c);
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

/// Small clock face for the limit countdown, centered on (`cx`, `cy`).
fn draw_clock(p: &mut Painter, cx: f32, cy: f32, c: Rgba) {
    let r = CLOCK / 2.0 - 0.75;
    p.ring(cx, cy, r, 1.4, c);
    p.rrect(cx - 0.6, cy - r + 2.2, 1.2, r - 1.6, 0.6, Some(c), None);
    p.rrect(cx - 0.6, cy - 0.6, r - 1.8, 1.2, 0.6, Some(c), None);
}

/// Bold text starting at `at` along a pill or strip whose middle is at `mid` across it, reading
/// down in a column. Returns the length used.
fn draw_label(p: &mut Painter, at: f32, mid: f32, text: &str, vertical: bool, c: Rgba) -> f32 {
    if vertical {
        p.text_down(text, mid - 4.0, at, LABEL_SIZE, true, c)
    } else {
        p.text(text, at, mid + 4.0, LABEL_SIZE, true, c)
    }
}

/// Clock plus countdown, placed like `draw_label`. Returns the length used.
fn draw_countdown(p: &mut Painter, at: f32, mid: f32, text: &str, vertical: bool, c: Rgba) -> f32 {
    let clock = at + CLOCK / 2.0;
    let (cx, cy) = if vertical { (mid, clock) } else { (clock, mid) };
    draw_clock(p, cx, cy, c);
    CLOCK + 4.0 + draw_label(p, at + CLOCK + 4.0, mid, text, vertical, c)
}

#[allow(clippy::too_many_arguments)]
fn draw_pill(
    p: &mut Painter,
    (w, h): (f32, f32),
    sessions: &[Session],
    label: Option<&str>,
    t: f32,
    opacity: f32,
    lv: &LimitView,
    mut st: Style,
) {
    // Along the pill, and across it.
    let (len, mid) = if st.vertical { (h, w / 2.0) } else { (w, h / 2.0) };
    let urgent = sessions.iter().any(|s| s.status.is_urgent() && !s.seen && s.left.is_none());
    let call = urgent_color(&p.pal, sessions);
    // Critters are drawn for an opaque pill: it only fades while none of them is up to anything.
    let resting = |s: &Session| s.status == Status::Idle || (s.status == Status::Done && s.seen);
    let opacity = if st.critters && !sessions.iter().all(resting) { 1.0 } else { opacity };
    let bg = p.pal.background.a(if sessions.is_empty() { 0.55 } else { 0.86 } * opacity);
    let pulse = 0.55 + 0.45 * (t * std::f32::consts::TAU * 0.55).sin().abs();
    let i = 0.75;
    let (bw, bh, r) = (w - 2.0 * i, h - 2.0 * i, mid - i);
    let burrow = st.critters && st.scene.art == Art::Burrow && !sessions.is_empty();
    if burrow {
        let rows = st.vertical.then(|| st.dots_at(sessions, st.start));
        // The sun keeps clear of the label and the countdown, and crosses the top of a column.
        let long = if st.vertical { w } else { st.start + st.dots_len(sessions) + st.end };
        burrow::landscape(p, (0.0, 0.0), (w, h), long, lv.sky(), mid + st.low, st.dot / 2.0, rows.as_deref(), t, opacity, urgent);
        st.scene.hush = urgent;
        match urgent {
            true => burrow::border(p, w, h, call.a(pulse), 1.5),
            false if !st.ghost => burrow::border(p, w, h, BURROW_EDGE, 1.0),
            // The outline on its way draws the edge.
            false => {}
        }
    } else if urgent {
        // A question or failure takes the whole border over until it is seen.
        p.rrect(i, i, bw, bh, r, Some(bg), Some((call.a(pulse), 1.5)));
    } else {
        // The border doubles as the usage ring, a full lap at 100%.
        p.rrect(i, i, bw, bh, r, Some(bg), (!st.ghost).then_some((p.pal.text.a(PILL_EDGE), 1.0)));
        if let Some(pct) = lv.session {
            p.stadium_progress(i, i, bw, bh, pct / 100.0, 1.5, lv.ring_color(&p.pal, pct).a(0.9));
        }
    }
    let countdown = lv.countdown();
    if sessions.is_empty() {
        match &countdown {
            Some(c) => {
                draw_countdown(p, PAD, mid, c, st.vertical, p.pal.error);
            }
            None => p.ring(w / 2.0, h / 2.0, 2.5, 1.1, p.pal.faint.a(0.8)),
        }
        return;
    }
    draw_dots(p, st.start, mid, sessions, t, &mut st);
    if burrow && !urgent {
        let long = if st.vertical { w } else { st.start + st.dots_len(sessions) + st.end };
        burrow::sun(p, lv.sky(), lv.pace(), long, opacity);
    }
    let mut at = st.start + st.dots_len(sessions) + GAP + st.sign;
    if let Some(label) = label {
        let reserve = countdown.as_ref().map_or(0.0, |c| GAP + st.sign + CLOCK + 4.0 + stable_width(p.fonts, c, LABEL_SIZE));
        let max = len - at - st.end - reserve;
        let text = p.fonts.fit(label, LABEL_SIZE, true, max);
        let long = p.fonts.measure(&text, LABEL_SIZE, true);
        if burrow {
            draw_sign(p, at, mid, long, st.vertical);
        }
        at += draw_label(p, at, mid, &text, st.vertical, call) + GAP + st.sign;
    }
    if let Some(c) = &countdown {
        if burrow {
            draw_sign(p, at, mid, CLOCK + 4.0 + stable_width(p.fonts, c, LABEL_SIZE), st.vertical);
        }
        draw_countdown(p, at, mid, c, st.vertical, p.pal.error);
    }
}

/// A dark board behind a text `long` in front of the landscape.
fn draw_sign(p: &mut Painter, at: f32, mid: f32, long: f32, vertical: bool) {
    let (a, b) = (at - 3.5, long + 7.0);
    let c = Some(p.pal.background.a(0.92));
    match vertical {
        true => p.rrect(mid - 8.5, a, 17.0, b, 5.0, c, None),
        false => p.rrect(a, mid - 8.5, b, 17.0, 5.0, c, None),
    }
}

/// Usage line at the bottom of the panel: 5 hour usage with a bar, or the countdown while limited.
/// `w` is where the line has to end, left of the cog.
fn draw_limit_row(p: &mut Painter, w: f32, top: f32, lv: &LimitView) {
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

fn draw_flash(p: &mut Painter, w: f32, h: f32, text: &str, opacity: f32) {
    p.rrect(0.75, 0.75, w - 1.5, h - 1.5, h / 2.0, Some(p.pal.background.a(0.86 * opacity)), Some((p.pal.text.a(0.10), 1.0)));
    p.text(text, PAD + 2.0, h / 2.0 + 4.0, LABEL_SIZE, true, p.pal.text);
}

#[allow(clippy::too_many_arguments)]
fn draw_panel(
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
    let news = critters::news(sessions, now);
    st.scene.news = news.map(|i| {
        let above: f32 = sessions[..i].iter().map(|s| st.session_h(s)).sum();
        (i, st.row_x, PANEL_PAD + above + st.row_y())
    });
    let spots = panel_spots(&st, sessions);
    let burrow = st.critters && st.scene.art == Art::Burrow && !sessions.is_empty();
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
        let fade = critters::fade(s, now);
        let goodbye = |p: &mut Painter| {
            if !st.ghost {
                let c = status_color(&p.pal, s.status);
                critters::draw(p, st.row_x, dot_y, dot_r, i, s, c, now, t, &st.scene);
            }
        };
        if fade <= 0.0 {
            goodbye(p);
            continue;
        }
        if s.left.is_some() || st.ghost {
            // Drawn last, over its fading row, or on its way to here.
        } else if st.critters {
            let c = status_color(&p.pal, s.status);
            critters::draw(p, st.row_x, dot_y, dot_r, i, s, c, now, t, &st.scene);
            // Beside the top of its head, however large that is.
            let out = (dot_r - CRITTER_ROW_R) * 0.6;
            // Animals in a burrow ask with their arms.
            if st.scene.art == Art::Classic || !answerable(s) {
                critters::draw_say(p, st.row_x + 2.0 + out, dot_y - dot_r - 9.0, s, now, t);
            }
        } else {
            draw_dot(p, st.row_x, dot_y, i, s, t, &st);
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
fn panel_spots(st: &Style, sessions: &[Session]) -> Vec<(f32, f32, f32)> {
    let mut top = PANEL_PAD;
    sessions
        .iter()
        .map(|s| {
            let small = st.folded(s);
            let middle = if small { FOLDED_H / 2.0 - 1.0 } else { st.row_y() };
            let r = if small { st.row_r.min(FOLDED_R) } else { st.row_r };
            let spot = (st.row_x, top + middle * critters::room(s, st.now), r);
            top += st.session_h(s);
            spot
        })
        .collect()
}

/// The burrow landscape behind the whole panel, as in the pill: sky with the sun showing the usage,
/// a ledge for each critter to stand on, and the ground under the footer. The sky dims behind the
/// text so it reads.
fn draw_panel_landscape(p: &mut Painter, w: f32, h: f32, spots: &[(f32, f32, f32)], t: f32, lv: &LimitView, st: &Style) {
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

/// The message button: a speech bubble with three dots, brighter with a soft backdrop on hover.
fn draw_bubble(p: &mut Painter, cx: f32, cy: f32, hover: bool) {
    if hover {
        p.circle(cx, cy, 10.0, p.pal.text.a(0.10));
    }
    let c = if hover { p.pal.text } else { p.pal.subtle };
    let (bw, bh) = (13.0, 9.5);
    let (x, y) = (cx - bw / 2.0, cy - bh / 2.0 - 1.0);
    p.rrect(x, y, bw, bh, 3.5, Some(c), None);
    // The tail, under the bubble's left side.
    let mut pb = tiny_skia::PathBuilder::new();
    pb.move_to(x + 2.5, y + bh - 0.5);
    pb.line_to(x + 2.5, y + bh + 3.0);
    pb.line_to(x + 6.5, y + bh - 0.5);
    pb.close();
    if let Some(path) = pb.finish() {
        p.fill_shape(&path, c);
    }
    for k in -1..=1 {
        p.circle(cx + k as f32 * 3.2, y + bh / 2.0, 0.95, p.pal.background);
    }
}

/// The settings cog: eight teeth around a hollow hub, brighter with a soft backdrop on hover.
fn draw_cog(p: &mut Painter, cx: f32, cy: f32, hover: bool) {
    if hover {
        p.circle(cx, cy, 9.5, p.pal.text.a(0.09));
    }
    let c = if hover { p.pal.text } else { p.pal.faint };
    let (outer, inner, teeth) = (6.2, 4.6, 8);
    let mut pb = tiny_skia::PathBuilder::new();
    let step = std::f32::consts::TAU / teeth as f32;
    for k in 0..teeth {
        let a = k as f32 * step;
        // Each tooth: a flat top over its middle 40%, sloping down to the body between teeth.
        let pts = [(a - step * 0.30, inner), (a - step * 0.16, outer), (a + step * 0.16, outer), (a + step * 0.30, inner)];
        for (i, (ang, r)) in pts.into_iter().enumerate() {
            let (x, y) = (cx + ang.cos() * r, cy + ang.sin() * r);
            if k == 0 && i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
    }
    pb.close();
    if let Some(path) = pb.finish() {
        p.fill_shape(&path, c);
    }
    p.circle(cx, cy, 2.1, p.pal.background);
}

fn state_path() -> std::path::PathBuf {
    // Not the running overlay's own when testing.
    if cfg!(test) {
        return std::env::temp_dir().join(format!("agentimals-overlay-test-{}.json", std::process::id()));
    }
    ipc::runtime_dir().join("agentimals-state.json")
}

/// Runtime `agentimals autohide` choice, kept next to the state file so it survives restarts.
pub fn autohide_path() -> std::path::PathBuf {
    state_path().with_file_name("agentimals-autohide.json")
}

/// Runtime `agentimals mute` choice, kept next to the state file so it survives restarts.
pub fn mute_path() -> std::path::PathBuf {
    state_path().with_file_name("agentimals-mute.json")
}

fn save_state(state: &State) {
    if let Ok(json) = serde_json::to_vec(state) {
        let tmp = state_path().with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(tmp, state_path());
        }
    }
}

fn load_state() -> State {
    let mut st: State = std::fs::read(state_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    st.book = Book::load();
    st.reap();
    st
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{Corner, Large};
    use crate::limits::Window;
    use crate::state::{Task, TaskState};

    fn session(i: usize) -> Session {
        let now = ipc::now_ms();
        Session {
            id: format!("s{i}"),
            cwd: format!("/src/p{i}"),
            title: None,
            status: Status::Working,
            activity: String::new(),
            origin: Origin::default(),
            transcript: None,
            started: now - 100_000 + i as u64,
            since: now,
            last_event: now,
            subagents: Vec::new(),
            spawns: Vec::new(),
            seen: false,
            limited: false,
            limit_pending: false,
            tasks: Vec::new(),
            denials: Vec::new(),
            compacting: None,
            quiet_since: None,
            pet: Default::default(),
            critter: None,
            edits: None,
            feature: None,
            wrote: Vec::new(),
            branch: None,
            left: None,
            shares: None,
            titles: Default::default(),
        }
    }

    fn bar_core(n: usize) -> Core {
        let mut st = State::default();
        for i in 0..n {
            let s = session(i);
            st.sessions.insert(s.id.clone(), s);
        }
        let mut core = Core::demo(Config { critters: false, ..Config::default() }, st);
        core.set_bar(true);
        core
    }

    /// Id of the session under (`x`, `y`), if any.
    fn hit_id(core: &Core, x: f64, y: f64) -> Option<String> {
        match core.hit(x, y) {
            Some(Target::Session(id)) => Some(id),
            _ => None,
        }
    }

    /// Center x of the `i`th dot in the strip.
    fn dot_x(i: usize) -> f64 {
        (STRIP_PAD + DOT / 2.0 + i as f32 * (DOT + GAP)) as f64
    }

    fn pill_core(n: usize) -> Core {
        let mut core = bar_core(n);
        core.set_bar(false);
        core
    }

    #[test]
    fn made_up_sessions_stay_out_of_the_state_file() {
        // Tests share the path, so any demo core that saves fails this, not only the one here.
        let mut core = pill_core(2);
        core.changed();
        assert!(core.needs_draw());
        assert!(!state_path().exists());
    }

    #[test]
    fn critters_grow_the_pill() {
        let mut core = pill_core(3);
        let plain = core.desired_size();
        core.cfg.critters = true;
        let (w, h) = core.desired_size();
        assert!(w > plain.0 && h == CRITTER_PILL_H as u32);
        // Each critter is hit at its own center.
        for i in 0..3 {
            let x = PAD + CRITTER_DOT / 2.0 + i as f32 * (CRITTER_DOT + CRITTER_GAP);
            assert_eq!(hit_id(&core, x as f64, 17.0), Some(format!("s{i}")));
        }
    }

    #[test]
    fn vertical_pill_is_a_column() {
        let mut core = pill_core(3);
        for critters in [false, true] {
            core.cfg.critters = critters;
            core.cfg.layout = Layout::Horizontal;
            let row = core.desired_size();
            core.cfg.layout = Layout::Vertical;
            let (w, h) = core.desired_size();
            assert!(w == row.1 && h > 2 * w, "{w}x{h}");
            let st = core.style();
            for i in 0..3 {
                let y = st.start + st.dot / 2.0 + i as f32 * (st.dot + st.gap);
                assert_eq!(hit_id(&core, 1.0, y as f64), Some(format!("s{i}")));
                assert_eq!(hit_id(&core, w as f64 - 1.0, y as f64), Some(format!("s{i}")));
            }
            // The label and the countdown make it longer, not wider.
            core.state.sessions.get_mut("s1").unwrap().status = Status::NeedsInput;
            let (lw, lh) = core.desired_size();
            assert!(lw == w && lh > h);
            assert!(core.render(lw, lh, 1.0).is_some());
            core.state.sessions.get_mut("s1").unwrap().status = Status::Working;
        }
    }

    #[test]
    fn large_doubles_the_pill() {
        let mut core = pill_core(3);
        for (critters, layout) in [(true, Layout::Horizontal), (true, Layout::Vertical), (false, Layout::Horizontal)] {
            (core.cfg.critters, core.cfg.layout, core.cfg.large) = (critters, layout, Large::Off);
            let small = core.desired_size();
            core.cfg.large = Large::Panel;
            assert_eq!(core.desired_size(), small);
            core.cfg.large = Large::Both;
            let both = core.desired_size();
            core.cfg.large = Large::Pill;
            let (w, h) = core.desired_size();
            assert_eq!((w, h), both);
            let pads = if critters && layout == Layout::Horizontal { 4.0 * (LARGE_PAD - PAD) } else { 0.0 };
            assert_eq!((w, h), (small.0 * 2 + pads as u32, small.1 * 2));
            assert!(core.render(w, h, 1.0).is_some());
            let st = core.style();
            for i in 0..3 {
                let at = ((st.start + st.dot / 2.0 + i as f32 * (st.dot + st.gap)) * LARGE) as f64;
                let (x, y) = if st.vertical { (10.0, at) } else { (at, 10.0) };
                assert_eq!(hit_id(&core, x, y), Some(format!("s{i}")));
            }
        }
        // Hidden stays hidden.
        core.state.sessions.clear();
        assert_eq!(core.desired_size(), (1, 1));
    }

    #[test]
    fn large_grows_the_panels_critters() {
        let mut core = pill_core(3);
        core.expanded = true;
        core.cfg.critters = true;
        let (w, h) = core.desired_size();
        core.cfg.large = Large::Pill;
        assert_eq!(core.desired_size(), (w, h));
        core.cfg.large = Large::Both;
        let both = core.desired_size();
        core.cfg.large = Large::Panel;
        let large = core.desired_size();
        assert_eq!(large, both);
        assert_eq!(large, (w + (LARGE_TEXT_X - CRITTER_TEXT_X) as u32, h + 3 * (LARGE_ROW_H - CRITTER_ROW_H) as u32));
        for i in 0..3 {
            let y = PANEL_PAD + (i as f32 + 0.5) * LARGE_ROW_H;
            assert_eq!(hit_id(&core, LARGE_ROW_X as f64, y as f64), Some(format!("s{i}")));
        }
        let cog = (large.0 as f64 - COG_X as f64, large.1 as f64 - 12.0);
        assert_eq!(core.hit(cog.0, cog.1), Some(Target::Settings));
        assert!(core.render(large.0, large.1, 1.0).is_some());
    }

    #[test]
    fn the_menu_bar_strip_ignores_layout_and_large() {
        let mut core = bar_core(3);
        core.cfg.critters = true;
        let size = core.strip_size(22.0);
        (core.cfg.layout, core.cfg.large) = (Layout::Vertical, Large::Both);
        assert_eq!(core.strip_size(22.0), size);
        let x = STRIP_PAD + STRIP_CRITTER / 2.0 + STRIP_CRITTER + CRITTER_GAP;
        assert_eq!(hit_id(&core, x as f64, 11.0), Some("s1".into()));
    }

    #[test]
    fn alerts_are_in_the_voice_of_the_sessions_species() {
        let mut core = pill_core(2);
        core.cfg.critters = true;
        for s in core.state.sessions.values_mut() {
            s.critter = None;
        }
        assert_eq!(core.voice_of(Some("s0")), None);
        core.adopt(false);
        core.cfg.style = Art::Classic;
        let species = core.state.sessions["s0"].critter.as_ref().unwrap().species;
        // Whatever it wears.
        for a in Accessory::ALL {
            core.state.sessions.get_mut("s0").unwrap().critter.as_mut().unwrap().accessory = a;
            assert_eq!(core.voice_of(Some("s0")), Some(Voice::Species(species)));
        }
        assert_eq!((core.voice_of(None), core.voice_of(Some("gone"))), (None, None));
        core.cfg.critter_sounds = false;
        assert_eq!(core.voice_of(Some("s0")), None);
        (core.cfg.critter_sounds, core.cfg.critters) = (true, false);
        assert_eq!(core.voice_of(Some("s0")), None);
        // Animals have voices of their own.
        (core.cfg.critters, core.cfg.style) = (true, Art::Burrow);
        core.state.sessions.get_mut("s0").unwrap().critter.as_mut().unwrap().animal = Some(Animal::Owl);
        assert_eq!(core.voice_of(Some("s0")), Some(Voice::Animal(Animal::Owl)));
    }

    fn event(id: &str, name: &str, takes_messages: bool) -> HookMsg {
        let payload = serde_json::json!({ "session_id": id, "hook_event_name": name });
        HookMsg { origin: Default::default(), payload, ts: ipc::now_ms(), takes_messages }
    }

    /// Open the message box for `id` (a demo core starts no window) and return its key.
    fn boxed(core: &mut Core, id: &str) -> String {
        core.open_message(id);
        core.message_key.as_ref().unwrap().1.clone()
    }

    #[test]
    fn messages_wait_for_the_turn_to_end() {
        let mut core = pill_core(3);
        core.cfg.messages = true;
        assert_eq!(core.state.sessions["s0"].origin.agent, Agent::Claude);
        let key = boxed(&mut core, "s0");
        assert!(core.send("s0", "also update the docs".into(), &key).0);
        let key = boxed(&mut core, "s0");
        assert!(core.send("s0", "then commit".into(), &key).0);
        assert_eq!(core.flash.map(|f| f.1), Some("sent when its turn ends"));
        // A session already waiting for the user has no turn to end: nothing is kept.
        core.state.sessions.get_mut("s1").unwrap().status = Status::Done;
        let key = boxed(&mut core, "s1");
        assert_eq!(core.send("s1", "hello".into(), &key), (false, "it only takes messages while Claude is working"));
        // Nor for Copilot, whose Stop hook cannot carry on.
        core.state.sessions.get_mut("s2").unwrap().origin.agent = Agent::Copilot;
        let key = boxed(&mut core, "s2");
        assert!(!core.send("s2", "hello".into(), &key).0);
        assert_eq!(core.take_queued("s1"), Vec::<String>::new());
        assert_eq!(core.take_queued("s2"), Vec::<String>::new());
        // The Stop hook takes them once.
        assert_eq!(core.take_queued("s0"), vec!["also update the docs".to_string(), "then commit".to_string()]);
        assert!(core.take_queued("s0").is_empty());
    }

    #[test]
    fn only_the_box_the_daemon_opened_can_send() {
        let mut core = pill_core(2);
        core.cfg.messages = true;
        let refused = (false, "open the message box from the bubble");
        // No box open: another program asking is turned away.
        assert_eq!(core.send("s0", "rm -rf the tests".into(), ""), refused);
        let key = boxed(&mut core, "s0");
        // A guess, or the key for another session, does not do.
        assert_eq!(core.send("s0", "hi".into(), "0123456789abcdef0123456789abcdef"), refused);
        assert_eq!(core.send("s1", "hi".into(), &key), refused);
        // A newer box makes the old key useless.
        let newer = boxed(&mut core, "s0");
        assert_ne!(key, newer);
        assert_eq!(core.send("s0", "hi".into(), &key), refused);
        // The right one works once.
        assert!(core.send("s0", "hi".into(), &newer).0);
        assert_eq!(core.send("s0", "again".into(), &newer), refused);
        assert_eq!(core.take_queued("s0"), vec!["hi".to_string()]);
        assert!(core.take_queued("s1").is_empty());
    }

    #[test]
    fn messages_are_off_by_default() {
        let mut core = pill_core(1);
        assert!(!core.cfg.messages);
        // Where the bubble would be is just the row, and nothing is kept for the session.
        core.expanded = true;
        let st = core.style();
        let (bx, by) = bubble_at(st.panel_w, PANEL_PAD, st.lead());
        assert_eq!(core.hit(bx as f64, by as f64), Some(Target::Session("s0".into())));
        let key = boxed(&mut core, "s0");
        assert_eq!(core.send("s0", "hello".into(), &key), (false, "messages are off"));
        assert!(core.take_queued("s0").is_empty());
        assert!(!core.state.sessions["s0"].seen);
    }

    #[test]
    fn a_session_at_a_prompt_gets_it_once_the_turn_ends() {
        let mut core = pill_core(1);
        core.cfg.messages = true;
        core.state.sessions.get_mut("s0").unwrap().status = Status::NeedsInput;
        // Nothing is typed, so the prompt cannot be answered by it; the Stop hook hands it over.
        let key = boxed(&mut core, "s0");
        assert!(core.send("s0", "no, use the other one".into(), &key).0);
        assert_eq!(core.take_queued("s0"), vec!["no, use the other one".to_string()]);
    }

    #[test]
    fn only_the_end_of_the_sessions_own_turn_takes_messages() {
        let mut core = pill_core(1);
        core.cfg.messages = true;
        let key = boxed(&mut core, "s0");
        assert!(core.send("s0", "hi".into(), &key).0);
        // Any other event that asks is not a hook that would hand them over.
        assert_eq!(core.hook(event("s0", "PostToolUse", true)), None);
        let mut sub = event("s0", "Stop", true);
        sub.payload["agent_id"] = "a1".into();
        assert_eq!(core.hook(sub), None);
        assert_eq!(core.hook(event("s0", "Stop", true)), Some(vec!["hi".to_string()]));
    }

    #[test]
    fn a_turn_with_messages_waiting_is_not_done() {
        let mut core = pill_core(1);
        core.cfg.messages = true;
        let key = boxed(&mut core, "s0");
        core.send("s0", "also update the docs".into(), &key);
        // The event and the messages go in one step, so the session never shows as done.
        assert_eq!(core.hook(event("s0", "Stop", true)), Some(vec!["also update the docs".to_string()]));
        assert_eq!(core.state.sessions["s0"].status, Status::Working);
        assert_eq!(core.state.sessions["s0"].activity, "Reading your message");
        // Nothing waiting: done.
        assert_eq!(core.hook(event("s0", "Stop", true)), Some(Vec::new()));
        assert_eq!(core.state.sessions["s0"].status, Status::Done);
        // Other hooks get no answer.
        assert_eq!(core.hook(event("s0", "UserPromptSubmit", false)), None);
    }

    #[test]
    fn a_message_whose_turn_never_ends_well_is_dropped() {
        let unsent = |core: &Core| core.queued.is_empty() && core.flash.map(|f| f.1) == Some("message not sent");
        let waiting = || {
            let mut core = pill_core(2);
            core.cfg.messages = true;
            let key = boxed(&mut core, "s0");
            assert!(core.send("s0", "also update the docs".into(), &key).0);
            core
        };
        // Carried through the rest of the turn, prompts included, and other sessions' turns.
        let mut core = waiting();
        core.hook(event("s0", "PreToolUse", false));
        core.hook(event("s0", "PermissionRequest", false));
        core.hook(event("s1", "Stop", true));
        assert_eq!(core.queued["s0"].len(), 1);
        // The turn failed, or ended with nobody asking for it.
        for e in ["StopFailure", "Stop", "SessionEnd"] {
            let mut core = waiting();
            core.hook(event("s0", e, false));
            assert!(unsent(&core), "{e}");
        }
        // Interrupted: no hook tells, the tick finds out.
        let mut core = waiting();
        core.state.sessions.get_mut("s0").unwrap().status = Status::Idle;
        core.drop_unsent();
        assert!(unsent(&core));
    }

    #[test]
    fn the_bubble_on_a_row_writes_that_session_a_message() {
        for critters in [false, true] {
            let mut core = pill_core(3);
            core.expanded = true;
            core.cfg.critters = critters;
            core.cfg.messages = true;
            let st = core.style();
            let mut top = PANEL_PAD;
            for s in core.lineup().sessions {
                let (bx, by) = bubble_at(st.panel_w, top, st.lead());
                assert_eq!(core.hit(bx as f64, by as f64), Some(Target::Message(s.id.clone())));
                // The rest of the row still jumps.
                assert_eq!(hit_id(&core, st.row_x as f64, (top + st.session_h(s) / 2.0) as f64), Some(s.id.clone()));
                top += st.session_h(s);
            }
        }
        // A session waiting for the user, or a Copilot one, cannot take a message: no bubble.
        let mut core = pill_core(2);
        core.cfg.messages = true;
        core.expanded = true;
        core.state.sessions.get_mut("s0").unwrap().status = Status::Done;
        core.state.sessions.get_mut("s1").unwrap().origin.agent = Agent::Copilot;
        let st = core.style();
        let mut top = PANEL_PAD;
        for s in core.lineup().sessions {
            let (bx, by) = bubble_at(st.panel_w, top, st.lead());
            assert_eq!(core.hit(bx as f64, by as f64), Some(Target::Session(s.id.clone())));
            top += st.session_h(s);
        }
        // Clicking it starts the message window, not a jump; a demo core opens nothing.
        let mut core = pill_core(1);
        core.cfg.messages = true;
        core.expanded = true;
        let st = core.style();
        let (bx, by) = bubble_at(st.panel_w, PANEL_PAD, st.lead());
        core.pointer_enter(bx as f64, by as f64);
        core.click(Button::Left);
        assert!(core.message.is_none());
        // The panel folds away so it does not cover the box.
        assert!(!core.expanded);
        assert!(!core.state.sessions["s0"].seen);
    }

    #[test]
    fn critter_rows_are_taller_and_hit_where_drawn() {
        let mut core = pill_core(3);
        core.expanded = true;
        let plain = core.desired_size().1;
        core.cfg.critters = true;
        assert_eq!(core.desired_size().1, plain + 3 * (CRITTER_ROW_H - ROW_H) as u32);
        for i in 0..3 {
            let y = PANEL_PAD + (i as f32 + 0.5) * CRITTER_ROW_H;
            assert_eq!(hit_id(&core, CRITTER_ROW_X as f64, y as f64), Some(format!("s{i}")));
        }
    }

    #[test]
    fn branch_takes_a_line_unless_turned_off() {
        let dir = std::env::temp_dir().join(format!("agentimals-line-{}", std::process::id()));
        std::fs::create_dir_all(dir.join(".git")).unwrap();
        std::fs::write(dir.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        let mut core = pill_core(2);
        core.expanded = true;
        core.cfg.critters = true;
        let plain = core.desired_size().1;
        core.state.sessions.get_mut("s0").unwrap().cwd = dir.to_string_lossy().into_owned();
        core.find_branches();
        let grown = core.desired_size().1 - plain;
        assert_eq!(grown as f32, core.style().sub_top() + SUB_H + SUB_PAD - CRITTER_ROW_H);
        // The session below moved down with it.
        let y = PANEL_PAD + CRITTER_ROW_H + grown as f32;
        assert_eq!(hit_id(&core, 100.0, y as f64 - 1.0), Some("s0".into()));
        assert_eq!(hit_id(&core, 100.0, y as f64 + 1.0), Some("s1".into()));
        core.cfg.show_branch = false;
        core.find_branches();
        assert_eq!(core.desired_size().1, plain);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn title_moves_the_activity_to_the_branch_line() {
        let mut core = pill_core(2);
        core.expanded = true;
        let plain = core.desired_size().1;
        let s0 = |core: &mut Core, title: Option<&str>, branch: Option<&str>| {
            let s = core.state.sessions.get_mut("s0").unwrap();
            s.title = title.map(Into::into);
            s.branch = branch.map(Into::into);
            core.desired_size().1
        };
        let branch = s0(&mut core, None, Some("main"));
        assert!(branch > plain);
        // They share the line, and the activity keeps it without a branch.
        assert_eq!(s0(&mut core, Some("Fix the login"), Some("main")), branch);
        assert_eq!(s0(&mut core, Some("Fix the login"), None), branch);
        assert_eq!(s0(&mut core, Some(""), None), plain);
    }

    #[test]
    fn sessions_of_a_repo_share_a_species() {
        let mut core = pill_core(4);
        core.cfg.critters = true;
        for (id, cwd) in [("s0", "/nowhere/app"), ("s1", "/nowhere/app"), ("s2", "/nowhere/web"), ("s3", "/nowhere/app")] {
            core.state.sessions.get_mut(id).unwrap().cwd = cwd.into();
        }
        core.adopt(false);
        let of = |core: &Core, id: &str| core.state.sessions[id].critter.clone().unwrap();
        assert_eq!(of(&core, "s0").species, of(&core, "s1").species);
        assert_ne!(of(&core, "s0").species, of(&core, "s2").species);
        let worn = ["s0", "s1", "s3"].map(|id| of(&core, id).accessory);
        assert!(worn[0] != worn[1] && worn[0] != worn[2] && worn[1] != worn[2], "{worn:?}");
        // Moving elsewhere changes nothing.
        let was = of(&core, "s0");
        core.state.sessions.get_mut("s0").unwrap().cwd = "/nowhere/web".into();
        core.adopt(true);
        assert_eq!(of(&core, "s0"), was);
        // The config wins, and dropping it again brings back the repository's own species.
        let other = Species::all().find(|&s| s != was.species && s != of(&core, "s2").species).unwrap();
        core.cfg.repo_critters.insert("App".into(), other.into());
        core.adopt(true);
        assert_eq!(["s0", "s1", "s3"].map(|id| of(&core, id).species), [other; 3]);
        assert_eq!(["s0", "s1", "s3"].map(|id| of(&core, id).accessory), worn);
        core.cfg.repo_critters.clear();
        core.adopt(true);
        assert_eq!(of(&core, "s1").species, was.species);
    }

    #[test]
    fn every_accessory_shows_on_every_species() {
        let (mut s, mut fonts, pal) = (session(0), Fonts::load(), Palette::default());
        for (species, status) in Species::all().flat_map(|sp| [(sp, Status::Working), (sp, Status::Error)]) {
            s.status = status;
            let looks: std::collections::HashSet<Vec<u8>> = Accessory::ALL
                .into_iter()
                .map(|accessory| {
                    s.critter = Some(Critter { repo: String::new(), species, accessory, animal: None, alone: false });
                    // One session's share of the pill.
                    let (w, h) = (CRITTER_DOT + CRITTER_GAP, CRITTER_PILL_H);
                    let mut pix = Pixmap::new(w as u32, h as u32).unwrap();
                    let mut p = Painter { pix: &mut pix, scale: 1.0, fonts: &mut fonts, pal };
                    let (x, y) = (w / 2.0, h / 2.0 + CRITTER_LOW);
                    critters::draw(&mut p, x, y, CRITTER_DOT / 2.0, 0, &s, pal.done, s.since, 0.3, &Scene { art: Art::Classic, ..Scene::default() });
                    pix.data().to_vec()
                })
                .collect();
            assert_eq!(looks.len(), Accessory::ALL.len(), "{} {status:?}", species.name());
        }
    }

    /// What is drawn of `s` in its share of the pill, as a map from pixel to color.
    fn portrait(s: &Session, art: Art, fonts: &mut Fonts) -> Vec<[u8; 4]> {
        let pal = Palette::default();
        let (w, h) = (CRITTER_DOT + CRITTER_GAP, CRITTER_PILL_H);
        let mut pix = Pixmap::new(w as u32, h as u32).unwrap();
        pix.fill(tiny_skia::Color::from_rgba8(17, 17, 27, 255));
        let mut p = Painter { pix: &mut pix, scale: 1.0, fonts, pal };
        let scene = Scene { art, ..Scene::default() };
        let c = status_color(&pal, s.status);
        critters::draw(&mut p, w / 2.0, h / 2.0 + CRITTER_LOW, CRITTER_DOT / 2.0, 0, s, c, s.since + 60_000, 0.3, &scene);
        pix.data().as_chunks::<4>().0.to_vec()
    }

    fn pixels_apart(a: &[[u8; 4]], b: &[[u8; 4]]) -> usize {
        let far = |(x, y): (&[u8; 4], &[u8; 4])| (0..3).any(|k| x[k].abs_diff(y[k]) > 30);
        a.iter().zip(b).filter(|&p| far(p)).count()
    }

    #[test]
    fn animals_and_states_are_told_apart_at_a_glance() {
        let (mut s, mut fonts) = (session(0), Fonts::load());
        let wear = |s: &mut Session, animal: Animal| {
            let species = animal.species();
            s.critter = Some(Critter { repo: String::new(), species, accessory: Accessory::Plain, animal: Some(animal), alone: false });
        };
        for art in [Art::Burrow, Art::Tiles] {
            let cast: Vec<_> = Animal::ALL
                .into_iter()
                .map(|animal| {
                    wear(&mut s, animal);
                    portrait(&s, art, &mut fonts)
                })
                .collect();
            for i in 0..cast.len() {
                for j in 0..i {
                    let n = pixels_apart(&cast[i], &cast[j]);
                    assert!(n >= 60, "{art:?} {:?} {:?}: {n}", Animal::ALL[i], Animal::ALL[j]);
                }
            }
            for animal in Animal::ALL {
                wear(&mut s, animal);
                let states = [(Status::Idle, true), (Status::Working, false), (Status::Done, false), (Status::NeedsInput, false), (Status::Error, false)];
                let looks = states.map(|(status, seen)| {
                    (s.status, s.seen) = (status, seen);
                    portrait(&s, art, &mut fonts)
                });
                (s.status, s.seen) = (Status::Working, false);
                for i in 0..looks.len() {
                    for j in 0..i {
                        let n = pixels_apart(&looks[i], &looks[j]);
                        assert!(n >= 40, "{art:?} {animal:?} {:?} {:?}: {n}", states[i], states[j]);
                    }
                }
            }
        }
    }

    #[test]
    fn every_style_draws_every_state_everywhere() {
        let mut core = pill_core(5);
        core.cfg.critters = true;
        let all = [Status::Idle, Status::Working, Status::Done, Status::NeedsInput, Status::Error];
        for (i, status) in all.into_iter().enumerate() {
            let s = core.state.sessions.get_mut(&format!("s{i}")).unwrap();
            (s.status, s.activity) = (status, "Allow? Bash · Run database migration: npm run migrate on staging now".into());
        }
        for style in [Art::Burrow, Art::Tiles, Art::Classic] {
            for (layout, large, expanded) in [
                (Layout::Horizontal, Large::Off, false),
                (Layout::Vertical, Large::Off, false),
                (Layout::Horizontal, Large::Both, true),
            ] {
                (core.cfg.style, core.cfg.layout, core.cfg.large, core.expanded) = (style, layout, large, expanded);
                let (w, h) = core.desired_size();
                for scale in [1.0, 1.25, 2.0] {
                    assert!(core.render(w, h, scale).is_some());
                }
            }
            core.expanded = false;
            core.set_bar(true);
            let (w, h) = core.strip_size(22.0);
            assert!(core.render_strip(w, h, 2.0, true).is_some());
            core.set_bar(false);
        }
    }

    #[test]
    fn the_panel_keeps_the_pills_order_whatever_happens() {
        let mut core = pill_core(4);
        let ids = |core: &Core| core.lineup().sessions.iter().map(|s| s.id.clone()).collect::<Vec<_>>();
        let order = ["s0", "s1", "s2", "s3"];
        for (id, status) in [("s0", Status::Idle), ("s2", Status::NeedsInput), ("s3", Status::Error), ("s1", Status::Done)] {
            core.state.sessions.get_mut(id).unwrap().status = status;
            for (expanded, hover) in [(false, None), (true, None), (true, Some((10.0, 10.0)))] {
                (core.expanded, core.hover) = (expanded, hover);
                assert_eq!(ids(&core), order);
            }
        }
        // Rows are hit in that order, the first one from the top.
        assert_eq!(hit_id(&core, 50.0, (PANEL_PAD + 5.0) as f64), Some("s0".into()));
    }

    #[test]
    fn questions_wrap_and_idle_sessions_fold() {
        let mut core = pill_core(2);
        core.expanded = true;
        core.cfg.critters = true;
        let plain = core.desired_size().1 as f32;
        core.state.sessions.get_mut("s1").unwrap().status = Status::Idle;
        assert_eq!(core.desired_size().1 as f32, plain - CRITTER_ROW_H + FOLDED_H);
        let folded = core.desired_size().1 as f32;
        let s = core.state.sessions.get_mut("s0").unwrap();
        (s.status, s.title) = (Status::NeedsInput, Some("Add rate limiting".into()));
        s.activity = "Allow? Bash · Run database migration: npm run migrate on the staging database".into();
        let st = core.style();
        let lines = st.asks["s0"].len();
        assert!(lines >= 2 && st.asks["s0"].iter().all(|l| !l.ends_with('…')));
        let grown = core.desired_size().1 as f32 - folded;
        assert_eq!(grown, st.sub_top() + (lines + 1) as f32 * SUB_H + SUB_PAD - CRITTER_ROW_H);
        // Nothing to answer about one that failed.
        core.state.sessions.get_mut("s0").unwrap().status = Status::Error;
        assert_eq!(core.desired_size().1 as f32, folded + grown - SUB_H);
    }

    #[test]
    fn whoever_calls_stands_out_in_a_burrow() {
        let mut core = pill_core(3);
        core.cfg.critters = true;
        for (id, animal) in [("s0", Animal::Rabbit), ("s1", Animal::Duck), ("s2", Animal::Bear)] {
            let critter = Critter { repo: String::new(), species: animal.species(), accessory: Accessory::Plain, animal: Some(animal), alone: false };
            let s = core.state.sessions.get_mut(id).unwrap();
            (s.critter, s.since) = (Some(critter), s.since - 60_000);
        }
        let (w, h) = core.desired_size();
        // How bright a place is, on average.
        let light = |core: &mut Core, i: usize| {
            let pix = core.render(w, h, 1.0).unwrap();
            let x0 = PAD as u32 + i as u32 * (CRITTER_DOT + CRITTER_GAP) as u32;
            let at = |x: u32, y: u32| pix.pixel(x0 + x, y).map_or(0, |p| p.red() as u32 + p.green() as u32 + p.blue() as u32);
            (2..CRITTER_DOT as u32 * 30).map(|k| at(k % 18, 2 + k / 18)).sum::<u32>()
        };
        let calm = [0, 1, 2].map(|i| light(&mut core, i));
        core.state.sessions.get_mut("s1").unwrap().status = Status::NeedsInput;
        let called = [0, 1, 2].map(|i| light(&mut core, i));
        assert!(called[0] < calm[0] * 8 / 10 && called[2] < calm[2] * 8 / 10, "{calm:?} {called:?}");
        assert!(called[1] > calm[1], "{calm:?} {called:?}");
        // Once looked at, the others come back, and the sign stays up.
        core.state.sessions.get_mut("s1").unwrap().seen = true;
        let seen = [0, 1, 2].map(|i| light(&mut core, i));
        assert!(seen[0] > called[0] && seen[2] > called[2]);
    }

    #[test]
    fn animals_keep_their_look_whoever_comes_and_goes() {
        // Other ids pick other accessories, plain among them.
        for n in 0..40 {
            let mut core = pill_core(0);
            core.cfg.critters = true;
            core.cfg.style = Art::Burrow;
            core.cfg.repo_critters.insert("app".into(), Animal::Fox.species().into());
            let arrive = |core: &mut Core, i: u64| {
                let mut s = session(i as usize);
                (s.id, s.cwd, s.started) = (format!("{n}-{i}"), "/nowhere/app".into(), i);
                core.state.sessions.insert(s.id.clone(), s);
                core.adopt(false);
            };
            let look = |core: &Core, i: u64| {
                let id = format!("{n}-{i}");
                core.cast().iter().find(|s| s.id == id).unwrap().critter.as_ref().unwrap().accessory
            };
            arrive(&mut core, 0);
            assert_eq!(look(&core, 0), Accessory::Plain);
            arrive(&mut core, 1);
            let second = look(&core, 1);
            assert_eq!(look(&core, 0), Accessory::Plain, "{n}");
            assert_ne!(second, Accessory::Plain, "{n}");
            core.state.sessions.remove(&format!("{n}-0"));
            assert_eq!(look(&core, 1), second, "{n}");
            arrive(&mut core, 2);
            assert_eq!(look(&core, 1), second, "{n}");
            assert_ne!(look(&core, 2), second, "{n}");
        }
    }

    #[test]
    fn animals_dress_up_only_among_their_own() {
        let mut core = pill_core(3);
        core.cfg.critters = true;
        for (id, animal, alone) in [("s0", Animal::Fox, false), ("s1", Animal::Fox, false), ("s2", Animal::Owl, true)] {
            let critter = Critter { repo: String::new(), species: animal.species(), accessory: Accessory::Crown, animal: Some(animal), alone };
            core.state.sessions.get_mut(id).unwrap().critter = Some(critter);
        }
        let worn = |core: &Core| core.cast().iter().map(|s| s.critter.as_ref().unwrap().accessory).collect::<Vec<_>>();
        assert_eq!(worn(&core), [Accessory::Crown, Accessory::Crown, Accessory::Plain]);
        core.cfg.style = Art::Classic;
        assert_eq!(worn(&core), [Accessory::Crown; 3]);
        for style in [Art::Burrow, Art::Tiles, Art::Classic] {
            (core.cfg.style, core.cfg.accessories) = (style, false);
            assert_eq!(worn(&core), [Accessory::Plain; 3]);
        }
        // Turned on again, each has its own back.
        core.cfg.accessories = true;
        assert_eq!(worn(&core), [Accessory::Crown; 3]);
    }

    #[test]
    fn borders_tell_failures_and_usage_from_questions() {
        let pal = Palette::default();
        let mut a = session(0);
        let mut b = session(1);
        a.status = Status::NeedsInput;
        assert_eq!(urgent_color(&pal, &[a.clone(), b.clone()]), pal.attention);
        // The color of the one the label names.
        b.status = Status::Error;
        let name = most_urgent([&a, &b]).unwrap().project();
        assert_eq!((name, urgent_color(&pal, &[a, b])), ("p1".into(), pal.error));
        let lv = LimitView { levels: true, ..LimitView::default() };
        assert_eq!([50.0, 94.0, 95.0].map(|pct| lv.ring_color(&pal, pct)), [pal.usage, pal.usage, pal.error]);
    }

    #[test]
    fn strip_critters_fit_a_menu_bar() {
        let mut core = bar_core(2);
        core.cfg.critters = true;
        for i in 0..2 {
            let x = STRIP_PAD + STRIP_CRITTER / 2.0 + i as f32 * (STRIP_CRITTER + CRITTER_GAP);
            assert_eq!(hit_id(&core, x as f64, 11.0), Some(format!("s{i}")));
        }
        // Feet and the task bar below them stay inside a 22 px bar.
        let below = STRIP_CRITTER / 2.0 + 1.8 + 1.6;
        assert!(11.0 + STRIP_CRITTER_LOW + below <= 22.0);
        assert_eq!(core.strip_size(22.0).1, 22);
    }

    /// As if `ms` had passed since the critters that are leaving left.
    fn age_leavers(core: &mut Core, ms: u64) {
        core.leaving.iter_mut().for_each(|s| s.left = s.left.map(|x| Exit { at: x.at - ms, ..x }));
    }

    #[test]
    fn critters_say_goodbye_before_their_place_closes() {
        let mut core = pill_core(3);
        core.cfg.critters = true;
        let full = core.desired_size();
        core.parting(|c| c.state.sessions.remove("s1"));
        assert_eq!(core.interval(), Duration::from_millis(33));
        // It keeps its place for now, but cannot be clicked, and the others stay where they were.
        assert_eq!(core.desired_size(), full);
        let x = |i: usize| (PAD + CRITTER_DOT / 2.0 + i as f32 * (CRITTER_DOT + CRITTER_GAP)) as f64;
        assert_eq!([0, 1, 2].map(|i| hit_id(&core, x(i), 17.0)), [Some("s0".into()), None, Some("s2".into())]);
        for ms in [0, 300, 300, 200, 200] {
            age_leavers(&mut core, ms);
            for expanded in [false, true] {
                core.expanded = expanded;
                let (w, h) = core.desired_size();
                assert!(core.render(w, h, 1.0).is_some());
            }
            core.expanded = false;
        }
        // Closing, however long the frames above took.
        let at = ipc::now_ms() - 1_000;
        core.leaving.iter_mut().for_each(|s| s.left = s.left.map(|x| Exit { at, ..x }));
        let part = core.desired_size().0;
        age_leavers(&mut core, 500);
        let closed = core.desired_size().0;
        assert!(closed < part && part < full.0, "{closed} {part} {}", full.0);
        assert_eq!(closed, full.0 - (CRITTER_DOT + CRITTER_GAP) as u32);
        assert_eq!(hit_id(&core, x(1), 17.0), Some("s2".into()));
        core.tick();
        assert!(core.leaving.is_empty() && core.needs_draw());
    }

    #[test]
    fn the_last_critter_is_seen_off_before_the_pill_hides() {
        let mut core = pill_core(1);
        core.cfg.critters = true;
        core.cfg.hide_when_empty = true;
        core.parting(|c| c.state.sessions.clear());
        assert!(!core.hidden());
        age_leavers(&mut core, 2_000);
        assert!(core.hidden());
    }

    #[test]
    fn a_goodbye_does_not_bring_back_the_auto_hidden_pill() {
        let mut core = pill_core(2);
        core.cfg.critters = true;
        core.auto_hide = true;
        assert!(core.hidden());
        core.parting(|c| c.state.sessions.remove("s0"));
        assert!(core.hidden());
    }

    #[test]
    fn dismissed_critters_leave_and_can_come_back() {
        let mut core = pill_core(2);
        core.cfg.critters = true;
        let since = core.state.sessions["s0"].since;
        core.parting(|c| c.dismissed.insert("s0".into(), since));
        let exits = |core: &Core| core.leaving.iter().map(|s| s.left.unwrap().dismissed).collect::<Vec<_>>();
        assert_eq!(core.lineup().sessions.iter().filter(|s| s.left.is_some()).count(), 1);
        assert_eq!(exits(&core), [true]);
        // Its status changes while it is on its way out.
        core.parting(|c| c.state.sessions.get_mut("s0").unwrap().since += 1);
        assert!(core.leaving.is_empty() && core.lineup().sessions.len() == 2);
        // An urgent one that leaves is not called out any more.
        let s = core.state.sessions.get_mut("s0").unwrap();
        (s.status, s.seen) = (Status::NeedsInput, false);
        assert!(core.urgent_label(&core.lineup()).is_some());
        core.parting(|c| c.state.sessions.remove("s0"));
        assert_eq!(exits(&core), [false]);
        assert_eq!(core.urgent_label(&core.lineup()), None);
    }

    #[test]
    fn plain_dots_go_at_once() {
        let mut core = pill_core(2);
        core.parting(|c| c.state.sessions.remove("s0"));
        assert!(core.leaving.is_empty() && core.lineup().sessions.len() == 1);
    }

    #[test]
    fn critters_pace_frames_by_what_moves() {
        let mut core = pill_core(1);
        core.cfg.critters = true;
        let now = ipc::now_ms();
        let set = |core: &mut Core, status, since| {
            let s = core.state.sessions.get_mut("s0").unwrap();
            (s.status, s.since) = (status, since);
        };
        set(&mut core, Status::Done, now);
        assert_eq!(core.interval(), Duration::from_millis(33));
        set(&mut core, Status::Done, now - 60_000);
        assert_eq!(core.interval(), Duration::from_millis(200));
        set(&mut core, Status::Working, now - 60_000);
        assert_eq!(core.interval(), Duration::from_millis(50));
        core.cfg.critters = false;
        set(&mut core, Status::Done, now);
        assert_eq!(core.interval(), Duration::from_millis(500));
    }

    #[test]
    fn the_mouse_does_not_set_the_pace_of_drawing() {
        let mut core = pill_core(1);
        core.cfg.critters = true;
        let (w, h) = core.desired_size();
        assert!(core.needs_draw());
        core.render(w, h, 1.0).unwrap();
        assert!(!core.needs_draw());
        // Enough to look at the pointer soon, but not for every step it takes.
        core.pointer_motion(5.0, 5.0);
        assert!(!core.needs_draw());
        assert_eq!(core.interval(), Duration::from_millis(33));
        core.drawn = Instant::now().checked_sub(Duration::from_millis(33));
        assert!(core.needs_draw());
        core.render(w, h, 1.0).unwrap();
        assert!(!core.moved);
        // What changes shows right away.
        core.changed();
        assert!(core.needs_draw());
    }

    #[test]
    fn a_pointer_passing_over_the_pill_leaves_it_at_rest() {
        let mut core = pill_core(1);
        core.cfg.critters = true;
        let s = core.state.sessions.get_mut("s0").unwrap();
        (s.status, s.since) = (Status::Done, ipc::now_ms() - 60_000);
        core.pointer_enter(5.0, 5.0);
        core.pointer_leave();
        assert_eq!(core.interval(), Duration::from_millis(50));
        core.left_at = Instant::now().checked_sub(Duration::from_secs(1));
        core.tick();
        assert_eq!(core.interval(), Duration::from_millis(200));
    }

    #[test]
    fn dragging_the_pill_moves_it_to_the_nearest_corner() {
        let screen = (1920.0, 1080.0);
        let mut core = pill_core(2);
        let (w, h) = core.desired_size();
        // Top right pill, held at its left end.
        let origin = crate::config::origin(core.cfg.corner, core.cfg.gaps(), (w as f64, h as f64), screen);
        core.pointer_enter(5.0, 10.0);
        let start = (origin.0 + 5.0, origin.1 + 10.0);
        core.press(Button::Left, Some(start));
        // A wobble is still a click.
        core.drag((start.0 + 2.0, start.1 + 1.0), screen);
        assert!(!core.dragging());
        assert_eq!(core.cfg.offset, None);
        // Down to the bottom left quarter.
        core.drag((305.0, 810.0), screen);
        assert!(core.dragging());
        assert!(!core.hidden());
        assert_eq!(core.cfg.corner, Corner::BottomLeft);
        let o = core.cfg.offset.unwrap();
        assert_eq!((o.x, o.y), (300, 1080 - 800 - h as i32));
        let at = crate::config::origin(core.cfg.corner, core.cfg.gaps(), (w as f64, h as f64), screen);
        assert_eq!(at, (300.0, 800.0));
        core.release();
        assert!(!core.pressed());
        // The position stays after the drop.
        assert_eq!(core.cfg.offset, Some(o));
    }

    #[test]
    fn dragging_onto_another_display_moves_the_pill_there() {
        let screen = (1920.0, 1080.0);
        let mut core = pill_core(2);
        core.pointer_enter(5.0, 10.0);
        core.press(Button::Left, Some((1700.0, 30.0)));
        // A click does not pick a display.
        core.drag_monitor(r"\\.\DISPLAY2");
        assert_eq!(core.cfg.monitor, None);
        core.drag((1500.0, 300.0), screen);
        assert!(core.dragging());
        core.drag_monitor(r"\\.\DISPLAY2");
        assert_eq!(core.cfg.monitor.as_deref(), Some(r"\\.\DISPLAY2"));
        // And back again.
        core.drag_monitor(r"\\.\DISPLAY1");
        assert_eq!(core.cfg.monitor.as_deref(), Some(r"\\.\DISPLAY1"));
        core.release();
        assert_eq!(core.cfg.monitor.as_deref(), Some(r"\\.\DISPLAY1"));
    }

    #[test]
    fn the_pill_grows_into_the_panel_and_back() {
        let mut core = pill_core(3);
        core.cfg.critters = true;
        let pill = core.desired_size();
        core.set_expanded(true);
        let panel = core.panel_size(&core.lineup());
        // On its way the window has room for both, and nothing in it can be clicked.
        assert_eq!(core.desired_size(), (pill.0.max(panel.0), pill.1.max(panel.1)));
        assert!(core.morph.is_some() && core.hit(5.0, 5.0).is_none());
        let (w, h) = core.desired_size();
        assert!(core.render(w, h, 1.0).is_some());
        // Half way it turns back, from where it got to.
        core.morph = Some(Morph { at: Instant::now(), from: 0.5 });
        core.set_expanded(false);
        let back = core.openness().unwrap_or_default();
        assert!(back > 0.4 && back < 0.51, "{back}");
        // Once there, the window fits the pill again.
        core.morph = Some(Morph { at: Instant::now() - Duration::from_secs(1), from: 1.0 });
        core.tick();
        assert!(core.morph.is_none());
        assert_eq!(core.desired_size(), pill);
    }

    #[test]
    fn the_outline_runs_from_the_pill_to_the_panel_in_the_corner() {
        let pill = Rect { x: 200.0, y: 0.0, w: 100.0, h: 34.0 };
        let panel = Rect { x: 0.0, y: 0.0, w: 300.0, h: 200.0 };
        let at = |e| Between { pill, round: 11.0, panel, e }.outline();
        assert_eq!(at(0.0), (pill, 11.0));
        assert_eq!(at(1.0), (panel, PANEL_R));
        let (mid, _) = at(0.5);
        // Anchored top right: the right edge stays put.
        assert_eq!((mid.x + mid.w, mid.y), (300.0, 0.0));
        assert!(mid.contains(250.0, 20.0) && !mid.contains(10.0, 150.0));
    }

    #[test]
    fn a_pointer_beside_a_shrinking_panel_does_not_open_it_again() {
        let mut core = pill_core(2);
        core.set_expanded(true);
        core.morph = None;
        core.set_expanded(false);
        // Most of the way back to the pill.
        core.morph = Some(Morph { at: Instant::now(), from: 0.1 });
        let (w, h) = core.desired_size();
        // Where the panel was, now the empty end of the window.
        core.pointer_enter(5.0, h as f64 - 5.0);
        core.hover_since = Some(Instant::now() - Duration::from_secs(1));
        core.tick();
        assert!(!core.expanded, "{w}x{h}");
    }

    #[test]
    fn dragging_the_panel_shuts_it_and_holds_the_pill_by_its_middle() {
        let screen = (1920.0, 1080.0);
        let mut core = pill_core(2);
        core.expanded = true;
        core.pointer_enter(200.0, 120.0);
        core.press(Button::Left, Some((1500.0, 300.0)));
        // Holding still does not open or close anything.
        core.tick();
        assert!(core.expanded);
        core.drag((1000.0, 300.0), screen);
        assert!(!core.expanded);
        let (w, h) = core.desired_size();
        let at = crate::config::origin(core.cfg.corner, core.cfg.gaps(), (w as f64, h as f64), screen);
        assert_eq!(core.cfg.corner, Corner::TopRight);
        assert!((at.0 + w as f64 / 2.0 - 1000.0).abs() <= 0.5 && (at.1 + h as f64 / 2.0 - 300.0).abs() <= 0.5);
        core.release();
        // The pill does not pop open under the pointer right after the drop.
        core.tick();
        assert!(!core.expanded);
    }

    /// `pill_core` with critters, its sessions asking since `ago` millis, None for one at work.
    fn asking(ago: &[Option<u64>]) -> Core {
        let mut core = pill_core(ago.len());
        core.cfg.critters = true;
        for (i, ago) in ago.iter().enumerate() {
            let s = core.state.sessions.get_mut(&format!("s{i}")).unwrap();
            if let Some(ago) = ago {
                (s.status, s.since) = (Status::NeedsInput, s.since - ago);
            }
        }
        core
    }

    #[test]
    fn jump_goes_where_the_label_says() {
        let mut core = asking(&[None, Some(5_000), Some(90_000)]);
        assert_eq!(core.urgent_label(&core.view()).as_deref(), Some("p2"));
        assert_eq!(core.next_call().as_deref(), Some("s2"));
        // Both follow on to the next.
        assert!(core.answer_call().is_some());
        assert_eq!(core.urgent_label(&core.view()).as_deref(), Some("p1"));
        assert_eq!(core.next_call().as_deref(), Some("s1"));
        // A failure comes before questions, however long those wait.
        core.state.sessions.get_mut("s0").unwrap().status = Status::Error;
        assert_eq!(core.urgent_label(&core.view()).as_deref(), Some("p0"));
        assert_eq!(core.next_call().as_deref(), Some("s0"));
    }

    #[test]
    fn jump_takes_turns_among_those_already_looked_at() {
        let mut core = asking(&[Some(9_000), Some(5_000), None, Some(1_000)]);
        core.state.sessions.get_mut("s3").unwrap().status = Status::Done;
        let mut went = Vec::new();
        for _ in 0..6 {
            went.extend(core.next_call());
            core.answer_call();
        }
        // The finished one is done with once looked at; the questions still wait.
        assert_eq!(went, ["s0", "s1", "s3", "s0", "s1", "s0"]);
        let mut core = asking(&[None]);
        assert_eq!((core.next_call(), core.answer_call().is_none()), (None, true));
    }

    #[test]
    fn jump_leaves_one_stopped_by_the_limit_for_last() {
        let mut core = asking(&[Some(1_000), None]);
        let s = core.state.sessions.get_mut("s1").unwrap();
        (s.status, s.limited, s.since) = (Status::Error, true, s.since - 60_000);
        core.state.limits.hit = Some(Hit { until: ipc::now_ms() + 600_000, weekly: false, at: 0 });
        assert_eq!(core.next_call().as_deref(), Some("s0"));
    }

    /// A core with critters whose panel has opened under a pointer on the `i`th of `n` animals.
    fn opened_on(i: usize, n: usize) -> (Core, (f64, f64)) {
        let mut core = pill_core(n);
        core.cfg.critters = true;
        let st = core.style();
        let x = st.dots_at(&core.cast(), st.start)[i] as f64;
        let pill = core.desired_size();
        core.pointer_enter(x, 17.0);
        core.hover_since = Some(Instant::now() - Duration::from_secs(1));
        core.tick();
        assert!(core.expanded);
        // Where the pointer is in the window, which has grown: anchored at its top right.
        (core, (x + PANEL_W as f64 - pill.0 as f64, 17.0))
    }

    #[test]
    fn a_click_goes_to_the_animal_the_panel_opened_under() {
        for i in 0..4 {
            let (mut core, at) = opened_on(i, 4);
            let id = Some(format!("s{i}"));
            let hit = |core: &Core| core.hover.and_then(|(x, y)| hit_id(core, x, y));
            // Already while it opens, before and after the compositor tells where the pointer is now.
            assert_eq!(hit(&core), id);
            core.pointer_motion(at.0, at.1);
            assert_eq!(hit(&core), id);
            core.morph = None;
            assert_eq!(hit(&core), id);
            // A hand is not that steady.
            core.pointer_motion(at.0 - 2.0, at.1 + 2.0);
            assert_eq!(hit(&core), id);
            // Moved off, it is about the rows, and stays so on the way back.
            core.pointer_motion(at.0 - 30.0, at.1);
            assert_eq!(hit(&core), Some("s0".into()));
            core.pointer_motion(at.0, at.1);
            assert_eq!(hit(&core), Some("s0".into()));
        }
    }

    #[test]
    fn the_animal_aimed_at_is_forgotten_as_the_panel_shuts_or_it_leaves() {
        let (mut core, at) = opened_on(2, 3);
        core.pointer_motion(at.0, at.1);
        core.morph = None;
        core.state.sessions.remove("s2");
        assert_eq!(hit_id(&core, at.0, at.1), Some("s0".into()));
        let (mut core, _) = opened_on(1, 3);
        core.set_expanded(false);
        assert!(core.aim.is_none());
        // Opened by command, there is none.
        core.set_expanded(true);
        assert!(core.aim.is_none());
    }

    #[test]
    fn the_panel_fits_the_screen() {
        let mut core = pill_core(16);
        core.cfg.critters = true;
        for s in core.state.sessions.values_mut() {
            (s.title, s.branch) = (Some("Title".into()), Some("main".into()));
        }
        for (id, status, seen) in [("s3", Status::NeedsInput, true), ("s4", Status::Error, false), ("s5", Status::Done, true), ("s6", Status::Done, false)] {
            let s = core.state.sessions.get_mut(id).unwrap();
            (s.status, s.seen) = (status, seen);
        }
        core.expanded = true;
        let full = core.desired_size().1;
        // Plenty of room: every row is whole.
        core.set_screen_height(Some(4000.0));
        assert_eq!(core.desired_size().1, full);
        core.set_screen_height(Some(800.0));
        let h = core.desired_size().1;
        let margins = 2 * core.cfg.margin as u32;
        assert!(h < full && h + margins <= 800, "{h} of {full}");
        // Those that call keep all of theirs, and what is read goes before what is at work.
        let st = core.style();
        let folded = |id: &str| st.folded(&core.state.sessions[id]);
        assert!(!folded("s3") && !folded("s4") && !folded("s6") && folded("s5"));
        core.set_screen_height(Some(full as f32 + margins as f32 - 10.0));
        let st = core.style();
        let small: Vec<&str> = core.state.sessions.values().filter(|s| st.folded(s)).map(|s| s.id.as_str()).collect();
        assert_eq!(small, ["s5"]);
        // The bubble is not drawn on a folded row, so it is not there to click.
        core.cfg.messages = true;
        core.set_screen_height(Some(300.0));
        let st = core.style();
        let (x, y) = bubble_at(st.panel_w, PANEL_PAD, st.lead());
        assert!(st.folded(&core.state.sessions["s0"]));
        assert!(!matches!(core.hit(x as f64, y as f64), Some(Target::Message(_))));
        let (w, h) = core.desired_size();
        assert!(core.render(w, h, 1.0).is_some());
    }

    /// A burrow of these animals at work, `used` percent of the plan gone and `left` millis to go.
    fn burrow_core(animals: &[Animal], used: f32, left: u64) -> Core {
        let mut core = pill_core(animals.len());
        core.cfg.critters = true;
        for (i, &animal) in animals.iter().enumerate() {
            let s = core.state.sessions.get_mut(&format!("s{i}")).unwrap();
            s.critter = Some(Critter { repo: String::new(), species: animal.species(), accessory: Accessory::Plain, animal: Some(animal), alone: true });
            (s.started, s.since, s.activity) = (s.started - 60_000, s.since - 60_000, "Edit · a.rs".into());
        }
        core.state.limits.five_hour = Some(Window { used, resets_at: ipc::now_ms() + left });
        core.demo_pose(false, None, None, 0.4);
        core
    }

    fn shot(core: &mut Core, scale: f32) -> Pixmap {
        let (w, h) = core.desired_size();
        core.demo_pose(core.expanded, None, None, 0.4);
        core.render(w, h, scale).unwrap()
    }

    /// Pixels of about this color.
    fn count(pix: &Pixmap, c: Rgba) -> usize {
        let near = |a: u8, b: u8| a.abs_diff(b) < 8;
        pix.pixels().iter().filter(|p| near(p.red(), c.0) && near(p.green(), c.1) && near(p.blue(), c.2)).count()
    }

    const FOUR: [Animal; 4] = [Animal::Fox, Animal::Duck, Animal::Bear, Animal::Owl];

    #[test]
    fn the_sun_is_in_front_of_the_animals() {
        for layout in [Layout::Horizontal, Layout::Vertical] {
            for used in (5..=95).step_by(10) {
                let mut core = burrow_core(&FOUR, used as f32, 0);
                core.cfg.layout = layout;
                core.state.limits.five_hour = Some(Window { used: used as f32, resets_at: 0 });
                let pix = shot(&mut core, 4.0);
                let sun = if used > 80 { Rgba::hex(0xff9a5a) } else { Rgba::hex(0xffdf8a) };
                let disc = std::f32::consts::PI * (3.4f32 * 4.0).powi(2);
                let seen = count(&pix, sun) as f32 / disc;
                assert!(seen > 0.85, "{layout:?} {used}%: {seen}");
            }
        }
    }

    #[test]
    fn pace_compares_what_is_used_with_the_time_gone() {
        const MIN: u64 = 60_000;
        let lv = |used: f32, left_min: u64| LimitView { session: Some(used), resets_in: Some(left_min * MIN), ..LimitView::default() };
        // 166 of 300 minutes gone.
        assert!((lv(85.0, 134).pace().unwrap() - 166.0 / 300.0).abs() < 0.001);
        // 85% in 166 minutes leaves 29 for the rest.
        assert_eq!(lv(85.0, 134).runs_out_in().map(|ms| ms / MIN), Some(29));
        // It lasts, or only just does not.
        assert_eq!(lv(40.0, 134).runs_out_in(), None);
        assert_eq!(lv(56.0, 134).runs_out_in(), None);
        // Too early to tell, not known, used up, or past its end.
        assert_eq!((lv(9.0, 285).pace(), lv(9.0, 285).runs_out_in()), (None, None));
        assert_eq!(LimitView { session: Some(50.0), ..LimitView::default() }.pace(), None);
        assert_eq!(lv(100.0, 134).runs_out_in(), None);
        assert_eq!(LimitView { resets_in: Some(100 * MIN), ..LimitView::default() }.pace(), None);
        assert_eq!(lv(50.0, 400).pace(), None);
    }

    #[test]
    fn a_ring_marks_the_pace_in_the_sky() {
        let white = Rgba(255, 255, 255, 1.0);
        let ring = |core: &mut Core| count(&shot(core, 4.0), white);
        let mut core = burrow_core(&FOUR, 85.0, 134 * 60_000);
        // The badges have no white in them.
        assert!(ring(&mut core) > 150, "{}", ring(&mut core));
        core.state.limits.five_hour = Some(Window { used: 85.0, resets_at: 0 });
        assert_eq!(ring(&mut core), 0);
        // It steps aside for one that calls, as does the sun.
        let mut core = burrow_core(&FOUR, 85.0, 134 * 60_000);
        let s = core.state.sessions.get_mut("s1").unwrap();
        s.status = Status::NeedsInput;
        let with = shot(&mut core, 4.0);
        core.state.limits.five_hour = Some(Window { used: 85.0, resets_at: 0 });
        // But for what an arm waving at another moment covers.
        assert!(count(&with, white).abs_diff(count(&shot(&mut core, 4.0), white)) < 50);
    }

    #[test]
    fn the_rim_fills_as_tasks_get_done() {
        let mint = Palette::default().done;
        let rim = |done: usize, status: Status| {
            let mut core = burrow_core(&[Animal::Fox], 20.0, 0);
            let s = core.state.sessions.get_mut("s0").unwrap();
            let state = |i| if i < done { TaskState::Done } else { TaskState::Pending };
            s.tasks = (0..5).map(|i| Task { state: state(i), ..Task::default() }).collect();
            s.status = status;
            let pix = shot(&mut core, 4.0);
            let x = |k: usize| k % pix.width() as usize;
            let near = |p: &tiny_skia::PremultipliedColorU8| p.red().abs_diff(mint.0) < 8 && p.green().abs_diff(mint.1) < 8 && p.blue().abs_diff(mint.2) < 8;
            let lit: Vec<usize> = pix.pixels().iter().enumerate().filter(|(_, p)| near(p)).map(|(k, _)| x(k)).collect();
            (lit.len(), lit.into_iter().max().unwrap_or_default())
        };
        let steps = [0, 1, 3, 5].map(|d| rim(d, Status::Working));
        assert_eq!(steps[0].0, 0);
        // More of it each time, from left to right.
        assert!(steps.windows(2).all(|w| w[0].0 < w[1].0 && w[0].1 < w[1].1), "{steps:?}");
        assert!(rim(5, Status::Done).0 > 0);
        // A rim that calls keeps its color.
        assert_eq!((rim(3, Status::NeedsInput).0, rim(3, Status::Error).0), (0, 0));
    }

    #[test]
    fn the_badge_leaves_the_animal_to_be_seen() {
        let pal = Palette::default();
        let mut fonts = Fonts::load();
        let mut s = burrow_core(&[Animal::Fox], 20.0, 0).state.sessions.remove("s0").unwrap();
        let scene = Scene { art: Art::Burrow, ..Scene::default() };
        let (w, h, r) = (40.0f32, CRITTER_PILL_H, CRITTER_DOT / 2.0);
        let now = ipc::now_ms();
        let mut paint = |s: &Session, badge: bool| {
            let mut pix = Pixmap::new(w as u32 * 4, h as u32 * 4).unwrap();
            let mut p = Painter { pix: &mut pix, scale: 4.0, fonts: &mut fonts, pal };
            match badge {
                true => critters::draw(&mut p, w / 2.0, h / 2.0 + CRITTER_LOW, r, 0, s, pal.working, now, 0.4, &scene),
                false => burrow::draw(&mut p, w / 2.0, h / 2.0 + CRITTER_LOW, r, 0, s, now, 0.4, &scene),
            }
            pix
        };
        let ground = ((h / 2.0 + CRITTER_LOW + r * burrow::GROUND) * 4.0) as usize * w as usize * 4;
        let mut total = 0.0;
        for animal in Animal::ALL {
            s.critter.as_mut().unwrap().animal = Some(animal);
            s.critter.as_mut().unwrap().species = animal.species();
            let (bare, with) = (paint(&s, false), paint(&s, true));
            let body: Vec<usize> = (0..ground).filter(|&i| bare.pixels()[i].alpha() > 200).collect();
            let hidden = body.iter().filter(|&&i| bare.pixels()[i] != with.pixels()[i]).count() as f32 / body.len() as f32;
            assert!(bare.pixels() != with.pixels(), "{animal:?} has no badge");
            assert!(hidden < 0.18, "{animal:?} {hidden}");
            total += hidden;
        }
        let mean = total / Animal::ALL.len() as f32;
        assert!(mean < 0.07, "{mean}");
    }

    /// `burrow_core` of three foxes, those with these numbers editing the same checkout.
    fn editing(who: &[usize]) -> Core {
        let mut core = burrow_core(&[Animal::Fox; 3], 20.0, 0);
        for i in who {
            core.state.sessions.get_mut(&format!("s{i}")).unwrap().wrote = vec!["/src/app/.git".into()];
        }
        core
    }

    #[test]
    fn sessions_editing_the_same_checkout_know_of_each_other() {
        let shared = |core: &Core| core.cast().iter().map(|s| s.shares.clone()).collect::<Vec<_>>();
        let mut core = editing(&[0, 2]);
        core.state.sessions.get_mut("s2").unwrap().title = Some("Fix login".into());
        assert_eq!(shared(&core), [Some("Fix login".into()), None, Some("p0".into())]);
        // Both must be in the middle of a turn.
        for (status, yes) in [(Status::NeedsInput, true), (Status::Done, false), (Status::Idle, false), (Status::Error, false)] {
            core.state.sessions.get_mut("s2").unwrap().status = status;
            assert_eq!(shared(&core)[0].is_some(), yes, "{status:?}");
        }
        // Different worktrees are fine.
        let mut core = editing(&[0, 1]);
        core.state.sessions.get_mut("s1").unwrap().wrote = vec!["/src/app/.git/worktrees/a".into()];
        assert_eq!(shared(&core), [None, None, None]);
    }

    #[test]
    fn neighbours_in_the_same_checkout_share_a_hole() {
        // How much of the ground between the first two animals is dark.
        let pit = |core: &mut Core| {
            let pix = shot(core, 4.0);
            let x0 = (PAD + CRITTER_DOT + CRITTER_GAP / 2.0) * 4.0;
            let y = ((CRITTER_PILL_H / 2.0 + CRITTER_LOW + CRITTER_DOT / 2.0 * burrow::GROUND) * 4.0) as u32;
            let dark = |x: u32, y: u32| pix.pixel(x, y).is_some_and(|p| (p.red() as u32 + p.green() as u32 + p.blue() as u32) < 60);
            (0..100).filter(|k| dark(x0 as u32 - 5 + k % 10, y - 5 + k / 10)).count()
        };
        assert!(pit(&mut editing(&[])) < 10);
        assert!(pit(&mut editing(&[0, 1])) > 60, "{}", pit(&mut editing(&[0, 1])));
        // Not next to each other: holes of their own, with the rim to tell.
        assert!(pit(&mut editing(&[0, 2])) < 10);
        let rims = |who: &[usize]| count(&shot(&mut editing(who), 4.0), burrow::TOGETHER);
        assert_eq!(rims(&[]), 0);
        assert!(rims(&[0, 2]) > 100 && rims(&[0, 1, 2]) > rims(&[0, 1]));
        // Every other way of drawing it still works, all three in one hole too.
        for style in [Art::Burrow, Art::Tiles, Art::Classic] {
            for (layout, large, expanded) in [(Layout::Horizontal, Large::Both, false), (Layout::Vertical, Large::Off, false), (Layout::Horizontal, Large::Off, true)] {
                let mut core = editing(&[0, 1, 2]);
                (core.cfg.style, core.cfg.layout, core.cfg.large, core.expanded) = (style, layout, large, expanded);
                shot(&mut core, 2.0);
            }
        }
    }

    #[test]
    fn the_panel_says_who_else_edits_there() {
        let height = |who: &[usize]| {
            let mut core = editing(who);
            core.expanded = true;
            core.desired_size().1 as f32
        };
        // A line each, under rows that had none.
        assert!(height(&[0, 1]) - height(&[]) >= 2.0 * SUB_H - 8.0, "{} {}", height(&[0, 1]), height(&[]));
    }

    #[test]
    fn no_dragging_in_the_menu_bar() {
        let mut core = bar_core(2);
        // Past the dots, so the click it turns into hits nothing.
        core.pointer_enter(1000.0, 10.0);
        core.press(Button::Left, Some((100.0, 10.0)));
        assert!(!core.pressed());
    }

    #[test]
    fn bar_mode_keeps_window_for_the_panel_only() {
        let mut core = bar_core(2);
        assert_eq!(core.desired_size(), (1, 1));
        assert!(core.window_hidden());
        core.expanded = true;
        assert!(!core.window_hidden());
        assert_eq!(core.desired_size().0, PANEL_W as u32);
    }

    #[test]
    fn strip_caps_dots_and_hits_only_shown_ones() {
        let mut core = bar_core(STRIP_MAX + 2);
        let ids: Vec<String> = core.view().sessions.iter().map(|s| s.id.clone()).collect();
        assert_eq!(hit_id(&core, dot_x(0), 5.0).as_deref(), Some(ids[0].as_str()));
        assert_eq!(hit_id(&core, dot_x(STRIP_MAX - 1), 5.0).as_deref(), Some(ids[STRIP_MAX - 1].as_str()));
        assert_eq!(hit_id(&core, dot_x(STRIP_MAX), 5.0), None);
        // Ten sessions draw no wider than eight dots plus the "+2".
        let (w, h) = core.strip_size(22.0);
        assert_eq!(h, 22);
        let eight = STRIP_PAD * 2.0 + 8.0 * DOT + 7.0 * GAP;
        assert!((w as f32) > eight && (w as f32) < eight + 40.0, "{w}");
        assert!(core.render_strip(w, h, 2.0, true).is_some());
    }

    #[test]
    fn strip_hits_dots_while_the_panel_is_open() {
        let mut core = bar_core(3);
        core.expanded = true;
        let first = core.view().sessions[0].id.clone();
        // Over the strip the x position picks a dot, not a panel row.
        core.pointer_on_strip(true);
        assert_eq!(hit_id(&core, dot_x(0), 5.0), Some(first.clone()));
        assert_eq!(hit_id(&core, dot_x(1), 5.0).as_deref(), Some(core.view().sessions[1].id.as_str()));
        // Over the panel the y position picks the row.
        core.pointer_on_strip(false);
        assert_eq!(hit_id(&core, 5.0, (PANEL_PAD + 2.0) as f64), Some(first));
    }

    #[test]
    fn light_bar_swaps_only_default_colors() {
        let pal = Palette { done: Rgba::hex(0x123456), ..Palette::default() };
        let light = pal.on_light();
        assert_eq!(light.done, Rgba::hex(0x123456));
        assert_eq!(light.working, Palette::latte().working);
    }
}
