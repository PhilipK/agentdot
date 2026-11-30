//! Plan usage limits. Claude Code hands the 5 hour ("session") and 7 day usage to its status
//! line command, not to hooks, so `agentimals statusline` sits in front of the user's status line,
//! forwards `rate_limits` and context use to the daemon and then runs the original command. A turn refused for
//! usage shows up as a `StopFailure`; the transcript entry it leaves says when the limit lifts.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::io::{Read, Write};
use std::path::PathBuf;

/// Length of the 5 hour window.
pub const SESSION_MS: u64 = 5 * 60 * 60_000;

/// One usage window as of the last status line update.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Window {
    /// Percent of the window used, 0 to 100.
    pub used: f32,
    /// Unix millis when the window resets.
    pub resets_at: u64,
}

impl Window {
    /// Usage now: a window past its reset starts over.
    pub fn used_at(&self, now: u64) -> f32 {
        if self.resets_at > 0 && now >= self.resets_at { 0.0 } else { self.used.clamp(0.0, 100.0) }
    }
}

/// `rate_limits` from one status line run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Update {
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
}

/// A turn was refused because a usage limit was reached.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Hit {
    /// Unix millis when the limit lifts.
    pub until: u64,
    /// The weekly limit rather than the 5 hour one.
    pub weekly: bool,
    /// Unix millis of the refused turn.
    pub at: u64,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Limits {
    pub five_hour: Option<Window>,
    pub seven_day: Option<Window>,
    /// Unix millis of the last status line update.
    pub updated: u64,
    pub hit: Option<Hit>,
}

impl Limits {
    /// Take a status line update. Returns true when anything visible changed.
    pub fn update(&mut self, u: Update, now: u64) -> bool {
        let changed = self.five_hour != u.five_hour || self.seven_day != u.seven_day;
        // A missing window (e.g. API key users) keeps the last known one.
        self.five_hour = u.five_hour.or(self.five_hour);
        self.seven_day = u.seven_day.or(self.seven_day);
        self.updated = now;
        changed
    }

    /// 5 hour usage in percent, None until a status line reported it.
    pub fn session_used(&self, now: u64) -> Option<f32> {
        self.five_hour.map(|w| w.used_at(now))
    }

    /// The active limit hit, if it has not lifted yet.
    pub fn blocked(&self, now: u64) -> Option<Hit> {
        self.hit.filter(|h| h.until > now)
    }

    /// A request went through after the hit: the limit is gone (reset early, extra usage).
    pub fn clear_if_older(&mut self, now: u64) -> bool {
        match self.hit {
            Some(h) if now > h.at => {
                self.hit = None;
                true
            }
            _ => false,
        }
    }

    /// When the limit named by a refusal message lifts, from the last status line data.
    fn window_reset(&self, weekly: bool, now: u64) -> Option<u64> {
        let w = if weekly { self.seven_day } else { self.five_hour }?;
        (w.resets_at > now).then_some(w.resets_at)
    }

    /// Work out a hit from a `StopFailure`: the transcript first, the status line data second.
    pub fn hit_from_failure(&self, transcript: Option<&str>, message: &str, now: u64) -> Option<Hit> {
        if let Some((until, weekly)) = transcript.and_then(transcript_hit)
            && until > now {
                return Some(Hit { until, weekly, at: now });
            }
        if !is_limit_message(message) {
            return None;
        }
        let weekly = is_weekly_message(message);
        self.window_reset(weekly, now).map(|until| Hit { until, weekly, at: now })
    }
}

/// "You've hit your 5-hour limit · resets 8:20pm (Europe/Copenhagen)" and similar.
pub fn is_limit_message(m: &str) -> bool {
    let m = m.to_lowercase();
    m.contains("limit") && (m.contains("hit your") || m.contains("reached") || m.contains("resets"))
}

fn is_weekly_message(m: &str) -> bool {
    let m = m.to_lowercase();
    m.contains("weekly") || m.contains("7-day") || m.contains("week")
}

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

/// If the last assistant entry of the transcript is a usage refusal: (lifts at unix ms, weekly).
pub fn transcript_hit(path: &str) -> Option<(u64, bool)> {
    use std::io::{Seek, SeekFrom};
    let mut f = std::fs::File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(64 * 1024))).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let last = text
        .lines()
        .rev()
        .filter_map(|l| serde_json::from_str::<Value>(l).ok())
        .find(|v| v.get("type").and_then(Value::as_str) == Some("assistant"))?;
    refusal(&last)
}

fn refusal(entry: &Value) -> Option<(u64, bool)> {
    let info = entry
        .get("quotaLimits")
        .filter(|q| q.get("resetsAt").is_some())
        .or_else(|| entry.pointer("/apiErrorParams/rate_limit_info"))?;
    if info.get("status").and_then(Value::as_str) != Some("rejected") {
        return None;
    }
    let secs = info.get("resetsAt")?.as_f64()?;
    let weekly = info
        .get("rateLimitType")
        .and_then(Value::as_str)
        .is_some_and(|t| t.starts_with("seven_day"));
    Some(((secs * 1000.0) as u64, weekly))
}

/// Ticking countdown: "2d 4h", "1:23:45", "4:05".
pub fn countdown(ms: u64) -> String {
    let s = ms.div_ceil(1000);
    let (d, h, m, sec) = (s / 86_400, (s % 86_400) / 3600, (s % 3600) / 60, s % 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}:{m:02}:{sec:02}")
    } else {
        format!("{m}:{sec:02}")
    }
}

/// Coarse time left: "3d 4h", "2h14m", "14m".
pub fn short(ms: u64) -> String {
    let m = ms.div_ceil(60_000);
    let (d, h, m) = (m / 1440, (m % 1440) / 60, m % 60);
    if d > 0 {
        format!("{d}d {h}h")
    } else if h > 0 {
        format!("{h}h{m:02}")
    } else {
        format!("{m}m")
    }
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
pub fn run_statusline() {
    let mut input = Vec::new();
    let _ = std::io::stdin().take(4 * 1024 * 1024).read_to_end(&mut input);
    if let Ok(v) = serde_json::from_slice::<Value>(&input) {
        if let Some(update) = parse_statusline(&v) {
            let _ = crate::ipc::send(&crate::ipc::Request::Limits(update));
        }
        if let Some((session, used)) = parse_context(&v) {
            let _ = crate::ipc::send(&crate::ipc::Request::Context { session, used });
        }
    }
    if crate::config::try_load().is_ok_and(|c| c.status_face)
        && let Some(face) = serde_json::from_slice::<Value>(&input).ok().and_then(|v| face_of(v.get("session_id")?.as_str()?))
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
    use std::io::BufRead;
    let mut out = String::new();
    std::io::BufReader::new(crate::ipc::send(&crate::ipc::Request::Status).ok()?).read_line(&mut out).ok()?;
    let all: Vec<crate::state::Session> = serde_json::from_str(&out).ok()?;
    let s = all.into_iter().find(|s| s.id == session)?;
    Some(crate::animals::text_face(s.animal(), s.status))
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

    #[test]
    fn usage_drops_after_reset() {
        let mut l = Limits::default();
        assert_eq!(l.session_used(0), None);
        let w = Window { used: 80.0, resets_at: 10_000 };
        assert!(l.update(Update { five_hour: Some(w), seven_day: None }, 1));
        assert!(!l.update(Update { five_hour: Some(w), seven_day: None }, 2));
        assert_eq!(l.session_used(9_999), Some(80.0));
        assert_eq!(l.session_used(10_000), Some(0.0));
        // A later update without the window keeps the known one.
        l.update(Update::default(), 3);
        assert_eq!(l.five_hour, Some(w));
    }

    #[test]
    fn refusal_from_transcript_entry() {
        let e = json!({"type": "assistant", "apiError": "usage_limit_reached", "error": "rate_limit",
            "quotaLimits": {"status": "rejected", "resetsAt": 1795807200, "rateLimitType": "five_hour"}});
        assert_eq!(refusal(&e), Some((1_795_807_200_000, false)));
        let e = json!({"type": "assistant", "apiErrorParams": {"rate_limit_info":
            {"status": "rejected", "resetsAt": 1795807200, "rateLimitType": "seven_day_opus"}}});
        assert_eq!(refusal(&e), Some((1_795_807_200_000, true)));
        let e = json!({"type": "assistant", "quotaLimits": {"status": "allowed_warning", "resetsAt": 1}});
        assert_eq!(refusal(&e), None);
        assert_eq!(refusal(&json!({"type": "assistant", "message": {}})), None);
    }

    #[test]
    fn transcript_last_assistant_entry_decides() {
        let dir = std::env::temp_dir().join(format!("agentimals-limits-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.jsonl");
        let refused = json!({"type": "assistant", "quotaLimits": {"status": "rejected", "resetsAt": 2000, "rateLimitType": "five_hour"}});
        let ok = json!({"type": "assistant", "message": {"content": "hi"}});
        let user = json!({"type": "user", "message": {"content": "go"}});
        std::fs::write(&path, format!("{ok}\n{refused}\n{user}\n")).unwrap();
        assert_eq!(transcript_hit(path.to_str().unwrap()), Some((2_000_000, false)));
        std::fs::write(&path, format!("{refused}\n{ok}\n")).unwrap();
        assert_eq!(transcript_hit(path.to_str().unwrap()), None);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn hit_falls_back_to_statusline_reset() {
        let mut l = Limits::default();
        let msg = "You've hit your 5-hour limit · resets 8:20pm (Europe/Copenhagen)";
        assert_eq!(l.hit_from_failure(None, msg, 100), None);
        l.update(Update { five_hour: Some(Window { used: 100.0, resets_at: 5_000 }), seven_day: None }, 50);
        assert_eq!(l.hit_from_failure(None, msg, 100), Some(Hit { until: 5_000, weekly: false, at: 100 }));
        assert_eq!(l.hit_from_failure(None, "Overloaded", 100), None);
        // Weekly message needs the weekly window.
        assert_eq!(l.hit_from_failure(None, "You've hit your weekly limit · resets Mon", 100), None);
    }

    #[test]
    fn hit_lifts_on_time_or_on_success() {
        let mut l = Limits { hit: Some(Hit { until: 1_000, weekly: false, at: 10 }), ..Default::default() };
        assert!(l.blocked(999).is_some());
        assert!(l.blocked(1_000).is_none());
        assert!(!l.clear_if_older(10));
        assert!(l.clear_if_older(11));
        assert!(l.hit.is_none());
    }

    #[test]
    fn countdown_formats() {
        assert_eq!(countdown(0), "0:00");
        assert_eq!(countdown(4_001), "0:05");
        assert_eq!(countdown(65_000), "1:05");
        assert_eq!(countdown(5_025_000), "1:23:45");
        assert_eq!(countdown(2 * 86_400_000 + 4 * 3_600_000), "2d 4h");
        assert_eq!(short(14 * 60_000), "14m");
        assert_eq!(short(134 * 60_000), "2h14");
        assert_eq!(short(3 * 86_400_000 + 4 * 3_600_000), "3d 4h");
    }
}
