//! What the pointer does: hovering, clicking and dragging.

use super::Core;
use super::pill::COG_HIT;
use super::strip::STRIP_MAX;
use crate::config::{Corner, config_mtime};
use crate::focus;

/// What the pointer is over.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Target {
    /// A session by id: its dot in the pill, its block in the panel.
    Session(String),
    /// The speech bubble on a hovered panel row: write the session a message.
    Message(String),
    /// The speaker on a hovered panel row of a session whose answer was read: play it or stop it.
    Listen(String),
    /// The cog in the panel footer, or at the end of a pill that does not open on hover.
    Settings,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Left,
    Right,
    Middle,
}

/// The animal the pointer was on as the panel opened over it: what a click means until the pointer
/// moves.
pub(super) struct Aim {
    pub(super) id: String,
    /// The pointer, in the window as it was.
    pub(super) at: (f64, f64),
    pub(super) gaps: (f64, f64),
}

/// How far (logical px) the pointer may stray and still mean the animal it was on.
pub(super) const AIM_SLACK: f64 = 6.0;

/// Moving this far (logical px) with the button held turns a click into a drag.
pub(super) const DRAG_START: f64 = 4.0;

/// A left press: a click when released in place, a drag of the pill once it moves.
pub(super) struct Press {
    /// Pointer at the press, screen logical px.
    pub(super) start: (f64, f64),
    /// The point of the window held under the pointer, window logical px.
    pub(super) grab: (f64, f64),
    pub(super) dragging: bool,
}

impl Core {
    /// Resting the pointer on the pill opens the panel. The macOS menu bar has no other way to it.
    pub(super) fn opens_on_hover(&self) -> bool {
        self.cfg.panel_on_hover || self.bar
    }

    /// What is under the pointer, if anything.
    pub(super) fn hit(&self, x: f64, y: f64) -> Option<Target> {
        if let Some(aim) = self.aim.as_ref().filter(|_| self.expanded && !self.hover_strip)
            && self.view().sessions.iter().any(|s| s.id == aim.id)
        {
            return Some(Target::Session(aim.id.clone()));
        }
        // Nothing holds still to be clicked on its way.
        if self.morph.is_some() && !self.hover_strip {
            return None;
        }
        let view = self.lineup();
        if self.expanded && !self.hover_strip {
            return self.panel(&view.sessions).hit(x as f32, y as f32);
        }
        let zoom = self.zoom();
        if let Some((cx, cy)) = self.pill_cog_spot() {
            let near = |a: f64, b: f32| (a as f32 / zoom - b).abs() <= COG_HIT / 2.0;
            if near(x, cx) && near(y, cy) {
                return Some(Target::Settings);
            }
        }
        let st = self.style();
        let at = if st.vertical { y } else { x } as f32 / zoom;
        let shown = if self.bar { STRIP_MAX } else { usize::MAX };
        let mut from = st.start - st.gap / 2.0;
        for s in view.sessions.iter().take(shown) {
            let to = from + st.slot(s);
            if (from..to).contains(&at) {
                return s.left.is_none().then(|| Target::Session(s.id.clone()));
            }
            from = to;
        }
        None
    }

    /// The session under the pointer on the pill, to remember while the panel opens over it.
    pub(super) fn aim(&self) -> Option<Aim> {
        let at = self.hover.filter(|_| !self.bar)?;
        match self.hit(at.0, at.1)? {
            Target::Session(id) => Some(Aim { id, at, gaps: self.corner_gaps(at) }),
            _ => None,
        }
    }

    /// How far a point of the window is from the corner it is anchored by, which stays put as the
    /// window changes size.
    pub(super) fn corner_gaps(&self, (x, y): (f64, f64)) -> (f64, f64) {
        let (w, h) = self.desired_size();
        let right = matches!(self.cfg.corner, Corner::TopRight | Corner::BottomRight);
        let bottom = matches!(self.cfg.corner, Corner::BottomRight | Corner::BottomLeft);
        (if right { w as f64 - x } else { x }, if bottom { h as f64 - y } else { y })
    }

    /// Forget the animal aimed at once the pointer has moved off it. Until the window has its new
    /// size, the pointer is still reported in the old one.
    pub(super) fn keep_aim(&mut self) {
        let (Some(aim), Some(at)) = (&self.aim, self.hover) else { return };
        let near = |a: (f64, f64), b: (f64, f64)| (a.0 - b.0).hypot(a.1 - b.1) <= AIM_SLACK;
        if !near(at, aim.at) && !near(self.corner_gaps(at), aim.gaps) {
            self.aim = None;
        }
    }

    pub fn pointer_enter(&mut self, x: f64, y: f64) {
        self.hover = Some((x, y));
        self.keep_aim();
        self.hover_since = Some(self.clock.now());
        self.left_at = None;
        self.dirty = true;
    }

    pub fn pointer_motion(&mut self, x: f64, y: f64) {
        // macOS reports where the pointer is, moved or not.
        self.moved |= self.hover != Some((x, y));
        self.hover = Some((x, y));
        self.keep_aim();
        // Moving on after a drop starts the hover dwell again.
        if self.hover_since.is_none() && self.press.is_none() {
            self.hover_since = Some(self.clock.now());
        }
    }

    pub fn pointer_leave(&mut self) {
        self.hover = None;
        self.hover_since = None;
        self.held_shut = false;
        self.left_at = Some(self.clock.now());
        self.dirty = true;
    }

    /// Tell the core which surface the pointer coordinates belong to: the strip or the window.
    pub fn pointer_on_strip(&mut self, on: bool) {
        if self.hover_strip != on {
            self.hover_strip = on;
            self.dirty = true;
        }
    }

    pub fn hovering(&self) -> bool {
        self.hover.is_some()
    }

    /// A button went down at `cursor` (screen logical px, None when the backend cannot tell).
    /// Left waits for `release` to tell a click from a drag; the others click right away.
    pub fn press(&mut self, button: Button, cursor: Option<(f64, f64)>) {
        match (button, cursor, self.hover) {
            (Button::Left, Some(start), Some(grab)) if !self.bar => {
                self.press = Some(Press { start, grab, dragging: false });
            }
            _ => self.click(button),
        }
    }

    /// The pointer moved to `cursor` (screen logical px) on a `screen` of that size. While the
    /// left button is held this drags the pill: its corner and gaps in `cfg` follow, for the
    /// backend to place the window by.
    pub fn drag(&mut self, cursor: (f64, f64), screen: (f64, f64)) {
        let Some(p) = &mut self.press else { return };
        if !p.dragging {
            if (cursor.0 - p.start.0).hypot(cursor.1 - p.start.1) < DRAG_START {
                return;
            }
            p.dragging = true;
            let was_expanded = self.expanded;
            // Drag the dots alone; the panel shuts and stays shut until the drop.
            self.expanded = false;
            self.aim = None;
            self.morph = None;
            self.pinned = false;
            self.left_at = None;
            self.hover_since = None;
            if was_expanded {
                let (w, h) = self.desired_size();
                if let Some(p) = &mut self.press {
                    p.grab = (w as f64 / 2.0, h as f64 / 2.0);
                }
            }
        }
        let Some(p) = &self.press else { return };
        let (w, h) = self.desired_size();
        let at = (cursor.0 - p.grab.0, cursor.1 - p.grab.1);
        let (corner, offset) = crate::config::nearest(at, (w as f64, h as f64), screen);
        if self.cfg.corner != corner || self.cfg.offset != Some(offset) {
            self.cfg.corner = corner;
            self.cfg.offset = Some(offset);
            self.dirty = true;
        }
    }

    /// Mid drag, the pointer is over the display named `name`: the pill moves there, and the
    /// drop keeps it there. `drag`'s cursor and screen are then that display's. Before the drag
    /// starts (a click) this does nothing.
    pub fn drag_monitor(&mut self, name: &str) {
        if self.dragging() && self.cfg.monitor.as_deref() != Some(name) {
            self.cfg.monitor = Some(name.to_string());
            self.dirty = true;
        }
    }

    /// The left button is held since a `press`.
    pub fn pressed(&self) -> bool {
        self.press.is_some()
    }

    /// The pointer is mid drag.
    pub fn dragging(&self) -> bool {
        self.press.as_ref().is_some_and(|p| p.dragging)
    }

    /// The left button went up: click if it stayed put, or keep where a drag left the pill.
    pub fn release(&mut self) {
        let Some(p) = self.press.take() else { return };
        if !p.dragging {
            self.click(Button::Left);
            return;
        }
        self.dirty = true;
        if !self.live {
            return;
        }
        let offset = self.cfg.offset.map(|o| serde_json::json!({ "x": o.x, "y": o.y }));
        let monitor = self.cfg.monitor.clone().map(serde_json::Value::from);
        let saved = crate::config::set("corner", self.cfg.corner.name().into())
            .and_then(|_| crate::config::set("offset", offset.unwrap_or_default()))
            .and_then(|_| crate::config::set("monitor", monitor.unwrap_or_default()));
        match saved {
            Ok(()) => self.config_mtime = config_mtime(),
            Err(e) => eprintln!("agentimals: could not save the position: {e}"),
        }
    }

    /// The press was cut short (the window lost the pointer): keep a drag, drop a click.
    pub fn release_drag(&mut self) {
        if self.dragging() {
            self.release();
        } else {
            self.press = None;
        }
    }

    pub fn click(&mut self, button: Button) {
        let Some((x, y)) = self.hover else { return };
        let id = match self.hit(x, y) {
            Some(Target::Session(id)) => id,
            Some(Target::Message(id)) if button == Button::Left => {
                self.open_message(&id);
                return;
            }
            Some(Target::Message(id)) => id,
            Some(Target::Listen(id)) if button == Button::Left => {
                if self.speaker.toggle(&id, self.cfg.speech_volume) {
                    self.speech_changed();
                }
                return;
            }
            Some(Target::Listen(id)) => id,
            Some(Target::Settings) => {
                if button == Button::Left {
                    self.children.open_settings();
                }
                return;
            }
            None => return,
        };
        // Clicked in the pill, it has what it came for: no panel over it until the pointer leaves.
        if !self.expanded {
            self.held_shut = true;
            self.hover_since = None;
        }
        match button {
            Button::Left => {
                if let Some(s) = self.state.sessions.get_mut(&id) {
                    s.mark_seen();
                    focus::focus(s.origin.clone());
                }
                // Back at it, and told what it said.
                if self.speaker.play_unheard(&id, self.cfg.speech_volume) {
                    self.speech_changed();
                }
            }
            Button::Right | Button::Middle => {
                if let Some(since) = self.state.sessions.get(&id).map(|s| s.since) {
                    self.parting(|core| core.dismissed.insert(id, since));
                }
            }
        }
        self.changed();
    }
}
