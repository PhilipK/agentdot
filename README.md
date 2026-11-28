# glance

A tiny always on top overlay for Claude Code and GitHub Copilot CLI sessions. Built for KDE Plasma (Wayland); also runs
on Windows and macOS (see [Platforms](#platforms)).

It sits in a screen corner as a small pill with one dot per running `claude` or `copilot` session, stays
visible above fullscreen video and games, and changes color when a session needs you.

| Dot | Meaning |
| --- | --- |
| spinning purple ring | working |
| green | turn finished, your move |
| pulsing orange, orange pill border, project name shown | permission prompt or question |
| pulsing red | turn failed (API error, rate limit) |
| hollow gray | idle / interrupted |

Hover the pill to expand it: project, session title, current tool or last answer, and time in
that state. Left click a row to jump to its terminal window; right click to dismiss it until its
status changes.

Subagents show up too: in the pill, small dots orbit a session's dot, one per running subagent.
In the panel each session lists its subagents (up to four, then "+N more") with their type or
task, current tool and run time. Finished ones linger for 20 s.

## How it works

* Claude Code hooks (`SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`,
  `Notification`, `Stop`, ...) run `glance hook`, which forwards the event JSON plus the terminal's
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
~/.local/bin/glance install     # hooks in ~/.claude/settings.json + systemd user service
```

`glance uninstall` removes both. Running sessions pick up the hooks without a restart.

Optional, for tab switching in kitty, add to `kitty.conf` and restart kitty:

```
allow_remote_control socket-only
listen_on unix:${XDG_RUNTIME_DIR}/kitty-{kitty_pid}
```

## Platforms

The same binary builds on all three; `glance install` sets up hooks and login autostart for each.

| | Linux (KDE Wayland) | Windows 10/11 | macOS |
| --- | --- | --- | --- |
| Window | wlr layer shell, overlay layer | topmost layered window, no taskbar button, never takes focus | borderless window at status level on all Spaces, no Dock icon |
| Above fullscreen | yes, also games | borderless/windowed fullscreen only; exclusive fullscreen games cover it | yes, including fullscreen Spaces |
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

## Commands

```
glance status   # sessions the daemon knows, as JSON
glance toggle   # expand/collapse the panel; bind to a global shortcut
glance jump     # focus the session that most needs you; bind to a global shortcut
glance autohide # toggle auto hide mode; bind to a global shortcut
glance quit     # stop the daemon
```

KDE global shortcuts: put a `net.local.glance-jump.desktop` (Exec `glance jump`,
`X-KDE-GlobalAccel-CommandShortcut=true`) in `~/.local/share/applications`, then bind it in
System Settings → Shortcuts. Make one such file per command, e.g.
`net.local.glance-autohide.desktop` with Exec `glance autohide`. Here: Meta+J toggles the list,
Meta+Shift+J jumps, Meta+Ctrl+Shift+J toggles auto hide.

## Auto hide

In auto hide mode the overlay stays fully hidden (and click through) until a session has
something for you: a finished turn, a permission prompt or question, or a failure. It then shows
the normal pill with all dots. A finished turn hides again once you jump to it, dismiss it, or
after `auto_hide_linger_secs`; questions and failures stay until you look at them or they resolve.
`glance toggle` still opens the panel while hidden.

`glance autohide` flips the mode at runtime and flashes "auto hide on" / "auto hide off" in the
pill. That choice overrides `auto_hide` in the config and survives daemon restarts (it is kept in
`glance-autohide.json` next to the socket/state file; delete it to fall back to the config).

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
  "auto_hide_linger_secs": 25
}
```

`corner` is one of `top-right`, `top-left`, `bottom-right`, `bottom-left`. On Windows and macOS
the margin is measured from the work area, so it keeps clear of the taskbar, menu bar and Dock.
Restart the daemon after editing: `systemctl --user restart glance` on Linux, `glance quit` and
log in again or rerun `glance install` elsewhere.
