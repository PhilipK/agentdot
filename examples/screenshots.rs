//! Renders the README images in `docs/` with the real overlay code and made up sessions.
//!
//!     cargo run --release --example screenshots

use agentimals::animals::Animal;
use agentimals::config::{Art, Config, Large, Layout, Pick};
use agentimals::critters::{self, Accessory, Critter, Scene, Species};
use agentimals::ipc::now_ms;
use agentimals::limits::{Hit, Window};
use agentimals::overlay::Core;
use agentimals::pet::Pet;
use agentimals::render::{Fonts, Painter, Palette, Rgba};
use agentimals::settings::{self, Home, Model};
use agentimals::state::{Compaction, Denial, Origin, Session, State, Status, Subagent, Task, TaskState};
use std::fs::File;
use std::path::Path;
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, PixmapPaint, Point,
    RadialGradient, SpreadMode, Transform,
};

/// Device px per logical px.
const SCALE: f32 = 2.0;
const MARGIN: f32 = 14.0;

const SUBTLE: Rgba = Rgba::hex(0x9399b2);
const TEXT: Rgba = Rgba::hex(0xcdd6f4);

const MIN: u64 = 60_000;
const HOUR: u64 = 60 * MIN;

fn session(id: &str, project: &str, title: &str, status: Status, activity: &str, since_ago: u64, seen: bool) -> Session {
    let now = now_ms();
    Session {
        id: id.into(),
        cwd: format!("/home/me/src/{project}"),
        title: Some(title.into()),
        status,
        activity: activity.into(),
        origin: Origin::default(),
        transcript: None,
        started: now - 2 * HOUR + id.len() as u64,
        since: now - since_ago,
        last_event: now,
        subagents: Vec::new(),
        spawns: Vec::new(),
        seen,
        limited: false,
        limit_pending: false,
        tasks: Vec::new(),
        denials: Vec::new(),
        compacting: None,
        quiet_since: None,
        pet: Pet::default(),
        critter: Some(critter(species_of(project), Accessory::Plain)),
        edits: None,
        feature: None,
        branch: None,
        left: None,
        titles: Default::default(),
    }
}

fn agent(id: &str, kind: &str, task: &str, activity: &str, started_ago: u64, finished_ago: Option<u64>) -> Subagent {
    let now = now_ms();
    Subagent {
        id: id.into(),
        agent_type: kind.into(),
        description: Some(task.into()),
        activity: activity.into(),
        started: now - started_ago,
        finished: finished_ago.map(|f| now - f),
    }
}

/// A task list with the first `done` finished and the next one in progress.
fn tasks(subjects: &[&str], done: usize) -> Vec<Task> {
    subjects
        .iter()
        .enumerate()
        .map(|(i, subj)| Task {
            id: Some((i + 1).to_string()),
            subject: subj.to_string(),
            active_form: (i == done).then(|| format!("Working on: {}", subj.to_lowercase())),
            state: match i.cmp(&done) {
                std::cmp::Ordering::Less => TaskState::Done,
                std::cmp::Ordering::Equal => TaskState::Active,
                std::cmp::Ordering::Greater => TaskState::Pending,
            },
        })
        .collect()
}

fn denial(what: &str, reason: &str, ago: u64) -> Denial {
    Denial { what: what.into(), reason: Some(reason.into()), at: now_ms() - ago }
}

fn state(sessions: Vec<Session>, used: Option<f32>) -> State {
    let mut st = State::default();
    let now = now_ms();
    for (i, mut s) in sessions.into_iter().enumerate() {
        s.started = now - 3 * HOUR + i as u64 * MIN;
        st.sessions.insert(s.id.clone(), s);
    }
    st.limits.five_hour = used.map(|used| Window { used, resets_at: now + 2 * HOUR + 14 * MIN });
    st.limits.seven_day = used.map(|_| Window { used: 41.0, resets_at: now + 3 * 24 * HOUR });
    st
}

/// Four sessions doing four different things, two subagents on the working one. `stage` 0 has
/// docs and api still working, 1 has docs finished, 2 (the final picture) has api asking.
fn busy_at(stage: u8) -> State {
    let mut web = session(
        "a",
        "webapp",
        "Fix login redirect loop",
        Status::Working,
        "Edit · session.ts",
        3 * MIN + 12_000,
        false,
    );
    web.subagents = vec![
        agent("a1", "Explore", "Find auth middleware", "Grep · redirectTo", 74_000, None),
        agent("a2", "general-purpose", "Write regression tests", "Bash · npm test -- login", 41_000, None),
    ];
    web.pet.context = Some(64);
    web.tasks = tasks(&["Reproduce the loop", "Find the redirect source", "Fix session check", "Add tests", "Update changelog"], 2);
    let api = match stage {
        0 | 1 => session("b", "api", "Add rate limiting", Status::Working, "Bash · cargo test limiter", 50_000, false),
        _ => session(
            "b",
            "api",
            "Add rate limiting",
            Status::NeedsInput,
            "Allow? Bash · Run database migration: npm run migrate -- --env staging",
            18_000,
            false,
        ),
    };
    let docs = match stage {
        0 => session("c", "docs", "Rewrite quickstart", Status::Working, "Read · getting-started.md", 90_000, false),
        _ => session(
            "c",
            "docs",
            "Rewrite quickstart",
            Status::Done,
            "Quickstart rewritten, all examples build.",
            2 * MIN,
            false,
        ),
    };
    let mut infra = session("d", "infra", "Bump terraform providers", Status::Idle, "Ready", 26 * MIN, false);
    infra.denials = vec![denial("Bash · terraform apply", "Production Deploy", 27 * MIN)];
    let (mut api, mut docs) = (api, docs);
    for (s, branch) in [(&mut web, "fix/login-redirect"), (&mut api, "rate-limiting"), (&mut docs, "main"), (&mut infra, "main")] {
        s.branch = Some(branch.into());
    }
    state(vec![web, api, docs, infra], Some(63.0))
}

fn busy() -> State {
    busy_at(2)
}

// --- scene ---------------------------------------------------------------------------------

fn fill_rect(pix: &mut Pixmap, x: f32, y: f32, w: f32, h: f32, shader: tiny_skia::Shader<'static>) {
    let Some(rect) = tiny_skia::Rect::from_xywh(x, y, w, h) else { return };
    let paint = Paint { shader, anti_alias: true, ..Paint::default() };
    pix.fill_rect(rect, &paint, Transform::identity(), None);
}

fn c(hex: u32, a: f32) -> Color {
    let r = Rgba::hex(hex);
    Color::from_rgba8(r.0, r.1, r.2, (a * 255.0) as u8)
}

/// Dark desktop with a soft glow and a terminal window behind the overlay corner.
fn backdrop(w: f32, h: f32) -> Pixmap {
    let (pw, ph) = ((w * SCALE) as u32, (h * SCALE) as u32);
    let mut pix = Pixmap::new(pw, ph).unwrap();
    let (fw, fh) = (pw as f32, ph as f32);
    let bg = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(fw, fh),
        vec![GradientStop::new(0.0, c(0x1e1e2e, 1.0)), GradientStop::new(1.0, c(0x0f0f17, 1.0))],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    fill_rect(&mut pix, 0.0, 0.0, fw, fh, bg);
    for (cx, cy, r, hex, a) in [(0.15, 1.0, 0.75, 0xcba6f7, 0.22), (0.95, 0.0, 0.55, 0x89b4fa, 0.16)] {
        let glow = RadialGradient::new(
            Point::from_xy(fw * cx, fh * cy),
            0.0,
            Point::from_xy(fw * cx, fh * cy),
            fw * r,
            vec![GradientStop::new(0.0, c(hex, a)), GradientStop::new(1.0, c(hex, 0.0))],
            SpreadMode::Pad,
            Transform::identity(),
        )
        .unwrap();
        fill_rect(&mut pix, 0.0, 0.0, fw, fh, glow);
    }

    let mut fonts = Fonts::load();
    let mut p = Painter { pix: &mut pix, scale: SCALE, fonts: &mut fonts, pal: Palette::default() };
    // Terminal window, running off the bottom and left edges.
    let (tx, ty) = (22.0, 46.0);
    let (tw, th) = (w - tx - 64.0, h);
    p.rrect(tx, ty, tw, th, 10.0, Some(Rgba::hex(0x181825).a(0.92)), Some((TEXT.a(0.08), 1.0)));
    p.rrect(tx, ty, tw, 24.0, 10.0, Some(Rgba::hex(0x232336)), None);
    p.rrect(tx, ty + 14.0, tw, 10.0, 0.0, Some(Rgba::hex(0x232336)), None);
    for (i, hex) in [0xf38ba8, 0xf9e2af, 0xa6e3a1].into_iter().enumerate() {
        p.circle(tx + 14.0 + i as f32 * 14.0, ty + 12.0, 4.0, Rgba::hex(hex).a(0.8));
    }
    p.text("claude · webapp", tx + tw / 2.0 - 38.0, ty + 16.0, 10.5, false, SUBTLE.a(0.8));
    // Abstract code lines.
    let lines: &[(f32, &[(f32, u32)])] = &[
        (0.0, &[(28.0, 0xcba6f7), (60.0, 0x89b4fa), (90.0, 0x6c7086)]),
        (1.0, &[(44.0, 0xf9e2af), (120.0, 0x9399b2)]),
        (1.0, &[(36.0, 0xa6e3a1), (70.0, 0x9399b2), (40.0, 0xfab387)]),
        (0.0, &[]),
        (0.0, &[(14.0, 0xcba6f7), (180.0, 0xcdd6f4)]),
        (1.0, &[(150.0, 0x9399b2)]),
        (1.0, &[(96.0, 0x9399b2), (54.0, 0x89b4fa)]),
        (0.0, &[]),
        (0.0, &[(14.0, 0xa6e3a1), (64.0, 0xcdd6f4), (110.0, 0x6c7086)]),
        (1.0, &[(130.0, 0x9399b2)]),
        (1.0, &[(60.0, 0xf38ba8), (80.0, 0x9399b2)]),
        (0.0, &[]),
        (0.0, &[(14.0, 0xcba6f7), (140.0, 0xcdd6f4)]),
    ];
    let mut y = ty + 42.0;
    for (indent, segs) in lines {
        let mut x = tx + 18.0 + indent * 18.0;
        for &(sw, hex) in segs.iter() {
            p.rrect(x, y, sw, 5.0, 2.5, Some(Rgba::hex(hex).a(0.45)), None);
            x += sw + 7.0;
        }
        y += 15.0;
    }
    pix
}

/// Mouse pointer with its tip at logical (`x`, `y`).
fn cursor(pix: &mut Pixmap, x: f32, y: f32) {
    let pts = [(0.0, 0.0), (0.0, 15.0), (4.0, 11.5), (6.8, 17.5), (9.0, 16.5), (6.3, 10.6), (11.2, 10.6)];
    let mut pb = PathBuilder::new();
    for (i, (px, py)) in pts.iter().enumerate() {
        let (px, py) = ((x + px) * SCALE, (y + py) * SCALE);
        if i == 0 { pb.move_to(px, py) } else { pb.line_to(px, py) }
    }
    pb.close();
    let path = pb.finish().unwrap();
    let mut paint = Paint { anti_alias: true, ..Paint::default() };
    paint.set_color(Color::WHITE);
    pix.fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
    paint.set_color(Color::BLACK);
    let stroke = tiny_skia::Stroke { width: 1.2 * SCALE / 2.0, ..Default::default() };
    pix.stroke_path(&path, &paint, &stroke, Transform::identity(), None);
}

/// Logical size of the overlay window, its top left corner in a `w` wide scene, and its pixels.
fn overlay(core: &mut Core) -> ((f32, f32), Pixmap) {
    let (w, h) = core.desired_size();
    ((w as f32, h as f32), core.render(w, h, SCALE).unwrap())
}

fn place(scene: &mut Pixmap, pix: &Pixmap, x: f32, y: f32) {
    let (x, y) = ((x * SCALE).round() as i32, (y * SCALE).round() as i32);
    scene.draw_pixmap(x, y, pix.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
}

/// Overlay posed and drawn into the top right corner of the scene. Returns the overlay's
/// logical origin and size.
fn corner_shot(scene: &mut Pixmap, core: &mut Core, scene_w: f32) -> (f32, f32, f32, f32) {
    let ((w, h), pix) = overlay(core);
    let (x, y) = (scene_w - MARGIN - w, MARGIN);
    place(scene, &pix, x, y);
    (x, y, w, h)
}

fn save_png(pix: &Pixmap, name: &str) {
    let path = Path::new("docs").join(name);
    pix.save_png(&path).unwrap();
    println!("wrote {}", path.display());
}

// --- images --------------------------------------------------------------------------------

/// Sessions work, one finishes, one asks for permission; the pointer glides in, the panel
/// opens over the asking session, the pointer leaves and the pill returns.
fn hero() {
    let (w, h) = (500.0, 392.0);
    let bg = backdrop(w, h);
    let fps = 20.0;
    let (done_at, ask_at, move_at, open_at, close_at, end) = (1.2, 2.4, 3.6, 4.8, 7.8, 8.8);
    let path = Path::new("docs").join("hero.gif");
    let mut enc = gif::Encoder::new(File::create(&path).unwrap(), (w * SCALE) as u16, (h * SCALE) as u16, &[]).unwrap();
    enc.set_repeat(gif::Repeat::Infinite).unwrap();
    let mut prev: Option<Pixmap> = None;
    // Pointer path: from the lower left to the pill, down to the api row (right of its text),
    // then off the bottom.
    let pill_w = Core::demo(Config::default(), busy()).desired_size().0 as f32;
    let pill = (w - MARGIN - pill_w * 0.6, MARGIN + 19.0);
    let row = (w - MARGIN - 34.0, MARGIN + 134.0);
    let away = (w - 150.0, h + 10.0);
    let start = (190.0, 240.0);
    let ease = |a: f32| {
        let a = a.clamp(0.0, 1.0);
        a * a * (3.0 - 2.0 * a)
    };
    let lerp = |a: (f32, f32), b: (f32, f32), k: f32| (a.0 + (b.0 - a.0) * ease(k), a.1 + (b.1 - a.1) * ease(k));
    let frames = (end * fps) as usize;
    for i in 0..frames {
        let t = i as f32 / fps;
        let ptr = if t < move_at {
            None
        } else if t < open_at {
            Some(lerp(start, pill, (t - move_at) / (open_at - move_at - 0.2)))
        } else if t < close_at {
            Some(lerp(pill, row, (t - open_at - 0.4) / 0.9))
        } else {
            Some(lerp(row, away, (t - close_at) / 0.8))
        };
        let stage = if t < done_at { 0 } else if t < ask_at { 1 } else { 2 };
        // Critters move by when things happened, so date each event back from this frame.
        let mut st = busy_at(stage);
        let at = |event: f32| now_ms() - ((t - event) * 1000.0) as u64;
        for (id, from, event) in [("c", 1, done_at), ("b", 2, ask_at)] {
            if stage >= from {
                st.sessions.get_mut(id).unwrap().since = at(event);
            }
        }
        let core = &mut Core::demo(Config::default(), st);
        let expanded = (open_at..close_at + 0.15).contains(&t);
        core.demo_pose(expanded, None, None, t);
        let size = core.desired_size();
        let origin = (w - MARGIN - size.0 as f32, MARGIN);
        let hover = ptr
            .filter(|_| expanded)
            .map(|(px, py)| ((px - origin.0) as f64, (py - origin.1) as f64));
        core.demo_pose(expanded, hover, None, t);
        let mut scene = bg.clone();
        corner_shot(&mut scene, core, w);
        if let Some((px, py)) = ptr {
            cursor(&mut scene, px, py);
        }
        write_gif_frame(&mut enc, &scene, prev.as_ref(), (100.0 / fps) as u16);
        prev = Some(scene);
    }
    println!("wrote {}", path.display());
}

/// Encode only the part of `cur` that changed since `prev`.
fn write_gif_frame(enc: &mut gif::Encoder<File>, cur: &Pixmap, prev: Option<&Pixmap>, delay: u16) {
    let (w, h) = (cur.width() as usize, cur.height() as usize);
    let (mut x0, mut y0, mut x1, mut y1) = (0, 0, w, h);
    if let Some(prev) = prev {
        let (a, b) = (cur.data(), prev.data());
        let (mut minx, mut miny, mut maxx, mut maxy) = (w, h, 0, 0);
        for y in 0..h {
            for x in 0..w {
                let i = (y * w + x) * 4;
                if a[i..i + 4] != b[i..i + 4] {
                    minx = minx.min(x);
                    maxx = maxx.max(x + 1);
                    miny = miny.min(y);
                    maxy = maxy.max(y + 1);
                }
            }
        }
        if maxx == 0 {
            (minx, miny, maxx, maxy) = (0, 0, 1, 1);
        }
        (x0, y0, x1, y1) = (minx, miny, maxx, maxy);
    }
    let mut rgba = Vec::with_capacity((x1 - x0) * (y1 - y0) * 4);
    for y in y0..y1 {
        for x in x0..x1 {
            let px = cur.pixel(x as u32, y as u32).unwrap().demultiply();
            rgba.extend_from_slice(&[px.red(), px.green(), px.blue(), 255]);
        }
    }
    let mut frame = gif::Frame::from_rgba_speed((x1 - x0) as u16, (y1 - y0) as u16, &mut rgba, 10);
    frame.left = x0 as u16;
    frame.top = y0 as u16;
    frame.delay = delay;
    frame.dispose = gif::DisposalMethod::Keep;
    enc.write_frame(&frame).unwrap();
}

/// The panel open over the busy sessions, pointer on the api row.
fn panel() {
    let (w, h) = (500.0, 392.0);
    let mut scene = backdrop(w, h);
    let mut core = Core::demo(Config::default(), busy());
    core.demo_pose(true, None, None, 0.4);
    let (w0, _) = core.desired_size();
    let (px, py) = (w0 as f32 - 34.0, 134.0);
    core.demo_pose(true, Some((px as f64, py as f64)), None, 0.4);
    let (x, y, _, _) = corner_shot(&mut scene, &mut core, w);
    cursor(&mut scene, x + px, y + py);
    save_png(&scene, "panel.png");
}

/// One pill per status, captioned, on a plain backdrop: critters, or the plain dots.
fn states(critters: bool) {
    let base = |status: Status, activity: &str, seen: bool| session("s", "api", "Demo", status, activity, 20_000, seen);
    let mut working = base(Status::Working, "Edit · main.rs", false);
    let mut agents = base(Status::Working, "Edit · main.rs", false);
    agents.subagents = vec![
        agent("x1", "Explore", "a", "", 1000, None),
        agent("x2", "Explore", "b", "", 1000, None),
        agent("x3", "Explore", "c", "", 1000, None),
    ];
    working.id = "w".into();
    let mut compacting = base(Status::Working, "Compacting context", false);
    compacting.compacting = Some(Compaction::default());
    let mut tasked = base(Status::Working, "Edit · main.rs", false);
    tasked.tasks = tasks(&["a", "b", "c", "d", "e"], 2);
    let mut denied = base(Status::Working, "Edit · main.rs", false);
    denied.denials = vec![denial("Bash · rm -rf build", "Irreversible Local Destruction", 5_000)];
    let mut quiet = base(Status::Working, "Bash · npm run build", false);
    quiet.quiet_since = Some(now_ms() - 12 * MIN);
    let cases: Vec<(&str, Session, f32)> = vec![
        ("working", working, 0.30),
        ("subagents", agents, 0.30),
        ("your move", base(Status::Done, "Done", false), 0.0),
        ("question", base(Status::NeedsInput, "Allow?", false), 0.22),
        ("failed", base(Status::Error, "Failed", false), 0.22),
        ("idle", base(Status::Idle, "Ready", false), 0.0),
        ("compacting", compacting, 0.35),
        ("task list 2/5", tasked, 0.30),
        ("auto mode denied", denied, 0.30),
        ("quiet 12m", quiet, 0.30),
    ];
    // Only dots carry the task bar and the denial badge.
    let cases: Vec<_> =
        cases.into_iter().filter(|c| !critters || !["task list 2/5", "auto mode denied"].contains(&c.0)).collect();
    let cell_w = 118.0;
    let rows = cases.len().div_ceil(3) as f32;
    let cell_h = if critters { 78.0 } else { 66.0 };
    let (w, h) = (cell_w * 3.0 + 16.0, rows * cell_h + 12.0);
    let mut scene = backdrop_plain(w, h);
    let mut fonts = Fonts::load();
    for (i, (caption, s, t)) in cases.into_iter().enumerate() {
        let (col, rowi) = ((i % 3) as f32, (i / 3) as f32);
        let mut core = Core::demo(Config { critters, ..Config::default() }, state(vec![s], None));
        core.demo_pose(false, None, None, t);
        let ((pw, ph), pix) = overlay(&mut core);
        let cx = 8.0 + col * cell_w + cell_w / 2.0;
        let top = 14.0 + rowi * cell_h;
        place(&mut scene, &pix, cx - pw / 2.0, top);
        let mut p = Painter { pix: &mut scene, scale: SCALE, fonts: &mut fonts, pal: Palette::default() };
        let tw = p.fonts.measure(caption, 11.0, false);
        p.text(caption, cx - tw / 2.0, top + ph + 20.0, 11.0, false, SUBTLE);
    }
    save_png(&scene, if critters { "states.png" } else { "dots.png" });
}

/// Usage ring at three levels and the limit countdown.
fn limits() {
    let now = now_ms();
    let two = || {
        vec![
            session("a", "webapp", "Demo", Status::Working, "Edit", 20_000, false),
            session("b", "docs", "Demo", Status::Done, "Done", 20_000, true),
        ]
    };
    let mut blocked = state(
        vec![{
            let mut s = session("a", "webapp", "Demo", Status::Error, "Usage limit reached", 20_000, true);
            s.limited = true;
            s
        }],
        Some(100.0),
    );
    blocked.limits.hit = Some(Hit { until: now + HOUR + 23 * MIN + 45_500, weekly: false, at: now - 60_000 });
    let cases: Vec<(&str, State)> = vec![
        ("32% used", state(two(), Some(32.0))),
        ("63% used", state(two(), Some(63.0))),
        ("88% used", state(two(), Some(88.0))),
        ("limit hit, countdown", blocked),
    ];
    let cell_w = 104.0;
    let (w, h) = (cell_w * 4.0 + 16.0, 80.0);
    let mut scene = backdrop_plain(w, h);
    let mut fonts = Fonts::load();
    for (i, (caption, st)) in cases.into_iter().enumerate() {
        let mut core = Core::demo(Config::default(), st);
        core.demo_pose(false, None, None, 0.3);
        let ((pw, ph), pix) = overlay(&mut core);
        let cx = 8.0 + i as f32 * cell_w + cell_w / 2.0;
        place(&mut scene, &pix, cx - pw / 2.0, 14.0);
        let mut p = Painter { pix: &mut scene, scale: SCALE, fonts: &mut fonts, pal: Palette::default() };
        let tw = p.fonts.measure(caption, 11.0, false);
        p.text(caption, cx - tw / 2.0, 14.0 + ph + 20.0, 11.0, false, SUBTLE);
    }
    save_png(&scene, "limits.png");
}

/// Close ups for checking critters by eye; nothing the README uses.
fn critter_sheets() {
    let cfg = Config::default;
    // A 22 px menu bar with critters, up close.
    let mut core = Core::demo(cfg(), busy());
    core.demo_pose(false, None, None, 0.3);
    core.set_bar(true);
    let (sw, sh) = core.strip_size(22.0);
    core.render_strip(sw, sh, 6.0, false).unwrap().save_png("target/critters-bar.png").unwrap();

    // Every body with every accessory in every state, for checking legibility.
    let rows = [
        (Status::Idle, true), (Status::Working, true), (Status::Done, false), (Status::NeedsInput, true), (Status::Error, true),
    ];
    let bodies = ["cat", "robot", "bug", "ghost", "devil", "starfruit", "seed"];
    for scale in [1.0f32, 4.0] {
        let pills: Vec<Pixmap> = bodies
            .iter()
            .flat_map(|b| rows.iter().map(move |row| (b, row)))
            .map(|(b, &(status, seen))| {
                let sessions = Accessory::ALL
                    .iter()
                    .enumerate()
                    .map(|(i, &a)| {
                        let mut s = session(&format!("{i:02}"), "p", "Demo", status, "x", 20_000, seen);
                        s.critter = Some(critter(b, a));
                        s.pet.context = Some((i * 8) as u8);
                        s
                    })
                    .collect();
                let mut core = Core::demo(cfg(), state(sessions, None));
                core.demo_pose(false, None, None, 0.3);
                let (w, h) = core.desired_size();
                core.render(w, h, scale).unwrap()
            })
            .collect();
        let step = pills[0].height() + 6;
        let mut sheet = Pixmap::new(pills[0].width() + 8, pills.len() as u32 * step + 4).unwrap();
        sheet.fill(c(0x1e1e2e, 1.0));
        for (i, pill) in pills.iter().enumerate() {
            let y = 4 + i as i32 * step as i32;
            sheet.draw_pixmap(4, y, pill.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
        }
        sheet.save_png(format!("target/accessories-{scale}x.png")).unwrap();
    }
}

/// The animals the made up projects drew.
fn species_of(project: &str) -> &'static str {
    match project {
        "webapp" => "fox",
        "docs" => "bear",
        "infra" => "owl",
        _ => "duck",
    }
}

fn critter(name: &str, accessory: Accessory) -> Critter {
    let pick = Animal::by_name(name).map(Pick::from).or_else(|| Species::by_name(name).map(Pick::from)).unwrap();
    Critter { repo: String::new(), species: pick.species, accessory, animal: Some(pick.animal), alone: false }
}

/// Every animal in every state, and the accessories that tell siblings apart.
fn cast() {
    let states = [
        ("asleep", Status::Idle, true),
        ("working", Status::Working, true),
        ("done", Status::Done, false),
        ("asking", Status::NeedsInput, false),
        ("failed", Status::Error, false),
    ];
    let (cell_w, cell_h, left) = (46.0, 48.0, 62.0);
    let (w, h) = (left + Animal::ALL.len() as f32 * cell_w + 14.0, 40.0 + (states.len() + 1) as f32 * cell_h + 24.0);
    let mut scene = backdrop_plain(w, h);
    let mut fonts = Fonts::load();
    let mut p = Painter { pix: &mut scene, scale: SCALE, fonts: &mut fonts, pal: Palette::default() };
    let mut put = |x: f32, y: f32, crit: Critter, status: Status, seen: bool| {
        let mut s = session("cast", "p", "Demo", status, "x", 20_000, seen);
        s.critter = Some(crit);
        critters::draw(&mut p, x, y, 11.0, 0, &s, Rgba::hex(0), now_ms(), 0.4, &Scene::default());
    };
    for (i, a) in Animal::ALL.into_iter().enumerate() {
        let x = left + (i as f32 + 0.5) * cell_w;
        for (j, &(_, status, seen)) in states.iter().enumerate() {
            put(x, 56.0 + j as f32 * cell_h, critter(a.name(), Accessory::Plain), status, seen);
        }
        if let Some(&worn) = Accessory::ALL.get(i) {
            put(x, 70.0 + states.len() as f32 * cell_h, critter("cat", worn), Status::Working, true);
        }
    }
    let mut label = |text: &str, x: f32, y: f32| {
        p.text(text, x, y, 11.0, false, SUBTLE);
    };
    for (i, a) in Animal::ALL.into_iter().enumerate() {
        label(a.name(), left + (i as f32 + 0.5) * cell_w - a.name().len() as f32 * 2.9, 22.0);
    }
    for (j, (name, ..)) in states.iter().enumerate() {
        label(name, 14.0, 66.0 + j as f32 * cell_h);
    }
    label("twelve cats", 10.0, 80.0 + states.len() as f32 * cell_h);
    save_png(&scene, "critter-cast.png");
}

/// The same sessions in each style.
fn styles() {
    let cases = [("burrow", Art::Burrow), ("tiles", Art::Tiles), ("classic", Art::Classic)];
    let (w, h) = (500.0, 90.0);
    let mut scene = backdrop_plain(w, h);
    let mut fonts = Fonts::load();
    for (i, (caption, style)) in cases.into_iter().enumerate() {
        let mut core = Core::demo(Config { style, ..Config::default() }, busy());
        core.demo_pose(false, None, None, 0.3);
        let ((pw, ph), pix) = overlay(&mut core);
        let cx = 8.0 + (i as f32 + 0.5) * (w - 16.0) / 3.0;
        place(&mut scene, &pix, cx - pw / 2.0, 18.0);
        let mut p = Painter { pix: &mut scene, scale: SCALE, fonts: &mut fonts, pal: Palette::default() };
        let tw = p.fonts.measure(caption, 11.0, false);
        p.text(caption, cx - tw / 2.0, 18.0 + ph + 20.0, 11.0, false, SUBTLE);
    }
    save_png(&scene, "styles.png");
}

fn backdrop_plain(w: f32, h: f32) -> Pixmap {
    let (pw, ph) = ((w * SCALE) as u32, (h * SCALE) as u32);
    let mut pix = Pixmap::new(pw, ph).unwrap();
    let bg = LinearGradient::new(
        Point::from_xy(0.0, 0.0),
        Point::from_xy(0.0, ph as f32),
        vec![GradientStop::new(0.0, c(0x24243a, 1.0)), GradientStop::new(1.0, c(0x1a1a2a, 1.0))],
        SpreadMode::Pad,
        Transform::identity(),
    )
    .unwrap();
    fill_rect(&mut pix, 0.0, 0.0, pw as f32, ph as f32, bg);
    let mut fonts = Fonts::load();
    let mut p = Painter { pix: &mut pix, scale: SCALE, fonts: &mut fonts, pal: Palette::default() };
    p.rrect(0.5, 0.5, w - 1.0, h - 1.0, 10.0, None, Some((TEXT.a(0.06), 1.0)));
    pix
}

/// The pill as a row and as a column, each at normal and at large size.
fn layouts() {
    let (w, h) = (500.0, 420.0);
    let mut scene = backdrop_plain(w, h);
    let mut fonts = Fonts::load();
    let cases = [
        ("horizontal", Layout::Horizontal, Large::Off, 22.0, 48.0),
        ("horizontal, large", Layout::Horizontal, Large::Both, 22.0, 150.0),
        ("vertical", Layout::Vertical, Large::Off, 338.0, 48.0),
        ("vertical, large", Layout::Vertical, Large::Both, 410.0, 48.0),
    ];
    for (caption, layout, large, x, y) in cases {
        let mut core = Core::demo(Config { layout, large, ..Config::default() }, busy());
        core.demo_pose(false, None, None, 0.3);
        let ((pw, _), pix) = overlay(&mut core);
        place(&mut scene, &pix, x, y);
        let mut p = Painter { pix: &mut scene, scale: SCALE, fonts: &mut fonts, pal: Palette::default() };
        let cx = if layout == Layout::Vertical { x + (pw - p.fonts.measure(caption, 11.0, false)) / 2.0 } else { x + 8.0 };
        p.text(caption, cx, y - 10.0, 11.0, false, SUBTLE);
    }
    save_png(&scene, "layouts.png");
}

/// The settings window in a plain frame, as `agentimals settings` or the panel's cog opens it.
fn settings_window() {
    let (ww, wh) = (settings::W, settings::height());
    let bar = 30.0;
    let (w, h) = (ww + 40.0, wh + bar + 40.0);
    let mut scene = backdrop_plain(w, h);
    let mut fonts = Fonts::load();
    let pal = Palette::default();
    {
        let mut p = Painter { pix: &mut scene, scale: SCALE, fonts: &mut fonts, pal };
        // Window frame and title bar.
        p.rrect(19.0, 19.0, ww + 2.0, wh + bar + 2.0, 9.0, Some(Rgba::hex(0x181825)), Some((TEXT.a(0.12), 1.0)));
        let title = "agentimals settings";
        let tw = p.fonts.measure(title, 12.0, true);
        p.text(title, 20.0 + (ww - tw) / 2.0, 20.0 + bar / 2.0 + 4.0, 12.0, true, SUBTLE);
        for (i, hex) in [0xf38ba8, 0xf9e2af, 0xa6e3a1].into_iter().enumerate() {
            p.circle(36.0 + i as f32 * 18.0, 20.0 + bar / 2.0, 5.5, Rgba::hex(hex).a(0.8));
        }
    }
    let cfg = Config { sound_done: true, ..Config::default() };
    let home = |name: &str| Home { name: name.into(), pin: name.into(), animal: Animal::by_name(species_of(name)).unwrap() };
    let repos = ["webapp", "api", "docs", "infra"].map(home).to_vec();
    let model = Model { cfg, auto_hide: false, muted: false, error: None, repos, picked: Animal::by_name("duck") };
    let mut win = Pixmap::new((ww * SCALE) as u32, (wh * SCALE) as u32).unwrap();
    let mut p = Painter { pix: &mut win, scale: SCALE, fonts: &mut fonts, pal };
    settings::draw(&mut p, &model, None, ww, wh);
    place(&mut scene, &win, 20.0, 20.0 + bar);
    save_png(&scene, "settings.png");
}

/// The macOS menu bar strip on a dark and a light menu bar, next to made up status items.
fn menubar() {
    let (w, bar_h, gap) = (440.0, 24.0, 8.0);
    let h = 2.0 * bar_h + gap;
    let mut scene = Pixmap::new((w * SCALE) as u32, (h * SCALE) as u32).unwrap();
    let mut fonts = Fonts::load();
    for (i, light) in [false, true].into_iter().enumerate() {
        let top = i as f32 * (bar_h + gap);
        let (bar, ink) = if light { (Rgba::hex(0xe9e9ee), Rgba::hex(0x1d1d1f)) } else { (Rgba::hex(0x26262c), Rgba::hex(0xf2f2f7)) };
        let mut p = Painter { pix: &mut scene, scale: SCALE, fonts: &mut fonts, pal: Palette::default() };
        p.rrect(0.0, top, w, bar_h, 0.0, Some(bar), None);
        let clock = "Sat 28 Nov  14:32";
        let cw = p.fonts.measure(clock, 12.0, false);
        let mut x = w - 12.0 - cw;
        p.text(clock, x, top + bar_h / 2.0 + 4.5, 12.0, false, ink);
        // Stand ins for other status items: a battery and a wifi fan.
        x -= 34.0;
        p.rrect(x, top + 8.0, 20.0, 9.0, 2.5, None, Some((ink.a(0.9), 1.0)));
        p.rrect(x + 2.0, top + 10.0, 12.0, 5.0, 1.2, Some(ink.a(0.9)), None);
        x -= 26.0;
        for k in 0..3 {
            let r = 3.0 + k as f32 * 3.2;
            p.arc(x + 8.0, top + 17.0, r, -2.4, 1.65, 1.6, ink.a(0.9));
        }
        let mut core = Core::demo(Config::default(), busy());
        core.demo_pose(false, None, None, 0.3);
        core.set_bar(true);
        let (sw, sh) = core.strip_size(bar_h);
        let pix = core.render_strip(sw, sh, SCALE, light).unwrap();
        place(&mut scene, &pix, x - 14.0 - sw as f32, top + (bar_h - sh as f32) / 2.0);
    }
    save_png(&scene, "menubar.png");
}

fn main() {
    std::fs::create_dir_all("docs").unwrap();
    settings_window();
    states(true);
    states(false);
    critter_sheets();
    cast();
    styles();
    agentimals::animals::icon(256).unwrap().save_png("docs/icon.png").unwrap();
    limits();
    panel();
    layouts();
    menubar();
    hero();
}
