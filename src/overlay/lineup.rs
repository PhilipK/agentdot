//! Which sessions are in view, in which order, and who calls.

use super::Core;
use super::panel::title;
use crate::art::{self, Look, status_color};
use crate::autohide;
use crate::cast::{Accessory, Bloom};
use crate::focus;
use crate::render::{Palette, Rgba};
use crate::session::{Exit, Origin, Session, Status, Walk};
use std::cmp::Reverse;
use std::collections::HashMap;

/// What others editing the same checkout are called, by the id of the session they share it with.
pub(super) fn shares(sessions: &[&Session]) -> HashMap<String, String> {
    let name = |s: &Session| title(s).map_or_else(|| s.project(), str::to_string);
    let with =
        |s: &&Session| sessions.iter().find(|o| o.id != s.id && o.edits_with(s)).map(|o| (s.id.clone(), name(o)));
    sessions.iter().filter_map(with).collect()
}

/// Order in which sessions call for the user: failures, questions, finished turns, and of the same
/// kind the one that has waited longest.
pub(super) fn call_order(s: &Session) -> (Reverse<Status>, u64) {
    (Reverse(s.status), s.since)
}

/// The session to call out: the first to call that is not seen yet.
pub(super) fn most_urgent<'a>(sessions: impl IntoIterator<Item = &'a Session>) -> Option<&'a Session> {
    sessions.into_iter().filter(|s| s.status.is_urgent() && !s.seen && s.left.is_none()).min_by_key(|s| call_order(s))
}

/// The color to call it out in.
pub(super) fn urgent_color(pal: &Palette, sessions: &[Session]) -> Rgba {
    most_urgent(sessions).map_or(pal.attention, |s| status_color(pal, s.status))
}

/// What the current frame shows; computed from state, drives size and hit testing.
pub(super) struct View<'a> {
    pub(super) sessions: Vec<&'a Session>,
}

impl Core {
    pub(super) fn view(&self) -> View<'_> {
        let sessions =
            self.state.ordered().into_iter().filter(|s| self.dismissed.get(&s.id) != Some(&s.since)).collect();
        View { sessions }
    }

    /// The sessions in view plus those still saying goodbye, in display order.
    pub(super) fn lineup(&self) -> View<'_> {
        let mut view = self.view();
        if self.cfg.critters {
            let now = self.clock.now_ms();
            let live: std::collections::HashSet<&str> = view.sessions.iter().map(|s| s.id.as_str()).collect();
            let going = self.leaving.iter().filter(|s| !art::gone(s, now) && !live.contains(s.id.as_str()));
            let going: Vec<&Session> = going.collect();
            view.sessions.extend(going);
            view.sessions.sort_by(|a, b| (a.started, &a.id).cmp(&(b.started, &b.id)));
        }
        view
    }

    /// The lineup as it is drawn: accessories, unless turned off, are worn by animals that met
    /// their like when they came.
    pub(super) fn cast(&self) -> Vec<Session> {
        let lineup = self.lineup();
        let shares = shares(&lineup.sessions);
        let mut sessions: Vec<Session> = lineup.sessions.into_iter().cloned().collect();
        for s in &mut sessions {
            s.shares = shares.get(&s.id).cloned();
        }
        for c in sessions.iter_mut().filter_map(|s| s.critter.as_mut()) {
            if !self.cfg.accessories || c.alone {
                c.accessory = Accessory::Plain;
            }
        }
        sessions
    }

    /// Run `change`, and let the critters that drop out of view over it say goodbye.
    pub(super) fn parting<R>(&mut self, change: impl FnOnce(&mut Core) -> R) -> R {
        if !self.cfg.critters {
            return change(self);
        }
        let before: Vec<Session> = self.view().sessions.into_iter().cloned().collect();
        let out = change(self);
        let now = self.clock.now_ms();
        let live: std::collections::HashSet<String> = self.view().sessions.iter().map(|s| s.id.clone()).collect();
        self.leaving.retain(|s| !live.contains(&s.id));
        let mut planted = false;
        for s in before.into_iter().filter(|s| !live.contains(&s.id)) {
            let dismissed = self.state.sessions.contains_key(&s.id);
            if let Some(c) = s.critter.as_ref().filter(|_| !dismissed) {
                self.state.book.garden.plant(Bloom::Farewell(c.animal), now);
                planted = true;
            }
            let waves = !dismissed && Look::of(&self.cfg) == Look::Burrow && self.detailed(self.expanded);
            self.leaving.push(Session { left: Some(Exit { at: now, dismissed, waves }), ..s });
        }
        if planted && self.live {
            self.state.book.save();
        }
        out
    }

    /// The most urgent unseen session, named in the collapsed pill. A session stopped by the
    /// usage limit is left out while the countdown stands in for it.
    pub(super) fn urgent_label(&self, view: &View) -> Option<String> {
        let blocked = self.state.limits.blocked(self.clock.now_ms()).is_some();
        most_urgent(view.sessions.iter().copied().filter(|s| !(blocked && s.limited))).map(|s| s.project())
    }

    /// Nothing to show: the backend should make the window invisible and click through.
    pub fn hidden(&self) -> bool {
        self.hidden_in(&self.lineup())
    }

    pub(super) fn hidden_in(&self, view: &View) -> bool {
        if self.expanded || self.morph.is_some() || self.flash.is_some() || self.dragging() {
            return false;
        }
        self.pill_hidden(view)
    }

    /// The pill, were it showing, would be hidden.
    pub(super) fn pill_hidden(&self, view: &View) -> bool {
        // Talking to one: show who listens.
        if self.state.sessions.values().any(|s| matches!(s.walkie, Some(Walk::Listening | Walk::Writing))) {
            return false;
        }
        // Waiting out a usage limit: keep the countdown in view.
        if self.state.limits.blocked(self.clock.now_ms()).is_some() {
            return false;
        }
        if view.sessions.is_empty() {
            return self.cfg.hide_when_empty || self.auto_hide;
        }
        let linger = self.cfg.auto_hide_linger_secs * 1000;
        self.auto_hide && !autohide::should_show(&view.sessions, self.clock.now_ms(), linger)
    }

    /// The backend window has nothing to show: hidden, or in menu bar mode with the panel shut.
    pub fn window_hidden(&self) -> bool {
        self.hidden() || (self.bar && !self.expanded)
    }

    /// Focus the session that most needs the user, the one the label names first.
    pub(super) fn jump(&mut self) {
        if let Some(origin) = self.answer_call() {
            focus::focus(origin);
        }
    }

    /// Where to jump next: to whoever calls and was not looked at, then by turns to those that
    /// were but still wait. One stopped by the usage limit comes last, as nothing can be done for it.
    pub(super) fn next_call(&self) -> Option<String> {
        let blocked = self.state.limits.blocked(self.clock.now_ms()).is_some();
        let mut calls = self.view().sessions;
        calls.retain(|s| s.status.is_urgent() || (s.status == Status::Done && !s.seen));
        calls.sort_by_key(|s| (blocked && s.limited, s.seen, call_order(s)));
        let first = calls.first()?;
        let last = calls.iter().position(|s| Some(&s.id) == self.jumped.as_ref()).filter(|_| first.seen);
        // After the last one of its kind it is the first one's turn again.
        let next = last.and_then(|i| calls.get(i + 1)).unwrap_or(first);
        Some(next.id.clone())
    }

    /// Mark the next session to jump to as seen. Returns where it is.
    pub(super) fn answer_call(&mut self) -> Option<Origin> {
        let id = self.next_call()?;
        let s = self.state.sessions.get_mut(&id)?;
        s.mark_seen();
        let origin = s.origin.clone();
        self.jumped = Some(id);
        self.changed();
        Some(origin)
    }
}
