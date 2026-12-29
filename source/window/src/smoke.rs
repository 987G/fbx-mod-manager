//! The backdrop: smoke cut to dots, which drifts only while the window has the focus.
use std::time::Instant;

use eframe::egui::{self, Color32, ColorImage, Rect, TextureHandle, TextureOptions, pos2, vec2};

const CELL: f32 = 2.0;
const FIELD: usize = 4;
const STEP: f64 = 0.1;

pub struct Smoke { glow: TextureHandle, dots: Option<TextureHandle>, size: [usize; 2], born: Instant, drawn: f64 }

fn hash(x: i32, y: i32) -> f32 {
    let mut n = x.wrapping_mul(374761393).wrapping_add(y.wrapping_mul(668265263));
    n = (n ^ ((n as u32) >> 13) as i32).wrapping_mul(1274126177);
    (n ^ ((n as u32) >> 16) as i32) as u32 as f32 / 4294967296.0
}

/// Soft blobs over a field of greys; `add` lightens instead of covering.
#[allow(clippy::too_many_arguments)]
fn layer(f: &mut [f32], (w, h): (usize, usize), seed: i32, n: i32, period: f32, speed: f32, big: f32, op: f32, fills: &[f32], add: bool, now: f32) {
    let (fw, fh) = (w as f32, h as f32);
    let shift = (now * speed).rem_euclid(period);
    let mut rep = -1.0;
    while rep * period < fw + period {
        for i in 0..n {
            let (u, v, q) = (hash(seed * 31, i), hash(seed * 57, i + 99), hash(seed * 91, i + 7));
            let x = rep * period + (i as f32 + 0.1 + 0.8 * u) * period / n as f32 - shift;
            let y = fh * (1.05 - 1.1 * v);
            let rx = fh * big * (0.6 + 0.8 * q);
            let ry = rx * (0.28 + 0.22 * hash(seed, i + 300));
            let k = fills[i as usize % fills.len()];
            for py in (y - ry).max(0.0) as usize..((y + ry).ceil().max(0.0) as usize).min(h) {
                for px in (x - rx).max(0.0) as usize..((x + rx).ceil().max(0.0) as usize).min(w) {
                    let d = (((px as f32 + 0.5 - x) / rx).powi(2) + ((py as f32 + 0.5 - y) / ry).powi(2)).sqrt();
                    if d >= 1.0 { continue }
                    let a = op * if d < 0.5 { 1.0 - 0.9 * d } else { 1.1 - 1.1 * d };
                    let p = &mut f[py * w + px];
                    *p = if add { (*p + a * k).min(1.0) } else { *p + (k - *p) * a };
                }
            }
        }
        rep += 1.0;
    }
}

fn picture(w: usize, h: usize, now: f32) -> ColorImage {
    let (fw, fh) = (w.div_ceil(FIELD), h.div_ceil(FIELD));
    let size = (fw, fh);
    let (mut grey, mut mint, wide) = (vec![0.2f32; fw * fh], vec![0.12f32; fw * fh], fw as f32);
    layer(&mut grey, size, 1, 7, wide * 1.1, wide / 70.0, 0.55, 0.55, &[1., 0., 1., 1., 0., 1., 0.], false, now);
    layer(&mut grey, size, 2, 9, wide * 0.7, wide / 38.0, 0.32, 0.45, &[0., 1., 0., 1., 1., 0., 1., 0., 1.], false, now);
    layer(&mut grey, size, 3, 7, wide * 0.5, wide / 22.0, 0.18, 0.35, &[1., 0., 1., 0., 1., 0., 1.], false, now);
    layer(&mut mint, size, 4, 3, wide * 1.3, -wide / 90.0, 0.5, 0.8, &[1.], true, now);
    let mut bayer = [[0f32; 8]; 8];
    for (y, row) in bayer.iter_mut().enumerate() {
        for (x, t) in row.iter_mut().enumerate() {
            let v = (0..3).fold(0, |v, b| { let (xb, yb) = (x >> b & 1, y >> b & 1); v | (xb ^ yb) << (2 * (2 - b) + 1) | yb << (2 * (2 - b)) });
            *t = (v as f32 + 0.5) / 64.0;
        }
    }
    let at = |f: &[f32], x: usize, y: usize| {
        let (gx, gy) = (((x as f32 + 0.5) / FIELD as f32 - 0.5).max(0.0), ((y as f32 + 0.5) / FIELD as f32 - 0.5).max(0.0));
        let (x0, y0) = (gx as usize, gy as usize);
        let (x1, y1, tx, ty) = ((x0 + 1).min(fw - 1), (y0 + 1).min(fh - 1), gx.fract(), gy.fract());
        let mix = |y: usize| f[y * fw + x0] * (1.0 - tx) + f[y * fw + x1] * tx;
        mix(y0) * (1.0 - ty) + mix(y1) * ty
    };
    let (dot, ember) = (Color32::from_rgba_unmultiplied(24, 104, 104, 217), Color32::from_rgba_unmultiplied(74, 222, 176, 217));
    let mut out = Vec::with_capacity(w * h);
    for y in 0..h {
        for x in 0..w {
            let (g, t) = (at(&grey, x, y), bayer[y & 7][x & 7]);
            out.push(if g < t { Color32::TRANSPARENT } else if g * at(&mint, x, y) * 1.2 >= t { ember } else { dot });
        }
    }
    ColorImage::new([w, h], out)
}

impl Smoke {
    pub fn new(ctx: &egui::Context) -> Self {
        let (w, h) = (128usize, 80usize);
        let over = |under: [f32; 3], top: [f32; 3], a: f32| [0, 1, 2].map(|i| under[i] + (top[i] - under[i]) * a);
        let mut px = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let (u, v) = ((x as f32 + 0.5) / w as f32, (y as f32 + 0.5) / h as f32);
                let mut c = over([4., 25., 28.], [1., 5., 6.], v);
                let d = (((u - 0.5) / 0.707).powi(2) + ((v - 1.2) / 1.697).powi(2)).sqrt();
                c = over(c, [0.; 3], ((0.7 - d) / 0.4).clamp(0.0, 1.0));
                let d = (((u - 0.5) / 0.8).powi(2) + ((v - 0.35) / 0.7).powi(2)).sqrt();
                c = over(c, [18., 104., 106.], 0.55 * (1.0 - d / 0.7).clamp(0.0, 1.0));
                let s = (u * 0.83 + v * 0.27) / 1.1;
                c = over(c, [90., 240., 210.], 0.07 * (1.0 - ((s - 0.42) / 0.11).abs()).clamp(0.0, 1.0));
                px.push(Color32::from_rgb(c[0] as u8, c[1] as u8, c[2] as u8));
            }
        }
        Smoke { glow: ctx.load_texture("glow", ColorImage::new([w, h], px), TextureOptions::LINEAR), dots: None, size: [0, 0], born: Instant::now(), drawn: -1.0 }
    }

    pub fn paint(&mut self, ui: &egui::Ui) {
        let (rect, scale) = (ui.ctx().content_rect(), ui.ctx().pixels_per_point());
        let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(self.glow.id(), rect, whole, Color32::WHITE);
        let size = [(rect.width() * scale / CELL).ceil().max(1.0) as usize, (rect.height() * scale / CELL).ceil().max(1.0) as usize];
        let (now, live) = (self.born.elapsed().as_secs_f64(), ui.input(|i| i.focused));
        if size != self.size || (live && now - self.drawn >= STEP * 0.9) {
            let image = picture(size[0], size[1], now as f32 + 37.0);
            match &mut self.dots {
                Some(t) => t.set(image, TextureOptions::NEAREST),
                None => self.dots = Some(ui.ctx().load_texture("dots", image, TextureOptions::NEAREST)),
            }
            (self.size, self.drawn) = (size, now);
        }
        if let Some(t) = &self.dots {
            ui.painter().image(t.id(), Rect::from_min_size(rect.min, vec2(size[0] as f32, size[1] as f32) * CELL / scale), whole, Color32::WHITE);
        }
        if live { ui.ctx().request_repaint_after_secs(STEP as f32); }
    }
}
