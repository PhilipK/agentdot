# agentimals

[![CI](https://github.com/PhilipK/agentimals/actions/workflows/ci.yml/badge.svg)](https://github.com/PhilipK/agentimals/actions/workflows/ci.yml)

**Every Claude Code and Copilot CLI session is a little creature in your screen corner, one species
per repository. It knocks when it needs you.**

<p align="center">
  <img src="docs/hero.gif" alt="agentimals in a screen corner: sessions work, one finishes, one asks for permission, hovering opens the panel" width="500">
</p>

Know what all of them are doing without switching windows. Each running `claude` or `copilot`
session is an agentimal, sitting above fullscreen video and games. It reads while it works, hops when
it is done and knocks when it needs you, and everything it does says something about its session.
Hover the agentimals for the details, click a row to jump straight to that terminal.

* **See it at a glance:** working, done, asking, failed, idle, each with its own color and pose.
* **Know who it is:** each repository has its own species, 32 in all, with a voice of its own.
* **Never miss a prompt:** permission prompts and questions pulse orange, name the project and
  play a sound.
* **Subagents included:** small dots orbit a session while its subagents run, ducklings in the panel.
* **Plan usage built in:** the pill's border fills up as you spend your 5 hour limit, and a
  countdown shows when you can resume after hitting it.
* **Jump back in one click** (or one global shortcut) to the right terminal window and kitty tab.
* **Stays out of the way:** auto hide mode keeps the agentimals invisible until something needs you.

Built for KDE Plasma (Wayland); also runs on Windows and macOS (see [Platforms](#platforms)).

## Meet the agentimals

<p align="center">
  <img src="docs/states.png" alt="an agentimal in each state: working, subagents, your move, question, failed, idle, compacting, task list, auto mode denied, quiet" width="370">
</p>

Color and fill tell a session's status, and the pose goes with it:

| Agentimal | Meaning |
| --- | --- |
| purple, hollow, a bright piece running around it, eyes reading | working |
| green, hops and smiles | turn finished, your move |
| orange, big eyes, knocks twice every few seconds; orange pill border, project name shown | permission prompt or question |
| red, slumped, crossed eyes | turn failed (API error) |
| red, asleep | stopped by the usage limit |
| gray, hollow, asleep | idle / interrupted |
| purple, squeezing with eyes tight shut, then a burp | compacting context (`/compact` or automatic) |
| thin green bar underneath | task list progress, filling as tasks get done |
| small red corner badge | auto mode refused a tool call this turn |
| dim, slow purple, staring at the wall, `quiet 12m` in the panel | working, but nothing happened for a while (possibly stuck) |

When something happens to one, the others look at it. New sessions hatch from an egg; ended ones
jump and go up in a puff, dismissed ones sink out of sight. In the panel agentimals stand at the head
of their row, larger, and follow the pointer with their eyes.

### A species per repository

<p align="center">
  <img src="docs/critter-cast.png" alt="all 32 species by name, and a cat in each of the 12 looks" width="608">
</p>

A repository gets a species the first time a session runs there and keeps it, worktrees included.
Outside git the folder counts. It is fixed when the session starts, so a later `cd` changes nothing.
With more than 32 repositories some share. Each session also gets one of 12 looks (plain, or an
accessory such as a scarf, a top hat or a balloon), picked among those no other running session of
its species has.

To pick species yourself, name repositories in the [config](#config) by folder, by the name in their
origin URL, or by full path (the rest keep choosing on their own):

```json
"repo_critters": { "agentimals": "ghost", "webapp": "cat" }
```

### Belly and mood

* **Belly:** it fills as the session's context window does, and empties with a burp when the context
  is compacted. The number comes from the status line, so Copilot sessions stay slim.
* **Mood:** cheerful, content or grumpy, shown in the mouth and, after a turn, the eyes. Finished
  turns, finished task lists and quick answers cheer an agentimal up; failed turns and auto mode
  denials do the opposite. It drifts back to content within a couple of hours, slow answers cost
  nothing, and running into the usage limit is not held against anyone.

Species, and the moods of the last 200 sessions, are kept in `critters.json` next to the config, so
a resumed session gets its mood back. `/clear` hatches a fresh one of the same species.

### Plain dots

Rather not have faces at work? Turn off Agentimals in the [settings](#settings) window, or set
`critters` to `false` in the [config](#config), for a smaller pill of plain dots in the same colors.

<p align="center">
  <img src="docs/dots.png" alt="plain dots in each state" width="370">
</p>

## Layout and size

<p align="center">
  <img src="docs/layouts.png" alt="the pill as a row and as a column, each at normal and at large size" width="500">
</p>

* **Vertical:** the pill runs down the screen as a column instead of a row, project name and
  countdown reading downwards. Pick it under Layout in the [settings](#settings), or set `layout`
  to `vertical` (default `horizontal`).
* **Large mode:** the pill is drawn at twice its size, and agentimals in the panel grow to match; the
  panel's text stays as it is. Turn it on in the settings, or set `large` to `true`.

Both go together, and work with plain dots too. The macOS menu bar keeps its row and size.

## The panel

Hover the pill to expand it: project and time in that state, the session's title (the one in its
terminal tab), and after the branch its current tool or last answer. Left click a row to jump to its terminal window; right click to dismiss it until its
status changes. The cog at the bottom right opens the [settings](#settings) window.

With `messages` on (off by default, "Message bubble in the panel" in the [settings](#settings)), you
can also write to a session, see [messages](#messages).

Drag the pill (or the open panel) to put the agentimals anywhere on screen. The panel shuts while you
drag and the spot is remembered. The pill sticks to the screen corner nearest to where you drop
it, so it grows and opens towards the middle of the screen. Picking a corner in the settings
puts it back into that corner.

<p align="center">
  <img src="docs/panel.png" alt="expanded panel listing four sessions with subagents and plan usage" width="500">
</p>

In a git repository each row also names the branch, or the short commit when detached. A session
started in the main checkout whose agent works in another worktree of that repository (edits files
there, `cd`s into it or makes it in Bash) shows the worktree's branch, also after the worktree is
merged and removed, until the agent works elsewhere. Turn the branch off with "Branch in the
panel" in the settings, or `show_branch`.

Subagents show up too: in the pill, small dots orbit a session, up to three. In the panel each
session lists its subagents as ducklings (up to four, then "+N more") with their type or task,
current tool and run time. Finished ones linger for 20 s.

A session with a task list (Claude's TaskCreate/TaskUpdate tools, or TodoWrite) gets a line
with a progress pie, `2/5`, and the task in progress, or the next one up. The list stays across
turns until every task is done. When auto mode's classifier refuses a call, a red line names it
and the verdict (`Denied 2× · Bash · terraform apply · Production Deploy`); Claude carries on
without it, so the session keeps its status and only gets the badge. Denials clear with the next
prompt, or when you click the finished session (or jump to it). Compacting has its own pose
and returns to the previous state afterwards, without a sound.

## Usage limits

<p align="center">
  <img src="docs/limits.png" alt="usage ring at 32, 63 and 88 percent, and the limit countdown" width="430">
</p>

The pill's border traces your 5 hour ("session") plan usage: it starts at the top center and
runs clockwise, a full lap at 100%. It is green below 50%, yellow from 50%, peach from 80% and
red from 95%, and drops back once the window resets. While a session waits on a question the
pulsing orange border takes its place. The panel lists it too: `63%` with a bar, time until the
window resets, and weekly usage.

When a turn is refused because a limit was reached, the pill shows a clock and a ticking
countdown to when you can resume (`1:23:45`), the session's row says `Usage limit · resumes in
…`, and the panel shows the limit in red. The pill stays visible while the countdown runs, even
in auto hide mode. When the limit lifts it flashes "limit reset" (with the done sound if
`sound_done` is on).

Claude Code only hands usage to status line commands, not to hooks, so `agentimals install` puts
`agentimals statusline` in front of your status line: it forwards `rate_limits` and the session's context use to the daemon and
then runs your original command (kept in `~/.config/agentimals/statusline.json`) with the same
input, so the status line looks the same. Without a status line of your own it prints nothing.
`agentimals uninstall` restores the original. Usage needs a Claude subscription (API key sessions
have no `rate_limits`) and updates whenever a session redraws its status line. The ring and
panel line can be turned off with `show_session_limit`; the countdown always shows. Set
`session_limit_levels` to `false` to keep the ring and bar one steady color (`usage`) instead of
changing with the level.

## How it works

* Claude Code hooks (`SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`,
  `Notification`, `Stop`, `PreCompact`, `PermissionDenied`, `TaskCreated`, ...) run `agentimals hook`, which forwards the event JSON plus the terminal's
  process chain to the daemon over a local socket (`$XDG_RUNTIME_DIR/agentimals.sock` on Linux). It
  takes about 2 ms and exits silently when the daemon is down.
* The daemon draws in software with tiny-skia and fontdue. On Linux it is a wlr layer shell
  surface on the overlay layer, so it draws above fullscreen windows.
* Sessions vanish when their `claude` or `copilot` process exits. Interrupts (Esc) fire no hook, so the daemon
  peeks at the transcript tail to notice them.
* Jumping to a session raises the terminal window through a one shot KWin script. First it
  selects the session's tab where it can: the right kitty tab if kitty remote control is on
  (`KITTY_LISTEN_ON` set), the right iTerm2 tab and split on macOS, and the right tmux window and
  pane inside tmux (switching the most recently used tmux client to it if none shows it).

## Quiet sessions

A session that is working but shows no sign of life for `stuck_after_mins` minutes (default 10:
no hook event, and no write to its transcript) goes dim and stares at the wall, and its panel row
says how long it has been quiet (`quiet 12m`). That catches a turn that hangs, a command waiting
for input, or a Copilot interrupt agentimals could not see. It is only a hint: no sound, and auto
hide stays hidden. A long build legitimately shows up too; the row's tool line says which. Any
new event clears it. Set `stuck_after_mins` to `0` to turn it off.

## Copilot CLI

`agentimals install` also writes `~/.copilot/hooks/agentimals.json` (or `$COPILOT_HOME/hooks/`) when that
directory exists; run it again after installing Copilot CLI. Copilot sessions show in the same
pill, tagged "Copilot" in the panel. The hooks use Copilot's Claude style event names
(`PreToolUse`, `Stop`, ...), which make it send Claude shaped payloads. Differences from Claude Code:

* No subagent dots: Copilot documents no Claude style alias for its subagent start event.
* Finished turns read "Done" instead of the last answer, as Copilot's stop event carries no text.
* Permission prompts come from the `permission_prompt` notification; `PermissionRequest` is not
  hooked since Copilot fires it before deciding whether a prompt is needed.
* Esc interrupts are not detected (agentimals only knows Claude's transcript format), so an
  interrupted session stays "working" until its next event.
* Only errors Copilot cannot retry past (`recoverable: false`) turn a session red.

`agentimals uninstall` removes the file again.

## Upgrading from agentdot

agentimals was called agentdot up to 0.4.0. Install it as below; `agentimals install` stops agentdot,
takes over its hooks, status line and autostart, and copies its settings, species and moods. Then
delete the old `agentdot` binary (on Windows `agentdotd.exe` too) and config folder, and point global
shortcuts at `agentimals`.

## Install (Linux)

```sh
cargo build --release
install -Dm755 target/release/agentimals ~/.local/bin/agentimals
~/.local/bin/agentimals install     # hooks + status line wrapper in ~/.claude/settings.json, systemd user service
```

`agentimals uninstall` removes them again. Running sessions pick up the hooks without a restart.

Optional, for tab switching in kitty, add to `kitty.conf` and restart kitty:

```
allow_remote_control socket-only
listen_on unix:${XDG_RUNTIME_DIR}/kitty-{kitty_pid}
```

## Platforms

The same binary builds on all three; `agentimals install` sets up hooks and login autostart for each.

| | Linux (KDE Wayland) | Windows 10/11 | macOS |
| --- | --- | --- | --- |
| Window | wlr layer shell, overlay layer | topmost layered window, no taskbar button, never takes focus | menu bar item, panel in a borderless window at status level on all Spaces, no Dock icon |
| Above fullscreen | yes, also games | borderless/windowed fullscreen only; exclusive fullscreen games cover it | yes, including fullscreen Spaces (as the corner pill) |
| Jump | KWin script raises the terminal window | raises the terminal window (Windows Terminal, VS Code, conhost); no tab switching | activates the terminal app; picks the app, not the exact window/tab, except in kitty and iTerm2 |
| kitty tab switching | yes | n/a | yes |
| iTerm2 tab switching | n/a | n/a | yes, through AppleScript; macOS asks once to let agentimals control iTerm2 |
| tmux pane switching | yes | n/a | yes |
| Autostart | systemd user service | `HKCU\…\Run` value starting `agentimalsd.exe` | LaunchAgent `net.local.agentimals` |
| Socket / state | `$XDG_RUNTIME_DIR` | named pipe `\\.\pipe\agentimals-<user>`, state in `%LOCALAPPDATA%\agentimals` | `~/Library/Caches/agentimals` |
| Config | `~/.config/agentimals/config.json` | `%APPDATA%\agentimals\config.json` | `~/.config/agentimals/config.json` |
| Sounds | `pw-play`, agentimal voices or freedesktop sounds | agentimal voices or Windows Media sounds (`volume` ignored) | `afplay`, agentimal voices or system sounds |

Other catches: Windows and macOS builds are compile checked but less tested than Linux. On
macOS, hover is polled from the mouse position (AppKit sends no mouse moves to an inactive app),
so expanding can lag by up to 80 ms, and on macOS 14+ activating another app from the background
can be refused, in which case agentimals falls back to `open -a`. Sessions only get reaped when the
`claude` or `copilot` process is found in the hook's process chain, which needs a native binary
(`claude`, `copilot`, or their `.exe`), not an npm install running under `node`.

### Windows

```powershell
cargo build --release
mkdir $HOME\.local\bin -Force
copy target\release\agentimals.exe, target\release\agentimalsd.exe $HOME\.local\bin\
& $HOME\.local\bin\agentimals.exe install
```

`agentimalsd.exe` is the same daemon built as a GUI program, so starting it at login opens no
console window; keep it next to `agentimals.exe`. Hooks are written with forward slashes since
Claude Code runs them through Git Bash. `agentimals quit` stops the daemon, `agentimals uninstall`
removes hooks and autostart.

Global shortcuts: Windows has none built in for running commands; PowerToys Keyboard Manager
("Remap a shortcut" → Run program) can bind Win+J etc. to `agentimals.exe toggle`, `jump` and
`autohide`.

### macOS

```sh
cargo build --release
install -m755 target/release/agentimals ~/.local/bin/agentimals
~/.local/bin/agentimals install     # hooks + LaunchAgent
```

Global shortcuts: a Shortcuts.app shortcut with a "Run Shell Script" action (`~/.local/bin/agentimals
jump`), bound under its details, or skhd / Hammerspoon.

#### Menu bar

<p align="center">
  <img src="docs/menubar.png" alt="agentimals in a dark and a light macOS menu bar, next to wifi, battery and the clock" width="440">
</p>

On macOS the agentimals live in the menu bar instead of a screen corner, smaller (13 px, no mouth) to
fit its height. They sit on the bare bar,
with Catppuccin Latte colors on a light one (colors you set yourself stay as they are), and the
5 hour usage becomes a small ring after them. Up to 8 show, then `+N`. Hovering the item
opens the panel under it; clicking one jumps to that session, right clicking dismisses it.
Cmd-drag the item to move it; the spot is remembered.

When the menu bar is out of sight (a fullscreen app, or "Automatically hide and show the menu
bar"), the corner pill takes over until it comes back, so fullscreen video and games still show
it. On a notched MacBook, an item that does not fit next to the notch is hidden by macOS, and the
corner pill should show instead. Set `menu_bar` to `false` (or turn off Menu bar in the settings) to
float the pill on screen as on Linux, at full size and draggable.

## Commands

```
agentimals status     # sessions the daemon knows, as JSON
agentimals statusline # status line wrapper set up by install: forwards usage limits
agentimals toggle     # expand/collapse the panel; bind to a global shortcut
agentimals jump       # focus the session that most needs you; bind to a global shortcut
agentimals autohide   # toggle auto hide mode; bind to a global shortcut
agentimals mute       # mute or unmute all sounds; bind to a global shortcut
agentimals settings   # open the settings window (same as the cog in the panel)
agentimals message <session id> [text]  # type text into that session's terminal (needs messages on); no text opens the message window
agentimals quit       # stop the daemon
```

KDE global shortcuts: put a `net.local.agentimals-jump.desktop` (Exec `agentimals jump`,
`X-KDE-GlobalAccel-CommandShortcut=true`) in `~/.local/share/applications`, then bind it in
System Settings → Shortcuts. Make one such file per command, e.g.
`net.local.agentimals-autohide.desktop` with Exec `agentimals autohide`. Here: Meta+J toggles the list,
Meta+Shift+J jumps, Meta+Ctrl+Shift+J toggles auto hide, Meta+Alt+J mutes.

## Auto hide

In auto hide mode the overlay stays fully hidden (and click through) until a session has
something for you: a finished turn, a permission prompt or question, or a failure. It then shows
the normal pill with all sessions. A finished turn hides again once you jump to it, dismiss it, or
after `auto_hide_linger_secs`; questions and failures stay until you look at them or they resolve.
`agentimals toggle` still opens the panel while hidden.

`agentimals autohide` flips the mode at runtime and flashes "auto hide on" / "auto hide off" in the
pill. That choice overrides `auto_hide` in the config and survives daemon restarts (it is kept in
`agentimals-autohide.json` next to the socket/state file; delete it to fall back to the config).

## Sounds

A short sound plays when a session needs you (permission prompt, question or failed turn,
`sound_needs_input`, on by default) and when a turn finishes (`sound_done`, off by default).
Set either to `false` in the config to drop it; `volume` sets the loudness.

With agentimals on, each species has its own voice, so you can hear which repository it is. The
melody says what happened, the same for every agentimal: a finished turn falls and settles, a
question or permission prompt rises twice, a failed turn is three low thuds. Accessories make no
difference. If two repositories sound too much alike, give one another agentimal with
`repo_critters`. `critter_sounds: false` plays the system's sounds instead, as with agentimals off.

`agentimals mute` silences all sounds at runtime and flashes "sound off"; run it again for
"sound on" plus a sample sound. Muting survives daemon restarts (kept in `agentimals-mute.json`
next to the socket/state file) and leaves the config flags as they are.

## Messages

Off by default. Turn on "Message bubble in the panel" in the [settings](#settings), or set `messages`
to `true` in the [config](#config). While off, there is no bubble, `agentimals message` refuses, and
hooks never hold a turn open.

A hovered row then shows a speech bubble next to its time. Click it to write that session a message:
a small window opens, and Enter types the message into the session's terminal and presses Enter
there, raising the terminal as a jump does (Esc cancels, Ctrl+V pastes).

- **Windows**: types only once the session's window is in front. It cannot tell tabs apart, so the
  text goes into whichever tab, pane or editor of that window is showing; with several sessions in
  one window, bring the right tab up first.
- **Linux and macOS**: types into the session's tmux pane or kitty window (kitty needs remote
  control, see [how it works](#how-it-works)). Other
  terminals cannot be typed into.
- **No terminal to type into** (the Claude desktop app, say): a working Claude Code session gets the
  message when its turn ends. Its Stop hook hands it over and Claude carries on with it.
- **At a permission prompt or question**: nothing is typed, since Enter would answer it. Claude Code
  gets the message when its turn ends; for Copilot, answer the prompt first.
- **A Claude app chat waiting for you** (Windows): agentimals brings the app to the front and types
  there. The app does not say which chat it shows, so the message goes into whichever chat is open.

Waiting messages are kept in memory only: restarting the overlay or turning messages off drops them.

## Settings

Click the cog in the expanded panel (or run `agentimals settings`) for a settings window with every
option the overlay reacts to: sounds, agentimal voices, volume, mute, auto hide, opacity, corner, layout, large mode, menu bar (macOS), agentimals,
the branch, the message bubble and the usage ring. Changes apply right away, no restart. They are written to the config file
below, keeping everything else in it, and mute and auto hide flip the same runtime switches as
`agentimals mute` and `agentimals autohide`. Colors and the margin are only in the file; "Open
config.json" opens it in your default editor. While the file has a syntax error the window
shows it and saves nothing until it is fixed.

<p align="center">
  <img src="docs/settings.png" alt="settings window with toggles for sounds, visibility and look" width="420">
</p>

## Config

`~/.config/agentimals/config.json` (`%APPDATA%\agentimals\config.json` on Windows), all fields optional:

```json
{
  "corner": "top-right",
  "margin": 14,
  "layout": "horizontal",
  "large": false,
  "sound_needs_input": true,
  "sound_done": false,
  "critter_sounds": true,
  "volume": 0.5,
  "opacity": 0.9,
  "hide_when_empty": true,
  "auto_hide": false,
  "auto_hide_linger_secs": 25,
  "show_session_limit": true,
  "session_limit_levels": true,
  "critters": true,
  "repo_critters": {},
  "show_branch": true,
  "messages": false,
  "menu_bar": true,
  "stuck_after_mins": 10,
  "colors": {
    "background": "#11111b",
    "text": "#cdd6f4",
    "subtle": "#9399b2",
    "faint": "#6c7086",
    "working": "#cba6f7",
    "done": "#a6e3a1",
    "warning": "#bfae8a",
    "usage": "#9399b2",
    "attention": "#fab387",
    "error": "#f38ba8"
  }
}
```

`colors` defaults to Catppuccin Mocha; set only the ones you want to change. Each is `#rrggbb`
(also `#rgb`, or `#rrggbbaa` for extra transparency). `working`, `done`, `attention` and `error`
color the sessions (purple, green, orange and red in the table above); `attention` also
colors the question border and label, `error` the limit countdown. The usage ring and bar go
`done`, then `warning` from 50%, `attention` from 80% and `error` from 95%, or stay `usage`
with `session_limit_levels` off. `text`, `subtle` and
`faint` are the panel's text shades, `faint` also idle sessions. A malformed color, an unknown agentimal name or layout makes the whole
config invalid: at startup the daemon falls back to defaults, later edits keep the last good config
until the file is fixed, with the reason in the daemon log.

`corner` is one of `top-right`, `top-left`, `bottom-right`, `bottom-left`. On Windows and macOS
the margin is measured from the work area, so it keeps clear of the taskbar, menu bar and Dock.
Dragging the pill sets `corner` and `offset`, `{"x": 300, "y": 14}`: the gaps from the pill to
that corner's side edge and its top or bottom edge, used in place of `margin`.
The daemon watches the file, so changes apply within about two seconds, whether made in the
settings window or by hand. A save that leaves the file invalid (say, halfway through an edit)
keeps the last good config and logs why.

## Screenshots

The images in `docs/` are drawn by the real overlay code with made up sessions. After changing
how the overlay looks, regenerate them with `cargo run --release --example screenshots`.

## License

MIT, see [LICENSE](LICENSE).
