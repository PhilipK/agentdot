//! What is known about one session.

use super::hands::Hands;
use super::subagents::{self, Spawn, Subagent};
use super::tasks::Task;
use crate::cast::{Animal, Critter, Pet, seed};
use crate::transcript::Titles;
use serde::{Deserialize, Serialize};
use std::path::Path;

/// What a session is doing, ordered from least to most urgent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Status {
    /// Session open, nothing asked yet (or user interrupted).
    Idle,
    /// Claude is working on a turn.
    Working,
    /// Turn finished, ball is in the user's court.
    Done,
    /// Claude is blocked on the user: permission prompt or question.
    NeedsInput,
    /// Turn died on an API error.
    Error,
}

impl Status {
    /// True for states that should pull the user's eye.
    pub fn is_urgent(self) -> bool {
        matches!(self, Status::NeedsInput | Status::Error)
    }
}

/// What a working session is up to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Busy {
    /// Between tool calls, or starting a subagent.
    #[default]
    Think,
    /// Reading files.
    Read,
    /// Grep, glob and the like.
    Search,
    /// Editing or writing files.
    Write,
    /// A shell command.
    Run,
    /// Fetching or searching the web.
    Web,
    /// Updating the task list or the plan.
    Plan,
    /// The turn ended, only background agents are still at it.
    Wait,
    /// Any other tool: MCP servers, skills.
    Tool,
    /// Compacting its context.
    Compact,
    /// Gone quiet for a while.
    Quiet,
}

/// Which coding agent CLI a session runs in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Agent {
    #[default]
    Claude,
    Copilot,
}

/// Terminal location info captured by the hook, used to jump back to the session.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Origin {
    pub kitty_window_id: Option<String>,
    pub kitty_listen_on: Option<String>,
    /// Ancestor pids of the hook process, nearest first. One of them owns the terminal window.
    pub ancestors: Vec<u32>,
    /// The `claude` or `copilot` process; the session ends when it exits.
    #[serde(alias = "claude_pid")]
    pub agent_pid: Option<u32>,
    #[serde(default)]
    pub agent: Agent,
    /// Windows: console window of the hook process, a fallback focus target.
    #[serde(default)]
    pub console_window: Option<u64>,
    /// iTerm2's `ITERM_SESSION_ID` (`w0t1p0:<uuid>`), to select the right tab and split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iterm_session_id: Option<String>,
    /// tmux's `TMUX` (`<socket>,<server pid>,<session>`) when the session runs inside tmux.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmux: Option<String>,
    /// tmux's `TMUX_PANE` (`%3`), the pane the session runs in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmux_pane: Option<String>,
}

/// What a status shows as.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stood {
    pub status: Status,
    pub seen: bool,
    pub limited: bool,
}

/// How and when (millis) a session left the overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exit {
    pub at: u64,
    /// Only hidden by the user, the agent is still running.
    pub dismissed: bool,
    /// Takes the time to wave.
    pub waves: bool,
}

/// A tool call the auto mode classifier refused; Claude carries on without it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Denial {
    /// The call, e.g. "Bash · rm -rf build".
    pub what: String,
    /// The classifier's verdict, brackets dropped.
    pub reason: Option<String>,
    pub at: u64,
}

/// Denials kept per turn.
const DENIALS_MAX: usize = 20;

/// Context compaction in progress.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Compaction {
    /// `/compact` rather than automatic.
    pub manual: bool,
    /// Status, activity and seen flag to go back to, when compaction started outside a turn.
    pub before: Option<(Status, String, bool)>,
    /// It was stopped by the usage limit before that.
    pub limited: bool,
}

/// A question that waits for the user.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Ask {
    /// The subagent that asks, by id; none for the main agent.
    pub by: Option<String>,
    pub line: String,
}

/// What there is to hear of a session's last answer, see `crate::speech`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Speech {
    /// Being made into audio.
    Making,
    /// Made, and not listened to yet.
    Unheard,
    Playing,
    /// Listened to; it can be played again.
    Heard,
}

/// A status change worth alerting on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    /// Permission prompt or question.
    NeedsInput,
    Done,
    Failed,
}

/// Where a spoken reply (walkie talkie) to a session stands, for drawing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Walk {
    /// Its finished turn waits for one.
    CanReply,
    /// The user is talking to it.
    Listening,
    /// What was said is being written down.
    Writing,
    /// It did not get there.
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub cwd: String,
    pub title: Option<String>,
    pub status: Status,
    /// Short human line: current tool, question, or last answer. For reading only, `busy` says
    /// what a working session is up to.
    pub activity: String,
    #[serde(default)]
    pub busy: Busy,
    pub origin: Origin,
    pub transcript: Option<String>,
    /// Unix millis of session start, used for stable ordering.
    pub started: u64,
    /// Unix millis when `status` last changed.
    pub since: u64,
    /// Unix millis of the last hook event.
    pub last_event: u64,
    /// Subagents of the current turn and those still in the background from earlier ones, running
    /// or recently finished, in start order.
    #[serde(default, deserialize_with = "subagents::subagents_compat")]
    pub subagents: Vec<Subagent>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub spawns: Vec<Spawn>,
    /// User already looked at this Done/NeedsInput state.
    pub seen: bool,
    /// The failed turn was refused for usage; see `State::limits` for when it lifts.
    #[serde(default)]
    pub limited: bool,
    /// Turn failed on a rate limit but its reset time is not known yet (transcript lags).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub limit_pending: bool,
    /// The session's task list, kept across turns until every task is done.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<Task>,
    /// Tool calls auto mode refused this turn, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub denials: Vec<Denial>,
    /// Questions open by who asks them, latest last. Those nobody is known to have asked are not
    /// in here: anything that happens answers them.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub asks: Vec<Ask>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compacting: Option<Compaction>,
    /// Working, but nothing happened for a while (no hook event, no transcript write): unix
    /// millis of the last sign of life. Possibly stuck; see `State::check_quiet`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_since: Option<u64>,
    /// Its critter's mood and belly.
    #[serde(default)]
    pub pet: Pet,
    /// Its animal and accessory, once critters are on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critter: Option<Critter>,
    /// Folder the main agent last worked in (edited a file, or took its shell to a worktree), when
    /// it is in `cwd`'s repository: sessions often stay in the main checkout while working in a
    /// worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edits: Option<String>,
    /// Branch of the worktree it works in, kept when that is merged and cleaned up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    /// Checkouts it and its subagents edited files in this turn, by git directory.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wrote: Vec<String>,
    /// Branch it works on, filled in for the panel while that shows branches.
    #[serde(skip)]
    pub branch: Option<String>,
    /// On the copy that is drawn: what another session editing the same checkout is called.
    #[serde(skip)]
    pub shares: Option<String>,
    /// Set on the copy that plays its goodbye once it left the overlay.
    #[serde(skip)]
    pub left: Option<Exit>,
    /// How it stood before `status` last changed, when known.
    #[serde(skip)]
    pub was: Option<Stood>,
    /// What it is seen to be at, see `Session::seen_at`.
    #[serde(skip)]
    pub hands: Hands,
    /// On the copy that is drawn: what there is to hear of its last answer.
    #[serde(skip)]
    pub speech: Option<Speech>,
    /// On the copy that is drawn: where a spoken reply to it stands.
    #[serde(skip)]
    pub walkie: Option<Walk>,
    /// Where `title` comes from, see `State::check_titles`.
    #[serde(skip)]
    pub titles: Titles,
}

impl Session {
    /// A session first heard of at `now`, unix millis.
    pub fn new(id: impl Into<String>, cwd: impl Into<String>, now: u64) -> Session {
        Session {
            id: id.into(),
            cwd: cwd.into(),
            title: None,
            status: Status::Idle,
            activity: "Ready".into(),
            busy: Busy::default(),
            origin: Origin::default(),
            transcript: None,
            started: now,
            since: now,
            last_event: now,
            subagents: Vec::new(),
            spawns: Vec::new(),
            seen: false,
            limited: false,
            limit_pending: false,
            tasks: Vec::new(),
            denials: Vec::new(),
            asks: Vec::new(),
            compacting: None,
            quiet_since: None,
            pet: Pet::default(),
            critter: None,
            edits: None,
            feature: None,
            wrote: Vec::new(),
            branch: None,
            shares: None,
            left: None,
            was: None,
            hands: Hands::default(),
            speech: None,
            walkie: None,
            titles: Titles::default(),
        }
    }

    pub fn project(&self) -> String {
        Path::new(&self.cwd).file_name().map(|s| s.to_string_lossy().into_owned()).unwrap_or_else(|| self.cwd.clone())
    }

    /// The user opened this session. Once its turn is over, its denials have been looked at too.
    pub fn mark_seen(&mut self) {
        self.seen = true;
        if self.status != Status::Working {
            self.denials.clear();
        }
    }

    /// What it is up to while working, whatever its last event said.
    pub fn busy(&self) -> Busy {
        if self.compacting.is_some() {
            Busy::Compact
        } else if self.quiet_since.is_some() {
            Busy::Quiet
        } else if self.busy == Busy::Wait && !self.awaiting_background() {
            Busy::Think
        } else {
            self.busy
        }
    }

    /// What it is seen to be at while working, and how far up that is in its hands, 0 to 1.
    pub fn seen_at(&self, now: u64) -> (Busy, f32) {
        self.hands.seen(self.busy(), now)
    }

    pub fn stands(&self) -> Stood {
        Stood { status: self.status, seen: self.seen, limited: self.limited }
    }

    /// The main turn ended and only background agents are left working.
    pub fn awaiting_background(&self) -> bool {
        self.status == Status::Working && self.running_subagents() > 0 && self.busy == Busy::Wait
    }

    /// Its animal, or one to stand in until it has one.
    pub(crate) fn animal(&self) -> Animal {
        match &self.critter {
            Some(c) => c.animal,
            None => Animal::ALL[(seed(&self.id) % Animal::ALL.len() as u64) as usize],
        }
    }

    /// Take on a status and what there is to say about it.
    pub(super) fn enter(&mut self, status: Status, activity: impl Into<String>, busy: Busy, now: u64) {
        if self.status != status {
            self.was = Some(self.stands());
            self.since = now;
            self.seen = false;
        }
        self.status = status;
        self.activity = activity.into();
        self.busy = busy;
        self.limited = false;
        self.limit_pending = false;
        self.compacting = None;
        if status != Status::NeedsInput {
            self.asks.clear();
        }
    }

    /// An agent asks the user something: `by` a subagent, the main agent if none.
    pub(super) fn ask(&mut self, by: Option<&str>, line: String, now: u64) {
        let known = self.asks.iter().any(|a| a.by.as_deref() == by && a.line == line);
        self.asks.retain(|a| a.by.as_deref() != by);
        self.asks.push(Ask { by: by.map(str::to_string), line: line.clone() });
        if self.status == Status::NeedsInput && !known {
            // Having looked at the one before says nothing about this one.
            self.since = now;
            self.seen = false;
        }
        self.enter(Status::NeedsInput, line, Busy::Think, now);
    }

    /// The agent `by` went on, so what it asked is answered. Returns whether another still asks.
    pub(super) fn still_asked(&mut self, by: Option<&str>) -> bool {
        self.asks.retain(|a| a.by.as_deref() != by);
        let open = self.asks.last().filter(|_| self.status == Status::NeedsInput);
        if let Some(ask) = open {
            self.activity = ask.line.clone();
        }
        open.is_some()
    }

    /// Working, on nothing in particular.
    pub(super) fn think(&mut self, now: u64) {
        self.enter(Status::Working, "Thinking", Busy::Think, now);
    }

    /// Stopped by the usage limit rather than by a failure.
    pub(super) fn hit_limit(&mut self) {
        self.limited = true;
        self.limit_pending = false;
        self.activity = "Usage limit reached".into();
    }

    pub(super) fn deny(&mut self, denial: Denial) {
        self.denials.push(denial);
        if self.denials.len() > DENIALS_MAX {
            self.denials.remove(0);
        }
    }

    pub(super) fn start_compaction(&mut self, manual: bool, now: u64) {
        let before = (self.status != Status::Working).then(|| (self.status, self.activity.clone(), self.seen));
        let limited = self.limited;
        let what = if manual { "Compacting context" } else { "Compacting context · auto" };
        self.enter(Status::Working, what, Busy::Compact, now);
        self.compacting = Some(Compaction { manual, before, limited });
    }

    /// Leave compaction: back to how things were if it ran outside a turn.
    pub(super) fn finish_compaction(&mut self, now: u64) {
        let Some(c) = self.compacting.take() else { return };
        match c.before {
            Some((status, activity, seen)) => {
                if self.status != status {
                    self.was = Some(self.stands());
                    self.since = now;
                }
                self.status = status;
                self.activity = if c.manual { "Context compacted".into() } else { activity };
                self.seen = seen || c.manual;
                self.limited = c.limited;
            }
            None => (self.activity, self.busy) = ("Thinking".into(), Busy::Think),
        }
    }
}
