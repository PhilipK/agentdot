//! Who sessions are given to be, and their voices.

use super::Core;
use crate::cast::{self, Accessory, Animal, Critter};
use crate::repo::Repo;
use crate::session::{Alert, State};

impl Core {
    /// Give sessions without one their critter: the animal of their repository, and an accessory no
    /// other session of that animal wears. With `all`, check the others against the config too, in
    /// case their repository's animal changed.
    pub(super) fn adopt(&mut self, all: bool) {
        if !self.cfg.critters {
            return;
        }
        let todo: Vec<String> = self
            .state
            .ordered()
            .into_iter()
            .filter(|s| all || s.critter.is_none())
            .map(|s| s.id.clone())
            .collect();
        let before = self.state.book.clone();
        for id in todo {
            let State { sessions, book, .. } = &mut self.state;
            let others: Vec<Critter> =
                sessions.values().filter(|o| o.id != id).filter_map(|o| o.critter.clone()).collect();
            let Some(sess) = sessions.get_mut(&id) else { continue };
            // Where it started counts, not where it went since.
            let dir = sess.critter.as_ref().map_or(&sess.cwd, |c| &c.repo);
            let repo = Repo::of(std::path::Path::new(dir));
            let picked = self.cfg.repo_critters.iter().find(|(name, _)| repo.is_called(name)).map(|(_, &a)| a);
            let running: Vec<Animal> = others.iter().map(|o| o.animal).collect();
            let animal =
                picked.unwrap_or_else(|| book.animal_for(&repo.key, &self.cfg.repo_critters, &running, self.clock.now_ms()));
            if sess.critter.as_ref().is_some_and(|c| c.animal == animal && !animal.banned().contains(&c.accessory)) {
                continue;
            }
            let like: Vec<&Critter> = others.iter().filter(|o| o.animal == animal).collect();
            let mut worn: Vec<Accessory> = like.iter().map(|o| o.accessory).collect();
            // One that came alone looks plain, whatever it has to wear.
            if like.iter().any(|o| o.alone) {
                worn.push(Accessory::Plain);
            }
            // By id alone, so a resumed session usually finds its own again.
            let accessory = Accessory::pick(&worn, cast::seed(&id), animal.banned());
            sess.critter = Some(Critter { repo: repo.key, animal, accessory, alone: like.is_empty() });
        }
        if self.live && self.state.book != before {
            self.state.book.save();
        }
    }

    /// The voice of a session's critter, unless voices are off.
    pub(super) fn voice_of(&self, id: Option<&str>) -> Option<Animal> {
        let critter = self.state.sessions.get(id?)?.critter.as_ref()?;
        self.cfg.voice(critter.animal)
    }

    /// Sound an alert about the session `id`, or about none in particular.
    pub(super) fn on_alert(&self, alert: Alert, id: Option<&str>) {
        let on = match alert {
            Alert::NeedsInput | Alert::Failed => self.cfg.sound_needs_input,
            Alert::Done => self.cfg.sound_done,
        };
        if on && !self.muted {
            crate::sound::play(alert, self.voice_of(id), self.cfg.volume);
        }
    }
}
