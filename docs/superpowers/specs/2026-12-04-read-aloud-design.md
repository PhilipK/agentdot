# Read aloud

**Why:** hear what a session answered without reading it, but only when you ask. A voice that
starts by itself (VoiceMode, a Stop hook that speaks) talks over whatever you are doing, and over
another session's answer.

**What**

- When a turn ends, the overlay has the last answer read by a text to speech server and keeps the
  audio. Nothing plays yet.
- An animal with an answer you have not heard shows sound waves beside its head.
- Clicking the animal (pill or panel) jumps to its terminal, as before, and plays the answer.
  Another answer that is playing stops first: one voice at a time.
- A hovered panel row of a session with an answer has a speaker button where the message bubble
  sits on working sessions: it plays the answer again, or stops it while it plays.
- `agentimals listen` plays the answer you have not heard that came first, or stops the one
  playing, for a global shortcut.
- A new prompt, or the session ending, throws its answer away.
- `agentimals say`, run by the agent during its turn, gives what to read in place of the answer:
  the answer written to be heard, while the terminal keeps the one written to be read. It finds
  the session by `CLAUDE_CODE_SESSION_ID`. The next prompt forgets it. Its audio is made right
  away, hidden until the turn ends; the turn takes that clip if it ends on the same words, so it
  usually has its sound waves as it finishes instead of seconds later.
- Without that, the answer is made fit to be heard first: code blocks, tables, links, paths and markdown marks
  go, and a long answer is cut at a sentence with "The rest is on screen."
- `read_aloud`, off by default. `speech_url` is any OpenAI compatible `/v1/audio/speech` endpoint,
  by default a local Kokoro (`http://127.0.0.1:8880/v1/audio/speech`); `speech_model`,
  `speech_voice` and `speech_volume` go with it. With Kokoro every animal has a voice and a pace
  that suit it (`KOKORO_CAST`), changed per animal by `speech_voices`; `speech_voice` gives all
  the others one voice. Mute does not silence it: it only plays when asked.

**Approaches:** playing as soon as the answer lands is what this replaces. A spoken version the
agent writes sounds far better than a cleaned up answer, but needs the agent to cooperate, so both:
`say` when it does, cleaning up when it does not. A marker paragraph in the answer would show in
the terminal; a command keeps the answer as it was. An HTTP client crate would bring TLS and a lot of
dependencies for one request a turn; `curl` is there on Linux, macOS and Windows 10 and later, as
the players already are.

**How:** `speech::text` turns markdown into plain sentences. `speech::Speaker` keeps one clip per
session, made on a thread that runs `curl` and writes a WAV to the runtime directory, and the one
player process. A clip belongs to the turn that made it (the session's `since` when it finished)
and is dropped once the session moves on. The core marks the drawn copies of sessions with
`Session::speech`, which the pill and the panel draw from.

**Not now:** a settings row, API keys for hosted voices, streaming playback while the audio is
still being made, a check that the server is there (now only the log says so), fallbacks to the
system's own voices and to players other than `pw-play`.
