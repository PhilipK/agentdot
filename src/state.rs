//! Session model: turns Claude Code hook events into a per session status.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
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

/// Terminal location info captured by the hook, used to jump back to the session.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Origin {
    pub kitty_window_id: Option<String>,
    pub kitty_listen_on: Option<String>,
    /// Ancestor pids of the hook process, nearest first. One of them owns the terminal window.
    pub ancestors: Vec<u32>,
    pub claude_pid: Option<u32>,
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
    /// Running subagents.
    pub subagents: u32,
    /// User already looked at this Done/NeedsInput state.
    pub seen: bool,
}

impl Session {
    pub fn project(&self) -> String {
        Path::new(&self.cwd)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.cwd.clone())
    }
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
}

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
            subagents: 0,
            seen: false,
        });
        sess.last_event = now;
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
        if msg.origin.claude_pid.is_some() {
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
        };

        match event.as_str() {
            "SessionStart" => {
                if s(p, "source") == Some("compact") {
                    // Compaction happens mid turn; keep the current state.
                } else {
                    sess.subagents = 0;
                    set(sess, Status::Idle, "Ready".into());
                }
            }
            "UserPromptSubmit" => {
                sess.subagents = 0;
                let prompt = s(p, "prompt").map(|t| one_line(t, 80)).unwrap_or_default();
                set(sess, Status::Working, format!("Thinking · {prompt}"));
            }
            "PreToolUse" => {
                let what = describe_tool(p);
                let what = if in_subagent { format!("Agent: {what}") } else { what };
                set(sess, Status::Working, what);
            }
            "PostToolUse" | "PostToolUseFailure" => {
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
                "idle_prompt" => {
                    // Claude is waiting on the prompt. Fixes up missed Stop (interrupts).
                    if sess.status == Status::Working && sess.subagents == 0 {
                        set(sess, Status::Done, "Waiting for you".into());
                    }
                }
                _ => {}
            },
            "SubagentStart" => sess.subagents += 1,
            "SubagentStop" => sess.subagents = sess.subagents.saturating_sub(1),
            "Stop" => {
                if in_subagent {
                    return None;
                }
                if sess.subagents > 0 {
                    let n = sess.subagents;
                    let plural = if n == 1 { "" } else { "s" };
                    set(sess, Status::Working, format!("{n} background agent{plural}"));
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

    /// Drop sessions whose claude process is gone.
    pub fn reap(&mut self) -> bool {
        let before = self.sessions.len();
        self.sessions.retain(|_, s| match s.origin.claude_pid {
            Some(pid) => crate::proc::alive(pid),
            None => true,
        });
        before != self.sessions.len()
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
                sess.subagents = 0;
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
