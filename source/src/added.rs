//! ADD A ROSTER: a roster somebody has as files (PLAYERS*.BIN and ROSTERS*.BIN, with or without STATS*.BIN), loose, in a
//! folder or in a zip, such as a pack for the Switch version. It becomes a mod of its own, but only when it is laid out
//! exactly as the files of the player's own game are. Nothing in the game is changed here.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::choice::Roster;
use crate::data::md5;
use crate::roster::{COPIES, GAME, League, MOD, STATS, clean_name};
use crate::zip::{self, Entry};
use crate::{Loader, Res, at, import, read_json, sum, write_text};

const KINDS: [&str; 3] = ["PLAYERS", "ROSTERS", "STATS"];
/// The largest file of a roster has under 9 MB.
const LONGEST: u64 = 64 << 20;
const LONGEST_ZIP: u64 = 2 << 30;
const NOTHING: &str = "There is no roster in it. A roster is made of the files PLAYERS.BIN and ROSTERS.BIN. A roster you saved inside the game can't be added.";

type Files = BTreeMap<String, Vec<u8>>;

/// "players_inj.bin" -> "PLAYERS_INJ"; None for any other file.
fn part(name: &str) -> Option<String> {
    let name = name.to_uppercase();
    let stem = name.strip_suffix(".BIN")?;
    KINDS.iter().any(|kind| stem.strip_prefix(kind).is_some_and(|copy| COPIES.contains(&copy))).then(|| stem.to_string())
}

fn split(path: &str) -> (&str, &str) { path.rsplit_once('/').unwrap_or(("", path)) }

fn pair(files: &Files, copy: &str) -> bool { ["PLAYERS", "ROSTERS"].iter().all(|kind| files.contains_key(&format!("{kind}{copy}"))) }

/// What was found in the places the player chose.
#[derive(Default)]
struct Found {
    /// Folder -> its roster files.
    folders: BTreeMap<String, Files>,
    name: Option<String>,
    version: Option<String>,
    /// Something else that would belong into the game was with it.
    other: bool,
}

impl Found {
    fn put(&mut self, folder: String, part: String, data: Vec<u8>) { self.folders.entry(folder).or_default().insert(part, data); }

    fn doc(&mut self, doc: &Value) {
        let text = |key: &str| doc[key].as_str().map(str::trim).filter(|t| !t.is_empty()).map(String::from);
        (self.name, self.version) = (text("name"), text("version").filter(|v| v.chars().count() <= 20));
    }

    fn see(&mut self, path: &str) {
        let end = split(path).1.rsplit_once('.').map_or(String::new(), |(_, end)| end.to_lowercase());
        self.other |= !import::is_junk(path) && !["txt", "md", "json", "png", "jpg", "jpeg", "url", "html"].contains(&end.as_str());
    }

    fn folder(&mut self, folder: &Path, deep: u8, seen: &mut usize) -> Res<()> {
        for entry in at(fs::read_dir(folder), "read", folder)? {
            let entry = at(entry, "read", folder)?;
            let (path, kind) = (entry.path(), at(entry.file_type(), "read", folder)?);
            *seen += 1;
            if *seen > 100_000 { return Err("This folder holds too many files. Choose the folder with the roster itself.".into()) }
            if kind.is_dir() {
                if deep > 0 { self.folder(&path, deep - 1, seen)?; }
            } else if kind.is_file() {
                self.file(&path)?;
            }
        }
        Ok(())
    }

    fn file(&mut self, path: &Path) -> Res<()> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let Some(part) = part(&name) else { self.see(&name); return Ok(()) };
        if at(fs::metadata(path), "read", path)?.len() > LONGEST { return Err(format!("{name} is too large for a file of a roster.")) }
        self.put(path.parent().unwrap_or(path).to_string_lossy().to_lowercase(), part, at(fs::read(path), "read", path)?);
        Ok(())
    }

    fn zip(&mut self, path: &Path) -> Res<()> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        if at(fs::metadata(path), "read", path)?.len() > LONGEST_ZIP { return Err(format!("{name} is larger than 2 GB.")) }
        let data = at(fs::read(path), "read", path)?;
        let bad = |e: String| format!("{name} is not a usable zip ({e}).");
        for entry in zip::entries(&data).map_err(bad)?.iter().filter(|e| !e.is_folder()) {
            let inside = entry.name.replace('\\', "/");
            let (folder, file) = split(&inside);
            let doc = file == "mod.json" && !folder.contains('/');
            let part = part(file);
            if part.is_none() && !doc { self.see(&inside); continue }
            if entry.flags & 1 == 1 { return Err(format!("{name} is locked with a password. Unpack it first, then add the folder.")) }
            if entry.size > LONGEST { return Err(format!("{file} is too large for a file of a roster.")) }
            let bytes = zip::open(&data, entry).map_err(bad)?;
            match part {
                Some(part) => self.put(format!("{name}/{}", folder.to_lowercase()), part, bytes),
                None => if let Ok(doc) = serde_json::from_slice::<Value>(bytes.strip_prefix(b"\xef\xbb\xbf").unwrap_or(&bytes)) { self.doc(&doc) },
            }
        }
        Ok(())
    }

    /// The files of the one roster in it, each with its two copies: those that are missing are filled from the others.
    fn roster(&mut self) -> Res<Files> {
        let all = std::mem::take(&mut self.folders);
        let half = all.values().flat_map(BTreeMap::keys).any(|part| !part.starts_with("STATS"));
        let mut whole: Vec<Files> = all.into_values().filter(|files| COPIES.iter().any(|copy| pair(files, copy))).collect();
        whole.dedup();
        let files = match whole.len() {
            0 if half => return Err("Half of the roster is missing. PLAYERS.BIN and ROSTERS.BIN belong together and have to be in the same folder.".into()),
            0 => return Err(NOTHING.into()),
            1 => whole.remove(0),
            _ => return Err("There is more than one roster in it. Choose the folder of the one you want.".into()),
        };
        let from = ["", "_LIVE", "_INJ"];
        let first = from.into_iter().find(|copy| pair(&files, copy)).unwrap_or_default();
        let stats = from.into_iter().find(|copy| files.contains_key(&format!("STATS{copy}")));
        let mut out = Files::new();
        for copy in COPIES {
            // the two of a copy belong together, so half of one is not used
            let men = if pair(&files, copy) { copy } else { first };
            let numbers = if files.contains_key(&format!("STATS{copy}")) { Some(copy) } else { stats };
            for (kind, from) in [("PLAYERS", Some(men)), ("ROSTERS", Some(men)), ("STATS", numbers)] {
                if let Some(from) = from { out.insert(format!("{kind}{copy}"), files[&format!("{kind}{from}")].clone()); }
            }
        }
        Ok(out)
    }
}

/// Whether ADD A MOD FROM A ZIP was given a roster: a pack for the Switch version, or a mod that is only a roster.
pub(crate) fn is_roster(data: &[u8]) -> Res<bool> {
    let Ok(entries) = zip::entries(data) else { return Ok(false) }; // said by import()
    let files: Vec<&Entry> = entries.iter().filter(|e| !e.is_folder() && !import::is_junk(&e.name)).collect();
    let has = |kind: &str| files.iter().any(|e| part(split(&e.name).1).is_some_and(|part| part.starts_with(kind)));
    let within = |e: &Entry, folder: &str| split(&e.name).0.split('/').any(|p| p.eq_ignore_ascii_case(folder));
    let doc = files.iter().any(|e| split(&e.name).1 == "mod.json");
    let more = files.iter().any(|e| ["code.json", "data.json"].contains(&split(&e.name).1)) || files.iter().any(|e| within(e, "files") && part(split(&e.name).1).is_none());
    let switch = files.iter().any(|e| within(e, "romfs")) && !files.iter().any(|e| within(e, "files"));
    if has("PLAYERS") && has("ROSTERS") && (switch || !doc || !more) { return Ok(true) }
    if switch { return Err("This mod is made for the Switch version of the game. Only rosters from there can be added.".into()) }
    Ok(false)
}

/// How a file is laid out: the descriptions of its tables.
fn layout(data: &[u8]) -> &[u8] {
    let end = data.get(4..8).filter(|_| data.starts_with(b"LE90")).map_or(0, |b| 8 + u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize);
    data.get(..end).unwrap_or(data)
}

impl Loader {
    /// The rosters the player added, for the choice inside another mod.
    pub(crate) fn added_rosters(&self) -> Vec<Roster> {
        let one = |folder: String| -> Option<Roster> {
            let doc: Value = read_json(&self.home.join("mods").join(&folder).join("mod.json")).ok()?;
            (doc["roster"] == true).then(|| Roster { ask: false, id: format!("{ADDED}{folder}"), name: doc["name"].as_str().unwrap_or(&folder).into(), folder, with: BTreeMap::new() })
        };
        self.mods().unwrap_or_default().into_iter().filter_map(one).collect()
    }

    /// Reads what the player chose and checks it against the game. Nothing is written.
    fn find_roster(&self, places: &[PathBuf]) -> Res<(Found, Files)> {
        let mut found = Found::default();
        for place in places {
            let name = place.file_name().unwrap_or_default().to_string_lossy().to_lowercase();
            if place.is_dir() {
                if let Ok(doc) = read_json::<Value>(&place.join("mod.json")) { found.doc(&doc); }
                found.folder(place, 10, &mut 0)?;
            } else if name.ends_with(".zip") {
                found.zip(place)?;
            } else {
                found.file(place)?;
            }
        }
        let files = found.roster()?;
        self.fits(&files)?;
        if found.name.is_none() { found.name = called(places); }
        Ok((found, files))
    }

    fn fits(&self, files: &Files) -> Res<()> {
        let mut same = true;
        for (part, data) in files {
            let own = self.own_file(&format!("{STATS}{part}.BIN")).ok_or("The roster files were not found in the game.")?;
            let own = at(fs::read(&own), "read", &own)?;
            if data.len() != own.len() || layout(data) != layout(&own) {
                return Err(format!("{part}.BIN is made differently from the one in your game. It probably comes from another update of the game, so this roster doesn't fit. Nothing was changed."));
            }
            same &= *data == own;
        }
        if same { return Err("This is the game's own roster, so there is nothing to add.".into()) }
        for copy in COPIES {
            League::new(files[&format!("PLAYERS{copy}")].clone(), files[&format!("ROSTERS{copy}")].clone()).and_then(|league| league.sound())
                .map_err(|_| format!("PLAYERS{copy}.BIN or ROSTERS{copy}.BIN is damaged, or the two don't belong together. Nothing was changed."))?;
        }
        for id in self.rosters()?.into_iter().filter(|id| id != GAME) {
            let theirs = self.files(&id)?;
            let equal = |(part, data): (&String, &Vec<u8>)| theirs.get(&format!("{STATS}{part}.BIN")).is_some_and(|path| sum(path).is_ok_and(|sum| sum == md5(data)));
            if files.iter().all(equal) { return Err(format!("You already have this roster: {}.", self.info(&id).map_or(id, |info| info.name))) }
        }
        Ok(())
    }

    fn name_taken(&self, name: &str) -> Res<bool> {
        let same = |other: &str| other.to_lowercase() == name.to_lowercase();
        let noted = self.state.installed.keys().any(|id| same(id));
        Ok(noted || same(MOD) || same("The game's own") || same("The game's own roster") || same(&self.my_roster_name())
            || self.home.join("mods").join(name).exists() || self.mods()?.iter().any(|id| same(id) || self.info(id).is_ok_and(|info| same(&info.name))))
    }

    /// For the window: whether this is a roster that fits, and a name for it.
    pub fn roster_see(&self, places: &[PathBuf]) -> Res<Value> {
        let (found, _) = self.find_roster(places)?;
        let mut name: String = found.name.unwrap_or_default().chars().map(|c| if clean_name(&format!("a{c}")).is_ok() { c } else { ' ' }).collect();
        name = name.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(30).collect();
        name = folder_name(&name).unwrap_or_else(|_| "Added roster".into());
        let base: String = name.chars().take(26).collect();
        for n in 2..100 {
            if !self.name_taken(&name)? { break }
            name = format!("{} {n}", base.trim_end());
        }
        Ok(json!({"name": name, "left": found.other}))
    }

    /// Makes a mod of the roster. It is not switched on.
    pub fn roster_add(&mut self, places: &[PathBuf], name: &str) -> Res<Value> {
        let name = folder_name(name)?;
        if self.name_taken(&name)? { return Err("You already have a mod with that name.".into()) }
        let (found, files) = self.find_roster(places)?;
        let mods = self.home.join("mods");
        let temp = mods.join(".import"); // no mod.json directly in it, so it is no mod
        if temp.exists() { at(fs::remove_dir_all(&temp), "clear", &temp)?; }
        let write = || -> Res<()> {
            let folder = temp.join(&name);
            let to = folder.join("files").join(STATS);
            at(fs::create_dir_all(&to), "make", &to)?;
            for (part, data) in &files {
                let path = to.join(format!("{part}.BIN"));
                at(fs::write(&path, data), "write", &path)?;
            }
            let doc = json!({"name": name, "version": found.version.as_deref().unwrap_or("1.0"), "roster": true, "description": "A roster you added. It counts for new saves; a save you already play keeps its roster."});
            write_text(&folder.join("mod.json"), &format!("{doc:#}\n"))?;
            self.note_added(&name, true)?;
            at(fs::rename(&folder, mods.join(&name)), "write", &mods.join(&name)).inspect_err(|_| drop(self.note_added(&name, false)))
        };
        let result = write();
        let _ = fs::remove_dir_all(&temp);
        result?;
        let inside = self.roster_owner()?.map(|(id, _)| self.info(&id).map_or(id, |info| info.name));
        Ok(json!({"id": name, "name": name, "inside": inside, "left": found.other}))
    }

    /// Sends a roster the player added to the Recycle Bin, unless it is the one in use.
    pub fn roster_remove(&mut self, id: &str) -> Res<String> {
        if !self.added_rosters().iter().any(|r| r.folder == id) { return Err("Only a roster you added can be removed here.".into()) }
        if self.roster_picked().as_deref() == Some(&format!("{ADDED}{id}")) {
            return Err("This roster is picked on HOME. Pick another one there first.".into());
        }
        self.remove_mod(id)
    }
}

/// Before the folder's name in the id of such a choice.
pub(crate) const ADDED: &str = "added:";

/// A name that is fine to read and as a folder.
fn folder_name(text: &str) -> Res<String> {
    if text.trim().is_empty() { return Err("Type a name for the roster.".into()) }
    let name = clean_name(text)?;
    let name = name.trim_matches(['.', ' ']);
    if name.is_empty() || import::device(name) { return Err("Windows doesn't allow this name. Type another one.".into()) }
    Ok(name.into())
}

/// The name of the zip or folder, without the folders every roster lies in.
fn called(places: &[PathBuf]) -> Option<String> {
    let place = places.first()?;
    let start = if place.is_dir() { place.as_path() } else if place.extension().is_some_and(|e| e.eq_ignore_ascii_case("zip")) { return Some(place.file_stem()?.to_string_lossy().into_owned()) } else { place.parent()? };
    let plain = ["stats", "frontend", "romfs", "files", "game", "app0", "data", "downloads", "desktop"];
    start.ancestors().filter_map(Path::file_name).map(|n| n.to_string_lossy().into_owned()).find(|n| !plain.contains(&n.to_lowercase().as_str()))
}
