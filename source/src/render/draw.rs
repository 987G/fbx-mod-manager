//! Draws meshes into a 512x512 RGBA picture: straight view fitted to the frame, 3x3 samples for each pixel, depth, one colour
//! texture and up to two layers over it (each from the size that fits), simple light.
//!
//! Only sums, products, quotients, floor and square roots are used, all of them exact to the last bit by the IEEE rules,
//! so every PC makes the same picture. No sin, log or pow from the system.

use super::bank::Texture;
use super::model::Uv;
use super::Res;

pub const SIZE: usize = 512;
const SAMPLES: usize = 3;
const N: usize = SIZE * SAMPLES;
/// Samples looked at for one picture. The most that an item of the game needs is 21 million; a damaged model could take forever.
const WORK: usize = 400_000_000;

type V3 = [f64; 3];
pub type Turn = [V3; 3];

/// Sine and cosine of whole degrees, by the series.
pub fn sin_cos(degrees: i32) -> (f64, f64) {
    let d = degrees.rem_euclid(360);
    let (quarter, rest) = (d / 90, d % 90);
    let x = f64::from(if rest > 45 { 90 - rest } else { rest }) * std::f64::consts::PI / 180.0;
    let (mut sin, mut cos, mut term) = (0.0, 0.0, 1.0);
    for n in 0..20 {
        match n % 4 { 0 => cos += term, 1 => sin += term, 2 => cos -= term, _ => sin -= term }
        term = term * x / f64::from(n + 1);
    }
    let (s, c) = if rest > 45 { (cos, sin) } else { (sin, cos) };
    match quarter { 0 => (s, c), 1 => (c, -s), 2 => (-s, -c), _ => (-c, s) }
}

pub fn times(a: &Turn, b: &Turn) -> Turn { std::array::from_fn(|r| std::array::from_fn(|c| a[r][0] * b[0][c] + a[r][1] * b[1][c] + a[r][2] * b[2][c])) }

pub fn turn(yaw: i32, pitch: i32, roll: i32) -> Turn {
    let ((sy, cy), (sp, cp), (sr, cr)) = (sin_cos(yaw), sin_cos(pitch), sin_cos(roll));
    let (y, x) = ([[cy, 0.0, sy], [0.0, 1.0, 0.0], [-sy, 0.0, cy]], [[1.0, 0.0, 0.0], [0.0, cp, -sp], [0.0, sp, cp]]);
    times(&[[cr, -sr, 0.0], [sr, cr, 0.0], [0.0, 0.0, 1.0]], &times(&x, &y))
}

fn dot(a: &V3, b: &V3) -> f64 { a[0] * b[0] + a[1] * b[1] + a[2] * b[2] }
fn unit(v: V3) -> V3 { let long = dot(&v, &v).sqrt(); v.map(|x| x / long) }
fn apply(t: &Turn, v: &[f32; 3]) -> V3 { let v = v.map(f64::from); std::array::from_fn(|r| dot(&t[r], &v)) }
/// Not std's max, which leaves open what happens with -0.
fn least(x: f64, low: f64) -> f64 { if x > low { x } else { low } }

/// A texture with its smaller sizes, each half the one before.
pub struct Layer { levels: Vec<Level> }
struct Level { w: usize, h: usize, px: Vec<[f32; 4]> }

impl From<Texture> for Layer {
    fn from(t: Texture) -> Layer {
        let mut levels = vec![Level { w: t.width, h: t.height, px: t.px }];
        while let Some(big) = levels.last().filter(|l| l.w >= 2 && l.h >= 2) {
            let (w, h) = (big.w / 2, big.h / 2);
            let mut px = Vec::with_capacity(w * h);
            for y in 0..h {
                let (up, low) = (&big.px[2 * y * big.w..], &big.px[(2 * y + 1) * big.w..]);
                for x in 0..w { px.push(std::array::from_fn(|c| (up[2 * x][c] + up[2 * x + 1][c] + low[2 * x][c] + low[2 * x + 1][c]) / 4.0)); }
            }
            levels.push(Level { w, h, px });
        }
        Layer { levels }
    }
}

fn wrap(x: f64, n: usize) -> usize { (x as i64).rem_euclid(n as i64) as usize }

impl Layer {
    /// The size whose texels are about as large as a sample, for each triangle.
    fn fitting(&self, uv: Option<Uv>, tris: &[[u32; 3]], area: &[f64]) -> Vec<u8> {
        let texels = (self.levels[0].w * self.levels[0].h) as f32;
        let most = self.levels.len() - 1;
        tris.iter().zip(area).map(|(t, area)| {
            let [a, b, c] = t.map(|v| at(uv, v));
            let ratio = least(f64::from(((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() * texels), 1e-12) / least(*area, 1e-12);
            // level n from 2^(2n - 1) texels for each sample on
            let (mut n, mut edge) = (0, 2.0);
            while n < most && ratio >= edge { n += 1; edge *= 4.0; }
            n as u8
        }).collect()
    }

    /// Between the four texels around (u, v); the texture repeats.
    fn at(&self, level: u8, u: f64, v: f64) -> [f64; 4] {
        let l = &self.levels[usize::from(level)];
        let (x, y) = (u * l.w as f64 - 0.5, v * l.h as f64 - 0.5);
        let (fx, fy) = (x - x.floor(), y - y.floor());
        let (x0, y0) = (wrap(x.floor(), l.w), wrap(y.floor(), l.h));
        let (x1, y1) = ((x0 + 1) % l.w, (y0 + 1) % l.h);
        let [a, b, c, d] = [l.px[y0 * l.w + x0], l.px[y0 * l.w + x1], l.px[y1 * l.w + x0], l.px[y1 * l.w + x1]].map(|p| p.map(f64::from));
        std::array::from_fn(|i| (a[i] * (1.0 - fx) + b[i] * fx) * (1.0 - fy) + (c[i] * (1.0 - fx) + d[i] * fx) * fy)
    }

    fn alpha(&self, level: u8, u: f64, v: f64) -> f32 {
        let l = &self.levels[usize::from(level)];
        l.px[wrap((v * l.h as f64).floor(), l.h) * l.w + wrap((u * l.w as f64).floor(), l.w)][3]
    }
}

fn at(uv: Option<Uv>, v: u32) -> [f32; 2] { uv.map_or([0.0; 2], |uv| uv.at(v)) }

/// One mesh. A layer over the colour shows where its UVs lie within 0 to 1. `gloss`: strength of the highlight.
/// `cut`: where the colour texture's alpha is below it, there is no mesh.
pub struct Mesh<'a> {
    pub pos: &'a [[f32; 3]], pub normal: &'a [[f32; 3]], pub tris: &'a [[u32; 3]],
    pub color: &'a Layer, pub uv: Option<Uv<'a>>,
    pub over: Vec<(&'a Layer, Option<Uv<'a>>)>,
    pub gloss: f64, pub cut: f32,
}

#[derive(Clone, Copy)]
struct Hit { z: f64, mesh: u32, tri: u32, b: f32, c: f32 }
const NOTHING: u32 = u32::MAX;

/// The picture, row by row; None when there is nothing to see. `margin`: free share of the frame on each side.
pub fn draw(meshes: &[Mesh], view: &Turn, margin: f64) -> Res<Option<Vec<[u8; 4]>>> {
    let places: Vec<Vec<V3>> = meshes.iter().map(|m| m.pos.iter().map(|p| apply(view, p)).collect()).collect();
    let (mut lo, mut hi) = ([f64::MAX; 2], [f64::MIN; 2]);
    for (m, p) in meshes.iter().zip(&places) {
        for v in m.tris.iter().flatten() { for c in 0..2 { let x = p[*v as usize][c]; if x < lo[c] { lo[c] = x } if x > hi[c] { hi[c] = x } } }
    }
    if lo[0] > hi[0] || lo[1] > hi[1] { return Ok(None) }
    let (n, middle) = (N as f64, [(lo[0] + hi[0]) / 2.0, (lo[1] + hi[1]) / 2.0]);
    let scale = 2.0 * (1.0 - 2.0 * margin) / least(least(hi[0] - lo[0], hi[1] - lo[1]), 1e-6);

    let mut hits = vec![Hit { z: f64::MIN, mesh: NOTHING, tri: 0, b: 0.0, c: 0.0 }; N * N];
    let (mut areas, mut work) = (Vec::new(), 0usize);
    for (k, (m, p)) in meshes.iter().zip(&places).enumerate() {
        let place = |v: u32| { let p = &p[v as usize]; [((p[0] - middle[0]) * scale + 1.0) * 0.5 * n, (1.0 - (p[1] - middle[1]) * scale) * 0.5 * n, p[2]] };
        let doubled = |[a, b, c]: [V3; 3]| (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0]);
        let area: Vec<f64> = m.tris.iter().map(|t| doubled(t.map(place)).abs() / 2.0).collect();
        let levels = if m.cut > 0.0 { m.color.fitting(m.uv, m.tris, &area) } else { Vec::new() };
        for (t, tri) in m.tris.iter().enumerate() {
            let [a, b, c] = tri.map(place);
            let whole = doubled([a, b, c]);
            if !(whole.abs() > 1e-12 && whole.abs() < 1e12) { continue }
            let span = |c0: usize| {
                let (mut l, mut h) = (a[c0], a[c0]);
                for x in [b[c0], c[c0]] { if x < l { l = x } if x > h { h = x } }
                (least(l.floor(), 0.0) as usize, (least(h.ceil(), -1.0) as i64).min(N as i64 - 1))
            };
            let ((x0, x1), (y0, y1)) = (span(0), span(1));
            if x1 < x0 as i64 || y1 < y0 as i64 { continue }
            let (x1, y1) = (x1 as usize, y1 as usize);
            work += (x1 - x0 + 1) * (y1 - y0 + 1);
            if work > WORK { return Err("A model of this item is damaged.".into()) }
            let uv = tri.map(|v| at(m.uv, v).map(f64::from));
            for y in y0..=y1 {
                let py = y as f64 + 0.5;
                for x in x0..=x1 {
                    let px = x as f64 + 0.5;
                    let w1 = ((px - a[0]) * (c[1] - a[1]) - (py - a[1]) * (c[0] - a[0])) / whole;
                    let w2 = ((b[0] - a[0]) * (py - a[1]) - (b[1] - a[1]) * (px - a[0])) / whole;
                    let w0 = 1.0 - w1 - w2;
                    if !(w0 >= 0.0 && w1 >= 0.0 && w2 >= 0.0) { continue }
                    let z = w0 * a[2] + w1 * b[2] + w2 * c[2];
                    let hit = &mut hits[y * N + x];
                    // nearer = larger
                    if z.is_nan() || z <= hit.z { continue }
                    if m.cut > 0.0 {
                        let [u, v] = [0, 1].map(|i| w0 * uv[0][i] + w1 * uv[1][i] + w2 * uv[2][i]);
                        if m.color.alpha(levels[t], u, v) < m.cut { continue }
                    }
                    *hit = Hit { z, mesh: k as u32, tri: t as u32, b: w1 as f32, c: w2 as f32 };
                }
            }
        }
        areas.push(area);
    }

    let color_levels: Vec<Vec<u8>> = meshes.iter().zip(&areas).map(|(m, a)| m.color.fitting(m.uv, m.tris, a)).collect();
    let over_levels: Vec<Vec<Vec<u8>>> = meshes.iter().zip(&areas).map(|(m, a)| m.over.iter().map(|(l, uv)| l.fitting(*uv, m.tris, a)).collect()).collect();
    let (key, fill) = (unit([-0.45, 0.6, 0.66]), unit([0.6, -0.1, 0.8]));
    let shine = unit([key[0], key[1], key[2] + 1.0]);
    let light = |hit: &Hit| -> V3 {
        let (k, t) = (hit.mesh as usize, hit.tri as usize);
        let (m, tri) = (&meshes[k], &meshes[k].tris[t]);
        let (w1, w2) = (f64::from(hit.b), f64::from(hit.c));
        let w0 = 1.0 - w1 - w2;
        let mix = |a: f32, b: f32, c: f32| f64::from(a) * w0 + f64::from(b) * w1 + f64::from(c) * w2;
        let place = |uv| { let [a, b, c] = tri.map(|v| at(uv, v)); [mix(a[0], b[0], c[0]), mix(a[1], b[1], c[1])] };
        let [u, v] = place(m.uv);
        let base = m.color.at(color_levels[k][t], u, v);
        let mut base = [base[0], base[1], base[2]];
        for ((layer, uv), levels) in m.over.iter().zip(&over_levels[k]) {
            let [u, v] = place(*uv);
            if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
                let top = layer.at(levels[t], u, v);
                for c in 0..3 { base[c] = base[c] * (1.0 - top[3]) + top[c] * top[3]; }
            }
        }
        let [a, b, c] = tri.map(|v| m.normal[v as usize]);
        let normal: V3 = std::array::from_fn(|i| mix(a[i], b[i], c[i]));
        let mut normal: V3 = std::array::from_fn(|r| dot(&view[r], &normal));
        // both sides are lit: the one that faces us counts
        let long = least(dot(&normal, &normal).sqrt(), 1e-9) * if normal[2] < 0.0 { -1.0 } else { 1.0 };
        normal = normal.map(|x| x / long);
        let diffuse = 0.32 + 0.62 * least(dot(&normal, &key), 0.0) + 0.18 * least(dot(&normal, &fill), 0.0);
        let s = least(dot(&normal, &shine), 0.0);
        let s8 = { let s2 = s * s; let s4 = s2 * s2; s4 * s4 };
        base.map(|x| (x * diffuse + m.gloss * (s8 * s8 * s8)).clamp(0.0, 1.0))
    };
    let mut out = vec![[0u8; 4]; SIZE * SIZE];
    for (i, px) in out.iter_mut().enumerate() {
        let (mut sum, mut seen) = ([0.0; 3], 0.0);
        for s in 0..SAMPLES * SAMPLES {
            let hit = &hits[(i / SIZE * SAMPLES + s / SAMPLES) * N + i % SIZE * SAMPLES + s % SAMPLES];
            if hit.mesh == NOTHING { continue }
            seen += 1.0;
            for (sum, c) in sum.iter_mut().zip(light(hit)) { *sum += c; }
        }
        if seen > 0.0 {
            let byte = |x: f64| (x * 255.0).round_ties_even() as u8;
            *px = [byte(sum[0] / seen), byte(sum[1] / seen), byte(sum[2] / seen), byte(seen / (SAMPLES * SAMPLES) as f64)];
        }
    }
    Ok(Some(out))
}

#[cfg(test)]
mod tests {
    #[test]
    fn angles() {
        for d in -400..400 {
            let ((s, c), r) = (super::sin_cos(d), f64::from(d).to_radians());
            assert!((s - r.sin()).abs() < 1e-14 && (c - r.cos()).abs() < 1e-14, "{d}");
        }
    }
}
