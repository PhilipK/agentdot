//! Where a session works, for the branch it shows: sessions often stay in the main checkout while
//! working in a worktree.

use super::event::Action;
use super::{Session, Status};
use crate::repo::{self, Repo};
use crate::shell;
use std::path::Path;

impl Session {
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
    pub(super) fn track_work(&mut self, action: &Action) {
        let cwd = Path::new(&self.cwd);
        let dir = match action {
            Action::Edit(Some(file)) => cwd.join(file).parent().map(Path::to_path_buf),
            Action::Shell(command) => {
                // Commands in the main checkout mostly look around or merge.
                let visits = shell::visits(command, cwd, &crate::config::home());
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

    /// Remember the checkout a file was edited in, by the main agent or a subagent in `cwd`.
    pub(super) fn track_writes(&mut self, action: &Action, cwd: Option<&str>) {
        let Action::Edit(Some(file)) = action else { return };
        let file = Path::new(cwd.unwrap_or(&self.cwd)).join(file);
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

    /// The main agent is in `cwd` now.
    pub(super) fn move_to(&mut self, cwd: &str) {
        if self.cwd != cwd && repo::checkout(Path::new(&self.cwd)) != repo::checkout(Path::new(cwd)) {
            // Moving to another checkout says more than where it worked before.
            self.forget_work();
        }
        self.cwd = cwd.to_string();
    }

    pub(super) fn forget_work(&mut self) {
        self.edits = None;
        self.feature = None;
    }
}
