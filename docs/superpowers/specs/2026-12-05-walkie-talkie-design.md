# Walkie talkie

## Why

Philip runs agents in the background while he plays a game with a controller, or does something
else, and wants to hear an answer and reply without going to the terminal.

## Goals

- Hear an answer only when he asks for it (`agentimals listen`): never by itself, as he may be in a
  meeting or a cutscene.
- Reply by voice (`agentimals talk`), from a global shortcut, so a controller button mapped in Steam
  Input works too.
- Nothing typed into any window.
- One button for all of it (his mouse has one thumb button): `talk` plays an answer not heard
  yet, a press while it plays starts a reply, the next sends it.

## Non goals

- Answering permission prompts or questions with choices: a turn waiting on one has not reached
  its Stop hook.
- Copilot CLI, Windows and macOS for now.

## Approaches

1. **Hold the Stop hook open** until a reply comes. Works, but the terminal shows the turn as
   running the whole time.
2. **Type into the terminal.** Works for idle sessions and prompts too, but can land in the wrong
   window: what messages were built to avoid.
3. **A background Stop hook with `asyncRewake`** (picked). Claude Code ends the turn as usual and
   wakes the session when the hook exits with code 2. Tried by hand on Claude Code 2.1.337: an idle
   session woke with the hook's stderr, shown as "Stop hook feedback".

## Design

- `agentimals install` adds a second Stop hook, `agentimals wait`, with `asyncRewake` and a timeout
  of a day: without one Claude Code kills a background hook after 10 minutes (tried: killed at
  600 s; with `"timeout": 1500` it lived 12 minutes and woke the session). It does nothing
  unless `walkie` is on in the config.
- `wait` asks the daemon for a reply (`Request::Wait`) and blocks. The daemon keeps the connection
  and answers with the reply, or null to let it go: when a prompt is typed in that session, a newer
  turn waits, the session goes, `walkie_wait_mins` pass, or walkie talkie is turned off.
- `talk` toggles recording (`pw-record`, 16 kHz mono) in the daemon. Its target is the session
  heard last, if it can take a reply, else the waiting one that finished last. Stopping sends the
  WAV to an OpenAI compatible `/v1/audio/transcriptions` endpoint through curl (default: Speaches
  on port 8000), then hands the text over: to the waiting hook, or, for a session at work, to its
  next Stop hook like a message.
- The pill flashes each step; a sound plays when something went wrong, as the pill may be out of
  sight in a game.

## Left to the builder

Sounds for the steps, flash texts, the 90 second cap on a recording.
