//! Walkie talkie in the overlay: the finished turns waiting for a spoken reply, and talking to one.
//! See `crate::walkie` for the whole round trip.

use super::Core;
use super::messages::can_message;
use crate::session::{Alert, Busy, Status};
use crate::walkie::Recording;
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Hands a waiting hook its reply (`Some`) or lets it go without one (`None`). Returns whether the
/// hook was still there to take it.
pub(super) type Answer = Box<dyn FnOnce(Option<&str>) -> bool + Send>;

/// Longest a recording runs before it is sent on its own, in case the second press never comes.
const LONGEST_TALK: Duration = Duration::from_secs(90);

struct Waiter {
    answer: Answer,
    since: Instant,
}

/// What a transcription thread leaves for the overlay.
type Written = Arc<Mutex<Option<Result<String, String>>>>;

#[derive(Default)]
enum Talk {
    #[default]
    Idle,
    Recording {
        to: String,
        rec: Recording,
        since: Instant,
    },
    Writing {
        to: String,
        done: Written,
    },
}

/// Finished turns waiting for a reply, and the reply being made.
#[derive(Default)]
pub(super) struct Walkie {
    waiting: HashMap<String, Waiter>,
    talk: Talk,
}

impl Walkie {
    #[cfg(test)]
    pub(super) fn waits(&self, id: &str) -> bool {
        self.waiting.contains_key(id)
    }
}

impl Core {
    /// A finished turn of `session` waits for a spoken reply, through `answer`. One that waited
    /// before for the same session is let go.
    pub(super) fn wait_for_reply(&mut self, session: &str, answer: Answer) {
        if !self.cfg.walkie {
            answer(None);
            return;
        }
        let id = self.state.shown_as(session).to_string();
        let waiter = Waiter { answer, since: self.clock.now() };
        if let Some(old) = self.walkie.waiting.insert(id, waiter) {
            (old.answer)(None);
        }
    }

    /// Let session `id`'s waiting hook go without a reply: the user went on in its terminal.
    pub(super) fn let_go(&mut self, id: &str) {
        if let Some(w) = self.walkie.waiting.remove(id) {
            (w.answer)(None);
        }
    }

    /// Let every waiting hook go, as walkie talkie was turned off.
    pub(super) fn let_all_go(&mut self) {
        for (_, w) in self.walkie.waiting.drain() {
            (w.answer)(None);
        }
        if let Talk::Recording { rec, .. } = std::mem::take(&mut self.walkie.talk) {
            rec.cancel();
        }
    }

    /// `agentimals talk`, one button for all of it: play the answer not heard yet, else start
    /// talking to the session heard last (else the one that finished last), and stop and send what
    /// was said. Pressed while an answer plays, it cuts it short to answer it.
    pub(super) fn talk(&mut self) {
        match std::mem::take(&mut self.walkie.talk) {
            Talk::Recording { to, rec, .. } => self.write_down(to, rec.finish()),
            writing @ Talk::Writing { .. } => {
                self.walkie.talk = writing;
                self.say_so("still writing it down", false);
            }
            Talk::Idle if self.cfg.walkie && !self.speaker.playing() && self.play_first_unheard() => {
                self.speech_changed();
            }
            Talk::Idle => self.start_talking(),
        }
    }

    fn start_talking(&mut self) {
        if !self.cfg.walkie {
            return self.say_so("walkie talkie is off", false);
        }
        let Some(to) = self.talk_target() else { return self.say_so("nobody to answer", false) };
        // Not the answer into the microphone.
        if self.speaker.stop() {
            self.speech_changed();
        }
        if !self.live {
            return;
        }
        let path = match talk_file() {
            Ok(path) => path,
            Err(e) => {
                eprintln!("agentimals: talk: {e}");
                return self.say_so("could not record", false);
            }
        };
        match crate::walkie::record(&path) {
            Ok(rec) => {
                self.walkie.talk = Talk::Recording { to: to.clone(), rec, since: self.clock.now() };
                self.flash = Some((self.clock.now(), "listening"));
                // In the voice of the one listening.
                if !self.muted {
                    crate::sound::play(Alert::NeedsInput, self.voice_of(Some(&to)), self.cfg.volume);
                }
                self.dirty = true;
            }
            Err(e) => {
                eprintln!("agentimals: talk: {e}");
                self.say_so("could not record", false);
            }
        }
    }

    /// Have the recording at `wav` written down by the speech to text server, for session `to`.
    fn write_down(&mut self, to: String, wav: PathBuf) {
        let done: Written = Arc::default();
        let (url, model, out) = (self.cfg.transcribe_url.clone(), self.cfg.transcribe_model.clone(), done.clone());
        std::thread::spawn(move || {
            let text = crate::walkie::transcribe(&url, &model, &wav);
            let _ = std::fs::remove_file(&wav);
            *out.lock().unwrap_or_else(|p| p.into_inner()) = Some(text);
        });
        self.walkie.talk = Talk::Writing { to, done };
        self.flash = Some((self.clock.now(), "writing it down"));
        self.dirty = true;
    }

    /// Timers: a recording that runs too long, a reply written down, waits that are over.
    pub(super) fn tick_walkie(&mut self) {
        let now = self.clock.now();
        if let Talk::Recording { since, .. } = &self.walkie.talk
            && now.duration_since(*since) > LONGEST_TALK
        {
            self.talk();
        }
        if let Talk::Writing { done, .. } = &self.walkie.talk
            && done.lock().unwrap_or_else(|p| p.into_inner()).is_some()
            && let Talk::Writing { to, done } = std::mem::take(&mut self.walkie.talk)
        {
            match done.lock().unwrap_or_else(|p| p.into_inner()).take() {
                Some(Ok(said)) => {
                    self.reply(&to, &said);
                }
                Some(Err(e)) => {
                    eprintln!("agentimals: talk: {e}");
                    self.say_so("speech to text failed", false);
                }
                None => {}
            }
        }
        let wait = Duration::from_secs(self.cfg.walkie_wait_mins.saturating_mul(60));
        let sessions = &self.state.sessions;
        let over: Vec<String> = self
            .walkie
            .waiting
            .iter()
            .filter(|(id, w)| now.duration_since(w.since) > wait || !sessions.contains_key(*id))
            .map(|(id, _)| id.clone())
            .collect();
        for id in over {
            self.let_go(&id);
        }
    }

    /// Hand `said` to session `to`: to its waiting hook, which wakes it, or to its Stop hook when it
    /// is at work. Returns whether it went.
    pub(super) fn reply(&mut self, to: &str, said: &str) -> bool {
        let said = crate::text::message_line(said);
        if said.is_empty() {
            self.say_so("did not catch that", false);
            return false;
        }
        if let Some(w) = self.walkie.waiting.remove(to)
            && (w.answer)(Some(&said))
        {
            if let Some(s) = self.state.sessions.get_mut(to) {
                s.mark_seen();
                if s.status == Status::Done {
                    s.status = Status::Working;
                    (s.activity, s.busy) = ("Reading your reply".into(), Busy::Think);
                }
            }
            self.say_so("sent", true);
            self.changed();
            return true;
        }
        if self.state.sessions.get(to).is_some_and(can_message) {
            self.mail.queue(to, said);
            self.say_so("sent when its turn ends", true);
            self.changed();
            return true;
        }
        self.say_so("reply not sent", false);
        false
    }

    /// Who `agentimals talk` talks to: the session heard last while it can take a reply, else
    /// the waiting one that finished last.
    pub(super) fn talk_target(&self) -> Option<String> {
        let sessions = &self.state.sessions;
        let takes = |id: &str| {
            self.walkie.waiting.contains_key(id) || sessions.get(id).is_some_and(|s| self.cfg.walkie && can_message(s))
        };
        if let Some(id) = self.speaker.last_played().filter(|id| takes(id)) {
            return Some(id.to_string());
        }
        self.walkie.waiting.keys().filter_map(|id| sessions.get(id)).max_by_key(|s| s.since).map(|s| s.id.clone())
    }

    /// Flash how talking went, with a sound when it went wrong: the pill may be out of sight.
    fn say_so(&mut self, text: &'static str, ok: bool) {
        self.flash = Some((self.clock.now(), text));
        self.dirty = true;
        if !ok && !self.muted && self.live {
            crate::sound::play(Alert::Failed, self.cfg.sample_voice(), self.cfg.volume);
        }
    }
}

/// A new file to record into, in the runtime folder with the clips read aloud.
fn talk_file() -> std::io::Result<PathBuf> {
    let dir = crate::ipc::runtime_dir().join("agentimals-speech");
    #[cfg(unix)]
    crate::private::create_dir(&dir)?;
    #[cfg(not(unix))]
    std::fs::create_dir_all(&dir)?;
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
    Ok(dir.join(format!("talk-{stamp}.wav")))
}
