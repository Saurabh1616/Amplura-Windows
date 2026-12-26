//! Drawing with Direct2D, and the few controls the panel is made of. A frame is drawn only when
//! something changed. While drawing, each control notes where it is and what it does (`Hit`), so
//! there's no tree of views to keep in memory.

use super::app::{Act, Slide};
use std::collections::HashMap;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::DirectWrite::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows_numerics::{Matrix3x2, Vector2};

pub type Color = D2D1_COLOR_F;
pub const fn rgba(hex: u32, a: f32) -> Color {
    Color { r: ((hex >> 16) & 255) as f32 / 255.0, g: ((hex >> 8) & 255) as f32 / 255.0, b: (hex & 255) as f32 / 255.0, a }
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}
pub fn rect(x: f32, y: f32, w: f32, h: f32) -> Rect {
    Rect { x, y, w, h }
}
impl Rect {
    pub fn has(&self, p: (f32, f32)) -> bool {
        p.0 >= self.x && p.0 < self.x + self.w && p.1 >= self.y && p.1 < self.y + self.h
    }
    fn d2d(&self) -> D2D_RECT_F {
        D2D_RECT_F { left: self.x, top: self.y, right: self.x + self.w, bottom: self.y + self.h }
    }
    fn mid(&self) -> f32 {
        self.y + self.h / 2.0
    }
}

/// The user's accent colour, made lighter where it would be hard to see on the dark background.
fn bright(hex: u32, dark: bool) -> Color {
    let mut c = rgba(hex, 1.0);
    let light = 0.3 * c.r + 0.59 * c.g + 0.11 * c.b;
    if dark && light < 0.42 {
        let k = (0.42 - light) / (1.0 - light);
        (c.r, c.g, c.b) = (c.r + (1.0 - c.r) * k, c.g + (1.0 - c.g) * k, c.b + (1.0 - c.b) * k);
    }
    c
}

pub struct Theme {
    pub dark: bool,
    pub back: Color,
    pub text: Color,
    pub dim: Color,
    pub faint: Color,
    pub fill: Color,
    pub hover: Color,
    pub line: Color,
    pub accent: Color,
    pub knob: Color,
    pub warm: Color,
    pub card: Color,
}
impl Theme {
    /// `glass`: Windows blurs what's behind, so the background lets some of it through.
    pub fn new(dark: bool, accent: u32, glass: bool) -> Self {
        let ink = if dark { 0xFFFFFF } else { 0x101018 };
        Self {
            dark,
            back: if dark { rgba(0x1E1C2E, if glass { 0.55 } else { 1.0 }) } else { rgba(0xF4F4F9, if glass { 0.6 } else { 1.0 }) },
            text: rgba(ink, 0.95),
            dim: rgba(ink, 0.62),
            faint: rgba(ink, 0.34),
            fill: rgba(ink, 0.075),
            hover: rgba(ink, 0.14),
            line: rgba(ink, 0.11),
            accent: bright(accent, dark),
            knob: rgba(0xFFFFFF, 1.0),
            warm: rgba(if dark { 0xFFA83A } else { 0xC25A00 }, 1.0),
            card: rgba(ink, 0.045),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub enum Font {
    Text,
    Small,
    Head,
    Title,
}
#[derive(Clone, Copy, PartialEq)]
pub enum Align {
    Left,
    Mid,
    Right,
}

pub struct Gfx {
    factory: ID2D1Factory,
    write: IDWriteFactory,
    fonts: HashMap<Font, IDWriteTextFormat>,
    stroke: ID2D1StrokeStyle,
}

impl Gfx {
    pub fn new() -> Result<Self> {
        unsafe {
            let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
            let mut set = None;
            write.GetSystemFontCollection(&mut set, false)?;
            let set = set.ok_or(E_FAIL)?;
            // Windows 11's own font, Windows 10's, or whatever there is.
            let family = [w!("Segoe UI Variable Text"), w!("Segoe UI"), w!("Inter"), w!("Open Sans")]
                .into_iter()
                .find(|f| {
                    let (mut i, mut found) = (0, BOOL(0));
                    set.FindFamilyName(*f, &mut i, &mut found).is_ok() && found.as_bool()
                })
                .unwrap_or(w!("Tahoma"));
            let mut fonts = HashMap::new();
            for (font, size, weight) in [
                (Font::Text, 13.0, DWRITE_FONT_WEIGHT_MEDIUM),
                (Font::Small, 11.5, DWRITE_FONT_WEIGHT_NORMAL),
                (Font::Head, 13.5, DWRITE_FONT_WEIGHT_SEMI_BOLD),
                (Font::Title, 15.0, DWRITE_FONT_WEIGHT_SEMI_BOLD),
            ] {
                let f = write.CreateTextFormat(family, None, weight, DWRITE_FONT_STYLE_NORMAL, DWRITE_FONT_STRETCH_NORMAL, size, w!("en-us"))?;
                f.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
                f.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER)?;
                let dots = write.CreateEllipsisTrimmingSign(&f)?;
                f.SetTrimming(&DWRITE_TRIMMING { granularity: DWRITE_TRIMMING_GRANULARITY_CHARACTER, delimiter: 0, delimiterCount: 0 }, &dots)?;
                fonts.insert(font, f);
            }
            let round = D2D1_STROKE_STYLE_PROPERTIES {
                startCap: D2D1_CAP_STYLE_ROUND, endCap: D2D1_CAP_STYLE_ROUND, dashCap: D2D1_CAP_STYLE_ROUND, lineJoin: D2D1_LINE_JOIN_ROUND, miterLimit: 10.0,
                ..Default::default()
            };
            let stroke = factory.CreateStrokeStyle(&round, None)?;
            Ok(Self { factory, write, fonts, stroke })
        }
    }

    pub fn width(&self, text: &str, font: Font) -> f32 {
        let t: Vec<u16> = text.encode_utf16().collect();
        unsafe {
            let mut m = DWRITE_TEXT_METRICS::default();
            self.write
                .CreateTextLayout(&t, &self.fonts[&font], 2000.0, 50.0)
                .and_then(|l| l.GetMetrics(&mut m))
                .map_or(0.0, |_| m.widthIncludingTrailingWhitespace)
        }
    }
}

/// A window's drawing surface. Let go of when the window closes, which gives its memory back.
pub struct Surface {
    target: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    icons: HashMap<&'static str, ID2D1PathGeometry>,
    pictures: HashMap<String, Option<ID2D1Bitmap>>,
}

impl Surface {
    pub fn new(g: &Gfx, window: HWND, size: (u32, u32), dpi: f32) -> Result<Self> {
        unsafe {
            let p = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                dpiX: dpi,
                dpiY: dpi,
                ..Default::default()
            };
            let w = D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: window,
                pixelSize: D2D_SIZE_U { width: size.0.max(1), height: size.1.max(1) },
                presentOptions: D2D1_PRESENT_OPTIONS_NONE,
            };
            let target = g.factory.CreateHwndRenderTarget(&p, &w)?;
            target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let brush = target.CreateSolidColorBrush(&rgba(0, 1.0), None)?;
            Ok(Self { target, brush, icons: HashMap::new(), pictures: HashMap::new() })
        }
    }
    pub fn resize(&self, size: (u32, u32), dpi: f32) {
        unsafe {
            self.target.Resize(&D2D_SIZE_U { width: size.0.max(1), height: size.1.max(1) }).ok();
            self.target.SetDpi(dpi, dpi);
        }
    }
    pub fn begin(&self, back: Color) {
        unsafe {
            self.target.BeginDraw();
            // D2D wants the colour itself here, not multiplied by its opacity.
            self.target.Clear(Some(&back));
        }
    }
    /// False when the graphics card was reset, so the surface has to be made again.
    pub fn end(&self) -> bool {
        unsafe { self.target.EndDraw(None, None).is_ok() }
    }
}

#[derive(Clone, Debug)]
pub struct Hit {
    pub area: Rect,
    /// Where a slider's track runs.
    pub track: Rect,
    pub act: Option<Act>,
    pub slide: Option<Slide>,
    pub value: f32,
    pub tip: String,
    /// What a double click does.
    pub double: Option<Act>,
}

pub struct Painter<'a> {
    pub g: &'a Gfx,
    pub s: &'a mut Surface,
    pub t: &'a Theme,
    pub hits: Vec<Hit>,
    pub mouse: (f32, f32),
    /// The control the keyboard is on.
    pub focus: Option<usize>,
    pub scroll: f32,
}

impl Painter<'_> {
    fn paint(&self, c: Color) -> &ID2D1SolidColorBrush {
        unsafe { self.s.brush.SetColor(&c) };
        &self.s.brush
    }
    fn hovered(&self, r: Rect) -> bool {
        r.has(self.mouse)
    }

    pub fn round(&self, r: Rect, radius: f32, c: Color) {
        let radius = radius.min(r.h / 2.0).min(r.w / 2.0);
        unsafe { self.s.target.FillRoundedRectangle(&D2D1_ROUNDED_RECT { rect: r.d2d(), radiusX: radius, radiusY: radius }, self.paint(c)) };
    }
    pub fn outline(&self, r: Rect, radius: f32, c: Color, width: f32) {
        let i = Rect { x: r.x + width / 2.0, y: r.y + width / 2.0, w: r.w - width, h: r.h - width };
        unsafe { self.s.target.DrawRoundedRectangle(&D2D1_ROUNDED_RECT { rect: i.d2d(), radiusX: radius, radiusY: radius }, self.paint(c), width, None) };
    }
    /// Draws a part of the panel on a card as tall as it. The first time round only finds out how tall.
    pub fn card(&mut self, w: f32, y: f32, mut part: impl FnMut(&mut Self, f32) -> f32) -> f32 {
        let hits = self.hits.len();
        unsafe { self.s.target.PushAxisAlignedClip(&D2D_RECT_F::default(), D2D1_ANTIALIAS_MODE_ALIASED) };
        let end = part(self, y + 5.0) + 5.0;
        unsafe { self.s.target.PopAxisAlignedClip() };
        self.hits.truncate(hits);
        let r = rect(6.0, y, w - 12.0, end - y);
        self.round(r, 12.0, self.t.card);
        self.outline(r, 12.0, self.t.fill, 1.0);
        part(self, y + 5.0);
        end
    }
    pub fn text(&self, s: &str, r: Rect, font: Font, c: Color, align: Align) {
        let t: Vec<u16> = s.encode_utf16().collect();
        let f = &self.g.fonts[&font];
        unsafe {
            f.SetTextAlignment(match align {
                Align::Left => DWRITE_TEXT_ALIGNMENT_LEADING,
                Align::Mid => DWRITE_TEXT_ALIGNMENT_CENTER,
                Align::Right => DWRITE_TEXT_ALIGNMENT_TRAILING,
            })
            .ok();
            self.s.target.DrawText(&t, f, &r.d2d(), self.paint(c), D2D1_DRAW_TEXT_OPTIONS_CLIP, DWRITE_MEASURING_MODE_NATURAL);
        }
    }
    /// A line with a quieter one below it, if there is one.
    pub fn label(&self, title: &str, below: &str, r: Rect, c: Color) {
        if below.is_empty() {
            self.text(title, r, Font::Text, c, Align::Left);
        } else {
            self.text(title, rect(r.x, r.mid() - 16.0, r.w, 17.0), Font::Text, c, Align::Left);
            self.text(below, rect(r.x, r.mid(), r.w, 16.0), Font::Small, self.t.dim, Align::Left);
        }
    }

    pub fn ring(&self, x: f32, y: f32, radius: f32, part: f32, c: Color, width: f32) {
        unsafe {
            let e = D2D1_ELLIPSE { point: Vector2 { X: x, Y: y }, radiusX: radius, radiusY: radius };
            self.s.target.DrawEllipse(&e, self.paint(self.t.hover), width, None);
            if part >= 0.999 {
                self.s.target.DrawEllipse(&e, self.paint(c), width, None);
            } else if part > 0.0 {
                let Ok(p) = self.g.factory.CreatePathGeometry() else { return };
                let Ok(k) = p.Open() else { return };
                let a = part * std::f32::consts::TAU;
                k.BeginFigure(Vector2 { X: x, Y: y - radius }, D2D1_FIGURE_BEGIN_HOLLOW);
                turn(&k, (x, y), radius, -std::f32::consts::FRAC_PI_2, a);
                k.EndFigure(D2D1_FIGURE_END_OPEN);
                k.Close().ok();
                self.s.target.DrawGeometry(&p, self.paint(c), width, &self.g.stroke);
            }
        }
    }

    /// A line drawing on a grid of 24 by 24.
    pub fn icon(&mut self, name: &'static str, x: f32, y: f32, size: f32, c: Color) {
        if !self.s.icons.contains_key(name) {
            let Ok(p) = icon_path(&self.g.factory, super::icons::path(name)) else { return };
            self.s.icons.insert(name, p);
        }
        let k = size / 24.0;
        unsafe {
            let mut before = Matrix3x2::default();
            self.s.target.GetTransform(&mut before);
            let m = Matrix3x2 { M11: k, M12: 0.0, M21: 0.0, M22: k, M31: x - size / 2.0 + before.M31, M32: y - size / 2.0 + before.M32 };
            self.s.target.SetTransform(&m);
            self.s.target.DrawGeometry(&self.s.icons[name], self.paint(c), 1.8, &self.g.stroke);
            self.s.target.SetTransform(&before);
        }
    }

    /// A program's own icon.
    pub fn picture(&mut self, path: &str, r: Rect, opacity: f32) -> bool {
        if path.is_empty() {
            return false;
        }
        if !self.s.pictures.contains_key(path) {
            let made = super::icons::program(path).and_then(|(size, data)| unsafe {
                let p = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT { format: DXGI_FORMAT_B8G8R8A8_UNORM, alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                self.s.target.CreateBitmap(D2D_SIZE_U { width: size, height: size }, Some(data.as_ptr() as *const _), size * 4, &p).ok()
            });
            self.s.pictures.insert(path.into(), made);
        }
        let Some(Some(b)) = self.s.pictures.get(path) else { return false };
        unsafe { self.s.target.DrawBitmap(b, Some(&r.d2d()), opacity, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, None) };
        true
    }

    /// A word about what's under the mouse.
    pub fn tip(&mut self, w: f32, bottom: f32) {
        let Some(h) = self.hits.iter().rev().find(|h| h.area.has(self.mouse)).filter(|h| !h.tip.is_empty()) else { return };
        let (tw, a) = (self.g.width(&h.tip, Font::Small) + 18.0, h.area);
        let y = if a.y + a.h + 28.0 < bottom { a.y + a.h + 4.0 } else { a.y - 26.0 };
        let r = rect((a.x + a.w / 2.0 - tw / 2.0).clamp(6.0, w - tw - 6.0), y, tw, 22.0);
        self.round(r, 6.0, if self.t.dark { rgba(0x3A384C, 1.0) } else { rgba(0xFFFFFF, 1.0) });
        self.outline(r, 6.0, self.t.line, 1.0);
        self.text(&h.tip, r, Font::Small, self.t.text, Align::Mid);
    }

    pub fn shift(&mut self, y: f32) {
        self.scroll = y;
        unsafe { self.s.target.SetTransform(&Matrix3x2 { M11: 1.0, M12: 0.0, M21: 0.0, M22: 1.0, M31: 0.0, M32: -y }) };
        self.mouse.1 += y;
    }

    // MARK: Controls

    pub fn hit(&mut self, area: Rect, act: Act, tip: &str) {
        if self.focus == Some(self.hits.len()) {
            self.outline(rect(area.x - 2.0, area.y - 2.0, area.w + 4.0, area.h + 4.0), (area.h / 2.0 + 2.0).min(16.0), self.t.text, 1.5);
        }
        self.hits.push(Hit { area, track: area, act: Some(act), slide: None, value: 0.0, tip: tip.into(), double: None });
    }

    pub fn round_button(&mut self, icon: &'static str, x: f32, y: f32, on: bool, act: Act, tip: &str) {
        let r = rect(x - 13.0, y - 13.0, 26.0, 26.0);
        self.round(r, 13.0, if on { self.t.accent } else if self.hovered(r) { self.t.hover } else { self.t.fill });
        self.icon(icon, x, y, 15.0, if on { self.t.knob } else { self.t.dim });
        self.hit(r, act, tip);
    }

    pub fn button(&mut self, title: &str, icon: Option<&'static str>, r: Rect, act: Act) {
        self.round(r, 13.0, if self.hovered(r) { self.t.hover } else { self.t.fill });
        let w = self.g.width(title, Font::Text);
        let all = w + if icon.is_some() { 21.0 } else { 0.0 };
        let mut x = r.x + ((r.w - all) / 2.0).max(10.0);
        if let Some(i) = icon {
            let c = if i == "record" { rgba(0xFF5A5F, 1.0) } else { self.t.dim };
            self.icon(i, x + 7.0, r.mid(), 15.0, c);
            x += 21.0;
        }
        self.text(title, rect(x, r.y, r.x + r.w - x - 4.0, r.h), Font::Text, self.t.text, Align::Left);
        self.hit(r, act, "");
    }

    /// A button that opens a menu.
    pub fn picker(&mut self, title: &str, icon: Option<&'static str>, r: Rect, faded: bool, act: Act) {
        self.round(r, 13.0, if self.hovered(r) { self.t.hover } else { self.t.fill });
        let mut x = r.x + 11.0;
        if let Some(i) = icon {
            self.icon(i, x + 7.0, r.mid(), 15.0, self.t.dim);
            x += 21.0;
        }
        self.text(title, rect(x, r.y, r.x + r.w - x - 24.0, r.h), Font::Text, if faded { self.t.faint } else { self.t.text }, Align::Left);
        self.icon("updown", r.x + r.w - 13.0, r.mid(), 13.0, self.t.dim);
        self.hit(r, act, "");
    }

    /// How wide a picker has to be for its text.
    pub fn picker_width(&self, title: &str) -> f32 {
        self.g.width(title, Font::Text) + 60.0
    }

    pub fn toggle(&mut self, x: f32, y: f32, on: bool, act: Act, tip: &str) {
        let r = rect(x, y - 9.0, 34.0, 18.0);
        self.round(r, 9.0, if on { self.t.accent } else { self.t.hover });
        self.round(rect(if on { x + 14.0 } else { x + 2.0 }, y - 7.0, 18.0, 14.0), 7.0, self.t.knob);
        self.hit(r, act, tip);
    }

    /// One of a few choices, side by side. An icon stands for a choice that isn't chosen.
    pub fn choices(&mut self, items: &[(&str, Option<&'static str>, bool, Act)], r: Rect, font: Font) {
        self.round(r, r.h / 2.0, self.t.fill);
        let widths: Vec<f32> = items
            .iter()
            .map(|(name, icon, on, _)| if icon.is_some() && !*on { 26.0 } else { self.g.width(name, font) + if icon.is_some() { 42.0 } else { 18.0 } })
            .collect();
        let spare = ((r.w - 4.0 - widths.iter().sum::<f32>()) / items.len().max(1) as f32).max(-12.0);
        let mut x = r.x + 2.0;
        for ((name, icon, on, act), w) in items.iter().zip(widths) {
            let cell = rect(x, r.y + 2.0, w + spare, r.h - 4.0);
            if *on {
                self.round(cell, cell.h / 2.0, if self.t.dark { self.t.hover } else { rgba(0xFFFFFF, 0.9) });
                self.outline(cell, cell.h / 2.0, self.t.line, 1.0);
            } else if self.hovered(cell) {
                self.round(cell, cell.h / 2.0, self.t.fill);
            }
            let c = if *on { self.t.text } else { self.t.dim };
            match icon {
                Some(i) if *on => {
                    let w = self.g.width(name, font) + 21.0;
                    let x = cell.x + (cell.w - w) / 2.0;
                    self.icon(i, x + 7.0, cell.mid(), 16.0, c);
                    self.text(name, rect(x + 21.0, cell.y, w, cell.h), font, c, Align::Left);
                }
                Some(i) => self.icon(i, cell.x + cell.w / 2.0, cell.mid(), 16.0, c),
                None => self.text(name, cell, font, c, Align::Mid),
            }
            self.hit(cell, act.clone(), name);
            x += w + spare;
        }
    }

    pub fn slider(&mut self, x: f32, y: f32, w: f32, value: f32, slide: Slide, lit: bool) {
        let v = value.clamp(0.0, 1.0);
        self.round(rect(x, y - 2.0, w, 4.0), 2.0, self.t.hover);
        let track = w - 18.0;
        self.round(rect(x, y - 2.0, 9.0 + track * v, 4.0), 2.0, if lit { self.t.accent } else { self.t.faint });
        self.knob(rect(x + track * v, y - 7.0, 18.0, 14.0), lit);
        self.slide_hit(rect(x - 2.0, y - 12.0, w + 4.0, 24.0), rect(x + 9.0, y, track, 0.0), slide, v);
    }

    fn knob(&self, r: Rect, lit: bool) {
        self.round(r, r.h / 2.0, if lit { self.t.knob } else { rgba(0x9A9AA6, 1.0) });
        if !self.t.dark {
            self.outline(r, r.h / 2.0, if lit { self.t.accent } else { self.t.faint }, 1.5);
        }
    }

    /// A band of an equalizer: up is louder.
    pub fn band(&mut self, x: f32, y: f32, h: f32, value: f32, slide: Slide, lit: bool) {
        let v = value.clamp(0.0, 1.0);
        self.round(rect(x - 2.0, y, 4.0, h), 2.0, self.t.hover);
        let (track, mid) = (h - 14.0, y + h / 2.0);
        let at = y + 7.0 + track * (1.0 - v);
        self.round(rect(x - 2.0, at.min(mid), 4.0, (at - mid).abs()), 2.0, if lit { self.t.accent } else { self.t.faint });
        self.knob(rect(x - 9.0, at - 6.0, 18.0, 12.0), lit);
        self.slide_hit(rect(x - 14.0, y - 2.0, 28.0, h + 4.0), rect(x, y + 7.0, 0.0, track), slide, v);
    }

    fn slide_hit(&mut self, area: Rect, track: Rect, slide: Slide, value: f32) {
        if self.focus == Some(self.hits.len()) {
            self.outline(area, 8.0, self.t.text, 1.5);
        }
        self.hits.push(Hit { area, track, act: None, slide: Some(slide), value, tip: String::new(), double: None });
    }

    /// Gives the last control something to do on a double click.
    pub fn double(&mut self, act: Act) {
        self.hits.last_mut().unwrap().double = Some(act);
    }

    pub fn meter(&self, x: f32, y: f32, h: f32, peak: f32) {
        self.round(rect(x, y - h / 2.0, 3.0, h), 1.5, self.t.fill);
        // In decibels, as ears hear: from -48 up.
        let v = if peak > 0.004 { (1.0 + 20.0 * peak.min(1.0).log10() / 48.0).clamp(0.0, 1.0) } else { 0.0 };
        if v > 0.02 {
            self.round(rect(x, y + h / 2.0 - h * v, 3.0, h * v), 1.5, self.t.accent);
        }
    }
}

/// Goes round a circle by an angle, as curves of at most a quarter each. From where it is.
unsafe fn turn(k: &ID2D1GeometrySink, c: (f32, f32), r: f32, from: f32, by: f32) {
    let steps = (by.abs() / 1.571).ceil().max(1.0);
    let a = by / steps;
    let pull = 4.0 / 3.0 * (a / 4.0).tan() * r;
    let on = |t: f32, d: f32| Vector2 { X: c.0 + r * t.cos() - d * t.sin(), Y: c.1 + r * t.sin() + d * t.cos() };
    for i in 0..steps as u32 {
        let t = from + a * i as f32;
        k.AddBezier(&D2D1_BEZIER_SEGMENT { point1: on(t, pull), point2: on(t + a, -pull), point3: on(t + a, 0.0) });
    }
}

/// M, L, C, Z as in SVG, `O x y r` for a circle, and `A r sweep x y` for a part of one.
fn icon_path(f: &ID2D1Factory, text: &str) -> Result<ID2D1PathGeometry> {
    unsafe {
        let p = f.CreatePathGeometry()?;
        let k = p.Open()?;
        let mut it = text.split_whitespace();
        let (mut open, mut at) = (false, (0.0, 0.0));
        let n = |it: &mut std::str::SplitWhitespace| it.next().and_then(|v| v.parse::<f32>().ok()).unwrap_or(0.0);
        while let Some(c) = it.next() {
            match c {
                "M" => {
                    if open {
                        k.EndFigure(D2D1_FIGURE_END_OPEN);
                    }
                    at = (n(&mut it), n(&mut it));
                    k.BeginFigure(Vector2 { X: at.0, Y: at.1 }, D2D1_FIGURE_BEGIN_HOLLOW);
                    open = true;
                }
                "L" => {
                    at = (n(&mut it), n(&mut it));
                    k.AddLine(Vector2 { X: at.0, Y: at.1 });
                }
                "C" => {
                    let mut p = || Vector2 { X: n(&mut it), Y: n(&mut it) };
                    let b = D2D1_BEZIER_SEGMENT { point1: p(), point2: p(), point3: p() };
                    k.AddBezier(&b);
                    at = (b.point3.X, b.point3.Y);
                }
                "A" => {
                    let (r, sweep) = (n(&mut it), n(&mut it));
                    let to = (n(&mut it), n(&mut it));
                    // The smaller of the two arcs between the points; a radius too small is stretched.
                    let (mx, my) = ((at.0 + to.0) / 2.0, (at.1 + to.1) / 2.0);
                    let (dx, dy) = ((to.0 - at.0) / 2.0, (to.1 - at.1) / 2.0);
                    let half = (dx * dx + dy * dy).sqrt().max(0.001);
                    let r = r.max(half);
                    let up = (r * r - half * half).max(0.0).sqrt() / half * if sweep > 0.0 { 1.0 } else { -1.0 };
                    let c = (mx - dy * up, my + dx * up);
                    let from = (at.1 - c.1).atan2(at.0 - c.0);
                    let mut by = (to.1 - c.1).atan2(to.0 - c.0) - from;
                    if sweep > 0.0 && by < 0.0 {
                        by += std::f32::consts::TAU;
                    } else if sweep <= 0.0 && by > 0.0 {
                        by -= std::f32::consts::TAU;
                    }
                    turn(&k, c, r, from, by);
                    at = to;
                }
                "O" => {
                    if open {
                        k.EndFigure(D2D1_FIGURE_END_OPEN);
                        open = false;
                    }
                    let (x, y, r) = (n(&mut it), n(&mut it), n(&mut it));
                    k.BeginFigure(Vector2 { X: x - r, Y: y }, D2D1_FIGURE_BEGIN_HOLLOW);
                    turn(&k, (x, y), r, std::f32::consts::PI, std::f32::consts::TAU);
                    k.EndFigure(D2D1_FIGURE_END_CLOSED);
                }
                "Z" => {
                    k.EndFigure(D2D1_FIGURE_END_CLOSED);
                    open = false;
                }
                _ => {}
            }
        }
        if open {
            k.EndFigure(D2D1_FIGURE_END_OPEN);
        }
        k.Close()?;
        Ok(p)
    }
}
