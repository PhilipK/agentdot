//! A window painted in software and shown through softbuffer.

use crate::render::{Fonts, Painter, Palette};
use std::num::NonZeroU32;
use std::rc::Rc;
use tiny_skia::Pixmap;
use winit::event_loop::ActiveEventLoop;
use winit::window::{Window, WindowAttributes};

pub(super) struct Canvas {
    pub(super) window: Rc<Window>,
    surface: softbuffer::Surface<Rc<Window>, Rc<Window>>,
}

impl Canvas {
    pub(super) fn open(el: &ActiveEventLoop, attrs: WindowAttributes) -> Result<Canvas, String> {
        #[cfg(target_os = "linux")]
        let attrs = winit::platform::wayland::WindowAttributesExtWayland::with_name(attrs, "agentimals", "agentimals");
        let window = Rc::new(el.create_window(attrs).map_err(|e| e.to_string())?);
        let ctx = softbuffer::Context::new(window.clone()).map_err(|e| e.to_string())?;
        let surface = softbuffer::Surface::new(&ctx, window.clone()).map_err(|e| e.to_string())?;
        Ok(Canvas { window, surface })
    }

    /// Show what `draw` paints, given the window's size in logical px.
    pub(super) fn paint(&mut self, fonts: &mut Fonts, pal: Palette, draw: impl FnOnce(&mut Painter, f32, f32)) {
        let size = self.window.inner_size();
        let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else { return };
        if self.surface.resize(w, h).is_err() {
            return;
        }
        let Some(mut pix) = Pixmap::new(size.width, size.height) else { return };
        let scale = self.window.scale_factor() as f32;
        let mut p = Painter { pix: &mut pix, scale, fonts, pal };
        draw(&mut p, size.width as f32 / scale, size.height as f32 / scale);
        let Ok(mut buf) = self.surface.buffer_mut() else { return };
        // The background is opaque, so premultiplied RGBA is plain RGB here; softbuffer takes 0RGB.
        for (d, s) in buf.iter_mut().zip(pix.data().as_chunks::<4>().0) {
            *d = (s[0] as u32) << 16 | (s[1] as u32) << 8 | s[2] as u32;
        }
        let _ = buf.present();
    }
}
