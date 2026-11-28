//! The overlay: a wlr layer shell surface in a screen corner, above fullscreen windows.

use crate::config::{Config, Corner};
use crate::focus;
use crate::ipc::{self, Request};
use crate::render::{Fonts, Painter, Rgba};
use crate::state::{Alert, Session, State, Status, Subagent};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            self,
            channel::{self, Channel},
            timer::{TimeoutAction, Timer},
            EventLoop, LoopHandle,
        },
        calloop_wayland_source::WaylandSource,
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        pointer::{CursorIcon, PointerEvent, PointerEventKind, PointerHandler, ThemeSpec, ThemedPointer},
        Capability, SeatHandler, SeatState,
    },
    shell::{
        wlr_layer::{Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface, LayerSurfaceConfigure},
        WaylandSurface,
    },
    shm::{slot::SlotPool, Shm, ShmHandler},
};
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;
use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
    Connection, QueueHandle,
};

// Catppuccin Mocha, to match the kitty theme.
const BASE: Rgba = Rgba::hex(0x11111b);
const TEXT: Rgba = Rgba::hex(0xcdd6f4);
const SUBTLE: Rgba = Rgba::hex(0x9399b2);
const FAINT: Rgba = Rgba::hex(0x6c7086);
const MAUVE: Rgba = Rgba::hex(0xcba6f7);
const GREEN: Rgba = Rgba::hex(0xa6e3a1);
const PEACH: Rgba = Rgba::hex(0xfab387);
const RED: Rgba = Rgba::hex(0xf38ba8);

const PILL_H: f32 = 30.0;
const PAD: f32 = 11.0;
const DOT: f32 = 12.0;
const GAP: f32 = 8.0;
const PANEL_W: f32 = 380.0;
const ROW_H: f32 = 48.0;
const PANEL_PAD: f32 = 6.0;
const FOOTER_H: f32 = 22.0;
/// Subagent rows under a session: where they start within its row, their height, and the cap.
const SUB_TOP: f32 = 44.0;
const SUB_H: f32 = 19.0;
const SUB_PAD: f32 = 6.0;
const SUB_MAX: usize = 4;

/// Subagents listed under a session, running first then most recently finished, capped,
/// plus how many did not fit.
fn sub_rows(s: &Session) -> (Vec<&Subagent>, usize) {
    let mut v: Vec<&Subagent> = s.subagents.iter().collect();
    v.sort_by_key(|a| (!a.running(), std::cmp::Reverse(a.finished), a.started));
    let more = v.len().saturating_sub(SUB_MAX);
    v.truncate(SUB_MAX);
    (v, more)
}

/// Panel height of a session including its subagent rows.
fn session_h(s: &Session) -> f32 {
    let (rows, more) = sub_rows(s);
    let lines = rows.len() + usize::from(more > 0);
    if lines == 0 { ROW_H } else { SUB_TOP + lines as f32 * SUB_H + SUB_PAD }
}

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;

fn status_color(st: Status) -> Rgba {
    match st {
        Status::Idle => FAINT,
        Status::Working => MAUVE,
        Status::Done => GREEN,
        Status::NeedsInput => PEACH,
        Status::Error => RED,
    }
}

fn ago(ms: u64) -> String {
    let s = ms / 1000;
    match s {
        0..=59 => format!("{s}s"),
        60..=3599 => format!("{}m", s / 60),
        _ => format!("{}h{:02}", s / 3600, (s % 3600) / 60),
    }
}

enum Msg {
    Req(Request, UnixStream),
}

pub struct App {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    shm: Shm,
    pool: SlotPool,
    layer: LayerSurface,
    pointer: Option<ThemedPointer>,
    conn: Connection,

    cfg: Config,
    state: State,
    fonts: Fonts,
    start: Instant,

    configured: bool,
    /// Size the compositor gave us, logical px.
    size: (u32, u32),
    /// Size we last asked for.
    requested: (u32, u32),
    scale: i32,

    hover: Option<(f64, f64)>,
    hover_since: Option<Instant>,
    left_at: Option<Instant>,
    expanded: bool,
    /// Expanded by `glance toggle`; stays open until toggled or hovered and left.
    pinned: bool,
    /// Sessions the user dismissed, hidden until their status changes.
    dismissed: std::collections::HashMap<String, u64>,
    last_reap: Instant,
    dirty: bool,
}

/// What the current frame shows; computed from state, drives size and hit testing.
struct View<'a> {
    sessions: Vec<&'a Session>,
}

impl App {
    fn view(&self) -> View<'_> {
        let sessions = self
            .state
            .ordered()
            .into_iter()
            .filter(|s| self.dismissed.get(&s.id) != Some(&s.since))
            .collect();
        View { sessions }
    }

    /// The most urgent unseen session, named in the collapsed pill.
    fn urgent_label(&self, view: &View) -> Option<String> {
        view.sessions
            .iter()
            .filter(|s| s.status.is_urgent() && !s.seen)
            .max_by_key(|s| (s.status, s.since))
            .map(|s| s.project())
    }

    fn desired_size(&self) -> (u32, u32) {
        let view = self.view();
        let n = view.sessions.len();
        if self.expanded {
            let rows = if n == 0 { ROW_H } else { view.sessions.iter().map(|s| session_h(s)).sum() };
            let h = PANEL_PAD * 2.0 + rows + FOOTER_H;
            return (PANEL_W as u32, h.ceil() as u32);
        }
        if n == 0 {
            return if self.cfg.hide_when_empty { (1, 1) } else { (PILL_H as u32, PILL_H as u32) };
        }
        let mut w = PAD * 2.0 + n as f32 * DOT + (n as f32 - 1.0) * GAP;
        if let Some(label) = self.urgent_label(&view) {
            w += GAP + self.fonts.measure(&label, 12.5, true).min(160.0);
        }
        (w.ceil() as u32, PILL_H as u32)
    }

    fn animating(&self) -> bool {
        self.state.sessions.values().any(|s| match s.status {
            Status::Working => true,
            Status::NeedsInput | Status::Error => !s.seen,
            _ => false,
        })
    }

    fn sync_size(&mut self) {
        let want = self.desired_size();
        if want != self.requested {
            self.requested = want;
            self.layer.set_size(want.0, want.1);
            self.layer.commit();
        }
    }

    fn on_alert(&self, alert: Alert) {
        let (on, file) = match alert {
            Alert::NeedsInput => (self.cfg.sound_needs_input, "message.oga"),
            Alert::Done => (self.cfg.sound_done, "complete.oga"),
        };
        if !on {
            return;
        }
        let path = format!("/usr/share/sounds/freedesktop/stereo/{file}");
        let vol = self.cfg.volume.to_string();
        std::thread::spawn(move || {
            let _ = std::process::Command::new("pw-play")
                .args(["--volume", &vol, &path])
                .stdout(std::process::Stdio::null())
                .stderr(std::process::Stdio::null())
                .status();
        });
    }

    fn handle(&mut self, msg: Msg) {
        match msg {
            Msg::Req(Request::Hook(hook), _) => {
                if let Some(alert) = self.state.apply(hook) {
                    self.on_alert(alert);
                }
                self.changed();
            }
            Msg::Req(Request::Toggle, _) => {
                self.pinned = !self.pinned;
                self.expanded = self.pinned;
                self.left_at = None;
                self.changed();
            }
            Msg::Req(Request::Jump, _) => self.jump(),
            Msg::Req(Request::Status, mut stream) => {
                let mut out = serde_json::to_vec(&self.state.ordered()).unwrap_or_default();
                out.push(b'\n');
                let _ = stream.write_all(&out);
            }
        }
    }

    fn changed(&mut self) {
        self.dirty = true;
        save_state(&self.state);
        self.sync_size();
    }

    /// Session under the pointer, if any.
    fn hit(&self, x: f64, y: f64) -> Option<String> {
        let view = self.view();
        if self.expanded {
            // Subagent rows belong to their session's block.
            let (y, mut top) = (y as f32, PANEL_PAD);
            for s in &view.sessions {
                let h = session_h(s);
                if y >= top && y < top + h {
                    return Some(s.id.clone());
                }
                top += h;
            }
            return None;
        }
        let i = ((x as f32 - PAD + GAP / 2.0) / (DOT + GAP)).floor();
        if i < 0.0 {
            return None;
        }
        view.sessions.get(i as usize).map(|s| s.id.clone())
    }

    /// Focus the session that most needs the user: questions first, then finished turns.
    fn jump(&mut self) {
        let pick = self
            .view()
            .sessions
            .into_iter()
            .filter(|s| !s.seen || s.status.is_urgent())
            .filter(|s| s.status >= Status::Done)
            .min_by_key(|s| (!s.status.is_urgent(), s.since))
            .map(|s| s.id.clone());
        if let Some(s) = pick.and_then(|id| self.state.sessions.get_mut(&id)) {
            s.seen = true;
            focus::focus(s.origin.clone());
            self.changed();
        }
    }

    fn click(&mut self, button: u32) {
        let Some((x, y)) = self.hover else { return };
        let Some(id) = self.hit(x, y) else { return };
        match button {
            BTN_LEFT => {
                if let Some(s) = self.state.sessions.get_mut(&id) {
                    s.seen = true;
                    focus::focus(s.origin.clone());
                }
            }
            BTN_RIGHT | BTN_MIDDLE => {
                if let Some(s) = self.state.sessions.get(&id) {
                    self.dismissed.insert(id, s.since);
                }
            }
            _ => {}
        }
        self.changed();
    }

    fn tick(&mut self) {
        let now = Instant::now();
        // Hover intent: expand after a short dwell, collapse after a short grace.
        if let Some(since) = self.hover_since {
            if !self.expanded && now.duration_since(since) > Duration::from_millis(120) {
                self.expanded = true;
                self.changed();
            }
        }
        if let Some(left) = self.left_at {
            if self.expanded && now.duration_since(left) > Duration::from_millis(350) {
                self.expanded = false;
                self.pinned = false;
                self.left_at = None;
                self.changed();
            }
        }
        if now.duration_since(self.last_reap) > Duration::from_secs(2) {
            self.last_reap = now;
            let reaped = self.state.reap();
            let interrupted = self.state.check_interrupts(ipc::now_ms());
            let live: std::collections::HashSet<_> = self.state.sessions.keys().cloned().collect();
            self.dismissed.retain(|k, _| live.contains(k));
            if reaped || interrupted {
                self.changed();
            }
            // Elapsed times in the panel tick over.
            if self.expanded {
                self.dirty = true;
            }
        }
        if self.dirty || self.animating() {
            self.draw();
        }
    }

    fn draw(&mut self) {
        if !self.configured {
            return;
        }
        // Wait for the compositor to accept a pending resize before painting.
        if self.size != self.requested {
            return;
        }
        self.dirty = false;
        let (w, h) = self.size;
        let scale = self.scale.max(1);
        let (bw, bh) = (w as i32 * scale, h as i32 * scale);
        let Some(mut pix) = Pixmap::new(bw as u32, bh as u32) else { return };
        let t = self.start.elapsed().as_secs_f32();

        // Take what we need out of self so the painter can borrow fonts mutably.
        let expanded = self.expanded;
        let hover = self.hover;
        let opacity = self.cfg.opacity;
        let now_ms = ipc::now_ms();
        let hit = hover.and_then(|(x, y)| self.hit(x, y));
        let sessions: Vec<Session> = self.view().sessions.into_iter().cloned().collect();
        let label = self.urgent_label(&View { sessions: sessions.iter().collect() });
        let hidden = !expanded && sessions.is_empty() && self.cfg.hide_when_empty;
        {
            let mut p = Painter { pix: &mut pix, scale: scale as f32, fonts: &mut self.fonts };
            p.clear();
            if expanded {
                draw_panel(&mut p, w as f32, h as f32, &sessions, hit.as_deref(), now_ms, t);
            } else if !hidden {
                draw_pill(&mut p, w as f32, &sessions, label.as_deref(), t, opacity);
            }
        }

        let stride = bw * 4;
        let Ok((buffer, canvas)) = self.pool.create_buffer(bw, bh, stride, wl_shm::Format::Argb8888) else { return };
        // tiny-skia is premultiplied RGBA; ARGB8888 little endian is premultiplied BGRA bytes.
        for (dst, src) in canvas.chunks_exact_mut(4).zip(pix.data().chunks_exact(4)) {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }
        let surface = self.layer.wl_surface();
        surface.set_buffer_scale(scale);
        surface.damage_buffer(0, 0, bw, bh);
        // While hidden, let the pointer pass through so the 1x1 surface never catches a hover.
        if hidden {
            if let Ok(region) = Region::new(&self.compositor) {
                surface.set_input_region(Some(region.wl_region()));
            }
        } else {
            surface.set_input_region(None);
        }
        if buffer.attach_to(surface).is_ok() {
            self.layer.commit();
        }
    }
}

fn draw_dot(p: &mut Painter, cx: f32, cy: f32, s: &Session, t: f32) {
    let c = status_color(s.status);
    let r = DOT / 2.0;
    match s.status {
        Status::Idle => p.ring(cx, cy, r - 1.5, 1.5, c),
        Status::Working => {
            p.ring(cx, cy, r - 1.5, 2.2, c.a(0.22));
            let speed = if s.awaiting_background() { 0.6 } else { 1.0 };
            let a0 = t * std::f32::consts::TAU * 0.8 * speed;
            p.arc(cx, cy, r - 1.5, a0, 2.0, 2.2, c);
        }
        Status::Done => {
            if !s.seen {
                p.circle(cx, cy, r + 2.5, c.a(0.18));
            }
            p.circle(cx, cy, r - 0.5, if s.seen { c.a(0.55) } else { c });
        }
        Status::NeedsInput | Status::Error => {
            if !s.seen {
                let phase = (t * 1.1).fract();
                p.circle(cx, cy, r + 1.0 + phase * 6.0, c.a(0.45 * (1.0 - phase)));
            }
            p.circle(cx, cy, r - 0.5, c);
        }
    }
}

/// Tiny dots slowly orbiting a session's dot, one per running subagent (at most 3).
fn draw_satellites(p: &mut Painter, cx: f32, cy: f32, n: usize, t: f32) {
    let n = n.min(3);
    let r = DOT / 2.0 + 3.0;
    for i in 0..n {
        let a = t * std::f32::consts::TAU * 0.25 + i as f32 * std::f32::consts::TAU / n as f32;
        p.circle(cx + a.cos() * r, cy + a.sin() * r, 1.4, MAUVE.a(0.85));
    }
}

/// One compact subagent row centered on `cy`, text starting at `x`.
fn draw_subagent(p: &mut Painter, x: f32, cy: f32, right: f32, a: &Subagent, now: u64, t: f32) {
    let dx = x - 10.0;
    if a.running() {
        p.ring(dx, cy, 3.5, 1.4, MAUVE.a(0.22));
        p.arc(dx, cy, 3.5, t * std::f32::consts::TAU * 0.8, 2.0, 1.4, MAUVE);
    } else {
        p.circle(dx, cy, 2.5, GREEN.a(0.7));
    }
    let end = a.finished.unwrap_or(now);
    let time = ago(end.saturating_sub(a.started));
    let tw = p.fonts.measure(&time, 10.5, false);
    p.text(&time, right - tw, cy + 4.0, 10.5, false, FAINT);

    let avail = right - tw - 10.0 - x;
    let (name_c, act_c) = if a.running() { (TEXT.a(0.85), SUBTLE) } else { (FAINT, FAINT) };
    let name = p.fonts.fit(a.label(), 11.5, false, avail * 0.55);
    let used = p.text(&name, x, cy + 4.0, 11.5, false, name_c);
    let rest = avail - used - 5.0;
    if rest > 30.0 && !a.activity.is_empty() {
        let act = p.fonts.fit(&format!("· {}", a.activity), 11.0, false, rest);
        p.text(&act, x + used + 5.0, cy + 4.0, 11.0, false, act_c);
    }
}

fn draw_pill(p: &mut Painter, w: f32, sessions: &[Session], label: Option<&str>, t: f32, opacity: f32) {
    let h = PILL_H;
    let urgent = sessions.iter().any(|s| s.status.is_urgent() && !s.seen);
    let bg = BASE.a(if sessions.is_empty() { 0.55 } else { 0.86 } * opacity);
    let border = if urgent {
        let pulse = 0.55 + 0.45 * (t * std::f32::consts::TAU * 0.55).sin().abs();
        (PEACH.a(pulse), 1.5)
    } else {
        (TEXT.a(0.10), 1.0)
    };
    p.rrect(0.75, 0.75, w - 1.5, h - 1.5, h / 2.0, Some(bg), Some(border));
    if sessions.is_empty() {
        p.ring(w / 2.0, h / 2.0, 3.0, 1.2, FAINT.a(0.8));
        return;
    }
    let mut x = PAD + DOT / 2.0;
    for s in sessions {
        draw_dot(p, x, h / 2.0, s, t);
        draw_satellites(p, x, h / 2.0, s.running_subagents(), t);
        x += DOT + GAP;
    }
    if let Some(label) = label {
        let x0 = x - DOT / 2.0;
        let max = w - x0 - PAD;
        let text = p.fonts.fit(label, 12.5, true, max);
        p.text(&text, x0, h / 2.0 + 4.5, 12.5, true, PEACH);
    }
}

fn draw_panel(p: &mut Painter, w: f32, h: f32, sessions: &[Session], hit: Option<&str>, now: u64, t: f32) {
    p.rrect(0.75, 0.75, w - 1.5, h - 1.5, 14.0, Some(BASE.a(0.95)), Some((TEXT.a(0.12), 1.0)));
    if sessions.is_empty() {
        p.text("No Claude sessions running", 18.0, PANEL_PAD + ROW_H / 2.0 + 4.5, 13.0, false, SUBTLE);
    }
    let mut next = PANEL_PAD;
    for s in sessions {
        let top = next;
        let block = session_h(s);
        next += block;
        if hit == Some(s.id.as_str()) {
            p.rrect(PANEL_PAD, top + 1.0, w - PANEL_PAD * 2.0, block - 2.0, 10.0, Some(TEXT.a(0.07)), None);
        }
        draw_dot(p, 22.0, top + ROW_H / 2.0, s, t);

        let x = 40.0;
        let right = w - 16.0;
        let time = ago(now.saturating_sub(s.since));
        let tw = p.fonts.measure(&time, 11.0, false);
        p.text(&time, right - tw, top + 20.0, 11.0, false, FAINT);

        let avail = right - tw - 10.0 - x;
        let project = s.project();
        let name = p.fonts.fit(&project, 13.5, true, avail);
        let used = p.text(&name, x, top + 20.0, 13.5, true, TEXT);
        if let Some(title) = &s.title {
            let rest = avail - used - 4.0;
            if rest > 40.0 {
                let tt = p.fonts.fit(&format!("· {title}"), 12.5, false, rest);
                p.text(&tt, x + used + 5.0, top + 20.0, 12.5, false, SUBTLE);
            }
        }

        let act_color = match s.status {
            Status::Working | Status::Idle => SUBTLE,
            other => status_color(other),
        };
        let act = p.fonts.fit(&s.activity, 12.0, false, right - x);
        p.text(&act, x, top + 38.0, 12.0, false, act_color);

        let (subs, more) = sub_rows(s);
        let lines = subs.len() + usize::from(more > 0);
        if lines > 0 {
            // Faint guide from the session dot down to its last subagent row.
            let y0 = top + ROW_H / 2.0 + DOT / 2.0 + 3.0;
            let y1 = top + SUB_TOP + (lines as f32 - 0.5) * SUB_H;
            p.rrect(21.5, y0, 1.0, y1 - y0, 0.5, Some(TEXT.a(0.10)), None);
        }
        let sx = x + 12.0;
        for (j, a) in subs.iter().enumerate() {
            let cy = top + SUB_TOP + (j as f32 + 0.5) * SUB_H;
            draw_subagent(p, sx, cy, right, a, now, t);
        }
        if more > 0 {
            let cy = top + SUB_TOP + (subs.len() as f32 + 0.5) * SUB_H;
            p.text(&format!("+{more} more"), sx, cy + 4.0, 10.5, false, FAINT);
        }
    }
    let fy = h - PANEL_PAD - 7.0;
    p.text("click: jump to terminal   right click: dismiss", 18.0, fy, 10.5, false, FAINT.a(0.8));
}

fn state_path() -> std::path::PathBuf {
    ipc::socket_path().with_file_name("glance-state.json")
}

fn save_state(state: &State) {
    if let Ok(json) = serde_json::to_vec(state) {
        let tmp = state_path().with_extension("tmp");
        if std::fs::write(&tmp, json).is_ok() {
            let _ = std::fs::rename(tmp, state_path());
        }
    }
}

fn load_state() -> State {
    let mut st: State = std::fs::read(state_path())
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    st.reap();
    st
}

/// Bind the socket, refusing to run twice.
fn listen() -> Result<UnixListener, String> {
    let path = ipc::socket_path();
    if UnixStream::connect(&path).is_ok() {
        return Err("glance is already running".into());
    }
    let _ = std::fs::remove_file(&path);
    UnixListener::bind(&path).map_err(|e| format!("bind {}: {e}", path.display()))
}

fn spawn_listener(listener: UnixListener, tx: channel::Sender<Msg>) {
    std::thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            let tx = tx.clone();
            std::thread::spawn(move || {
                let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
                let Ok(reader_stream) = stream.try_clone() else { return };
                let mut line = String::new();
                if BufReader::new(reader_stream).read_line(&mut line).is_err() {
                    return;
                }
                if let Ok(req) = serde_json::from_str::<Request>(&line) {
                    let _ = tx.send(Msg::Req(req, stream));
                }
            });
        }
    });
}

pub fn run() -> Result<(), String> {
    let listener = listen()?;
    let cfg = crate::config::load();

    let conn = Connection::connect_to_env().map_err(|e| format!("wayland: {e}"))?;
    let (globals, event_queue) = registry_queue_init(&conn).map_err(|e| e.to_string())?;
    let qh: QueueHandle<App> = event_queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| "compositor lacks wlr layer shell")?;
    let shm = Shm::bind(&globals, &qh).map_err(|e| e.to_string())?;

    let surface = compositor.create_surface(&qh);
    let layer = layer_shell.create_layer_surface(&qh, surface, Layer::Overlay, Some("glance"), None);
    let m = cfg.margin;
    let anchor = match cfg.corner {
        Corner::TopRight => Anchor::TOP | Anchor::RIGHT,
        Corner::TopLeft => Anchor::TOP | Anchor::LEFT,
        Corner::BottomRight => Anchor::BOTTOM | Anchor::RIGHT,
        Corner::BottomLeft => Anchor::BOTTOM | Anchor::LEFT,
    };
    layer.set_anchor(anchor);
    layer.set_margin(m, m, m, m);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer.set_exclusive_zone(-1);

    let pool = SlotPool::new(PANEL_W as usize * 400 * 4, &shm).map_err(|e| e.to_string())?;
    let mut app = App {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor,
        shm,
        pool,
        layer,
        pointer: None,
        conn: conn.clone(),
        fonts: Fonts::load(),
        state: load_state(),
        cfg,
        start: Instant::now(),
        configured: false,
        size: (0, 0),
        requested: (0, 0),
        scale: 1,
        hover: None,
        hover_since: None,
        left_at: None,
        expanded: false,
        pinned: false,
        dismissed: Default::default(),
        last_reap: Instant::now(),
        dirty: true,
    };
    app.sync_size();

    let mut event_loop: EventLoop<App> = EventLoop::try_new().map_err(|e| e.to_string())?;
    let handle: LoopHandle<App> = event_loop.handle();
    WaylandSource::new(conn, event_queue)
        .insert(handle.clone())
        .map_err(|e| format!("wayland source: {e}"))?;

    let (tx, rx): (channel::Sender<Msg>, Channel<Msg>) = channel::channel();
    spawn_listener(listener, tx);
    handle
        .insert_source(rx, |ev, _, app: &mut App| {
            if let channel::Event::Msg(m) = ev {
                app.handle(m);
            }
        })
        .map_err(|e| e.to_string())?;

    handle
        .insert_source(Timer::immediate(), |_, _, app: &mut App| {
            app.tick();
            let next = if app.animating() || app.hover_since.is_some() || app.left_at.is_some() {
                Duration::from_millis(50)
            } else {
                Duration::from_millis(500)
            };
            TimeoutAction::ToDuration(next)
        })
        .map_err(|e| e.to_string())?;

    loop {
        event_loop
            .dispatch(None, &mut app)
            .map_err(|e: calloop::Error| e.to_string())?;
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, factor: i32) {
        if factor != self.scale {
            self.scale = factor;
            self.dirty = true;
            self.draw();
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
    fn surface_leave(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: &wl_output::WlOutput) {}
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        std::process::exit(0);
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface, cfg: LayerSurfaceConfigure, _: u32) {
        let (w, h) = cfg.new_size;
        self.size = (if w == 0 { self.requested.0 } else { w }, if h == 0 { self.requested.1 } else { h });
        self.configured = true;
        self.dirty = true;
        self.draw();
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }
    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
    fn new_capability(&mut self, _: &Connection, qh: &QueueHandle<Self>, seat: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Pointer && self.pointer.is_none() {
            let surface = self.compositor.create_surface(qh);
            self.pointer = self
                .seat_state
                .get_pointer_with_theme::<App, ()>(qh, &seat, self.shm.wl_shm(), surface, ThemeSpec::System)
                .ok();
        }
    }
    fn remove_capability(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat, cap: Capability) {
        if cap == Capability::Pointer {
            self.pointer = None;
        }
    }
    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for App {
    fn pointer_frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_pointer::WlPointer, events: &[PointerEvent]) {
        for ev in events {
            if &ev.surface != self.layer.wl_surface() {
                continue;
            }
            match ev.kind {
                PointerEventKind::Enter { .. } => {
                    self.hover = Some(ev.position);
                    self.hover_since = Some(Instant::now());
                    self.left_at = None;
                    if let Some(ptr) = &self.pointer {
                        let _ = ptr.set_cursor(&self.conn, CursorIcon::Pointer);
                    }
                }
                PointerEventKind::Leave { .. } => {
                    self.hover = None;
                    self.hover_since = None;
                    self.left_at = Some(Instant::now());
                    self.dirty = true;
                }
                PointerEventKind::Motion { .. } => {
                    self.hover = Some(ev.position);
                    self.dirty = true;
                }
                PointerEventKind::Press { button, .. } => self.click(button),
                _ => {}
            }
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

delegate_registry!(App);

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_dispatch2!(App);
