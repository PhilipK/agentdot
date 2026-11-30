//! Messages to sessions, and the windows the overlay opens.

use super::Core;
use crate::focus;
use crate::ipc;
use crate::session::{Agent, Busy, Session, Status};

/// A session can be written a message: a Claude Code session in the middle of a turn, whose
/// Stop hook hands the message over when the turn ends. Nothing is ever typed anywhere.
pub(super) fn can_message(s: &Session) -> bool {
    s.origin.agent == Agent::Claude && matches!(s.status, Status::Working | Status::NeedsInput)
}

/// A key nobody can guess, for one message window.
pub(super) fn fresh_key() -> String {
    use std::hash::{BuildHasher, Hasher};
    // Each RandomState is seeded from the system's randomness.
    let part = || {
        let mut h = std::collections::hash_map::RandomState::new().build_hasher();
        h.write_u128(std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_nanos()));
        h.finish()
    };
    format!("{:016x}{:016x}", part(), part())
}

/// Run this binary again with `args`, as a window of its own (settings, message). `input` goes
/// to its stdin, which no other process can read.
pub(super) fn spawn_self(args: &[&str], input: Option<&str>) -> std::io::Result<std::process::Child> {
    use std::process::Stdio;
    let mut cmd = std::process::Command::new(std::env::current_exe()?);
    cmd.args(args).stdin(if input.is_some() { Stdio::piped() } else { Stdio::null() }).stdout(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        // CREATE_NO_WINDOW: no console flashing up when the daemon runs as agentimals.exe.
        cmd.creation_flags(0x0800_0000);
    }
    let mut child = cmd.spawn()?;
    if let (Some(input), Some(mut stdin)) = (input, child.stdin.take()) {
        use std::io::Write;
        stdin.write_all(format!("{input}\n").as_bytes())?;
    }
    Ok(child)
}

impl Core {
    /// Start the settings window as its own process, or raise the one started last if it is still open.
    pub(super) fn open_settings(&mut self) {
        if let Some(child) = &mut self.settings
            && matches!(child.try_wait(), Ok(None)) {
                // Still open, maybe behind other windows: bring it forward.
                focus::raise_process(child.id());
                return;
            }
        match spawn_self(&["settings"], None) {
            Ok(child) => {
                focus::raise_process(child.id());
                self.settings = Some(child);
            }
            Err(e) => eprintln!("agentimals: could not open settings: {e}"),
        }
    }

    /// Open the message window for a session, closing one still open for another.
    pub(super) fn open_message(&mut self, id: &str) {
        // Fold the panel away so it does not sit over the box, and keep it shut until the
        // pointer comes back.
        self.expanded = false;
        self.pinned = false;
        self.hover_since = None;
        self.dirty = true;
        // The box proves it is the one we opened with this key, handed over on its stdin. A new
        // box makes any older key useless.
        let key = fresh_key();
        self.message_key = Some((id.to_string(), key.clone()));
        // Demo cores (tests, screenshots) start no windows.
        if !self.live {
            return;
        }
        if let Some(mut child) = self.message.take()
            && matches!(child.try_wait(), Ok(None)) {
                let _ = child.kill();
                let _ = child.wait();
            }
        // The click came to us, so we may hand the foreground on: the box must get the keys.
        ipc::allow_foreground();
        match spawn_self(&["message", id], Some(&key)) {
            Ok(child) => self.message = Some(child),
            Err(e) => eprintln!("agentimals: could not open the message window: {e}"),
        }
    }

    /// A message from the box opened with `key` for session `id`: kept for the session's Stop
    /// hook, which hands it over when the turn ends. Nothing is typed anywhere, so it cannot land
    /// in the wrong tab, chat or prompt. Returns whether it was kept, and what to tell the user.
    pub(super) fn send(&mut self, id: &str, text: String, key: &str) -> (bool, &'static str) {
        if !self.cfg.messages {
            return (false, "messages are off");
        }
        // Only the box the daemon opened for this session, once. A program of the user's that wants
        // to badly enough can still take the daemon's place; see the guide.
        match self.message_key.take() {
            Some((for_id, k)) if for_id == id && !k.is_empty() && k == key => {}
            other => {
                self.message_key = other;
                return (false, "open the message box from the bubble");
            }
        }
        let text = crate::message_window::one_line(&text);
        if text.is_empty() {
            return (false, "nothing to send");
        }
        let Some(s) = self.state.sessions.get_mut(id) else { return (false, "that session is gone") };
        if !can_message(s) {
            return (false, "it only takes messages while Claude is working");
        }
        s.mark_seen();
        self.queued.entry(id.to_string()).or_default().push(text);
        self.flash = Some((self.clock.now(), "sent when its turn ends"));
        self.changed();
        (true, "Claude reads it when this step ends")
    }

    /// A turn ended with messages waiting: its Stop hook hands them over and the session goes on,
    /// so it is not done yet.
    pub(super) fn carry_on(&mut self, id: &str) {
        if let Some(s) = self.state.sessions.get_mut(id)
            && s.status == Status::Done {
                s.status = Status::Working;
                (s.activity, s.busy) = ("Reading your message".into(), Busy::Think);
            }
    }

    /// Forget messages whose turn ended without taking them (interrupted, failed, session closed),
    /// and say so: at the end of some later turn they could make no sense any more.
    pub(super) fn drop_unsent(&mut self) {
        let sessions = &self.state.sessions;
        let before = self.queued.len();
        self.queued.retain(|id, _| sessions.get(id).is_some_and(can_message));
        if self.queued.len() < before {
            self.flash = Some((self.clock.now(), "message not sent"));
            self.dirty = true;
        }
    }

    /// Hand over the messages queued for a session, forgetting them.
    pub(super) fn take_queued(&mut self, id: &str) -> Vec<String> {
        let msgs = self.queued.remove(id).unwrap_or_default();
        if !msgs.is_empty() {
            self.dirty = true;
        }
        msgs
    }
}
