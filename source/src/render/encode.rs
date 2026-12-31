//! Encodes a picture as BC7: for each block the best of the modes 6, 5 and 4. Only plain sums, products and square roots,
//! so that the bytes are the same on every PC.

use super::bcn::{Block, W2, W3, W4};

/// How exact an end of the colour line is stored. `Own`: 7 bits and a lowest bit for all channels (mode 6).
#[derive(Clone, Copy)]
enum Ends { Bits(u32), Own }

#[derive(Clone, Copy)]
struct Code<const C: usize> { v: [i32; C], low: i32 }

impl Ends {
    fn code<const C: usize>(self, e: &[f64; C]) -> Code<C> {
        match self {
            Ends::Bits(n) => {
                let m = f64::from((1u32 << n) - 1);
                Code { v: e.map(|x| (x * m / 255.0).round_ties_even().clamp(0.0, m) as i32), low: 0 }
            }
            Ends::Own => {
                let with = |low: i32| {
                    let v = e.map(|x| ((x - f64::from(low)) / 2.0).round_ties_even().clamp(0.0, 127.0) as i32);
                    let off: f64 = v.iter().zip(e).map(|(c, x)| { let d = f64::from(c * 2 + low) - x; d * d }).sum();
                    (Code { v, low }, off)
                };
                let (zero, one) = (with(0), with(1));
                if one.1 < zero.1 { one.0 } else { zero.0 }
            }
        }
    }

    fn full<const C: usize>(self, c: &Code<C>) -> [i32; C] {
        match self { Ends::Bits(n) => c.v.map(|v| v << (8 - n) | v >> (2 * n - 8)), Ends::Own => c.v.map(|v| v * 2 + c.low) }
    }
}

struct Fit<const C: usize> { a: Code<C>, b: Code<C>, index: [usize; 16], off: f64 }

fn between<const C: usize>(a: &[i32; C], b: &[i32; C], w: i32) -> [i32; C] { std::array::from_fn(|c| ((64 - w) * a[c] + w * b[c] + 32) >> 6) }
fn dot<const C: usize>(a: &[f64; C], b: &[f64; C]) -> f64 { let mut s = 0.0; for c in 0..C { s += a[c] * b[c]; } s }
fn far<const C: usize>(x: &[f64; C], p: &[i32; C]) -> f64 { let mut s = 0.0; for c in 0..C { let d = x[c] - f64::from(p[c]); s += d * d; } s }

/// Mean and main direction of the 16 texels.
fn line<const C: usize>(x: &[[f64; C]; 16], wt: &[f64; 16]) -> ([f64; C], [f64; C]) {
    let s = wt.iter().sum::<f64>() + 1e-9;
    let mean: [f64; C] = std::array::from_fn(|c| x.iter().zip(wt).map(|(x, w)| x[c] * w).sum::<f64>() / s);
    let mut cov = [[0.0; C]; C];
    for (x, w) in x.iter().zip(wt) { for c in 0..C { for d in 0..C { cov[c][d] += (x[c] - mean[c]) * (x[d] - mean[d]) * w; } } }
    let mut v: [f64; C] = std::array::from_fn(|c| {
        let (lo, hi) = x.iter().fold((x[0][c], x[0][c]), |(lo, hi), x| (if x[c] < lo { x[c] } else { lo }, if x[c] > hi { x[c] } else { hi }));
        hi - lo + 1e-3
    });
    for _ in 0..12 {
        let next: [f64; C] = std::array::from_fn(|c| dot(&cov[c], &v));
        let long = dot(&next, &next).sqrt() + 1e-12;
        v = next.map(|n| n / long);
    }
    (mean, v)
}

/// Ends of the line and the index of each texel: first the ends of the main direction, then twice least squares.
fn fit<const C: usize>(x: &[[f64; C]; 16], wt: &[f64; 16], weights: &[i32], ends: Ends) -> Fit<C> {
    let (mean, axis) = line(x, wt);
    let (mut lo, mut hi) = (f64::MAX, f64::MIN);
    for x in x {
        let t = dot(&std::array::from_fn(|c| x[c] - mean[c]), &axis);
        if t < lo { lo = t }
        if t > hi { hi = t }
    }
    let (mut e0, mut e1): ([f64; C], [f64; C]) = (std::array::from_fn(|c| mean[c] + lo * axis[c]), std::array::from_fn(|c| mean[c] + hi * axis[c]));
    let mut best: Option<Fit<C>> = None;
    for _ in 0..3 {
        let (a, b) = (ends.code(&e0.map(|v| v.clamp(0.0, 255.0))), ends.code(&e1.map(|v| v.clamp(0.0, 255.0))));
        let (fa, fb) = (ends.full(&a), ends.full(&b));
        let mut pal = [[0i32; C]; 16];
        for (p, w) in pal.iter_mut().zip(weights) { *p = between(&fa, &fb, *w); }
        let (mut index, mut off) = ([0usize; 16], 0.0);
        for k in 0..16 {
            let mut near = f64::MAX;
            for (i, p) in pal[..weights.len()].iter().enumerate() { let d = far(&x[k], p); if d < near { near = d; index[k] = i; } }
            off += near * wt[k];
        }
        let (mut a11, mut a12, mut a22, mut b1, mut b2) = (0.0, 0.0, 0.0, [0.0; C], [0.0; C]);
        for k in 0..16 {
            let f = f64::from(weights[index[k]]) / 64.0;
            let g = 1.0 - f;
            a11 += g * g * wt[k]; a12 += g * f * wt[k]; a22 += f * f * wt[k];
            for c in 0..C { b1[c] += g * wt[k] * x[k][c]; b2[c] += f * wt[k] * x[k][c]; }
        }
        if best.as_ref().is_none_or(|b| off < b.off) { best = Some(Fit { a, b, index, off }); }
        let det = a11 * a22 - a12 * a12;
        if det > 1e-6 || det < -1e-6 {
            for c in 0..C { e0[c] = (a22 * b1[c] - a12 * b2[c]) / det; e1[c] = (a11 * b2[c] - a12 * b1[c]) / det; }
        }
    }
    best.unwrap_or(Fit { a: Code { v: [0; C], low: 0 }, b: Code { v: [0; C], low: 0 }, index: [0; 16], off: f64::MAX })
}

/// The first index has its top bit clear: where it has not, the ends change places.
fn turned<const C: usize>(f: &Fit<C>, bits: u32) -> Fit<C> {
    let top = 1usize << (bits - 1);
    if f.index[0] >= top { Fit { a: f.b, b: f.a, index: f.index.map(|i| 2 * top - 1 - i), off: f.off } } else { Fit { a: f.a, b: f.b, index: f.index, off: f.off } }
}

struct Bits { v: u128, at: u32 }
impl Bits {
    fn put(&mut self, v: i32, n: u32) { self.v |= (v as u128 & ((1 << n) - 1)) << self.at; self.at += n; }
    fn indices(&mut self, index: &[usize; 16], n: u32) { for (k, i) in index.iter().enumerate() { self.put(*i as i32, if k == 0 { n - 1 } else { n }); } }
}

pub fn block(px: &Block) -> [u8; 16] {
    let cover: [f64; 16] = px.map(|p| f64::from(p[3]) / 255.0);
    let total: f64 = cover.iter().sum();
    // a transparent texel takes the mean colour of the block, so the colours stay on a line
    let mean: [f64; 3] = std::array::from_fn(|c| px.iter().zip(cover).map(|(p, w)| f64::from(p[c]) * w).sum::<f64>() / if total > 1e-9 { total } else { 1e-9 });
    let rgb: [[f64; 3]; 16] = px.map(|p| if p[3] > 0 { [f64::from(p[0]), f64::from(p[1]), f64::from(p[2])] } else { mean });
    let alpha: [[f64; 1]; 16] = px.map(|p| [f64::from(p[3])]);
    let all: [[f64; 4]; 16] = std::array::from_fn(|k| [rgb[k][0], rgb[k][1], rgb[k][2], alpha[k][0]]);
    let (wt, ones) = (cover.map(|c| c + 1e-3), [1.0; 16]);

    let m6 = fit(&all, &ones, &W4, Ends::Own);
    let (fa, fb) = (Ends::Own.full(&m6.a), Ends::Own.full(&m6.b));
    let mut off6 = 0.0;
    for k in 0..16 {
        let got = between(&fa, &fb, W4[m6.index[k]]);
        off6 += far(&rgb[k], &[got[0], got[1], got[2]]) * wt[k] + far(&alpha[k], &[got[3]]);
    }
    let (c5, a5) = (fit(&rgb, &wt, &W2, Ends::Bits(7)), fit(&alpha, &ones, &W2, Ends::Bits(8)));
    let (c4, a4) = (fit(&rgb, &wt, &W3, Ends::Bits(5)), fit(&alpha, &ones, &W2, Ends::Bits(6)));
    let (off5, off4) = (c5.off + a5.off, c4.off + a4.off);

    let mut out = Bits { v: 0, at: 0 };
    if off6 <= off5 && off6 <= off4 {
        let f = turned(&m6, 4);
        out.put(1 << 6, 7);
        for c in 0..4 { out.put(f.a.v[c], 7); out.put(f.b.v[c], 7); }
        out.put(f.a.low, 1);
        out.put(f.b.low, 1);
        out.indices(&f.index, 4);
    } else if off5 <= off4 {
        let (c, a) = (turned(&c5, 2), turned(&a5, 2));
        out.put(1 << 5, 8);
        for i in 0..3 { out.put(c.a.v[i], 7); out.put(c.b.v[i], 7); }
        out.put(a.a.v[0], 8);
        out.put(a.b.v[0], 8);
        out.indices(&c.index, 2);
        out.indices(&a.index, 2);
    } else {
        let (c, a) = (turned(&c4, 3), turned(&a4, 2));
        out.put(1 << 4 | 1 << 7, 8); // the 3-bit indices are the colour's
        for i in 0..3 { out.put(c.a.v[i], 5); out.put(c.b.v[i], 5); }
        out.put(a.a.v[0], 6);
        out.put(a.b.v[0], 6);
        out.indices(&a.index, 2);
        out.indices(&c.index, 3);
    }
    out.v.to_le_bytes()
}
