//! Wayland backend: a wlr layer shell surface on the overlay layer, so it draws above
//! fullscreen windows.

use crate::config::Corner;
use crate::display::{self, Rect};
use crate::ipc::{self, Conn, Request};
use crate::overlay::{self, Button, Core, PANEL_W};

use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            self,
            channel,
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
use std::sync::Arc;
use wayland_client::{
    globals::registry_queue_init,
    protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
    Connection, QueueHandle,
};

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;
const BTN_MIDDLE: u32 = 0x112;

pub struct App {
    registry_state: RegistryState,
    seat_state: SeatState,
    output_state: OutputState,
    compositor: CompositorState,
    shm: Shm,
    pool: SlotPool,
    layer_shell: LayerShell,
    layer: LayerSurface,
    qh: QueueHandle<App>,
    pointer: Option<ThemedPointer>,
    conn: Connection,
    core: Core,

    configured: bool,
    /// Size the compositor gave us, logical px.
    size: (u32, u32),
    /// Size we last asked for.
    requested: (u32, u32),
    scale: i32,
    /// Corner and gaps the surface is anchored with, to follow config reloads and drags.
    placed: (Corner, (i32, i32)),
    /// The output the surface was made for; None lets the compositor pick.
    bound: Option<wl_output::WlOutput>,
    /// The output the surface is anchored to: `bound`, or the one the compositor picked.
    home: Option<wl_output::WlOutput>,
    /// The compositor closed the surface (its output went away); make a new one.
    closed: bool,
    /// The cursor shows the closed hand of a drag.
    grabbing: bool,
}

/// An output with its name and its place among the others.
struct Output {
    output: wl_output::WlOutput,
    name: Option<String>,
    rect: Rect,
}

fn make_layer(
    compositor: &CompositorState,
    layer_shell: &LayerShell,
    qh: &QueueHandle<App>,
    output: Option<&wl_output::WlOutput>,
) -> LayerSurface {
    let surface = compositor.create_surface(qh);
    let layer = layer_shell.create_layer_surface(qh, surface, Layer::Overlay, Some("agentimals"), output);
    layer.set_keyboard_interactivity(KeyboardInteractivity::None);
    layer.set_exclusive_zone(-1);
    layer
}

fn place(layer: &LayerSurface, corner: Corner, (gx, gy): (i32, i32)) {
    let anchor = match corner {
        Corner::TopRight => Anchor::TOP | Anchor::RIGHT,
        Corner::TopLeft => Anchor::TOP | Anchor::LEFT,
        Corner::BottomRight => Anchor::BOTTOM | Anchor::RIGHT,
        Corner::BottomLeft => Anchor::BOTTOM | Anchor::LEFT,
    };
    layer.set_anchor(anchor);
    layer.set_margin(gy, gx, gy, gx);
}

impl App {
    fn outputs(&self) -> Vec<Output> {
        self.output_state
            .outputs()
            .filter_map(|output| {
                let info = self.output_state.info(&output)?;
                let (w, h) = info.logical_size?;
                let (x, y) = info.logical_position.unwrap_or(info.location);
                let rect = Rect { x: x as f64, y: y as f64, w: w as f64, h: h as f64 };
                Some(Output { output, name: info.name, rect })
            })
            .collect()
    }

    /// The output named by `monitor`, when it is plugged in.
    fn wanted(&self) -> Option<wl_output::WlOutput> {
        let name = self.core.cfg.monitor.as_deref()?;
        self.outputs().into_iter().find(|o| o.name.as_deref() == Some(name)).map(|o| o.output)
    }

    /// Place of the output the surface is anchored to (or the first one).
    fn home_rect(&self, outputs: &[Output]) -> Option<Rect> {
        let home = outputs.iter().find(|o| Some(&o.output) == self.home.as_ref());
        home.or(outputs.first()).map(|o| o.rect)
    }

    /// A surface local pointer position in px of the home output, from where the surface is placed.
    fn on_home(&self, home: Rect, (x, y): (f64, f64)) -> (f64, f64) {
        let size = (self.size.0 as f64, self.size.1 as f64);
        let (ox, oy) = crate::config::origin(self.placed.0, self.placed.1, size, (home.w, home.h));
        (ox + x, oy + y)
    }

    /// Drag the pill along with the pointer, onto whichever output that is over.
    fn drag(&mut self, pos: (f64, f64)) {
        let outputs = self.outputs();
        let Some(home) = self.home_rect(&outputs) else { return };
        let at = self.on_home(home, pos);
        let global = (home.x + at.0, home.y + at.1);
        let rects: Vec<Rect> = outputs.iter().map(|o| o.rect).collect();
        // Without a name there is no telling the output apart later; stay at home.
        match display::nearest(&rects, global).and_then(|i| Some((rects[i], outputs[i].name.as_deref()?))) {
            Some((r, name)) => {
                self.core.drag((global.0 - r.x, global.1 - r.y), (r.w, r.h));
                self.core.drag_monitor(name);
            }
            None => self.core.drag(at, (home.w, home.h)),
        }
    }

    /// Corner and gaps on the home output. Mid drag over another output these reach past the
    /// home output's edges: moving the surface over would end the drag, so that waits for the drop.
    fn placement(&self) -> (Corner, (i32, i32)) {
        let cfg = &self.core.cfg;
        let here = (cfg.corner, cfg.gaps());
        if !self.core.dragging() {
            return here;
        }
        let outputs = self.outputs();
        let target = outputs.iter().find(|o| o.name.is_some() && o.name == cfg.monitor).map(|o| o.rect);
        let (Some(home), Some(target)) = (self.home_rect(&outputs), target) else { return here };
        if home == target {
            return here;
        }
        let (w, h) = self.core.desired_size();
        (Corner::TopLeft, display::across(home, target, here.0, here.1, (w as f64, h as f64)))
    }

    /// Follow `monitor`, a drop on another output, and outputs coming and going. A layer surface
    /// is tied to its output, so this makes a new one.
    fn follow_output(&mut self) {
        let wanted = self.wanted();
        if self.closed {
            // Nothing to show it on until an output comes back.
            if self.output_state.outputs().next().is_none() {
                return;
            }
        } else {
            if self.core.pressed() || wanted == self.bound {
                return;
            }
            // The compositor's pick turns out to be the wanted one.
            if wanted.is_some() && wanted == self.home {
                self.bound = wanted;
                return;
            }
        }
        self.core.release_drag();
        // The old surface takes its pointer events with it.
        if self.core.hovering() {
            self.core.pointer_leave();
        }
        self.layer = make_layer(&self.compositor, &self.layer_shell, &self.qh, wanted.as_ref());
        self.placed = self.placement();
        place(&self.layer, self.placed.0, self.placed.1);
        self.home = wanted.clone();
        self.bound = wanted;
        self.closed = false;
        self.configured = false;
        self.size = (0, 0);
        self.requested = (0, 0);
        self.scale = 1;
        self.grabbing = false;
    }

    fn set_cursor(&mut self, grabbing: bool) {
        self.grabbing = grabbing;
        if let Some(ptr) = &self.pointer {
            let icon = if grabbing { CursorIcon::Grabbing } else { CursorIcon::Pointer };
            let _ = ptr.set_cursor(&self.conn, icon);
        }
    }

    /// Ask for a new size when the content changed shape, then paint if needed.
    fn update(&mut self) {
        self.follow_output();
        if self.closed {
            return;
        }
        let placed = self.placement();
        if placed != self.placed {
            self.placed = placed;
            place(&self.layer, placed.0, placed.1);
            self.layer.commit();
        }
        let want = self.core.desired_size();
        if want != self.requested {
            self.requested = want;
            self.layer.set_size(want.0, want.1);
            self.layer.commit();
        }
        if self.core.needs_draw() {
            self.draw();
        }
    }

    fn draw(&mut self) {
        // Wait for the compositor to accept a pending resize before painting.
        if !self.configured || self.size != self.requested {
            return;
        }
        let (w, h) = self.size;
        let scale = self.scale.max(1);
        let hidden = self.core.hidden();
        let Some(pix) = self.core.render(w, h, scale as f32) else { return };
        let (bw, bh) = (pix.width() as i32, pix.height() as i32);
        let Ok((buffer, canvas)) = self.pool.create_buffer(bw, bh, bw * 4, wl_shm::Format::Argb8888) else { return };
        // ARGB8888 little endian is premultiplied BGRA bytes.
        overlay::to_bgra(pix.data(), canvas);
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

pub fn run() -> Result<(), String> {
    let cfg = crate::config::load();
    let (tx, rx) = channel::channel::<(Request, Conn)>();
    let tx = std::sync::Mutex::new(tx);
    ipc::serve(Arc::new(move |req, conn| {
        if let Ok(t) = tx.lock() {
            let _ = t.send((req, conn));
        }
    }))?;

    let conn = Connection::connect_to_env().map_err(|e| format!("wayland: {e}"))?;
    let (globals, event_queue) = registry_queue_init(&conn).map_err(|e| e.to_string())?;
    let qh: QueueHandle<App> = event_queue.handle();
    let compositor = CompositorState::bind(&globals, &qh).map_err(|e| e.to_string())?;
    let layer_shell = LayerShell::bind(&globals, &qh).map_err(|_| "compositor lacks wlr layer shell")?;
    let shm = Shm::bind(&globals, &qh).map_err(|e| e.to_string())?;

    let layer = make_layer(&compositor, &layer_shell, &qh, None);
    let placed = (cfg.corner, cfg.gaps());
    place(&layer, placed.0, placed.1);

    let pool = SlotPool::new(PANEL_W as usize * 400 * 4, &shm).map_err(|e| e.to_string())?;
    let mut app = App {
        registry_state: RegistryState::new(&globals),
        seat_state: SeatState::new(&globals, &qh),
        output_state: OutputState::new(&globals, &qh),
        compositor,
        shm,
        pool,
        layer_shell,
        layer,
        qh,
        pointer: None,
        conn: conn.clone(),
        core: Core::new(cfg),
        configured: false,
        size: (0, 0),
        requested: (0, 0),
        scale: 1,
        placed,
        bound: None,
        home: None,
        closed: false,
        grabbing: false,
    };
    app.update();

    let mut event_loop: EventLoop<App> = EventLoop::try_new().map_err(|e| e.to_string())?;
    let handle: LoopHandle<App> = event_loop.handle();
    WaylandSource::new(conn, event_queue)
        .insert(handle.clone())
        .map_err(|e| format!("wayland source: {e}"))?;

    handle
        .insert_source(rx, |ev, _, app: &mut App| {
            if let channel::Event::Msg((req, conn)) = ev {
                app.core.handle(req, conn);
                app.update();
            }
        })
        .map_err(|e| e.to_string())?;

    handle
        .insert_source(Timer::immediate(), |_, _, app: &mut App| {
            app.core.tick();
            app.update();
            TimeoutAction::ToDuration(app.core.interval())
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
            self.draw();
        }
    }
    fn transform_changed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: wl_output::Transform) {}
    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, surface: &wl_surface::WlSurface, output: &wl_output::WlOutput) {
        // The first output is the compositor's pick. Later ones are a drag passing over.
        if self.home.is_none() && surface == self.layer.wl_surface() {
            self.home = Some(output.clone());
        }
    }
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
    /// The output went away, say it was unplugged. The next tick makes a new surface.
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface) {
        if layer == &self.layer {
            self.closed = true;
        }
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, layer: &LayerSurface, cfg: LayerSurfaceConfigure, _: u32) {
        if layer != &self.layer {
            return;
        }
        let (w, h) = cfg.new_size;
        self.size = (if w == 0 { self.requested.0 } else { w }, if h == 0 { self.requested.1 } else { h });
        self.configured = true;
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
                    self.core.pointer_enter(ev.position.0, ev.position.1);
                    self.set_cursor(false);
                }
                PointerEventKind::Leave { .. } => self.core.pointer_leave(),
                // While a button is held the compositor keeps sending motion here (implicit
                // grab), even outside the surface.
                PointerEventKind::Motion { .. } => {
                    self.core.pointer_motion(ev.position.0, ev.position.1);
                    self.drag(ev.position);
                    if self.core.dragging() && !self.grabbing {
                        self.set_cursor(true);
                    }
                }
                PointerEventKind::Press { button, .. } => {
                    let cursor = self.home_rect(&self.outputs()).map(|home| self.on_home(home, ev.position));
                    match button {
                        BTN_LEFT => self.core.press(Button::Left, cursor),
                        BTN_RIGHT => self.core.press(Button::Right, cursor),
                        BTN_MIDDLE => self.core.press(Button::Middle, cursor),
                        _ => {}
                    }
                }
                PointerEventKind::Release { button: BTN_LEFT, .. } => {
                    self.core.release();
                    if self.grabbing {
                        self.set_cursor(false);
                    }
                }
                _ => {}
            }
        }
        self.update();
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
