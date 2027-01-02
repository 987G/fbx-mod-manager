//! The game's own file worked out from the one a mod of ours made of it, for whoever no longer has the original. Nothing of the
//! game is in here: counts, sizes, places and md5s. The caller compares the md5 of the result; a wrong one is never used.
//! The two animation files: found and proven by Pitching++ (2026-12-29), the others add rows or pictures that can be taken out.

use std::fs::{self, File};
use std::io::{BufReader, BufWriter, Read, Write};
use std::path::Path;

use crate::{Res, at, motions};

pub(crate) struct Known { pub rel: &'static str, pub original: &'static str, pub size: u64, pub put: &'static str, how: How }
#[derive(Clone, Copy)]
enum How { Clips, Styles, Names, Rows, /** how many of the pictures are ours */ Pictures(usize) }

const fn known(rel: &'static str, original: &'static str, size: u64, put: &'static str, how: How) -> Known { Known { rel, original, size, put, how } }
const CORE: &str = "PS4/ANIMATION/MLBPITCHINGCORE.XBN";
const BBS: &str = "PS4/ANIMATION/PITCHERSTREAM.BBS";
/// Every file that a public version ever put in and that can be turned back. Rosters can't: they write over values.
pub(crate) const KNOWN: [Known; 13] = [
    known(CORE, "f657e1fcdfff2d577f4cc277e0d4190f", 583_203_504, "d2cd98e1b52e60c796c0ccb9356734f8", How::Clips),
    known(BBS, "3b1fdad83d3e90299a58d7eeca637518", 1_511_288, "e1eb505f803f8fa3d79a271fb82e7e00", How::Styles),
    known(CORE, "f657e1fcdfff2d577f4cc277e0d4190f", 581_755_696, "914299db7f06ea518dad8eaa569a1746", How::Clips),
    known(BBS, "3b1fdad83d3e90299a58d7eeca637518", 1_511_288, "0dae628817cd64f23e2919c95bc578ef", How::Styles),
    // the real pitching motions 3
    known(CORE, "f657e1fcdfff2d577f4cc277e0d4190f", 583_442_464, "f702390888c5f106955532585ee84101", How::Clips),
    known(BBS, "3b1fdad83d3e90299a58d7eeca637518", 1_511_288, "9e3d665ca69bddeeab372fd5e27f02f9", How::Styles),
    known(CORE, "f657e1fcdfff2d577f4cc277e0d4190f", 583_442_464, "0b34c73ef838ffb2f9438fda7ab7cf9e", How::Clips),
    known("FRONTEND/CREATEPLAYER/CREATEPLAYERANIMDEFNS.XML", "37a6a9bfe5ce73af9e22abd58109f1ff", 308_774, "2b2c62fd0236d43a1e0015692ab747f5", How::Names),
    known("FRONTEND/RTTS/INVENTORYDATA.XML", "5a03d941a39ae8c5bab510b00b7ec723", 165_651, "7ad0027b92b76e0c6d6cb4214ba757c3", How::Rows),
    known("FRONTEND/RTTS/INVQUANTITYDATA.XML", "958299b2363563db3289c29cfd3d571f", 19_695, "af46bc93bceeebf269550243f0dbdb84", How::Rows),
    known("PS5/LIVECONTENT/LIVE.TEX", "e426c1b726063e1d61929d15d4c89520", 1_342_785_168, "e07d428a4f0b3ffa95481b48d4ca34b4", How::Pictures(56)),
    // since 0.7.0 with a picture of each piece
    known("FRONTEND/RTTS/INVENTORYDATA.XML", "5a03d941a39ae8c5bab510b00b7ec723", 164_676, "2aed7f67ef310fbe33aaecd2b5e01803", How::Rows),
    known("PS5/LIVECONTENT/LIVE.TEX", "e426c1b726063e1d61929d15d4c89520", 1_460_120_880, "fb8d440c2db5bd8c49daa11f53bacaa9", How::Pictures(503)),
];

const ODD: &str = "The file has another form than this version knows. Nothing was changed.";
/// A piece of the file; a place that leads out of it is a broken file and nothing else.
fn cut(b: &[u8], at: usize, n: usize) -> Res<&[u8]> { Ok(at.checked_add(n).and_then(|end| b.get(at..end)).ok_or(ODD)?) }
fn after(at: usize, step: usize, n: usize) -> Res<usize> { Ok(step.checked_mul(n).and_then(|more| at.checked_add(more)).ok_or(ODD)?) }
fn number(b: &[u8], at: usize) -> Res<u32> { Ok(u32::from_le_bytes(cut(b, at, 4)?.try_into().map_err(|_| ODD)?)) }
fn long(b: &[u8], at: usize) -> Res<u64> { Ok(u64::from_le_bytes(cut(b, at, 8)?.try_into().map_err(|_| ODD)?)) }
fn put(b: &mut [u8], at: usize, n: u32) { b[at..at + 4].copy_from_slice(&n.to_le_bytes()); }
fn small(n: usize) -> Res<u32> { u32::try_from(n).map_err(|_| ODD.into()) }

/// Writes the original that belongs to `from` into `to`.
pub(crate) fn undo(file: &Known, from: &Path, to: &Path) -> Res<()> {
    let whole = || at(fs::read(from), "read", from);
    let made = match file.how {
        How::Clips => return clips(from, to),
        How::Pictures(ours) => return pictures(from, to, ours),
        How::Styles => styles(&whole()?)?,
        How::Names => without(&whole()?, |line| line.trim_ascii_end().ends_with(b"<!-- Pitching++ -->")),
        How::Rows => without(&whole()?, ours),
    };
    at(fs::write(to, made), "write", to)
}

fn without(b: &[u8], out: impl Fn(&[u8]) -> bool) -> Vec<u8> { b.split_inclusive(|c| *c == b'\n').filter(|line| !out(line)).flatten().copied().collect() }
/// An item with a number of the equipment mod: those begin at 800,000, the game's own lie far below.
fn ours(line: &[u8]) -> bool {
    let Ok(line) = std::str::from_utf8(line) else { return false };
    line.starts_with("\t\t<item ") && line.split(" id=\"").nth(1).and_then(|rest| rest.split('"').next()?.parse::<u32>().ok()).is_some_and(|id| id >= 800_000)
}

/// Copies `n` bytes and tells how far it is.
fn on(from: &mut impl Read, to: &mut impl Write, n: u64, path: &Path) -> Res<()> {
    let (mut left, mut b) = (n, vec![0u8; 4 << 20]);
    while left > 0 {
        let part = usize::try_from(left).unwrap_or(usize::MAX).min(b.len());
        at(from.read_exact(&mut b[..part]), "read", path)?;
        at(to.write_all(&b[..part]), "write", path)?;
        left -= part as u64;
        #[allow(clippy::cast_precision_loss)]
        motions::step("Restoring the game's own files", 1.0 - left as f64 / n as f64);
    }
    Ok(())
}
fn piece(from: &mut impl Read, n: usize, path: &Path) -> Res<Vec<u8>> { let mut b = vec![0u8; n]; at(from.read_exact(&mut b), "read", path)?; Ok(b) }
fn done(out: BufWriter<File>, to: &Path) -> Res<()> { let file = at(out.into_inner().map_err(std::io::IntoInnerError::into_error), "write", to)?; at(file.sync_all(), "write", to) }

/// Head of 0x30 (number of clips at 4) | for each clip size and position | for each 8 bytes | the clips. Ours lie behind the game's.
fn clips(from: &Path, to: &Path) -> Res<()> {
    const GAMES: usize = 20_955;
    const SIZE: u64 = 306_626_144;
    let mut file = BufReader::with_capacity(1 << 20, at(File::open(from), "read", from)?);
    let mut head = piece(&mut file, 0x30, from)?;
    let more = (number(&head, 4)? as usize).checked_sub(GAMES).filter(|n| (1..100_000).contains(n)).ok_or(ODD)?;
    let mut places = piece(&mut file, 8 * GAMES, from)?;
    piece(&mut file, 8 * more, from)?;
    let second = piece(&mut file, 8 * GAMES, from)?;
    piece(&mut file, 8 * more, from)?;
    let moved = small(16 * more)?;
    for i in 0..GAMES {
        // an empty place keeps its number
        if number(&places, 8 * i)? != 0 { let new = number(&places, 8 * i + 4)?.checked_sub(moved).ok_or(ODD)?; put(&mut places, 8 * i + 4, new); }
    }
    put(&mut head, 4, small(GAMES)?);
    let mut out = BufWriter::with_capacity(1 << 20, at(File::create(to), "write", to)?);
    for b in [&head, &places, &second] { at(out.write_all(b), "write", to)?; }
    on(&mut file, &mut out, SIZE - 0x30 - 16 * GAMES as u64, from)?;
    done(out, to)
}

/// Head of 0x20 | for each style 0x28 with the way to its entries | per style its entries of 0x18, then their lists | the last table.
/// The game writes the blocks without gaps, ours are rounded up; and ours have numbers from 25,000 on, with eight of the game's.
fn styles(b: &[u8]) -> Res<Vec<u8>> {
    const GAMES: [u64; 8] = [25346, 25351, 25352, 25359, 25439, 25440, 25441, 25442];
    let place = |n: u64| usize::try_from(n).map_err(|_| ODD.to_string());
    let (n, off, m, last) = (number(b, 0)? as usize, place(long(b, 8)?)?, number(b, 0x10)?, place(long(b, 0x18)?)?);
    let mut kept = Vec::new();
    for i in 0..n {
        let here = after(off, 0x28, i)?;
        let (way, count, name) = (place(long(b, after(here, 8, 1)?)?)?, number(b, after(here, 0x10, 1)?)? as usize, long(b, after(here, 0x20, 1)?)?);
        if (25_000..32_000).contains(&name) && !GAMES.contains(&name) { continue }
        let mut entries = Vec::new();
        for j in 0..count {
            let entry = after(here.checked_add(way).ok_or(ODD)?, 0x18, j)?;
            let (many, to_list) = (number(b, entry)? as usize, place(long(b, after(entry, 8, 1)?)?)?);
            let start = entry.checked_add(to_list).ok_or(ODD)?;
            entries.push((long(b, after(entry, 0x10, 1)?)?, cut(b, start, 2 * many)?));
        }
        kept.push((name, entries));
    }
    let (mut head, mut body, mut at) = (Vec::new(), Vec::new(), 0x20 + 0x28 * kept.len());
    for (i, (name, entries)) in kept.iter().enumerate() {
        let way = (at - (0x20 + 0x28 * i)) as u64;
        let count = small(entries.len())?;
        for part in [&0u64.to_le_bytes()[..], &way.to_le_bytes(), &count.to_le_bytes(), &count.to_le_bytes(), &way.to_le_bytes(), &name.to_le_bytes()] { head.extend_from_slice(part); }
        let (from, mut lists) = (at, at + 0x18 * entries.len());
        for (j, (key, list)) in entries.iter().enumerate() {
            let many = small(list.len() / 2)?;
            for part in [&many.to_le_bytes()[..], &many.to_le_bytes(), &((lists - (from + 0x18 * j)) as u64).to_le_bytes(), &key.to_le_bytes()] { body.extend_from_slice(part); }
            lists += list.len();
        }
        for (_, list) in entries { body.extend_from_slice(list); }
        at = lists;
    }
    let styles = small(kept.len())?;
    let mut out = Vec::with_capacity(at + 4 * m as usize);
    for part in [&styles.to_le_bytes()[..], &styles.to_le_bytes(), &0x20u64.to_le_bytes(), &m.to_le_bytes(), &m.to_le_bytes(), &(at as u64).to_le_bytes(), &head, &body, cut(b, last, 4 * m as usize)?] { out.extend_from_slice(part); }
    Ok(out)
}

/// As equipment.rs puts them together: head, table, our entries, the rest, the old pictures, ours, 32 empty bytes for each.
fn pictures(from: &Path, to: &Path, ours: usize) -> Res<()> {
    const ENTRY: usize = 320;
    const ICON: usize = 1 << 18;
    let mut file = BufReader::with_capacity(1 << 20, at(File::open(from), "read", from)?);
    let mut head = piece(&mut file, 48, from)?;
    let less = |at: usize, n: usize| -> Res<u32> { number(&head, at)?.checked_sub(small(n)?).ok_or_else(|| ODD.into()) };
    let (stored, raw, count, gap) = (less(12, ours * ICON)?, less(16, ours * ICON)?, less(20, ours)?, number(&head, 24)? as usize);
    for (at, n) in [(12, stored), (16, raw), (20, count)] { put(&mut head, at, n); }
    let count = count as usize;
    if count > 100_000 || gap > 1 << 24 { return Err(ODD.into()) }
    let mut table = piece(&mut file, count * ENTRY, from)?;
    for entry in table.chunks_exact_mut(ENTRY) { let place = number(entry, 0x124)?.checked_sub(small(ours * ENTRY)?).ok_or(ODD)?; put(entry, 0x124, place); }
    piece(&mut file, ours * ENTRY, from)?;
    let mut out = BufWriter::with_capacity(1 << 20, at(File::create(to), "write", to)?);
    for b in [&head, &table] { at(out.write_all(b), "write", to)?; }
    on(&mut file, &mut out, (gap + stored as usize) as u64, from)?;
    at(out.write_all(&vec![0u8; 32 * count]), "write", to)?;
    done(out, to)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rows_and_names() {
        let list = b"<items>\r\n\t\t<item brand_id=\"1\" description=\"Bat\" id=\"44\" name=\"a\"/>\r\n\t\t<item brand_id=\"1\" description=\"Bat\" id=\"800001\" name=\" id=\"/>\r\n\t</items>";
        assert_eq!(without(list, ours), b"<items>\r\n\t\t<item brand_id=\"1\" description=\"Bat\" id=\"44\" name=\"a\"/>\r\n\t</items>");
        assert_eq!(without(b"a\r\nb <!-- Pitching++ -->\r\nc", |line| line.trim_ascii_end().ends_with(b"<!-- Pitching++ -->")), b"a\r\nc");
        assert!(styles(b"too short").is_err() && styles(&[255u8; 64]).is_err());
    }
}
