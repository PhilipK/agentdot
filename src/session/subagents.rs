//! The subagents a session spawned, tracked through their own hook events.

use super::{Busy, Session};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// A subagent the session spawned (Agent tool), tracked through its own hook events.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Subagent {
    pub id: String,
    /// e.g. "Explore" or "general-purpose".
    pub agent_type: String,
    /// The short task description the parent gave the Agent tool.
    pub description: Option<String>,
    /// Current tool, or the final answer once finished.
    pub activity: String,
    /// Unix millis of SubagentStart.
    pub started: u64,
    /// Unix millis of SubagentStop.
    pub finished: Option<u64>,
    /// The main agent goes on without waiting for it.
    pub background: bool,
    /// Unix millis it was last heard of.
    pub heard: u64,
}

impl Subagent {
    pub fn running(&self) -> bool {
        self.finished.is_none()
    }

    pub fn label(&self) -> &str {
        match &self.description {
            Some(d) => d,
            None if !self.agent_type.is_empty() => &self.agent_type,
            None => "agent",
        }
    }
}

/// An Agent tool call still waiting for its SubagentStart.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Spawn {
    pub tool_use_id: Option<String>,
    pub agent_type: String,
    pub description: Option<String>,
}

/// How long finished subagents stay listed.
pub const SUBAGENT_LINGER_MS: u64 = 20_000;

/// A background agent silent for this long at a new prompt is taken to be gone without a word,
/// rather than keep its session at work for good.
const BACKGROUND_SILENT_MS: u64 = 10 * 60_000;

/// Old state files stored a bare count here; start those out empty.
pub(super) fn subagents_compat<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Subagent>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).unwrap_or_default())
}

impl Session {
    pub fn running_subagents(&self) -> usize {
        self.subagents.iter().filter(|a| a.running()).count()
    }

    pub(super) fn running_subagent(&mut self, id: &str) -> Option<&mut Subagent> {
        self.subagents.iter_mut().find(|a| a.id == id && a.running())
    }

    pub(super) fn subagent_started(&mut self, id: &str, kind: &str, now: u64) {
        if let Some(a) = self.subagents.iter_mut().find(|a| a.id == id) {
            // Resumed, or a teammate picking up a new message.
            a.finished = None;
            a.started = now;
            a.heard = now;
            a.activity = "Starting".into();
        } else {
            // No id links the parent's Agent call to this start: take the oldest pending call of
            // the same type, or of any when the start does not say.
            let spawn = self
                .spawns
                .iter()
                .position(|sp| kind.is_empty() || sp.agent_type == kind)
                .map(|i| self.spawns.remove(i));
            let kind = match &spawn {
                Some(sp) if kind.is_empty() => sp.agent_type.clone(),
                _ => kind.to_string(),
            };
            self.subagents.push(Subagent {
                id: id.to_string(),
                agent_type: kind,
                description: spawn.and_then(|sp| sp.description),
                activity: "Starting".into(),
                started: now,
                finished: None,
                background: false,
                heard: now,
            });
        }
        self.refresh_background();
    }

    pub(super) fn subagent_stopped(&mut self, id: &str, answer: Option<&str>, now: u64) {
        if let Some(a) = self.running_subagent(id) {
            a.finished = Some(now);
            a.activity = answer.unwrap_or("Done").to_string();
        }
        self.refresh_background();
    }

    /// An Agent call came back. The launch (background) or the result (foreground) names the
    /// subagent: use it to fix a description guessed by type and order. One that still runs is in
    /// the background.
    pub(super) fn spawned(&mut self, tool_use_id: Option<&str>, subagent: Option<&str>, description: Option<&str>) {
        self.spawns.retain(|sp| tool_use_id.is_none() || sp.tool_use_id.as_deref() != tool_use_id);
        let Some(a) = subagent.and_then(|id| self.subagents.iter_mut().find(|a| a.id == id)) else { return };
        a.background |= a.running();
        if let Some(description) = description {
            a.description = Some(description.to_string());
        }
    }

    /// A subagent in the background has a question open.
    pub(super) fn asked_from_background(&self) -> bool {
        let background = |id: &str| self.subagents.iter().any(|a| a.id == id && a.background);
        self.asks.iter().any(|ask| ask.by.as_deref().is_some_and(background))
    }

    /// The main turn ended: whoever still runs does so in the background.
    pub(super) fn leave_background(&mut self) {
        self.subagents.iter_mut().filter(|a| a.running()).for_each(|a| a.background = true);
    }

    /// A new turn starts: only those in the background are still at it.
    pub(super) fn keep_background(&mut self, now: u64) {
        let silent = |a: &Subagent| now.saturating_sub(a.heard) >= BACKGROUND_SILENT_MS;
        self.subagents.retain(|a| a.running() && a.background && !silent(a));
        self.spawns.clear();
    }

    pub(super) fn clear_subagents(&mut self) {
        self.subagents.clear();
        self.spawns.clear();
    }

    pub(super) fn prune_subagents(&mut self, now: u64) -> bool {
        let before = self.subagents.len();
        self.subagents
            .retain(|a| a.finished.is_none_or(|f| now.saturating_sub(f) < SUBAGENT_LINGER_MS));
        before != self.subagents.len()
    }

    /// Keep the "N background agents" line in step with the count.
    fn refresh_background(&mut self) {
        if self.busy == Busy::Wait {
            match self.running_subagents() {
                0 => (self.activity, self.busy) = ("Thinking".into(), Busy::Think),
                n => self.activity = background_line(n),
            }
        }
    }
}

pub(super) fn background_line(n: usize) -> String {
    format!("{n} background agent{}", if n == 1 { "" } else { "s" })
}
