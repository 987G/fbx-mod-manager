//! SAVE BACKUPS (from the Switch manager's savebackups.py): the list of copies, a copy before the first game with other
//! mods, and putting one back. A restore first copies the backup beside the saves, then backs up the saves of now, then
//! swaps the two folders. saves\restore.json is there while that is not finished, so that a power cut is mended next time.

use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::{Loader, Mode, Res, at, read_json, saves, write_text};

const NOTE: &str = "restore.json";
/// Which mods the last game was played with.
const MET: &str = "saves-met.json";
const SETTINGS: &str = "settings.json";
const AUTO: &str = "auto_save_backups";

/// One copy of the saves.
#[derive(Debug, PartialEq)]
pub struct Backup {
    /// The name of its folder.
    pub id: String,
    /// "2026-12-28-0837", on this PC's clock.
    pub when: String,
    /// "before Simulation++ 0.9", "by hand".
    pub why: String,
    pub size: u64,
}

fn size(folder: &Path) -> u64 {
    fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| match entry.metadata() {
        Ok(m) if m.is_dir() => size(&entry.path()),
        Ok(m) => m.len(),
        Err(_) => 0,
    }).sum()
}

/// "2026-12-28-0837 why" -> its two halves.
fn read_name(name: &str) -> Option<(&str, &str)> {
    let (when, why) = name.split_once(' ')?;
    let shape: String = when.chars().map(|c| if c.is_ascii_digit() { '0' } else { c }).collect();
    (shape == "0000-00-00-0000").then_some((when, why))
}

fn beside(saves: &Path, end: &str) -> PathBuf {
    saves.with_file_name(format!("{}.ps5mod-{end}", saves.file_name().unwrap_or_default().to_string_lossy()))
}

fn clear(folder: &Path) -> Res<()> {
    if folder.exists() { at(fs::remove_dir_all(folder), "clear", folder) } else { Ok(()) }
}

impl Loader {
    pub(crate) fn saves_folder(&self) -> PathBuf {
        self.program().join("_sd")
    }

    /// The copies there are, the newest first.
    pub fn save_backups(&self) -> Vec<Backup> {
        let mut out: Vec<Backup> = fs::read_dir(self.home.join("saves")).into_iter().flatten().flatten()
            .filter(|entry| entry.file_type().is_ok_and(|t| t.is_dir()))
            .filter_map(|entry| {
                let id = entry.file_name().into_string().ok()?;
                let (when, why) = read_name(&id).map(|(a, b)| (a.to_string(), b.to_string()))?;
                Some(Backup { id, when, why, size: size(&entry.path()) })
            }).collect();
        out.sort_by(|a, b| b.id.cmp(&a.id));
        out
    }

    pub fn auto_backups(&self) -> bool {
        self.setting(AUTO).unwrap_or(true)
    }

    pub fn set_auto_backups(&self, on: bool) -> Res<()> {
        self.set_setting(AUTO, on)
    }

    pub(crate) fn setting(&self, key: &str) -> Option<bool> {
        read_json::<Value>(&self.home.join(SETTINGS)).ok().and_then(|v| v[key].as_bool())
    }

    pub(crate) fn set_setting(&self, key: &str, on: bool) -> Res<()> {
        let path = self.home.join(SETTINGS);
        let mut all: BTreeMap<String, Value> = if path.exists() { read_json(&path)? } else { BTreeMap::new() };
        all.insert(key.into(), json!(on));
        write_text(&path, &json!(all).to_string())
    }

    /// What has to be done before the game starts, the copy of the saves before the first game with other mods included.
    pub(crate) fn before_start(&mut self) -> Res<()> {
        self.finish_restore()?;
        let had = self.state.more.backups.clone();
        self.fixes_before_start();
        if let Err(e) = self.code_again() { crate::report::note(&self.home, &format!("code mods again: {e}")); } // the game starts without them too
        self.keep_vsync()?;
        self.before_play()?;
        self.fill_tokens()?;
        self.write_songs().map_err(|e| format!("The song list of Music+ could not be written, so the game was not started. {e}"))?;
        if !self.auto_backups() {
            return Ok(());
        }
        let mut on = BTreeMap::new();
        for name in self.mods()? {
            // a broken mod does not stop PLAY
            if let (Ok(info), Ok(mode)) = (self.info(&name), self.mode(&name)) && mode != Mode::Off {
                on.insert(name, info.version);
            }
        }
        let path = self.home.join(MET);
        if read_json::<BTreeMap<String, String>>(&path).ok().as_ref() == Some(&on) {
            return Ok(());
        }
        if self.state.more.backups == had {
            self.backup(saves::OTHER_MODS, None)
                .map_err(|e| format!("Your saves could not be backed up, so the game was not started. {e}"))?;
        }
        write_text(&path, &json!(on).to_string())
    }

    /// FastballX's own window shows and moves saves too.
    pub(crate) fn hold_fastballx_closed(&self) -> Res<Option<fs::File>> {
        match OpenOptions::new().read(true).write(true).open(self.config.fastballx.join("FastballX.exe")) {
            Ok(file) => Ok(Some(file)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(_) => Err("FastballX is open. Close it first, then try again.".into()),
        }
    }

    /// Puts a copy back as the saves the game uses. The saves of now are backed up first.
    pub fn restore_saves(&mut self, id: &str) -> Res<()> {
        self.finish_restore()?;
        if !self.save_backups().iter().any(|b| b.id == id) {
            return Err("That backup is not there any more.".into());
        }
        let from = self.home.join("saves").join(id);
        self.replace_saves(&from, saves::RESTORE, Some(id), |_| Ok(()))
    }

    /// Changes the saves the game uses: `change` works on a copy, which takes their place once the saves of now are
    /// backed up. All or nothing.
    pub(crate) fn change_saves(&mut self, label: &str, change: impl FnOnce(&Path) -> Res<()>) -> Res<()> {
        self.replace_saves(&self.saves_folder(), label, None, change)
    }

    fn replace_saves(&mut self, from: &Path, label: &str, spare: Option<&str>, change: impl FnOnce(&Path) -> Res<()>) -> Res<()> {
        let _closed = self.hold_game_closed()?;
        let _fastballx = self.hold_fastballx_closed()?;
        self.finish_restore()?;
        let (folder, live) = (self.home.join("saves"), self.saves_folder());
        let (new, old, note) = (beside(&live, "new"), beside(&live, "old"), folder.join(NOTE));
        if live.is_symlink() {
            return Err(format!("{} is a link to another folder, so the manager leaves these saves alone.", live.display()));
        }
        if old.exists() {
            return Err(format!("The folder {} is in the way; move it somewhere else, then try again.", old.display()));
        }
        at(fs::create_dir_all(&folder), "make", &folder)?;
        write_text(&note, r#"{"phase":"copying"}"#)?;
        let result = self.swap_saves(from, label, spare, change, &live, &new, &old, &note);
        if !old.exists() {
            clear(&new)?;
            at(fs::remove_file(&note), "clear", &note)?;
        }
        result
    }

    #[expect(clippy::too_many_arguments, reason = "the places are worked out once, above")]
    fn swap_saves(&mut self, from: &Path, label: &str, spare: Option<&str>, change: impl FnOnce(&Path) -> Res<()>, live: &Path, new: &Path, old: &Path, note: &Path) -> Res<()> {
        clear(new)?;
        if saves::copy_folder(from, new).map_err(|e| format!("{e} Your saves were left as they were."))? == 0 {
            return Err("There are no saves in it.".into());
        }
        change(new)?;
        self.backup(label, spare).map_err(|e| format!("Nothing was changed, because your present saves could not be backed up: {e}"))?;
        write_text(note, r#"{"phase":"ready"}"#)?;
        if live.exists() {
            at(fs::rename(live, old), "move", live)?;
        }
        if let Err(e) = fs::rename(new, live) {
            if old.exists() {
                at(fs::rename(old, live), "put back", live)?;
            }
            return Err(format!("A file or folder of your saves cannot be changed ({e}). Your saves were left as they were."));
        }
        let _ = fs::remove_dir_all(old); // what is left is cleared the next time
        Ok(())
    }

    /// Ends a restore that was cut short: the saves of before are whole in their place, or the new ones are.
    pub fn finish_restore(&mut self) -> Res<()> {
        let folder = self.home.join("saves");
        let note = folder.join(NOTE);
        if !note.exists() {
            return Ok(());
        }
        let _closed = self.hold_game_closed()?;
        let live = self.saves_folder();
        let (new, old) = (beside(&live, "new"), beside(&live, "old"));
        let ready = read_json::<Value>(&note).is_ok_and(|v| v["phase"] == "ready");
        if ready && new.exists() && old.exists() {
            if live.exists() { // a game started without the manager began new saves meanwhile
                let kept = self.backup("made while a backup was put back", None)?;
                if kept.is_some() || size(&live) == 0 { clear(&live)? }
            }
            at(fs::rename(&new, &live), "move", &new)?;
        } else if !live.exists() && old.exists() {
            at(fs::rename(&old, &live), "move", &old)?;
        } else if !live.exists() && new.exists() && ready { // there were no saves before
            at(fs::rename(&new, &live), "move", &new)?;
        }
        clear(&new)?;
        if live.exists() {
            clear(&old)?;
        }
        at(fs::remove_file(&note), "clear", &note)
    }
}
