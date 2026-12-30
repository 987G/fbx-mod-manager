//! A second hold on the game's own files. The safety copies lie in the manager's folder, and a player deletes that folder or
//! unpacks a new manager beside it. So each original also lies beside the game's folder, on the game's drive, as a second name of
//! a file that is there anyway: it takes no time and, on the same drive, no room. A note says what is the game's own and what was
//! put in its place, and any later manager can put the game right with it. When a file is the game's own again it goes from here.
//! All of this only helps: trouble with it never stops a mod from going in or out.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::{Loader, Res, Sums, at, motions, read_json, sum, undo, write_text};

const NAME: &str = " - original files, do not delete (FBX Mod Manager)";
const LIST: &str = "originals.json";
/// Under this name what a manager without a folder left in the game is noted, only until it is out again.
const LEFT: &str = "(left by another manager)";

#[derive(Default, Deserialize, Serialize)]
struct Held { files: BTreeMap<String, One> }
#[derive(Clone, Default, Deserialize, Serialize)]
struct One {
    /// The md5 of the game's own file.
    original: String,
    /// The md5s of what managers put in its place. Nothing else is ever replaced.
    put: Vec<String>,
}

impl Loader {
    fn hold(&self) -> Option<PathBuf> {
        let game = self.game().ok()?;
        let mut name = game.file_name()?.to_os_string();
        name.push(NAME);
        Some(game.parent()?.join(name))
    }
    fn held(&self) -> Held { self.hold().and_then(|hold| read_json(&hold.join(LIST)).ok()).unwrap_or_default() }
    fn write_held(&self, held: &Held) -> Res<()> {
        let Some(hold) = self.hold() else { return Ok(()) };
        if !held.files.is_empty() {
            at(fs::create_dir_all(&hold), "make", &hold)?;
            return write_text(&hold.join(LIST), &serde_json::to_string_pretty(held).map_err(|e| e.to_string())?);
        }
        let _ = fs::remove_file(hold.join(LIST));
        // only what is empty goes: a file that is still here may be the last one of its kind
        let mut folders = Vec::new();
        let mut open = vec![hold];
        while let Some(folder) = open.pop() {
            open.extend(fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.is_dir()));
            folders.push(folder);
        }
        for folder in folders.iter().rev() { let _ = fs::remove_dir(folder); }
        Ok(())
    }

    /// Before files are swapped: `new` is what goes in. The originals have their safety copies already.
    /// `now`: the game's files are about to be replaced; else they already are, and only the safety copies can be used.
    pub(crate) fn hold_on(&self, new: &Sums, now: bool) {
        let (Some(hold), Ok(game)) = (self.hold(), self.game()) else { return };
        let mut held = self.held();
        for (rel, put) in new {
            let Some(original) = self.state.originals.get(rel) else { continue };
            let place = hold.join(rel);
            if !(place.is_file() && held.files.get(rel).is_some_and(|one| one.original == *original)) {
                if let Some(folder) = place.parent() { let _ = fs::create_dir_all(folder); }
                let _ = fs::remove_file(&place);
                // from the safety copy when it is on the game's drive; else the game's file itself, which is about to be replaced
                let there = game.join(rel);
                let own = || now && sum(&there).is_ok_and(|sum| sum == *original);
                if fs::hard_link(self.original(rel), &place).is_err() && !(own() && fs::hard_link(&there, &place).is_ok()) { continue }
            }
            let one = held.files.entry(rel.clone()).or_default();
            if one.original != *original { *one = One { original: original.clone(), put: Vec::new() }; }
            if !one.put.contains(put) { one.put.push(put.clone()); }
        }
        let _ = self.write_held(&held);
    }

    /// These files are the game's own again.
    pub(crate) fn let_go<'a>(&self, files: impl Iterator<Item = &'a String>) {
        let Some(hold) = self.hold() else { return };
        let mut held = self.held();
        for rel in files { if held.files.remove(rel).is_some() { let _ = fs::remove_file(hold.join(rel)); } }
        let _ = self.write_held(&held);
    }

    /// Files of managers that are gone, for which the game's own are held here or can be worked out. File -> (original, in the game).
    fn left_files(&self) -> Res<BTreeMap<String, (String, String)>> {
        let (game, mut out) = (self.game()?, BTreeMap::new());
        let mine = |rel: &str| self.state.installed.values().any(|files| files.contains_key(rel));
        for (rel, one) in self.held().files {
            if mine(&rel) { continue }
            let now = sum(&game.join(&rel)).unwrap_or_default();
            if one.put.contains(&now) { out.insert(rel, (one.original, now)); }
        }
        // the size comes first: gigabytes are not read at every start for this
        for file in &undo::KNOWN {
            let there = game.join(file.rel);
            if mine(file.rel) || out.contains_key(file.rel) || !fs::metadata(&there).is_ok_and(|m| m.len() == file.size) || !sum(&there).is_ok_and(|now| now == file.put) { continue }
            out.insert(file.rel.to_string(), (file.original.to_string(), file.put.to_string()));
        }
        Ok(out)
    }

    /// Puts the game's own files back that a manager without a folder left changed. Returns how many. Everything or nothing: when
    /// one original is neither held nor can be made, nothing is touched.
    pub fn put_right(&mut self) -> Res<usize> {
        if self.other_home().is_some() { return Ok(0) } // that manager is still there, and can be asked
        let left = self.left_files()?;
        if left.is_empty() { return Ok(0) }
        let _closed = self.hold_game_closed()?;
        let (hold, game) = (self.hold(), self.game()?);
        // room for the safety copies here, and for one more of each beside the game's files
        let need: u64 = left.keys().filter_map(|rel| fs::metadata(game.join(rel)).ok()).map(|m| m.len()).sum();
        crate::made::room_for(&game, need, &self.home, need)?;
        let _quiet = motions::Quiet;
        motions::step("Restoring the game's own files", 0.0);
        for (rel, (original, now)) in &left {
            let safe = self.original(rel);
            if safe.is_file() && sum(&safe)? == *original { continue }
            if let Some(folder) = safe.parent() { at(fs::create_dir_all(folder), "make", folder)?; }
            let part = crate::beside(&safe);
            let _ = fs::remove_file(&part);
            let kept = hold.as_ref().map(|hold| hold.join(rel)).filter(|path| path.is_file());
            match kept {
                Some(path) => if fs::hard_link(&path, &part).is_err() { at(fs::copy(&path, &part), "write", &part)?; },
                None => {
                    let file = undo::KNOWN.iter().find(|f| f.rel == rel && f.put == now).ok_or_else(|| format!("The game's own {rel} is not held anywhere. Nothing was changed."))?;
                    undo::undo(file, &game.join(rel), &part).inspect_err(|_| drop(fs::remove_file(&part)))?;
                }
            }
            if sum(&part)? != *original {
                let _ = fs::remove_file(&part);
                return Err(format!("The game's own {} could not be restored. Nothing was changed.", rel.rsplit('/').next().unwrap_or(rel)));
            }
            at(fs::rename(&part, &safe), "write", &safe)?;
        }
        for (rel, (original, now)) in &left {
            self.state.originals.insert(rel.clone(), original.clone());
            self.state.installed.entry(LEFT.to_string()).or_default().insert(rel.clone(), now.clone());
        }
        self.save()?;
        self.put_left_back()?;
        Ok(left.len())
    }

    /// At a manager's start: what went in before there was this hold gets it too, where that costs nothing.
    pub(crate) fn hold_what_is_in(&mut self) {
        let _ = self.put_left_back();
        let files: Sums = self.state.installed.values().flatten().map(|(rel, md5)| (rel.clone(), md5.clone())).collect();
        let held = self.held();
        if files.iter().any(|(rel, md5)| !held.files.get(rel).is_some_and(|one| one.put.contains(md5))) { self.hold_on(&files, false); }
    }

    /// What went in before there was this hold, on another drive than the manager's: a link can't be made, so it takes a copy.
    pub fn hold_missing(&self) -> Vec<String> {
        let (Some(hold), held) = (self.hold(), self.held()) else { return Vec::new() };
        let mut out: Vec<String> = self.state.installed.iter().filter(|(name, _)| *name != LEFT).flat_map(|(_, files)| files)
            .filter(|(rel, put)| self.state.originals.contains_key(*rel) && self.original(rel).is_file()
                && !(hold.join(rel).is_file() && held.files.get(*rel).is_some_and(|one| one.put.contains(*put))))
            .map(|(rel, _)| rel.clone()).collect();
        out.sort();
        out.dedup();
        out
    }

    /// Copies them, once. The room is looked at first, and each copy is proven before it counts. Returns how many.
    pub fn hold_copy(&self) -> Res<usize> {
        let missing = self.hold_missing();
        let (Some(hold), false) = (self.hold(), missing.is_empty()) else { return Ok(0) };
        let need: u64 = missing.iter().filter_map(|rel| fs::metadata(self.original(rel)).ok()).map(|m| m.len()).sum();
        motions::room(&self.game()?, need).map_err(|e| format!("The game's own files could not be kept in a second place yet. {e} Until then, don't delete the manager's folder while a mod is on."))?;
        let _quiet = motions::Quiet;
        let mut held = self.held();
        for rel in &missing {
            motions::step("Keeping your game's own files in a second place", 0.0);
            let (place, original) = (hold.join(rel), &self.state.originals[rel]);
            if let Some(folder) = place.parent() { at(fs::create_dir_all(folder), "make", folder)?; }
            let part = crate::beside(&place);
            let _ = fs::remove_file(&part);
            let good = motions::copy(&self.original(rel), &part).and_then(|()| at(fs::OpenOptions::new().write(true).open(&part).and_then(|f| f.sync_all()), "write", &part)).and_then(|()| sum(&part));
            if good.as_ref() != Ok(original) {
                let _ = fs::remove_file(&part);
                return Err(good.err().unwrap_or_else(|| format!("The safety copy of {rel} is damaged. It was not kept in a second place.")));
            }
            at(fs::rename(&part, &place), "write", &place)?;
            let one = held.files.entry(rel.clone()).or_default();
            if one.original != *original { *one = One { original: original.clone(), put: Vec::new() }; }
            for put in self.state.installed.values().filter_map(|files| files.get(rel)) { if !one.put.contains(put) { one.put.push(put.clone()); } }
            self.write_held(&held)?; // each for itself: what is cut off goes on at the next start
        }
        Ok(missing.len())
    }

    /// Also what a power cut stopped in the middle.
    pub(crate) fn put_left_back(&mut self) -> Res<()> {
        if !self.state.installed.contains_key(LEFT) { return Ok(()) }
        self.set_files(LEFT, &BTreeMap::new()).map(|_| ())
    }
}

/// Whether `path` lies in the hold of some game, for lists that should not show it.
pub fn is_hold(path: &Path) -> bool { path.file_name().is_some_and(|name| name.to_string_lossy().ends_with(NAME)) }
