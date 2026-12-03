//! What happens to sessions, whichever agent reports it. `agents` makes these out of hook payloads.

use super::{Alert, Busy, Origin, Task, TaskChange};

/// Something that happened to a session.
#[derive(Clone, Debug)]
pub struct Event {
    /// Session id.
    pub session: String,
    /// Unix millis.
    pub at: u64,
    pub origin: Origin,
    pub cwd: Option<String>,
    pub transcript: Option<String>,
    /// A title given by the user.
    pub title: Option<String>,
    /// The subagent it happened in, by id; none for the main agent.
    pub subagent: Option<String>,
    /// The session, or subagent of one, that started the subagent whose own session this is
    /// (Copilot CLI).
    pub parent: Option<String>,
    pub what: What,
}

#[derive(Clone, Debug)]
pub enum What {
    /// A session opened; `fresh` when it starts a new job rather than resuming one.
    Opened {
        fresh: bool,
    },
    Closed,
    /// The user sent a prompt.
    Prompted(String),
    ToolStarted(Tool),
    ToolFinished(Tool, ToolResult),
    /// Waits for the user, with a permission prompt or a question. `line` is what it asks.
    Asked {
        line: String,
        how: Asking,
    },
    /// Auto mode refused a tool call and carries on without it.
    Denied {
        what: String,
        reason: Option<String>,
    },
    CompactionStarted {
        manual: bool,
    },
    /// `restarted` when the session opening again tells.
    CompactionFinished {
        restarted: bool,
    },
    TaskCreated {
        id: Option<String>,
        subject: Option<String>,
    },
    TaskCompleted {
        id: Option<String>,
        subject: Option<String>,
    },
    /// Sits at its prompt.
    AtPrompt,
    SubagentStarted {
        kind: String,
    },
    SubagentStopped {
        answer: Option<String>,
    },
    /// The turn ended, with this last answer.
    Finished {
        answer: Option<String>,
    },
    /// The turn died. `limit` has what was said about a rate limit, if that is why.
    Failed {
        error: String,
        limit: Option<String>,
    },
    /// Nothing more than a sign of life.
    Other,
}

/// How a question was reported.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asking {
    /// By the agent that asks.
    Itself,
    /// Without saying which agent asks.
    Someone,
    /// As a reminder of one that may be known already, and knows less of it.
    Again,
}

/// A tool call.
#[derive(Clone, Debug)]
pub struct Tool {
    pub use_id: Option<String>,
    /// Short description, e.g. "Bash · cargo build".
    pub line: String,
    /// What the session is busy with while it runs.
    pub busy: Busy,
    pub action: Action,
}

/// What of a tool call the session is followed by.
#[derive(Clone, Debug)]
pub enum Action {
    /// Changes a file.
    Edit(Option<String>),
    /// Runs a shell command.
    Shell(String),
    /// Starts a subagent.
    Spawn {
        kind: String,
        description: Option<String>,
    },
    CreateTask {
        subject: Option<String>,
        active_form: Option<String>,
    },
    ChangeTask(TaskChange),
    /// Replaces the task list.
    SetTasks(Vec<Task>),
    Other,
}

#[derive(Clone, Debug, Default)]
pub struct ToolResult {
    pub failed: bool,
    /// Id of the subagent a spawn started.
    pub subagent: Option<String>,
    /// Id and subject of a task it made.
    pub task_id: Option<String>,
    pub task_subject: Option<String>,
}

impl Alert {
    /// The alert a session's new status calls for.
    pub(super) fn of(status: super::Status) -> Option<Alert> {
        match status {
            super::Status::NeedsInput => Some(Alert::NeedsInput),
            super::Status::Error => Some(Alert::Failed),
            super::Status::Done => Some(Alert::Done),
            super::Status::Idle | super::Status::Working => None,
        }
    }
}
