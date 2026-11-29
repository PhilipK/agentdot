//! The settings window's content: every option the overlay picks up live, as toggles and
//! choice buttons, drawn with the overlay's painter. Platform neutral; `settings_window` puts
//! it in a normal desktop window (`agentimals settings`).

use crate::autohide;
use crate::config::{self, Config, Corner, Layout};
use crate::ipc::{self, Request};
use crate::render::{Fonts, Painter, Rgba};
use crate::sound;
use crate::state::Alert;
use serde_json::Value;

/// Window width in logical px.
pub const W: f32 = 420.0;
const PAD_X: f32 = 20.0;
const TOP: f32 = 6.0;
const HEAD_H: f32 = 30.0;
const ROW_H: f32 = 38.0;
const FOOT_H: f32 = 48.0;
const SWITCH_W: f32 = 30.0;
const SWITCH_H: f32 = 17.0;
const SEG_H: f32 = 22.0;
const CORNER_SEG_W: f32 = 30.0;
const LINK: &str = "Open config.json";

const VOLUMES: [f32; 4] = [0.25, 0.5, 0.75, 1.0];
const OPACITIES: [f32; 4] = [0.6, 0.75, 0.9, 1.0];
const LINGERS: [u64; 4] = [10, 25, 60, 120];
const LAYOUTS: [Layout; 2] = [Layout::Horizontal, Layout::Vertical];
const CORNERS: [Corner; 4] = [Corner::TopLeft, Corner::TopRight, Corner::BottomLeft, Corner::BottomRight];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Item {
    SoundNeedsInput,
    SoundDone,
    CritterSounds,
    Volume,
    Mute,
    AutoHide,
    Linger,
    HideWhenEmpty,
    Opacity,
    Corner,
    Layout,
    Large,
    MenuBar,
    Critters,
    Branch,
    Messages,
    Limit,
    LimitLevels,
}

enum Control {
    Toggle,
    Choice(&'static [&'static str]),
    Corner,
}

impl Item {
    fn label(self) -> &'static str {
        match self {
            Item::SoundNeedsInput => "Sound when a session needs you",
            Item::SoundDone => "Sound when a turn finishes",
            Item::CritterSounds => "Agentimal voices",
            Item::Volume => "Volume",
            Item::Mute => "Mute all sounds",
            Item::AutoHide => "Auto hide",
            Item::Linger => "Finished turns show for",
            Item::HideWhenEmpty => "Hide when no sessions run",
            Item::Opacity => "Pill opacity",
            Item::Corner => "Corner",
            Item::Layout => "Layout",
            Item::Large => "Large mode",
            Item::MenuBar => "Menu bar",
            Item::Critters => "Agentimals",
            Item::Branch => "Branch in the panel",
            Item::Messages => "Message bubble in the panel",
            Item::Limit => "Usage ring",
            Item::LimitLevels => "Color usage by level",
        }
    }

    fn description(self) -> &'static str {
        match self {
            Item::SoundNeedsInput => "Permission prompts, questions, failed turns",
            Item::SoundDone => "A session hands the turn back to you",
            Item::CritterSounds => "Hear which repository it is",
            Item::Volume if cfg!(windows) => "Loudness of agentimal voices",
            Item::Volume => "Loudness of all sounds",
            Item::Mute => "Silences everything, like agentimals mute",
            Item::AutoHide => "Stay hidden until a session needs you",
            Item::Linger => "In auto hide, until you look",
            Item::HideWhenEmpty => "No pill at all while idle",
            Item::Opacity => "The collapsed pill",
            Item::Corner => "Pick one, or drag the pill anywhere",
            Item::Layout => "A row or a column",
            Item::Large => "Twice the size, easy to see from afar",
            Item::MenuBar => "Off floats a full size pill, as on Linux",
            Item::Critters => "One kind per repository; off draws plain dots",
            Item::Branch => "Name the git branch a session is on",
            Item::Messages => "Type into a session's terminal from its row",
            Item::Limit => "5 hour plan usage around the pill",
            Item::LimitLevels => "Green, then sand, orange, red as it fills",
        }
    }

    fn control(self) -> Control {
        match self {
            Item::Volume => Control::Choice(&["25%", "50%", "75%", "100%"]),
            Item::Opacity => Control::Choice(&["60%", "75%", "90%", "100%"]),
            Item::Linger => Control::Choice(&["10s", "25s", "1m", "2m"]),
            Item::Layout => Control::Choice(&["Horizontal", "Vertical"]),
            Item::Corner => Control::Corner,
            _ => Control::Toggle,
        }
    }
}

/// Sections in window order.
fn sections() -> Vec<(&'static str, Vec<Item>)> {
    let sounds = [Item::SoundNeedsInput, Item::SoundDone, Item::CritterSounds, Item::Volume, Item::Mute];
    // Only macOS has the menu bar mode.
    let look = [
        Item::MenuBar,
        Item::Corner,
        Item::Layout,
        Item::Large,
        Item::Critters,
        Item::Branch,
        Item::Messages,
        Item::Limit,
        Item::LimitLevels,
    ];
    vec![
        ("SOUNDS", sounds.to_vec()),
        ("VISIBILITY", vec![Item::AutoHide, Item::Linger, Item::HideWhenEmpty, Item::Opacity]),
        ("LOOK", look.into_iter().filter(|&i| cfg!(target_os = "macos") || i != Item::MenuBar).collect()),
    ]
}

enum Line {
    Head(&'static str),
    Row(Item),
}

/// Every header and row with its top edge.
fn lines() -> Vec<(f32, Line)> {
    let mut y = TOP;
    let mut out = Vec::new();
    for (name, items) in sections() {
        out.push((y, Line::Head(name)));
        y += HEAD_H;
        for item in items {
            out.push((y, Line::Row(item)));
            y += ROW_H;
        }
    }
    out
}

/// Window height in logical px.
pub fn height() -> f32 {
    let rows: usize = sections().iter().map(|(_, items)| items.len()).sum();
    TOP + sections().len() as f32 * HEAD_H + rows as f32 * ROW_H + FOOT_H
}

/// What the pointer is over.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hit {
    Toggle(Item),
    Choice(Item, usize),
    OpenConfig,
}

/// What a click changed, to be saved by `persist`.
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Config(&'static str, Value),
    AutoHide(bool),
    Mute(bool),
}

/// The settings as the window shows them.
pub struct Model {
    pub cfg: Config,
    /// Runtime auto hide (`agentimals autohide`), which overrides the config.
    pub auto_hide: bool,
    pub muted: bool,
    /// Why config.json could not be read; config changes are refused until it is fixed.
    pub error: Option<String>,
}

impl Model {
    pub fn load() -> Model {
        let (cfg, error) = match config::try_load() {
            Ok(cfg) => (cfg, None),
            Err(e) => (Config::default(), Some(e)),
        };
        Model {
            auto_hide: autohide::load(&crate::overlay::autohide_path()).unwrap_or(cfg.auto_hide),
            muted: sound::load_muted(&crate::overlay::mute_path()),
            cfg,
            error,
        }
    }

    fn on(&self, item: Item) -> bool {
        match item {
            Item::SoundNeedsInput => self.cfg.sound_needs_input,
            Item::SoundDone => self.cfg.sound_done,
            Item::CritterSounds => self.cfg.critter_sounds,
            Item::Mute => self.muted,
            Item::AutoHide => self.auto_hide,
            Item::HideWhenEmpty => self.cfg.hide_when_empty,
            Item::Large => self.cfg.large,
            Item::MenuBar => self.cfg.menu_bar,
            Item::Critters => self.cfg.critters,
            Item::Branch => self.cfg.show_branch,
            Item::Messages => self.cfg.messages,
            Item::Limit => self.cfg.show_session_limit,
            Item::LimitLevels => self.cfg.session_limit_levels,
            Item::Volume | Item::Linger | Item::Opacity | Item::Corner | Item::Layout => false,
        }
    }

    /// The highlighted choice; none when the config holds a value off the list.
    fn selected(&self, item: Item) -> Option<usize> {
        let near = |opts: &[f32], v: f32| opts.iter().position(|o| (o - v).abs() < 0.005);
        match item {
            Item::Volume => near(&VOLUMES, self.cfg.volume),
            Item::Opacity => near(&OPACITIES, self.cfg.opacity),
            Item::Linger => LINGERS.iter().position(|&l| l == self.cfg.auto_hide_linger_secs),
            Item::Layout => LAYOUTS.iter().position(|&l| l == self.cfg.layout),
            Item::Corner => CORNERS.iter().position(|&c| c == self.cfg.corner),
            _ => None,
        }
    }

    /// Apply a click and say what to save. Config changes are refused while config.json is broken.
    pub fn apply(&mut self, hit: Hit) -> Option<Change> {
        match hit {
            Hit::OpenConfig => return None,
            Hit::Toggle(Item::Mute) => {
                self.muted = !self.muted;
                return Some(Change::Mute(self.muted));
            }
            Hit::Toggle(Item::AutoHide) => {
                self.auto_hide = !self.auto_hide;
                return Some(Change::AutoHide(self.auto_hide));
            }
            _ if self.error.is_some() => return None,
            _ => {}
        }
        let c = &mut self.cfg;
        let flip = |key, v: &mut bool| {
            *v = !*v;
            Change::Config(key, Value::Bool(*v))
        };
        Some(match hit {
            Hit::Toggle(Item::SoundNeedsInput) => flip("sound_needs_input", &mut c.sound_needs_input),
            Hit::Toggle(Item::SoundDone) => flip("sound_done", &mut c.sound_done),
            Hit::Toggle(Item::CritterSounds) => flip("critter_sounds", &mut c.critter_sounds),
            Hit::Toggle(Item::HideWhenEmpty) => flip("hide_when_empty", &mut c.hide_when_empty),
            Hit::Toggle(Item::Large) => flip("large", &mut c.large),
            Hit::Toggle(Item::MenuBar) => flip("menu_bar", &mut c.menu_bar),
            Hit::Toggle(Item::Critters) => flip("critters", &mut c.critters),
            Hit::Toggle(Item::Branch) => flip("show_branch", &mut c.show_branch),
            Hit::Toggle(Item::Messages) => flip("messages", &mut c.messages),
            Hit::Toggle(Item::Limit) => flip("show_session_limit", &mut c.show_session_limit),
            Hit::Toggle(Item::LimitLevels) => flip("session_limit_levels", &mut c.session_limit_levels),
            Hit::Choice(Item::Volume, i) => {
                c.volume = *VOLUMES.get(i)?;
                Change::Config("volume", Value::from(c.volume as f64))
            }
            Hit::Choice(Item::Opacity, i) => {
                c.opacity = *OPACITIES.get(i)?;
                Change::Config("opacity", Value::from(c.opacity as f64))
            }
            Hit::Choice(Item::Linger, i) => {
                c.auto_hide_linger_secs = *LINGERS.get(i)?;
                Change::Config("auto_hide_linger_secs", Value::from(c.auto_hide_linger_secs))
            }
            Hit::Choice(Item::Layout, i) => {
                c.layout = *LAYOUTS.get(i)?;
                Change::Config("layout", Value::from(c.layout.name()))
            }
            Hit::Choice(Item::Corner, i) => {
                c.corner = *CORNERS.get(i)?;
                c.offset = None;
                Change::Config("corner", Value::from(c.corner.name()))
            }
            _ => return None,
        })
    }
}

/// Save a change and tell a running overlay to pick it up. Plays a sample when a sound turns
/// on or the volume changes.
pub fn persist(change: &Change, model: &Model) -> Result<(), String> {
    match change {
        Change::Config(key, value) => {
            config::set(key, value.clone())?;
            // Picking a corner puts the pill back into it, wherever it was dragged to.
            if *key == "corner" {
                config::set("offset", Value::Null)?;
            }
        }
        Change::AutoHide(on) => autohide::save(&crate::overlay::autohide_path(), *on),
        Change::Mute(muted) => sound::save_muted(&crate::overlay::mute_path(), *muted),
    }
    // The overlay may not be running; it reads the files when it starts.
    let _ = ipc::send(&Request::Reload);
    let sample = match change {
        Change::Config("sound_needs_input", Value::Bool(true)) => Some(Alert::NeedsInput),
        Change::Config("sound_done" | "critter_sounds", Value::Bool(true))
        | Change::Config("volume", _)
        | Change::Mute(false) => Some(Alert::Done),
        _ => None,
    };
    if let Some(alert) = sample.filter(|_| !model.muted) {
        sound::play(alert, model.cfg.sample_voice(), model.cfg.volume);
    }
    Ok(())
}

/// Open config.json in the default app, creating an empty one first.
pub fn open_config() {
    let path = config::path();
    if !path.exists() {
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let _ = std::fs::write(&path, "{}\n");
    }
    let mut cmd = if cfg!(windows) {
        let mut c = std::process::Command::new("explorer");
        c.arg(&path);
        c
    } else {
        let mut c = std::process::Command::new(if cfg!(target_os = "macos") { "open" } else { "xdg-open" });
        c.arg(&path);
        c
    };
    let _ = cmd.stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
}

/// Choice segments of a row as (x, width), right aligned.
fn segments(fonts: &Fonts, item: Item) -> Vec<(f32, f32)> {
    let widths: Vec<f32> = match item.control() {
        Control::Choice(labels) => labels.iter().map(|l| (fonts.measure(l, 11.0, false) + 16.0).max(34.0)).collect(),
        Control::Corner => vec![CORNER_SEG_W; CORNERS.len()],
        Control::Toggle => return Vec::new(),
    };
    let mut x = W - PAD_X - widths.iter().sum::<f32>();
    widths
        .into_iter()
        .map(|w| {
            let seg = (x, w);
            x += w;
            seg
        })
        .collect()
}

fn link_box(fonts: &Fonts, h: f32) -> (f32, f32, f32, f32) {
    let w = fonts.measure(LINK, 11.5, false);
    (W - PAD_X - w, h - FOOT_H / 2.0 - 9.0, w, 18.0)
}

/// What is under logical point (`x`, `y`) in a window of logical height `h`.
pub fn hit(fonts: &Fonts, x: f32, y: f32, h: f32) -> Option<Hit> {
    let (lx, ly, lw, lh) = link_box(fonts, h);
    if x >= lx - 4.0 && x <= lx + lw + 4.0 && y >= ly && y <= ly + lh {
        return Some(Hit::OpenConfig);
    }
    for (top, line) in lines() {
        let Line::Row(item) = line else { continue };
        if y < top || y >= top + ROW_H {
            continue;
        }
        return match item.control() {
            Control::Toggle => Some(Hit::Toggle(item)),
            _ => {
                let cy = top + ROW_H / 2.0;
                if (y - cy).abs() > SEG_H / 2.0 + 2.0 {
                    return None;
                }
                segments(fonts, item)
                    .iter()
                    .position(|&(sx, sw)| x >= sx && x < sx + sw)
                    .map(|i| Hit::Choice(item, i))
            }
        };
    }
    None
}

/// Paint the window, `w` x `h` logical px.
pub fn draw(p: &mut Painter, model: &Model, hover: Option<Hit>, w: f32, h: f32) {
    let pal = p.pal;
    p.rrect(0.0, 0.0, w, h, 0.0, Some(Rgba(pal.background.0, pal.background.1, pal.background.2, 1.0)), None);
    let accent = pal.working;
    for (top, line) in lines() {
        match line {
            Line::Head(name) => {
                p.text(name, PAD_X, top + HEAD_H - 9.0, 10.0, true, pal.faint);
            }
            Line::Row(item) => {
                let row_hover = hover == Some(Hit::Toggle(item));
                if row_hover {
                    p.rrect(PAD_X - 10.0, top + 1.0, W - 2.0 * (PAD_X - 10.0), ROW_H - 2.0, 8.0, Some(pal.text.a(0.05)), None);
                }
                let segs = segments(p.fonts, item);
                let text_right = segs.first().map_or(W - PAD_X - SWITCH_W, |s| s.0) - 12.0;
                let label = p.fonts.fit(item.label(), 12.5, false, text_right - PAD_X);
                p.text(&label, PAD_X, top + 16.0, 12.5, false, pal.text);
                let desc = p.fonts.fit(item.description(), 10.5, false, text_right - PAD_X);
                p.text(&desc, PAD_X, top + 30.0, 10.5, false, pal.faint);
                let cy = top + ROW_H / 2.0;
                match item.control() {
                    Control::Toggle => {
                        let on = model.on(item);
                        let (x, y) = (W - PAD_X - SWITCH_W, cy - SWITCH_H / 2.0);
                        let track = if on { accent } else { pal.text.a(if row_hover { 0.24 } else { 0.16 }) };
                        p.rrect(x, y, SWITCH_W, SWITCH_H, SWITCH_H / 2.0, Some(track), None);
                        let kx = if on { x + SWITCH_W - SWITCH_H / 2.0 } else { x + SWITCH_H / 2.0 };
                        p.circle(kx, cy, SWITCH_H / 2.0 - 2.5, if on { pal.background } else { pal.text.a(0.8) });
                    }
                    control => {
                        let sel = model.selected(item);
                        let (x0, _) = segs[0];
                        let total: f32 = segs.iter().map(|s| s.1).sum();
                        p.rrect(x0, cy - SEG_H / 2.0, total, SEG_H, 6.0, Some(pal.text.a(0.06)), Some((pal.text.a(0.10), 1.0)));
                        for (i, &(sx, sw)) in segs.iter().enumerate() {
                            let (bx, by, bw, bh) = (sx + 2.0, cy - SEG_H / 2.0 + 2.0, sw - 4.0, SEG_H - 4.0);
                            let selected = sel == Some(i);
                            if selected {
                                p.rrect(bx, by, bw, bh, 4.5, Some(accent), None);
                            } else if hover == Some(Hit::Choice(item, i)) {
                                p.rrect(bx, by, bw, bh, 4.5, Some(pal.text.a(0.09)), None);
                            }
                            let fg = if selected { pal.background } else { pal.subtle };
                            match control {
                                Control::Choice(labels) => {
                                    let tw = p.fonts.measure(labels[i], 11.0, selected);
                                    p.text(labels[i], sx + (sw - tw) / 2.0, cy + 4.0, 11.0, selected, fg);
                                }
                                _ => draw_corner_icon(p, sx + sw / 2.0, cy, CORNERS[i], fg),
                            }
                        }
                    }
                }
            }
        }
    }
    // Footer: what lives only in the file, and a way to open it.
    let ft = h - FOOT_H;
    p.rrect(PAD_X, ft + 4.0, W - 2.0 * PAD_X, 1.0, 0.5, Some(pal.text.a(0.08)), None);
    let (lx, ly, lw, _) = link_box(p.fonts, h);
    let base = ly + 13.0;
    let link_c = if hover == Some(Hit::OpenConfig) { pal.text } else { pal.working };
    p.text(LINK, lx, base, 11.5, false, link_c);
    if hover == Some(Hit::OpenConfig) {
        p.rrect(lx, base + 2.0, lw, 1.0, 0.5, Some(link_c), None);
    }
    let avail = lx - 12.0 - PAD_X;
    let (note, c) = match &model.error {
        Some(e) => (format!("config.json is broken, changes are not saved: {e}"), pal.error),
        None => ("Colors and margin are set in the file".to_string(), pal.faint),
    };
    let note = p.fonts.fit(&note, 10.5, false, avail);
    p.text(&note, PAD_X, base, 10.5, false, c);
}

/// A tiny screen outline with the chosen corner marked.
fn draw_corner_icon(p: &mut Painter, cx: f32, cy: f32, corner: Corner, c: Rgba) {
    let (w, h) = (16.0, 11.0);
    let (x, y) = (cx - w / 2.0, cy - h / 2.0);
    p.rrect(x, y, w, h, 2.0, None, Some((c.a(0.7), 1.1)));
    let (dx, dy) = match corner {
        Corner::TopLeft => (x + 2.0, y + 2.0),
        Corner::TopRight => (x + w - 7.0, y + 2.0),
        Corner::BottomLeft => (x + 2.0, y + h - 5.0),
        Corner::BottomRight => (x + w - 7.0, y + h - 5.0),
    };
    p.rrect(dx, dy, 5.0, 3.0, 1.0, Some(c), None);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> Model {
        Model { cfg: Config::default(), auto_hide: false, muted: false, error: None }
    }

    #[test]
    fn toggles_flip_their_config_field() {
        let mut m = model();
        assert_eq!(m.apply(Hit::Toggle(Item::SoundDone)), Some(Change::Config("sound_done", Value::Bool(true))));
        assert!(m.cfg.sound_done);
        assert_eq!(m.apply(Hit::Toggle(Item::Critters)), Some(Change::Config("critters", Value::Bool(false))));
        assert!(!m.cfg.critters);
        assert_eq!(m.apply(Hit::Toggle(Item::CritterSounds)), Some(Change::Config("critter_sounds", Value::Bool(false))));
        assert_eq!(m.apply(Hit::Toggle(Item::Branch)), Some(Change::Config("show_branch", Value::Bool(false))));
        assert!(!m.on(Item::Messages));
        assert_eq!(m.apply(Hit::Toggle(Item::Messages)), Some(Change::Config("messages", Value::Bool(true))));
        assert!(m.on(Item::Messages));
        assert_eq!(m.apply(Hit::Toggle(Item::Mute)), Some(Change::Mute(true)));
        assert!(m.muted);
        assert_eq!(m.apply(Hit::Toggle(Item::AutoHide)), Some(Change::AutoHide(true)));
    }

    #[test]
    fn choices_set_values() {
        let mut m = model();
        assert_eq!(m.selected(Item::Volume), Some(1));
        assert_eq!(m.selected(Item::Corner), Some(1));
        m.apply(Hit::Choice(Item::Volume, 3));
        assert_eq!(m.cfg.volume, 1.0);
        assert_eq!(m.apply(Hit::Choice(Item::Corner, 2)), Some(Change::Config("corner", Value::from("bottom-left"))));
        assert_eq!(m.cfg.corner, Corner::BottomLeft);
        assert_eq!(m.selected(Item::Layout), Some(0));
        assert_eq!(m.apply(Hit::Choice(Item::Layout, 1)), Some(Change::Config("layout", Value::from("vertical"))));
        assert_eq!(m.selected(Item::Layout), Some(1));
        assert_eq!(m.apply(Hit::Toggle(Item::Large)), Some(Change::Config("large", Value::Bool(true))));
        assert!(m.on(Item::Large));
        m.apply(Hit::Choice(Item::Linger, 2));
        assert_eq!(m.cfg.auto_hide_linger_secs, 60);
        assert_eq!(m.apply(Hit::Choice(Item::Opacity, 9)), None);
        // An off list value highlights nothing.
        m.cfg.opacity = 0.42;
        assert_eq!(m.selected(Item::Opacity), None);
    }

    #[test]
    fn broken_config_refuses_config_changes() {
        let mut m = model();
        m.error = Some("expected value".into());
        assert_eq!(m.apply(Hit::Toggle(Item::SoundDone)), None);
        assert!(!m.cfg.sound_done);
        // Runtime choices live in their own files and still work.
        assert_eq!(m.apply(Hit::Toggle(Item::Mute)), Some(Change::Mute(true)));
    }

    #[test]
    fn hit_finds_rows_and_segments() {
        let fonts = Fonts::load();
        let h = height();
        let rows = lines();
        let (top, _) = rows.iter().find(|(_, l)| matches!(l, Line::Row(Item::SoundDone))).unwrap();
        assert_eq!(hit(&fonts, 40.0, top + 10.0, h), Some(Hit::Toggle(Item::SoundDone)));
        let (top, _) = rows.iter().find(|(_, l)| matches!(l, Line::Row(Item::Corner))).unwrap();
        let segs = segments(&fonts, Item::Corner);
        let (sx, sw) = segs[3];
        assert_eq!(hit(&fonts, sx + sw / 2.0, top + ROW_H / 2.0, h), Some(Hit::Choice(Item::Corner, 3)));
        // The label part of a choice row does nothing.
        assert_eq!(hit(&fonts, 40.0, top + ROW_H / 2.0, h), None);
        let (lx, ly, _, _) = link_box(&fonts, h);
        assert_eq!(hit(&fonts, lx + 5.0, ly + 9.0, h), Some(Hit::OpenConfig));
    }
}
