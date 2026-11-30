//! The little badge beside a working critter. It shows what the session is busy with: a thought
//! bubble while it thinks, a book while it reads, a pencil while it writes and so on, so a glance
//! says more than "working".

use crate::render::{Painter, Rgba};
use crate::state::Session;
use std::f32::consts::{PI, TAU};
use tiny_skia::{Path, PathBuilder, Rect};

/// What a working session is up to, as far as its badge goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Busy {
    /// Between tool calls, or starting a subagent.
    Think,
    /// Reading files.
    Read,
    /// Grep, glob and the like.
    Search,
    /// Editing or writing files.
    Write,
    /// A shell command.
    Run,
    /// Fetching or searching the web.
    Web,
    /// Updating the task list or the plan.
    Plan,
    /// Nothing to do but wait for background agents.
    Tea,
    /// Any other tool: MCP servers, skills.
    Tool,
    /// Compacting its context.
    Squeeze,
    /// Gone quiet for a while.
    Quiet,
}

impl Busy {
    pub fn all() -> [Busy; 11] {
        use Busy::*;
        [Think, Read, Search, Write, Run, Web, Plan, Tea, Tool, Squeeze, Quiet]
    }

    pub fn of(s: &Session) -> Busy {
        if s.compacting.is_some() {
            return Busy::Squeeze;
        }
        if s.quiet_since.is_some() {
            return Busy::Quiet;
        }
        if s.awaiting_background() {
            return Busy::Tea;
        }
        Busy::of_tool(s.activity.split(" · ").next().unwrap_or_default())
    }

    /// The badge for a tool name, as Claude Code or Copilot CLI spell it.
    pub fn of_tool(name: &str) -> Busy {
        match name.trim().to_ascii_lowercase().replace(['_', '-', ' '], "").as_str() {
            "" | "thinking" | "agent" | "task" => Busy::Think,
            "read" | "view" | "notebookread" | "cat" => Busy::Read,
            "grep" | "glob" | "ls" | "search" | "find" | "toolsearch" | "lsp" => Busy::Search,
            "edit" | "write" | "multiedit" | "notebookedit" | "create" | "strreplaceeditor" | "applypatch" => Busy::Write,
            "bash" | "powershell" | "shell" | "bashoutput" | "killshell" | "monitor" => Busy::Run,
            "webfetch" | "websearch" | "fetch" => Busy::Web,
            "todowrite" | "updatetodo" | "taskcreate" | "taskupdate" | "tasklist" | "exitplanmode" => Busy::Plan,
            _ => Busy::Tool,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Busy::Think => "thinking",
            Busy::Read => "reading",
            Busy::Search => "searching",
            Busy::Write => "writing",
            Busy::Run => "running",
            Busy::Web => "browsing",
            Busy::Plan => "planning",
            Busy::Tea => "waiting on agents",
            Busy::Tool => "using a tool",
            Busy::Squeeze => "compacting",
            Busy::Quiet => "quiet",
        }
    }
}

/// Points in badge units around a center: the badge is about 5 units in radius, one unit `k` px.
struct Pen {
    x: f32,
    y: f32,
    k: f32,
}

impl Pen {
    fn at(&self, u: f32, v: f32) -> (f32, f32) {
        (self.x + u * self.k, self.y + v * self.k)
    }

    fn poly(&self, pts: &[(f32, f32)], close: bool) -> Option<Path> {
        let mut pb = PathBuilder::new();
        for (i, &(u, v)) in pts.iter().enumerate() {
            let (x, y) = self.at(u, v);
            if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        if close {
            pb.close();
        }
        pb.finish()
    }

    fn dot(&self, p: &mut Painter, u: f32, v: f32, r: f32, c: Rgba) {
        let (x, y) = self.at(u, v);
        p.circle(x, y, r * self.k, c);
    }

    fn ring(&self, p: &mut Painter, u: f32, v: f32, r: f32, w: f32, c: Rgba) {
        let (x, y) = self.at(u, v);
        p.ring(x, y, r * self.k, w * self.k, c);
    }

    fn fill(&self, p: &mut Painter, pts: &[(f32, f32)], c: Rgba) {
        if let Some(path) = self.poly(pts, true) {
            p.fill_shape(&path, c);
        }
    }

    /// A line through `pts` with round ends, `w` units wide.
    fn line(&self, p: &mut Painter, pts: &[(f32, f32)], w: f32, c: Rgba) {
        if let Some(path) = self.poly(pts, false) {
            p.stroke_dash(&path, w * self.k, 1000.0, 1.0, 0.0, c);
        }
    }

    /// An upright ellipse outline around the center.
    fn oval(&self, p: &mut Painter, ru: f32, rv: f32, w: f32, c: Rgba) {
        let (x, y) = self.at(-ru, -rv);
        let rect = Rect::from_xywh(x, y, (2.0 * ru * self.k).max(0.01), 2.0 * rv * self.k);
        if let Some(path) = rect.and_then(PathBuilder::from_oval) {
            p.stroke_dash(&path, w * self.k, 1000.0, 1.0, 0.0, c);
        }
    }
}

/// Draw the badge for `what` centered on (`x`, `y`), `k` px to a unit, at time `t` in seconds. Who it
/// is about is to its left with a `side` of -1, or to its right with 1.
pub fn draw(p: &mut Painter, x: f32, y: f32, k: f32, t: f32, what: Busy, side: f32) {
    let pen = Pen { x, y, k };
    let (bg, c) = (p.pal.background, p.pal.working);
    if !matches!(what, Busy::Think | Busy::Quiet) {
        pen.dot(p, 0.0, 0.0, 5.0, bg);
    }
    match what {
        Busy::Think => think(p, &pen, t, 1.0, c, side),
        Busy::Quiet => think(p, &pen, t, 0.3, c.a(0.5), side),
        Busy::Read => read(p, &pen, t, c),
        Busy::Search => search(p, &pen, t, c),
        Busy::Write => write(p, &pen, t, c),
        Busy::Run => run(p, &pen, t, c),
        Busy::Web => web(p, &pen, t, c),
        Busy::Plan => plan(p, &pen, t, c),
        Busy::Tea => tea(p, &pen, t, c),
        Busy::Tool => tool(p, &pen, t, c),
        Busy::Squeeze => squeeze(p, &pen, t, c),
    }
}

/// A thought bubble, its three dots going up in a wave.
fn think(p: &mut Painter, pen: &Pen, t: f32, speed: f32, c: Rgba, side: f32) {
    let bg = p.pal.background;
    let puffs = [(-1.9, 0.3, 2.3), (1.9, 0.3, 2.3), (0.0, -0.8, 2.7), (0.0, 1.1, 2.2), (3.5 * side, 3.4, 0.8)];
    for &(u, v, r) in &puffs {
        pen.dot(p, u, v, r + 0.7, c.a(0.55));
    }
    for &(u, v, r) in &puffs {
        pen.dot(p, u, v, r, bg);
    }
    for i in 0..3 {
        let u = (t * 1.3 * speed - i as f32 * 0.16).fract();
        let lift = (u * TAU).sin().max(0.0);
        pen.dot(p, (i as f32 - 1.0) * 1.8, 0.4 - lift * 1.1, 0.75, c.a(0.55 + 0.45 * lift));
    }
}

/// An open book, now and then turning a page.
fn read(p: &mut Painter, pen: &Pen, t: f32, c: Rgba) {
    let bg = p.pal.background;
    let page = |side: f32| [(0.0, -1.3), (side * 3.5, -2.1), (side * 3.5, 1.7), (0.0, 2.5)];
    pen.fill(p, &page(-1.0), c);
    pen.fill(p, &page(1.0), c);
    for side in [-1.0, 1.0] {
        for v in [-0.6, 0.5] {
            pen.line(p, &[(side * 0.8, v), (side * 2.7, v - 0.45)], 0.35, bg.a(0.8));
        }
    }
    // The turning page lifts off the right, over the spine, onto the left.
    let f = ((t * 0.6).fract() / 0.45).min(1.0);
    if f < 1.0 {
        let s = (f * PI).sin();
        let xo = 3.5 * (f * PI).cos();
        pen.fill(p, &[(0.0, -1.3), (xo, -2.1 - 0.9 * s), (xo, 1.7 - 0.9 * s), (0.0, 2.5)], crate::critters::over(bg, c, 0.6));
    }
}

/// A magnifying glass going round and round.
fn search(p: &mut Painter, pen: &Pen, t: f32, c: Rgba) {
    let a = t * TAU * 0.6;
    let (u, v) = (-0.7 + 0.8 * a.cos(), -0.7 + 0.8 * a.sin());
    pen.line(p, &[(u + 1.5, v + 1.5), (u + 3.3, v + 3.3)], 1.2, c);
    pen.dot(p, u, v, 2.1, c.a(0.25));
    pen.ring(p, u, v, 2.1, 0.9, c);
    pen.dot(p, u - 0.7, v - 0.7, 0.45, p.pal.text.a(0.8));
}

/// A pencil writing a wavy line, which then fades and starts over.
fn write(p: &mut Painter, pen: &Pen, t: f32, c: Rgba) {
    let u = (t * 0.55).fract();
    let (x0, x1) = (-3.3, 1.6);
    let wave = |x: f32| 2.4 + 0.55 * (x * 2.6).sin();
    let done = (u / 0.8).min(1.0);
    let end = x0 + (x1 - x0) * done;
    let fade = if u > 0.8 { 1.0 - (u - 0.8) / 0.2 } else { 1.0 };
    let pts: Vec<(f32, f32)> = (0..=16).map(|i| x0 + (end - x0) * i as f32 / 16.0).map(|x| (x, wave(x))).collect();
    if end > x0 + 0.05 {
        pen.line(p, &pts, 0.55, p.pal.text.a(0.75 * fade));
    }
    // The pencil leans up and to the right from its tip.
    let (tx, ty) = (end, wave(end) - 0.3);
    let lean = 0.95 + 0.12 * (t * 9.0).sin();
    let (dx, dy) = (lean.cos(), -lean.sin());
    let (nx, ny) = (-dy * 0.75, dx * 0.75);
    let along = |d: f32| (tx + dx * d, ty + dy * d);
    let (a, b) = (along(1.3), along(4.6));
    let tip_c = p.pal.text.a(0.9);
    pen.fill(p, &[(tx, ty), (a.0 + nx, a.1 + ny), (a.0 - nx, a.1 - ny)], tip_c);
    pen.fill(p, &[(a.0 + nx, a.1 + ny), (b.0 + nx, b.1 + ny), (b.0 - nx, b.1 - ny), (a.0 - nx, a.1 - ny)], c);
    let e = along(5.4);
    pen.fill(p, &[(b.0 + nx, b.1 + ny), (e.0 + nx, e.1 + ny), (e.0 - nx, e.1 - ny), (b.0 - nx, b.1 - ny)], p.pal.error.a(0.9));
    pen.dot(p, tx, ty, 0.3, p.pal.background);
}

/// A gear turning.
fn run(p: &mut Painter, pen: &Pen, t: f32, c: Rgba) {
    let teeth = 8;
    let turn = t * 1.4;
    let pts: Vec<(f32, f32)> = (0..teeth * 4)
        .map(|i| {
            let a = turn + i as f32 / (teeth * 4) as f32 * TAU;
            let r = if i % 4 < 2 { 3.8 } else { 2.8 };
            (a.cos() * r, a.sin() * r)
        })
        .collect();
    pen.fill(p, &pts, c);
    pen.dot(p, 0.0, 0.0, 1.2, p.pal.background);
}

/// A globe spinning.
fn web(p: &mut Painter, pen: &Pen, t: f32, c: Rgba) {
    let bg = p.pal.background;
    pen.dot(p, 0.0, 0.0, 3.6, c);
    pen.line(p, &[(-3.5, 0.0), (3.5, 0.0)], 0.45, bg);
    pen.line(p, &[(-3.0, -1.8), (3.0, -1.8)], 0.4, bg.a(0.7));
    pen.line(p, &[(-3.0, 1.8), (3.0, 1.8)], 0.4, bg.a(0.7));
    for k in 0..2 {
        let a = (t * 0.7 + k as f32 * 0.5).fract() * PI;
        let ru = 3.6 * a.cos();
        pen.oval(p, ru.abs(), 3.5, 0.45, bg.a(0.3 + 0.7 * a.sin()));
    }
}

/// A checklist ticking itself off.
fn plan(p: &mut Painter, pen: &Pen, t: f32, c: Rgba) {
    let u = (t * 0.4).fract();
    for i in 0..3 {
        let v = -2.4 + i as f32 * 2.4;
        pen.ring(p, -2.3, v, 0.85, 0.45, c);
        pen.line(p, &[(-0.7, v), (3.0, v)], 0.6, c.a(0.55));
        let at = 0.15 + i as f32 * 0.22;
        if u > at {
            let k = ((u - at) / 0.1).min(1.0);
            let tick = [(-3.0, v - 0.1), (-2.4, v + 0.6), (-1.3, v - 1.0)];
            let mid = if k < 0.4 {
                let f = k / 0.4;
                vec![tick[0], (tick[0].0 + (tick[1].0 - tick[0].0) * f, tick[0].1 + (tick[1].1 - tick[0].1) * f)]
            } else {
                let f = (k - 0.4) / 0.6;
                vec![tick[0], tick[1], (tick[1].0 + (tick[2].0 - tick[1].0) * f, tick[1].1 + (tick[2].1 - tick[1].1) * f)]
            };
            pen.line(p, &mid, 0.6, p.pal.done);
        }
    }
}

/// A cup of tea, steaming, while the young do the work.
fn tea(p: &mut Painter, pen: &Pen, t: f32, c: Rgba) {
    pen.ring(p, 2.1, 1.0, 0.95, 0.55, c);
    pen.fill(p, &[(-2.6, -0.3), (2.2, -0.3), (1.6, 2.4), (-2.0, 2.4)], c);
    pen.line(p, &[(-3.2, 2.9), (2.8, 2.9)], 0.55, c.a(0.7));
    for k in 0..3 {
        let u = (t * 0.45 + k as f32 / 3.0).fract();
        let base = [-1.2, 0.0, 1.2][k];
        let (cu, cv) = (base + 0.5 * (u * TAU + k as f32).sin(), -0.9 - u * 3.4);
        pen.dot(p, cu, cv, 0.55 * (1.0 - 0.4 * u), p.pal.text.a(0.6 * (u * PI).sin()));
    }
}

/// Two sparkles twinkling in turn.
fn tool(p: &mut Painter, pen: &Pen, t: f32, c: Rgba) {
    let star = |u: f32, v: f32, r: f32| -> Vec<(f32, f32)> {
        (0..8)
            .map(|i| {
                let a = i as f32 / 8.0 * TAU - PI / 2.0;
                let rr = if i % 2 == 0 { r } else { r * 0.3 };
                (u + a.cos() * rr, v + a.sin() * rr)
            })
            .collect()
    };
    let tw = |ph: f32| 0.65 + 0.35 * ((t * 2.2 + ph) * PI).sin();
    pen.fill(p, &star(-0.8, 0.8, 4.0 * tw(0.0)), c);
    pen.fill(p, &star(2.4, -2.4, 2.2 * tw(1.0)), c.a(0.85));
}

/// Two arrows pressing in on a dot.
fn squeeze(p: &mut Painter, pen: &Pen, t: f32, c: Rgba) {
    let q = 0.5 + 0.5 * (t * 5.0).sin();
    let gap = 1.6 + 0.9 * (1.0 - q);
    for side in [-1.0, 1.0] {
        let x = side * gap;
        pen.line(p, &[(x + side * 1.4, -1.6), (x, 0.0), (x + side * 1.4, 1.6)], 0.8, c);
    }
    pen.dot(p, 0.0, 0.0, 0.6 + 0.5 * q, c);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tools_map_to_badges() {
        assert_eq!(Busy::of_tool("Thinking"), Busy::Think);
        assert_eq!(Busy::of_tool("Read"), Busy::Read);
        assert_eq!(Busy::of_tool("view"), Busy::Read);
        assert_eq!(Busy::of_tool("Grep"), Busy::Search);
        assert_eq!(Busy::of_tool("MultiEdit"), Busy::Write);
        assert_eq!(Busy::of_tool("str_replace_editor"), Busy::Write);
        assert_eq!(Busy::of_tool("Bash"), Busy::Run);
        assert_eq!(Busy::of_tool("WebSearch"), Busy::Web);
        assert_eq!(Busy::of_tool("TodoWrite"), Busy::Plan);
        assert_eq!(Busy::of_tool("Agent"), Busy::Think);
        assert_eq!(Busy::of_tool("linear list issues"), Busy::Tool);
    }
}
