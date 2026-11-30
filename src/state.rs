//! Session model: turns Claude Code and Copilot CLI hook events into a per session status.
//! Copilot CLI gets hooks registered under Claude style names, which makes it send Claude
//! style snake_case payloads, so both share one code path.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;

use crate::critters::Critter;
use crate::limits::{Hit, Limits};
use crate::pet::{Book, Moment, Pet};
use crate::repo::{self, Repo};
use crate::shell;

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
    /// iTerm2's `ITERM_SESSION_ID` (`w0t1p0:<uuid>`), to select the right tab and split.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub iterm_session_id: Option<String>,
    /// tmux's `TMUX` (`<socket>,<server pid>,<session>`) when the session runs inside tmux.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmux: Option<String>,
    /// tmux's `TMUX_PANE` (`%3`), the pane the session runs in.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tmux_pane: Option<String>,
}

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

/// How and when (millis) a session left the overlay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Exit {
    pub at: u64,
    /// Only hidden by the user, the agent is still running.
    pub dismissed: bool,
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

/// Where a task of the session's task list stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskState {
    #[default]
    Pending,
    Active,
    Done,
}

impl TaskState {
    fn parse(status: &str) -> Option<TaskState> {
        match status {
            "pending" => Some(TaskState::Pending),
            "in_progress" => Some(TaskState::Active),
            "completed" => Some(TaskState::Done),
            _ => None,
        }
    }
}

/// One entry of the session's task list (TaskCreate/TaskUpdate tools, or TodoWrite).
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Task {
    pub id: Option<String>,
    pub subject: String,
    /// What it reads like while in progress, e.g. "Running tests".
    pub active_form: Option<String>,
    pub state: TaskState,
}

impl Task {
    /// The line shown for it: the in progress wording while active, else the subject.
    pub fn label(&self) -> &str {
        match (&self.active_form, self.state) {
            (Some(a), TaskState::Active) => a,
            _ => &self.subject,
        }
    }
}

/// Task ids show up as "task-001" in hook events and maybe bare elsewhere; compare loosely.
fn same_task_id(a: &str, b: &str) -> bool {
    let norm = |id: &str| {
        let id = id.strip_prefix("task-").unwrap_or(id);
        let t = id.trim_start_matches('0');
        if t.is_empty() && !id.is_empty() { "0".to_string() } else { t.to_string() }
    };
    norm(a) == norm(b)
}

/// A tool call the auto mode classifier refused; Claude carries on without it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Denial {
    /// The call, e.g. "Bash · rm -rf build".
    pub what: String,
    /// The classifier's verdict, brackets dropped.
    pub reason: Option<String>,
    pub at: u64,
}

/// Denials kept per turn.
const DENIALS_MAX: usize = 20;

/// Context compaction in progress.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Compaction {
    /// `/compact` rather than automatic.
    pub manual: bool,
    /// Status, activity and seen flag to go back to, when compaction started outside a turn.
    pub before: Option<(Status, String, bool)>,
}

/// Give up on a compaction that never reported back (blocked by another hook) after this long.
const COMPACT_STALE_MS: u64 = 10 * 60_000;

const TITLE_MAX: usize = 60;

/// How far back to look for a title in a transcript not read before. Claude Code repeats it now
/// and then, but one long turn can write megabytes in between.
const TITLE_BACKLOG: u64 = 16 * 1024 * 1024;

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
    /// The session's task list, kept across turns until every task is done.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub tasks: Vec<Task>,
    /// Tool calls auto mode refused this turn, oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub denials: Vec<Denial>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub compacting: Option<Compaction>,
    /// Working, but nothing happened for a while (no hook event, no transcript write): unix
    /// millis of the last sign of life. Possibly stuck; see `State::check_quiet`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub quiet_since: Option<u64>,
    /// Its critter's mood and belly.
    #[serde(default)]
    pub pet: Pet,
    /// Its species and accessory, once critters are on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub critter: Option<Critter>,
    /// Folder the main agent last worked in (edited a file, or took its shell to a worktree), when
    /// it is in `cwd`'s repository: sessions often stay in the main checkout while working in a
    /// worktree.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub edits: Option<String>,
    /// Branch of the worktree it works in, kept when that is merged and cleaned up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub feature: Option<String>,
    /// Checkouts it and its subagents edited files in this turn, by git directory.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub wrote: Vec<String>,
    /// Branch it works on, filled in for the panel while that shows branches.
    #[serde(skip)]
    pub branch: Option<String>,
    /// On the copy that is drawn: what another session editing the same checkout is called.
    #[serde(skip)]
    pub shares: Option<String>,
    /// Set on the copy that plays its goodbye once it left the overlay.
    #[serde(skip)]
    pub left: Option<Exit>,
    /// Where `title` comes from, see `State::check_titles`.
    #[serde(skip)]
    pub titles: Titles,
}

/// Names a session's transcript gave it, the way Claude Code titles its terminal tab.
#[derive(Clone, Debug, Default)]
pub struct Titles {
    /// Transcript read so far, and up to which byte.
    path: String,
    pos: u64,
    /// Given by the user (`/rename`), wins over the generated one.
    custom: Option<String>,
    generated: Option<String>,
}

impl Titles {
    /// Read what was added to the transcript at `path` since the last time.
    fn read(&mut self, path: &str) -> Option<()> {
        use std::io::{Read, Seek, SeekFrom};
        let len = std::fs::metadata(path).ok()?.len();
        if self.path != path || len < self.pos {
            *self = Titles { path: path.to_string(), pos: len.saturating_sub(TITLE_BACKLOG), ..Titles::default() };
        }
        if len == self.pos {
            return None;
        }
        let mut f = std::fs::File::open(path).ok()?;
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
            let title = |key| s(&v, key).map(|t| one_line(t, TITLE_MAX)).filter(|t| !t.is_empty());
            match s(&v, "type") {
                Some("custom-title") => self.custom = title("customTitle"),
                Some("ai-title") => self.generated = title("aiTitle"),
                _ => {}
            }
        }
        Some(())
    }
}

impl Session {
    pub fn project(&self) -> String {
        Path::new(&self.cwd)
            .file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| self.cwd.clone())
    }

    /// Branch checked out where it works, or in its folder. When its worktree is gone, the branch
    /// that was there.
    pub fn find_branch(&self) -> Option<String> {
        let edits = self.edits.as_ref().map(Path::new);
        if self.feature.is_some() && !edits.is_some_and(repo::in_worktree) {
            return self.feature.clone();
        }
        edits.and_then(repo::branch).or_else(|| repo::branch(Path::new(&self.cwd)))
    }

    /// Follow the main agent into other worktrees of its repository: by the files it edits, and by
    /// where its shell commands go.
    fn track_work(&mut self, p: &Value) {
        let input = &p["tool_input"];
        let cwd = Path::new(&self.cwd);
        let dir = match s(p, "tool_name") {
            Some("Edit" | "Write" | "MultiEdit" | "NotebookEdit") => {
                let file = s(input, "file_path").or_else(|| s(input, "notebook_path")).or_else(|| s(input, "path"));
                file.and_then(|f| cwd.join(f).parent().map(Path::to_path_buf))
            }
            Some("Bash" | "bash") => {
                // Commands in the main checkout mostly look around or merge.
                let visits = shell::visits(s(input, "command").unwrap_or(""), cwd, &crate::config::home());
                visits.into_iter().rev().find(|d| d.is_dir() && repo::in_worktree(d))
            }
            _ => None,
        };
        let Some(dir) = dir else { return };
        // Notes elsewhere say nothing about the branch.
        if Repo::of(&dir).key == Repo::of(cwd).key {
            self.feature = if repo::in_worktree(&dir) { repo::branch(&dir) } else { None };
            self.edits = Some(dir.to_string_lossy().into_owned());
        }
    }

    /// Remember the checkout a file was edited in, by the main agent or a subagent.
    fn track_writes(&mut self, p: &Value) {
        let Some("Edit" | "Write" | "MultiEdit" | "NotebookEdit") = s(p, "tool_name") else { return };
        let input = &p["tool_input"];
        let file = s(input, "file_path").or_else(|| s(input, "notebook_path")).or_else(|| s(input, "path"));
        let Some(file) = file else { return };
        let file = Path::new(s(p, "cwd").unwrap_or(&self.cwd)).join(file);
        let Some(git) = file.parent().and_then(repo::checkout) else { return };
        let git = std::fs::canonicalize(&git).unwrap_or(git).to_string_lossy().into_owned();
        if !self.wrote.contains(&git) {
            self.wrote.push(git);
        }
    }

    /// Both are in the middle of a turn that edits the same checkout.
    pub fn edits_with(&self, other: &Session) -> bool {
        let at_it = |s: &Session| matches!(s.status, Status::Working | Status::NeedsInput) && s.left.is_none();
        at_it(self) && at_it(other) && self.wrote.iter().any(|w| other.wrote.contains(w))
    }

    fn forget_work(&mut self) {
        self.edits = None;
        self.feature = None;
    }

    /// The user opened this session. Once its turn is over, its denials have been looked at too.
    pub fn mark_seen(&mut self) {
        self.seen = true;
        if self.status != Status::Working {
            self.denials.clear();
        }
    }

    pub fn running_subagents(&self) -> usize {
        self.subagents.iter().filter(|a| a.running()).count()
    }

    /// The main turn ended and only background agents are left working.
    pub fn awaiting_background(&self) -> bool {
        self.status == Status::Working && self.running_subagents() > 0 && is_background_line(&self.activity)
    }

    /// (done, total) of the task list, when there is one.
    pub fn task_progress(&self) -> Option<(usize, usize)> {
        if self.tasks.is_empty() {
            return None;
        }
        let done = self.tasks.iter().filter(|t| t.state == TaskState::Done).count();
        Some((done, self.tasks.len()))
    }

    /// The task being worked on, else the next one up.
    pub fn current_task(&self) -> Option<&Task> {
        self.tasks
            .iter()
            .find(|t| t.state == TaskState::Active)
            .or_else(|| self.tasks.iter().find(|t| t.state == TaskState::Pending))
    }

    fn task_index(&self, id: Option<&str>, subject: Option<&str>) -> Option<usize> {
        self.tasks
            .iter()
            .position(|t| matches!((id, t.id.as_deref()), (Some(a), Some(b)) if same_task_id(a, b)))
            .or_else(|| {
                let subject = subject?;
                self.tasks.iter().position(|t| t.subject == subject && (id.is_none() || t.id.is_none()))
            })
    }

    fn task_mut(&mut self, id: Option<&str>, subject: Option<&str>) -> Option<&mut Task> {
        let i = self.task_index(id, subject)?;
        self.tasks.get_mut(i)
    }

    /// Add a task, or fill in what a second report of the same one knows.
    fn upsert_task(&mut self, id: Option<&str>, subject: Option<&str>, active_form: Option<&str>) {
        let Some(subject) = subject.map(|t| one_line(t, 80)) else { return };
        let i = self.task_index(id, Some(&subject)).unwrap_or_else(|| {
            self.tasks.push(Task { subject: subject.clone(), ..Task::default() });
            self.tasks.len() - 1
        });
        let task = &mut self.tasks[i];
        if task.id.is_none() {
            task.id = id.map(str::to_string);
        }
        if let Some(a) = active_form {
            task.active_form = Some(one_line(a, 80));
        }
    }

    /// Follow the task tools: TaskCreate/TaskUpdate one task at a time, TodoWrite the whole list.
    fn track_task_tool(&mut self, p: &Value) {
        let input = &p["tool_input"];
        match s(p, "tool_name") {
            Some("TaskCreate") => {
                let id = p.pointer("/tool_response/task/id").and_then(id_str);
                let subject = s(input, "subject").or_else(|| p.pointer("/tool_response/task/subject").and_then(Value::as_str));
                let active = s(input, "activeForm").or_else(|| s(input, "active_form"));
                self.upsert_task(id.as_deref(), subject, active);
            }
            Some("TaskUpdate") => {
                let id = ["taskId", "id", "task_id"].iter().find_map(|k| input.get(*k).and_then(id_str));
                let Some(id) = id else { return };
                if s(input, "status") == Some("deleted") {
                    self.tasks.retain(|t| !t.id.as_deref().is_some_and(|b| same_task_id(&id, b)));
                    return;
                }
                let Some(task) = self.task_mut(Some(&id), None) else { return };
                if let Some(state) = s(input, "status").and_then(TaskState::parse) {
                    task.state = state;
                }
                if let Some(subject) = s(input, "subject") {
                    task.subject = one_line(subject, 80);
                }
                if let Some(a) = s(input, "activeForm").or_else(|| s(input, "active_form")) {
                    task.active_form = Some(one_line(a, 80));
                }
            }
            Some("TodoWrite") => {
                let Some(todos) = input.get("todos").and_then(Value::as_array) else { return };
                self.tasks = todos
                    .iter()
                    .filter_map(|t| {
                        Some(Task {
                            id: t.get("id").and_then(id_str),
                            subject: one_line(s(t, "content").or_else(|| s(t, "subject"))?, 80),
                            active_form: s(t, "activeForm").map(|a| one_line(a, 80)),
                            state: s(t, "status").and_then(TaskState::parse).unwrap_or_default(),
                        })
                    })
                    .collect();
            }
            _ => {}
        }
    }

    /// Leave compaction: back to how things were if it ran outside a turn.
    fn finish_compaction(&mut self, now: u64) {
        let Some(c) = self.compacting.take() else { return };
        match c.before {
            Some((status, activity, seen)) => {
                if self.status != status {
                    self.since = now;
                }
                self.status = status;
                self.activity = if c.manual { "Context compacted".into() } else { activity };
                self.seen = seen || c.manual;
            }
            None => self.activity = "Thinking".into(),
        }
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

/// An id given as a string or a number.
fn id_str(v: &Value) -> Option<String> {
    match v {
        Value::String(s) if !s.is_empty() => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        _ => None,
    }
}

fn is_agent_tool(p: &Value) -> bool {
    matches!(s(p, "tool_name"), Some("Agent" | "Task"))
}

/// A status change worth alerting on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Alert {
    /// Permission prompt or question.
    NeedsInput,
    Done,
    Failed,
}

#[derive(Default, Serialize, Deserialize)]
pub struct State {
    pub sessions: BTreeMap<String, Session>,
    /// Plan usage, shared by all sessions of the account.
    #[serde(default)]
    pub limits: Limits,
    /// Critters of earlier sessions, to give a resumed one its own back.
    #[serde(skip)]
    pub book: Book,
}

/// PostCompact and SessionStart both report the same compaction; burp once.
const BURP_MS: u64 = 10_000;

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

/// A tool call the user is asked about: for a described command the command as well.
fn describe_permission(payload: &Value) -> String {
    let short = describe_tool(payload);
    let input = payload.get("tool_input").cloned().unwrap_or(Value::Null);
    match (s(payload, "tool_name"), s(&input, "description"), s(&input, "command")) {
        (Some("Bash"), Some(d), Some(cmd)) if !d.trim().is_empty() => format!("{short}: {}", one_line(cmd, 160)),
        _ => short,
    }
}

/// Copilot CLI's Notification payload names the session `sessionId`, the other hooks `session_id`.
pub fn session_id(p: &Value) -> Option<&str> {
    s(p, "session_id").or_else(|| s(p, "sessionId"))
}

impl State {
    /// Apply one hook event. Returns an alert when a session newly needs the user.
    pub fn apply(&mut self, msg: HookMsg) -> Option<Alert> {
        let p = &msg.payload;
        let event = s(p, "hook_event_name")?.to_string();
        let id = session_id(p)?.to_string();
        let now = msg.ts;

        if event == "SessionEnd" {
            self.sessions.remove(&id);
            return None;
        }

        // A new job (startup, /clear) gets a new critter; a resumed one its own back.
        let new_job = event == "SessionStart" && matches!(s(p, "source"), Some("startup" | "clear"));
        let known = self.sessions.contains_key(&id);
        let kept = if known || new_job { None } else { self.book.get(&id) };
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
            tasks: Vec::new(),
            denials: Vec::new(),
            compacting: None,
            quiet_since: None,
            pet: kept.map(|k| k.pet).unwrap_or_default(),
            critter: None,
            edits: None,
            feature: None,
            wrote: Vec::new(),
            branch: None,
            left: None,
            shares: None,
            titles: Titles::default(),
        });
        if new_job {
            sess.pet = Pet::default();
            sess.forget_work();
        }
        sess.last_event = now;
        sess.quiet_since = None;
        sess.prune_subagents(now);
        if let Some(cwd) = s(p, "cwd") {
            // Subagents may report a different cwd (worktrees), keep the main one.
            if p.get("agent_id").is_none() {
                if sess.cwd != cwd && repo::checkout(Path::new(&sess.cwd)) != repo::checkout(Path::new(cwd)) {
                    // Moving to another checkout says more than where it worked before.
                    sess.forget_work();
                }
                sess.cwd = cwd.to_string();
            }
        }
        if let Some(t) = s(p, "transcript_path")
            && p.get("agent_id").is_none() {
                sess.transcript = Some(t.to_string());
            }
        if let Some(t) = s(p, "session_title") {
            let title = one_line(t, TITLE_MAX);
            sess.titles.custom = Some(title.clone());
            sess.title = Some(title);
        }
        if msg.origin.agent_pid.is_some() {
            sess.origin = msg.origin.clone();
        }

        let in_subagent = p.get("agent_id").is_some();
        let prev = sess.status;
        let prev_since = sess.since;
        let set = |sess: &mut Session, status: Status, activity: String| {
            if sess.status != status {
                sess.since = now;
                sess.seen = false;
            }
            sess.status = status;
            sess.activity = activity;
            sess.limited = false;
            sess.limit_pending = false;
            sess.compacting = None;
        };

        match event.as_str() {
            "SessionStart" => {
                if s(p, "source") == Some("compact") {
                    // Compaction is over (PostCompact may come first, or not at all).
                    if now.saturating_sub(sess.pet.burped) > BURP_MS {
                        sess.pet.burp(now);
                    }
                    sess.finish_compaction(now);
                    return None;
                } else {
                    sess.clear_subagents();
                    sess.tasks.clear();
                    sess.denials.clear();
                    sess.wrote.clear();
                    set(sess, Status::Idle, "Ready".into());
                }
            }
            "UserPromptSubmit" => {
                sess.clear_subagents();
                sess.denials.clear();
                sess.wrote.clear();
                if sess.task_progress().is_some_and(|(done, total)| done == total) {
                    sess.tasks.clear();
                }
                let prompt = s(p, "prompt").map(|t| one_line(t, 80)).unwrap_or_default();
                set(sess, Status::Working, format!("Thinking · {prompt}"));
            }
            "PreToolUse" => {
                let what = describe_tool(p);
                if let Some(aid) = agent_id(p)
                    && let Some(a) = sess.subagents.iter_mut().find(|a| a.id == aid && a.running()) {
                        a.activity = what.clone();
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
                if event == "PostToolUse" {
                    sess.track_task_tool(p);
                    sess.track_writes(p);
                }
                // A failed edit changed nothing, a failed command still says where.
                if !in_subagent && (event == "PostToolUse" || matches!(s(p, "tool_name"), Some("Bash" | "bash"))) {
                    sess.track_work(p);
                }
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
                set(sess, Status::NeedsInput, format!("Allow? {}", describe_permission(p)));
            }
            "PermissionDenied" => {
                // Auto mode refused a call; Claude goes on without it, so the status stays.
                let reason = s(p, "reason")
                    .map(|r| one_line(r.trim().trim_start_matches('[').trim_end_matches(']'), 90))
                    .filter(|r| !r.is_empty());
                sess.denials.push(Denial { what: describe_tool(p), reason, at: now });
                if sess.denials.len() > DENIALS_MAX {
                    sess.denials.remove(0);
                }
            }
            "PreCompact" | "PostCompact" if in_subagent => {}
            "PreCompact" => {
                let manual = s(p, "trigger") == Some("manual");
                let before = (sess.status != Status::Working).then(|| (sess.status, sess.activity.clone(), sess.seen));
                let what = if manual { "Compacting context" } else { "Compacting context · auto" };
                set(sess, Status::Working, what.into());
                sess.compacting = Some(Compaction { manual, before });
            }
            "PostCompact" => {
                // No alert: going back to Done after compacting while idle is not news.
                sess.pet.burp(now);
                sess.finish_compaction(now);
                return None;
            }
            "TaskCreated" => {
                sess.upsert_task(s(p, "task_id"), s(p, "task_subject"), None);
            }
            "TaskCompleted" => {
                if let Some(task) = sess.task_mut(s(p, "task_id"), s(p, "task_subject")) {
                    task.state = TaskState::Done;
                }
            }
            // Copilot CLI sends Notification fields in camelCase (notificationType).
            "Notification" => match s(p, "notification_type").or_else(|| s(p, "notificationType")).unwrap_or("") {
                "permission_prompt" if sess.status != Status::NeedsInput => {
                    let m = s(p, "message").map(|m| one_line(m, 80)).unwrap_or_default();
                    set(sess, Status::NeedsInput, m);
                }
                "elicitation_dialog" | "elicitation_url_dialog" | "agent_needs_input" => {
                    let m = s(p, "message")
                        .map(|m| one_line(m, 80))
                        .unwrap_or_else(|| "Has a question".into());
                    set(sess, Status::NeedsInput, m);
                }
                // Copilot CLI says agent_idle.
                // Claude is waiting on the prompt. Fixes up missed Stop (interrupts).
                "idle_prompt" | "agent_idle" if sess.status == Status::Working && sess.running_subagents() == 0 => {
                    set(sess, Status::Done, "Waiting for you".into());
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
            // Copilot CLI: only errors it cannot retry past end the turn.
            "ErrorOccurred" if p.get("recoverable").and_then(Value::as_bool) == Some(false) && !in_subagent => {
                let err = p.pointer("/error/message").and_then(Value::as_str).unwrap_or("error");
                set(sess, Status::Error, format!("Failed · {}", one_line(err, 70)));
            }
            _ => {}
        }

        let now_status = sess.status;
        match (event.as_str(), now_status) {
            ("Stop", Status::Done) if prev != Status::Done => {
                let all_done = sess.task_progress().is_some_and(|(done, total)| done == total);
                sess.pet.feel(if all_done { Moment::Treat } else { Moment::Meal }, now);
            }
            ("PermissionDenied", _) => sess.pet.feel(Moment::Denied, now),
            (_, Status::Error) if prev != Status::Error && !sess.limited && !sess.limit_pending => {
                sess.pet.feel(Moment::Failed, now);
            }
            (_, Status::Working) if prev == Status::NeedsInput && !in_subagent => {
                sess.pet.feel(Moment::Answered(now.saturating_sub(prev_since)), now);
            }
            _ => {}
        }
        if now_status != prev {
            match now_status {
                Status::NeedsInput => return Some(Alert::NeedsInput),
                Status::Error => return Some(Alert::Failed),
                Status::Done => return Some(Alert::Done),
                _ => {}
            }
        }
        None
    }

    /// Note how much of its context window a session uses. Returns true when that changed.
    pub fn set_context(&mut self, id: &str, used: u8) -> bool {
        let Some(sess) = self.sessions.get_mut(id) else { return false };
        let changed = sess.pet.context != Some(used);
        sess.pet.context = Some(used);
        changed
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
            if sess.compacting.is_some() && now.saturating_sub(sess.last_event) > COMPACT_STALE_MS {
                sess.finish_compaction(now);
                changed = true;
                continue;
            }
            let Some(path) = &sess.transcript else { continue };
            if transcript_ends_interrupted(path) {
                sess.status = Status::Idle;
                sess.activity = "Interrupted".into();
                sess.since = now;
                sess.compacting = None;
                sess.clear_subagents();
                changed = true;
            }
        }
        changed
    }

    /// Mark working sessions that showed no sign of life (hook event or transcript write) for
    /// `after` ms as quiet, and clear the mark once they move again. `after` 0 turns it off.
    pub fn check_quiet(&mut self, now: u64, after: u64) -> bool {
        let mut changed = false;
        for sess in self.sessions.values_mut() {
            let quiet = if after == 0 || sess.status != Status::Working {
                None
            } else {
                let wrote = sess.transcript.as_deref().and_then(modified_ms).unwrap_or(0);
                let last = sess.last_event.max(wrote);
                (now.saturating_sub(last) >= after).then_some(last)
            };
            if quiet != sess.quiet_since {
                sess.quiet_since = quiet;
                changed = true;
            }
        }
        changed
    }

    /// Pick up session titles from the transcripts; hooks rarely carry them.
    pub fn check_titles(&mut self) -> bool {
        let mut changed = false;
        for sess in self.sessions.values_mut() {
            let Some(path) = &sess.transcript else { continue };
            if sess.titles.read(path).is_none() {
                continue;
            }
            let found = sess.titles.custom.as_ref().or(sess.titles.generated.as_ref());
            if found.is_some() && sess.title.as_ref() != found {
                sess.title = found.cloned();
                changed = true;
            }
        }
        changed
    }
}

/// When a file was last written, in unix millis.
fn modified_ms(path: &str) -> Option<u64> {
    let t = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(t.duration_since(std::time::UNIX_EPOCH).ok()?.as_millis() as u64)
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
        HookMsg { origin: Origin::default(), payload, ts, takes_messages: false }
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
    fn branch_follows_edits_into_worktrees() {
        let t = std::env::temp_dir().join(format!("agentimals-branch-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (main, wt, other) = (t.join("app"), t.join("app-task"), t.join("other"));
        let wt_git = main.join(".git/worktrees/task");
        for d in [&wt_git, &wt, &other.join(".git")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(main.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(other.join(".git/HEAD"), "ref: refs/heads/other\n").unwrap();
        std::fs::write(wt_git.join("HEAD"), "ref: refs/heads/task\n").unwrap();
        std::fs::write(wt_git.join("commondir"), "../..\n").unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", wt_git.display())).unwrap();

        let mut st = State::default();
        let mut edit = |file: std::path::PathBuf, cwd: &Path, agent: Option<&str>| {
            let mut p = json!({"cwd": cwd, "tool_name": "Edit", "tool_input": {"file_path": file}});
            if let Some(a) = agent {
                p["agent_id"] = a.into();
            }
            ev(&mut st, "PostToolUse", p, 1);
            st.sessions["s1"].find_branch()
        };
        assert_eq!(edit(main.join("a.rs"), &main, None).as_deref(), Some("main"));
        // A new folder in the worktree, not there yet when asked.
        assert_eq!(edit(wt.join("src/new/a.rs"), &main, None).as_deref(), Some("task"));
        // Other repositories and subagents do not move it.
        assert_eq!(edit(other.join("a.rs"), &main, None).as_deref(), Some("task"));
        assert_eq!(edit(main.join("a.rs"), &main, Some("x")).as_deref(), Some("task"));
        // Moving to another folder does.
        assert_eq!(edit(wt.join("a.rs"), &other, None).as_deref(), Some("other"));
        assert_eq!(edit(wt.join("a.rs"), &main, None).as_deref(), Some("task"));
        // The worktree was cleaned up: still what the session worked on.
        std::fs::remove_dir_all(&wt).unwrap();
        assert_eq!(st.sessions["s1"].find_branch().as_deref(), Some("task"));
        // A new job starts over.
        ev(&mut st, "SessionStart", json!({"source": "clear", "cwd": main}), 2);
        assert_eq!(st.sessions["s1"].edits, None);
        assert_eq!(st.sessions["s1"].find_branch().as_deref(), Some("main"));
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn a_turn_remembers_the_checkouts_it_edits() {
        let t = std::env::temp_dir().join(format!("agentimals-wrote-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (main, wt) = (t.join("app"), t.join("app-task"));
        let wt_git = main.join(".git/worktrees/task");
        for d in [&wt_git, &wt] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(wt_git.join("commondir"), "../..\n").unwrap();
        std::fs::write(wt.join(".git"), format!("gitdir: {}\n", wt_git.display())).unwrap();
        let git = |d: &Path| std::fs::canonicalize(d).unwrap().to_string_lossy().into_owned();

        let mut st = State::default();
        let mut tool = |event: &str, name: &str, input: Value, agent: Option<&str>| {
            let mut p = json!({"cwd": main, "tool_name": name, "tool_input": input});
            if let Some(a) = agent {
                p["agent_id"] = a.into();
            }
            ev(&mut st, event, p, 1);
            st.sessions["s1"].wrote.clone()
        };
        // Looking around, failing and writing outside of git leave no trace.
        assert!(tool("PostToolUse", "Read", json!({"file_path": main.join("a.rs")}), None).is_empty());
        assert!(tool("PostToolUse", "Bash", json!({"command": format!("cd {} && cargo test", wt.display())}), None).is_empty());
        assert!(tool("PostToolUseFailure", "Edit", json!({"file_path": main.join("a.rs")}), None).is_empty());
        assert!(tool("PostToolUse", "Write", json!({"file_path": t.join("notes.md")}), None).is_empty());
        assert_eq!(tool("PostToolUse", "Edit", json!({"file_path": "src/a.rs"}), None), [git(&main.join(".git"))]);
        assert_eq!(tool("PostToolUse", "Write", json!({"file_path": main.join("b.rs")}), None).len(), 1);
        // What its subagents edit counts too.
        assert_eq!(tool("PostToolUse", "Edit", json!({"file_path": wt.join("new/a.rs")}), Some("x")).len(), 2);
        // The next turn starts over.
        ev(&mut st, "UserPromptSubmit", json!({"cwd": main, "prompt": "go on"}), 2);
        assert!(st.sessions["s1"].wrote.is_empty());
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn branch_follows_bash_into_worktrees() {
        let t = std::env::temp_dir().join(format!("agentimals-bash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&t);
        let (main, other) = (t.join("app"), t.join("other"));
        for d in [main.join("src"), main.join(".git"), other.join(".git")] {
            std::fs::create_dir_all(d).unwrap();
        }
        std::fs::write(main.join(".git/HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(other.join(".git/HEAD"), "ref: refs/heads/other\n").unwrap();
        // One beside the checkout, one inside it.
        let (one, two) = (t.join("app-one"), main.join(".worktrees/two"));
        for (name, wt) in [("one", &one), ("two", &two)] {
            let git = main.join(".git/worktrees").join(name);
            std::fs::create_dir_all(&git).unwrap();
            std::fs::create_dir_all(wt).unwrap();
            std::fs::write(git.join("HEAD"), format!("ref: refs/heads/{name}\n")).unwrap();
            std::fs::write(git.join("commondir"), "../..\n").unwrap();
            std::fs::write(wt.join(".git"), format!("gitdir: {}\n", git.display())).unwrap();
        }

        let mut st = State::default();
        let mut run = |event: &str, command: &str, cwd: &Path| {
            let p = json!({"cwd": cwd, "tool_name": "Bash", "tool_input": {"command": command}});
            ev(&mut st, event, p, 1);
            st.sessions["s1"].find_branch().unwrap_or_default()
        };
        assert_eq!(run("PostToolUse", "cargo test", &main), "main");
        assert_eq!(run("PostToolUse", "cd ../app-one && sed -i s/a/b/ x", &main), "one");
        // Looking at the main checkout or another repository is not work there.
        assert_eq!(run("PostToolUse", "cd ../app && git log", &main), "one");
        assert_eq!(run("PostToolUse", "cd ../other && ls", &main), "one");
        // Nor is a subfolder another checkout.
        assert_eq!(run("PostToolUse", "ls", &main.join("src")), "one");
        // Failing commands went there too.
        assert_eq!(run("PostToolUseFailure", "cd .worktrees/two && cargo test", &main), "two");
        std::fs::remove_dir_all(&two).unwrap();
        assert_eq!(run("PostToolUse", "git status", &main), "two");
        assert_eq!(run("PostToolUse", "cd ../app-one && ls", &main), "one");
        assert_eq!(run("PostToolUse", "ls", &other), "other");
        let _ = std::fs::remove_dir_all(t);
    }

    #[test]
    fn critter_feels_what_happens() {
        use crate::pet::Mood;
        let cheer = |st: &State, t| st.sessions["s1"].pet.cheer(t);
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
        let start = cheer(&st, 1_000);
        ev(&mut st, "Stop", json!({}), 2_000);
        let fed = cheer(&st, 2_000);
        assert!(fed > start);
        // A question answered right away is nice, one answered late costs nothing.
        ev(&mut st, "PermissionRequest", json!({"tool_name": "Bash"}), 3_000);
        ev(&mut st, "PostToolUse", json!({"tool_name": "Bash"}), 5_000);
        assert!(cheer(&st, 5_000) > fed);
        let before = st.sessions["s1"].pet;
        ev(&mut st, "PermissionRequest", json!({"tool_name": "Bash"}), 6_000);
        ev(&mut st, "PostToolUse", json!({"tool_name": "Bash"}), 6_000 + 3_600_000);
        assert_eq!(st.sessions["s1"].pet, before);
        let t = 4_000_000;
        ev(&mut st, "StopFailure", json!({"error": "server_error"}), t);
        assert_eq!(st.sessions["s1"].pet.mood(t), Mood::Grumpy);
    }

    #[test]
    fn rate_limit_is_not_the_critters_fault() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
        let before = st.sessions["s1"].pet;
        ev(&mut st, "StopFailure", json!({"error": "rate_limit"}), 2_000);
        assert_eq!(st.sessions["s1"].pet, before);
    }

    #[test]
    fn compaction_empties_the_belly_once() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
        assert!(st.set_context("s1", 90));
        assert!(!st.set_context("s1", 90));
        assert!(!st.set_context("nobody", 90));
        ev(&mut st, "PreCompact", json!({"trigger": "auto"}), 2_000);
        assert_eq!(st.sessions["s1"].pet.context, Some(90));
        ev(&mut st, "PostCompact", json!({}), 3_000);
        assert_eq!(st.sessions["s1"].pet.context, None);
        st.set_context("s1", 12);
        ev(&mut st, "SessionStart", json!({"source": "compact"}), 3_500);
        assert_eq!((st.sessions["s1"].pet.context, st.sessions["s1"].pet.burped), (Some(12), 3_000));
    }

    #[test]
    fn resumed_session_gets_its_critter_back() {
        let mut st = State::default();
        ev(&mut st, "SessionStart", json!({"source": "startup"}), 1_000);
        ev(&mut st, "Stop", json!({}), 2_000);
        let pet = st.sessions["s1"].pet;
        st.book.keep("s1", pet, 2_000);
        ev(&mut st, "SessionEnd", json!({}), 3_000);
        ev(&mut st, "SessionStart", json!({"source": "resume"}), 4_000);
        assert_eq!(st.sessions["s1"].pet, pet);
        // A fresh start under the same id does not.
        ev(&mut st, "SessionStart", json!({"source": "clear"}), 5_000);
        assert_eq!(st.sessions["s1"].pet, Pet::default());
    }

    #[test]
    fn quiet_working_session_is_marked_and_cleared() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
        ev(&mut st, "PreToolUse", json!({"tool_name": "Bash", "tool_input": {"description": "Build"}}), 2_000);
        let after = 10 * 60_000;
        assert!(!st.check_quiet(2_000 + after - 1, after));
        assert_eq!(st.sessions["s1"].quiet_since, None);
        assert!(st.check_quiet(2_000 + after, after));
        assert_eq!(st.sessions["s1"].quiet_since, Some(2_000));
        // Unchanged on the next check, then cleared by any event.
        assert!(!st.check_quiet(2_000 + after + 5_000, after));
        ev(&mut st, "PostToolUse", json!({"tool_name": "Bash"}), 2_000 + after + 6_000);
        assert_eq!(st.sessions["s1"].quiet_since, None);
    }

    #[test]
    fn quiet_check_skips_other_states_and_can_be_off() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1_000);
        assert!(!st.check_quiet(1_000 + 3_600_000, 0));
        ev(&mut st, "Stop", json!({}), 2_000);
        assert!(!st.check_quiet(2_000 + 3_600_000, 60_000));
        assert_eq!(st.sessions["s1"].quiet_since, None);
    }

    #[test]
    fn transcript_writes_count_as_signs_of_life() {
        let dir = std::env::temp_dir().join(format!("agentimals-quiet-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.jsonl");
        std::fs::write(&path, "{}\n").unwrap();
        let wrote = modified_ms(path.to_str().unwrap()).unwrap();
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path.to_str().unwrap()}), 1_000);
        // Hook events are old, but the transcript was written just now.
        assert!(!st.check_quiet(wrote + 1_000, 60_000));
        assert!(st.check_quiet(wrote + 60_000, 60_000));
        assert_eq!(st.sessions["s1"].quiet_since, Some(wrote));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn title_follows_the_transcript() {
        use std::io::Write;
        let dir = std::env::temp_dir().join(format!("agentimals-title-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("t.jsonl");
        let add = |text: &str| {
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(&path).unwrap();
            f.write_all(text.as_bytes()).unwrap();
        };
        add("{\"type\":\"user\",\"message\":{\"content\":\"hi\"}}\n");
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "transcript_path": path.to_str().unwrap()}), 1_000);
        let title = |st: &State| st.sessions["s1"].title.clone();
        assert!(!st.check_titles());
        assert_eq!(title(&st), None);

        add("{\"type\":\"ai-title\",\"aiTitle\":\"Fix the login\",\"sessionId\":\"s1\"}\n");
        assert!(st.check_titles());
        assert_eq!(title(&st).as_deref(), Some("Fix the login"));
        // Nothing new, or the same title again, changes nothing.
        assert!(!st.check_titles());
        add("{\"type\":\"ai-title\",\"aiTitle\":\"Fix the login\",\"sessionId\":\"s1\"}\n");
        assert!(!st.check_titles());

        // A line still being written waits for its end. Talking about titles sets none.
        add("{\"type\":\"user\",\"message\":{\"content\":\"ai-title\",\"aiTitle\":\"no\"}}\n{\"type\":\"custom-title\",");
        assert!(!st.check_titles());
        add("\"customTitle\":\"Renamed\",\"sessionId\":\"s1\"}\n");
        assert!(st.check_titles());
        assert_eq!(title(&st).as_deref(), Some("Renamed"));
        // The user's name wins over a newer generated one, until it is taken away.
        add("{\"type\":\"ai-title\",\"aiTitle\":\"Other\",\"sessionId\":\"s1\"}\n");
        assert!(!st.check_titles());
        add("{\"type\":\"custom-title\",\"customTitle\":\"\",\"sessionId\":\"s1\"}\n");
        assert!(st.check_titles());
        assert_eq!(title(&st).as_deref(), Some("Other"));

        // A title from a hook is the user's too.
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go", "session_title": "Hooked"}), 2_000);
        add("{\"type\":\"ai-title\",\"aiTitle\":\"Another\",\"sessionId\":\"s1\"}\n");
        assert!(!st.check_titles());
        assert_eq!(title(&st).as_deref(), Some("Hooked"));

        // Without the file the last title stays.
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!st.check_titles());
        assert_eq!(title(&st).as_deref(), Some("Hooked"));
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
        let dir = std::env::temp_dir().join(format!("agentimals-state-test-{}", std::process::id()));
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
        assert_eq!(a, Some(Alert::Failed));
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
        let path = transcript("lag.jsonl", std::slice::from_ref(&ok));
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
    fn copilot_notification_without_snake_case_session_id() {
        let mut st = State::default();
        ev(&mut st, "SessionStart", json!({"source": "new"}), 1);
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "run it"}), 2);
        let p = json!({"hook_event_name": "Notification", "sessionId": "s1", "cwd": "/home/x/proj",
            "notification_type": "permission_prompt", "message": "Run command: ls", "title": "Permission needed"});
        let a = st.apply(msg(p, 3));
        assert_eq!((a, st.sessions["s1"].status), (Some(Alert::NeedsInput), Status::NeedsInput));
    }

    #[test]
    fn copilot_notification_camel_case() {
        let mut st = State::default();
        ev(&mut st, "SessionStart", json!({"source": "new"}), 1);
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "run it"}), 2);
        let a = ev(&mut st, "Notification", json!({"notificationType": "permission_prompt", "message": "Allow bash?", "title": "Permission"}), 3);
        assert_eq!((a, st.sessions["s1"].status), (Some(Alert::NeedsInput), Status::NeedsInput));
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
    fn compaction_mid_turn_keeps_working() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        ev(&mut st, "PreCompact", json!({"trigger": "auto"}), 2);
        let s1 = &st.sessions["s1"];
        assert!(s1.compacting.is_some() && s1.status == Status::Working);
        assert_eq!(s1.activity, "Compacting context · auto");
        assert_eq!(ev(&mut st, "PostCompact", json!({"trigger": "auto"}), 3), None);
        let s1 = &st.sessions["s1"];
        assert!(s1.compacting.is_none() && s1.status == Status::Working && s1.activity == "Thinking");
        ev(&mut st, "SessionStart", json!({"source": "compact"}), 4);
        assert_eq!(st.sessions["s1"].status, Status::Working);
    }

    #[test]
    fn manual_compact_returns_to_done_without_alert() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        ev(&mut st, "Stop", json!({"last_assistant_message": "ok"}), 2);
        ev(&mut st, "PreCompact", json!({"trigger": "manual"}), 3);
        assert_eq!(st.sessions["s1"].status, Status::Working);
        // SessionStart(compact) may arrive before PostCompact; either one ends it.
        assert_eq!(ev(&mut st, "SessionStart", json!({"source": "compact"}), 4), None);
        assert_eq!(ev(&mut st, "PostCompact", json!({"trigger": "manual"}), 5), None);
        let s1 = &st.sessions["s1"];
        assert_eq!((s1.status, s1.activity.as_str(), s1.seen), (Status::Done, "Context compacted", true));
        assert!(s1.compacting.is_none());
    }

    #[test]
    fn stale_compaction_gives_up() {
        let mut st = State::default();
        ev(&mut st, "PreCompact", json!({"trigger": "auto"}), 1);
        assert!(!st.check_interrupts(1 + COMPACT_STALE_MS / 2));
        assert!(st.check_interrupts(2 + COMPACT_STALE_MS));
        assert_eq!(st.sessions["s1"].status, Status::Idle);
    }

    #[test]
    fn denials_collect_per_turn() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        ev(&mut st, "PreToolUse", json!({"tool_name": "Bash", "tool_input": {"command": "rm -rf /x"}}), 2);
        let a = ev(&mut st, "PermissionDenied", json!({"tool_name": "Bash", "tool_input": {"command": "rm -rf /x"},
            "reason": "[Irreversible Local Destruction]"}), 3);
        assert_eq!(a, None);
        let s1 = &st.sessions["s1"];
        assert_eq!(s1.status, Status::Working);
        assert_eq!((s1.denials[0].what.as_str(), s1.denials[0].reason.as_deref()),
            ("Bash · rm -rf /x", Some("Irreversible Local Destruction")));
        ev(&mut st, "Stop", json!({}), 4);
        assert_eq!(st.sessions["s1"].denials.len(), 1);
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "again"}), 5);
        assert!(st.sessions["s1"].denials.is_empty());
    }

    #[test]
    fn denials_clear_once_finished_turn_is_seen() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        ev(&mut st, "PermissionDenied", json!({"tool_name": "Bash", "tool_input": {"command": "rm -rf /x"}}), 2);
        // Looking while the turn still runs keeps them: more may come.
        st.sessions.get_mut("s1").unwrap().mark_seen();
        assert_eq!(st.sessions["s1"].denials.len(), 1);
        ev(&mut st, "Stop", json!({}), 3);
        st.sessions.get_mut("s1").unwrap().mark_seen();
        let s1 = &st.sessions["s1"];
        assert!(s1.seen && s1.denials.is_empty());
    }

    fn post(tool: &str, input: Value, response: Value) -> Value {
        json!({"tool_name": tool, "tool_input": input, "tool_response": response})
    }

    #[test]
    fn task_tools_track_progress() {
        let mut st = State::default();
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "go"}), 1);
        // The hook event and the tool result both report a new task; keep one.
        ev(&mut st, "TaskCreated", json!({"task_id": "task-001", "task_subject": "Write tests"}), 2);
        ev(&mut st, "PostToolUse", post("TaskCreate", json!({"subject": "Write tests", "activeForm": "Writing tests"}),
            json!({"task": {"id": "1", "subject": "Write tests"}})), 2);
        ev(&mut st, "PostToolUse", post("TaskCreate", json!({"subject": "Ship it"}),
            json!({"task": {"id": "2", "subject": "Ship it"}})), 3);
        let s1 = &st.sessions["s1"];
        assert_eq!(s1.task_progress(), Some((0, 2)));
        assert_eq!(s1.current_task().map(Task::label), Some("Write tests"));

        ev(&mut st, "PostToolUse", post("TaskUpdate", json!({"taskId": "1", "status": "in_progress"}), json!({})), 4);
        assert_eq!(st.sessions["s1"].current_task().map(Task::label), Some("Writing tests"));
        ev(&mut st, "TaskCompleted", json!({"task_id": "task-001", "task_subject": "Write tests"}), 5);
        assert_eq!(st.sessions["s1"].task_progress(), Some((1, 2)));
        assert_eq!(st.sessions["s1"].current_task().map(Task::label), Some("Ship it"));

        // Unfinished lists outlive the turn; a finished one goes with the next prompt.
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "more"}), 6);
        assert_eq!(st.sessions["s1"].task_progress(), Some((1, 2)));
        ev(&mut st, "PostToolUse", post("TaskUpdate", json!({"taskId": 2, "status": "completed"}), json!({})), 7);
        ev(&mut st, "UserPromptSubmit", json!({"prompt": "next"}), 8);
        assert!(st.sessions["s1"].tasks.is_empty());
    }

    #[test]
    fn deleted_task_drops_out() {
        let mut st = State::default();
        ev(&mut st, "TaskCreated", json!({"task_id": "7", "task_subject": "Oops"}), 1);
        ev(&mut st, "PostToolUse", post("TaskUpdate", json!({"taskId": "7", "status": "deleted"}), json!({})), 2);
        assert!(st.sessions["s1"].tasks.is_empty());
    }

    #[test]
    fn todo_write_replaces_list() {
        let mut st = State::default();
        let todos = json!({"todos": [
            {"content": "Read code", "status": "completed", "activeForm": "Reading code"},
            {"content": "Fix bug", "status": "in_progress", "activeForm": "Fixing bug"},
            {"content": "Test", "status": "pending", "activeForm": "Testing"}]});
        ev(&mut st, "PostToolUse", post("TodoWrite", todos, json!({})), 1);
        let s1 = &st.sessions["s1"];
        assert_eq!(s1.task_progress(), Some((1, 3)));
        assert_eq!(s1.current_task().map(Task::label), Some("Fixing bug"));
    }

    #[test]
    fn state_with_a_shape_from_older_versions_loads() {
        let old = json!({"sessions": {"s1": {"id": "s1", "cwd": "/x", "title": null, "status": "Working",
            "activity": "Edit", "origin": {"ancestors": []}, "transcript": null, "shape": "Star",
            "started": 1, "since": 1, "last_event": 1, "subagents": [], "seen": false}}});
        let st: State = serde_json::from_value(old).unwrap();
        assert!(st.sessions.contains_key("s1"));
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
