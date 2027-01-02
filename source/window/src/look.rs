//! Colours, letters and the pieces every page is made of, after the look of the page they replace.
use std::sync::Arc;

use eframe::egui::{
    self, Align, Color32, ColorImage, CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Galley, Painter, Pos2, Rect, Response, Sense, Shape, Stroke,
    StrokeKind, TextureHandle, TextureOptions, Ui, Vec2, pos2, vec2,
    epaint::{RectShape, text::VariationCoords},
    text::{LayoutJob, TextFormat, TextWrapping},
};

pub const MINT: Color32 = Color32::from_rgb(0x4f, 0xe3, 0xae);
pub const TEAL_HI: Color32 = Color32::from_rgb(0x2f, 0xd7, 0xc6);
pub const INK: Color32 = Color32::from_rgb(0x04, 0x12, 0x0f);
pub const WARN: Color32 = Color32::from_rgb(0xff, 0xd2, 0x3f);
pub const TEXT: Color32 = Color32::WHITE;
pub const SOFT: Color32 = Color32::from_rgb(0xe8, 0xf4, 0xf2);
pub const BACK: Color32 = Color32::from_rgb(0x02, 0x0c, 0x0f);

/// White with this much cover, 0 to 1.
pub fn white(part: f32) -> Color32 { Color32::from_white_alpha((part * 255.0).round() as u8) }
pub fn dim() -> Color32 { white(0.66) }
pub fn line() -> Color32 { white(0.14) }
pub fn teal_line() -> Color32 { Color32::from_rgba_unmultiplied(47, 215, 198, 89) }

/// The three cuts of Windows' own Bahnschrift the manager uses.
#[derive(Clone, Copy, PartialEq)]
pub enum Cut { Head, Bold, Body }

fn family(cut: Cut) -> FontFamily {
    FontFamily::Name(match cut { Cut::Head => "head", Cut::Bold => "bold", Cut::Body => "body" }.into())
}

/// Reads the letters from Windows; without them the built-in ones serve.
pub fn fonts() -> FontDefinitions {
    let mut all = FontDefinitions::default();
    let folder = std::env::var_os("SystemRoot").map_or_else(|| r"C:\Windows".into(), std::path::PathBuf::from).join("Fonts");
    let rest = all.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
    let segoe = std::fs::read(folder.join("segoeui.ttf")).ok();
    if let Some(bytes) = segoe { all.font_data.insert("segoe".into(), Arc::new(FontData::from_owned(bytes))); }
    let main = std::fs::read(folder.join("bahnschrift.ttf")).ok();
    // song titles in Japanese
    let japanese = ["YuGothR.ttc", "msgothic.ttc"].iter().find_map(|name| std::fs::read(folder.join(name)).ok());
    if let Some(bytes) = japanese { all.font_data.insert("japanese".into(), Arc::new(FontData::from_owned(bytes))); }
    for (name, weight, width) in [("head", 700.0, 75.0), ("bold", 700.0, 100.0), ("body", 400.0, 100.0)] {
        let mut chain = Vec::new();
        if let Some(bytes) = &main {
            let mut data = FontData::from_owned(bytes.clone());
            data.tweak.coords = VariationCoords::new([(b"wght", weight), (b"wdth", width)]);
            all.font_data.insert(name.into(), Arc::new(data));
            chain.push(name.to_string());
        }
        if all.font_data.contains_key("segoe") { chain.push("segoe".into()); }
        chain.extend(rest.iter().cloned());
        if all.font_data.contains_key("japanese") { chain.push("japanese".into()); }
        all.families.insert(FontFamily::Name(name.into()), chain);
    }
    let mut logo = Vec::new();
    if let Ok(bytes) = std::fs::read(folder.join("impact.ttf")) { all.font_data.insert("impact".into(), Arc::new(FontData::from_owned(bytes))); logo.push("impact".to_string()); }
    logo.extend(all.families[&FontFamily::Name("head".into())].iter().cloned());
    all.families.insert(FontFamily::Name("logo".into()), logo);
    let body = all.families[&FontFamily::Name("body".into())].clone();
    all.families.insert(FontFamily::Proportional, body);
    all
}

/// How a piece of text looks.
#[derive(Clone, Copy)]
pub struct Type { pub cut: Cut, pub size: f32, pub color: Color32, pub italic: bool, pub spacing: f32, pub line: Option<f32> }

pub const fn ty(cut: Cut, size: f32, color: Color32) -> Type { Type { cut, size, color, italic: false, spacing: 0.0, line: None } }
impl Type {
    pub const fn italic(mut self) -> Self { self.italic = true; self }
    /// Letter spacing in parts of the size.
    pub const fn spaced(mut self, part: f32) -> Self { self.spacing = self.size * part; self }
    pub const fn line(mut self, height: f32) -> Self { self.line = Some(self.size * height); self }
    pub const fn color(mut self, color: Color32) -> Self { self.color = color; self }
    pub fn format(self) -> TextFormat {
        TextFormat { font_id: FontId::new(self.size, family(self.cut)), color: self.color, italics: self.italic, extra_letter_spacing: self.spacing,
            line_height: self.line, valign: Align::Center, ..Default::default() }
    }
}

/// Text in lines of at most `width`; with `rows`, the last one ends in "…" when more would follow.
pub fn lay(ui: &Ui, text: &str, t: Type, width: f32, rows: Option<usize>) -> Arc<Galley> {
    let text = &*ps5_mods::names::shown(text);
    let mut job = LayoutJob::single_section(text.to_string(), t.format());
    job.wrap = TextWrapping { max_width: width.max(1.0), max_rows: rows.unwrap_or(usize::MAX), break_anywhere: rows == Some(1), overflow_character: Some('…') };
    ui.fonts_mut(|f| f.layout_job(job))
}

pub fn paint(p: &Painter, at: Pos2, galley: Arc<Galley>) { p.galley(at, galley, TEXT); }

/// How far below the top of its line box the middle of a capital lies.
fn capital(ui: &Ui, t: Type) -> f32 { lay(ui, "H", t, f32::INFINITY, None).mesh_bounds.center().y }

/// Puts one line in the middle of `rect`: by its ink sideways, by its capitals in height.
pub fn middle(ui: &Ui, rect: Rect, text: &str, t: Type) {
    let g = lay(ui, text, t, f32::INFINITY, None);
    paint(ui.painter(), pos2(rect.center().x - g.mesh_bounds.center().x, rect.center().y - capital(ui, t)), g);
}
/// One line that begins at `x` and has the middle of its capitals at `y`; gives back where it ends.
pub fn beside(ui: &Ui, x: f32, y: f32, text: &str, t: Type, width: f32) -> f32 {
    let g = lay(ui, text, t, width, Some(1));
    let end = x + g.size().x;
    paint(ui.painter(), pos2(x, y - capital(ui, t)), g);
    end
}

/// Paints something that may be paler than the rest, without taking a place in the page.
pub fn faint<R>(ui: &mut Ui, paint: impl FnOnce(&mut Ui) -> R) -> R {
    let all = ui.max_rect();
    paint(&mut ui.new_child(egui::UiBuilder::new().max_rect(all)))
}

/// A paragraph that takes its place in the page.
pub fn words(ui: &mut Ui, text: &str, t: Type) -> Response {
    let g = lay(ui, text, t, ui.available_width(), None);
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y), Sense::hover());
    paint(ui.painter(), rect.min, g);
    r
}

/// The long colour runs, as small pictures that any shape can be filled with.
#[derive(Clone)]
pub struct Runs { focus: TextureHandle, panel: TextureHandle }
impl Runs {
    pub fn new(ctx: &egui::Context) -> Self {
        let run = |stops: &[(f32, [f32; 4])], n: usize| -> Vec<Color32> {
            (0..n).map(|i| {
                let x = i as f32 / (n - 1) as f32;
                let k = stops.windows(2).position(|w| x <= w[1].0).unwrap_or(stops.len() - 2);
                let (a, b) = (stops[k], stops[k + 1]);
                let t = ((x - a.0) / (b.0 - a.0)).clamp(0.0, 1.0);
                let c: Vec<u8> = (0..4).map(|j| (a.1[j] + (b.1[j] - a.1[j]) * t).round() as u8).collect();
                Color32::from_rgba_unmultiplied(c[0], c[1], c[2], c[3])
            }).collect()
        };
        let focus = run(&[(0.0, [70., 226., 177., 255.]), (0.28, [107., 230., 166., 255.]), (0.55, [159., 222., 208., 255.]), (0.72, [185., 226., 230., 255.]), (1.0, [92., 203., 234., 255.])], 256);
        let panel = run(&[(0.0, [4., 22., 28., 219.]), (1.0, [2., 12., 18., 230.])], 64);
        Runs {
            focus: ctx.load_texture("focus", ColorImage::new([256, 1], focus), TextureOptions::LINEAR),
            panel: ctx.load_texture("panel", ColorImage::new([1, 64], panel), TextureOptions::LINEAR),
        }
    }
    pub fn focus(&self, p: &Painter, rect: Rect, round: f32) { p.add(filled(rect, round, &self.focus, vec2(1.0 / 512.0, 0.5), vec2(511.0 / 512.0, 0.5))); }
    pub fn panel_shape(&self, rect: Rect) -> Shape {
        Shape::Vec(vec![filled(rect, 0.0, &self.panel, vec2(0.5, 1.0 / 128.0), vec2(0.5, 127.0 / 128.0)), Shape::rect_stroke(rect, 0.0, Stroke::new(1.0, teal_line()), StrokeKind::Inside)])
    }
    pub fn panel(&self, p: &Painter, rect: Rect) { p.add(self.panel_shape(rect)); }
}
fn filled(rect: Rect, round: f32, run: &TextureHandle, from: Vec2, to: Vec2) -> Shape {
    RectShape::filled(rect, CornerRadius::same(round.min(rect.height() / 2.0).min(255.0) as u8), Color32::WHITE).with_texture(run.id(), Rect::from_min_max(from.to_pos2(), to.to_pos2())).into()
}

#[derive(Clone, Copy, PartialEq)]
pub enum Kind { Mint, Ghost }

/// The ring around what the keyboard is on.
pub fn ring(ui: &Ui, r: &Response, round: f32) {
    if r.has_focus() { ui.painter().rect_stroke(r.rect.expand(2.0), round, Stroke::new(3.0, TEXT), StrokeKind::Outside); }
}

pub fn button(ui: &mut Ui, runs: &Runs, key: &str, label: &str, kind: Kind, small: bool, enabled: bool) -> Response {
    let (h, size, pad) = if small { (32.0, 14.0, 12.0) } else { (44.0, 18.0, 22.0) };
    let base = ty(Cut::Head, size, if kind == Kind::Mint { INK } else { TEXT }).spaced(0.04);
    let wide = lay(ui, label, base, f32::INFINITY, None).size().x + 2.0 * pad;
    let wide = if kind == Kind::Mint && !small { wide.max(160.0) } else { wide };
    {
        let (_, rect) = ui.allocate_space(vec2(wide, h));
        let r = ui.interact(rect, ui.scope_id().with(key), if enabled { Sense::click() } else { Sense::hover() });
        faint(ui, |ui| {
            if !enabled { ui.set_opacity(0.45); }
            match kind {
                Kind::Mint => runs.focus(ui.painter(), rect, 0.0),
                Kind::Ghost => { ui.painter().rect(rect, 0.0, white(if r.hovered() && enabled { 0.13 } else { 0.06 }), Stroke::new(1.0, line()), StrokeKind::Inside); }
            }
            if kind == Kind::Mint && r.hovered() && enabled { ui.painter().rect_filled(rect, 0.0, white(0.18)); }
            middle(ui, rect, label, base);
        });
        ring(ui, &r, 0.0);
        crate::trial::seen(ui, key, rect);
        r
    }
}

/// A button of a given width.
pub fn wide_button(ui: &mut Ui, runs: &Runs, key: &str, label: &str, kind: Kind, wide: f32, enabled: bool) -> Response {
    let r = ui.interact(Rect::from_min_size(ui.cursor().min, vec2(wide, 44.0)), ui.scope_id().with(key), if enabled { Sense::click() } else { Sense::hover() });
    faint(ui, |ui| {
        if !enabled { ui.set_opacity(0.45); }
        let hot = r.hovered() && enabled;
        if kind == Kind::Mint { runs.focus(ui.painter(), r.rect, 0.0); if hot { ui.painter().rect_filled(r.rect, 0.0, white(0.18)); } }
        else { ui.painter().rect(r.rect, 0.0, white(if hot { 0.13 } else { 0.06 }), Stroke::new(1.0, line()), StrokeKind::Inside); }
        middle(ui, r.rect, label, ty(Cut::Head, 18.0, if kind == Kind::Mint { INK } else { TEXT }).spaced(0.04));
    });
    ring(ui, &r, 0.0);
    crate::trial::seen(ui, key, r.rect);
    r
}

/// A small pill as narrow as its word.
pub fn small_pill(ui: &mut Ui, runs: &Runs, key: &str, label: &str, lit: bool) -> Response { round(ui, runs, key, label, (34.0, 16.0, 11.0, 0.0), lit) }

/// A round button of the top line; `lit` is the page that is open.
pub fn pill(ui: &mut Ui, runs: &Runs, key: &str, label: &str, small: bool, lit: bool) -> Response {
    round(ui, runs, key, label, if small { (34.0, 16.0, 14.0, 96.0) } else { (42.0, 19.0, 20.0, 130.0) }, lit)
}
fn round(ui: &mut Ui, runs: &Runs, key: &str, label: &str, (h, size, pad, least): (f32, f32, f32, f32), lit: bool) -> Response {
    let mut t = ty(Cut::Head, size, if lit { INK } else { TEXT }).spaced(0.03);
    if lit { t = t.italic(); }
    let wide = (lay(ui, label, t, f32::INFINITY, None).size().x + 2.0 * pad).max(least);
    {
        let (_, rect) = ui.allocate_space(vec2(wide, h));
        let r = ui.interact(rect, ui.scope_id().with(key), Sense::click());
        if lit { runs.focus(ui.painter(), rect, h / 2.0) } else {
            let edge = if r.has_focus() { TEXT } else if r.hovered() { white(0.35) } else { Color32::TRANSPARENT };
            ui.painter().rect(rect, h / 2.0, Color32::from_rgba_unmultiplied(8, 18, 32, 235), Stroke::new(2.0, edge), StrokeKind::Inside);
        }
        if lit { ring(ui, &r, h / 2.0) }
        middle(ui, rect, label, t);
        crate::trial::seen(ui, key, rect);
        r
    }
}

#[derive(Clone, Copy, PartialEq)]
pub enum Look { On, Off, Mixed }

/// The ON/OFF switch at a place of its own; `on_run`: it lies on the bright row.
pub fn switch(ui: &mut Ui, key: &str, at: Rect, look: Look, enabled: bool, on_run: bool) -> Response {
    let r = ui.interact(at, ui.scope_id().with(key), if enabled { Sense::click() } else { Sense::hover() });
    faint(ui, |ui| {
        if !enabled { ui.set_opacity(0.5); }
        let dark = Color32::from_rgba_unmultiplied(4, 18, 15, 217);
        let (fill, edge, text, knob) = match (look, on_run) {
            (Look::On, false) => (MINT, MINT, INK, INK),
            (Look::On, true) => (INK, INK, MINT, MINT),
            (Look::Off, false) => (Color32::from_black_alpha(140), white(0.55), TEXT, white(0.7)),
            (Look::Off, true) => (dark, dark, TEXT, white(0.7)),
            (Look::Mixed, _) => (Color32::from_black_alpha(140), MINT, TEXT, MINT),
        };
        let p = ui.painter();
        p.rect(at, 16.0, fill, Stroke::new(2.0, edge), StrokeKind::Inside);
        let x = match look { Look::On => at.right() - 17.0, Look::Off => at.left() + 17.0, Look::Mixed => at.center().x };
        p.circle_filled(pos2(x, at.center().y), 10.0, knob);
        let t = ty(Cut::Bold, 14.0, text).spaced(0.08);
        match look {
            Look::On => middle(ui, Rect::from_min_max(at.min, pos2(at.right() - 26.0, at.bottom())), "ON", t),
            Look::Off => middle(ui, Rect::from_min_max(pos2(at.left() + 26.0, at.top()), at.max), "OFF", t),
            Look::Mixed => {}
        }
        if r.hovered() && enabled { ui.painter().rect_stroke(at, 16.0, Stroke::new(2.0, white(0.35)), StrokeKind::Outside); }
    });
    ring(ui, &r, 16.0);
    crate::trial::seen(ui, key, at);
    r
}

/// A small label with a line around it; gives its width back.
pub fn tag(ui: &Ui, at: Pos2, text: &str, color: Color32, edge: Color32, fill: Color32) -> f32 {
    let t = ty(Cut::Bold, 12.0, color).spaced(0.07);
    let rect = Rect::from_min_size(at, vec2(lay(ui, text, t, f32::INFINITY, None).size().x + 15.0, 20.0));
    ui.painter().rect(rect, 10.0, fill, Stroke::new(1.0, edge), StrokeKind::Inside);
    middle(ui, rect, text, t);
    rect.width()
}
