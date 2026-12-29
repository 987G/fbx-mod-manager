//! Code mods: `code.json` names places in FastballX's converted program (mlb26.exe) with the bytes before and after.
//!
//! Whether such a mod is on is read from the program itself each time, and "off" writes the old bytes back instead of a
//! saved program: FastballX writes the resolution into the same file, and a repair or update builds it anew.
//!
//! `old` may also be only a checksum, "fnv64:<16 hex digits>", for numbers of the game that a mod does not carry along.
//! The bytes are then taken from the player's own program and kept in `originals/program` before the change.

use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use serde::Deserialize;

use crate::{Mode, Res, at, beside, read_json};

const EXE: &str = "mlb26.exe";
/// The game's own program, from which FastballX makes the other one. What lies at a place there lies this much further on here.
const GAME: &str = "eboot.bin";
const FURTHER: u64 = 0x6980;

#[derive(Deserialize)]
struct Patch {
    name: String,
    rva: u32,
    old: String,
    new: String,
}

#[derive(Deserialize)]
struct Doc {
    exe: String,
    patches: Vec<Patch>,
}

enum Old {
    Bytes(Vec<u8>),
    Sum(u64),
}

/// One checked place: what was there and `new` are equally long.
pub struct Place {
    name: String,
    rva: u32,
    old: Old,
    new: Vec<u8>,
}

impl Place {
    fn range(&self) -> std::ops::Range<u64> {
        let start = u64::from(self.rva);
        start..start + self.new.len() as u64
    }
    fn is_old(&self, bytes: &[u8]) -> bool {
        match &self.old {
            Old::Bytes(old) => old == bytes,
            Old::Sum(sum) => fnv64(bytes) == *sum,
        }
    }
    /// Where the player's own bytes of this place are kept.
    fn kept(&self, folder: &Path) -> PathBuf {
        let sum = if let Old::Sum(sum) = self.old { sum } else { 0 };
        folder.join(format!("{:08x}-{sum:016x}.bin", self.rva))
    }
    /// The bytes that were here before the mod.
    fn before(&self, folder: &Path) -> Res<Vec<u8>> {
        if let Old::Bytes(old) = &self.old {
            return Ok(old.clone());
        }
        fs::read(self.kept(folder)).ok().filter(|b| b.len() == self.new.len() && self.is_old(b)).ok_or_else(|| {
            format!("The old bytes of \"{}\" are not in the originals folder any more. Nothing was changed. \
                     Tools > Repair in FastballX builds the program anew, without any code mods.", self.name)
        })
    }
    /// The same when the originals folder has lost them, perhaps with a manager's folder that was deleted: out of the game's
    /// own program. The checksum says whether they are the right ones.
    fn before_or_game(&self, folder: &Path, game: Option<&Path>) -> Res<Vec<u8>> {
        self.before(folder).or_else(|e| {
            let read = || -> Option<Vec<u8>> {
                let mut file = File::open(game?.join(GAME)).ok()?;
                let mut bytes = vec![0; self.new.len()];
                file.seek(SeekFrom::Start(u64::from(self.rva) + FURTHER)).ok()?;
                file.read_exact(&mut bytes).ok()?;
                self.is_old(&bytes).then_some(bytes)
            };
            read().ok_or(e)
        })
    }
    /// Keeps the bytes that are here now, before they are changed.
    fn keep(&self, folder: &Path, now: &[u8]) -> Res<()> {
        if matches!(self.old, Old::Bytes(_)) || self.before(folder).is_ok() {
            return Ok(());
        }
        at(fs::create_dir_all(folder), "make", folder)?;
        let (target, part) = (self.kept(folder), beside(&self.kept(folder)));
        at(fs::write(&part, now).and_then(|()| fs::rename(&part, &target)), "write", &target)?;
        self.before(folder).map(|_| ())
    }
}

pub(crate) fn fnv64(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325, |sum, b| (sum ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3))
}

fn hex(text: &str) -> Option<Vec<u8>> {
    if text.is_empty() || !text.len().is_multiple_of(2) || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

pub fn overlap(a: &[Place], b: &[Place]) -> bool {
    a.iter().any(|x| b.iter().any(|y| x.range().start < y.range().end && y.range().start < x.range().end))
}

/// The places of a mod's code.json; none when it has no such file.
pub fn read(path: &Path) -> Res<Vec<Place>> {
    if !path.is_file() {
        return Ok(Vec::new());
    }
    places(read_json(path)?, &path.display().to_string())
}

/// The places in a text of the same form, for what this program brings itself.
pub fn parse(text: &str, called: &str) -> Res<Vec<Place>> {
    places(serde_json::from_str(text).map_err(|e| format!("{called}: {e}"))?, called)
}

fn places(doc: Doc, called: &str) -> Res<Vec<Place>> {
    let wrong = |what: &str| format!("{called} is not right: {what}");
    if doc.exe != EXE {
        return Err(wrong(&format!("it is for {}, not {EXE}", doc.exe)));
    }
    let mut out: Vec<Place> = Vec::new();
    for p in doc.patches {
        let old = match p.old.strip_prefix("fnv64:") {
            Some(sum) => (sum.len() == 16 && sum.bytes().all(|b| b.is_ascii_hexdigit())).then(|| u64::from_str_radix(sum, 16).ok()).flatten().map(Old::Sum),
            None => hex(&p.old).map(Old::Bytes),
        };
        let (Some(old), Some(new)) = (old, hex(&p.new)) else { return Err(wrong(&format!("the bytes of {}", p.name))) };
        let place = [Place { name: p.name, rva: p.rva, old, new }];
        if matches!(&place[0].old, Old::Bytes(old) if old.len() != place[0].new.len()) || place[0].is_old(&place[0].new) {
            return Err(wrong(&format!("the bytes of {}", place[0].name)));
        }
        if overlap(&out, &place) {
            return Err(wrong(&format!("{} touches another of its places", place[0].name)));
        }
        out.extend(place);
    }
    if out.is_empty() { Err(wrong("it names no places")) } else { Ok(out) }
}

/// Where each place is in the file, by the program's section table. The size in the file counts, not the one in
/// memory: mods also use the unused rest of a section.
fn offsets(file: &mut File, places: &[Place]) -> Option<Vec<u64>> {
    let mut head = Vec::new();
    file.seek(SeekFrom::Start(0)).ok()?;
    file.take(1 << 16).read_to_end(&mut head).ok()?;
    let u16_at = |i: usize| Some(usize::from(u16::from_le_bytes(head.get(i..i + 2)?.try_into().ok()?)));
    let u32_at = |i: usize| Some(u32::from_le_bytes(head.get(i..i + 4)?.try_into().ok()?));
    let pe = u32_at(0x3c)? as usize;
    if head.get(..2)? != b"MZ" || head.get(pe..pe + 4)? != b"PE\0\0" {
        return None;
    }
    let (count, first) = (u16_at(pe + 6)?, pe + 24 + u16_at(pe + 20)?);
    let mut sections = Vec::new();
    for i in 0..count {
        let row = first + i * 40;
        sections.push((u64::from(u32_at(row + 12)?), u64::from(u32_at(row + 16)?), u64::from(u32_at(row + 20)?)));
    }
    places.iter().map(|place| {
        let r = place.range();
        sections.iter().find(|(va, size, _)| r.start >= *va && r.end <= va + size).map(|(va, _, raw)| raw + r.start - va)
    }).collect()
}

/// What the program holds at every place: the old bytes, the new ones, or neither.
fn compare(file: &mut File, places: &[Place]) -> Option<Vec<(u64, Mode)>> {
    let offsets = offsets(file, places)?;
    places.iter().zip(offsets).map(|(place, offset)| {
        let mut now = vec![0; place.new.len()];
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.read_exact(&mut now).ok()?;
        let mode = if now == place.new { Mode::On } else if place.is_old(&now) { Mode::Off } else { Mode::Foreign };
        Some((offset, mode))
    }).collect()
}

fn together(found: &[(u64, Mode)]) -> Mode {
    let has = |mode| found.iter().any(|(_, m)| *m == mode);
    match (has(Mode::Foreign), has(Mode::On), has(Mode::Off)) {
        (true, ..) => Mode::Foreign,
        (_, true, true) => Mode::Partly,
        (_, true, _) => Mode::On,
        _ => Mode::Off,
    }
}

/// `folder` is FastballX's game folder. Without a built program every code mod is off.
pub fn mode(folder: &Path, places: &[Place]) -> Res<Mode> {
    let path = folder.join(EXE);
    if !path.exists() {
        return Ok(Mode::Off);
    }
    let mut file = at(File::open(&path), "read", &path)?;
    Ok(compare(&mut file, places).map_or(Mode::Foreign, |found| together(&found)))
}

/// Writes the new or the old bytes. `held` is the open program from `hold_game_closed`, so the game cannot start
/// meanwhile; `originals` is where bytes the mod does not know itself are kept. The whole program is written beside the old one and swapped in, so a power cut leaves one of the two.
pub fn switch(folder: &Path, originals: &Path, game: Option<&Path>, held: Option<File>, places: &[Place], on: bool) -> Res<usize> {
    let path = folder.join(EXE);
    let mut file = held.ok_or("FastballX has not built the game yet. Open FastballX once and let it do that.")?;
    let found = compare(&mut file, places).ok_or("The game's program is not built the way this mod expects. Nothing was changed.")?;
    if let Some(i) = found.iter().position(|(_, mode)| *mode == Mode::Foreign) {
        return Err(format!(
            "The game's program holds something else at \"{}\": another version of this mod, of the game or of FastballX. \
             Nothing was changed. Tools > Repair in FastballX builds the program anew, without any code mods.",
            places[i].name
        ));
    }
    let mut image = Vec::new();
    at(file.seek(SeekFrom::Start(0)), "read", &path)?;
    at(file.read_to_end(&mut image), "read", &path)?;
    let mut count = 0;
    for (place, (offset, now)) in places.iter().zip(&found) {
        if (*now == Mode::On) != on {
            let start = *offset as usize;
            let here = &mut image[start..start + place.new.len()];
            if on {
                place.keep(originals, here)?;
                here.copy_from_slice(&place.new);
            } else {
                here.copy_from_slice(&place.before_or_game(originals, game)?);
            }
            count += 1;
        }
    }
    if count == 0 {
        return Ok(0);
    }
    let part = beside(&path);
    let write = || -> Res<()> {
        let mut new = at(OpenOptions::new().read(true).write(true).create(true).truncate(true).open(&part), "write", &part)?;
        at(new.write_all(&image).and_then(|()| new.sync_all()), "write", &part)?;
        let mut back = Vec::with_capacity(image.len());
        at(new.seek(SeekFrom::Start(0)).and_then(|_| new.read_to_end(&mut back)), "read", &part)?;
        drop(new);
        if back != image {
            return Err("The new program came out wrong. Nothing was changed.".into());
        }
        at(fs::rename(&part, &path), "replace", &path)
    };
    write().inspect_err(|_| drop(fs::remove_file(&part)))?;
    let want = if on { Mode::On } else { Mode::Off };
    if mode(folder, places)? != want {
        return Err("The program did not arrive as it should. Tools > Repair in FastballX builds it anew.".into());
    }
    Ok(count)
}
