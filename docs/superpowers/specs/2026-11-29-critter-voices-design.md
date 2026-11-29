# Critter voices

**Why:** with agents running in several projects, hear which project made a sound and what
happened, without looking.

**What**

- The species decides the voice (timbre and pitch, from body and topper). Repositories already
  keep their species, so the voice identifies the project. Accessories never change it.
- The alert decides the melody, the same for every species: done falls and settles, needs you
  (permission or question) rises twice, failed is three low thuds.
- Failed follows `sound_needs_input`. "Limit reset" belongs to no project and keeps the system sound.
- `critter_sounds`, on by default, with a settings row. With it or `critters` off, the system
  sounds play as before.

**Approaches:** stock sounds (too few, different per OS) and recorded clips (licensing, size, the
clip drowns out the melody) lost to synthesis, which needs no dependency and no files in the repo.

**How:** `voice.rs` renders a species and alert to WAV. Linux and macOS play it as a file through
their usual player, Windows from memory with the volume applied to the samples.

**Not now:** a voice per accessory, picking voices separately from species.
