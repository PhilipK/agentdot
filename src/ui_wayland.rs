//! Wayland backend: a wlr layer shell surface on the overlay layer, so it draws above
//! fullscreen windows.

use crate::config::Corner;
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
    layer: LayerSurface,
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
    /// The output the surface is on, for its size while dragging.
    output: Option<wl_output::WlOutput>,
    /// The cursor shows the closed hand of a drag.
    grabbing: bool,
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
    /// Logical size of the output the surface is on (or the first one).
    fn screen(&self) -> Option<(f64, f64)> {
        let info = match &self.output {
            Some(o) => self.output_state.info(o),
            None => self.output_state.outputs().next().and_then(|o| self.output_state.info(&o)),
        }?;
        let (w, h) = info.logical_size?;
        Some((w as f64, h as f64))
    }

    /// A surface local pointer position in output logical px, from where the surface is placed.
    fn on_screen(&self, (x, y): (f64, f64)) -> Option<((f64, f64), (f64, f64))> {
        let screen = self.screen()?;
        let size = (self.size.0 as f64, self.size.1 as f64);
        let (ox, oy) = crate::config::origin(self.placed.0, self.placed.1, size, screen);
        Some(((ox + x, oy + y), screen))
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
        let placed = (self.core.cfg.corner, self.core.cfg.gaps());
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

    let surface = compositor.create_surface(&qh);
    let layer = layer_shell.create_layer_surface(&qh, surface, Layer::Overlay, Some("agentimals"), None);
    let placed = (cfg.corner, cfg.gaps());
    place(&layer, placed.0, placed.1);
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
        core: Core::new(cfg),
        configured: false,
        size: (0, 0),
        requested: (0, 0),
        scale: 1,
        placed,
        output: None,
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
    fn surface_enter(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, output: &wl_output::WlOutput) {
        self.output = Some(output.clone());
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
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        std::process::exit(0);
    }
    fn configure(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface, cfg: LayerSurfaceConfigure, _: u32) {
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
                    if let Some((cursor, screen)) = self.on_screen(ev.position) {
                        self.core.drag(cursor, screen);
                    }
                    if self.core.dragging() && !self.grabbing {
                        self.set_cursor(true);
                    }
                }
                PointerEventKind::Press { button, .. } => {
                    let cursor = self.on_screen(ev.position).map(|(c, _)| c);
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
