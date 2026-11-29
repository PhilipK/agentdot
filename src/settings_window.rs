//! `agentimals settings`: the settings as a normal desktop window (winit), painted in software
//! and shown through softbuffer, the same on every platform.

use crate::render::{Fonts, Painter};
use crate::settings::{self, Hit, Model};
use std::num::NonZeroU32;
use std::rc::Rc;
use tiny_skia::Pixmap;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{CursorIcon, Icon, Window, WindowId};

struct Open {
    window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
}

struct App {
    model: Model,
    fonts: Fonts,
    open: Option<Open>,
    /// Pointer in logical px.
    pointer: Option<(f32, f32)>,
    hover: Option<Hit>,
    error: Option<String>,
}

pub fn run() -> Result<(), String> {
    let el = EventLoop::new().map_err(|e| format!("settings window: {e}"))?;
    let mut app = App { model: Model::load(), fonts: Fonts::load(), open: None, pointer: None, hover: None, error: None };
    el.run_app(&mut app).map_err(|e| e.to_string())?;
    app.error.map_or(Ok(()), Err)
}

impl App {
    fn create(&mut self, el: &ActiveEventLoop) -> Result<(), String> {
        let attrs = Window::default_attributes()
            .with_title("agentimals settings")
            .with_inner_size(LogicalSize::new(settings::W as f64, settings::height() as f64))
            .with_resizable(false);
        let icon = crate::animals::icon(64).and_then(|pix| Icon::from_rgba(pix.data().to_vec(), 64, 64).ok());
        let attrs = attrs.with_window_icon(icon);
        #[cfg(target_os = "linux")]
        let attrs = winit::platform::wayland::WindowAttributesExtWayland::with_name(attrs, "agentimals", "agentimals");
        let window = Rc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
        let ctx = softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
        let surface = softbuffer::Surface::new(&ctx, window.clone()).map_err(|e| e.to_string())?;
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
        let pal = self.model.cfg.colors;
        let mut p = Painter { pix: &mut pix, scale, fonts: &mut self.fonts, pal };
        let (lw, lh) = (size.width as f32 / scale, size.height as f32 / scale);
        settings::draw(&mut p, &self.model, self.hover, lw, lh);
        let Ok(mut buf) = o.surface.buffer_mut() else { return };
        // The background is opaque, so premultiplied RGBA is plain RGB here; softbuffer takes 0RGB.
        for (d, s) in buf.iter_mut().zip(pix.data().as_chunks::<4>().0) {
            *d = (s[0] as u32) << 16 | (s[1] as u32) << 8 | s[2] as u32;
        }
        let _ = buf.present();
    }

    fn logical_h(&self) -> f32 {
        self.open.as_ref().map_or(settings::height(), |o| {
            o.window.inner_size().height as f32 / o.window.scale_factor() as f32
        })
    }

    fn update_hover(&mut self) {
        let hover = self.pointer.and_then(|(x, y)| settings::hit(&self.fonts, &self.model, x, y, self.logical_h()));
        if hover != self.hover {
            self.hover = hover;
            if let Some(o) = &self.open {
                o.window.set_cursor(if hover.is_some_and(Hit::clickable) { CursorIcon::Pointer } else { CursorIcon::Default });
            }
            self.redraw();
        }
    }

    fn click(&mut self) {
        let Some(hit) = self.hover else { return };
        if hit == Hit::OpenConfig {
            settings::open_config();
            return;
        }
        let change = self.model.apply(hit);
        if matches!(hit, Hit::Animal(_)) {
            settings::introduce(&self.model);
        }
        if let Some(change) = change
            && let Err(e) = settings::persist(&change, &self.model) {
                self.model.error = Some(e);
            }
        self.redraw();
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.open.is_none()
            && let Err(e) = self.create(el) {
                self.error = Some(e);
                el.exit();
            }
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => el.exit(),
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && event.logical_key == Key::Named(NamedKey::Escape) =>
            {
                el.exit()
            }
            WindowEvent::RedrawRequested => self.draw(),
            WindowEvent::Resized(_) | WindowEvent::ScaleFactorChanged { .. } => self.redraw(),
            // A shortcut or a hand edit may have changed things while the window sat behind.
            WindowEvent::Focused(true) => {
                self.model = Model { picked: self.model.picked, ..Model::load() };
                self.redraw();
            }
            WindowEvent::CursorMoved { position, .. } => {
                let s = self.open.as_ref().map_or(1.0, |o| o.window.scale_factor());
                self.pointer = Some(((position.x / s) as f32, (position.y / s) as f32));
                self.update_hover();
            }
            WindowEvent::CursorLeft { .. } => {
                self.pointer = None;
                self.update_hover();
            }
            WindowEvent::MouseInput { state: ElementState::Pressed, button: MouseButton::Left, .. } => self.click(),
            _ => {}
        }
    }
}
