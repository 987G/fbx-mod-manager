//! Reads the game's texture banks (TX12PS5). Only the table stays in memory; a texture is read when it is needed.
//!
//! Head of 48 bytes: "TX12PS5\0", u32 count at 20. Then one entry of 320 bytes for each texture:
//!   0x00 name[64]; 0x50 u32 size, u16 width, u16 height of the largest picture; 0xc0 u32 length of the first piece, u32 its packed length;
//!   0xd0 not 0 = the piece is packed with LZ4; 0x124 u32 where the piece begins in the file; 0x12c the format.
//! The first piece is the largest picture alone or, for small textures, all sizes with the largest LAST: its end is right in both cases.
//! A picture lies in tiles of 256 bytes, row by row.

use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};

use super::bcn::Format;
use super::Res;

const ENTRY: usize = 320;
/// Largest picture and piece that are read. The game's own are far smaller (2048x2048).
const PIXELS: usize = 2048 * 2048;
const PIECE: usize = 16 << 20;

#[derive(Clone, Copy)]
struct Entry { width: usize, height: usize, raw: u32, packed: u32, lz4: bool, at: u32, format: Option<Format> }

pub struct Bank { path: PathBuf, size: u64, entries: HashMap<String, Entry> }

/// A decoded picture, each value 0 to 1. `mask`: it has one channel only.
pub struct Texture { pub width: usize, pub height: usize, pub px: Vec<[f32; 4]>, pub mask: bool }

pub fn word(b: &[u8], at: usize) -> Option<u32> { Some(u32::from_le_bytes(b.get(at..at.checked_add(4)?)?.try_into().ok()?)) }
pub fn half(b: &[u8], at: usize) -> Option<u16> { Some(u16::from_le_bytes(b.get(at..at.checked_add(2)?)?.try_into().ok()?)) }

fn said<T>(r: std::io::Result<T>, path: &Path) -> Res<T> { r.map_err(|e| format!("Could not read {}: {e}", path.display())) }

impl Bank {
    pub fn open(path: &Path) -> Res<Bank> {
        let odd = || format!("{} has another form than this version knows.", path.display());
        let mut file = said(File::open(path), path)?;
        let size = said(file.metadata(), path)?.len();
        let mut head = [0u8; 48];
        said(file.read_exact(&mut head), path)?;
        let count = word(&head, 20).ok_or_else(odd)? as usize;
        if head[..8] != *b"TX12PS5\0" || (count as u64) * ENTRY as u64 + 48 > size || count > 100_000 { return Err(odd()) }
        let mut table = vec![0u8; count * ENTRY];
        said(file.read_exact(&mut table), path)?;
        let mut entries = HashMap::new();
        for e in table.chunks_exact(ENTRY) {
            let name = String::from_utf8_lossy(e[..64].split(|b| *b == 0).next().unwrap_or(&[])).to_lowercase();
            let short = |at| usize::from(half(e, at).unwrap_or(0));
            let long = |at| word(e, at).unwrap_or(0);
            let format = match e[0x12c] { 6 | 7 => Some(Format::Bc3), 13 => Some(Format::Bc1), 19 => Some(Format::Bc4), 22 => Some(Format::Bc7), _ => None };
            entries.insert(name, Entry { width: short(0x54), height: short(0x56), raw: long(0xc0), packed: long(0xc4), lz4: e[0xd0] != 0, at: long(0x124), format });
        }
        Ok(Bank { path: path.into(), size, entries })
    }

    pub fn names(&self) -> impl Iterator<Item = &str> { self.entries.keys().map(String::as_str) }

    /// The largest picture of a texture; None when the bank has none of this name (in small letters) or in a form we do not read.
    pub fn texture(&self, name: &str) -> Res<Option<Texture>> {
        let Some(e) = self.entries.get(name) else { return Ok(None) };
        let (Some(format), true) = (e.format, e.width > 0 && e.height > 0) else { return Ok(None) };
        let bad = || format!("The texture {name} in {} is damaged.", self.path.display());
        let bytes = format.block_bytes();
        let (wide, high) = (e.width.div_ceil(4), e.height.div_ceil(4));
        // a tile of 256 bytes: 4x4 blocks of 16 bytes, or 8x4 of 8
        let across = if bytes == 16 { 4 } else { 8 };
        let row = wide.div_ceil(across);
        let need = row * high.div_ceil(4) * 256;
        let (raw, stored) = (e.raw as usize, if e.lz4 { e.packed as usize } else { e.raw as usize });
        if e.width * e.height > PIXELS || raw > PIECE || stored > PIECE || raw < need || u64::from(e.at) + stored as u64 > self.size { return Err(bad()) }
        let mut file = said(File::open(&self.path), &self.path)?;
        said(file.seek(SeekFrom::Start(e.at.into())), &self.path)?;
        let mut piece = vec![0u8; stored];
        said(file.read_exact(&mut piece), &self.path)?;
        if e.lz4 { piece = unpack(&piece, raw).ok_or_else(bad)?; }
        let data = &piece[raw - need..];
        let mut px = vec![[0f32; 4]; e.width * e.height];
        for y in 0..high {
            for x in 0..wide {
                let inner = if bytes == 16 { y & 3 | (x & 3) << 2 } else { x & 1 | (y & 3) << 1 | (x >> 1 & 3) << 3 };
                let at = (y / 4 * row + x / across) * 256 + inner * bytes;
                for (k, texel) in format.decode(&data[at..at + bytes]).iter().enumerate() {
                    let (tx, ty) = (4 * x + k % 4, 4 * y + k / 4);
                    if tx < e.width && ty < e.height { px[ty * e.width + tx] = texel.map(|v| f32::from(v) / 255.0); }
                }
            }
        }
        Ok(Some(Texture { width: e.width, height: e.height, px, mask: format == Format::Bc4 }))
    }
}

/// One LZ4 block of a known length; None when it is damaged.
fn unpack(src: &[u8], size: usize) -> Option<Vec<u8>> {
    let (mut out, mut i) = (Vec::with_capacity(size), 0);
    let long = |i: &mut usize, start: usize| -> Option<usize> {
        let mut n = start;
        if start == 15 { loop { let b = *src.get(*i)?; *i += 1; n += usize::from(b); if b != 255 { break } } }
        Some(n)
    };
    loop {
        let token = usize::from(*src.get(i)?);
        i += 1;
        let n = long(&mut i, token >> 4)?;
        let plain = src.get(i..i.checked_add(n)?)?;
        if out.len() + n > size { return None }
        out.extend_from_slice(plain);
        i += n;
        if i == src.len() { return (out.len() == size).then_some(out) }
        let back = usize::from(half(src, i)?);
        i += 2;
        let n = long(&mut i, token & 15)? + 4;
        if back == 0 || back > out.len() || out.len() + n > size { return None }
        for _ in 0..n { out.push(out[out.len() - back]); }
    }
}

#[cfg(test)]
mod tests {
    use super::unpack;

    #[test]
    fn lz4() {
        assert_eq!(unpack(&[0x32, b'a', b'b', b'c', 3, 0, 0x10, b'z'], 10).as_deref(), Some(&b"abcabcabcz"[..]));
        assert_eq!(unpack(&[0x32, b'a', b'b', b'c', 9, 0, 0x10, b'z'], 10), None);
        assert_eq!(unpack(&[0xf0, 255, 255], 10), None);
        assert_eq!(unpack(&[], 10), None);
    }
}
