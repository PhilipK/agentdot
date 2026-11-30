//! Tool calls, as Claude Code and Copilot CLI spell them: what they say in a line, what they keep a
//! session busy with, and what it is followed by.

use super::hooks::made;
use super::{any, id_str, s};
use crate::session::event::{Action, Tool, ToolResult};
use crate::session::{Busy, Task, TaskChange, TaskState};
use crate::text::one_line;
use serde_json::Value;
use std::path::Path;

pub fn tool(p: &Value) -> Tool {
    Tool {
        use_id: s(p, "tool_use_id").map(str::to_string),
        line: describe_tool(p),
        busy: busy(pretty(s(p, "tool_name").unwrap_or("tool")).as_str()),
        action: action(p),
    }
}

pub fn result(p: &Value, failed: bool) -> ToolResult {
    let (subagent, task_id) = made(p);
    let task_subject = p.pointer("/tool_response/task/subject").and_then(Value::as_str).map(|t| one_line(t, 80));
    ToolResult { failed, subagent, task_id, task_subject }
}

/// What a tool keeps a session busy with.
pub fn busy(name: &str) -> Busy {
    match name.trim().to_ascii_lowercase().replace(['_', '-', ' '], "").as_str() {
        "" | "thinking" | "agent" | "task" => Busy::Think,
        "read" | "view" | "notebookread" | "cat" => Busy::Read,
        "grep" | "glob" | "ls" | "search" | "find" | "toolsearch" | "lsp" => Busy::Search,
        "edit" | "write" | "multiedit" | "notebookedit" | "create" | "strreplaceeditor" | "applypatch" => Busy::Write,
        "bash" | "powershell" | "shell" | "bashoutput" | "killshell" | "monitor" => Busy::Run,
        "webfetch" | "websearch" | "fetch" => Busy::Web,
        "todowrite" | "updatetodo" | "taskcreate" | "taskupdate" | "tasklist" | "exitplanmode" => Busy::Plan,
        _ => Busy::Tool,
    }
}

fn action(p: &Value) -> Action {
    let input = &p["tool_input"];
    let line = |v: &Value, keys: &[&str], max: usize| any(v, keys).map(|t| one_line(t, max));
    match s(p, "tool_name").unwrap_or("") {
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => Action::Edit(file(input).map(str::to_string)),
        "Bash" | "bash" => Action::Shell(s(input, "command").unwrap_or("").to_string()),
        "Agent" | "Task" => Action::Spawn {
            kind: any(input, &["subagent_type", "agent_type"]).unwrap_or("general-purpose").to_string(),
            description: line(input, &["description"], 60),
        },
        "TaskCreate" => Action::CreateTask {
            subject: line(input, &["subject"], 80),
            active_form: line(input, &["activeForm", "active_form"], 80),
        },
        "TaskUpdate" => {
            let Some(id) = ["taskId", "id", "task_id"].iter().find_map(|k| input.get(*k).and_then(id_str)) else {
                return Action::Other;
            };
            Action::ChangeTask(TaskChange {
                id,
                deleted: s(input, "status") == Some("deleted"),
                state: s(input, "status").and_then(TaskState::parse),
                subject: line(input, &["subject"], 80),
                active_form: line(input, &["activeForm", "active_form"], 80),
            })
        }
        "TodoWrite" => {
            let Some(todos) = input.get("todos").and_then(Value::as_array) else { return Action::Other };
            let task = |t: &Value| {
                Some(Task {
                    id: t.get("id").and_then(id_str),
                    subject: line(t, &["content", "subject"], 80)?,
                    active_form: line(t, &["activeForm"], 80),
                    state: s(t, "status").and_then(TaskState::parse).unwrap_or_default(),
                })
            };
            Action::SetTasks(todos.iter().filter_map(task).collect())
        }
        _ => Action::Other,
    }
}

/// The file a call is about.
fn file(input: &Value) -> Option<&str> {
    any(input, &["file_path", "notebook_path", "path"])
}

fn basename(p: &str) -> &str {
    Path::new(p).file_name().and_then(|s| s.to_str()).unwrap_or(p)
}

/// A tool's name without the MCP server it comes from.
fn pretty(name: &str) -> String {
    name.strip_prefix("mcp__")
        .map(|rest| rest.rsplit("__").next().unwrap_or(rest).replace('_', " "))
        .unwrap_or_else(|| name.to_string())
}

/// Short description of a tool call, e.g. "Bash · cargo build".
pub fn describe_tool(p: &Value) -> String {
    let name = s(p, "tool_name").unwrap_or("tool");
    let input = &p["tool_input"];
    let detail = match name {
        "Bash" => any(input, &["description", "command"]).map(|d| one_line(d, 80)),
        "Read" | "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => file(input).map(|p| basename(p).to_string()),
        "Grep" | "Glob" => s(input, "pattern").map(|p| one_line(p, 60)),
        "WebFetch" => s(input, "url").map(|u| {
            let rest = u.split("://").nth(1).unwrap_or(u);
            rest.split('/').next().unwrap_or(u).to_string()
        }),
        "WebSearch" => s(input, "query").map(|q| one_line(q, 60)),
        "Agent" | "Task" => s(input, "description").map(|d| one_line(d, 60)),
        "Skill" => s(input, "skill").map(str::to_string),
        _ => None,
    };
    match detail {
        Some(d) if !d.is_empty() => format!("{} · {d}", pretty(name)),
        _ => pretty(name),
    }
}

/// A tool call the user is asked about: for a described command the command as well.
pub fn describe_permission(p: &Value) -> String {
    let short = describe_tool(p);
    let input = &p["tool_input"];
    match (s(p, "tool_name"), s(input, "description"), s(input, "command")) {
        (Some("Bash"), Some(d), Some(cmd)) if !d.trim().is_empty() => format!("{short}: {}", one_line(cmd, 160)),
        _ => short,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn mcp_tool_names_are_short() {
        let p = json!({"tool_name": "mcp__claude_ai_Gmail__search_threads", "tool_input": {}});
        assert_eq!(describe_tool(&p), "search threads");
        assert_eq!(tool(&p).busy, Busy::Tool);
    }

    #[test]
    fn tools_keep_sessions_busy() {
        let all = [
            ("Thinking", Busy::Think),
            ("Read", Busy::Read),
            ("view", Busy::Read),
            ("Grep", Busy::Search),
            ("MultiEdit", Busy::Write),
            ("str_replace_editor", Busy::Write),
            ("Bash", Busy::Run),
            ("WebSearch", Busy::Web),
            ("TodoWrite", Busy::Plan),
            ("Agent", Busy::Think),
            ("linear list issues", Busy::Tool),
        ];
        for (name, what) in all {
            assert_eq!(busy(name), what, "{name}");
        }
    }
}
