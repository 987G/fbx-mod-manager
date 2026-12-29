//! Road to the Show careers (from the Switch manager's careers.py): the tokens a career has to spend, and adding to them.
//!
//! A career is savedata/CARR<16 hex digits>. SAVE_000 is one zlib stream: a schema of tables (a 16-byte name, its size,
//! its number of fields, 32 bytes for each field), then the tables' data (the name, the number of records, the records).
//! The tokens are D_CR_TRNG_DATA.SHOW_TOKENS: 16 bits, there once. META is the SHA-256 of SAVE_000, TITLE the label the
//! game shows. Nothing else is changed, and never in place: the saves are copied, changed there and swapped.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

use miniz_oxide::deflate::compress_to_vec_zlib;
use miniz_oxide::inflate::decompress_to_vec_zlib_with_limit;

use crate::sha256::sha256;
use crate::{Loader, Res, at, read_json, saves, write_text};

/// The careers whose tokens are filled up before every PLAY: folder -> whose career it is.
const KEPT: &str = "careers.json";

/// The game counts to 65,535 and then starts again at 0; this is far below.
pub const CEILING: u16 = 30_000;
/// Bytes a save may unpack to; the game's have 34 MB.
const MOST: usize = 1 << 27;
const TABLE: &[u8; 16] = b"D_CR_TRNG_DATA\0\0";
const FIELD: &[u8] = b"SHOW_TOKENS";
const UNKNOWN: &str = "the save has a layout the manager does not know";
const DAMAGED: &str = "the save is damaged or another program changed it";

pub struct Career {
    pub id: String,
    pub label: String,
    /// Seconds since 1970.
    pub saved: u64,
    /// Its tokens, or why they are not known.
    pub points: Result<u16, String>,
    /// Filled up before every PLAY.
    pub keep: bool,
}

fn number(data: &[u8], at: usize, bytes: usize) -> Option<usize> {
    Some(data.get(at..at.checked_add(bytes)?)?.iter().rev().fold(0, |n, b| n << 8 | usize::from(*b)))
}

fn find(data: &[u8], what: &[u8], from: usize) -> Option<usize> {
    data.get(from..)?.windows(what.len()).position(|w| w == what).map(|n| n + from)
}

/// Where the tokens are. None unless there is exactly one table with one record, as in every save the game makes.
fn place(data: &[u8]) -> Option<usize> {
    let first = find(data, TABLE, 0)?;
    let second = find(data, TABLE, first + 1)?;
    let (size, count) = (number(data, first + 16, 4)?, number(data, first + 20, 4)?);
    if find(data, TABLE, second + 1).is_some() || !(1..400).contains(&count) || size != 32 * count + 4 || first + 24 + 32 * count > second {
        return None;
    }
    let (mut offset, mut tokens) = (0, Vec::new());
    for n in 0..count {
        let field = first + 24 + 32 * n;
        let (each, many, width) = (number(data, field + 24, 2)?, number(data, field + 26, 2)?, number(data, field + 28, 2)?);
        if each * many != width {
            return None;
        }
        if data[field..field + 22].split(|b| *b == 0).next()? == FIELD {
            tokens.push((offset, many, width));
        }
        offset += width;
    }
    let start = second + 20;
    // the next table begins where the record ends
    match tokens[..] {
        [(at, 1, 2)] if number(data, second + 16, 4)? == 1 && data.get(start + offset..start + offset + 2)? == b"D_" => Some(start + at),
        _ => None,
    }
}

/// The unpacked save and where its tokens are.
fn load(folder: &Path) -> Result<(Vec<u8>, usize), String> {
    let data = unpack(folder)?;
    let at = place(&data).ok_or(UNKNOWN)?;
    Ok((data, at))
}

/// The unpacked save, checked against its META.
pub(crate) fn unpack(folder: &Path) -> Result<Vec<u8>, String> {
    let read = |name: &str| fs::read(folder.join(name)).map_err(|e| format!("{name} cannot be read ({e})"));
    let (raw, meta) = (read("SAVE_000")?, read("META")?);
    if meta != sha256(&raw) {
        return Err(DAMAGED.into());
    }
    Ok(decompress_to_vec_zlib_with_limit(&raw, MOST).map_err(|_| DAMAGED)?)
}

fn points(folder: &Path) -> Result<u16, String> {
    load(folder).map(|(data, at)| u16::from_le_bytes([data[at], data[at + 1]]))
}

/// 1009 -> "1,009"
fn shown(n: u16) -> String {
    if n < 1000 { n.to_string() } else { format!("{},{:03}", n / 1000, n % 1000) }
}

/// Writes this many tokens into the career in `folder`, and reads it back.
fn write(folder: &Path, tokens: u16) -> Res<()> {
    let (mut data, place) = load(folder)?;
    data[place..place + 2].copy_from_slice(&tokens.to_le_bytes());
    pack(folder, &data)
}

/// Writes an unpacked save with its META, and reads it back. The files keep their time: the page shows it as the last save.
pub(crate) fn pack(folder: &Path, data: &[u8]) -> Res<()> {
    let raw = compress_to_vec_zlib(data, 6);
    for (name, bytes) in [("SAVE_000", raw.as_slice()), ("META", sha256(&raw).as_slice())] {
        let path = folder.join(name);
        let put = || -> std::io::Result<()> {
            let time = fs::metadata(&path)?.modified()?;
            fs::write(&path, bytes)?;
            let file = fs::OpenOptions::new().write(true).open(&path)?;
            file.set_modified(time)?;
            file.sync_all()
        };
        at(put(), "write", &path)?;
    }
    if unpack(folder)? != data {
        return Err("the new save did not come out whole".into());
    }
    Ok(())
}

/// "Name, Team ..." -> "Name"
fn player(label: &str) -> &str {
    label.split(',').next().unwrap_or(label).trim()
}

/// The players of every career there is, also in the backups of the saves.
pub(crate) fn players(folders: &[std::path::PathBuf]) -> Vec<String> {
    fn look(folder: &Path, deep: u8, out: &mut Vec<String>) {
        for entry in fs::read_dir(folder).into_iter().flatten().flatten().filter(|e| e.file_type().is_ok_and(|t| t.is_dir())) {
            if entry.file_name().to_str().is_some_and(is_career) {
                let title = fs::read(entry.path().join("TITLE")).unwrap_or_default();
                out.push(player(&String::from_utf8_lossy(title.split(|b| *b == 0).next().unwrap_or_default())).to_string());
            } else if deep > 0 {
                look(&entry.path(), deep - 1, out);
            }
        }
    }
    let mut out = Vec::new();
    for folder in folders { look(folder, 4, &mut out); }
    out.sort();
    out.dedup();
    out
}

fn is_career(name: &str) -> bool {
    name.strip_prefix("CARR").is_some_and(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b)))
}

impl Loader {
    /// The careers in the saves the game uses, the last one saved first.
    pub fn careers(&self) -> Res<Vec<Career>> {
        let _closed = self.hold_game_closed()?; // an open file could hold up a save of the game
        let kept = self.kept()?;
        let folder = self.saves_folder().join("savedata");
        let mut out: Vec<Career> = fs::read_dir(&folder).into_iter().flatten().flatten().filter_map(|entry| {
            let (id, path) = (entry.file_name().into_string().ok().filter(|name| is_career(name))?, entry.path());
            let title = fs::read(path.join("TITLE")).unwrap_or_default();
            let title = String::from_utf8_lossy(title.split(|b| *b == 0).next().unwrap_or_default()).trim().to_string();
            let time = fs::metadata(path.join("SAVE_000")).and_then(|m| m.modified()).ok();
            let saved = time.and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |t| t.as_secs());
            let label = if title.is_empty() || title.contains(char::is_control) { format!("Career {id}") } else { title };
            Some(Career { keep: kept.get(&id).is_some_and(|name| name == player(&label)), label, saved, points: points(&path), id })
        }).collect();
        out.sort_by(|a, b| b.saved.cmp(&a.saved).then(a.id.cmp(&b.id)));
        Ok(out)
    }

    fn kept(&self) -> Res<BTreeMap<String, String>> {
        let path = self.home.join(KEPT);
        if path.exists() { read_json(&path) } else { Ok(BTreeMap::new()) }
    }

    /// NEVER RUN OUT for one career. It counts from the next PLAY.
    pub fn keep_tokens(&self, id: &str, on: bool) -> Res<()> {
        let career = self.careers()?.into_iter().find(|c| c.id == id).ok_or("That career is not there any more.")?;
        if let (true, Err(why)) = (on, &career.points) {
            return Err(format!("This cannot be switched on, because {why}."));
        }
        let mut kept = self.kept()?;
        if on { kept.insert(id.into(), player(&career.label).into()); } else { kept.remove(id); }
        write_text(&self.home.join(KEPT), &serde_json::json!(kept).to_string())
    }

    /// Before PLAY: the careers with NEVER RUN OUT get their tokens back. A folder that holds another player's career by
    /// now is left alone. Without anything to fill up, the saves are not touched.
    pub(crate) fn fill_tokens(&mut self) -> Res<()> {
        if self.kept()?.is_empty() {
            return Ok(());
        }
        let low: Vec<String> = self.careers()?.into_iter().filter(|c| c.keep && c.points.as_ref().is_ok_and(|n| *n < CEILING)).map(|c| c.id).collect();
        if low.is_empty() {
            return Ok(());
        }
        self.change_saves(saves::TOKENS, |copy| low.iter().try_for_each(|id| write(&copy.join("savedata").join(id), CEILING)))
            .map_err(|e| format!("The tokens of your career could not be filled up, so the game was not started. {e} You can also switch NEVER RUN OUT off in SETTINGS."))
    }

    /// Adds tokens to one career and returns how many it has then. The saves are backed up first.
    pub fn add_tokens(&mut self, id: &str, amount: u16) -> Res<u16> {
        let folder = self.saves_folder().join("savedata").join(id);
        if !is_career(id) || !folder.is_dir() {
            return Err("That career is not there any more.".into());
        }
        let sentence = |why: String| format!("No tokens were added, because {why}.");
        let now = points(&folder).map_err(sentence)?;
        let wanted = u32::from(now) + u32::from(amount);
        if amount == 0 || wanted > u32::from(CEILING) {
            return Err(match CEILING.saturating_sub(now) {
                0 => format!("This career already has {} tokens. The manager adds none above {}.", shown(now), shown(CEILING)),
                room => format!("This career has {} tokens, and the manager goes up to {}. Add a number from 1 to {}.", shown(now), shown(CEILING), shown(room)),
            });
        }
        let wanted = wanted as u16; // at most CEILING
        self.change_saves(saves::TOKENS, |copy| write(&copy.join("savedata").join(id), wanted).map_err(sentence))?;
        Ok(wanted)
    }
}
