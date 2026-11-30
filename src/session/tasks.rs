//! A session's task list: TaskCreate/TaskUpdate one task at a time, TodoWrite the whole list.

use super::Session;
use serde::{Deserialize, Serialize};

/// Where a task of the session's task list stands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum TaskState {
    #[default]
    Pending,
    Active,
    Done,
}

impl TaskState {
    pub fn parse(status: &str) -> Option<TaskState> {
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

/// What an update says about a task.
#[derive(Clone, Debug, Default)]
pub struct TaskChange {
    pub id: String,
    pub deleted: bool,
    pub state: Option<TaskState>,
    pub subject: Option<String>,
    pub active_form: Option<String>,
}

impl Session {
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

    pub(super) fn task_mut(&mut self, id: Option<&str>, subject: Option<&str>) -> Option<&mut Task> {
        let i = self.task_index(id, subject)?;
        self.tasks.get_mut(i)
    }

    /// Add a task, or fill in what a second report of the same one knows.
    pub(super) fn upsert_task(&mut self, id: Option<&str>, subject: Option<&str>, active_form: Option<&str>) {
        let Some(subject) = subject else { return };
        let i = self.task_index(id, Some(subject)).unwrap_or_else(|| {
            self.tasks.push(Task { subject: subject.to_string(), ..Task::default() });
            self.tasks.len() - 1
        });
        let task = &mut self.tasks[i];
        if task.id.is_none() {
            task.id = id.map(str::to_string);
        }
        if let Some(a) = active_form {
            task.active_form = Some(a.to_string());
        }
    }

    pub(super) fn change_task(&mut self, change: &TaskChange) {
        if change.deleted {
            self.tasks.retain(|t| !t.id.as_deref().is_some_and(|b| same_task_id(&change.id, b)));
            return;
        }
        let Some(task) = self.task_mut(Some(&change.id), None) else { return };
        if let Some(state) = change.state {
            task.state = state;
        }
        if let Some(subject) = &change.subject {
            task.subject = subject.clone();
        }
        if let Some(a) = &change.active_form {
            task.active_form = Some(a.clone());
        }
    }

    /// Every task is done (and there are some).
    pub(super) fn tasks_done(&self) -> bool {
        self.task_progress().is_some_and(|(done, total)| done == total)
    }
}
