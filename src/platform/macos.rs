//! macOS backend: a borderless transparent winit window raised to the status window level,
//! on every Space including fullscreen ones, painted through its own CALayer. The app runs as
//! an accessory (no Dock icon). Hover is polled from the global mouse position, since AppKit
//! sends no mouse moves to windows of an inactive app.
//!
//! With `menu_bar` on, the collapsed dots live in an NSStatusItem instead, drawn through a
//! CALayer on its button, and the window only opens as the panel under it. While the menu bar
//! is off screen (a fullscreen app, or an auto hidden menu bar) the item's window is occluded,
//! and the window goes back to being the corner pill.

use super::display::{self, Rect};
use crate::ipc::{self, Conn, Request};
use crate::overlay::{self, Button, Core};
use core_graphics::base::{kCGBitmapByteOrder32Little, kCGImageAlphaPremultipliedFirst, kCGRenderingIntentDefault};
use core_graphics::color_space::CGColorSpace;
use core_graphics::data_provider::CGDataProvider;
use core_graphics::image::CGImage;
use foreign_types::ForeignType;
use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyObject, NSObject};
use objc2::{ClassType, class, define_class, msg_send, sel};
use objc2_foundation::{NSPoint, NSRect, NSSize, NSString};
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::{Arc, Mutex, OnceLock, mpsc};
use std::time::{Duration, Instant};
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, StartCause, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::platform::macos::{ActivationPolicy, EventLoopBuilderExtMacOS, WindowAttributesExtMacOS};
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
/// NSVariableStatusItemLength.
const VARIABLE_LENGTH: f64 = -1.0;
/// NSEventMaskLeftMouseUp | NSEventMaskRightMouseUp.
const MOUSE_UP_MASK: u64 = (1 << 2) | (1 << 4);
/// NSWindowOcclusionStateVisible.
const OCCLUSION_VISIBLE: usize = 1 << 1;
/// How long the status item must stay off screen before the corner pill takes over, so the
/// item settling in at startup or a menu bar sliding by does not flash the pill.
const BAR_GRACE: Duration = Duration::from_millis(600);
/// Space between the menu bar and the panel under it, and the panel's clearance from the
/// screen edge, in points.
const PANEL_GAP: f64 = 4.0;

/// Status item click waiting for `user_event`: 0 none, 1 left, 2 right.
static CLICK: AtomicU8 = AtomicU8::new(0);
/// Wakes the event loop from the status item's action.
static WAKE: OnceLock<Mutex<EventLoopProxy<()>>> = OnceLock::new();

define_class!(
    // SAFETY: NSObject has no subclassing requirements and StatusTarget does not implement Drop.
    #[unsafe(super(NSObject))]
    #[name = "AgentimalsStatusTarget"]
    struct StatusTarget;

    impl StatusTarget {
        #[unsafe(method(click:))]
        fn click(&self, _sender: Option<&AnyObject>) {
            CLICK.store(current_button(), Ordering::Relaxed);
            if let Some(p) = WAKE.get().and_then(|p| p.lock().ok()) {
                let _ = p.send_event(());
            }
        }
    }
);

/// Which button the click being handled used: right, or left with control held, is 2.
fn current_button() -> u8 {
    unsafe {
        let app: Retained<AnyObject> = msg_send![class!(NSApplication), sharedApplication];
        let ev: Option<Retained<AnyObject>> = msg_send![&*app, currentEvent];
        let Some(ev) = ev else { return 1 };
        let button: isize = msg_send![&*ev, buttonNumber];
        let flags: usize = msg_send![&*ev, modifierFlags];
        let control = flags & (1 << 18) != 0;
        if button == 1 || control { 2 } else { 1 }
    }
}

struct Surface {
    window: Window,
    ns_window: Retained<AnyObject>,
    view: Retained<AnyObject>,
    layer: Retained<AnyObject>,
}

/// One display: its name as in System Settings (`DELL U2720Q`; macOS numbers identical ones) and
/// its place in global points, y up.
struct Screen {
    name: String,
    frame: Rect,
    /// `frame` without the menu bar and Dock.
    visible: Rect,
    scale: f64,
}

fn rect(r: NSRect) -> Rect {
    Rect { x: r.origin.x, y: r.origin.y, w: r.size.width, h: r.size.height }
}

/// Every display, the primary one first.
fn screens() -> Vec<Screen> {
    autoreleasepool(|_| unsafe {
        let list: Retained<AnyObject> = msg_send![class!(NSScreen), screens];
        let count: usize = msg_send![&*list, count];
        (0..count)
            .map(|i| {
                let s: Retained<AnyObject> = msg_send![&*list, objectAtIndex: i];
                let name: Retained<NSString> = msg_send![&*s, localizedName];
                let frame: NSRect = msg_send![&*s, frame];
                let visible: NSRect = msg_send![&*s, visibleFrame];
                let scale: f64 = msg_send![&*s, backingScaleFactor];
                Screen { name: name.to_string(), frame: rect(frame), visible: rect(visible), scale }
            })
            .collect()
    })
}

/// The menu bar strip.
struct Bar {
    item: Retained<AnyObject>,
    button: Retained<AnyObject>,
    layer: Retained<AnyObject>,
    /// The button's action target; the button only holds it weakly.
    _target: Retained<StatusTarget>,
    /// `setVisible:` as last set.
    visible: bool,
    /// Item length as last set, in points.
    length: f64,
    /// Button frame on screen and the visible frame of its screen, from the last update.
    rect: NSRect,
    screen: NSRect,
    /// Last drawn (logical size, scale, light menu bar).
    shown: Option<((u32, u32), f64, bool)>,
    /// Since when the item has been off screen while shown.
    off_since: Option<Instant>,
}

impl Bar {
    unsafe fn create() -> Result<Bar, String> {
        unsafe {
            let status_bar: Retained<AnyObject> = msg_send![class!(NSStatusBar), systemStatusBar];
            let item: Retained<AnyObject> = msg_send![&*status_bar, statusItemWithLength: VARIABLE_LENGTH];
            // Remembers the spot the user cmd-drags it to.
            let name = NSString::from_str("agentimals");
            let _: () = msg_send![&*item, setAutosaveName: &*name];
            let button: Option<Retained<AnyObject>> = msg_send![&*item, button];
            let button = button.ok_or("status item has no button")?;
            let target: Retained<StatusTarget> = msg_send![StatusTarget::class(), new];
            let _: () = msg_send![&*button, setTarget: &*target];
            let _: () = msg_send![&*button, setAction: sel!(click:)];
            let _: isize = msg_send![&*button, sendActionOn: MOUSE_UP_MASK];
            let _: () = msg_send![&*button, setWantsLayer: true];
            let root: Option<Retained<AnyObject>> = msg_send![&*button, layer];
            let root = root.ok_or("status button has no layer")?;
            let layer: Retained<AnyObject> = msg_send![class!(CALayer), new];
            let _: () = msg_send![&*layer, setAnchorPoint: NSPoint::new(0.0, 0.0)];
            let _: () = msg_send![&*root, addSublayer: &*layer];
            let zero = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
            Ok(Bar {
                item,
                button,
                layer,
                _target: target,
                visible: true,
                length: -1.0,
                rect: zero,
                screen: zero,
                shown: None,
                off_since: None,
            })
        }
    }

    /// Take the item out of the menu bar.
    fn remove(self) {
        unsafe {
            let status_bar: Retained<AnyObject> = msg_send![class!(NSStatusBar), systemStatusBar];
            let _: () = msg_send![&*status_bar, removeStatusItem: &*self.item];
        }
    }

    fn set_visible(&mut self, on: bool) {
        if self.visible != on {
            unsafe {
                let _: () = msg_send![&*self.item, setVisible: on];
            }
            self.visible = on;
            self.shown = None;
            self.off_since = None;
        }
    }

    /// Refresh the button's place on screen; false when the menu bar is not showing it.
    fn on_screen(&mut self) -> bool {
        unsafe {
            let win: Option<Retained<AnyObject>> = msg_send![&*self.button, window];
            let Some(win) = win else { return false };
            let bounds: NSRect = msg_send![&*self.button, bounds];
            let in_win: NSRect = msg_send![&*self.button, convertRect: bounds, toView: std::ptr::null::<AnyObject>()];
            self.rect = msg_send![&*win, convertRectToScreen: in_win];
            let screen: Option<Retained<AnyObject>> = msg_send![&*win, screen];
            if let Some(screen) = screen {
                self.screen = msg_send![&*screen, visibleFrame];
            }
            let occlusion: usize = msg_send![&*win, occlusionState];
            occlusion & OCCLUSION_VISIBLE != 0
        }
    }

    /// Whether the menu bar behind the button is light.
    fn light(&self) -> bool {
        unsafe {
            let appearance: Option<Retained<AnyObject>> = msg_send![&*self.button, effectiveAppearance];
            let Some(appearance) = appearance else { return false };
            let name: Option<Retained<NSString>> = msg_send![&*appearance, name];
            !name.is_some_and(|n| n.to_string().contains("Dark"))
        }
    }

    fn scale(&self) -> f64 {
        unsafe {
            let win: Option<Retained<AnyObject>> = msg_send![&*self.button, window];
            win.map_or(2.0, |w| msg_send![&*w, backingScaleFactor])
        }
    }

    /// Where the drawn strip sits on screen: centered in the button.
    fn image_rect(&self) -> Option<NSRect> {
        let ((w, h), _, _) = self.shown?;
        let r = self.rect;
        let (w, h) = (w as f64, h as f64);
        let origin = NSPoint::new(r.origin.x + (r.size.width - w) / 2.0, r.origin.y + (r.size.height - h) / 2.0);
        Some(NSRect::new(origin, NSSize::new(w, h)))
    }

    /// Pointer position in strip coordinates (top left origin) if it is over the button.
    fn local(&self, loc: NSPoint) -> Option<(f64, f64)> {
        let r = self.rect;
        let over = loc.x >= r.origin.x
            && loc.x < r.origin.x + r.size.width
            && loc.y >= r.origin.y
            && loc.y < r.origin.y + r.size.height;
        let img = self.image_rect().filter(|_| over && self.visible)?;
        Some((loc.x - img.origin.x, img.origin.y + img.size.height - loc.y))
    }

    fn draw(&mut self, core: &mut Core, force: bool, dirty: bool) {
        let thickness: f64 = unsafe {
            let status_bar: Retained<AnyObject> = msg_send![class!(NSStatusBar), systemStatusBar];
            msg_send![&*status_bar, thickness]
        };
        let (w, h) = core.strip_size(thickness as f32);
        if self.length != w as f64 {
            unsafe {
                let _: () = msg_send![&*self.item, setLength: w as f64];
            }
            self.length = w as f64;
        }
        let key = ((w, h), self.scale(), self.light());
        if !force && !dirty && self.shown == Some(key) {
            return;
        }
        let Some(pix) = core.render_strip(w, h, key.1 as f32, key.2) else { return };
        let bounds: NSRect = unsafe { msg_send![&*self.button, bounds] };
        let frame = NSRect::new(
            NSPoint::new(
                ((bounds.size.width - w as f64) / 2.0).max(0.0),
                ((bounds.size.height - h as f64) / 2.0).max(0.0),
            ),
            NSSize::new(w as f64, h as f64),
        );
        set_contents(&self.layer, frame, &pix, key.1);
        self.shown = Some(key);
    }
}

/// Logical size, scale and top left (points) of the last presented frame.
type Shown = ((u32, u32), f64, (i32, i32));

struct Mac {
    core: Core,
    rx: mpsc::Receiver<(Request, Conn)>,
    surface: Option<Surface>,
    bar: Option<Bar>,
    /// Creating the status item failed; stay with the corner pill.
    bar_failed: bool,
    /// Last presented (logical size, scale, top left in points).
    shown: Option<Shown>,
    inside: bool,
    hittest: Option<bool>,
    next_tick: Instant,
}

impl Mac {
    fn create(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let attrs = Window::default_attributes()
            .with_title("agentimals")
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
            let view: Retained<AnyObject> = Retained::retain(h.ns_view.as_ptr().cast()).ok_or("no NSView")?;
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

    /// Track the pointer over the strip and the window from the global mouse position.
    fn poll_hover(&mut self) {
        let Some(s) = &self.surface else { return };
        let (loc, frame): (NSPoint, NSRect) =
            unsafe { (msg_send![class!(NSEvent), mouseLocation], msg_send![&*s.ns_window, frame]) };
        let on_strip = match &self.bar {
            Some(b) if self.core.bar() && !self.core.hidden() => b.local(loc),
            _ => None,
        };
        let on_window = || {
            let x = loc.x - frame.origin.x;
            let y = frame.origin.y + frame.size.height - loc.y;
            let inside = x >= 0.0 && y >= 0.0 && x < frame.size.width && y < frame.size.height;
            (inside && !self.core.window_hidden()).then_some((x, y))
        };
        let at = match on_strip {
            Some(p) => Some((true, p)),
            None => on_window().map(|p| (false, p)),
        };
        if let Some((strip, _)) = at {
            self.core.pointer_on_strip(strip);
        }
        match (self.inside, at) {
            (false, Some((_, (x, y)))) => self.core.pointer_enter(x, y),
            (true, Some((_, (x, y)))) => {
                if self.core.hovering() {
                    self.core.pointer_motion(x, y)
                }
            }
            (true, None) => self.core.pointer_leave(),
            (false, None) => {}
        }
        self.inside = at.is_some();
    }

    /// Follow the `menu_bar` setting, show or hide the status item, and pick between it and
    /// the corner pill.
    fn update_bar_mode(&mut self) {
        match (&self.bar, self.core.cfg.menu_bar) {
            (None, true) if !self.bar_failed => match unsafe { Bar::create() } {
                Ok(bar) => self.bar = Some(bar),
                Err(e) => {
                    eprintln!("agentimals: no menu bar item, using the corner: {e}");
                    self.bar_failed = true;
                }
            },
            (Some(_), false) => {
                if let Some(b) = self.bar.take() {
                    b.remove();
                }
                self.core.set_bar(false);
            }
            _ => {}
        }
        let Some(b) = &mut self.bar else { return };
        let show = !self.core.hidden();
        b.set_visible(show);
        if !show {
            return;
        }
        if b.on_screen() {
            b.off_since = None;
        } else if b.off_since.is_none() {
            b.off_since = Some(Instant::now());
        }
        let off = b.off_since.is_some_and(|t| t.elapsed() > BAR_GRACE);
        if off {
            b.shown = None;
        }
        self.core.set_bar(!off);
    }

    fn update(&mut self, force: bool) {
        self.update_bar_mode();
        let dirty = self.core.needs_draw();
        if let Some(b) = self.bar.as_mut().filter(|_| self.core.bar() && !self.core.hidden()) {
            b.draw(&mut self.core, force, dirty);
        }
        // A hidden window only needs drawing when its size changes, not for the strip's animation.
        let dirty = dirty && !self.core.window_hidden();
        self.update_window(force, dirty);
        // Bring the next tick forward if something now wants it sooner.
        self.next_tick = self.next_tick.min(Instant::now() + self.core.interval());
    }

    /// Where the panel goes in menu bar mode: its top left corner under the strip, in screen
    /// points, kept on the strip's screen.
    fn panel_origin(&self, w: u32) -> Option<NSPoint> {
        let b = self.bar.as_ref().filter(|_| self.core.bar())?;
        let (r, sc) = (b.rect, b.screen);
        let right = sc.origin.x + sc.size.width - PANEL_GAP - w as f64;
        let x = r.origin.x.min(right).max(sc.origin.x + PANEL_GAP);
        Some(NSPoint::new(x, r.origin.y - PANEL_GAP))
    }

    /// The display the corner pill belongs on: the configured one if it is plugged in, else the
    /// primary.
    fn screen(&self) -> Option<Screen> {
        let mut all = screens();
        let named = self.core.cfg.monitor.as_deref().and_then(|n| all.iter().position(|s| s.name == n));
        (!all.is_empty()).then(|| all.swap_remove(named.unwrap_or(0)))
    }

    fn update_window(&mut self, force: bool, dirty: bool) {
        let under = self.bar.as_ref().filter(|_| self.core.bar()).map(|b| b.screen.size.height);
        let room = under.or_else(|| Some(self.screen()?.visible.h));
        self.core.set_screen_height(room.map(|h| h as f32));
        let size = self.core.desired_size();
        let (w, h) = size;
        let panel_at = self.panel_origin(w);
        let Some(s) = &self.surface else { return };
        let Some(screen) = self.screen() else { return };
        // The panel opens under the strip, on the strip's screen; the pill in its corner.
        let (scale, at) = match (&self.bar, panel_at) {
            (Some(b), Some(at)) => (b.scale(), at),
            _ => {
                let cfg = &self.core.cfg;
                let (x, y) = display::top_left_y_up(screen.visible, cfg.corner, cfg.gaps(), (w as f64, h as f64));
                (screen.scale, NSPoint::new(x, y))
            }
        };
        let (x, y) = (at.x.round() as i32, at.y.round() as i32);
        let key = (size, scale, (x, y));
        if !force && !dirty && self.shown == Some(key) {
            return;
        }
        if self.shown.map(|k| (k.0, k.2)) != Some((size, (x, y))) {
            let _ = s.window.request_inner_size(LogicalSize::new(w as f64, h as f64));
            unsafe {
                let _: () = msg_send![&*s.ns_window, setFrameTopLeftPoint: at];
            }
        }
        let hidden = self.core.window_hidden();
        if self.hittest != Some(!hidden) {
            let _ = s.window.set_cursor_hittest(!hidden);
            self.hittest = Some(!hidden);
        }
        let Some(pix) = self.core.render(w, h, scale as f32) else { return };
        present(s, &pix, scale);
        self.shown = Some(key);
    }

    /// The display under the mouse, and the mouse in points from the top left of that display's
    /// visible frame (the area the corner pill is placed in).
    fn cursor(&self) -> Option<(Screen, (f64, f64))> {
        let loc: NSPoint = unsafe { msg_send![class!(NSEvent), mouseLocation] };
        let mut all = screens();
        let frames: Vec<Rect> = all.iter().map(|s| s.frame).collect();
        let screen = all.swap_remove(display::nearest(&frames, (loc.x, loc.y))?);
        let at = display::from_top_left_y_up(screen.visible, (loc.x, loc.y));
        Some((screen, at))
    }

    /// Drag the pill along with the mouse, onto whichever display that is over.
    fn drag(&mut self) {
        if let Some((screen, at)) = self.cursor() {
            self.core.drag(at, (screen.visible.w, screen.visible.h));
            self.core.drag_monitor(&screen.name);
        }
    }

    /// Follow a held left button: drag the pill along, and finish the press if the release went
    /// missing. The button can be up before its event is handled, when a tick comes first, so
    /// this ends a plain press as the click it is rather than dropping it.
    fn poll_drag(&mut self) {
        if !self.core.pressed() {
            return;
        }
        let held: usize = unsafe { msg_send![class!(NSEvent), pressedMouseButtons] };
        if held & 1 == 0 {
            self.core.release();
            return;
        }
        self.drag();
    }

    fn tick(&mut self) {
        self.poll_hover();
        self.poll_drag();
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
    let bounds: NSRect = unsafe { msg_send![&*s.view, bounds] };
    set_contents(&s.layer, bounds, pix, scale);
}

/// Put the frame into `layer`, sized to `frame` in its superlayer's points.
fn set_contents(layer: &AnyObject, frame: NSRect, pix: &tiny_skia::Pixmap, scale: f64) {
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
        let _: () = msg_send![class!(CATransaction), begin];
        let _: () = msg_send![class!(CATransaction), setDisableActions: true];
        let _: () = msg_send![layer, setFrame: frame];
        let _: () = msg_send![layer, setContentsScale: scale];
        let contents = image.as_ptr() as *mut AnyObject;
        let _: () = msg_send![layer, setContents: contents];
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
                eprintln!("agentimals: {e}");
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
        let click = match CLICK.swap(0, Ordering::Relaxed) {
            1 => Some(Button::Left),
            2 => Some(Button::Right),
            _ => None,
        };
        if let Some(b) = click {
            self.poll_hover();
            self.core.click(b);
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
                let at = self.cursor().map(|(_, at)| at);
                self.core.press(b, at);
                self.update(false);
            }
            WindowEvent::MouseInput { state: ElementState::Released, button: MouseButton::Left, .. } => {
                self.poll_hover();
                if self.core.pressed() {
                    self.drag();
                }
                self.core.release();
                self.update(false);
            }
            WindowEvent::CursorMoved { .. } => {
                self.poll_drag();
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
    let _ = WAKE.set(Mutex::new(event_loop.create_proxy()));
    let proxy = Mutex::new(event_loop.create_proxy());
    let tx = Mutex::new(tx);
    ipc::serve(Arc::new(move |req, conn| {
        if let Ok(t) = tx.lock()
            && t.send((req, conn)).is_ok()
        {
            let _ = proxy.lock().map(|p| p.send_event(()));
        }
    }))?;

    let mut app = Mac {
        core: Core::new(cfg),
        rx,
        surface: None,
        bar: None,
        bar_failed: false,
        shown: None,
        inside: false,
        hittest: None,
        next_tick: Instant::now(),
    };
    event_loop.run_app(&mut app).map_err(|e| e.to_string())
}
