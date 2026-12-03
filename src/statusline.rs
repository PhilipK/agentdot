//! `agentimals statusline`: sits in front of the user's status line, as Claude Code hands usage to
//! that and not to hooks. Forwards `rate_limits` and context use to the daemon and then runs the
//! original command.

use crate::ipc::{self, Request};
use crate::limits::{Update, Window};
use serde_json::Value;
use std::io::{BufRead, Read, Write};
use std::path::PathBuf;

/// Parse `rate_limits` out of the status line JSON. `resets_at` is in unix seconds.
pub fn parse_statusline(v: &Value) -> Option<Update> {
    let r = v.get("rate_limits")?;
    let window = |key: &str| -> Option<Window> {
        let w = r.get(key)?;
        let used = w.get("used_percentage")?.as_f64()? as f32;
        let resets_at = w.get("resets_at").and_then(Value::as_f64).map_or(0, |s| (s * 1000.0) as u64);
        Some(Window { used, resets_at })
    };
    let u = Update { five_hour: window("five_hour"), seven_day: window("seven_day") };
    (u.five_hour.is_some() || u.seven_day.is_some()).then_some(u)
}

/// Session id and percent of its context window in use, from the status line JSON. The percent
/// is missing until the first answer.
pub fn parse_context(v: &Value) -> Option<(String, u8)> {
    let id = v.get("session_id")?.as_str().filter(|s| !s.is_empty())?;
    let used = v.pointer("/context_window/used_percentage")?.as_f64()?;
    Some((id.to_string(), used.round().clamp(0.0, 100.0) as u8))
}

/// Where `agentimals install` keeps the status line it wrapped.
pub fn wrapped_path() -> PathBuf {
    crate::config::path().with_file_name("statusline.json")
}

/// The original status line command agentimals runs after forwarding the limits.
fn wrapped_command() -> Option<String> {
    let text = std::fs::read_to_string(wrapped_path()).ok()?;
    let v: Value = serde_json::from_str(&text).ok()?;
    v.get("command").and_then(Value::as_str).filter(|c| !c.trim().is_empty()).map(str::to_string)
}

/// `agentimals statusline`: forward `rate_limits` and context use to the daemon, then print the wrapped status line.
/// Never fails loudly: the status line must keep working without the daemon.
pub fn run() {
    let mut input = Vec::new();
    let _ = std::io::stdin().take(4 * 1024 * 1024).read_to_end(&mut input);
    if let Ok(v) = serde_json::from_slice::<Value>(&input) {
        if let Some(update) = parse_statusline(&v) {
            let session = v.get("session_id").and_then(Value::as_str).unwrap_or_default().to_string();
            let _ = ipc::send(&Request::Limits { session, update });
        }
        if let Some((session, used)) = parse_context(&v) {
            let _ = ipc::send(&Request::Context { session, used });
        }
    }
    if crate::config::try_load().is_ok_and(|c| c.status_face)
        && let Some(face) =
            serde_json::from_slice::<Value>(&input).ok().and_then(|v| face_of(v.get("session_id")?.as_str()?))
    {
        print!("{face} ");
        let _ = std::io::stdout().flush();
    }
    if let Some(cmd) = wrapped_command() {
        run_wrapped(&cmd, &input);
    }
}

/// The face of a session's animal, from the daemon.
fn face_of(session: &str) -> Option<String> {
    let mut out = String::new();
    std::io::BufReader::new(ipc::send(&Request::Status).ok()?).read_line(&mut out).ok()?;
    let all: Vec<crate::session::Session> = serde_json::from_str(&out).ok()?;
    let s = all.into_iter().find(|s| s.id == session)?;
    Some(crate::art::text_face(s.animal(), s.status))
}

fn run_wrapped(cmd: &str, input: &[u8]) {
    use std::process::{Command, Stdio};
    // Claude Code runs commands through a shell (Git Bash on Windows); do the same.
    let shells: &[(&str, &str)] = if cfg!(windows) { &[("bash", "-c"), ("cmd", "/C")] } else { &[("sh", "-c")] };
    for (shell, flag) in shells {
        let child = Command::new(shell)
            .arg(flag)
            .arg(cmd)
            .stdin(Stdio::piped())
            .stdout(Stdio::inherit())
            .stderr(Stdio::inherit())
            .spawn();
        let Ok(mut child) = child else { continue };
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(input);
        }
        let _ = child.wait();
        return;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn parses_statusline_rate_limits() {
        let v = json!({"rate_limits": {"five_hour": {"used_percentage": 23.5, "resets_at": 1738425600},
            "seven_day": {"used_percentage": 41}}});
        let u = parse_statusline(&v).unwrap();
        assert_eq!(u.five_hour, Some(Window { used: 23.5, resets_at: 1_738_425_600_000 }));
        assert_eq!(u.seven_day, Some(Window { used: 41.0, resets_at: 0 }));
        assert_eq!(parse_statusline(&json!({"model": {}})), None);
        assert_eq!(parse_statusline(&json!({"rate_limits": {}})), None);
    }

    #[test]
    fn parses_statusline_context() {
        let v = json!({"session_id": "s1", "context_window": {"used_percentage": 41.6}});
        assert_eq!(parse_context(&v), Some(("s1".into(), 42)));
        assert_eq!(parse_context(&json!({"session_id": "s1", "context_window": {"used_percentage": null}})), None);
        assert_eq!(parse_context(&json!({"context_window": {"used_percentage": 5}})), None);
    }
}
