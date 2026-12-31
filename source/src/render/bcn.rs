//! Decodes the block formats BC1, BC3, BC4 and BC7 into RGBA.

pub type Block = [[u8; 4]; 16];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Format { Bc1, Bc3, Bc4, Bc7 }

impl Format {
    pub fn block_bytes(self) -> usize { if matches!(self, Format::Bc1 | Format::Bc4) { 8 } else { 16 } }

    /// `b` holds block_bytes() bytes. Texel k = 4 * row + column.
    pub fn decode(self, b: &[u8]) -> Block {
        match self {
            Format::Bc1 => colours(b, false),
            Format::Bc3 => {
                let mut out = colours(&b[8..], true);
                for (px, a) in out.iter_mut().zip(ramp(b)) { px[3] = a; }
                out
            }
            Format::Bc4 => ramp(b).map(|v| [v, v, v, 255]),
            Format::Bc7 => bc7(b),
        }
    }
}

fn rgb565(c: u16) -> [u32; 3] {
    let (r, g, b) = (u32::from(c >> 11), u32::from(c >> 5 & 63), u32::from(c & 31));
    [r << 3 | r >> 2, g << 2 | g >> 4, b << 3 | b >> 2]
}

/// The colour half of a block. `four`: always four colours (BC3); else c0 <= c1 means three and transparent black.
fn colours(b: &[u8], four: bool) -> Block {
    let (c0, c1) = (u16::from_le_bytes([b[0], b[1]]), u16::from_le_bytes([b[2], b[3]]));
    let (p, q) = (rgb565(c0), rgb565(c1));
    let mix = |f: fn(u32, u32) -> u32| [f(p[0], q[0]) as u8, f(p[1], q[1]) as u8, f(p[2], q[2]) as u8, 255];
    let mut pal = [mix(|a, _| a), mix(|_, b| b), mix(|a, b| (2 * a + b) / 3), mix(|a, b| (a + 2 * b) / 3)];
    if !four && c0 <= c1 { pal[2] = mix(|a, b| (a + b) / 2); pal[3] = [0; 4]; }
    let bits = u32::from_le_bytes([b[4], b[5], b[6], b[7]]);
    std::array::from_fn(|k| pal[(bits >> (2 * k) & 3) as usize])
}

/// A block of one channel.
fn ramp(b: &[u8]) -> [u8; 16] {
    let (a, z) = (u32::from(b[0]), u32::from(b[1]));
    let mut pal = [a, z, 0, 0, 0, 0, 0, 255];
    if a > z { for i in 1..7 { pal[i as usize + 1] = ((7 - i) * a + i * z) / 7; } }
    else { for i in 1..5 { pal[i as usize + 1] = ((5 - i) * a + i * z) / 5; } }
    let bits = u64::from_le_bytes([b[2], b[3], b[4], b[5], b[6], b[7], 0, 0]);
    std::array::from_fn(|k| pal[(bits >> (3 * k) & 7) as usize] as u8)
}

// Tables of the BC7 format itself: the subset of each texel (1 or 2 bits each, texel 0 lowest) and the texels whose
// index is one bit shorter.
const PART2: [u16; 64] = [
    0xcccc, 0x8888, 0xeeee, 0xecc8, 0xc880, 0xfeec, 0xfec8, 0xec80, 0xc800, 0xffec, 0xfe80, 0xe800,
    0xffe8, 0xff00, 0xfff0, 0xf000, 0xf710, 0x008e, 0x7100, 0x08ce, 0x008c, 0x7310, 0x3100, 0x8cce,
    0x088c, 0x3110, 0x6666, 0x366c, 0x17e8, 0x0ff0, 0x718e, 0x399c, 0xaaaa, 0xf0f0, 0x5a5a, 0x33cc,
    0x3c3c, 0x55aa, 0x9696, 0xa55a, 0x73ce, 0x13c8, 0x324c, 0x3bdc, 0x6996, 0xc33c, 0x9966, 0x0660,
    0x0272, 0x04e4, 0x4e40, 0x2720, 0xc936, 0x936c, 0x39c6, 0x639c, 0x9336, 0x9cc6, 0x817e, 0xe718,
    0xccf0, 0x0fcc, 0x7744, 0xee22,
];
const PART3: [u32; 64] = [
    0xaa685050, 0x6a5a5040, 0x5a5a4200, 0x5450a0a8, 0xa5a50000, 0xa0a05050, 0x5555a0a0, 0x5a5a5050,
    0xaa550000, 0xaa555500, 0xaaaa5500, 0x90909090, 0x94949494, 0xa4a4a4a4, 0xa9a59450, 0x2a0a4250,
    0xa5945040, 0x0a425054, 0xa5a5a500, 0x55a0a0a0, 0xa8a85454, 0x6a6a4040, 0xa4a45000, 0x1a1a0500,
    0x0050a4a4, 0xaaa59090, 0x14696914, 0x69691400, 0xa08585a0, 0xaa821414, 0x50a4a450, 0x6a5a0200,
    0xa9a58000, 0x5090a0a8, 0xa8a09050, 0x24242424, 0x00aa5500, 0x24924924, 0x24499224, 0x50a50a50,
    0x500aa550, 0xaaaa4444, 0x66660000, 0xa5a0a5a0, 0x50a050a0, 0x69286928, 0x44aaaa44, 0x66666600,
    0xaa444444, 0x54a854a8, 0x95809580, 0x96969600, 0xa85454a8, 0x80959580, 0xaa141414, 0x96960000,
    0xaaaa1414, 0xa05050a0, 0xa0a5a5a0, 0x96000000, 0x40804080, 0xa9a8a9a8, 0xaaaaaa44, 0x2a4a5254,
];
const ANCHOR2: [u8; 64] = [
    15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 2, 8, 2, 2, 8, 8, 15, 2, 8, 2, 2, 8, 8, 2, 2,
    15, 15, 6, 8, 2, 8, 15, 15, 2, 8, 2, 2, 2, 15, 15, 6, 6, 2, 6, 8, 15, 15, 2, 2, 15, 15, 15, 15, 15, 2, 2, 15,
];
const ANCHOR3A: [u8; 64] = [
    3, 3, 15, 15, 8, 3, 15, 15, 8, 8, 6, 6, 6, 5, 3, 3, 3, 3, 8, 15, 3, 3, 6, 10, 5, 8, 8, 6, 8, 5, 15, 15,
    8, 15, 3, 5, 6, 10, 8, 15, 15, 3, 15, 5, 15, 15, 15, 15, 3, 15, 5, 5, 5, 8, 5, 10, 5, 10, 8, 13, 15, 12, 3, 3,
];
const ANCHOR3B: [u8; 64] = [
    15, 8, 8, 3, 15, 15, 3, 8, 15, 15, 15, 15, 15, 15, 15, 8, 15, 8, 15, 3, 15, 8, 15, 8, 3, 15, 6, 10, 15, 15, 10, 8,
    15, 3, 15, 10, 10, 8, 9, 10, 6, 15, 8, 15, 3, 6, 6, 8, 15, 3, 15, 15, 15, 15, 15, 15, 15, 15, 15, 15, 3, 15, 15, 8,
];

/// Weights of the 2, 3 and 4 bit indices.
pub const W2: [i32; 4] = [0, 21, 43, 64];
pub const W3: [i32; 8] = [0, 9, 18, 27, 37, 46, 55, 64];
pub const W4: [i32; 16] = [0, 4, 9, 13, 17, 21, 26, 30, 34, 38, 43, 47, 51, 55, 60, 64];

/// subsets, partition, rotation and index-choice bits, colour and alpha bits, own and shared lowest bits, index bits, second index bits
const MODES: [[u32; 10]; 8] = [
    [3, 4, 0, 0, 4, 0, 1, 0, 3, 0], [2, 6, 0, 0, 6, 0, 0, 1, 3, 0], [3, 6, 0, 0, 5, 0, 0, 0, 2, 0], [2, 6, 0, 0, 7, 0, 1, 0, 2, 0],
    [1, 0, 2, 1, 5, 6, 0, 0, 2, 3], [1, 0, 2, 0, 7, 8, 0, 0, 2, 2], [1, 0, 0, 0, 7, 7, 1, 0, 4, 0], [2, 6, 0, 0, 5, 5, 1, 0, 2, 0],
];

fn weight(bits: u32, index: u32) -> i32 {
    match bits { 2 => W2[index as usize & 3], 3 => W3[index as usize & 7], _ => W4[index as usize & 15] }
}

fn bc7(b: &[u8]) -> Block {
    let mode = b[0].trailing_zeros() as usize;
    if mode >= 8 { return [[0; 4]; 16] }
    let mut raw = [0u8; 16];
    raw.copy_from_slice(&b[..16]);
    let mut left = u128::from_le_bytes(raw) >> (mode + 1);
    let mut take = |n: u32| { let v = (left & ((1u128 << n) - 1)) as u32; left >>= n; v };
    let [subsets, part, rot, choice, colour, alpha, own, shared, ib, ib2] = MODES[mode];
    let (part, rot, swap) = (take(part) as usize, take(rot), take(choice) == 1);
    let ends = 2 * subsets as usize;
    let mut e = [[0u32; 4]; 6];
    for ch in 0..3 { for end in &mut e[..ends] { end[ch] = take(colour); } }
    for end in &mut e[..ends] { end[3] = take(alpha); }
    if own == 1 { for end in &mut e[..ends] { let p = take(1); for v in end { *v = *v << 1 | p; } } }
    if shared == 1 { for pair in e[..ends].chunks_mut(2) { let p = take(1); for end in pair { for v in end { *v = *v << 1 | p; } } } }
    let (cb, ab) = (colour + own + shared, alpha + own);
    for end in &mut e[..ends] {
        for v in &mut end[..3] { *v = *v << (8 - cb) | *v >> (2 * cb - 8); }
        end[3] = if alpha > 0 { end[3] << (8 - ab) | end[3] >> (2 * ab - 8) } else { 255 };
    }
    let subset = |k: usize| match subsets { 1 => 0, 2 => usize::from(PART2[part] >> k & 1), _ => (PART3[part] >> (2 * k) & 3) as usize };
    let short = |k: usize| k == 0 || match subsets {
        1 => false, 2 => k == usize::from(ANCHOR2[part]), _ => k == usize::from(ANCHOR3A[part]) || k == usize::from(ANCHOR3B[part]),
    };
    let first: [i32; 16] = std::array::from_fn(|k| weight(ib, take(ib - u32::from(short(k)))));
    let (mut wc, mut wa) = (first, first);
    if ib2 > 0 {
        let second = std::array::from_fn(|k| weight(ib2, take(ib2 - u32::from(k == 0))));
        if swap { wc = second } else { wa = second }
    }
    std::array::from_fn(|k| {
        let (p, q) = (e[2 * subset(k)], e[2 * subset(k) + 1]);
        let mut px: [u8; 4] = std::array::from_fn(|ch| {
            let w = if ch == 3 { wa[k] } else { wc[k] };
            (((64 - w) * p[ch] as i32 + w * q[ch] as i32 + 32) >> 6) as u8
        });
        if rot > 0 { px.swap(3, rot as usize - 1); }
        px
    })
}
