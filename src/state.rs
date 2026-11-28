//! Session model: turns Claude Code and Copilot CLI hook events into a per session status.
//! Copilot CLI gets hooks registered under Claude style names, which makes it send Claude
//! style snake_case payloads, so both share one code path.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

use crate::limits::{Hit, Limits};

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

/// Which coding agent CLI a session runs in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Agent {
    #[default]
    Claude,
    Copilot,
}

impl Agent {
    /// The agent a process of this name is, if any.
    pub fn from_process(name: &str) -> Option<Agent> {
        if crate::proc::is_named(name, "claude") {
            Some(Agent::Claude)
        } else if crate::proc::is_named(name, "copilot") {
            Some(Agent::Copilot)
        } else {
            None
        }
    }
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
}

/// One message from `glance hook` to the daemon.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HookMsg {
    pub origin: Origin,
    pub payload: Value,
    /// Unix millis when the hook fired.
    pub ts: u64,
}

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

/// Old state files stored a bare count here; start those out empty.
fn subagents_compat<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Vec<Subagent>, D::Error> {
    Ok(serde_json::from_value(Value::deserialize(d)?).unwrap_or_default())
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub id: String,
    pub cwd: String,
    pub title: Option<String>,
    pub status: Status,
    /// Short human line: current tool, question, or last answer.
    pub activity: String,
    pub origin: Origin,
    pub transcript: Option<String>,
    /// Unix millis of session start, used for stable ordering.
    pub started: u64,
    /// Unix millis when `status` last changed.
    pub since: u64,
    /// Unix millis of the last hook event.
    pub last_event: u64,
    /// Subagents of the current turn, running or recently finished, in start order.
    #[serde(default, deserialize_with = "subagents_compat")]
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
}

impl Session {
    pub fn project(&self) -> String {
        Path::new(&self.cwd)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.cwd.clone())
    }

    pub fn running_subagents(&self) -> usize {
        self.subagents.iter().filter(|a| a.running()).count()
    }

    /// The main turn ended and only background agents are left working.
    pub fn awaiting_background(&self) -> bool {
        self.status == Status::Working && self.running_subagents() > 0 && is_background_line(&self.activity)
    }

    fn clear_subagents(&mut self) {
        self.subagents.clear();
        self.spawns.clear();
    }

    fn prune_subagents(&mut self, now: u64) -> bool {
        let before = self.subagents.len();
        self.subagents
            .retain(|a| a.finished.is_none_or(|f| now.saturating_sub(f) < SUBAGENT_LINGER_MS));
        before != self.subagents.len()
    }

    /// Keep the "N background agents" line in step with the count.
    fn refresh_background(&mut self) {
        if is_background_line(&self.activity) {
            let n = self.running_subagents();
            self.activity = if n > 0 { background_line(n) } else { "Thinking".into() };
        }
    }
}

fn background_line(n: usize) -> String {
    format!("{n} background agent{}", if n == 1 { "" } else { "s" })
}

fn is_background_line(s: &str) -> bool {
    s.ends_with(" background agent") || s.ends_with(" background agents")
}

/// Subagent id of an event. The docs show ids both bare and with an "agent-" prefix.
fn agent_id(p: &Value) -> Option<String> {
    s(p, "agent_id").map(|id| id.strip_prefix("agent-").unwrap_or(id).to_string())
}

fn is_agent_tool(p: &Value) -> bool {
    matches!(s(p, "tool_name"), Some("Agent" | "Task"))
}

/// A status change worth alerting on.
#[derive(Debug, PartialEq, Eq)]
pub enum Alert {
    NeedsInput,
    Done,
}

#[derive(Default, Serialize, Deserialize)]
pub struct State {
    pub sessions: BTreeMap<String, Session>,
    /// Plan usage, shared by all sessions of the account.
    #[serde(default)]
    pub limits: Limits,
}

/// How long after a rate limit failure to keep looking for its reset time.
const LIMIT_CHECK_MS: u64 = 30_000;

fn s<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// First non empty line, whitespace collapsed, capped in length.
pub fn one_line(text: &str, max: usize) -> String {
    let line = text
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("");
    let line: String = line.split_whitespace().collect::<Vec<_>>().join(" ");
    let line = line.trim_start_matches(['#', '*', '>', '-', ' ']).to_string();
    if line.chars().count() > max {
        let cut: String = line.chars().take(max.saturating_sub(1)).collect();
        format!("{cut}…")
    } else {
        line
    }
}

fn basename(p: &str) -> &str {
    Path::new(p)
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or(p)
}

/// Short description of a tool call, e.g. "Bash · cargo build".
pub fn describe_tool(payload: &Value) -> String {
    let name = s(payload, "tool_name").unwrap_or("tool");
    let input = payload.get("tool_input").cloned().unwrap_or(Value::Null);
    let detail = match name {
        "Bash" => s(&input, "description")
            .or_else(|| s(&input, "command"))
            .map(|d| one_line(d, 80)),
        "Read" | "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => s(&input, "file_path")
            .or_else(|| s(&input, "notebook_path"))
            .or_else(|| s(&input, "path"))
            .map(|p| basename(p).to_string()),
        "Grep" | "Glob" => s(&input, "pattern").map(|p| one_line(p, 60)),
        "WebFetch" => s(&input, "url").map(|u| {
            u.split("://")
                .nth(1)
                .unwrap_or(u)
                .split('/')
                .next()
                .unwrap_or(u)
                .to_string()
        }),
        "WebSearch" => s(&input, "query").map(|q| one_line(q, 60)),
        "Agent" | "Task" => s(&input, "description").map(|d| one_line(d, 60)),
        "Skill" => s(&input, "skill").map(str::to_string),
        _ => None,
    };
    let pretty = name
        .strip_prefix("mcp__")
        .map(|rest| rest.rsplit("__").next().unwrap_or(rest).replace('_', " "))
        .unwrap_or_else(|| name.to_string());
    match detail {
        Some(d) if !d.is_empty() => format!("{pretty} · {d}"),
        _ => pretty,
    }
}

impl State {
    /// Apply one hook event. Returns an alert when a session newly needs the user.
    pub fn apply(&mut self, msg: HookMsg) -> Option<Alert> {
        let p = &msg.payload;
        let event = s(p, "hook_event_name")?.to_string();
        let id = s(p, "session_id")?.to_string();
        let now = msg.ts;

        if event == "SessionEnd" {
            self.sessions.remove(&id);
            return None;
        }

        let sess = self.sessions.entry(id.clone()).or_insert_with(|| Session {
            id: id.clone(),
            cwd: s(p, "cwd").unwrap_or("?").to_string(),
            title: None,
            status: Status::Idle,
            activity: "Ready".into(),
            origin: msg.origin.clone(),
            transcript: None,
            started: now,
            since: now,
            last_event: now,
            subagents: Vec::new(),
            spawns: Vec::new(),
            seen: false,
            limited: false,
            limit_pending: false,
        });
        sess.last_event = now;
        sess.prune_subagents(now);
        if let Some(cwd) = s(p, "cwd") {
            // Subagents may report a different cwd (worktrees), keep the main one.
            if p.get("agent_id").is_none() {
                sess.cwd = cwd.to_string();
            }
        }
        if let Some(t) = s(p, "transcript_path") {
            if p.get("agent_id").is_none() {
                sess.transcript = Some(t.to_string());
            }
        }
        if let Some(t) = s(p, "session_title") {
            sess.title = Some(one_line(t, 60));
        }
        if msg.origin.agent_pid.is_some() {
            sess.origin = msg.origin.clone();
        }

        let in_subagent = p.get("agent_id").is_some();
        let prev = sess.status;
        let set = |sess: &mut Session, status: Status, activity: String| {
            if sess.status != status {
                sess.since = now;
                sess.seen = false;
            }
            sess.status = status;
            sess.activity = activity;
            sess.limited = false;
            sess.limit_pending = false;
        };

        match event.as_str() {
            "SessionStart" => {
                if s(p, "source") == Some("compact") {
                    // Compaction happens mid turn; keep the current state.
                } else {
                    sess.clear_subagents();
                    set(sess, Status::Idle, "Ready".into());
                }
            }
            "UserPromptSubmit" => {
                sess.clear_subagents();
                let prompt = s(p, "prompt").map(|t| one_line(t, 80)).unwrap_or_default();
                set(sess, Status::Working, format!("Thinking · {prompt}"));
            }
            "PreToolUse" => {
                let what = describe_tool(p);
                if let Some(aid) = agent_id(p) {
                    if let Some(a) = sess.subagents.iter_mut().find(|a| a.id == aid && a.running()) {
                        a.activity = what.clone();
                    }
                }
                if is_agent_tool(p) {
                    let input = &p["tool_input"];
                    sess.spawns.push(Spawn {
                        tool_use_id: s(p, "tool_use_id").map(str::to_string),
                        agent_type: s(input, "subagent_type")
                            .or_else(|| s(input, "agent_type"))
                            .unwrap_or("general-purpose")
                            .to_string(),
                        description: s(input, "description").map(|d| one_line(d, 60)),
                    });
                }
                if !in_subagent {
                    self.limits.clear_if_older(now);
                    set(sess, Status::Working, what);
                } else if sess.status != Status::Working {
                    // Subagent rows show their own tools; only wake the main row.
                    set(sess, Status::Working, format!("Agent: {what}"));
                }
            }
            "PostToolUse" | "PostToolUseFailure" => {
                if is_agent_tool(p) {
                    // The launch (background) or the result (foreground) names the agent; use
                    // it to fix a description guessed by type and order.
                    let tid = s(p, "tool_use_id");
                    sess.spawns.retain(|sp| tid.is_none() || sp.tool_use_id.as_deref() != tid);
                    let aid = p.pointer("/tool_response/agentId").and_then(Value::as_str);
                    let desc = s(&p["tool_input"], "description").map(|d| one_line(d, 60));
                    if let (Some(aid), Some(desc)) = (aid, desc) {
                        let aid = aid.strip_prefix("agent-").unwrap_or(aid);
                        if let Some(a) = sess.subagents.iter_mut().find(|a| a.id == aid) {
                            a.description = Some(desc);
                        }
                    }
                }
                if sess.status != Status::Working {
                    // A permission prompt was answered.
                    set(sess, Status::Working, "Thinking".into());
                }
            }
            "PermissionRequest" => {
                set(sess, Status::NeedsInput, format!("Allow? {}", describe_tool(p)));
            }
            "Notification" => match s(p, "notification_type").unwrap_or("") {
                "permission_prompt" => {
                    if sess.status != Status::NeedsInput {
                        let m = s(p, "message").map(|m| one_line(m, 80)).unwrap_or_default();
                        set(sess, Status::NeedsInput, m);
                    }
                }
                "elicitation_dialog" | "elicitation_url_dialog" | "agent_needs_input" => {
                    let m = s(p, "message")
                        .map(|m| one_line(m, 80))
                        .unwrap_or_else(|| "Has a question".into());
                    set(sess, Status::NeedsInput, m);
                }
                // Copilot CLI says agent_idle.
                "idle_prompt" | "agent_idle" => {
                    // Claude is waiting on the prompt. Fixes up missed Stop (interrupts).
                    if sess.status == Status::Working && sess.running_subagents() == 0 {
                        set(sess, Status::Done, "Waiting for you".into());
                    }
                }
                _ => {}
            },
            "SubagentStart" => {
                if let Some(aid) = agent_id(p) {
                    let agent_type = s(p, "agent_type").unwrap_or("").to_string();
                    if let Some(a) = sess.subagents.iter_mut().find(|a| a.id == aid) {
                        // Resumed, or a teammate picking up a new message.
                        a.finished = None;
                        a.started = now;
                        a.activity = "Starting".into();
                    } else {
                        // No id links the parent's Agent call to this start: take the oldest
                        // pending call of the same type.
                        let spawn = sess
                            .spawns
                            .iter()
                            .position(|sp| sp.agent_type == agent_type)
                            .map(|i| sess.spawns.remove(i));
                        sess.subagents.push(Subagent {
                            id: aid,
                            agent_type,
                            description: spawn.and_then(|sp| sp.description),
                            activity: "Starting".into(),
                            started: now,
                            finished: None,
                        });
                    }
                    sess.refresh_background();
                }
            }
            "SubagentStop" => {
                if let Some(aid) = agent_id(p) {
                    if let Some(a) = sess.subagents.iter_mut().find(|a| a.id == aid && a.running()) {
                        a.finished = Some(now);
                        a.activity = s(p, "last_assistant_message")
                            .map(|m| one_line(m, 90))
                            .unwrap_or_else(|| "Done".into());
                    }
                    sess.refresh_background();
                }
            }
            "Stop" => {
                if in_subagent {
                    return None;
                }
                self.limits.clear_if_older(now);
                let n = sess.running_subagents();
                if n > 0 {
                    set(sess, Status::Working, background_line(n));
                } else {
                    let last = s(p, "last_assistant_message")
                        .map(|m| one_line(m, 90))
                        .unwrap_or_else(|| "Done".into());
                    set(sess, Status::Done, last);
                }
            }
            "StopFailure" => {
                let err = s(p, "error").unwrap_or("error").replace('_', " ");
                set(sess, Status::Error, format!("Failed · {err}"));
                if s(p, "error") == Some("rate_limit") && !in_subagent {
                    let message = s(p, "last_assistant_message").or(s(p, "error_details")).unwrap_or("");
                    match self.limits.hit_from_failure(sess.transcript.as_deref(), message, now) {
                        Some(hit) => {
                            self.limits.hit = Some(hit);
                            sess.limited = true;
                            sess.activity = "Usage limit reached".into();
                        }
                        None => sess.limit_pending = true,
                    }
                }
            }
            "ErrorOccurred" => {
                // Copilot CLI: only errors it cannot retry past end the turn.
                if p.get("recoverable").and_then(Value::as_bool) == Some(false) && !in_subagent {
                    let err = p.pointer("/error/message").and_then(Value::as_str).unwrap_or("error");
                    set(sess, Status::Error, format!("Failed · {}", one_line(err, 70)));
                }
            }
            _ => {}
        }

        let now_status = sess.status;
        if now_status != prev {
            match now_status {
                Status::NeedsInput | Status::Error => return Some(Alert::NeedsInput),
                Status::Done => return Some(Alert::Done),
                _ => {}
            }
        }
        None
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
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_millis() as u64);
        let pruned = self.prune_subagents(now);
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
                sess.limited = true;
                sess.limit_pending = false;
                sess.activity = "Usage limit reached".into();
                changed = true;
            }
        }
        changed
    }

    /// Detect turns the user interrupted (no hook fires for that) by peeking at the transcript.
    pub fn check_interrupts(&mut self, now: u64) -> bool {
        let mut changed = false;
        for sess in self.sessions.values_mut() {
            if sess.status != Status::Working || now.saturating_sub(sess.last_event) < 2500 {
                continue;
            }
            let Some(path) = &sess.transcript else { continue };
            if transcript_ends_interrupted(path) {
                sess.status = Status::Idle;
                sess.activity = "Interrupted".into();
                sess.since = now;
                sess.clear_subagents();
                changed = true;
            }
        }
        changed
    }
}

/// True when the last user/assistant entry in the transcript is an interrupt marker.
fn transcript_ends_interrupted(path: &str) -> bool {
    use std::io::{Read, Seek, SeekFrom};
    let Ok(mut f) = std::fs::File::open(path) else { return false };
    let len = f.metadata().map(|m| m.len()).unwrap_or(0);
    let start = len.saturating_sub(64 * 1024);
    if f.seek(SeekFrom::Start(start)).is_err() {
        return false;
    }
    let mut buf = Vec::new();
    if f.read_to_end(&mut buf).is_err() {
        return false;
    }
    let text = String::from_utf8_lossy(&buf);
    for line in text.lines().rev() {
        let Ok(v) = serde_json::from_str::<Value>(line) else { continue };
        let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
        if kind != "user" && kind != "assistant" {
            continue;
        }
        let content = v.pointer("/message/content").map(|c| c.to_string()).unwrap_or_default();
        return content.contains("[Request interrupted by user");
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn msg(payload: Value, ts: u64) -> HookMsg {
        HookMsg { origin: Origin::default(), payload, ts }
    }

    fn ev(state: &mut State, event: &str, extra: Value, ts: u64) -> Option<Alert> {
        let mut p = json!({"hook_event_name": event, "session_id": "s1", "cwd": "/home/x/proj"});
        if let Value::Object(m) = extra {
            for (k, v) in m {
                p[k] = v;
            }
        }
        state.apply(msg(p, ts))
    }

    #[test]
    fn full_turn() {
        let mut st = State::default();
        ev(&mut st, "SessionStart", json!({"source": "startup"}), 1);
        assert_eq!(st.sessions["s1"].status, Status::Idle);
        assert_eq!(st.sessions["s1"].project(), "proj");
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "fix the bug\nplease"}), 2);
        assert_eq!(st.sessions["s1"].status, Status::Working);
        assert_eq!(st.sessions["s1"].activity, "Thinking · fix the bug");
        ev(&mut st, "PreToolUse", json!({"tool_name": "Bash", "tool_input": {"command": "cargo build"}}), 3);
        assert_eq!(st.sessions["s1"].activity, "Bash · cargo build");
        let a = ev(&mut st, "PermissionRequest", json!({"tool_name": "Bash", "tool_input": {"command": "rm x"}}), 4);
        assert_eq!(a, Some(Alert::NeedsInput));
        assert_eq!(st.sessions["s1"].status, Status::NeedsInput);
        ev(&mut st, "PostToolUse", json!({"tool_name": "Bash"}), 5);
        assert_eq!(st.sessions["s1"].status, Status::Working);
        let a = ev(&mut st, "Stop", json!({"last_assistant_message": "## All fixed\nmore"}), 6);
        assert_eq!(a, Some(Alert::Done));
        assert_eq!(st.sessions["s1"].activity, "All fixed");
        ev(&mut st, "SessionEnd", json!({"reason": "other"}), 7);
        assert!(st.sessions.is_empty());
    }

    #[test]
    fn background_subagents_keep_working() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        ev(&mut st, "SubagentStart", json!({"agent_id": "a"}), 2);
        let a = ev(&mut st, "Stop", json!({}), 3);
        assert_eq!(a, None);
        assert_eq!(st.sessions["s1"].status, Status::Working);
        ev(&mut st, "SubagentStop", json!({"agent_id": "a"}), 4);
        ev(&mut st, "Stop", json!({}), 5);
        assert_eq!(st.sessions["s1"].status, Status::Done);
    }

    #[test]
    fn subagent_stop_event_does_not_finish_main() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        ev(&mut st, "Stop", json!({"agent_id": "a"}), 2);
        assert_eq!(st.sessions["s1"].status, Status::Working);
    }

    #[test]
    fn idle_prompt_fixes_missed_stop() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        ev(&mut st, "Notification", json!({"notification_type": "idle_prompt"}), 2);
        assert_eq!(st.sessions["s1"].status, Status::Done);
    }

    fn spawn(st: &mut State, tool_use_id: &str, kind: &str, desc: &str, ts: u64) {
        let input = json!({"description": desc, "prompt": "...", "subagent_type": kind});
        ev(st, "PreToolUse", json!({"tool_name": "Agent", "tool_use_id": tool_use_id, "tool_input": input}), ts);
    }

    #[test]
    fn subagent_lifecycle() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        spawn(&mut st, "t1", "Explore", "Find API endpoints", 2);
        ev(&mut st, "SubagentStart", json!({"agent_id": "a1", "agent_type": "Explore"}), 3);
        let a = &st.sessions["s1"].subagents[0];
        assert_eq!((a.id.as_str(), a.label(), a.started, a.running()), ("a1", "Find API endpoints", 3, true));
        assert!(st.sessions["s1"].spawns.is_empty());

        let tool = json!({"agent_id": "a1", "agent_type": "Explore", "tool_name": "Grep", "tool_input": {"pattern": "route"}});
        ev(&mut st, "PreToolUse", tool, 4);
        assert_eq!(st.sessions["s1"].subagents[0].activity, "Grep · route");
        assert_eq!(st.sessions["s1"].activity, "Agent · Find API endpoints");

        let stop = json!({"agent_id": "a1", "agent_type": "Explore", "last_assistant_message": "Found 12"});
        ev(&mut st, "SubagentStop", stop, 5);
        let a = &st.sessions["s1"].subagents[0];
        assert_eq!((a.finished, a.activity.as_str()), (Some(5), "Found 12"));
        assert_eq!(st.sessions["s1"].running_subagents(), 0);
    }

    #[test]
    fn subagents_match_spawns_by_type_then_id() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        spawn(&mut st, "t1", "Explore", "explore it", 2);
        spawn(&mut st, "t2", "Plan", "plan it", 2);
        spawn(&mut st, "t3", "Plan", "plan more", 2);
        ev(&mut st, "SubagentStart", json!({"agent_id": "p1", "agent_type": "Plan"}), 3);
        ev(&mut st, "SubagentStart", json!({"agent_id": "agent-p2", "agent_type": "Plan"}), 3);
        let subs = &st.sessions["s1"].subagents;
        assert_eq!((subs[0].label(), subs[1].label(), subs[1].id.as_str()), ("plan it", "plan more", "p2"));
        // A background launch names its agent and corrects a wrong guess.
        let post = json!({"tool_name": "Agent", "tool_use_id": "t2", "tool_input": {"description": "plan it"},
            "tool_response": {"status": "async_launched", "agentId": "p2"}});
        ev(&mut st, "PostToolUse", post, 4);
        assert_eq!(st.sessions["s1"].subagents[1].label(), "plan it");
        assert_eq!(st.sessions["s1"].spawns.len(), 1);
    }

    #[test]
    fn finished_subagents_linger_then_drop() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        ev(&mut st, "SubagentStart", json!({"agent_id": "a", "agent_type": "Explore"}), 2);
        ev(&mut st, "SubagentStart", json!({"agent_id": "b", "agent_type": "Explore"}), 2);
        ev(&mut st, "SubagentStop", json!({"agent_id": "a"}), 1000);
        assert!(!st.prune_subagents(1000 + SUBAGENT_LINGER_MS - 1));
        assert_eq!(st.sessions["s1"].subagents.len(), 2);
        assert!(st.prune_subagents(1000 + SUBAGENT_LINGER_MS));
        let subs = &st.sessions["s1"].subagents;
        assert_eq!((subs.len(), subs[0].id.as_str()), (1, "b"));
        // Any later event for the session prunes as well.
        ev(&mut st, "SubagentStop", json!({"agent_id": "b"}), 2000);
        ev(&mut st, "PreToolUse", json!({"tool_name": "Read"}), 2000 + SUBAGENT_LINGER_MS);
        assert!(st.sessions["s1"].subagents.is_empty());
    }

    #[test]
    fn new_prompt_clears_subagents() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        spawn(&mut st, "t1", "Plan", "orphan", 2);
        ev(&mut st, "SubagentStart", json!({"agent_id": "a", "agent_type": "Explore"}), 2);
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "again"}), 3);
        assert!(st.sessions["s1"].subagents.is_empty() && st.sessions["s1"].spawns.is_empty());
        ev(&mut st, "SubagentStart", json!({"agent_id": "b", "agent_type": "Explore"}), 4);
        ev(&mut st, "SessionStart", json!({"source": "clear"}), 5);
        assert!(st.sessions["s1"].subagents.is_empty());
    }

    #[test]
    fn background_line_tracks_count() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        ev(&mut st, "SubagentStart", json!({"agent_id": "a"}), 2);
        ev(&mut st, "SubagentStart", json!({"agent_id": "b"}), 2);
        ev(&mut st, "Stop", json!({}), 3);
        assert_eq!(st.sessions["s1"].activity, "2 background agents");
        ev(&mut st, "PreToolUse", json!({"agent_id": "a", "tool_name": "Read", "tool_input": {"file_path": "/x/y.rs"}}), 4);
        assert!(st.sessions["s1"].awaiting_background());
        assert_eq!(st.sessions["s1"].subagents[0].activity, "Read · y.rs");
        ev(&mut st, "SubagentStop", json!({"agent_id": "a"}), 5);
        assert_eq!(st.sessions["s1"].activity, "1 background agent");
        ev(&mut st, "Notification", json!({"notification_type": "idle_prompt"}), 6);
        assert_eq!(st.sessions["s1"].status, Status::Working);
    }

    #[test]
    fn old_state_with_subagent_count_loads() {
        let old = json!({"sessions": {"s1": {"id": "s1", "cwd": "/x", "title": null, "status": "Working",
            "activity": "1 background agent", "origin": {"ancestors": []}, "transcript": null,
            "started": 1, "since": 1, "last_event": 1, "subagents": 2, "seen": false}}});
        let st: State = serde_json::from_value(old).unwrap();
        assert!(st.sessions["s1"].subagents.is_empty());
        let round: State = serde_json::from_str(&serde_json::to_string(&st).unwrap()).unwrap();
        assert_eq!(round.sessions.len(), 1);
    }

    fn transcript(name: &str, lines: &[Value]) -> String {
        let dir = std::env::temp_dir().join(format!("glance-state-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(name);
        let text: String = lines.iter().map(|l| format!("{l}\n")).collect();
        std::fs::write(&path, text).unwrap();
        path.to_string_lossy().into_owned()
    }

    fn refused(resets_secs: u64) -> Value {
        json!({"type": "assistant", "error": "rate_limit",
            "quotaLimits": {"status": "rejected", "resetsAt": resets_secs, "rateLimitType": "five_hour"}})
    }

    #[test]
    fn usage_limit_failure_records_hit() {
        let mut st = State::default();
        let path = transcript("hit.jsonl", &[refused(5_000)]);
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path}), 1_000);
        let a = ev(&mut st, "StopFailure", json!({"error": "rate_limit",
            "last_assistant_message": "You've hit your 5-hour limit · resets 8:20pm"}), 2_000);
        assert_eq!(a, Some(Alert::NeedsInput));
        let s1 = &st.sessions["s1"];
        assert!(s1.limited && !s1.limit_pending);
        assert_eq!(st.limits.blocked(2_000).map(|h| h.until), Some(5_000_000));
        // Work going through again means the limit is gone.
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "again"}), 3_000);
        assert!(st.limits.blocked(3_000).is_some() && !st.sessions["s1"].limited);
        ev(&mut st, "PreToolUse", json!({"tool_name": "Read"}), 4_000);
        assert!(st.limits.hit.is_none());
    }

    #[test]
    fn usage_limit_found_when_transcript_catches_up() {
        let mut st = State::default();
        let ok = json!({"type": "assistant", "message": {"content": "hi"}});
        let path = transcript("lag.jsonl", &[ok.clone()]);
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path.clone()}), 1_000);
        ev(&mut st, "StopFailure", json!({"error": "rate_limit"}), 2_000);
        assert!(st.sessions["s1"].limit_pending && st.limits.hit.is_none());
        assert!(!st.check_limits(4_000));
        std::fs::write(&path, format!("{ok}\n{}\n", refused(9_000))).unwrap();
        assert!(st.check_limits(6_000));
        assert!(st.sessions["s1"].limited);
        assert_eq!(st.limits.hit.map(|h| (h.until, h.at)), Some((9_000_000, 2_000)));
    }

    #[test]
    fn plain_rate_limit_is_not_a_usage_limit() {
        let mut st = State::default();
        ev(&mut st, "StopFailure", json!({"error": "rate_limit", "last_assistant_message": "Overloaded"}), 2_000);
        assert!(st.limits.hit.is_none() && !st.sessions["s1"].limited);
        assert!(!st.check_limits(2_000 + LIMIT_CHECK_MS + 1));
        assert!(!st.sessions["s1"].limit_pending);
    }

    #[test]
    fn copilot_turn() {
        // Copilot CLI payloads under Claude style hook names: tools mapped to Claude names but
        // with Copilot's own arguments, no final message on Stop, structured errors.
        let mut st = State::default();
        ev(&mut st, "SessionStart", json!({"source": "new", "timestamp": "2026-11-28T10:00:00Z"}), 1);
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "add tests"}), 2);
        ev(&mut st, "PreToolUse", json!({"tool_name": "Read", "tool_input": {"path": "/x/src/lib.rs"}}), 3);
        assert_eq!(st.sessions["s1"].activity, "Read · lib.rs");
        let a = ev(&mut st, "Notification", json!({"notification_type": "permission_prompt", "message": "Allow bash?"}), 4);
        assert_eq!((a, st.sessions["s1"].status), (Some(Alert::NeedsInput), Status::NeedsInput));
        ev(&mut st, "PostToolUse", json!({"tool_name": "Bash", "tool_result": {"result_type": "success"}}), 5);
        assert_eq!(st.sessions["s1"].status, Status::Working);
        let err = json!({"error": {"message": "fetch failed", "name": "Error"}, "error_context": "tool_execution", "recoverable": true});
        ev(&mut st, "ErrorOccurred", err, 6);
        assert_eq!(st.sessions["s1"].status, Status::Working);
        let a = ev(&mut st, "Stop", json!({"stop_reason": "end_turn", "stop_hook_active": false}), 7);
        assert_eq!((a, st.sessions["s1"].activity.as_str()), (Some(Alert::Done), "Done"));
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "again"}), 8);
        let err = json!({"error": {"message": "429 rate limited\nretry later", "name": "Error"}, "error_context": "model_call", "recoverable": false});
        ev(&mut st, "ErrorOccurred", err, 9);
        assert_eq!((st.sessions["s1"].status, st.sessions["s1"].activity.as_str()), (Status::Error, "Failed · 429 rate limited"));
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 10);
        ev(&mut st, "Notification", json!({"notification_type": "agent_idle"}), 11);
        assert_eq!(st.sessions["s1"].status, Status::Done);
    }

    #[test]
    fn agent_from_process_name() {
        assert_eq!(Agent::from_process("claude"), Some(Agent::Claude));
        assert_eq!(Agent::from_process("Copilot.exe"), Some(Agent::Copilot));
        assert_eq!(Agent::from_process("bash"), None);
        let old = json!({"ancestors": [3, 2], "claude_pid": 2});
        let o: Origin = serde_json::from_value(old).unwrap();
        assert_eq!((o.agent_pid, o.agent), (Some(2), Agent::Claude));
    }

    #[test]
    fn mcp_tool_names_are_short() {
        let p = json!({"tool_name": "mcp__claude_ai_Gmail__search_threads", "tool_input": {}});
        assert_eq!(describe_tool(&p), "search threads");
    }

    #[test]
    fn one_line_truncates() {
        assert_eq!(one_line("\n\n  hello   world  \nnext", 100), "hello world");
        assert_eq!(one_line("abcdef", 4), "abc…");
    }
}
