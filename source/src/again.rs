//! FastballX builds the game's program anew when it is repaired or updated, and every code mod is off then. This puts back what
//! was on, by itself. Whether it was built anew is told by FastballX's own record, which it writes last in every build: with the
//! same record a mod that is off was switched off by somebody, and stays off.

use std::collections::BTreeSet;
use std::fs;

use serde::{Deserialize, Serialize};

use crate::{Loader, Mode, Res, code, report};

const RECORD: &str = "fastballx-install.json";

#[derive(Default, Clone, PartialEq, Serialize, Deserialize)]
pub(crate) struct CodeOn {
    /// FastballX's folder, and the checksum of its record when the mods below were seen in the program.
    folder: String,
    built: String,
    on: BTreeSet<String>,
}

impl Loader {
    /// None while FastballX builds, or before it ever did.
    fn build_record(&self) -> Option<String> {
        self.program().join("mlb26.exe").is_file().then_some(())?;
        fs::read(self.program().join(RECORD)).ok().map(|record| format!("{:016x}", code::fnv64(&record)))
    }

    /// Every code mod of the list, and how it is now. A broken one is not in it.
    fn code_modes(&self) -> Res<Vec<(String, Mode)>> {
        let inside = self.hidden()?;
        Ok(self.mods()?.into_iter().filter(|name| !inside.contains(name) && self.code(name).is_ok_and(|places| !places.is_empty()))
            .filter_map(|name| { let mode = self.mode(&name).ok()?; Some((name, mode)) }).collect())
    }

    fn write_code_on(&mut self, note: CodeOn) -> Res<()> {
        if self.state.code_on.as_ref() == Some(&note) { return Ok(()) }
        self.state.code_on = Some(note);
        self.save()
    }

    /// What is in the program, noted. What something else sits on now is still wanted.
    fn see_code(&mut self, built: String) -> Res<()> {
        let before = self.state.code_on.take().unwrap_or_default();
        let on = self.code_modes()?.into_iter().filter(|(name, mode)| *mode == Mode::On || (*mode == Mode::Foreign && before.on.contains(name))).map(|(name, _)| name).collect();
        let note = CodeOn { folder: self.config.fastballx.display().to_string(), built, on };
        self.state.code_on = Some(before.clone());
        if note == before { Ok(()) } else { self.write_code_on(note) }
    }

    /// After a switch. Until the others are back in a program built anew, only this one changes in the note.
    pub(crate) fn remember_code(&mut self, name: &str, on: bool) -> Res<()> {
        let Some(built) = self.build_record() else { return Ok(()) };
        let folder = self.config.fastballx.display().to_string();
        match self.state.code_on.clone() {
            Some(mut note) if note.folder == folder && note.built != built => {
                if on { note.on.insert(name.into()); } else { note.on.remove(name); }
                self.write_code_on(note)
            }
            _ => self.see_code(built),
        }
    }

    /// The player wants these off, also those that could not be touched.
    pub(crate) fn forget_code(&mut self, off: impl Fn(&str) -> bool) -> Res<()> {
        let Some(mut note) = self.state.code_on.clone() else { return Ok(()) };
        note.on.retain(|name| !off(name));
        self.write_code_on(note)
    }

    /// Puts the code mods back after FastballX built the program anew. Returns what to tell the player; nothing when nothing was
    /// done. One that no longer fits stays off, is said once, and gets its next chance with the next build.
    pub fn code_again(&mut self) -> Res<Vec<String>> {
        let Some(built) = self.build_record() else { return Ok(Vec::new()) };
        let folder = self.config.fastballx.display().to_string();
        let note = match self.state.code_on.clone() {
            Some(note) if note.built != built && note.folder == folder => note,
            Some(note) if note.built != built => return Ok(Vec::new()), // another FastballX: not without being asked
            _ => { self.see_code(built)?; return Ok(Vec::new()) }
        };
        let modes = self.code_modes()?;
        let (mut back, mut said) = (Vec::new(), Vec::new());
        if modes.iter().any(|(name, mode)| note.on.contains(name) && *mode != Mode::On) { drop(self.hold_game_closed()?); }
        for (name, mode) in modes.into_iter().filter(|(name, _)| note.on.contains(name)) {
            match mode {
                Mode::On => continue,
                Mode::Foreign => { said.push(format!("{name} does not fit this version of FastballX, so it stays off.")); continue }
                Mode::Partly => { if let Err(e) = self.uninstall(&name) { said.push(format!("{name} stayed off: {e}")); continue } }
                Mode::Off => {}
            }
            match self.install(&name) {
                Ok(_) => back.push(name),
                Err(e) => said.push(format!("{name} stayed off: {e}")),
            }
        }
        // the wishes stay as they were, also of what did not fit
        self.write_code_on(CodeOn { built, ..note })?;
        if !back.is_empty() { said.insert(0, format!("FastballX built the game's program anew. Switched on again: {}.", back.join(", "))); }
        for line in &said { report::note(&self.home, line); }
        Ok(said)
    }
}
