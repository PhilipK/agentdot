//! Software drawing: tiny-skia shapes plus ttf-parser text, in logical units scaled to the buffer.

use ab_glyph_rasterizer::{Point, Rasterizer, point};
use std::cell::RefCell;
use std::collections::HashMap;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Stroke, Transform};
use ttf_parser::GlyphId;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba(pub u8, pub u8, pub u8, pub f32);

impl Rgba {
    pub const fn hex(v: u32) -> Rgba {
        Rgba((v >> 16) as u8, (v >> 8) as u8, v as u8, 1.0)
    }
    pub fn a(self, alpha: f32) -> Rgba {
        Rgba(self.0, self.1, self.2, (self.3 * alpha).clamp(0.0, 1.0))
    }
    pub(crate) fn color(self) -> Color {
        Color::from_rgba8(self.0, self.1, self.2, (self.3.clamp(0.0, 1.0) * 255.0) as u8)
    }
    /// `#rgb`, `#rrggbb` or `#rrggbbaa`, the `#` optional.
    pub fn parse(s: &str) -> Option<Rgba> {
        let h = s.trim().trim_start_matches('#');
        if !h.is_ascii() {
            return None;
        }
        let byte = |i: usize| u8::from_str_radix(&h[i..i + 2], 16).ok();
        match h.len() {
            3 => {
                let v = u32::from_str_radix(h, 16).ok()?;
                let d = |n: u32| ((v >> n) & 0xf) as u8 * 17;
                Some(Rgba(d(8), d(4), d(0), 1.0))
            }
            6 => Some(Rgba(byte(0)?, byte(2)?, byte(4)?, 1.0)),
            8 => Some(Rgba(byte(0)?, byte(2)?, byte(4)?, byte(6)? as f32 / 255.0)),
            _ => None,
        }
    }
}

impl<'de> serde::Deserialize<'de> for Rgba {
    fn deserialize<D: serde::Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        let s = String::deserialize(d)?;
        Rgba::parse(&s).ok_or_else(|| serde::de::Error::custom(format!("bad color {s:?}, want #rrggbb")))
    }
}

/// Colors the overlay draws with, by role. Defaults are Catppuccin Mocha.
#[derive(Clone, Copy, Debug, serde::Deserialize)]
#[serde(default)]
pub struct Palette {
    /// Pill and panel background.
    pub background: Rgba,
    /// Main text, also faint borders and highlights.
    pub text: Rgba,
    /// Secondary text: session titles, current tool.
    pub subtle: Rgba,
    /// Times, idle dots, finished subagents.
    pub faint: Rgba,
    /// Working spinner and subagent satellites.
    pub working: Rgba,
    /// Finished turn; usage below 50%.
    pub done: Rgba,
    /// Usage from 50%.
    pub warning: Rgba,
    /// Usage ring and bar with `session_limit_levels` off.
    pub usage: Rgba,
    /// Permission prompt or question; usage from 80%.
    pub attention: Rgba,
    /// Failed turn, usage limit; usage from 95%.
    pub error: Rgba,
}

impl Default for Palette {
    fn default() -> Self {
        Palette {
            background: Rgba::hex(0x11111b),
            text: Rgba::hex(0xcdd6f4),
            subtle: Rgba::hex(0x9399b2),
            faint: Rgba::hex(0x7f849c),
            working: Rgba::hex(0xcba6f7),
            done: Rgba::hex(0x94e2d5),
            warning: Rgba::hex(0xbfae8a),
            usage: Rgba::hex(0x9399b2),
            attention: Rgba::hex(0xfab387),
            error: Rgba::hex(0xf38ba8),
        }
    }
}

impl Palette {
    /// Catppuccin Latte, the light counterpart of the defaults.
    pub fn latte() -> Palette {
        Palette {
            background: Rgba::hex(0xeff1f5),
            text: Rgba::hex(0x4c4f69),
            subtle: Rgba::hex(0x6c6f85),
            faint: Rgba::hex(0x7c7f93),
            working: Rgba::hex(0x8839ef),
            done: Rgba::hex(0x179299),
            warning: Rgba::hex(0x9c8352),
            usage: Rgba::hex(0x6c6f85),
            attention: Rgba::hex(0xfe640b),
            error: Rgba::hex(0xd20f39),
        }
    }

    /// For drawing straight onto a light surface (a light menu bar): roles still at their
    /// default take the Latte color, ones the user set stay as they are.
    pub fn on_light(self) -> Palette {
        let (d, l) = (Palette::default(), Palette::latte());
        let pick = |mine: Rgba, def: Rgba, light: Rgba| if mine == def { light } else { mine };
        Palette {
            background: pick(self.background, d.background, l.background),
            text: pick(self.text, d.text, l.text),
            subtle: pick(self.subtle, d.subtle, l.subtle),
            faint: pick(self.faint, d.faint, l.faint),
            working: pick(self.working, d.working, l.working),
            done: pick(self.done, d.done, l.done),
            warning: pick(self.warning, d.warning, l.warning),
            usage: pick(self.usage, d.usage, l.usage),
            attention: pick(self.attention, d.attention, l.attention),
            error: pick(self.error, d.error, l.error),
        }
    }
}

pub struct Fonts {
    regular: Face,
    bold: Face,
    cache: HashMap<(bool, char, u32), Glyph>,
}

/// A font, read glyph by glyph: expanding all of them takes ten times the file's size in memory.
struct Face {
    bytes: Vec<u8>,
    index: u32,
    per_em: f32,
    /// Glyph of each character asked for so far, with its advance in font units.
    known: RefCell<HashMap<char, (GlyphId, u16)>>,
}

/// A character drawn at some size: coverage from its top left corner.
struct Glyph {
    /// Left and bottom edge from the origin on the baseline, in whole px.
    xmin: i32,
    ymin: i32,
    width: usize,
    height: usize,
    advance: f32,
    coverage: Vec<u8>,
}

impl Face {
    fn new(bytes: Vec<u8>, index: u32) -> Option<Face> {
        let per_em = ttf_parser::Face::parse(&bytes, index).ok()?.units_per_em() as f32;
        Some(Face { bytes, index, per_em, known: RefCell::default() })
    }

    fn parse(&self) -> Option<ttf_parser::Face<'_>> {
        ttf_parser::Face::parse(&self.bytes, self.index).ok()
    }

    /// The glyph of a character, 0 when the font has none, and its advance in font units.
    fn lookup(&self, c: char) -> (GlyphId, u16) {
        if let Some(&known) = self.known.borrow().get(&c) {
            return known;
        }
        let found = self.parse().map_or((GlyphId(0), 0), |face| {
            let g = unicode_glyph(&face, c);
            (g, face.glyph_hor_advance(g).unwrap_or(0))
        });
        self.known.borrow_mut().insert(c, found);
        found
    }

    fn advance(&self, c: char, size: f32) -> f32 {
        self.lookup(c).1 as f32 * size / self.per_em
    }

    fn rasterize(&self, c: char, px: f32) -> Glyph {
        let (id, advance) = self.lookup(c);
        let scale = px / self.per_em;
        let mut outline = Outline { scale, ..Outline::default() };
        if let Some(face) = self.parse() {
            face.outline_glyph(id, &mut outline);
        }
        outline.glyph(advance as f32 * scale)
    }
}

/// The glyph of a character in the Unicode character maps only. The legacy Mac Roman map, in fonts
/// that have one, like Helvetica on macOS, has other letters at U+0080 to U+00FF: a sum sign for a
/// middle dot. A font without a Unicode map gets looked up in whatever it has.
fn unicode_glyph(face: &ttf_parser::Face, c: char) -> GlyphId {
    let Some(cmap) = face.tables().cmap else { return GlyphId(0) };
    let unicode = cmap.subtables.into_iter().any(|t| t.is_unicode());
    cmap.subtables
        .into_iter()
        .filter(|t| t.is_unicode() || !unicode)
        .filter_map(|t| t.glyph_index(c as u32))
        .find(|g| g.0 != 0)
        .unwrap_or(GlyphId(0))
}

/// A glyph's outline in px, y up, and the box around its points.
#[derive(Default)]
struct Outline {
    scale: f32,
    curves: Vec<(Vec<Point>, Point)>,
    start: Point,
    last: Point,
    bounds: Option<(Point, Point)>,
}

impl Outline {
    fn at(&mut self, x: f32, y: f32) -> Point {
        let p = point(x * self.scale, y * self.scale);
        let (a, b) = self.bounds.unwrap_or((p, p));
        self.bounds = Some((point(a.x.min(p.x), a.y.min(p.y)), point(b.x.max(p.x), b.y.max(p.y))));
        p
    }

    /// A curve from where the last one ended, by way of `via`.
    fn curve(&mut self, via: Vec<Point>, to: Point) {
        let mut points = vec![self.last];
        points.extend(via);
        self.curves.push((points, to));
        self.last = to;
    }

    fn glyph(&self, advance: f32) -> Glyph {
        let Some((a, b)) = self.bounds else {
            return Glyph { xmin: 0, ymin: 0, width: 0, height: 0, advance, coverage: Vec::new() };
        };
        let (left, top) = (a.x.floor(), b.y.ceil());
        let (width, height) = ((b.x.ceil() - left) as usize, (top - a.y.floor()) as usize);
        let mut raster = Rasterizer::new(width, height);
        let put = |p: &Point| point(p.x - left, top - p.y);
        for (from, to) in &self.curves {
            match &from[..] {
                [p] => raster.draw_line(put(p), put(to)),
                [p, q] => raster.draw_quad(put(p), put(q), put(to)),
                [p, q, r] => raster.draw_cubic(put(p), put(q), put(r), put(to)),
                _ => {}
            }
        }
        let mut coverage = vec![0; width * height];
        raster.for_each_pixel(|i, v| coverage[i] = (v * 255.0).round().min(255.0) as u8);
        Glyph { xmin: left as i32, ymin: a.y.floor() as i32, width, height, advance, coverage }
    }
}

impl ttf_parser::OutlineBuilder for Outline {
    fn move_to(&mut self, x: f32, y: f32) {
        self.start = self.at(x, y);
        self.last = self.start;
    }
    fn line_to(&mut self, x: f32, y: f32) {
        let to = self.at(x, y);
        self.curve(Vec::new(), to);
    }
    fn quad_to(&mut self, x1: f32, y1: f32, x: f32, y: f32) {
        let (via, to) = (self.at(x1, y1), self.at(x, y));
        self.curve(vec![via], to);
    }
    fn curve_to(&mut self, x1: f32, y1: f32, x2: f32, y2: f32, x: f32, y: f32) {
        let (via, to) = (vec![self.at(x1, y1), self.at(x2, y2)], self.at(x, y));
        self.curve(via, to);
    }
    fn close(&mut self) {
        self.curve(Vec::new(), self.start);
    }
}

/// (path, index in a font collection)
type FontFile = (&'static str, u32);

fn load_font(candidates: &[FontFile], bold: bool) -> Face {
    find_font(candidates, || system_font(bold))
        .unwrap_or_else(|| panic!("agentimals: no usable font found in {candidates:?}"))
}

/// The font fontconfig has for plain text.
#[cfg(target_os = "linux")]
fn system_font(bold: bool) -> Option<(String, u32)> {
    let pattern = if bold { "sans:bold" } else { "sans" };
    let out = std::process::Command::new("fc-match").args(["-f", "%{file}\n%{index}\n", pattern]).output().ok()?;
    parse_match(&String::from_utf8_lossy(&out.stdout))
}

#[cfg(not(target_os = "linux"))]
fn system_font(_bold: bool) -> Option<(String, u32)> {
    None
}

/// The first of `candidates` there is, else the `system`'s.
fn find_font(candidates: &[FontFile], system: impl FnOnce() -> Option<(String, u32)>) -> Option<Face> {
    let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
    for &(path, index) in candidates {
        let path = path.replace("%WINDIR%", &windir);
        if let Some(face) = std::fs::read(&path).ok().and_then(|bytes| Face::new(bytes, index)) {
            return Some(face);
        }
    }
    let (path, index) = system()?;
    Face::new(std::fs::read(path).ok()?, index)
}

/// `fc-match` output: the file, and its index in a collection with the named instance above it.
#[cfg(any(target_os = "linux", test))]
fn parse_match(out: &str) -> Option<(String, u32)> {
    let mut lines = out.lines();
    let path = lines.next().filter(|p| !p.is_empty())?;
    let index: u32 = lines.next().and_then(|i| i.parse().ok()).unwrap_or(0);
    Some((path.to_string(), index & 0xffff))
}

#[cfg(target_os = "linux")]
const REGULAR: &[FontFile] = &[
    ("/usr/share/fonts/noto/NotoSans-Regular.ttf", 0),
    ("/usr/share/fonts/TTF/DejaVuSans.ttf", 0),
    ("/usr/share/fonts/liberation/LiberationSans-Regular.ttf", 0),
    ("/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf", 0),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf", 0),
];
#[cfg(target_os = "linux")]
const BOLD: &[FontFile] = &[
    ("/usr/share/fonts/noto/NotoSans-SemiBold.ttf", 0),
    ("/usr/share/fonts/noto/NotoSans-Bold.ttf", 0),
    ("/usr/share/fonts/TTF/DejaVuSans-Bold.ttf", 0),
    ("/usr/share/fonts/liberation/LiberationSans-Bold.ttf", 0),
    ("/usr/share/fonts/truetype/noto/NotoSans-Bold.ttf", 0),
    ("/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf", 0),
];

#[cfg(target_os = "macos")]
const REGULAR: &[FontFile] = &[
    ("/System/Library/Fonts/Helvetica.ttc", 0),
    ("/System/Library/Fonts/Supplemental/Arial.ttf", 0),
    ("/Library/Fonts/Arial Unicode.ttf", 0),
];
#[cfg(target_os = "macos")]
const BOLD: &[FontFile] = &[
    ("/System/Library/Fonts/Helvetica.ttc", 1),
    ("/System/Library/Fonts/Supplemental/Arial Bold.ttf", 0),
    ("/Library/Fonts/Arial Unicode.ttf", 0),
];

#[cfg(windows)]
const REGULAR: &[FontFile] = &[(r"%WINDIR%\Fonts\segoeui.ttf", 0), (r"%WINDIR%\Fonts\arial.ttf", 0)];
#[cfg(windows)]
const BOLD: &[FontFile] =
    &[(r"%WINDIR%\Fonts\seguisb.ttf", 0), (r"%WINDIR%\Fonts\segoeuib.ttf", 0), (r"%WINDIR%\Fonts\arialbd.ttf", 0)];

impl Fonts {
    pub fn load() -> Fonts {
        Fonts { regular: load_font(REGULAR, false), bold: load_font(BOLD, true), cache: HashMap::new() }
    }

    fn font(&self, bold: bool) -> &Face {
        if bold { &self.bold } else { &self.regular }
    }

    /// Width in logical px.
    pub fn measure(&self, text: &str, size: f32, bold: bool) -> f32 {
        let f = self.font(bold);
        text.chars().map(|c| f.advance(c, size)).sum()
    }

    /// Cut `text` with an ellipsis so it fits in `max` logical px.
    pub fn fit(&self, text: &str, size: f32, bold: bool, max: f32) -> String {
        if self.measure(text, size, bold) <= max {
            return text.to_string();
        }
        let ell = self.measure("…", size, bold);
        let f = self.font(bold);
        let mut w = 0.0;
        let mut out = String::new();
        for c in text.chars() {
            let adv = f.advance(c, size);
            if w + adv + ell > max {
                break;
            }
            w += adv;
            out.push(c);
        }
        format!("{}…", out.trim_end())
    }
}

impl Fonts {
    /// Break `text` into at most `lines` lines of `max` logical px, the last one cut with an
    /// ellipsis. Words longer than a line are broken.
    pub fn wrap(&self, text: &str, size: f32, bold: bool, max: f32, lines: usize) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut rest = text.trim();
        while !rest.is_empty() {
            if out.len() + 1 >= lines || self.measure(rest, size, bold) <= max {
                out.push(self.fit(rest, size, bold, max));
                break;
            }
            let (mut w, mut end, mut space) = (0.0, 0, None);
            for (i, c) in rest.char_indices() {
                w += self.font(bold).advance(c, size);
                if w > max && i > 0 {
                    break;
                }
                if c == ' ' {
                    space = Some(i);
                }
                end = i + c.len_utf8();
            }
            // A space that starts the next line breaks it just as well.
            let cut = if rest[end..].starts_with(' ') { end } else { space.unwrap_or(end) };
            out.push(rest[..cut].trim_end().to_string());
            rest = rest[cut..].trim_start();
        }
        out
    }
}

pub struct Painter<'a> {
    pub pix: &'a mut Pixmap,
    pub scale: f32,
    pub fonts: &'a mut Fonts,
    pub pal: Palette,
}

/// A rectangle with corners rounded to `r`.
pub fn rrect_path(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<tiny_skia::Path> {
    let r = r.min(w / 2.0).min(h / 2.0);
    let k = 0.5523 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}

fn paint(c: Rgba) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(c.color());
    p.anti_alias = true;
    p
}

impl Painter<'_> {
    fn tf(&self) -> Transform {
        Transform::from_scale(self.scale, self.scale)
    }

    pub fn clear(&mut self) {
        self.pix.fill(Color::TRANSPARENT);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn rrect(&mut self, x: f32, y: f32, w: f32, h: f32, r: f32, fill: Option<Rgba>, stroke: Option<(Rgba, f32)>) {
        let Some(path) = rrect_path(x, y, w, h, r) else { return };
        let tf = self.tf();
        if let Some(c) = fill {
            self.pix.fill_path(&path, &paint(c), FillRule::Winding, tf, None);
        }
        if let Some((c, wdt)) = stroke {
            let st = Stroke { width: wdt, ..Stroke::default() };
            self.pix.stroke_path(&path, &paint(c), &st, tf, None);
        }
    }

    pub fn circle(&mut self, cx: f32, cy: f32, r: f32, fill: Rgba) {
        if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
            let tf = self.tf();
            self.pix.fill_path(&path, &paint(fill), FillRule::Winding, tf, None);
        }
    }

    pub fn ring(&mut self, cx: f32, cy: f32, r: f32, width: f32, c: Rgba) {
        if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
            let st = Stroke { width, ..Stroke::default() };
            let tf = self.tf();
            self.pix.stroke_path(&path, &paint(c), &st, tf, None);
        }
    }

    pub fn fill_shape(&mut self, path: &tiny_skia::Path, c: Rgba) {
        let tf = self.tf();
        self.pix.fill_path(path, &paint(c), FillRule::Winding, tf, None);
    }

    /// Fill `path` with a color going from `from` to `to` left to right, between `x.0` and `x.1`.
    pub fn fade_shape(&mut self, path: &tiny_skia::Path, x: (f32, f32), from: Rgba, to: Rgba) {
        let stops =
            vec![tiny_skia::GradientStop::new(0.0, from.color()), tiny_skia::GradientStop::new(1.0, to.color())];
        let (a, b) = (tiny_skia::Point::from_xy(x.0, 0.0), tiny_skia::Point::from_xy(x.1, 0.0));
        let Some(shader) =
            tiny_skia::LinearGradient::new(a, b, stops, tiny_skia::SpreadMode::Pad, Transform::identity())
        else {
            return;
        };
        let paint = Paint { shader, anti_alias: true, ..Paint::default() };
        let tf = self.tf();
        self.pix.fill_path(path, &paint, FillRule::Winding, tf, None);
    }

    pub fn stroke_shape(&mut self, path: &tiny_skia::Path, width: f32, c: Rgba) {
        let st = Stroke { width, line_join: tiny_skia::LineJoin::Round, ..Stroke::default() };
        let tf = self.tf();
        self.pix.stroke_path(path, &paint(c), &st, tf, None);
    }

    /// Stroke `on` long pieces of `path` with `off` gaps, the pattern shifted by `offset`.
    #[allow(clippy::too_many_arguments)]
    pub fn stroke_dash(&mut self, path: &tiny_skia::Path, width: f32, on: f32, off: f32, offset: f32, c: Rgba) {
        let st = Stroke {
            width,
            line_cap: tiny_skia::LineCap::Round,
            line_join: tiny_skia::LineJoin::Round,
            dash: tiny_skia::StrokeDash::new(vec![on, off], offset),
            ..Stroke::default()
        };
        let tf = self.tf();
        self.pix.stroke_path(path, &paint(c), &st, tf, None);
    }

    /// Arc from angle `a0` spanning `sweep` radians, drawn as a polyline.
    #[allow(clippy::too_many_arguments)]
    pub fn arc(&mut self, cx: f32, cy: f32, r: f32, a0: f32, sweep: f32, width: f32, c: Rgba) {
        let steps = 24;
        let mut pb = PathBuilder::new();
        for i in 0..=steps {
            let a = a0 + sweep * i as f32 / steps as f32;
            let (x, y) = (cx + r * a.cos(), cy + r * a.sin());
            if i == 0 { pb.move_to(x, y) } else { pb.line_to(x, y) }
        }
        let Some(path) = pb.finish() else { return };
        let st = Stroke { width, line_cap: tiny_skia::LineCap::Round, ..Stroke::default() };
        let tf = self.tf();
        self.pix.stroke_path(&path, &paint(c), &st, tf, None);
    }

    /// Stroke the first `frac` of a stadium outline (rounded rect with fully round ends), lying or
    /// standing, clockwise from the top center: a progress ring around a pill.
    #[allow(clippy::too_many_arguments)]
    pub fn stadium_progress(&mut self, x: f32, y: f32, w: f32, h: f32, frac: f32, width: f32, c: Rgba) {
        use std::f32::consts::{FRAC_PI_2, PI};
        let r = w.min(h) / 2.0;
        let (across, down) = (w - 2.0 * r, h - 2.0 * r);
        let quarter = FRAC_PI_2 * r;
        let total = 2.0 * (across + down) + 2.0 * PI * r;
        let len = total * frac.clamp(0.0, 1.0);
        if len <= 0.0 {
            return;
        }
        let (x1, y1) = (x + w, y + h);
        // Straights as (start, direction, length), corners as (center, start angle).
        let half = across / 2.0;
        let sides = [
            ((x + w / 2.0, y), (1.0, 0.0), half, (x1 - r, y + r), -FRAC_PI_2),
            ((x1, y + r), (0.0, 1.0), down, (x1 - r, y1 - r), 0.0),
            ((x1 - r, y1), (-1.0, 0.0), across, (x + r, y1 - r), FRAC_PI_2),
            ((x, y1 - r), (0.0, -1.0), down, (x + r, y + r), PI),
        ];
        let point = |mut d: f32| -> (f32, f32) {
            for ((sx, sy), (dx, dy), straight, (cx, cy), a0) in sides {
                if d <= straight {
                    return (sx + dx * d, sy + dy * d);
                }
                d -= straight;
                if d <= quarter {
                    let a = a0 + d / r;
                    return (cx + r * a.cos(), cy + r * a.sin());
                }
                d -= quarter;
            }
            (x + r + d.min(half), y)
        };
        let steps = (len.ceil() as usize).max(2);
        let mut pb = PathBuilder::new();
        for i in 0..=steps {
            let (px, py) = point(len * i as f32 / steps as f32);
            if i == 0 { pb.move_to(px, py) } else { pb.line_to(px, py) }
        }
        let Some(path) = pb.finish() else { return };
        let st = Stroke { width, line_cap: tiny_skia::LineCap::Round, ..Stroke::default() };
        let tf = self.tf();
        self.pix.stroke_path(&path, &paint(c), &st, tf, None);
    }

    /// Draw text with its baseline at logical `y`. Returns the advance in logical px.
    pub fn text(&mut self, text: &str, x: f32, y: f32, size: f32, bold: bool, c: Rgba) -> f32 {
        self.glyphs(text, x, y, size, bold, c, false)
    }

    /// Draw text turned a quarter clockwise, reading down from logical `y` with its baseline at
    /// `x` and its tops to the right. Returns the advance in logical px.
    pub fn text_down(&mut self, text: &str, x: f32, y: f32, size: f32, bold: bool, c: Rgba) -> f32 {
        self.glyphs(text, x, y, size, bold, c, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn glyphs(&mut self, text: &str, x: f32, y: f32, size: f32, bold: bool, c: Rgba, down: bool) -> f32 {
        let s = self.scale;
        let px = size * s;
        let key_px = (px * 4.0).round() as u32;
        // Along the line, and where its baseline is across it.
        let start = if down { y } else { x };
        let mut pen = start * s;
        let base = if down { x } else { y } * s;
        let (pw, ph) = (self.pix.width() as i32, self.pix.height() as i32);
        let alpha = c.3.clamp(0.0, 1.0);
        for ch in text.chars() {
            let fonts = &mut *self.fonts;
            let face = if bold { &fonts.bold } else { &fonts.regular };
            let m = fonts.cache.entry((bold, ch, key_px)).or_insert_with(|| face.rasterize(ch, px));
            let gx = (pen + m.xmin as f32).round() as i32;
            let top = m.height as f32 + m.ymin as f32;
            let gy = (if down { base + top } else { base - top }).round() as i32;
            let data = self.pix.data_mut();
            for row in 0..m.height as i32 {
                for col in 0..m.width as i32 {
                    let (xx, yy) = if down { (gy - row - 1, gx + col) } else { (gx + col, gy + row) };
                    if xx < 0 || xx >= pw || yy < 0 || yy >= ph {
                        continue;
                    }
                    let cov = m.coverage[(row * m.width as i32 + col) as usize] as f32 / 255.0 * alpha;
                    if cov <= 0.0 {
                        continue;
                    }
                    let i = ((yy * pw + xx) * 4) as usize;
                    let src = [c.0 as f32 * cov, c.1 as f32 * cov, c.2 as f32 * cov, 255.0 * cov];
                    for k in 0..4 {
                        data[i + k] = (src[k] + data[i + k] as f32 * (1.0 - cov)).round().min(255.0) as u8;
                    }
                }
            }
            pen += m.advance;
        }
        pen / s - start
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_hex_colors() {
        assert_eq!(Rgba::parse("#ff8000"), Some(Rgba(255, 128, 0, 1.0)));
        assert_eq!(Rgba::parse("ff8000"), Some(Rgba(255, 128, 0, 1.0)));
        assert_eq!(Rgba::parse("#f80"), Some(Rgba(255, 136, 0, 1.0)));
        assert_eq!(Rgba::parse("#00000080"), Some(Rgba(0, 0, 0, 128.0 / 255.0)));
        assert_eq!(Rgba::parse("#ggg"), None);
        assert_eq!(Rgba::parse("#12345"), None);
        assert_eq!(Rgba::parse("#ü1234"), None);
    }

    /// Bounds (left, top, right, bottom) of what `draw` paints on a `w` x `h` canvas.
    fn painted(w: u32, h: u32, draw: impl FnOnce(&mut Painter)) -> (u32, u32, u32, u32) {
        let mut pix = Pixmap::new(w, h).unwrap();
        let mut fonts = Fonts::load();
        draw(&mut Painter { pix: &mut pix, scale: 1.0, fonts: &mut fonts, pal: Palette::default() });
        let on = (0..w * h).filter(|&i| pix.data()[(i * 4 + 3) as usize] > 0).map(|i| (i % w, i / w));
        on.fold((w, h, 0, 0), |b, (x, y)| (b.0.min(x), b.1.min(y), b.2.max(x), b.3.max(y)))
    }

    #[test]
    fn text_down_is_text_turned_a_quarter() {
        let c = Palette::default().text;
        let (l, t, r, b) = painted(60, 20, |p| {
            p.text("agent", 5.0, 14.0, 12.0, true, c);
        });
        // Along stays along, above the baseline (14) becomes right of it (6).
        let turned = painted(20, 60, |p| {
            p.text_down("agent", 6.0, 5.0, 12.0, true, c);
        });
        assert_eq!(turned, (19 - b, l, 19 - t, r));
    }

    #[test]
    fn usage_ring_goes_around_a_standing_pill() {
        let c = Palette::default().done;
        let ring = |frac| painted(34, 90, |p| p.stadium_progress(1.0, 1.0, 32.0, 88.0, frac, 1.5, c));
        assert_eq!(ring(1.0), (0, 0, 33, 89));
        // Half a lap: down the right side to the bottom center.
        let (l, t, r, b) = ring(0.5);
        assert!((15..=17).contains(&l) && t == 0 && r == 33 && b == 89, "{:?}", (l, t, r, b));
    }

    #[test]
    fn characters_are_looked_up_in_the_unicode_map_only() {
        // Three glyphs cut from DejaVu Sans, with a Unicode map plus a Mac Roman one where byte
        // 0xB7 is the sum sign, as in Helvetica.
        let face = Face::new(include_bytes!("testdata/mac-roman.ttf").to_vec(), 0).unwrap();
        let glyph = |c| face.lookup(c).0.0;
        assert_ne!(glyph('·'), glyph('∑'));
        assert_ne!(glyph('·'), 0);
        assert_ne!(glyph('a'), 0);
        // Not in the font at all.
        assert_eq!(glyph('á'), 0);
    }

    #[test]
    fn fonts_elsewhere_are_found() {
        let file = concat!(env!("CARGO_MANIFEST_DIR"), "/src/testdata/mac-roman.ttf");
        let face = |system: Option<(String, u32)>| find_font(&[("/nowhere/at-all.ttf", 0)], || system);
        assert!(face(Some((file.to_string(), 0))).is_some());
        assert!(face(None).is_none() && face(Some(("/nowhere/either.ttf".into(), 0))).is_none());
        assert_eq!(parse_match("/f/Noto Sans[wght].ttf\n262146\n"), Some(("/f/Noto Sans[wght].ttf".into(), 2)));
        assert_eq!(parse_match("\n"), None);
    }

    #[test]
    fn wraps_at_words_and_cuts_the_last_line() {
        let f = Fonts::load();
        let wrap = |text: &str, max, lines| f.wrap(text, 12.0, false, max, lines);
        let text = "Run database migration: npm run migrate on staging";
        let lines = wrap(text, 120.0, 9);
        assert!(lines.len() > 1 && lines.iter().all(|l| f.measure(l, 12.0, false) <= 120.0), "{lines:?}");
        assert_eq!(lines.join(" "), text);
        let cut = wrap(text, 120.0, 2);
        assert!(cut.len() == 2 && cut[1].ends_with('…'));
        assert_eq!(wrap("short", 120.0, 3), ["short"]);
        // One long word is broken rather than lost.
        assert_eq!(wrap(&"x".repeat(60), 100.0, 20).concat(), "x".repeat(60));
        assert!(wrap("", 100.0, 3).is_empty());
    }

    #[test]
    fn partial_palette_keeps_defaults() {
        let pal: Palette = serde_json::from_str(r##"{"working": "#89b4fa"}"##).unwrap();
        assert_eq!(pal.working, Rgba::hex(0x89b4fa));
        assert_eq!(pal.done, Palette::default().done);
        assert!(serde_json::from_str::<Palette>(r#"{"done": "green"}"#).is_err());
    }
}
