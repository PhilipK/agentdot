<img src="docs/icon.png" alt="a fox looking out of its hole" width="72" align="right">

# agentimals

[![CI](https://github.com/PhilipK/agentimals/actions/workflows/ci.yml/badge.svg)](https://github.com/PhilipK/agentimals/actions/workflows/ci.yml)

**Every Claude Code and Copilot CLI session is a little animal in your screen corner, one kind per
repository. It climbs out and waves when it needs you.**

<p align="center">
  <img src="docs/hero.gif" alt="agentimals in a screen corner: sessions work, one finishes, one asks for permission, hovering opens the panel" width="500">
</p>

Runs on Linux (built for KDE Plasma on Wayland), Windows and macOS. [Install](#install) ·
[Guide](docs/guide.md) with all the details

## What is it doing?

<p align="center">
  <img src="docs/states.png" alt="an agentimal in each state: working, subagents, your move, question, failed, idle, compacting, quiet, limit reached, each with what it means" width="466">
</p>

<p align="center">
  <img src="docs/badges.png" alt="the badges of a working agentimal: thinking, reading, searching, writing, running, browsing, planning, waiting on agents, using a tool" width="516">
</p>

## Whose is it?

<p align="center">
  <img src="docs/critter-cast.png" alt="all thirteen animals asleep, working, done, asking and failed, and a cat in each of the 12 looks; one animal per repository, sessions in the same one wear different looks" width="628">
</p>

## Hover for the details

<p align="center">
  <img src="docs/panel.png" alt="expanded panel with a note on each part: repository, title, branch and current tool, task list, subagents, question, last answer, denials, usage limits, settings" width="560">
</p>

## Write to a session at work

<p align="center">
  <img src="docs/message.gif" alt="hover a working session, click its speech bubble, write a line, press Enter; Claude gets it when the turn ends" width="500">
</p>

Claude Code only. Off until you turn on "Message bubble" in the settings ([more](docs/guide.md#messages)).

## How much of the plan is left?

<p align="center">
  <img src="docs/limits.png" alt="the sky as a day: morning at 32 percent used, afternoon at 63, dusk at 88, and night with a countdown once the limit is reached" width="528">
</p>

## Make it yours

<p align="center">
  <img src="docs/styles.png" alt="the same four sessions as a burrow, as tiles and in the classic style" width="500">
</p>

<p align="center">
  <img src="docs/layouts.png" alt="the pill as a row and as a column, each at normal and at large size" width="500">
</p>

Plain dots, when faces are too much:

<p align="center">
  <img src="docs/dots.png" alt="plain dots in each state" width="466">
</p>

On macOS they live in the menu bar:

<p align="center">
  <img src="docs/menubar.png" alt="agentimals in a dark and a light macOS menu bar, next to wifi, battery and the clock" width="440">
</p>

The cog in the panel opens the settings. Colors and a few more options are in the
[config file](docs/guide.md#config).

<p align="center">
  <img src="docs/settings.png" alt="settings window with cards for sounds, when to show, the pill, panel and usage, and the field guide" width="640">
</p>

## Install

Build it as below, or put the files from a [release](https://github.com/PhilipK/agentimals/releases) in
`~/.local/bin` and run only the last line.

**Linux**

```sh
cargo build --release
install -Dm755 target/release/agentimals ~/.local/bin/agentimals
~/.local/bin/agentimals install
```

**macOS**

```sh
cargo build --release
mkdir -p ~/.local/bin
install -m755 target/release/agentimals ~/.local/bin/agentimals
~/.local/bin/agentimals install
```

**Windows**

```powershell
cargo build --release
mkdir $HOME\.local\bin -Force
copy target\release\agentimals.exe, target\release\agentimalsd.exe $HOME\.local\bin\
& $HOME\.local\bin\agentimals.exe install
```

`install` adds the hooks and a status line wrapper to your Claude Code settings (the wrapper runs
your own status line and reads the plan usage), the hooks to Copilot CLI if you have it, and starts
agentimals at login. `uninstall` takes it all out again. Running sessions pick up the hooks without
a restart.

See the guide for [what differs per platform](docs/guide.md#platforms), [tab switching in
kitty](docs/guide.md#linux), [Copilot CLI](docs/guide.md#copilot-cli) and [upgrading from
agentdot](docs/guide.md#upgrading-from-agentdot).

## Commands

Bind these to global shortcuts ([how](docs/guide.md#platforms)):

| | |
| --- | --- |
| `agentimals jump` | go to the session that most needs you |
| `agentimals toggle` | open or close the panel |
| `agentimals autohide` | stay hidden until a session needs you, on or off |
| `agentimals mute` | sounds on or off |

[All commands](docs/guide.md#commands)

## License

MIT, see [LICENSE](LICENSE).
