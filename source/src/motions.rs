//! The real motions of the pitchers: a file of its own beside the manager. It holds only what differs from the player's own
//! game files; the finished files are built here, checked, and kept in `motions`. From there they go in and out of the game
//! with the part they belong to (parts.rs), as any file of a part does.
//!
//! The pack: "FBXMOT1\n", the length of the head (4 bytes, little end first), the head (JSON), the blocks. A finished file is a
//! list of steps in its own order: [offset, n] copies n bytes of the original from there, [-1, n] takes the next n bytes of
//! what is packed. What is packed is one stream over all files, cut into zlib blocks. A block can be sorted (1): rows of four
//! 16-bit values, each less the one above it, then all first bytes, all second bytes and so on; what is left over behind.

use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};

use crate::{Loader, Res, at, read_json, report, sum, write_text};

const MAGIC: &[u8; 8] = b"FBXMOT1\n";
const LIST: &str = "motions.json";
/// The only files a pack may bring: these two of the game, and the library's own.
const GAME: [&str; 2] = ["PS4/ANIMATION/MLBPITCHINGCORE.XBN", "PS4/ANIMATION/PITCHERSTREAM.BBS"];
const OWN: &str = "PITCHERSLIDE.XBN";
/// The player editor's list of deliveries. With ours in it the editor shows a pitcher's own motion by name; without it "Generic
/// Windup 1". A pack may bring it, and for the first pack it is in here, a small pack of its own.
const NAMES: &str = "FRONTEND/CREATEPLAYER/CREATEPLAYERANIMDEFNS.XML";
/// The tables of deliveries that the list of names in this program belongs to: real pitching motions 2 and 3.
const NAMED: [&str; 2] = ["e1eb505f803f8fa3d79a271fb82e7e00", "9e3d665ca69bddeeab372fd5e27f02f9"];
const NAMES_PACK: &[u8] = include_bytes!("names.fbxmotions");
/// The finished table of deliveries of the first pack. Its first clips lay where the game's own update file covers them.
const FAULTY: &str = "0dae628817cd64f23e2919c95bc578ef";
const FAULT: &str = "This file of real motions has a fault: some pitchers never throw with it. Download the new one.";
/// The game's update file for the clips, as version 01.018 has it. It lies over the big file, and the packs are made around it.
/// It is only looked at, never changed.
const OVER: (&str, u64, &str) = ("PS4/ANIMATION/MLBPITCHINGCORE_PATCH.XBN", 2_608_080, "751b180e0dedb18fde8502e561bbcf1b");
/// The size of the originals in version 01.018.
const ORIGINAL: [(&str, u64); 2] = [(GAME[0], 306_626_144), (GAME[1], 679_520)];
const ORIGINAL_MD5: [&str; 2] = ["f657e1fcdfff2d577f4cc277e0d4190f", "3b1fdad83d3e90299a58d7eeca637518"];
/// For the library, in its folder: the pack's version, then for each file its path, the sizes of the original and of the
/// finished one, the md5, and four stretches of 64 KB (offset:FNV-1a), with tabs between.
const MARKS: &str = "motions.txt";
const STRETCH: u64 = 64 << 10;
const HEAD: u32 = 64 << 20;
const BLOCK: usize = 16 << 20;
/// Left free on the disk after everything.
const SPARE: u64 = 300 << 20;

#[derive(Clone, Debug, Deserialize, PartialEq, Serialize)]
pub struct Print {
    pub size: u64,
    pub md5: String,
}

#[derive(Deserialize)]
struct Item {
    path: String,
    /// None: built from what is packed, and from a finished file before it (`from`) if there is one.
    original: Option<Print>,
    #[serde(default)]
    from: Option<String>,
    finished: Print,
    steps: Vec<(i64, u64)>,
}

#[derive(Deserialize)]
struct Head {
    version: String,
    part: String,
    files: Vec<Item>,
    /// The numbers of the deliveries whose motion is the game's own, for the library.
    #[serde(default)]
    game: Vec<u32>,
    /// Only for the editor's list by itself: the md5 of the finished table of deliveries that it belongs to.
    #[serde(default)]
    table: Option<String>,
    /// Packed and unpacked length of each block, and whether it is sorted.
    blocks: Vec<(u64, u64, u8)>,
}

/// What lies in the folder `motions`.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub(crate) struct Built {
    pub version: String,
    /// The part they belong to.
    pub part: String,
    pub files: Vec<(String, Print)>,
    #[serde(default)]
    pub game: Vec<u32>,
}

/// For the page.
#[derive(Debug, Serialize)]
pub struct Shown {
    /// "none", "there" (built, their part is off), "in" (in the game), "other" (none, and the game has files of somebody else).
    pub state: &'static str,
    /// What stands in the way of building them here, or nothing.
    pub problem: Option<String>,
    pub version: String,
    pub bytes: u64,
}

static STEP: Mutex<(String, f64)> = Mutex::new((String::new(), 0.0));

/// What is being done right now, and how far it is; an empty text: nothing.
pub fn progress() -> (String, f64) {
    STEP.lock().unwrap_or_else(PoisonError::into_inner).clone()
}

pub(crate) fn step(what: &str, done: f64) {
    *STEP.lock().unwrap_or_else(PoisonError::into_inner) = (what.to_string(), done);
}

thread_local! { static ASKED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) }; }
/// While it lives, large files that this thread reads or copies tell how far they are. For what the player asked for: the
/// looks that run beside it say nothing.
pub struct Asked(bool);
impl Asked { #[allow(clippy::new_without_default)] pub fn new() -> Self { Asked(ASKED.replace(true)) } }
impl Drop for Asked { fn drop(&mut self) { ASKED.set(self.0); if !self.0 { step("", 0.0); } } }

/// The progress of one large file. What was said before stands there again afterwards.
pub(crate) struct Told { what: String, size: u64, before: Option<(String, f64)> }
impl Told {
    /// `own`: these words even when somebody has said what is being done.
    pub fn large(words: &str, size: u64, own: bool) -> Self {
        let before = progress();
        let on = size >= 64 << 20 && (ASKED.get() || !own && !before.0.is_empty());
        Told { what: if own || before.0.is_empty() { words.into() } else { before.0.clone() }, size, before: on.then_some(before) }
    }
    #[allow(clippy::cast_precision_loss)]
    pub fn at(&self, done: u64) { if self.before.is_some() { step(&self.what, done as f64 / self.size.max(1) as f64); } }
}
impl Drop for Told { fn drop(&mut self) { if let Some((what, done)) = self.before.take() { step(&what, done); } } }

/// Copies a file. A large one tells how far it is.
pub(crate) fn copy(from: &Path, to: &Path) -> Res<()> {
    let size = at(fs::metadata(from), "read", from)?.len();
    let told = Told::large("Copying large files", size, false);
    if told.before.is_none() {
        return at(fs::copy(from, to), "write", to).map(|_| ());
    }
    let (mut from_file, mut to_file) = (at(File::open(from), "read", from)?, at(File::create(to), "write", to)?);
    let (mut buffer, mut done) = (vec![0u8; 8 << 20], 0u64);
    loop {
        let n = at(from_file.read(&mut buffer), "read", from)?;
        if n == 0 { return Ok(()) }
        at(to_file.write_all(&buffer[..n]), "write", to)?;
        done += n as u64;
        // down to the disk piece by piece: else the bar runs ahead and then stands still
        if done % (64 << 20) < n as u64 { at(to_file.sync_data(), "write", to)?; }
        told.at(done);
    }
}

/// Clears the progress line, however the work ends.
pub(crate) struct Quiet;
impl Drop for Quiet {
    fn drop(&mut self) { step("", 0.0); }
}

#[cfg(test)]
mod progress_tests {
    use super::*;
    #[test]
    fn a_large_file_tells_only_when_asked_for() {
        assert!(Told::large("a", 1 << 30, true).before.is_none(), "a look beside the work says nothing");
        let _asked = Asked::new();
        assert!(Told::large("a", 5, true).before.is_none(), "small files say nothing");
        assert!(Told::large("a", 1 << 30, true).before.is_some());
        drop(Asked::new());
        assert!(ASKED.get(), "an inner one does not end the outer one");
    }
}

/// Whether a file is a pack, by its first bytes.
pub fn is_pack(path: &Path) -> bool {
    let mut start = [0u8; 8];
    File::open(path).and_then(|mut f| f.read_exact(&mut start)).is_ok() && start == *MAGIC
}

fn broken() -> String {
    "This file is not whole, or it is not a file of real motions for this manager. Download it again.".into()
}

impl Head {
    fn read(file: &mut impl Read) -> Res<Self> {
        let mut start = [0u8; 12];
        file.read_exact(&mut start).map_err(|_| broken())?;
        let length = u32::from_le_bytes([start[8], start[9], start[10], start[11]]);
        if start[..8] != MAGIC[..] || length > HEAD {
            return Err(broken());
        }
        let mut text = vec![0; length as usize];
        file.read_exact(&mut text).map_err(|_| broken())?;
        serde_json::from_slice(&text).map_err(|_| broken())
    }

    /// A pack of real motions: both files of the game are in it.
    fn whole(self) -> Res<Self> {
        let both = GAME.iter().all(|g| self.files.iter().any(|f| f.path == *g));
        (both && self.check()).then_some(self).ok_or_else(broken)
    }

    /// The editor's list by itself.
    fn names(self) -> Res<Self> {
        let alone = matches!(&self.files[..], [one] if one.path == NAMES) && self.table.is_some();
        (alone && self.check()).then_some(self).ok_or_else(broken)
    }

    /// Every number fits, so that building never reads or writes past an end.
    fn check(&self) -> bool {
        let mut packed = 0u64;
        for (n, item) in self.files.iter().enumerate() {
            let known = if item.path == OWN { item.original.is_none() } else { (GAME.contains(&item.path.as_str()) || item.path == NAMES) && item.original.is_some() };
            let before = item.from.as_ref().map(|from| self.files[..n].iter().find(|f| f.path == *from));
            if before.is_some_and(|b| b.is_none()) || (item.from.is_some() && item.original.is_some()) { return false }
            let size = item.original.as_ref().or(before.flatten().map(|b| &b.finished)).map_or(0, |o| o.size);
            let mut total = 0u64;
            for &(from, n) in &item.steps {
                let fits = match u64::try_from(from) {
                    Ok(from) => from.checked_add(n).is_some_and(|end| end <= size),
                    Err(_) => from == -1,
                };
                if from == -1 { packed = packed.saturating_add(n); }
                total = total.saturating_add(n);
                if !fits { return false }
            }
            if !known || total != item.finished.size { return false }
        }
        let paths: std::collections::BTreeSet<_> = self.files.iter().map(|f| &f.path).collect();
        paths.len() == self.files.len()
            && self.blocks.iter().all(|(_, raw, sorted)| *raw <= BLOCK as u64 && *sorted <= 1) && self.blocks.iter().map(|(_, raw, _)| raw).sum::<u64>() == packed
    }
}

/// A sorted block as it was.
fn unsorted(block: &[u8]) -> Vec<u8> {
    let rows = block.len() / 8;
    let mut out = vec![0u8; block.len()];
    let mut above = [0u16; 4];
    for (row, eight) in out[..rows * 8].chunks_exact_mut(8).enumerate() {
        for (n, above) in above.iter_mut().enumerate() {
            *above = above.wrapping_add(u16::from_le_bytes([block[rows * 2 * n + row], block[rows * (2 * n + 1) + row]]));
            eight[2 * n..2 * n + 2].copy_from_slice(&above.to_le_bytes());
        }
    }
    out[rows * 8..].copy_from_slice(&block[rows * 8..]);
    out
}

/// What is packed, as one stream.
struct Packed<'a, R> {
    from: &'a mut R,
    blocks: std::slice::Iter<'a, (u64, u64, u8)>,
    now: Vec<u8>,
    at: usize,
}

impl<R: Read> Packed<'_, R> {
    fn next(&mut self, most: u64) -> Res<&[u8]> {
        if self.at == self.now.len() {
            let &(packed, raw, sorted) = self.blocks.next().ok_or_else(broken)?;
            let mut bytes = Vec::new();
            self.from.take(packed).read_to_end(&mut bytes).map_err(|_| broken())?;
            self.now = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&bytes, BLOCK).map_err(|_| broken())?;
            self.at = 0;
            if bytes.len() as u64 != packed || self.now.len() as u64 != raw || raw == 0 { return Err(broken()) }
            if sorted == 1 { self.now = unsorted(&self.now); }
        }
        let n = usize::try_from(most).unwrap_or(usize::MAX).min(self.now.len() - self.at);
        self.at += n;
        Ok(&self.now[self.at - n..self.at])
    }
}

/// Writes one finished file and checks it.
fn build<R: Read>(item: &Item, original: Option<&Path>, packed: &mut Packed<R>, target: &Path, told: &mut dyn FnMut(u64)) -> Res<()> {
    if let Some(folder) = target.parent() { at(fs::create_dir_all(folder), "make", folder)?; }
    let mut from = match original { Some(path) => Some(BufReader::new(at(File::open(path), "read", path)?)), None => None };
    let mut out = BufWriter::with_capacity(1 << 20, at(File::create(target), "write", target)?);
    let (mut md5, mut buffer, mut position) = (Md5::new(), vec![0u8; 1 << 20], 0u64);
    for &(start, n) in &item.steps {
        let mut left = n;
        if let (Ok(start), Some(from), Some(path)) = (u64::try_from(start), from.as_mut(), original) {
            // most copies follow each other: a step inside the buffer is cheaper than a new place
            let by = i64::try_from(start).unwrap_or(i64::MAX) - i64::try_from(position).unwrap_or(0);
            at(from.seek_relative(by), "read", path)?;
            while left > 0 {
                let part = usize::try_from(left).unwrap_or(usize::MAX).min(buffer.len());
                at(from.read_exact(&mut buffer[..part]), "read", path)?;
                md5.update(&buffer[..part]);
                at(out.write_all(&buffer[..part]), "write", target)?;
                left -= part as u64;
                told(part as u64);
            }
            position = start + n;
        } else {
            while left > 0 {
                let bytes = packed.next(left)?;
                md5.update(bytes);
                at(out.write_all(bytes), "write", target)?;
                left -= bytes.len() as u64;
                told(bytes.len() as u64);
            }
        }
    }
    let file = at(out.into_inner().map_err(io::IntoInnerError::into_error), "write", target)?;
    at(file.sync_all(), "write", target)?;
    let got = md5.finalize().iter().map(|b| format!("{b:02x}")).collect::<String>();
    if got == item.finished.md5 { Ok(()) } else { Err("The motions came out wrong. Download the file again.".into()) }
}

#[allow(clippy::cast_precision_loss)]
fn gb(bytes: u64) -> f64 { bytes as f64 / 1e9 }

pub(crate) fn room(folder: &Path, need: u64) -> Res<()> {
    match report::free_bytes(folder) {
        Some(free) if free < need + SPARE => Err(format!(
            "There is not enough room on the drive of {}: {:.1} GB are needed, {:.1} GB are free.", folder.display(), gb(need + SPARE), gb(free))),
        _ => Ok(()),
    }
}

impl Loader {
    fn motions_folder(&self) -> PathBuf {
        self.home.join("motions")
    }

    /// The motions that were built, as far as every file of them still has its size.
    pub(crate) fn built(&self) -> Option<Built> {
        let built: Built = read_json(&self.motions_folder().join(LIST)).ok()?;
        let there = |(rel, print): &(String, Print)| fs::metadata(self.motions_folder().join(rel)).is_ok_and(|m| m.len() == print.size);
        built.files.iter().all(there).then_some(built)
    }

    /// Those of the game's files for this part, and where they lie.
    pub(crate) fn motion_files(&self, part: &str) -> Vec<(String, PathBuf)> {
        let files = self.built().filter(|b| b.part == part).map(|b| b.files).unwrap_or_default();
        files.into_iter().filter(|(rel, _)| rel != OWN).map(|(rel, _)| (rel.clone(), self.motions_folder().join(rel))).collect()
    }

    /// Whether this file of the game comes from the motions that were built.
    pub(crate) fn is_motion(&self, rel: &str) -> bool {
        GAME.contains(&rel) && self.built().is_some()
    }

    /// Whether this is one of the two files the library looks at, whoever put it there.
    pub(crate) fn has_marks(rel: &str) -> bool {
        GAME.contains(&rel)
    }

    /// The library's own file among them.
    pub(crate) fn motion_own(&self) -> Option<(String, PathBuf, String)> {
        let built = self.built()?;
        built.files.into_iter().find(|(rel, _)| rel == OWN).map(|(rel, _)| (rel.clone(), self.motions_folder().join(rel), built.part))
    }

    /// The md5 of a file that was checked when it was built; reading hundreds of megabytes each time is not needed.
    pub(crate) fn known_sum(&self, path: &Path) -> Res<String> {
        if let (Ok(rel), Some(built)) = (path.strip_prefix(self.motions_folder()), self.built()) {
            let rel = rel.to_string_lossy().replace('\\', "/");
            if let Some((_, print)) = built.files.iter().find(|(name, _)| *name == rel) { return Ok(print.md5.clone()) }
        }
        self.made_sum(path).map_or_else(|| sum(path), Ok)
    }

    pub fn motions(&self) -> Res<Shown> {
        let Some(built) = self.built() else {
            // by the size alone: this is asked often, and the md5 is looked at before anything is built
            let other = self.game().is_ok_and(|game| ORIGINAL.iter().any(|(rel, size)| {
                let has = |path: &Path| fs::metadata(path).is_ok_and(|m| m.len() == *size);
                !has(&game.join(rel)) && !has(&self.original(rel))
            }));
            let problem = other.then(|| "Other motion files are in your game folder already. The real motions are built from the game's own, so put those back first.".to_string());
            return Ok(Shown { state: if other { "other" } else { "none" }, problem, version: String::new(), bytes: 0 });
        };
        let has = |rel: &str| built.files.iter().find(|(name, _)| name == rel).map(|(_, print)| print.md5.as_str());
        let problem = if has(GAME[1]) == Some(FAULTY) {
            Some(FAULT.to_string())
        } else if has(NAMES).is_none() {
            Some("The motions are right in games, but the game's player editor does not show them by name.".to_string())
        } else {
            None
        };
        let inside = GAME.iter().all(|rel| self.state.installed.values().any(|files| files.contains_key(*rel)));
        Ok(Shown { state: if inside { "in" } else { "there" }, problem, version: built.version, bytes: built.files.iter().map(|(_, p)| p.size).sum() })
    }

    fn marks(&self) -> PathBuf {
        self.program().join("simpp").join(MARKS)
    }

    /// Tells the library by what it can know the two files, so that it can put FastballX's list right by itself. The last step
    /// of going in. It only helps: without it everything works as before.
    pub(crate) fn write_marks(&self, files: &[(String, PathBuf)]) {
        let write = || -> Res<()> {
            let Some(built) = self.built() else { return Ok(()) };
            let mut text = format!("motions 1\t{}\n", built.version);
            for (rel, path) in files {
                let (Some((_, new)), Ok(old)) = (built.files.iter().find(|(name, _)| name == rel), fs::metadata(self.original(rel))) else { return Ok(()) };
                text += &format!("{rel}\t{}\t{}\t{}", old.len(), new.size, new.md5);
                let mut file = at(File::open(path), "read", path)?;
                for from in [0, new.size / 3, new.size / 3 * 2, new.size.saturating_sub(STRETCH)] {
                    let mut bytes = Vec::new();
                    at(file.seek(SeekFrom::Start(from)).and_then(|_| Read::by_ref(&mut file).take(STRETCH).read_to_end(&mut bytes)), "read", path)?;
                    text += &format!("\t{from}:{:016x}", crate::code::fnv64(&bytes));
                }
                text.push('\n');
            }
            if !built.game.is_empty() {
                text += &format!("game\t{}\n", built.game.iter().map(u32::to_string).collect::<Vec<_>>().join("\t"));
            }
            let marks = self.marks();
            if let Some(folder) = marks.parent() { at(fs::create_dir_all(folder), "make", folder)?; }
            write_text(&marks, &text)
        };
        if let Err(e) = write() { report::note(&self.home, &format!("the marks of the real motions: {e}")); }
    }

    /// At the manager's start: motions that went in with a version before the marks get them now. Only when both files are whole
    /// and ours.
    pub(crate) fn complete_marks(&self) {
        let (Ok(game), false) = (self.game(), self.marks().exists()) else { return };
        let files: Vec<_> = GAME.iter().map(|rel| ((*rel).to_string(), game.join(rel))).collect();
        let ours = |(rel, path): &(String, PathBuf)| {
            let noted = self.state.installed.values().find_map(|files| files.get(rel));
            self.is_motion(rel) && noted.is_some_and(|noted| sum(path).as_ref() == Ok(noted))
        };
        if self.state.installed.values().any(|files| files.contains_key(GAME[0])) && files.iter().all(ours) { self.write_marks(&files); }
    }

    /// The first step of going out.
    pub(crate) fn clear_marks(&self) {
        let _ = fs::remove_file(self.marks());
    }

    /// The player's own original of one of the two files: the kept one, or the one in the game.
    fn motion_source(&self, item: &Item) -> Res<Option<PathBuf>> {
        item.original.as_ref().map(|want| self.source_of(&item.path, want.size, &want.md5)).transpose()
    }

    /// The game's own file, kept here or in the game. When there is none, the sentence says which of the reasons it is: it is
    /// what a player sends us as a picture.
    fn source_of(&self, rel: &str, size: u64, md5: &str) -> Res<PathBuf> {
        let (kept, there) = (self.original(rel), self.game()?.join(rel));
        for path in [&kept, &there] {
            if fs::metadata(path).is_ok_and(|m| m.len() == size) && sum(path)? == md5 { return Ok(path.clone()) }
        }
        if let Some(home) = self.other_home() {
            return Err(format!("The mods in your game were switched on in another FBX Mod Manager folder: {}. Close this manager, open it again and choose MOVE THEM HERE. Then try the real motions again. Nothing was changed.", home.display()));
        }
        if self.lost_files().is_some() {
            return Err("The real motions in your game were put in by another FBX Mod Manager folder, and the game's own files could not be restored from them. If you still have that folder, open the manager in it, press ALL OFF, close it and try again here. \
                        If it is gone, copy MLBPITCHINGCORE.XBN and PITCHERSTREAM.BBS from your own copy of the game into PS4/ANIMATION. The other mods work as they are. Nothing was changed.".into());
        }
        let name = rel.rsplit('/').next().unwrap_or_default();
        Err(match fs::metadata(&there).map(|m| m.len()) {
            Err(_) => format!("{name} is missing in your game folder. Copy it from your own copy of the game, then try again. Nothing was changed."),
            Ok(found) if found == size => format!("{name} in your game folder is damaged: it has the right size, {found} bytes, but not the right contents. Copy it anew from your own copy of the game, then try again. Nothing was changed."),
            Ok(found) => format!("{name} in your game folder has {found} bytes. The game's own file of version 01.018 has {size}. Another mod replaced it, or it is from another version of the game. Put the original back, then try again. Nothing was changed."),
        })
    }

    /// Looked at before 120 MB are downloaded for nothing.
    pub(crate) fn motions_fit(&self) -> Res<()> {
        for ((rel, size), md5) in ORIGINAL.iter().zip(ORIGINAL_MD5) { self.source_of(rel, *size, md5)?; }
        Ok(())
    }

    /// What a manager that was cut off while building left behind; the motions of before are still whole.
    pub(crate) fn tidy_motions(&self) {
        let _ = fs::remove_dir_all(self.home.join("motions.new"));
    }

    /// Builds the motions from a pack, and puts them into the game when their part is on. All or nothing.
    pub fn add_motions(&mut self, pack: &Path) -> Res<Shown> {
        drop(self.hold_game_closed()?);
        let _quiet = Quiet;
        self.tidy_motions();
        step("Checking the file and your game", 0.0);
        let mut file = BufReader::with_capacity(1 << 20, at(File::open(pack), "read", pack)?);
        let head = Head::read(&mut file)?.whole()?;
        if head.files.iter().any(|f| f.path == GAME[1] && f.finished.md5 == FAULTY) { return Err(format!("{FAULT} Nothing was changed.")) }
        let over = self.game()?.join(OVER.0);
        if over.is_file() && (fs::metadata(&over).is_ok_and(|m| m.len() != OVER.1) || sum(&over)? != OVER.2) {
            return Err("Your game has another MLBPITCHINGCORE_PATCH.XBN than version 01.018, and this file of real motions does not fit it. Nothing was changed.".into());
        }
        let sources = head.files.iter().map(|item| self.motion_source(item)).collect::<Res<Vec<_>>>()?;
        let total: u64 = head.files.iter().map(|f| f.finished.size).sum();
        let kept: u64 = head.files.iter().filter_map(|f| f.original.as_ref()).map(|o| o.size).sum();
        room(&self.home, total * 2 + kept)?; // the built ones, and the worst case that the game is on the same drive
        let (folder, new) = (self.motions_folder(), self.home.join("motions.new"));
        let clean = |path: &Path| if path.exists() { at(fs::remove_dir_all(path), "clear", path) } else { Ok(()) };
        clean(&new)?;
        let mut done = 0u64;
        let made = (|| {
            let mut packed = Packed { from: &mut file, blocks: head.blocks.iter(), now: Vec::new(), at: 0 };
            for (item, source) in head.files.iter().zip(&sources) {
                #[allow(clippy::cast_precision_loss)]
                let source = item.from.as_ref().map(|from| new.join(from)).or(source.clone());
                build(item, source.as_deref(), &mut packed, &new.join(&item.path), &mut |n| { done += n; step("Building the real motions", done as f64 / total.max(1) as f64); })?;
            }
            let mut built = Built { version: head.version.clone(), part: head.part.clone(), files: head.files.iter().map(|f| (f.path.clone(), f.finished.clone())).collect(), game: head.game.clone() };
            self.add_names(NAMES_PACK, &new, &mut built);
            write_text(&new.join(LIST), &serde_json::to_string_pretty(&built).map_err(|e| e.to_string())?)
        })();
        if let Err(e) = made {
            let _ = fs::remove_dir_all(&new);
            return Err(format!("{e} Nothing was changed."));
        }
        step("Putting them into the game", 1.0);
        self.with_parts_out(|_| {
            clean(&folder)?;
            at(fs::rename(&new, &folder), "write", &folder)
        })?;
        self.motions()
    }

    /// Builds the editor's list beside motions that belong to it and do not have it yet. It is only for the eye: whatever stands
    /// in its way, another list in the game for one, the motions go without it.
    fn add_names(&self, pack: &[u8], folder: &Path, built: &mut Built) -> bool {
        let made = || -> Res<Option<Print>> {
            let mut from = pack;
            let head = Head::read(&mut from)?.names()?;
            let table = built.files.iter().find(|(rel, _)| rel == GAME[1]).map(|(_, print)| &print.md5);
            let fits = table == head.table.as_ref() || head.table.as_deref() == Some(NAMED[0]) && table.is_some_and(|t| NAMED.contains(&t.as_str()));
            if !fits || built.files.iter().any(|(rel, _)| rel == NAMES) { return Ok(None) }
            let Some(item) = head.files.first() else { return Ok(None) };
            let source = self.motion_source(item)?;
            let mut packed = Packed { from: &mut from, blocks: head.blocks.iter(), now: Vec::new(), at: 0 };
            build(item, source.as_deref(), &mut packed, &folder.join(NAMES), &mut |_| {})?;
            Ok(Some(item.finished.clone()))
        };
        match made() {
            Ok(Some(print)) => { built.files.push((NAMES.into(), print)); true }
            Ok(None) => false,
            Err(e) => {
                let _ = fs::remove_file(folder.join(NAMES));
                report::note(&self.home, &format!("the names in the player editor: {e}"));
                false
            }
        }
    }

    /// At the manager's start: motions that were built by a version before the names get them now, in the game too when they are in.
    pub(crate) fn complete_names(&mut self) -> Res<()> {
        self.complete_names_from(NAMES_PACK)
    }

    #[doc(hidden)]
    pub fn complete_names_from(&mut self, pack: &[u8]) -> Res<()> {
        let folder = self.motions_folder();
        let Some(mut built) = self.built().filter(|b| b.files.iter().all(|(rel, _)| rel != NAMES)) else { return Ok(()) };
        let Ok(closed) = self.hold_game_closed() else { return Ok(()) }; // the next start does it
        if !self.add_names(pack, &folder, &mut built) { return Ok(()) }
        let note = |built: &Built| write_text(&folder.join(LIST), &serde_json::to_string_pretty(built).map_err(|e| e.to_string())?);
        note(&built)?;
        drop(closed);
        self.renew_files(GAME[0]).or_else(|e| {
            // it is only for the eye: everything as it was, so that PLAY does not stop, and the next start tries again
            built.files.retain(|(rel, _)| rel != NAMES);
            note(&built)?;
            self.renew_files(GAME[0])?;
            let _ = fs::remove_file(folder.join(NAMES));
            Err(format!("the names in the player editor: {e}"))
        })
    }

    /// Takes the motions out of the game and deletes what was built.
    pub fn remove_motions(&mut self) -> Res<Shown> {
        let _quiet = Quiet;
        step("Putting the game's own motions back", 0.0);
        let folder = self.motions_folder();
        self.with_parts_out(|_| if folder.exists() { at(fs::remove_dir_all(&folder), "clear", &folder) } else { Ok(()) })?;
        self.motions()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(path: &str, original: Option<u64>, size: u64, steps: &[(i64, u64)]) -> Item {
        let print = |size| Print { size, md5: String::new() };
        Item { path: path.into(), from: None, original: original.map(print), finished: print(size), steps: steps.to_vec() }
    }

    #[test]
    fn a_sorted_block() {
        // made with make_pack.py: sort8(bytes(range(1, 20)))
        let sorted = [1, 8, 2, 8, 3, 8, 4, 8, 5, 8, 6, 8, 7, 8, 8, 8, 17, 18, 19];
        assert_eq!(unsorted(&sorted), (1..20).collect::<Vec<u8>>());
        assert_eq!((unsorted(&[]), unsorted(&[1, 2, 3])), (vec![], vec![1, 2, 3]));
    }

    #[test]
    fn the_names_in_here_are_whole() {
        let mut from = NAMES_PACK;
        let head = Head::read(&mut from).and_then(Head::names).unwrap();
        assert_eq!((head.files[0].finished.size, head.files[0].finished.md5.as_str()), (308_774, "2b2c62fd0236d43a1e0015692ab747f5"));
        assert!(Head::read(&mut &NAMES_PACK[..]).unwrap().whole().is_err());
    }

    #[test]
    fn numbers_that_do_not_fit() {
        let ok = |files: Vec<Item>, blocks: &[(u64, u64)]| Head { version: "1".into(), part: "d".into(), files, game: Vec::new(), table: None, blocks: blocks.iter().map(|b| (b.0, b.1, 0)).collect() }.whole().is_ok();
        let two = |a: Item| vec![a, item(GAME[1], Some(4), 4, &[(0, 4)])];
        assert!(ok(two(item(GAME[0], Some(10), 12, &[(0, 10), (-1, 2)])), &[(9, 2)]));
        for (a, blocks) in [
            (item(GAME[0], Some(10), 11, &[(0, 11)]), &[][..]),                      // past the end
            (item(GAME[0], Some(10), 1, &[(i64::MAX, 1)]), &[][..]),
            (item(GAME[0], Some(10), 1, &[(5, u64::MAX)]), &[][..]),
            (item(GAME[0], Some(10), 2, &[(-2, 2)]), &[(9, 2)][..]),
            (item(GAME[0], Some(10), 9, &[(0, 10)]), &[][..]),                       // another size than it says
            (item(GAME[0], Some(10), 12, &[(0, 10), (-1, 2)]), &[(9, 3)][..]),       // packed: too much
            (item(GAME[0], Some(10), 1 << 25, &[(-1, 1 << 25)]), &[(9, 1 << 25)][..]), // a block too large
            (item(GAME[0], None, 2, &[(-1, 2)]), &[(9, 2)][..]),                     // a file of the game without its original
            (item("PS4/ANIMATION/OTHER.XBN", Some(1), 1, &[(0, 1)]), &[][..]),
            (item("../X", Some(1), 1, &[(0, 1)]), &[][..]),
            (item(GAME[1], Some(4), 4, &[(0, 4)]), &[][..]),                         // twice, and the other one missing
        ] {
            assert!(!ok(two(a), blocks));
        }
        // from a finished file before it, not from one that comes later or is not there
        let slide = |from: &str, n: u64| Item { from: Some(from.into()), ..item(OWN, None, n, &[(0, n)]) };
        let with = |s: Item, last: bool| { let mut f = two(item(GAME[0], Some(10), 10, &[(0, 10)])); if last { f.push(s) } else { f.insert(0, s) } ok(f, &[]) };
        assert!(with(slide(GAME[0], 10), true) && !with(slide(GAME[0], 11), true) && !with(slide(GAME[0], 10), false) && !with(slide("X", 1), true) && !with(slide(OWN, 1), true));
    }
}
