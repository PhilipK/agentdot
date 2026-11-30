//! The message box (`agentimalsd message <session>`, opened from a speech bubble): one line to type a message in. Enter hands
//! it to the daemon, which keeps it for the session's Stop hook; Esc closes the window.

use crate::ipc::{self, Request};
use crate::render::{Fonts, Painter, Palette};
use std::io::BufRead;
use std::num::NonZeroU32;
use std::rc::Rc;
use tiny_skia::Pixmap;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId, WindowLevel};

pub const W: f32 = 440.0;
pub const H: f32 = 112.0;
const PAD: f32 = 14.0;
const BOX_Y: f32 = 36.0;
const BOX_H: f32 = 34.0;
const SIZE: f32 = 13.0;
/// Longest message, in chars.
const MAX: usize = 4000;

/// Windows can place a window where we like, so there the box pops up frameless at the pointer
/// (the bubble just clicked) and goes away when it loses focus. Elsewhere (Wayland places
/// windows itself) it stays a normal small window.
const POPUP: bool = cfg!(windows);

/// Put the box just under the pointer, its right end by the pointer like the bubble at the end
/// of its row, kept inside the work area of the display the pointer is on.
#[cfg(windows)]
fn place_at_pointer(window: &Window) {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::Graphics::Gdi::{GetMonitorInfoW, MONITOR_DEFAULTTONEAREST, MONITORINFO, MonitorFromPoint};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
    let mut pt = POINT { x: 0, y: 0 };
    let work = unsafe {
        if GetCursorPos(&mut pt) == 0 {
            return;
        }
        let mut info: MONITORINFO = std::mem::zeroed();
        info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
        GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut info);
        info.rcWork
    };
    let size = window.outer_size();
    let (w, h) = (size.width as i32, size.height as i32);
    let gap = (16.0 * window.scale_factor()) as i32;
    let (x, y) = popup_origin((pt.x, pt.y), (w, h), gap, (work.left, work.top, work.right, work.bottom));
    window.set_outer_position(winit::dpi::PhysicalPosition::new(x, y));
}

/// Top left of a `size` box for a pointer at `at`: right end `gap` past the pointer and top `gap`
/// under it, flipped above when there is no room below, then kept inside `work` (l, t, r, b).
#[cfg_attr(not(windows), allow(dead_code))]
fn popup_origin(at: (i32, i32), size: (i32, i32), gap: i32, work: (i32, i32, i32, i32)) -> (i32, i32) {
    let (l, t, r, b) = work;
    let x = at.0 + gap - size.0;
    let mut y = at.1 + gap;
    if y + size.1 > b {
        y = at.1 - gap - size.1;
    }
    (x.min(r - size.0).max(l), y.min(b - size.1).max(t))
}

/// Hand `text` for `session` to the daemon with the box's `key`; the daemon keeps it for the
/// session's Stop hook. Ok holds what to tell the user.
fn send(session: &str, text: &str, key: &str) -> Result<String, String> {
    let text = one_line(text);
    if text.is_empty() {
        return Err("nothing to send".into());
    }
    let conn = ipc::send(&Request::Send { session: session.to_string(), text, key: key.to_string() })?;
    let mut line = String::new();
    std::io::BufReader::new(conn).read_line(&mut line).map_err(|e| e.to_string())?;
    let reply: ipc::SendReply = serde_json::from_str(&line).map_err(|_| "no answer from agentimals".to_string())?;
    if reply.sent { Ok(reply.note) } else { Err(reply.note) }
}

/// The key the daemon handed this box on stdin. Without it, as when started by hand from a
/// terminal, the box cannot send.
fn key_from_stdin() -> Option<String> {
    use std::io::IsTerminal;
    let stdin = std::io::stdin();
    if stdin.is_terminal() {
        return None;
    }
    let mut line = String::new();
    stdin.lock().read_line(&mut line).ok()?;
    Some(line.trim().to_string()).filter(|k| !k.is_empty())
}

/// A message is one line, so line breaks and tabs become spaces. Other control characters go.
pub(crate) fn one_line(text: &str) -> String {
    let joined: Vec<&str> = text.split(['\r', '\n']).map(str::trim).filter(|l| !l.is_empty()).collect();
    let joined = joined.join(" ").replace('\t', " ");
    joined.chars().filter(|c| !c.is_control()).collect()
}

/// The folder name of the session's working directory, as the panel shows it.
fn project_of(session: &str) -> Option<String> {
    let conn = ipc::send(&Request::Status).ok()?;
    let mut line = String::new();
    std::io::BufReader::new(conn).read_line(&mut line).ok()?;
    let list: serde_json::Value = serde_json::from_str(&line).ok()?;
    let cwd = list.as_array()?.iter().find(|s| s["id"] == session)?["cwd"].as_str()?.to_string();
    let name = cwd.trim_end_matches(['/', '\\']).rsplit(['/', '\\']).next().unwrap_or(&cwd);
    Some(name.to_string())
}

/// The end of `text` that fits in `max` logical px, so the caret stays in sight while typing.
fn tail(fonts: &Fonts, text: &str, max: f32) -> String {
    if fonts.measure(text, SIZE, false) <= max {
        return text.to_string();
    }
    let room = max - fonts.measure("…", SIZE, false);
    let mut w = 0.0;
    let mut start = text.len();
    for (i, c) in text.char_indices().rev() {
        let adv = fonts.measure(c.encode_utf8(&mut [0; 4]), SIZE, false);
        if w + adv > room {
            break;
        }
        w += adv;
        start = i;
    }
    format!("…{}", &text[start..])
}

/// The box's content: a line of `text` being written to `project`'s session.
pub fn paint(p: &mut Painter, project: Option<&str>, text: &str, error: Option<&str>, lw: f32, lh: f32) {
    let pal = p.pal;
    p.rrect(0.0, 0.0, lw, lh, 0.0, Some(pal.background), None);
    if POPUP {
        // No frame of its own, so an edge like the panel's.
        p.rrect(0.5, 0.5, lw - 1.0, lh - 1.0, 0.0, None, Some((pal.text.a(0.22), 1.0)));
    }

    let to = match project {
        Some(name) => format!("Message to {name}"),
        None => "Message to the session".into(),
    };
    let to = p.fonts.fit(&to, 12.5, true, lw - 2.0 * PAD);
    p.text(&to, PAD, 24.0, 12.5, true, pal.text);

    p.rrect(PAD, BOX_Y, lw - 2.0 * PAD, BOX_H, 8.0, Some(pal.text.a(0.06)), Some((pal.text.a(0.22), 1.0)));
    let (tx, ty) = (PAD + 10.0, BOX_Y + BOX_H / 2.0 + 4.5);
    let shown = tail(p.fonts, text, lw - 2.0 * PAD - 24.0);
    let used = if text.is_empty() {
        p.text("Type a message", tx, ty, SIZE, false, pal.faint);
        0.0
    } else {
        p.text(&shown, tx, ty, SIZE, false, pal.text)
    };
    p.rrect(tx + used + 1.0, BOX_Y + 9.0, 1.5, BOX_H - 18.0, 0.5, Some(pal.working), None);

    match error {
        Some(e) => {
            let e = p.fonts.fit(e, 11.0, false, lw - 2.0 * PAD);
            p.text(&e, PAD, 94.0, 11.0, false, pal.error)
        }
        None => p.text("Claude reads it when this step ends · Esc cancels", PAD, 94.0, 11.0, false, pal.subtle),
    };
}

struct Open {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    session: String,
    project: Option<String>,
    text: String,
    /// From the daemon, proving this box is the one it opened.
    key: String,
    error: Option<String>,
    pal: Palette,
    fonts: Fonts,
    mods: ModifiersState,
    /// Had the keyboard focus at least once.
    focused: bool,
    open: Option<Open>,
    failed: Option<String>,
}

pub fn run(session: &str) -> Result<(), String> {
    let key = key_from_stdin().ok_or("open the message box from the bubble in the panel")?;
    let el = EventLoop::new().map_err(|e| format!("message window: {e}"))?;
    let mut app = App {
        session: session.to_string(),
        project: project_of(session),
        key,
        text: String::new(),
        error: None,
        pal: crate::config::load().colors,
        fonts: Fonts::load(),
        mods: ModifiersState::empty(),
        focused: false,
        open: None,
        failed: None,
    };
    el.run_app(&mut app).map_err(|e| e.to_string())?;
    app.failed.map_or(Ok(()), Err)
}

impl App {
    fn create(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let title = match &self.project {
            Some(p) => format!("Message {p}"),
            None => "agentimals message".into(),
        };
        let attrs = Window::default_attributes()
            .with_title(title)
            .with_inner_size(LogicalSize::new(W as f64, H as f64))
            .with_resizable(false);
        #[cfg(target_os = "linux")]
        let attrs = winit::platform::wayland::WindowAttributesExtWayland::with_name(attrs, "agentimals", "agentimals");
        // A bare box that pops up at the bubble, above everything, shown once it is in place.
        let attrs = if POPUP {
            attrs.with_decorations(false).with_window_level(WindowLevel::AlwaysOnTop).with_visible(false)
        } else {
            attrs
        };
        let window = Rc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
        let ctx = softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
        let surface = softbuffer::Surface::new(&ctx, window.clone()).map_err(|e| e.to_string())?;
        if POPUP {
            #[cfg(windows)]
            place_at_pointer(&window);
            window.set_visible(true);
        }
        window.focus_window();
        self.open = Some(Open { window, surface });
        Ok(())
    }

    fn redraw(&self) {
        if let Some(o) = &self.open {
            o.window.request_redraw();
        }
    }

    fn draw(&mut self) {
        let Some(o) = &mut self.open else { return };
        let size = o.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        if o.surface.resize(w, h).is_err() {
            return;
        }
        let Some(mut pix) = Pixmap::new(size.width, size.height) else { return };
        let scale = o.window.scale_factor() as f32;
        let lw = size.width as f32 / scale;
        let pal = self.pal;
        let lh = size.height as f32 / scale;
        let mut p = Painter { pix: &mut pix, scale, fonts: &mut self.fonts, pal };
        paint(&mut p, self.project.as_deref(), &self.text, self.error.as_deref(), lw, lh);

        let Ok(mut buf) = o.surface.buffer_mut() else { return };
        // The background is opaque, so premultiplied RGBA is plain RGB here; softbuffer takes 0RGB.
        for (d, s) in buf.iter_mut().zip(pix.data().as_chunks::<4>().0) {
            *d = (s[0] as u32) << 16 | (s[1] as u32) << 8 | s[2] as u32;
        }
        let _ = buf.present();
    }

    fn push(&mut self, s: &str) {
        for c in s.chars().filter(|c| !c.is_control() || *c == '\t') {
            if self.text.chars().count() >= MAX {
                break;
            }
            self.text.push(if c == '\t' { ' ' } else { c });
        }
        self.error = None;
        self.redraw();
    }

    fn submit(&mut self, el: &ActiveEventLoop) {
        match send(&self.session, &self.text, &self.key) {
            Ok(_) => el.exit(),
            Err(e) => {
                self.error = Some(e);
                self.redraw();
            }
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.open.is_none()
            && let Err(e) = self.create(el)
        {
            self.failed = Some(e);
            el.exit();
        }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            // A popup goes away when clicked off, once it has had the keys.
            WindowEvent::Focused(true) => self.focused = true,
            WindowEvent::Focused(false) if POPUP && self.focused => el.exit(),
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.redraw(),
            WindowEvent::ModifiersChanged(m) => self.mods = m.state(),
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let ctrl = self.mods.control_key() || self.mods.super_key();
                match &event.logical_key {
                    Key::Named(NamedKey::Escape) => el.exit(),
                    Key::Named(NamedKey::Enter) => self.submit(el),
                    Key::Named(NamedKey::Backspace) if ctrl => {
                        // A word at a time, like most text fields.
                        let trimmed = self.text.trim_end().len();
                        let cut = self.text[..trimmed].rfind(' ').map_or(0, |i| i + 1);
                        self.text.truncate(cut);
                        self.redraw();
                    }
                    Key::Named(NamedKey::Backspace) => {
                        self.text.pop();
                        self.redraw();
                    }
                    Key::Character(c) if ctrl && c.eq_ignore_ascii_case("v") => {
                        if let Some(clip) = clipboard() {
                            self.push(&one_line(&clip));
                        }
                    }
                    _ if ctrl => {}
                    _ => {
                        if let Some(text) = &event.text {
                            let text = text.to_string();
                            self.push(&text);
                        }
                    }
                }
            }
            _ => {}
        }
    }
}

/// Text on the clipboard, for Ctrl+V.
#[cfg(windows)]
fn clipboard() -> Option<String> {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return None;
        }
        let mut out = None;
        let h = GetClipboardData(CF_UNICODETEXT);
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let mut len = 0;
                while *p.add(len) != 0 {
                    len += 1;
                }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(p, len)));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        out
    }
}

/// Text on the clipboard, for Ctrl+V (Cmd+V on macOS), through the usual command line tools.
#[cfg(unix)]
fn clipboard() -> Option<String> {
    let tools: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("pbpaste", &[])]
    } else {
        &[("wl-paste", &["--no-newline"]), ("xclip", &["-o", "-selection", "clipboard"])]
    };
    tools.iter().find_map(|(bin, args)| {
        let out = std::process::Command::new(bin).args(*args).stdin(std::process::Stdio::null()).output().ok()?;
        out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_popup_opens_under_the_pointer_and_stays_on_screen() {
        let work = (0, 0, 2560, 1400);
        // Under the pointer, right end just past it.
        assert_eq!(popup_origin((2400, 100), (440, 112), 16, work), (2416 - 440, 116));
        // No room below: above the pointer instead.
        assert_eq!(popup_origin((2400, 1350), (440, 112), 16, work), (2416 - 440, 1350 - 16 - 112));
        // Near the left edge: pushed right to stay on screen.
        assert_eq!(popup_origin((100, 100), (440, 112), 16, work).0, 0);
        // On a display to the right of the primary.
        assert_eq!(popup_origin((2600, 50), (440, 112), 16, (2560, 0, 5120, 1400)), (2560, 66));
    }

    #[test]
    fn line_breaks_become_spaces() {
        assert_eq!(one_line("fix the tests\r\n  then commit\n\n"), "fix the tests then commit");
        assert_eq!(one_line("  \n "), "");
        assert_eq!(one_line("a\tb\u{1b}[A\u{3}c"), "a b[Ac");
    }

    #[test]
    fn long_text_shows_its_end() {
        let fonts = Fonts::load();
        let text = "a".repeat(200) + "the end";
        let shown = tail(&fonts, &text, 120.0);
        assert!(shown.starts_with('…') && shown.ends_with("the end"));
        assert!(fonts.measure(&shown, SIZE, false) <= 120.0);
        assert_eq!(tail(&fonts, "short", 120.0), "short");
    }
}
