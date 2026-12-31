//! Mods of ours that no longer come with the manager. A new version is unzipped over the old folder, so their folders would
//! stay, and one that is on would stay in the game. At the first start they are switched off and go to the Recycle Bin.

use std::collections::BTreeSet;
use std::fs;

use crate::{Loader, Mode, Res, code, import, sum};

/// Folder, the md5s of its code.json in every version there was, what the player is told, and that code.json itself: a mod that
/// was switched on in a manager folder that is gone is still in the game, and nothing else knows its places.
type Gone<'a> = (&'a str, &'a [&'a str], &'a str, &'a str);
const GONE: [Gone; 1] = [("Stuff Counts", &["f0c20f030d575d06704e2d25df2f9e6a", "1ac68003afcd496b89db16db63842be6"], "Stuff Counts is gone: it was switched off. A new overall rating is planned as part of Real Baseball Overhaul.", include_str!("stuff-counts.json"))];

impl Loader {
    /// Takes them out of the game and the list. Returns what to tell the player; nothing when there was none.
    pub fn retire(&mut self) -> Res<Vec<String>> { self.retire_these(&GONE) }

    #[doc(hidden)]
    pub fn retire_these(&mut self, gone: &[Gone]) -> Res<Vec<String>> {
        let mut said = Vec::new();
        for (name, known, words, code) in gone {
            let folder = self.home.join("mods").join(name);
            if !folder.exists() { // taken away by hand, or it never was in this folder
                self.forget_in_sets(name)?;
                if self.still_in(code)? { said.push((*words).to_string()); }
                continue;
            }
            // only ours, unchanged: somebody may have made a mod of the same name, or changed this one
            let names: BTreeSet<String> = fs::read_dir(&folder).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().to_lowercase()).collect();
            if names != ["code.json", "mod.json"].map(String::from).into() || !sum(&folder.join("code.json")).is_ok_and(|now| known.contains(&now.as_str())) { continue }
            match self.mode(name)? {
                Mode::Off => {}
                Mode::Foreign => continue, // something else is at its places: it stays in the list, where the card says so
                Mode::On | Mode::Partly => { self.uninstall(name)?; }
            }
            self.forget_in_sets(name)?;
            import::recycle(&folder)?;
            self.note_added(name, false)?;
            said.push((*words).to_string());
        }
        Ok(said)
    }

    /// Takes these places out of the game if they are in it and nobody who is still there put them in.
    fn still_in(&mut self, text: &str) -> Res<bool> {
        if text.is_empty() || self.other_home().is_some() { return Ok(false) }
        let places = code::parse(text, "a mod that is gone")?;
        if !matches!(code::mode(&self.program(), &places)?, Mode::On | Mode::Partly) || self.code_rival("", &places)?.is_some() { return Ok(false) }
        let held = self.hold_game_closed()?;
        code::switch(&self.program(), &self.home.join("originals").join("program"), self.game().ok().as_deref(), held, &places, false)?;
        Ok(true)
    }
}
