//! The coding agents sessions run in, and how their hooks report what happens. A new agent adds
//! its process name and what its payloads spell differently; sessions never see any of that.

mod hooks;
mod tools;

pub use hooks::{parse, session_id};

use crate::session::{Agent, Origin};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::path::Path;

/// One message from `agentimals hook` to the daemon.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HookMsg {
    pub origin: Origin,
    pub payload: Value,
    /// Unix millis when the hook fired.
    pub ts: u64,
    /// A Stop hook waiting for the session's messages, as a JSON array of strings.
    #[serde(default)]
    pub takes_messages: bool,
}

/// The agent a process of this name is, if any.
pub fn by_process(name: &str) -> Option<Agent> {
    [("claude", Agent::Claude), ("copilot", Agent::Copilot)]
        .into_iter()
        .find(|(process, _)| crate::proc::is_named(name, process))
        .map(|(_, agent)| agent)
}

/// The whole last answer of a main agent's turn that ended, as its Stop hook carries it.
pub fn last_answer(payload: &Value) -> Option<&str> {
    let main = payload.get("agent_id").is_none();
    (s(payload, "hook_event_name") == Some("Stop") && main).then(|| s(payload, "last_assistant_message")).flatten()
}

/// A prompt that starts the main agent's turn.
pub fn starts_turn(payload: &Value) -> bool {
    s(payload, "hook_event_name") == Some("UserPromptSubmit") && payload.get("agent_id").is_none()
}

/// A field of a payload that is a string with something in it.
fn s<'a>(v: &'a Value, key: &str) -> Option<&'a str> {
    v.get(key).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// The first of several fields that is there.
fn any<'a>(v: &'a Value, keys: &[&str]) -> Option<&'a str> {
    keys.iter().find_map(|key| s(v, key))
}

/// An id given as a string or a number.
fn id_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

/// Copilot CLI tells where its transcript is only at the end of a turn. Add it to the payloads of
/// its other hooks, `home` being where it keeps its files.
pub fn add_copilot_transcript(payload: &mut Value, home: &Path) {
    if s(payload, "transcript_path").is_some() {
        return;
    }
    let plain = |id: &&str| id.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-');
    let Some(id) = session_id(payload).filter(plain) else { return };
    let path = home.join("session-state").join(id).join("events.jsonl");
    payload["transcript_path"] = path.to_string_lossy().into();
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn copilot_hooks_get_their_transcript() {
        let home = Path::new("copilot-home");
        let with = |mut p: Value| {
            add_copilot_transcript(&mut p, home);
            p["transcript_path"].as_str().map(str::to_string)
        };
        // It may not have been written yet.
        let path = home.join("session-state").join("ab-1").join("events.jsonl").to_string_lossy().into_owned();
        assert_eq!(with(json!({"session_id": "ab-1"})), Some(path.clone()));
        assert_eq!(with(json!({"sessionId": "ab-1"})), Some(path));
        assert_eq!(with(json!({"session_id": "ab-1", "transcript_path": "/x"})), Some("/x".into()));
        // An id is no path.
        assert_eq!(with(json!({"session_id": ".."})), None);
    }

    #[test]
    fn last_answers_are_those_of_the_main_agent_ending_its_turn() {
        let long = "word ".repeat(100);
        assert_eq!(last_answer(&json!({"hook_event_name": "Stop", "last_assistant_message": long})), Some(&*long));
        assert_eq!(last_answer(&json!({"hook_event_name": "SubagentStop", "last_assistant_message": "x"})), None);
        let sub = json!({"hook_event_name": "Stop", "agent_id": "a1", "last_assistant_message": "x"});
        assert_eq!(last_answer(&sub), None);
        assert_eq!(last_answer(&json!({"hook_event_name": "Stop"})), None);
    }

    #[test]
    fn agents_go_by_process_name() {
        assert_eq!(by_process("claude"), Some(Agent::Claude));
        assert_eq!(by_process("Copilot.exe"), Some(Agent::Copilot));
        assert_eq!(by_process("bash"), None);
    }
}
