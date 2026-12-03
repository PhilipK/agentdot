//! Windows backend: a topmost layered popup window (per pixel alpha via UpdateLayeredWindow),
//! no taskbar button, never activated. Draws above normal and borderless fullscreen windows,
//! not above exclusive fullscreen games.

use crate::config::Corner;
use crate::ipc::{self, Conn, Request};
use crate::overlay::{self, Button, Core};
use std::cell::RefCell;
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BI_RGB, BITMAPINFO, BITMAPINFOHEADER, BLENDFUNCTION, CreateCompatibleDC,
    CreateDIBSection, DIB_RGB_COLORS, DeleteDC, DeleteObject, EnumDisplayMonitors, GetDC, GetMonitorInfoW, HDC,
    HMONITOR, MONITOR_DEFAULTTONEAREST, MONITOR_DEFAULTTOPRIMARY, MONITORINFO, MONITORINFOEXW, MonitorFromPoint,
    ReleaseDC, SelectObject,
};
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::Controls::WM_MOUSELEAVE;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForMonitor, MDT_EFFECTIVE_DPI, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    GetCapture, ReleaseCapture, SetCapture, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DispatchMessageW, GetCursorPos, GetMessageW, HWND_TOPMOST, IDC_HAND, KillTimer,
    LoadCursorW, MA_NOACTIVATE, MONITORINFOF_PRIMARY, MSG, PostMessageW, PostQuitMessage, RegisterClassW,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SetTimer, SetWindowPos, ShowWindow, TranslateMessage,
    ULW_ALPHA, UpdateLayeredWindow, WM_APP, WM_CAPTURECHANGED, WM_DESTROY, WM_DISPLAYCHANGE, WM_DPICHANGED,
    WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MBUTTONDOWN, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_RBUTTONDOWN, WM_SETTINGCHANGE,
    WM_TIMER, WNDCLASSW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TOPMOST, WS_POPUP,
};
use windows_sys::core::BOOL;

const WM_AGENTIMALS: u32 = WM_APP + 1;
const TIMER: usize = 1;

/// Logical size, scale and origin of the last presented frame.
type Shown = ((u32, u32), f32, (i32, i32));

struct Win {
    core: Core,
    hwnd: HWND,
    rx: mpsc::Receiver<(Request, Conn)>,
    /// TrackMouseEvent armed; the pointer is over us.
    tracking: bool,
    /// Last presented (logical size, scale, origin); forces a repaint when the screen changes.
    shown: Option<Shown>,
    /// Displays plugged in, refreshed when they change.
    monitors: Vec<Monitor>,
    interval: Duration,
    last_topmost: Instant,
}

thread_local! {
    static APP: RefCell<Option<Win>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// One display: its device name (`\\.\DISPLAY1`), work area (physical px) and scale.
#[derive(Clone)]
struct Monitor {
    name: String,
    work: RECT,
    scale: f32,
    primary: bool,
}

fn monitor_info(mon: HMONITOR) -> Monitor {
    unsafe {
        let mut info: MONITORINFOEXW = std::mem::zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        GetMonitorInfoW(mon, &mut info as *mut MONITORINFOEXW as *mut MONITORINFO);
        let (mut dx, mut dy) = (96u32, 96u32);
        GetDpiForMonitor(mon, MDT_EFFECTIVE_DPI, &mut dx, &mut dy);
        let len = info.szDevice.iter().position(|&c| c == 0).unwrap_or(info.szDevice.len());
        Monitor {
            name: String::from_utf16_lossy(&info.szDevice[..len]),
            work: info.monitorInfo.rcWork,
            scale: dx as f32 / 96.0,
            primary: info.monitorInfo.dwFlags & MONITORINFOF_PRIMARY != 0,
        }
    }
}

/// Every display plugged in.
fn monitors() -> Vec<Monitor> {
    unsafe extern "system" fn each(mon: HMONITOR, _: HDC, _: *mut RECT, data: LPARAM) -> BOOL {
        let list = unsafe { &mut *(data as *mut Vec<Monitor>) };
        list.push(monitor_info(mon));
        1
    }
    let mut list = Vec::new();
    unsafe {
        EnumDisplayMonitors(
            std::ptr::null_mut(),
            std::ptr::null(),
            Some(each),
            &mut list as *mut Vec<Monitor> as LPARAM,
        );
    }
    list
}

/// The display called `name`, else the primary, else whatever is first.
fn pick<'a>(list: &'a [Monitor], name: Option<&str>) -> Option<&'a Monitor> {
    name.and_then(|n| list.iter().find(|m| m.name == n))
        .or_else(|| list.iter().find(|m| m.primary))
        .or_else(|| list.first())
}

fn primary() -> Monitor {
    monitor_info(unsafe { MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY) })
}

/// The display under (or nearest to) a point in physical screen px.
fn screen_at(pt: POINT) -> Monitor {
    monitor_info(unsafe { MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST) })
}

impl Win {
    /// The display the pill belongs on: the configured one if it is plugged in, else the primary.
    fn screen(&self) -> Monitor {
        pick(&self.monitors, self.core.cfg.monitor.as_deref()).cloned().unwrap_or_else(primary)
    }

    fn update(&mut self, force: bool) {
        let Monitor { work, scale, .. } = self.screen();
        self.core.set_screen_height(Some((work.bottom - work.top) as f32 / scale));
        let size = self.core.desired_size();
        let (w, h) = size;
        let (pw, ph) = ((w as f32 * scale).round() as i32, (h as f32 * scale).round() as i32);
        let (gx, gy) = self.core.cfg.gaps();
        let (mx, my) = ((gx as f32 * scale).round() as i32, (gy as f32 * scale).round() as i32);
        let x = match self.core.cfg.corner {
            Corner::TopLeft | Corner::BottomLeft => work.left + mx,
            Corner::TopRight | Corner::BottomRight => work.right - mx - pw,
        };
        let y = match self.core.cfg.corner {
            Corner::TopLeft | Corner::TopRight => work.top + my,
            Corner::BottomLeft | Corner::BottomRight => work.bottom - my - ph,
        };
        let key = (size, scale, (x, y));
        if !force && !self.core.needs_draw() && self.shown == Some(key) {
            return;
        }
        let Some(pix) = self.core.render(w, h, scale) else { return };
        if self.present(&pix, x, y) {
            self.shown = Some(key);
        }
    }

    /// Hand the frame to the compositor; also moves and resizes the window in one step.
    fn present(&self, pix: &tiny_skia::Pixmap, x: i32, y: i32) -> bool {
        let (bw, bh) = (pix.width() as i32, pix.height() as i32);
        unsafe {
            let screen_dc = GetDC(std::ptr::null_mut());
            let mem = CreateCompatibleDC(screen_dc);
            let mut bmi: BITMAPINFO = std::mem::zeroed();
            bmi.bmiHeader = BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: bw,
                biHeight: -bh, // top down
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            };
            let mut bits: *mut std::ffi::c_void = std::ptr::null_mut();
            let dib = CreateDIBSection(mem, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            let mut ok = false;
            if !dib.is_null() && !bits.is_null() {
                let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (bw * bh * 4) as usize);
                overlay::to_bgra(pix.data(), dst);
                let old = SelectObject(mem, dib);
                let blend = BLENDFUNCTION {
                    BlendOp: AC_SRC_OVER as u8,
                    BlendFlags: 0,
                    SourceConstantAlpha: 255,
                    AlphaFormat: AC_SRC_ALPHA as u8,
                };
                let pos = POINT { x, y };
                let size = SIZE { cx: bw, cy: bh };
                let src = POINT { x: 0, y: 0 };
                ok = UpdateLayeredWindow(self.hwnd, screen_dc, &pos, &size, mem, &src, 0, &blend, ULW_ALPHA) != 0;
                SelectObject(mem, old);
                DeleteObject(dib);
            }
            DeleteDC(mem);
            ReleaseDC(std::ptr::null_mut(), screen_dc);
            ok
        }
    }

    fn tick(&mut self) {
        self.core.tick();
        // Fullscreen apps and the shell can push us down; reassert now and then.
        if self.last_topmost.elapsed() > Duration::from_secs(2) {
            self.last_topmost = Instant::now();
            unsafe {
                SetWindowPos(self.hwnd, HWND_TOPMOST, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
            }
        }
        self.update(false);
        let next = self.core.interval();
        if next != self.interval {
            self.set_timer(next);
        }
    }

    fn set_timer(&mut self, next: Duration) {
        self.interval = next;
        unsafe { SetTimer(self.hwnd, TIMER, next.as_millis() as u32, None) };
    }

    /// Pointer position in logical px from a mouse message.
    fn pos(&self, lp: LPARAM) -> (f64, f64) {
        let x = (lp & 0xffff) as u16 as i16 as f64;
        let y = ((lp >> 16) & 0xffff) as u16 as i16 as f64;
        let scale = self.shown.map(|s| s.1).unwrap_or(1.0) as f64;
        (x / scale, y / scale)
    }

    /// The display under the cursor, the cursor in logical px from that display's work area
    /// top left, and the work area's size.
    fn cursor(&self) -> (String, (f64, f64), (f64, f64)) {
        let mut pt = POINT { x: 0, y: 0 };
        unsafe { GetCursorPos(&mut pt) };
        let Monitor { name, work, scale, .. } = screen_at(pt);
        let s = scale as f64;
        let at = ((pt.x - work.left) as f64 / s, (pt.y - work.top) as f64 / s);
        let size = ((work.right - work.left) as f64 / s, (work.bottom - work.top) as f64 / s);
        (name, at, size)
    }

    fn message(&mut self, msg: u32, lp: LPARAM) -> Option<LRESULT> {
        let handled = self.react(msg, lp);
        // Bring the next tick forward if something now wants it sooner. Starting the timer anew
        // at the same pace would put it off for as long as messages keep coming.
        let next = self.core.interval();
        if handled.is_some() && next < self.interval {
            self.set_timer(next);
        }
        handled
    }

    fn react(&mut self, msg: u32, lp: LPARAM) -> Option<LRESULT> {
        match msg {
            WM_AGENTIMALS => {
                while let Ok((req, conn)) = self.rx.try_recv() {
                    self.core.handle(req, conn);
                }
                self.update(false);
            }
            WM_TIMER => self.tick(),
            WM_MOUSEMOVE => {
                let (x, y) = self.pos(lp);
                if self.tracking {
                    self.core.pointer_motion(x, y);
                } else {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: self.hwnd,
                        dwHoverTime: 0,
                    };
                    unsafe { TrackMouseEvent(&mut tme) };
                    self.tracking = true;
                    self.core.pointer_enter(x, y);
                }
                if unsafe { GetCapture() } == self.hwnd {
                    let (name, at, size) = self.cursor();
                    self.core.drag(at, size);
                    self.core.drag_monitor(&name);
                }
                self.update(false);
            }
            WM_MOUSELEAVE => {
                self.tracking = false;
                self.core.pointer_leave();
                self.update(false);
            }
            WM_LBUTTONDOWN | WM_RBUTTONDOWN | WM_MBUTTONDOWN => {
                let (x, y) = self.pos(lp);
                self.core.pointer_motion(x, y);
                let button = match msg {
                    WM_LBUTTONDOWN => Button::Left,
                    WM_RBUTTONDOWN => Button::Right,
                    _ => Button::Middle,
                };
                if button == Button::Left {
                    // Keep the moves coming while the button is held, for dragging.
                    unsafe { SetCapture(self.hwnd) };
                }
                let (_, at, _) = self.cursor();
                self.core.press(button, Some(at));
                self.update(false);
            }
            WM_LBUTTONUP => {
                let (x, y) = self.pos(lp);
                self.core.pointer_motion(x, y);
                self.core.release();
                unsafe { ReleaseCapture() };
                self.update(false);
            }
            // Capture taken away mid press: end it where it is.
            WM_CAPTURECHANGED => {
                self.core.release_drag();
                self.update(false);
            }
            // Displays plugged in or out, moved, rescaled, or a taskbar that moved the work area.
            WM_DISPLAYCHANGE | WM_SETTINGCHANGE | WM_DPICHANGED => {
                self.monitors = monitors();
                self.update(true);
            }
            _ => return None,
        }
        Some(0)
    }
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        // Clicks must not take focus from the user's window.
        WM_MOUSEACTIVATE => return MA_NOACTIVATE as LRESULT,
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        _ => {}
    }
    // UpdateLayeredWindow and friends can re-enter synchronously; skip while busy.
    let handled = APP.with(|app| match app.try_borrow_mut() {
        Ok(mut app) => app.as_mut().and_then(|a| a.message(msg, lp)),
        Err(_) => None,
    });
    handled.unwrap_or_else(|| unsafe { DefWindowProcW(hwnd, msg, wp, lp) })
}

pub fn run() -> Result<(), String> {
    let cfg = crate::config::load();
    unsafe { SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2) };
    let class = wide("agentimals");
    let hwnd = unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let wc = WNDCLASSW {
            lpfnWndProc: Some(wndproc),
            hInstance: hinst,
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_HAND),
            lpszClassName: class.as_ptr(),
            ..std::mem::zeroed()
        };
        RegisterClassW(&wc);
        CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE,
            class.as_ptr(),
            class.as_ptr(),
            WS_POPUP,
            0,
            0,
            1,
            1,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            std::ptr::null(),
        )
    };
    if hwnd.is_null() {
        return Err("CreateWindowEx failed".into());
    }

    let (tx, rx) = mpsc::channel();
    let target = hwnd as usize;
    let tx = Mutex::new(tx);
    ipc::serve(Arc::new(move |req, conn| {
        if let Ok(t) = tx.lock()
            && t.send((req, conn)).is_ok()
        {
            unsafe { PostMessageW(target as HWND, WM_AGENTIMALS, 0, 0) };
        }
    }))?;

    let interval = Duration::from_millis(50);
    APP.with(|app| {
        *app.borrow_mut() = Some(Win {
            core: Core::new(cfg),
            hwnd,
            rx,
            tracking: false,
            shown: None,
            monitors: monitors(),
            interval,
            last_topmost: Instant::now(),
        })
    });
    unsafe {
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        SetTimer(hwnd, TIMER, interval.as_millis() as u32, None);
    }
    APP.with(|app| {
        if let Some(a) = app.borrow_mut().as_mut() {
            a.update(true);
        }
    });

    unsafe {
        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        KillTimer(hwnd, TIMER);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mon(name: &str, primary: bool) -> Monitor {
        Monitor { name: name.into(), work: RECT::default(), scale: 1.0, primary }
    }

    #[test]
    fn picks_the_named_display_else_the_primary() {
        let list = [mon(r"\.\DISPLAY1", false), mon(r"\.\DISPLAY2", true), mon(r"\.\DISPLAY3", false)];
        assert_eq!(pick(&list, Some(r"\.\DISPLAY3")).unwrap().name, r"\.\DISPLAY3");
        // Unplugged or unset: the primary.
        assert_eq!(pick(&list, Some(r"\.\DISPLAY9")).unwrap().name, r"\.\DISPLAY2");
        assert_eq!(pick(&list, None).unwrap().name, r"\.\DISPLAY2");
        // No primary flagged: the first.
        assert_eq!(pick(&list[2..], None).unwrap().name, r"\.\DISPLAY3");
        assert!(pick(&[], None).is_none());
    }
}
