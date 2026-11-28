# glance

A tiny always on top overlay for Claude Code sessions on KDE Plasma (Wayland).

It sits in a screen corner as a small pill with one dot per running `claude` session, stays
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

## How it works

* Claude Code hooks (`SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`,
  `Notification`, `Stop`, ...) run `glance hook`, which forwards the event JSON plus the terminal's
  process chain to the daemon over `$XDG_RUNTIME_DIR/glance.sock`. It takes about 2 ms and exits
  silently when the daemon is down.
* The daemon is a wlr layer shell surface on the overlay layer (so it draws above fullscreen
  windows), rendered in software with tiny-skia and fontdue.
* Sessions vanish when their `claude` process exits. Interrupts (Esc) fire no hook, so the daemon
  peeks at the transcript tail to notice them.
* Jumping to a session raises the terminal window through a one shot KWin script. If kitty remote
  control is on (`KITTY_LISTEN_ON` set), it also switches to the right kitty tab first.

## Install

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

## Commands

```
glance status   # sessions the daemon knows, as JSON
glance toggle   # expand/collapse the panel; bind to a global shortcut
glance jump     # focus the session that most needs you; bind to a global shortcut
glance autohide # toggle auto hide mode; bind to a global shortcut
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
`$XDG_RUNTIME_DIR/glance-autohide.json`; delete that file to fall back to the config).

## Config

`~/.config/glance/config.json`, all fields optional:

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

`corner` is one of `top-right`, `top-left`, `bottom-right`, `bottom-left`. Restart the service
after editing: `systemctl --user restart glance`.
