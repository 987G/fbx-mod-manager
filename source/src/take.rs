//! Taking a game over from a manager in another folder: somebody unpacked a new version beside the old one, or has deleted the
//! old one. Nobody has to open the old manager for it. Its folder is only read, apart from its own notes when its mods go out.

use std::fs;
use std::path::Path;

use serde_json::{Value, json};

use crate::sets::Set;
use crate::{Loader, Res, at, names, read_json};

/// What comes along when this folder has none of it yet. The rest of the old folder is either noted anew or not needed.
const FOLDERS: [&str; 5] = ["music", "roster", "saves", "motions", "made"];
const FILES: [&str; 7] = ["sets.json", "settings.json", "songs.json", "apart.json", "careers.json", "saves-met.json", "added.json"];

/// The same files under another name on the same drive, else copies. The old folder keeps everything.
fn link(from: &Path, to: &Path) -> Res<()> {
    if from.is_dir() {
        at(fs::create_dir_all(to), "make", to)?;
        for entry in at(fs::read_dir(from), "read", from)? {
            let entry = at(entry, "read", from)?;
            link(&entry.path(), &to.join(entry.file_name()))?;
        }
        return Ok(());
    }
    // small files are written in place here and there: a copy of their own; the large ones are only ever swapped
    let large = fs::metadata(from).is_ok_and(|m| m.len() > 1 << 20);
    if large && fs::hard_link(from, to).is_ok() { return Ok(()) }
    at(fs::copy(from, to), "write", to).map(|_| ())
}

/// What puts whole files into the game, the first of its files, all of them, and that first one as each public version makes it.
type Whole<'a> = (&'a str, &'a [&'a str], &'a [&'a str]);
const WHOLE: [Whole; 4] = [
    ("The real pitching motions", &["PS4/ANIMATION/PITCHERSTREAM.BBS", "PS4/ANIMATION/MLBPITCHINGCORE.XBN", "FRONTEND/CREATEPLAYER/CREATEPLAYERANIMDEFNS.XML"], &["e1eb505f803f8fa3d79a271fb82e7e00", "0dae628817cd64f23e2919c95bc578ef", "9e3d665ca69bddeeab372fd5e27f02f9"]),
    ("RTTS Equipment Unlocked", &["FRONTEND/RTTS/INVENTORYDATA.XML", "FRONTEND/RTTS/INVQUANTITYDATA.XML", "PS5/LIVECONTENT/LIVE.TEX"], &["7ad0027b92b76e0c6d6cb4214ba757c3", "2aed7f67ef310fbe33aaecd2b5e01803"]),
    ("Real Rosters 2027", &["FRONTEND/STATS/ROSTERS.BIN", "FRONTEND/STATS/ROSTERS_INJ.BIN", "FRONTEND/STATS/ROSTERS_LIVE.BIN", "FRONTEND/STATS/PLAYERS.BIN", "FRONTEND/STATS/PLAYERS_INJ.BIN",
        "FRONTEND/STATS/PLAYERS_LIVE.BIN", "FRONTEND/STATS/STATS.BIN", "FRONTEND/STATS/STATS_INJ.BIN", "FRONTEND/STATS/STATS_LIVE.BIN"], &["3afe8c23e82364ce7e1769bcb6475d6b", "08023ef0f1366363163862f86042cf20", "1539ec9aaab75b3c91dbe12b97091036", "05467b94efe18ee340047bff8ebaba4d", "3182f24687022107146f3394d722535c"]),
    ("The menus with the new pitches", &["PS5/UI/CREATEPLAYEROPTIONS.PS5_EN", "PS5/UI/FRONTEND/FRONTEND.PS5"], &["a9d3dcce7e4e433c412d5516e81426d1"]),
];

impl Loader {
    /// For the window: the other manager's folder, if this game holds its mods.
    pub fn other_manager(&self) -> Value { json!({"home": self.other_home().map(|home| home.display().to_string())}) }

    /// Songs, rosters, sets, backups of saves and what was built for the motions. What this folder has already stays.
    fn bring(&self, old: &Path) -> Res<()> {
        // a mod somebody added themselves has a folder of its own
        let added: std::collections::BTreeMap<String, bool> = read_json(&old.join("added.json")).unwrap_or_default();
        for name in added.keys().map(String::as_str).chain([crate::roster::MOD]) {
            let (from, to) = (old.join("mods").join(name), self.home.join("mods").join(name));
            if from.join("mod.json").is_file() && !to.exists() { link(&from, &to)?; }
        }
        // a folder in which nothing was ever done has settings all the same: those of the first start
        if ["sets.json", "music/picks.json", "roster/edits.json"].iter().all(|kept| !self.home.join(kept).exists()) {
            for name in ["settings.json", "songs.json", "apart.json"] {
                if old.join(name).is_file() { let _ = fs::remove_file(self.home.join(name)); }
            }
        }
        for name in FOLDERS.iter().chain(&FILES) {
            let (from, to) = (old.join(name), self.home.join(name));
            let empty = || fs::read_dir(&to).is_ok_and(|mut all| all.next().is_none());
            if from.exists() && (!to.exists() || empty()) { link(&from, &to)?; }
        }
        Ok(())
    }

    /// The other manager's mods go out, the same ones of this folder go in, with their switches. All or nothing as far as
    /// the first half goes: if it fails, the game still holds the other manager's.
    pub fn take_over(&mut self) -> Res<Vec<String>> {
        let Some(home) = self.other_home() else { return Ok(Vec::new()) };
        drop(self.hold_game_closed()?);
        let mut old = Loader::new(&home)?;
        if old.program() != self.program() {
            return Err(format!("The manager in {} belongs to another FastballX folder now. Open it and press ALL OFF there.", home.display()));
        }
        let was = names::known_here(&self.home, old.as_now()?);
        old.all_off()?;
        old.leave_note(); // nothing of it is in the game any more, so the note goes
        let mut said = Vec::new();
        if let Err(e) = self.bring(&home) { said.push(format!("Not everything of yours could be brought along: {e} It is all still in {}.", home.display())); }
        if let Err(e) = names::settle(&self.home) { said.push(e); }
        let mut now = Loader::new(&self.home)?; // with the files that came along
        let known = now.mods()?;
        let missing: Vec<String> = was.mods.iter().filter(|(name, on)| **on && !known.contains(name)).map(|(name, _)| name.clone()).collect();
        let to = Set { mods: was.mods.into_iter().filter(|(name, _)| known.contains(name)).collect(), ..was };
        let roster = to.roster.clone();
        let back = now.go(&Set { roster: None, ..to });
        if let Some(id) = roster { let _ = now.choose_roster(&id); } // only where this one has a choice of rosters
        *self = now;
        back.map_err(|e| format!("The other manager's mods are out of the game, but not all of them could be switched on here: {e}"))?;
        if !missing.is_empty() { said.push(format!("Not in this version: {}.", missing.join(", "))); }
        Ok(said)
    }

    /// Asked at every start: what a manager folder that is gone left in the game is taken out. Returns what to say.
    pub fn left_behind(&mut self) -> Res<Vec<String>> {
        let right = self.put_right()?;
        if right > 0 && !self.orphan() { return Ok(vec![format!("An FBX Mod Manager folder that is gone had changed {right} of your game's files. They are the game's own again. Switch on here what you want to use.")]) }
        let (orphan, gone) = (self.orphan(), self.gone_home());
        if !orphan && gone.is_none() { return Ok(Vec::new()) }
        let place = gone.map_or(String::new(), |home| format!(": {}", home.display()));
        if let Some(how) = self.lost_files() { return Ok(vec![format!("Your mods were switched on in an FBX Mod Manager folder that is gone{place}."), how]) }
        if !orphan { self.drop_note(); return Ok(Vec::new()) } // nothing of it is left
        self.clear_orphan()?;
        self.drop_note();
        Ok(vec![format!("Your mods were switched on in an FBX Mod Manager folder that is gone{place}. Its Real Baseball Overhaul was taken out of the game. Switch it on again here.")])
    }

    /// Large files of ours are in the game, but the game's own went away with the folder they were kept in.
    pub(crate) fn lost_files(&self) -> Option<String> {
        let game = self.game().ok()?;
        let lost: Vec<&Whole> = WHOLE.iter().filter(|(_, files, built)| !self.state.originals.contains_key(files[0]) && crate::sum(&game.join(files[0])).is_ok_and(|now| built.contains(&now.as_str()))).collect();
        if lost.is_empty() { return None }
        let (names, files) = (lost.iter().map(|l| l.0).collect::<Vec<_>>().join(" and "), lost.iter().flat_map(|l| l.1.iter().copied()).collect::<Vec<_>>().join(", "));
        Some(format!("Still in the game: {names}. The game's own files for that are in the folder of the manager that put it in. If you still have that folder, open the manager in it and press ALL OFF. If it is in the Recycle Bin, put it back and start this manager again: it offers to move everything here. If it is gone, copy these files from your own copy of the game, then use Tools > Repair in FastballX: {files}."))
    }

    /// The other manager's folder is gone, and only its library is still in the game. It was put beside the program, so it
    /// can simply be taken away.
    pub(crate) fn clear_orphan(&self) -> Res<()> {
        let _closed = self.hold_game_closed()?;
        at(fs::remove_file(self.dll()), "remove", &self.dll())?;
        let _ = fs::remove_file(self.program().join(crate::parts::WISHES));
        let own = self.program().join(crate::parts::OWN);
        // only what our managers put there: settings.txt is the player's
        for name in ["PITCHERSLIDE.XBN", "motions.txt", "status.txt"] { let _ = fs::remove_file(own.join(name)); }
        let _ = fs::remove_dir(own); // refused unless it is empty
        self.leave_note();
        Ok(())
    }
}
