# Session shapes

## Intent

With several sessions open, often in the same repo, the pill's identical dots don't say which
is which without hovering. Each session gets its own shape when it starts, so at a glance:
"the triangle is still spinning, that's the migration job, and it has run a long time".
Distinguishing the job matters, not the repo: two sessions in one repo get different shapes.

## Goals

* Every live session's dot is drawn as a distinct shape from a fixed set of about 15.
* Status keeps reading the same way: color and animation, applied to the shape.
* The panel row shows the same shape, so the user learns shape to job there.
* Configurable on/off.

## Non goals

* Pictorial icons, emoji, user picked icons per session.
* Showing the shape in the terminal tab title (possible later via the hook `terminalSequence`
  output, but `glance hook` would have to wait on the daemon for the assignment).
* Shapes for subagent satellites; they stay small circles.

## Anti goals

* Two live sessions with the same shape while unused shapes remain.
* A pill that grows per session beyond today's spacing, or a status that's harder to read.

## Approaches

* **A. The shape is the dot** (picked): geometric paths tinted and animated by status. Keeps one
  mark per session and the pill's width; plain shapes stay legible at this size.
* B. Round status dot plus an icon beside it: more pictorial icons, but ~10px wider per session
  and two marks to read.
* C. Icon font or emoji: richest set, but fontdue renders monochrome only, fonts differ per OS,
  and pictograms blur at ~10px.

## Design

* **Assignment.** A session gets a shape when the daemon first sees it, and a new one on
  `SessionStart` with source `startup` or `clear` (`/clear` counts as a new job). `resume` and
  `compact` keep it. Pick at random among shapes no live session uses; if all are taken, pick
  the least used. Stored on `Session` so it survives a daemon restart.
* **Drawing by status** (same colors as today):
  * working: faint shape outline plus a bright segment travelling around it (animated dash
    offset on the outline), the shape's version of the spinner; slower while only background
    agents run, as today
  * done: filled, with the soft halo while unseen, dimmed once seen
  * question / failed: filled plus the expanding pulse
  * idle: hollow outline
  * compacting: outline squeezing in onto a small filled core
* **Size.** Dot grows from 9px to about 11px so shapes stay distinct; the pill height and the
  satellites, task bar and denial badge positions adjust to match.
* **Set** (my call, the builder confirms legibility from a rendered sheet and swaps weak ones):
  circle, square, diamond, triangle, inverted triangle, pentagon, hexagon, star, plus, heart,
  crescent, teardrop, hourglass, bolt, capsule. Shapes are normalized to similar visual weight.
* **Config.** `session_shapes` (bool, default `true`; my call). Off draws today's circles.
* **Docs.** README dot table, `states.png` and the screenshot sheet updated.

## Left to the builder

Exact path geometry, the dash length and speed, the final pixel size, and swapping shapes that
don't read at size.
