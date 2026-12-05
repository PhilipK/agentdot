//! Session model: turns events from coding agents into a status per session.

pub mod event;
mod hands;
mod model;
mod subagents;
mod tasks;
#[cfg(test)]
mod tests;
mod work;

pub use hands::Hands;
pub use model::{Agent, Alert, Ask, Busy, Compaction, Denial, Exit, Origin, Session, Speech, Status, Stood, Walk};
pub use subagents::{SUBAGENT_LINGER_MS, Spawn, Subagent};
pub use tasks::{Task, TaskChange, TaskState};

use crate::cast::{Bloom, Book, Moment, Pet};
use crate::clock::now_ms;
use crate::limits::{Hit, Limits};
use crate::text::one_line;
use crate::transcript;
use event::{Action, Asking, Event, Tool, ToolResult, What};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use subagents::background_line;

/// Give up on a compaction that never reported back (blocked by another hook) after this long.
const COMPACT_STALE_MS: u64 = 10 * 60_000;

/// PostCompact and SessionStart both report the same compaction; burp once.
const BURP_MS: u64 = 10_000;

/// How long to wait after an event for a transcript to have caught up with it.
const SETTLE_MS: u64 = 2500;

/// How long after a rate limit failure to keep looking for its reset time.
const LIMIT_CHECK_MS: u64 = 30_000;

#[derive(Default, Serialize, Deserialize)]
pub struct State {
    pub sessions: BTreeMap<String, Session>,
    /// Plan usage, shared by all sessions of the account.
    #[serde(default)]
    pub limits: Limits,
    /// Critters of earlier sessions, to give a resumed one its own back.
    #[serde(skip)]
    pub book: Book,
    /// Copilot CLI runs a subagent as a session of its own: those ids, by the session that spawned it.
    #[serde(skip)]
    pub children: BTreeMap<String, String>,
}

impl State {
    /// Apply an event. Returns an alert when a session newly needs the user.
    pub fn apply(&mut self, mut event: Event) -> Option<Alert> {
        // Late word from a subagent whose session is over.
        if self.parent_of(&event).is_some_and(|parent| !self.sessions.contains_key(parent)) {
            return None;
        }
        if let Some(start) = self.adopt(&mut event) {
            self.apply(start);
        }
        if let What::Closed = event.what {
            self.sessions.remove(&event.session);
            return None;
        }
        self.greet(&event);
        let sess = self.sessions.get_mut(&event.session)?;
        let (before, since) = (sess.status, sess.since);
        // Going back to Done after compacting while idle is not news.
        let quietly = matches!(event.what, What::CompactionFinished { .. });
        let in_subagent = event.subagent.is_some();
        let answered = !in_subagent && before == Status::NeedsInput;
        let (finished, denied) =
            (matches!(event.what, What::Finished { .. }), matches!(event.what, What::Denied { .. }));
        let now = event.at;
        sess.take(event.what, event.subagent.as_deref(), event.cwd.as_deref(), &mut self.limits, now);
        if sess.status != before {
            sess.hands = Hands::default();
        }
        sess.hands.turn_to(sess.busy(), now);
        if quietly || (finished && in_subagent) {
            return None;
        }

        match sess.status {
            Status::Done if finished && before != Status::Done => {
                let all = sess.tasks_done();
                sess.pet.feel(if all { Moment::Treat } else { Moment::Meal }, now);
                self.book.garden.plant(if all { Bloom::Tasks } else { Bloom::Turn }, now);
            }
            _ if denied => sess.pet.feel(Moment::Denied, now),
            Status::Error if before != Status::Error && !sess.limited && !sess.limit_pending => {
                sess.pet.feel(Moment::Failed, now);
            }
            Status::Working if answered => sess.pet.feel(Moment::Answered(now.saturating_sub(since)), now),
            _ => {}
        }
        // Another question while one waits is news too.
        let another = sess.status == Status::NeedsInput && sess.since != since;
        Alert::of(sess.status).filter(|_| sess.status != before || another)
    }

    /// Copilot CLI gives a subagent a session of its own in the same process, so its events would
    /// bring a critter of its own that jumps to the same terminal. Make them events of a subagent
    /// of the session that started it, or with versions that do not say which that is, of the one
    /// mid turn in that process. Returns the start to apply first for a newly adopted one that did
    /// not open with one.
    fn adopt(&mut self, event: &mut Event) -> Option<Event> {
        let new = !self.children.contains_key(&event.session);
        let parent = match self.parent_of(event) {
            Some(parent) => parent.to_string(),
            None => {
                // Subagents do not open, other sessions in the process (`/new`) do.
                if matches!(event.what, What::Opened { .. }) {
                    return None;
                }
                let pid = event.origin.agent_pid.filter(|_| event.origin.agent == Agent::Copilot)?;
                if self.sessions.contains_key(&event.session) {
                    return None;
                }
                self.sessions
                    .values()
                    .filter(|s| s.origin.agent == Agent::Copilot && s.origin.agent_pid == Some(pid))
                    .filter(|s| matches!(s.status, Status::Working | Status::NeedsInput))
                    .max_by_key(|s| s.last_event)?
                    .id
                    .clone()
            }
        };
        if new {
            self.children.insert(event.session.clone(), parent.clone());
        }
        let child = std::mem::replace(&mut event.session, parent);
        event.subagent = Some(child.clone());
        event.parent = None;
        event.what = match std::mem::replace(&mut event.what, What::Other) {
            What::Opened { .. } => What::SubagentStarted { kind: String::new() },
            What::Finished { answer } => What::SubagentStopped { answer },
            What::Failed { error, .. } => What::SubagentStopped { answer: Some(format!("Failed · {error}")) },
            What::Closed => {
                self.children.remove(&child);
                What::SubagentStopped { answer: None }
            }
            // Its own prompt is the task the parent gave it, its own idle the end of it.
            What::Prompted(_) | What::AtPrompt => What::Other,
            what => what,
        };
        let starts = matches!(event.what, What::SubagentStarted { .. });
        (new && !starts).then(|| Event { what: What::SubagentStarted { kind: String::new() }, ..event.clone() })
    }

    /// The session a subagent's event belongs to, as far as that is known.
    fn parent_of<'a>(&'a self, event: &'a Event) -> Option<&'a str> {
        match &event.parent {
            // The parent may be a subagent too.
            Some(parent) => Some(self.shown_as(parent)),
            None => self.children.get(&event.session).map(String::as_str),
        }
    }

    /// The session that an event of `id` is shown as: its own, or that of the Copilot CLI session
    /// it is a subagent of.
    pub fn shown_as<'a>(&'a self, id: &'a str) -> &'a str {
        self.children.get(id).map_or(id, String::as_str)
    }

    /// Make sure the session an event is about is known, and note what every event says about it.
    fn greet(&mut self, event: &Event) {
        let now = event.at;
        // A new job (startup, /clear) gets a new critter; a resumed one its own back.
        let new_job = matches!(event.what, What::Opened { fresh: true });
        let main = event.subagent.is_none();
        let book = &self.book;
        let sess = self.sessions.entry(event.session.clone()).or_insert_with(|| {
            let kept = if new_job { None } else { book.get(&event.session) };
            Session {
                origin: event.origin.clone(),
                pet: kept.map(|k| k.pet).unwrap_or_default(),
                ..Session::new(&event.session, event.cwd.as_deref().unwrap_or("?"), now)
            }
        });
        if new_job {
            sess.pet = Pet::default();
            sess.forget_work();
        }
        sess.last_event = now;
        sess.quiet_since = None;
        sess.prune_subagents(now);
        // Subagents may report a different cwd (worktrees), keep the main one.
        if let Some(cwd) = event.cwd.as_deref().filter(|_| main) {
            sess.move_to(cwd);
        }
        if let Some(path) = event.transcript.as_ref().filter(|_| main) {
            sess.transcript = Some(path.clone());
        }
        if let Some(title) = event.title.as_ref().filter(|_| main) {
            sess.titles.custom = Some(title.clone());
            sess.title = Some(title.clone());
        }
        if event.origin.agent_pid.is_some() {
            sess.origin = event.origin.clone();
        }
    }

    /// Note how much of its context window a session uses. Returns true when that changed.
    pub fn set_context(&mut self, id: &str, used: u8) -> bool {
        let Some(sess) = self.sessions.get_mut(id) else { return false };
        let changed = sess.pet.context != Some(used);
        sess.pet.context = Some(used);
        changed
    }

    /// Sessions in display order: oldest first, so dots keep their place.
    pub fn ordered(&self) -> Vec<&Session> {
        let mut v: Vec<&Session> = self.sessions.values().collect();
        v.sort_by_key(|s| (s.started, s.id.clone()));
        v
    }

    /// Drop sessions whose agent process is gone, and finished subagents past their linger.
    pub fn reap(&mut self) -> bool {
        let before = self.sessions.len();
        self.sessions.retain(|_, s| match s.origin.agent_pid {
            Some(pid) => crate::proc::alive(pid),
            None => true,
        });
        let sessions = &self.sessions;
        self.children.retain(|_, parent| sessions.contains_key(parent));
        self.limits.reported.retain(|id, _| sessions.contains_key(id));
        let pruned = self.prune_subagents(now_ms());
        before != self.sessions.len() || pruned
    }

    pub fn prune_subagents(&mut self, now: u64) -> bool {
        self.sessions.values_mut().fold(false, |acc, s| s.prune_subagents(now) | acc)
    }

    /// Retry finding the reset time of a rate limit failure the transcript did not show yet.
    pub fn check_limits(&mut self, now: u64) -> bool {
        let mut changed = false;
        for sess in self.sessions.values_mut() {
            if !sess.limit_pending {
                continue;
            }
            if sess.status != Status::Error || now.saturating_sub(sess.since) > LIMIT_CHECK_MS {
                sess.limit_pending = false;
                continue;
            }
            if let Some(hit) = self.limits.hit_from_failure(sess.transcript.as_deref(), "", now) {
                self.limits.hit = Some(Hit { at: sess.since, ..hit });
                sess.hit_limit();
                changed = true;
            }
        }
        changed
    }

    /// Detect turns the user interrupted (no hook fires for that) by peeking at the transcript.
    pub fn check_interrupts(&mut self, now: u64) -> bool {
        let mut changed = false;
        for sess in self.sessions.values_mut() {
            let interruptible = match sess.status {
                Status::Working => true,
                // Esc at a prompt of the turn; one in the background is not part of that.
                Status::NeedsInput => !sess.asked_from_background(),
                _ => false,
            };
            if !interruptible || now.saturating_sub(sess.last_event) < SETTLE_MS {
                continue;
            }
            if sess.compacting.is_some() && now.saturating_sub(sess.last_event) > COMPACT_STALE_MS {
                sess.finish_compaction(now);
                changed = true;
                continue;
            }
            let Some(path) = &sess.transcript else { continue };
            if transcript::ends_interrupted(path) {
                sess.was = Some(sess.stands());
                sess.status = Status::Idle;
                sess.activity = "Interrupted".into();
                sess.since = now;
                sess.compacting = None;
                sess.asks.clear();
                sess.clear_subagents();
                changed = true;
            }
        }
        changed
    }

    /// Detect turns of Copilot CLI that an error ended (its hooks call that recoverable) by peeking
    /// at the transcript. Returns the sessions.
    pub fn check_failures(&mut self, now: u64) -> Vec<String> {
        let mut failed = Vec::new();
        for sess in self.sessions.values_mut() {
            let background = sess.subagents.iter().any(|a| a.running() && a.background);
            let may = sess.origin.agent == Agent::Copilot && sess.status == Status::Working && !background;
            if !may || now.saturating_sub(sess.last_event) < SETTLE_MS {
                continue;
            }
            let Some(error) = sess.transcript.as_deref().and_then(transcript::copilot_error) else { continue };
            sess.clear_subagents();
            sess.enter(Status::Error, format!("Failed · {}", one_line(&error, 70)), Busy::Think, now);
            sess.pet.feel(Moment::Failed, now);
            failed.push(sess.id.clone());
        }
        failed
    }

    /// Mark working sessions that showed no sign of life (hook event or transcript write) for
    /// `after` ms as quiet, and clear the mark once they move again. `after` 0 turns it off.
    pub fn check_quiet(&mut self, now: u64, after: u64) -> bool {
        let mut changed = false;
        for sess in self.sessions.values_mut() {
            let quiet = if after == 0 || sess.status != Status::Working {
                None
            } else {
                let wrote = sess.transcript.as_deref().and_then(transcript::modified_ms).unwrap_or(0);
                let last = sess.last_event.max(wrote);
                (now.saturating_sub(last) >= after).then_some(last)
            };
            if quiet != sess.quiet_since {
                sess.quiet_since = quiet;
                changed = true;
            }
        }
        changed
    }

    /// Pick up session titles from the transcripts; hooks rarely carry them.
    pub fn check_titles(&mut self) -> bool {
        let mut changed = false;
        for sess in self.sessions.values_mut() {
            let Some(path) = &sess.transcript else { continue };
            if sess.titles.read(path).is_none() {
                continue;
            }
            let found = sess.titles.current();
            if found.is_some() && sess.title.as_ref() != found {
                sess.title = found.cloned();
                changed = true;
            }
        }
        changed
    }
}

impl Session {
    /// Take in what happened, in the main agent or in `subagent`, which is in `cwd`.
    fn take(&mut self, what: What, subagent: Option<&str>, cwd: Option<&str>, limits: &mut Limits, now: u64) {
        let main = subagent.is_none();
        if let Some(a) = subagent.and_then(|id| self.running_subagent(id)) {
            a.heard = now;
        }
        match what {
            What::Opened { .. } => {
                self.clear_subagents();
                self.tasks.clear();
                self.denials.clear();
                self.wrote.clear();
                self.enter(Status::Idle, "Ready", Busy::Think, now);
            }
            What::Prompted(prompt) => {
                self.keep_background(now);
                self.denials.clear();
                self.wrote.clear();
                if self.tasks_done() {
                    self.tasks.clear();
                }
                self.enter(Status::Working, format!("Thinking · {prompt}"), Busy::Think, now);
            }
            What::ToolStarted(tool) => self.tool_started(tool, subagent, limits, now),
            What::ToolFinished(tool, result) => self.tool_finished(&tool, &result, subagent, cwd, now),
            What::Asked { how: Asking::Again, .. } if self.status == Status::NeedsInput => {}
            What::Asked { line, how: Asking::Itself } => self.ask(subagent, line, now),
            What::Asked { line, .. } => self.enter(Status::NeedsInput, line, Busy::Think, now),
            // Auto mode refused a call; Claude goes on without it, so the status stays.
            What::Denied { what, reason } => self.deny(Denial { what, reason, at: now }),
            What::CompactionStarted { manual } if main => self.start_compaction(manual, now),
            What::CompactionFinished { restarted } if main => {
                // PostCompact may come first, or not at all.
                if !restarted || now.saturating_sub(self.pet.burped) > BURP_MS {
                    self.pet.burp(now);
                }
                self.finish_compaction(now);
            }
            What::TaskCreated { id, subject } => self.upsert_task(id.as_deref(), subject.as_deref(), None),
            What::TaskCompleted { id, subject } => {
                if let Some(task) = self.task_mut(id.as_deref(), subject.as_deref()) {
                    task.state = TaskState::Done;
                }
            }
            // Fixes up a missed end of the turn (interrupts).
            What::AtPrompt if self.status == Status::Working && self.running_subagents() == 0 => {
                self.enter(Status::Done, "Waiting for you", Busy::Think, now);
            }
            What::SubagentStarted { kind } => {
                if let Some(id) = subagent.filter(|id| !id.is_empty()) {
                    self.subagent_started(id, &kind, now);
                }
            }
            What::SubagentStopped { answer } => self.subagent_ended(subagent, answer.as_deref(), now),
            // The main agent hears of it and carries on.
            What::Failed { error, .. } if !main => {
                self.subagent_ended(subagent, Some(&format!("Failed · {error}")), now);
            }
            What::Finished { answer } if main => {
                self.clear_limit(limits, now);
                self.leave_background();
                match self.running_subagents() {
                    // One in the background still asks.
                    1.. if self.still_asked(None) => {}
                    0 => self.enter(Status::Done, answer.unwrap_or_else(|| "Done".into()), Busy::Think, now),
                    n => self.enter(Status::Working, background_line(n), Busy::Wait, now),
                }
            }
            What::Failed { error, limit } => {
                self.enter(Status::Error, format!("Failed · {error}"), Busy::Think, now);
                if let Some(message) = limit {
                    match limits.hit_from_failure(self.transcript.as_deref(), &message, now) {
                        Some(hit) => {
                            limits.hit = Some(hit);
                            self.hit_limit();
                        }
                        None => self.limit_pending = true,
                    }
                }
            }
            What::CompactionStarted { .. }
            | What::CompactionFinished { .. }
            | What::AtPrompt
            | What::Finished { .. }
            | What::Closed
            | What::Other => {}
        }
    }

    fn subagent_ended(&mut self, subagent: Option<&str>, answer: Option<&str>, now: u64) {
        let Some(id) = subagent.filter(|id| !id.is_empty()) else { return };
        self.subagent_stopped(id, answer, now);
        let asked = self.asks.iter().any(|a| a.by.as_deref() == Some(id));
        if asked && !self.still_asked(Some(id)) {
            self.think(now);
        }
    }

    /// Something from `at` is from before the session got to where it is: hooks run side by side,
    /// and one may overtake another.
    fn is_late(&self, at: u64) -> bool {
        self.status != Status::Working && at < self.since
    }

    /// A request of this session went through. Only Claude's say anything about its limits.
    fn clear_limit(&self, limits: &mut Limits, now: u64) {
        if self.origin.agent == Agent::Claude {
            limits.clear_if_older(now);
        }
    }

    fn tool_started(&mut self, tool: Tool, subagent: Option<&str>, limits: &mut Limits, now: u64) {
        if let Some(a) = subagent.and_then(|id| self.running_subagent(id)) {
            a.activity = tool.line.clone();
        }
        if let Action::Spawn { kind, description } = tool.action {
            self.spawns.push(Spawn { tool_use_id: tool.use_id, agent_type: kind, description });
        }
        if subagent.is_none() {
            self.clear_limit(limits, now);
        }
        if self.is_late(now) || self.still_asked(subagent) {
            return;
        }
        if subagent.is_none() {
            self.enter(Status::Working, tool.line, tool.busy, now);
        } else if self.status != Status::Working {
            // Subagent rows show their own tools; only wake the main row.
            self.enter(Status::Working, format!("Agent: {}", tool.line), tool.busy, now);
        }
    }

    fn tool_finished(&mut self, tool: &Tool, result: &ToolResult, subagent: Option<&str>, cwd: Option<&str>, now: u64) {
        if !result.failed {
            match &tool.action {
                Action::CreateTask { subject, active_form } => {
                    let subject = subject.as_ref().or(result.task_subject.as_ref());
                    self.upsert_task(result.task_id.as_deref(), subject.map(String::as_str), active_form.as_deref());
                }
                Action::ChangeTask(change) => self.change_task(change),
                // A subagent has a list of its own.
                Action::SetTasks(tasks) if subagent.is_none() => self.tasks = tasks.clone(),
                _ => {}
            }
            self.track_writes(&tool.action, cwd);
        }
        // A failed edit changed nothing, a failed command still says where.
        if subagent.is_none() && (!result.failed || matches!(tool.action, Action::Shell(_))) {
            self.track_work(&tool.action);
        }
        if let Action::Spawn { description, .. } = &tool.action {
            self.spawned(tool.use_id.as_deref(), result.subagent.as_deref(), description.as_deref());
        }
        if self.status != Status::Working && !self.is_late(now) && !self.still_asked(subagent) {
            // A permission prompt was answered.
            self.think(now);
        }
    }
}
