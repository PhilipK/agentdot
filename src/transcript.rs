//! Transcripts: JSON lines appended as a session goes, read for what no hook tells. Claude Code's
//! and, as far as the end of a turn goes, Copilot CLI's.

use crate::text::one_line;
use serde_json::Value;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

/// How much of the end of a transcript to look at for the latest entries.
const TAIL: u64 = 64 * 1024;

/// Longest title kept.
pub const TITLE_MAX: usize = 60;

/// How far back to look for a title in a transcript not read before. Claude Code repeats it now
/// and then, but one long turn can write megabytes in between.
const TITLE_BACKLOG: u64 = 16 * 1024 * 1024;

/// The last entries of a transcript, latest first, as far as they parse.
fn last_entries(path: &str) -> Option<Vec<Value>> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    f.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut buf = Vec::new();
    f.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    Some(text.lines().rev().filter_map(|l| serde_json::from_str(l).ok()).collect())
}

fn kind(entry: &Value) -> &str {
    entry.get("type").and_then(Value::as_str).unwrap_or("")
}

/// The latest thing the assistant did.
pub fn last_answer(path: &str) -> Option<Value> {
    last_entries(path)?.into_iter().find(|v| kind(v) == "assistant")
}

/// What Claude Code writes as the user when they interrupt it, up to what that was for.
const INTERRUPTED: &str = "[Request interrupted by user";

/// True when the user interrupted the last turn. That is when the last user/assistant entry is an
/// interrupt marker, rather than a tool's output or an answer that quotes one.
pub fn ends_interrupted(path: &str) -> bool {
    let entries = last_entries(path).unwrap_or_default();
    if copilot_end(&entries).is_some_and(|end| kind(end) == "abort") {
        return true;
    }
    let last = entries.into_iter().find(|v| matches!(kind(v), "user" | "assistant"));
    let Some(last) = last.filter(|v| kind(v) == "user") else { return false };
    let marks = |text: Option<&str>| text.is_some_and(|t| t.starts_with(INTERRUPTED));
    match last.pointer("/message/content") {
        Some(Value::Array(blocks)) => blocks.iter().any(|b| marks(b.get("text").and_then(Value::as_str))),
        Some(content) => marks(content.as_str()),
        None => false,
    }
}

/// The error that ended the last turn of a Copilot CLI session.
pub fn copilot_error(path: &str) -> Option<String> {
    let entries = last_entries(path)?;
    // An error the turn goes on from comes while it is open.
    let over = entries.iter().filter(|v| v.get("agentId").is_none()).find(|v| kind(v).starts_with("assistant.turn_"));
    let end = copilot_end(&entries).filter(|end| kind(end) == "session.error")?;
    let message = end.pointer("/data/message").and_then(Value::as_str).unwrap_or("error");
    over.is_some_and(|v| kind(v) == "assistant.turn_end").then(|| message.to_string())
}

/// What cut the last turn of a Copilot CLI session short, unless it went on after that or another
/// began. A turn may still open and close without doing anything. Entries with an agent id are of
/// subagents.
fn copilot_end(entries: &[Value]) -> Option<&Value> {
    let goes_on = |v: &Value| match kind(v) {
        "user.message" | "assistant.message" | "tool.execution_start" | "system.notification" => true,
        "hook.start" => v.pointer("/data/hookType").and_then(Value::as_str) == Some("userPromptSubmitted"),
        _ => false,
    };
    let mut main = entries.iter().filter(|v| v.get("agentId").is_none());
    main.find(|v| goes_on(v) || matches!(kind(v), "abort" | "session.error")).filter(|v| !goes_on(v))
}

/// When a file was last written, in unix millis.
pub fn modified_ms(path: &str) -> Option<u64> {
    let t = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64)
}

/// Names a session's transcript gave it, the way Claude Code titles its terminal tab.
#[derive(Clone, Debug, Default)]
pub struct Titles {
    /// Transcript read so far, and up to which byte.
    path: String,
    pos: u64,
    /// Given by the user (`/rename`), wins over the generated one.
    pub custom: Option<String>,
    generated: Option<String>,
}

impl Titles {
    /// The name to show.
    pub fn current(&self) -> Option<&String> {
        self.custom.as_ref().or(self.generated.as_ref())
    }

    /// Read what was added to the transcript at `path` since the last time. None when nothing was.
    pub fn read(&mut self, path: &str) -> Option<()> {
        let len = std::fs::metadata(path).ok()?.len();
        if self.path != path || len < self.pos {
            // A hook may have told before there was a transcript to read.
            let custom = self.custom.take().filter(|_| self.path.is_empty());
            let pos = len.saturating_sub(TITLE_BACKLOG);
            *self = Titles { path: path.to_string(), pos, custom, ..Titles::default() };
        }
        if len == self.pos {
            return None;
        }
        let mut f = File::open(path).ok()?;
        f.seek(SeekFrom::Start(self.pos)).ok()?;
        let mut buf = Vec::new();
        f.take(len - self.pos).read_to_end(&mut buf).ok()?;
        // The last line may still be being written.
        let end = buf.iter().rposition(|&b| b == b'\n')? + 1;
        self.pos += end as u64;
        for line in buf[..end].split(|&b| b == b'\n') {
            // Messages can be huge, title entries are not.
            if line.len() > 4096 || !line.windows(8).any(|w| w == b"-title\",") {
                continue;
            }
            let Ok(v) = serde_json::from_slice::<Value>(line) else { continue };
            let title = |key: &str| {
                let text = v.get(key).and_then(Value::as_str)?;
                Some(one_line(text, TITLE_MAX)).filter(|t| !t.is_empty())
            };
            match kind(&v) {
                "custom-title" => self.custom = title("customTitle"),
                "ai-title" => self.generated = title("aiTitle"),
                _ => {}
            }
        }
        Some(())
    }
}
