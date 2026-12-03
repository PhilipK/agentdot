//! Hook payloads into events. Copilot CLI gets hooks registered under Claude style names, which
//! makes it send Claude style snake_case payloads, so both share this; where Copilot still spells
//! something its own way, that is noted.

use super::tools::{describe_permission, describe_tool, result, tool};
use super::{HookMsg, any, id_str, s};
use crate::session::event::{Asking, Event, What};
use crate::text::one_line;
use crate::transcript::TITLE_MAX;
use serde_json::Value;

/// Copilot CLI's Notification payload names the session `sessionId`, the other hooks `session_id`.
pub fn session_id(p: &Value) -> Option<&str> {
    any(p, &["session_id", "sessionId"])
}

/// The event a hook reported, if its payload says which one and of which session.
pub fn parse(msg: &HookMsg) -> Option<Event> {
    let p = &msg.payload;
    let subagent = p.get("agent_id").map(|id| bare_agent_id(id.as_str().unwrap_or_default()).to_string());
    let session = session_id(p)?;
    Some(Event {
        session: session.to_string(),
        at: msg.ts,
        origin: msg.origin.clone(),
        cwd: s(p, "cwd").map(str::to_string),
        transcript: s(p, "transcript_path").map(str::to_string),
        title: s(p, "session_title").map(|t| one_line(t, TITLE_MAX)),
        what: what(s(p, "hook_event_name")?, p, subagent.is_some()),
        subagent,
        // Copilot CLI: what a subagent reports itself comes under its id as the session's.
        parent: s(p, "parent_agent_id").filter(|_| s(p, "agent_id") == Some(session)).map(str::to_string),
    })
}

/// The docs show subagent ids both bare and with an "agent-" prefix.
pub(super) fn bare_agent_id(id: &str) -> &str {
    id.strip_prefix("agent-").unwrap_or(id)
}

fn what(event: &str, p: &Value, in_subagent: bool) -> What {
    let line = |key: &str, max: usize| s(p, key).map(|text| one_line(text, max));
    let task = || (s(p, "task_id").map(str::to_string), line("task_subject", 80));
    match event {
        "SessionStart" => match s(p, "source") {
            Some("compact") => What::CompactionFinished { restarted: true },
            source => What::Opened { fresh: matches!(source, Some("startup" | "clear")) },
        },
        "SessionEnd" => What::Closed,
        // Copilot CLI wakes the main agent with notifications, as prompts in tags.
        "UserPromptSubmit" => {
            let prompt = s(p, "prompt").unwrap_or_default();
            What::Prompted(one_line(prompt.trim_start().trim_start_matches("<system_notification>"), 80))
        }
        "PreToolUse" => What::ToolStarted(tool(p)),
        "PostToolUse" => What::ToolFinished(tool(p), result(p, false)),
        "PostToolUseFailure" => What::ToolFinished(tool(p), result(p, true)),
        "PermissionRequest" => What::Asked { line: format!("Allow? {}", describe_permission(p)), how: Asking::Itself },
        "PermissionDenied" => {
            let reason = s(p, "reason")
                .map(|r| one_line(r.trim().trim_start_matches('[').trim_end_matches(']'), 90))
                .filter(|r| !r.is_empty());
            What::Denied { what: describe_tool(p), reason }
        }
        "PreCompact" => What::CompactionStarted { manual: s(p, "trigger") == Some("manual") },
        "PostCompact" => What::CompactionFinished { restarted: false },
        "TaskCreated" => {
            let (id, subject) = task();
            What::TaskCreated { id, subject }
        }
        "TaskCompleted" => {
            let (id, subject) = task();
            What::TaskCompleted { id, subject }
        }
        // Copilot CLI sends Notification fields in camelCase.
        "Notification" => match any(p, &["notification_type", "notificationType"]).unwrap_or("") {
            "permission_prompt" => What::Asked { line: line("message", 80).unwrap_or_default(), how: Asking::Again },
            "elicitation_dialog" | "elicitation_url_dialog" | "agent_needs_input" => What::Asked {
                line: line("message", 80).unwrap_or_else(|| "Has a question".into()),
                how: Asking::Someone,
            },
            // Copilot CLI's agent_idle is about a background agent, and wakes the main one.
            "idle_prompt" => What::AtPrompt,
            _ => What::Other,
        },
        "SubagentStart" => What::SubagentStarted { kind: s(p, "agent_type").unwrap_or("").to_string() },
        "SubagentStop" => What::SubagentStopped { answer: line("last_assistant_message", 90) },
        "Stop" => What::Finished { answer: line("last_assistant_message", 90) },
        "StopFailure" => What::Failed {
            error: s(p, "error").unwrap_or("error").replace('_', " "),
            limit: (s(p, "error") == Some("rate_limit"))
                .then(|| any(p, &["last_assistant_message", "error_details"]).unwrap_or("").to_string()),
        },
        // Copilot CLI: only errors it cannot retry past end the turn.
        "ErrorOccurred" if p.get("recoverable").and_then(Value::as_bool) == Some(false) && !in_subagent => {
            let error = p.pointer("/error/message").and_then(Value::as_str).unwrap_or("error");
            What::Failed { error: one_line(error, 70), limit: None }
        }
        _ => What::Other,
    }
}

/// Id of the subagent and the task a tool's output names.
pub(super) fn made(p: &Value) -> (Option<String>, Option<String>) {
    let subagent = p.pointer("/tool_response/agentId").and_then(Value::as_str).map(|id| bare_agent_id(id).to_string());
    (subagent, p.pointer("/tool_response/task/id").and_then(id_str))
}
