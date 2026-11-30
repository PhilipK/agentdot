//! Auto hide mode: the overlay stays hidden until a session has something for the user.

use crate::session::{Session, Status};
use std::path::Path;

/// True when this session should pull the overlay into view: an unseen finished turn within
/// `linger_ms` of finishing, or an unseen question or failure (no time limit).
pub fn wants_attention(status: Status, seen: bool, since: u64, now: u64, linger_ms: u64) -> bool {
    if seen {
        return false;
    }
    match status {
        Status::Done => now.saturating_sub(since) < linger_ms,
        Status::NeedsInput | Status::Error => true,
        Status::Idle | Status::Working => false,
    }
}

/// Whether the auto hidden overlay should show itself for these (visible, not dismissed) sessions.
pub fn should_show(sessions: &[&Session], now: u64, linger_ms: u64) -> bool {
    sessions
        .iter()
        .any(|s| wants_attention(s.status, s.seen, s.since, now, linger_ms))
}

/// Runtime choice from `agentimals autohide`, overriding the config. None when never toggled.
pub fn load(path: &Path) -> Option<bool> {
    let text = std::fs::read_to_string(path).ok()?;
    serde_json::from_str::<serde_json::Value>(&text).ok()?.get("auto_hide")?.as_bool()
}

pub fn save(path: &Path, on: bool) {
    let _ = std::fs::write(path, serde_json::json!({ "auto_hide": on }).to_string());
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agents::{HookMsg, parse};
    use crate::session::{Origin, State};
    use serde_json::json;

    const LINGER: u64 = 25_000;

    fn ev(state: &mut State, id: &str, event: &str, extra: serde_json::Value, ts: u64) {
        let mut p = json!({"hook_event_name": event, "session_id": id, "cwd": "/home/x/proj"});
        if let serde_json::Value::Object(m) = extra {
            for (k, v) in m {
                p[k] = v;
            }
        }
        let msg = HookMsg { origin: Origin::default(), payload: p, ts, takes_messages: false };
        state.apply(parse(&msg).unwrap());
    }

    fn shown(state: &State, now: u64) -> bool {
        should_show(&state.ordered(), now, LINGER)
    }

    #[test]
    fn hidden_when_idle_or_working() {
        let mut st = State::default();
        assert!(!shown(&st, 0));
        ev(&mut st, "a", "SessionStart", json!({"source": "startup"}), 1_000);
        ev(&mut st, "b", "SessionStart", json!({"source": "startup"}), 1_000);
        assert!(!shown(&st, 2_000));
        ev(&mut st, "b", "UserPromptSubmit", json!({"prompt": "go"}), 3_000);
        assert!(!shown(&st, 60_000));
    }

    #[test]
    fn done_shows_until_linger_passes() {
        let mut st = State::default();
        ev(&mut st, "a", "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
        ev(&mut st, "a", "Stop", json!({}), 10_000);
        assert!(shown(&st, 10_000));
        assert!(shown(&st, 10_000 + LINGER - 1));
        assert!(!shown(&st, 10_000 + LINGER));
    }

    #[test]
    fn done_hides_once_seen() {
        let mut st = State::default();
        ev(&mut st, "a", "Stop", json!({}), 1_000);
        assert!(shown(&st, 2_000));
        st.sessions.get_mut("a").unwrap().seen = true;
        assert!(!shown(&st, 2_000));
    }

    #[test]
    fn needs_input_shows_until_seen() {
        let mut st = State::default();
        ev(&mut st, "a", "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
        ev(&mut st, "a", "PermissionRequest", json!({"tool_name": "Bash"}), 2_000);
        assert!(shown(&st, 2_000));
        assert!(shown(&st, 2_000 + 10 * LINGER));
        st.sessions.get_mut("a").unwrap().seen = true;
        assert!(!shown(&st, 2_000 + 10 * LINGER));
    }

    #[test]
    fn needs_input_hides_when_resolved() {
        let mut st = State::default();
        ev(&mut st, "a", "PermissionRequest", json!({"tool_name": "Bash"}), 1_000);
        assert!(shown(&st, 1_000));
        ev(&mut st, "a", "PostToolUse", json!({"tool_name": "Bash"}), 2_000);
        assert!(!shown(&st, 2_000));
    }

    #[test]
    fn error_shows_until_seen() {
        assert!(wants_attention(Status::Error, false, 0, u64::MAX, LINGER));
        assert!(!wants_attention(Status::Error, true, 0, 1, LINGER));
    }

    #[test]
    fn one_event_is_enough() {
        let mut st = State::default();
        ev(&mut st, "a", "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
        ev(&mut st, "b", "Stop", json!({}), 2_000);
        assert!(shown(&st, 3_000));
    }

    #[test]
    fn runtime_choice_round_trips() {
        let dir = std::env::temp_dir().join(format!("agentimals-autohide-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("agentimals-autohide.json");
        let _ = std::fs::remove_file(&path);
        assert_eq!(load(&path), None);
        save(&path, true);
        assert_eq!(load(&path), Some(true));
        save(&path, false);
        assert_eq!(load(&path), Some(false));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
