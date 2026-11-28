# Session Shapes Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Draw each session's dot as its own shape from a fixed set of 15, so sessions can be told apart at a glance.

**Architecture:** A new `shapes` module owns the shape set, its tiny-skia path geometry and the pick-an-unused-shape rule. `state` assigns a shape per session (new on startup and `/clear`). `overlay` draws the dot through the shape path with the existing status colors and animations; a config flag falls back to circles.

**Tech Stack:** Rust, tiny-skia 0.12 (paths, `StrokeDash`), serde. No new dependencies (randomness from `std::hash`).

**Spec:** `docs/superpowers/specs/2026-11-28-session-shapes-design.md`

## Global Constraints

* Work only in the worktree `/home/philip/src/glance-session-shapes` (branch `session-shapes`), per `AGENTS.md`; finish with rebase on main, `merge --ff-only`, push.
* No new crates.
* Config key `session_shapes`, bool, default `true`; `false` draws today's circles exactly.
* Shape set: circle, square, diamond, triangle, inverted triangle, pentagon, hexagon, star, plus, heart, crescent, teardrop, hourglass, bolt, capsule (swap any that don't read at size, keeping 15).
* New shape on `SessionStart` source `startup` or `clear`; `resume` and `compact` keep it.
* No two live sessions share a shape while unused shapes remain; when all are taken, pick the least used.
* Subagent satellites stay circles. Status colors unchanged.
* Old state files without a shape must still load.

## Review Focus

* Daemon restart with sessions already in the state file: shapes persist, and sessions loaded without one (old file) get one on their next event without colliding.
* A 16th session: gets a least-used shape rather than panicking or looping.
* `/clear` in a session: its old shape is released and it does not get the same one back when others are free.
* `session_shapes: false`: pill and panel pixel-identical in layout to circles (only DOT size change applies).
* Small shapes (plus, bolt, crescent) at 1x scale: still distinguishable from circle in the rendered sheet.

---

### Task 1: Shape set and picking

**Files:**
- Create: `src/shapes.rs`
- Modify: `src/lib.rs` (add `pub mod shapes;`)

**Interfaces:**
- Produces:
  - `#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)] pub enum Shape { Circle, Square, Diamond, Triangle, TriangleDown, Pentagon, Hexagon, Star, Plus, Heart, Crescent, Teardrop, Hourglass, Bolt, Capsule }`
  - `pub const ALL: [Shape; 15]`
  - `pub fn pick(in_use: &[Shape], seed: u64) -> Shape` — uniformly among shapes with the lowest use count in `in_use` (so unused ones first), chosen by `seed % candidates.len()`.
  - `pub fn path(shape: Shape, cx: f32, cy: f32, r: f32) -> tiny_skia::Path` — closed outline centered on (cx, cy), fitting the circle of radius `r`, scaled per shape for similar visual weight (e.g. square side ≈ 1.6r, star outer r, inner ≈ 0.45r).
  - `pub fn seed(key: &str, ts: u64) -> u64` — `DefaultHasher` over both.

- [ ] **Step 1: Write the failing tests** in `src/shapes.rs` `mod tests`:
  - `pick_prefers_unused`: `in_use = ALL[..14]`, any seed → `ALL[14]`.
  - `pick_spreads_over_unused`: with `in_use = []`, seeds 0..15 give 15 distinct shapes.
  - `pick_least_used_when_full`: `in_use = ALL ++ ALL[..14]` → `ALL[14]`.
  - `paths_fit_radius`: for every shape, `path(s, 10.0, 10.0, 5.0).bounds()` lies within `[4.9, 15.1]` on both axes and is at least 6 wide and 6 tall.
  - `shape_serde_roundtrip`: `serde_json::to_string(&Shape::Bolt)` round-trips.
- [ ] **Step 2: Run** `cargo test --lib shapes` — expect compile failure (module missing).
- [ ] **Step 3: Implement** the enum, `ALL`, `pick`, `seed`, `path`. Curved shapes (heart, teardrop, crescent, capsule) use cubic/quad curves; crescent is an outer arc minus an offset inner arc as one closed outline.
- [ ] **Step 4: Run** `cargo test --lib shapes` — all pass.
- [ ] **Step 5: Commit** `Add session shape set and picking`.

### Task 2: Assign shapes to sessions

**Files:**
- Modify: `src/state.rs` (Session struct, `apply`, tests)
- Modify: `examples/screenshots.rs` (`session()` constructor gets `shape: None`)

**Interfaces:**
- Consumes: `shapes::{Shape, pick, seed}`
- Produces: `Session.shape: Option<Shape>` (`#[serde(default, skip_serializing_if = "Option::is_none")]`); `Session::shape(&self) -> Shape` returning `self.shape.unwrap_or(Shape::Circle)`.

- [ ] **Step 1: Write the failing tests** in `state.rs` tests:
  - `sessions_get_distinct_shapes`: 15 sessions (ids `s0..s14`) each sending `SessionStart startup` → 15 distinct `shape` values, all `Some`.
  - `clear_gets_new_shape_resume_keeps`: session `s1` startup → shape A; `SessionStart resume` → still A; `SessionStart compact` → still A; `SessionStart clear` → `Some` and != A (only one session live, so 14 free).
  - `old_state_without_shape_loads`: extend `old_state_with_subagent_count_loads` style JSON without `shape`; loads with `shape == None`; a following `PreToolUse` event for it sets `Some`.
- [ ] **Step 2: Run** `cargo test --lib state` — expect failures.
- [ ] **Step 3: Implement**: in `apply`, after the session entry exists, if `shape` is `None` assign one; on `SessionStart` with source `startup` or `clear`, reassign. Assignment: collect shapes of the other sessions, `pick(&others, seed(&id, now))`.
- [ ] **Step 4: Run** `cargo test --lib state` — all pass; `cargo build --examples` builds.
- [ ] **Step 5: Commit** `Give each session its own shape`.

### Task 3: Draw shapes, config, docs

**Files:**
- Modify: `src/render.rs` (Painter path helpers)
- Modify: `src/overlay.rs` (`DOT`, `draw_dot`, `draw_dot_marks`, panel dot)
- Modify: `src/config.rs` (`session_shapes`)
- Modify: `examples/screenshots.rs` (shape sheet, states use shapes), `README.md`, `docs/*.png|gif` (regenerated)

**Interfaces:**
- Consumes: `shapes::path`, `Session::shape()`
- Produces:
  - `Painter::fill_shape(&mut self, path: &Path, c: Rgba)`, `Painter::stroke_shape(&mut self, path: &Path, width: f32, c: Rgba)`, `Painter::stroke_dash(&mut self, path: &Path, width: f32, on: f32, off: f32, offset: f32, c: Rgba)` (round caps; uses `tiny_skia::StrokeDash`).
  - `Config.session_shapes: bool` (default `true`).
  - `draw_dot(p, cx, cy, s, t, shapes: bool)`.

- [ ] **Step 1: Write the failing test** in `config.rs` (or existing config tests): `{}` parses with `session_shapes == true`; `{"session_shapes": false}` gives `false`.
- [ ] **Step 2: Run** `cargo test --lib config` — fails; then add the field and default; rerun — passes.
- [ ] **Step 3: Implement drawing.** `DOT` 9.0 → 11.0. When `shapes` is on, `draw_dot` builds `shapes::path(s.shape(), cx, cy, DOT/2 - 0.5)` and draws per status:
  - Idle: `stroke_shape` 1.3, faint.
  - Working: `stroke_shape` 1.6 at 0.22 alpha, plus `stroke_dash` 1.6 with `on` ≈ 35% of the outline length, `off` the rest, `offset` advancing with `t` (0.8 laps/s, ×0.6 when `awaiting_background()`).
  - Working + compacting: the path at radius scaling from 1.0 to 0.45 over a 1.1 s cycle, stroke alpha rising as it shrinks, small filled core circle.
  - Done: unseen → filled plus halo circle as today; seen → filled at 0.55 alpha.
  - NeedsInput / Error: filled plus the expanding pulse ring as today.
  - When off, the existing circle code runs unchanged.
  Outline length for the dash: sum segment lengths of `path` flattened, or approximate by `2π r`; either is acceptable.
  Re-check `draw_dot_marks` and satellite radius against the 11 px dot (bar below, badge at top right stay inside the 22 px pill).
- [ ] **Step 4: Visual check.** Add `shapes()` to `examples/screenshots.rs`: a grid of all 15 shapes × {idle, working, done, question} written to `docs/shapes.png`, and have `states()` use shaped sessions. Run `cargo run --release --example screenshots`, open `docs/shapes.png` and `docs/states.png`; every shape distinguishable from its neighbours at 1x. Swap any shape that isn't (update `ALL`, the enum, Task 1 tests).
- [ ] **Step 5: README.** Dot table: note that each session's dot has its own shape, colors as listed; config table gets `session_shapes`; embed `docs/shapes.png` under "What the dots mean".
- [ ] **Step 6: Full check.** `cargo test` all pass; `cargo clippy --all-targets` adds no warnings in changed lines.
- [ ] **Step 7: Commit** `Draw sessions as shapes`, then rebase on main, `git -C /home/philip/src/glance merge --ff-only session-shapes`, push, remove the worktree and branch.
