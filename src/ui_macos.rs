//! macOS backend: a borderless transparent winit window raised to the status window level,
//! on every Space including fullscreen ones, painted through its own CALayer. The app runs as
//! an accessory (no Dock icon). Hover is polled from the global mouse position, since AppKit
//! sends no mouse moves to windows of an inactive app.

use crate::config::Corner;
use crate::ipc::{self, Conn, Request};
use crate::overlay::{self, Button, Core};
use core_graphics::base::{kCGBitmapByteOrder32Little, kCGImageAlphaPremultipliedFirst, kCGRenderingIntentDefault};
use core_graphics::color_space::CGColorSpace;
use core_graphics::data_provider::CGDataProvider;
use core_graphics::image::CGImage;
use foreign_types::ForeignType;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::AnyObject;
use objc2::{class, msg_send};
use objc2_foundation::{NSPoint, NSRect};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS, MonitorHandleExtMacOS, WindowAttributesExtMacOS};
use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
use winit::window::{Window, WindowId, WindowLevel};

#[link(name = "QuartzCore", kind = "framework")]
unsafe extern "C" {}

/// NSStatusWindowLevel: above normal and floating windows, below the screen saver.
const STATUS_LEVEL: isize = 25;
/// canJoinAllSpaces | stationary | ignoresCycle | fullScreenAuxiliary.
const BEHAVIOR: usize = (1 << 0) | (1 << 4) | (1 << 6) | (1 << 8);
/// Hover needs polling; this is the slowest poll while the pill is visible.
const HOVER_POLL: Duration = Duration::from_millis(80);

struct Surface {
    window: Window,
    ns_window: Retained<AnyObject>,
    view: Retained<AnyObject>,
    layer: Retained<AnyObject>,
}

struct Mac {
    core: Core,
    rx: mpsc::Receiver<(Request, Conn)>,
    surface: Option<Surface>,
    /// Last presented (logical size, scale, physical origin).
    shown: Option<((u32, u32), f64, (i32, i32))>,
    inside: bool,
    hittest: Option<bool>,
    next_tick: Instant,
}

impl Mac {
    fn create(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let attrs = Window::default_attributes()
            .with_title("glance")
            .with_decorations(false)
            .with_transparent(true)
            .with_resizable(false)
            .with_active(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_inner_size(LogicalSize::new(1.0, 1.0))
            .with_has_shadow(false)
            .with_accepts_first_mouse(true);
        let window = el.create_window(attrs).map_err(|e| e.to_string())?;
        let handle = window.window_handle().map_err(|e| e.to_string())?;
        let RawWindowHandle::AppKit(h) = handle.as_raw() else { return Err("not an AppKit window".into()) };
        unsafe {
            let view: Retained<AnyObject> =
                Retained::retain(h.ns_view.as_ptr().cast()).ok_or("no NSView")?;
            let ns_window: Retained<AnyObject> = msg_send![&*view, window];
            let _: () = msg_send![&*ns_window, setLevel: STATUS_LEVEL];
            let _: () = msg_send![&*ns_window, setCollectionBehavior: BEHAVIOR];
            let _: () = msg_send![&*ns_window, setHidesOnDeactivate: false];
            let _: () = msg_send![&*view, setWantsLayer: true];
            let root: Option<Retained<AnyObject>> = msg_send![&*view, layer];
            let root = root.ok_or("view has no layer")?;
            // Our own sublayer, so AppKit's drawing of the view never overwrites the frame.
            let layer: Retained<AnyObject> = msg_send![class!(CALayer), new];
            let zero = NSPoint::new(0.0, 0.0);
            let _: () = msg_send![&*layer, setAnchorPoint: zero];
            let _: () = msg_send![&*root, addSublayer: &*layer];
            self.surface = Some(Surface { window, ns_window, view, layer });
        }
        Ok(())
    }

    /// Track the pointer over the window from the global mouse position.
    fn poll_hover(&mut self) {
        let Some(s) = &self.surface else { return };
        let (loc, frame): (NSPoint, NSRect) =
            unsafe { (msg_send![class!(NSEvent), mouseLocation], msg_send![&*s.ns_window, frame]) };
        let x = loc.x - frame.origin.x;
        let y = frame.origin.y + frame.size.height - loc.y;
        let inside = !self.core.hidden() && x >= 0.0 && y >= 0.0 && x < frame.size.width && y < frame.size.height;
        match (self.inside, inside) {
            (false, true) => self.core.pointer_enter(x, y),
            (true, true) => {
                if self.core.hovering() {
                    self.core.pointer_motion(x, y)
                }
            }
            (true, false) => self.core.pointer_leave(),
            (false, false) => {}
        }
        self.inside = inside;
    }

    fn update(&mut self, force: bool) {
        let Some(s) = &self.surface else { return };
        let Some(monitor) = s.window.primary_monitor().or_else(|| s.window.current_monitor()) else { return };
        let scale = monitor.scale_factor();
        let size = self.core.desired_size();
        let (w, h) = size;
        let (pw, ph) = ((w as f64 * scale).round() as i32, (h as f64 * scale).round() as i32);

        // Keep clear of the menu bar and Dock: visibleFrame vs frame, in points.
        let (mut top, mut right, mut bottom, mut left) = (0.0, 0.0, 0.0, 0.0);
        if let Some(screen) = monitor.ns_screen() {
            let screen = screen as *const AnyObject;
            let (f, v): (NSRect, NSRect) =
                unsafe { (msg_send![&*screen, frame], msg_send![&*screen, visibleFrame]) };
            top = (f.origin.y + f.size.height) - (v.origin.y + v.size.height);
            bottom = v.origin.y - f.origin.y;
            left = v.origin.x - f.origin.x;
            right = (f.origin.x + f.size.width) - (v.origin.x + v.size.width);
        }
        let px = |pt: f64| (pt * scale).round() as i32;
        let m = self.core.cfg.margin as f64;
        let (mx, my) = (monitor.position().x, monitor.position().y);
        let (mw, mh) = (monitor.size().width as i32, monitor.size().height as i32);
        let x = match self.core.cfg.corner {
            Corner::TopLeft | Corner::BottomLeft => mx + px(left + m),
            Corner::TopRight | Corner::BottomRight => mx + mw - px(right + m) - pw,
        };
        let y = match self.core.cfg.corner {
            Corner::TopLeft | Corner::TopRight => my + px(top + m),
            Corner::BottomLeft | Corner::BottomRight => my + mh - px(bottom + m) - ph,
        };

        let key = (size, scale, (x, y));
        if !force && !self.core.needs_draw() && self.shown == Some(key) {
            return;
        }
        if self.shown.map(|k| (k.0, k.2)) != Some((size, (x, y))) {
            let _ = s.window.request_inner_size(LogicalSize::new(w as f64, h as f64));
            s.window.set_outer_position(PhysicalPosition::new(x, y));
        }
        let hidden = self.core.hidden();
        if self.hittest != Some(!hidden) {
            let _ = s.window.set_cursor_hittest(!hidden);
            self.hittest = Some(!hidden);
        }
        let Some(pix) = self.core.render(w, h, scale as f32) else { return };
        present(s, &pix, scale);
        self.shown = Some(key);
    }

    fn tick(&mut self) {
        self.poll_hover();
        self.core.tick();
        self.update(false);
        let mut next = self.core.interval();
        if !self.core.hidden() {
            next = next.min(HOVER_POLL);
        }
        self.next_tick = Instant::now() + next;
    }
}

/// Show the frame as the contents of our layer.
fn present(s: &Surface, pix: &tiny_skia::Pixmap, scale: f64) {
    let (bw, bh) = (pix.width() as usize, pix.height() as usize);
    let mut bgra = vec![0u8; bw * bh * 4];
    overlay::to_bgra(pix.data(), &mut bgra);
    let provider = CGDataProvider::from_buffer(Arc::new(bgra));
    let image = CGImage::new(
        bw,
        bh,
        8,
        32,
        bw * 4,
        &CGColorSpace::create_device_rgb(),
        kCGImageAlphaPremultipliedFirst | kCGBitmapByteOrder32Little,
        &provider,
        false,
        kCGRenderingIntentDefault,
    );
    autoreleasepool(|_| unsafe {
        let bounds: NSRect = msg_send![&*s.view, bounds];
        let _: () = msg_send![class!(CATransaction), begin];
        let _: () = msg_send![class!(CATransaction), setDisableActions: true];
        let _: () = msg_send![&*s.layer, setFrame: bounds];
        let _: () = msg_send![&*s.layer, setContentsScale: scale];
        let contents = image.as_ptr() as *mut AnyObject;
        let _: () = msg_send![&*s.layer, setContents: contents];
        let _: () = msg_send![class!(CATransaction), commit];
    });
}

impl ApplicationHandler for Mac {
    fn new_events(&mut self, _: &ActiveEventLoop, cause: StartCause) {
        if matches!(cause, StartCause::ResumeTimeReached { .. }) || Instant::now() >= self.next_tick {
            self.tick();
        }
    }

    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.surface.is_none() {
            if let Err(e) = self.create(el) {
                eprintln!("glance: {e}");
                el.exit();
                return;
            }
            self.update(true);
        }
    }

    fn user_event(&mut self, _: &ActiveEventLoop, _: ()) {
        while let Ok((req, conn)) = self.rx.try_recv() {
            self.core.handle(req, conn);
        }
        self.update(false);
    }

    fn window_event(&mut self, _: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::MouseInput { state: ElementState::Pressed, button, .. } => {
                self.poll_hover();
                let b = match button {
                    MouseButton::Left => Button::Left,
                    MouseButton::Right => Button::Right,
                    MouseButton::Middle => Button::Middle,
                    _ => return,
                };
                self.core.click(b);
                self.update(false);
            }
            WindowEvent::ScaleFactorChanged { .. } | WindowEvent::RedrawRequested => self.update(true),
            _ => {}
        }
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        el.set_control_flow(ControlFlow::WaitUntil(self.next_tick));
    }
}

pub fn run() -> Result<(), String> {
    let cfg = crate::config::load();
    let event_loop = EventLoop::builder()
        .with_activation_policy(ActivationPolicy::Accessory)
        .with_activate_ignoring_other_apps(false)
        .with_default_menu(false)
        .build()
        .map_err(|e| e.to_string())?;

    let (tx, rx) = mpsc::channel();
    let proxy = Mutex::new(event_loop.create_proxy());
    let tx = Mutex::new(tx);
    ipc::serve(Arc::new(move |req, conn| {
        if tx.lock().map(|t| t.send((req, conn))).is_ok() {
            let _ = proxy.lock().map(|p| p.send_event(()));
        }
    }))?;

    let mut app = Mac {
        core: Core::new(cfg),
        rx,
        surface: None,
        shown: None,
        inside: false,
        hittest: None,
        next_tick: Instant::now(),
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())
}
