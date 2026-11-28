# glance

[![CI](https://github.com/PhilipK/glance/actions/workflows/ci.yml/badge.svg)](https://github.com/PhilipK/glance/actions/workflows/ci.yml)

**Know what every Claude Code and Copilot CLI session is doing without switching windows.**

<p align="center">
  <img src="docs/hero.gif" alt="glance in a screen corner: sessions work, one finishes, one asks for permission, hovering opens the panel" width="500">
</p>

glance is a tiny always on top overlay for Claude Code and GitHub Copilot CLI. One dot per running
`claude` or `copilot` session sits in a screen corner, above fullscreen video and games, and lights
up the moment a session finishes or needs you. Hover it for the details, click a row to jump
straight to that terminal.

* **See it at a glance:** working, done, asking, failed, idle, each with its own color and motion.
* **Never miss a prompt:** permission prompts and questions pulse orange, name the project and
  play a sound.
* **Subagents included:** small dots orbit a session while its subagents run.
* **Plan usage built in:** the pill's border fills up as you spend your 5 hour limit, and a
  countdown shows when you can resume after hitting it.
* **Jump back in one click** (or one global shortcut) to the right terminal window and kitty tab.
* **Stays out of the way:** auto hide mode keeps it invisible until something needs you.

Built for KDE Plasma (Wayland); also runs on Windows and macOS (see [Platforms](#platforms)).

## What the dots mean

<p align="center">
  <img src="docs/states.png" alt="pill states: working, subagents, your move, question, failed, idle, compacting, task list, auto mode denied" width="370">
</p>

Each session is one round dot. Its color and motion tell its status:

| Dot | Meaning |
| --- | --- |
| purple ring with a bright piece running around it | working |
| filled green | turn finished, your move |
| filled pulsing orange, orange pill border, project name shown | permission prompt or question |
| filled pulsing red | turn failed (API error, rate limit) |
| hollow gray ring | idle / interrupted |
| purple ring squeezing onto a core | compacting context (`/compact` or automatic) |
| thin green bar under the dot | task list progress, filling as tasks get done |
| small red corner badge | auto mode refused a tool call this turn |

### Optional: a shape per session

With several sessions open, glance can draw each one as its own shape (one of 15) instead of a
circle, so two sessions in the same repo are easy to tell apart. Colors and motion mean the same
as above. A session gets a shape no other running session has when it starts, and a new one after
`/clear`; resuming keeps it. Set `session_shapes` to `false` in the [config](#config) to keep
every session a plain round dot.

<p align="center">
  <img src="docs/shapes.png" alt="all 15 session shapes, idle, working, finished and asking" width="360">
</p>

Hover the pill to expand it: project, session title, current tool or last answer, and time in
that state. Left click a row to jump to its terminal window; right click to dismiss it until its
status changes. The cog at the bottom right opens the [settings](#settings) window.

<p align="center">
  <img src="docs/panel.png" alt="expanded panel listing four sessions with subagents and plan usage" width="500">
</p>

Subagents show up too: in the pill, small dots orbit a session's dot, one per running subagent.
In the panel each session lists its subagents (up to four, then "+N more") with their type or
task, current tool and run time. Finished ones linger for 20 s.

A session with a task list (Claude's TaskCreate/TaskUpdate tools, or TodoWrite) gets a line
with a progress pie, `2/5`, and the task in progress, or the next one up. The list stays across
turns until every task is done. When auto mode's classifier refuses a call, a red line names it
and the verdict (`Denied 2× · Bash · terraform apply · Production Deploy`); Claude carries on
without it, so the dot keeps its status and only gets the badge. Denials clear with the next
prompt. Compacting shows its own dot and returns to the previous state afterwards, without a
sound.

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

Claude Code only hands usage to status line commands, not to hooks, so `glance install` puts
`glance statusline` in front of your status line: it forwards `rate_limits` to the daemon and
then runs your original command (kept in `~/.config/glance/statusline.json`) with the same
input, so the status line looks the same. Without a status line of your own it prints nothing.
`glance uninstall` restores the original. Usage needs a Claude subscription (API key sessions
have no `rate_limits`) and updates whenever a session redraws its status line. The ring and
panel line can be turned off with `show_session_limit`; the countdown always shows. Set
`session_limit_levels` to `false` to keep the ring and bar one steady color (`usage`) instead of
changing with the level.

## How it works

* Claude Code hooks (`SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`,
  `Notification`, `Stop`, `PreCompact`, `PermissionDenied`, `TaskCreated`, ...) run `glance hook`, which forwards the event JSON plus the terminal's
  process chain to the daemon over a local socket (`$XDG_RUNTIME_DIR/glance.sock` on Linux). It
  takes about 2 ms and exits silently when the daemon is down.
* The daemon draws in software with tiny-skia and fontdue. On Linux it is a wlr layer shell
  surface on the overlay layer, so it draws above fullscreen windows.
* Sessions vanish when their `claude` or `copilot` process exits. Interrupts (Esc) fire no hook, so the daemon
  peeks at the transcript tail to notice them.
* Jumping to a session raises the terminal window through a one shot KWin script. If kitty remote
  control is on (`KITTY_LISTEN_ON` set), it also switches to the right kitty tab first.

## Copilot CLI

`glance install` also writes `~/.copilot/hooks/glance.json` (or `$COPILOT_HOME/hooks/`) when that
directory exists; run it again after installing Copilot CLI. Copilot sessions show in the same
pill, tagged "Copilot" in the panel. The hooks use Copilot's Claude style event names
(`PreToolUse`, `Stop`, ...), which make it send Claude shaped payloads. Differences from Claude Code:

* No subagent dots: Copilot documents no Claude style alias for its subagent start event.
* Finished turns read "Done" instead of the last answer, as Copilot's stop event carries no text.
* Permission prompts come from the `permission_prompt` notification; `PermissionRequest` is not
  hooked since Copilot fires it before deciding whether a prompt is needed.
* Esc interrupts are not detected (glance only knows Claude's transcript format), so an
  interrupted session stays "working" until its next event.
* Only errors Copilot cannot retry past (`recoverable: false`) turn the dot red.

`glance uninstall` removes the file again.

## Install (Linux)

```sh
cargo build --release
install -Dm755 target/release/glance ~/.local/bin/glance
~/.local/bin/glance install     # hooks + status line wrapper in ~/.claude/settings.json, systemd user service
```

`glance uninstall` removes them again. Running sessions pick up the hooks without a restart.

Optional, for tab switching in kitty, add to `kitty.conf` and restart kitty:

```
allow_remote_control socket-only
listen_on unix:${XDG_RUNTIME_DIR}/kitty-{kitty_pid}
```

## Platforms

The same binary builds on all three; `glance install` sets up hooks and login autostart for each.

| | Linux (KDE Wayland) | Windows 10/11 | macOS |
| --- | --- | --- | --- |
| Window | wlr layer shell, overlay layer | topmost layered window, no taskbar button, never takes focus | menu bar item, panel in a borderless window at status level on all Spaces, no Dock icon |
| Above fullscreen | yes, also games | borderless/windowed fullscreen only; exclusive fullscreen games cover it | yes, including fullscreen Spaces (as the corner pill) |
| Jump | KWin script raises the terminal window | raises the terminal window (Windows Terminal, VS Code, conhost); no tab switching | activates the terminal app; picks the app, not the exact window/tab |
| kitty tab switching | yes | n/a | yes |
| Autostart | systemd user service | `HKCU\…\Run` value starting `glanced.exe` | LaunchAgent `net.local.glance` |
| Socket / state | `$XDG_RUNTIME_DIR` | named pipe `\\.\pipe\glance-<user>`, state in `%LOCALAPPDATA%\glance` | `~/Library/Caches/glance` |
| Config | `~/.config/glance/config.json` | `%APPDATA%\glance\config.json` | `~/.config/glance/config.json` |
| Sounds | `pw-play`, freedesktop sounds | Windows Media sounds, `volume` ignored | `afplay`, system sounds |

Other catches: Windows and macOS builds are compile checked but less tested than Linux. On
macOS, hover is polled from the mouse position (AppKit sends no mouse moves to an inactive app),
so expanding can lag by up to 80 ms, and on macOS 14+ activating another app from the background
can be refused, in which case glance falls back to `open -a`. Sessions only get reaped when the
`claude` or `copilot` process is found in the hook's process chain, which needs a native binary
(`claude`, `copilot`, or their `.exe`), not an npm install running under `node`.

### Windows

```powershell
cargo build --release
mkdir $HOME\.local\bin -Force
copy target\release\glance.exe, target\release\glanced.exe $HOME\.local\bin\
& $HOME\.local\bin\glance.exe install
```

`glanced.exe` is the same daemon built as a GUI program, so starting it at login opens no
console window; keep it next to `glance.exe`. Hooks are written with forward slashes since
Claude Code runs them through Git Bash. `glance quit` stops the daemon, `glance uninstall`
removes hooks and autostart.

Global shortcuts: Windows has none built in for running commands; PowerToys Keyboard Manager
("Remap a shortcut" → Run program) can bind Win+J etc. to `glance.exe toggle`, `jump` and
`autohide`.

### macOS

```sh
cargo build --release
install -m755 target/release/glance ~/.local/bin/glance
~/.local/bin/glance install     # hooks + LaunchAgent
```

Global shortcuts: a Shortcuts.app shortcut with a "Run Shell Script" action (`~/.local/bin/glance
jump`), bound under its details, or skhd / Hammerspoon.

#### Menu bar

<p align="center">
  <img src="docs/menubar.png" alt="the dots in a dark and a light macOS menu bar, next to wifi, battery and the clock" width="440">
</p>

On macOS the dots live in the menu bar instead of a screen corner. They sit on the bare bar,
with Catppuccin Latte colors on a light one (colors you set yourself stay as they are), and the
5 hour usage becomes a small ring after them. Up to 8 dots show, then `+N`. Hovering the item
opens the panel under it; clicking a dot jumps to that session, right clicking dismisses it.
Cmd-drag the item to move it; the spot is remembered.

When the menu bar is out of sight (a fullscreen app, or "Automatically hide and show the menu
bar"), the corner pill takes over until it comes back, so fullscreen video and games still show
it. On a notched MacBook, an item that does not fit next to the notch is hidden by macOS, and the
corner pill should show instead. Set `menu_bar` to `false` to always use the corner.

## Commands

```
glance status     # sessions the daemon knows, as JSON
glance statusline # status line wrapper set up by install: forwards usage limits
glance toggle     # expand/collapse the panel; bind to a global shortcut
glance jump       # focus the session that most needs you; bind to a global shortcut
glance autohide   # toggle auto hide mode; bind to a global shortcut
glance mute       # mute or unmute all sounds; bind to a global shortcut
glance settings   # open the settings window (same as the cog in the panel)
glance quit       # stop the daemon
```

KDE global shortcuts: put a `net.local.glance-jump.desktop` (Exec `glance jump`,
`X-KDE-GlobalAccel-CommandShortcut=true`) in `~/.local/share/applications`, then bind it in
System Settings → Shortcuts. Make one such file per command, e.g.
`net.local.glance-autohide.desktop` with Exec `glance autohide`. Here: Meta+J toggles the list,
Meta+Shift+J jumps, Meta+Ctrl+Shift+J toggles auto hide, Meta+Alt+J mutes.

## Auto hide

In auto hide mode the overlay stays fully hidden (and click through) until a session has
something for you: a finished turn, a permission prompt or question, or a failure. It then shows
the normal pill with all dots. A finished turn hides again once you jump to it, dismiss it, or
after `auto_hide_linger_secs`; questions and failures stay until you look at them or they resolve.
`glance toggle` still opens the panel while hidden.

`glance autohide` flips the mode at runtime and flashes "auto hide on" / "auto hide off" in the
pill. That choice overrides `auto_hide` in the config and survives daemon restarts (it is kept in
`glance-autohide.json` next to the socket/state file; delete it to fall back to the config).

## Sounds

A short sound plays when a session needs you (permission prompt, question or failed turn,
`sound_needs_input`, on by default) and when a turn finishes (`sound_done`, off by default).
Set either to `false` in the config to drop it; `volume` sets the loudness.

`glance mute` silences all sounds at runtime and flashes "sound off"; run it again for
"sound on" plus a sample sound. Muting survives daemon restarts (kept in `glance-mute.json`
next to the socket/state file) and leaves the config flags as they are.

## Settings

Click the cog in the expanded panel (or run `glance settings`) for a settings window with every
option the overlay reacts to: sounds, volume, mute, auto hide, opacity, corner, menu bar (macOS), session shapes
and the usage ring. Changes apply right away, no restart. They are written to the config file
below, keeping everything else in it, and mute and auto hide flip the same runtime switches as
`glance mute` and `glance autohide`. Colors and the margin are only in the file; "Open
config.json" opens it in your default editor. While the file has a syntax error the window
shows it and saves nothing until it is fixed.

<p align="center">
  <img src="docs/settings.png" alt="settings window with toggles for sounds, visibility and look" width="420">
</p>

## Config

`~/.config/glance/config.json` (`%APPDATA%\glance\config.json` on Windows), all fields optional:

```json
{
  "corner": "top-right",
  "margin": 14,
  "sound_needs_input": true,
  "sound_done": false,
  "volume": 0.5,
  "opacity": 0.9,
  "hide_when_empty": true,
  "auto_hide": false,
  "auto_hide_linger_secs": 25,
  "show_session_limit": true,
  "session_limit_levels": true,
  "session_shapes": true,
  "menu_bar": true,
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
color the session dots (purple, green, orange and red in the table above); `attention` also
colors the question border and label, `error` the limit countdown. The usage ring and bar go
`done`, then `warning` from 50%, `attention` from 80% and `error` from 95%, or stay `usage`
with `session_limit_levels` off. `text`, `subtle` and
`faint` are the panel's text shades, `faint` also the idle dot. A malformed color makes the whole
config fall back to defaults, with the reason in the daemon log.

`corner` is one of `top-right`, `top-left`, `bottom-right`, `bottom-left`. On Windows and macOS
the margin is measured from the work area, so it keeps clear of the taskbar, menu bar and Dock.
Changes made in the settings window apply at once. After editing the file by hand, restart the
daemon: `systemctl --user restart glance` on Linux, `glance quit` and log in again or rerun
`glance install` elsewhere.

## Screenshots

The images in `docs/` are drawn by the real overlay code with made up sessions. After changing
how the overlay looks, regenerate them with `cargo run --release --example screenshots`.

## License

MIT, see [LICENSE](LICENSE).
