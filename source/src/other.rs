//! Two managers on one game: the second one must not take the first one's files for the game's own.
//! The manager that has files in the game leaves a note with its folder beside it.

use std::fs;
use std::path::{Path, PathBuf};

use serde_json::Value;

use crate::{Loader, Res, write_text};

const NOTE: &str = "FBX Mod Manager.txt";
/// What the library of Simulation++ has in it. For managers from before the note.
const LIBRARY: &[u8] = b"Simulation++ for PS5";

fn same(a: &Path, b: &Path) -> bool {
    a == b || fs::canonicalize(a).ok().is_some_and(|a| fs::canonicalize(b).is_ok_and(|b| a == b))
}

/// Whether the manager in this folder has files in the game. `dll`: the library in the game now, its md5. An entry whose library
/// is gone (a virus scanner, a repair) does not count.
fn has_files_in(home: &Path, dll: Option<&str>) -> bool {
    let state: Value = fs::read(home.join("state.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    let some = |v: &Value| v.as_object().is_some_and(|o| !o.is_empty());
    let library = |v: &Value| dll.is_some() && v["new"].as_str() == dll;
    state["libraries"].as_object().is_some_and(|all| all.values().any(library)) || state["installed"].as_object().is_some_and(|mods| mods.values().any(some))
}

impl Loader {
    fn dll_now(&self) -> Option<String> {
        let dll = self.dll();
        if dll.is_file() { crate::sum(&dll).ok() } else { None }
    }

    fn note(&self) -> PathBuf {
        self.program().join(NOTE)
    }

    fn noted_home(&self) -> Option<PathBuf> {
        let text = fs::read_to_string(self.note()).ok()?;
        text.lines().nth(1).map(str::trim).filter(|line| !line.is_empty()).map(PathBuf::from)
    }

    /// The folder of another manager that still has files in this game.
    fn other_home(&self) -> Option<PathBuf> {
        self.noted_home().filter(|home| !same(home, &self.home) && has_files_in(home, self.dll_now().as_deref()))
    }

    /// Leaves the note, or takes it away when nothing of this manager is in the game. It only helps, so trouble with it is
    /// no reason to stop.
    pub(crate) fn leave_note(&self) {
        if self.other_home().is_some() || !self.program().is_dir() {
            return;
        }
        if has_files_in(&self.home, self.dll_now().as_deref()) {
            let text = format!("The mods in this game were put in by the FBX Mod Manager in this folder:\r\n{}\r\n", self.home.display());
            if fs::read_to_string(self.note()).ok().as_ref() != Some(&text) {
                let _ = write_text(&self.note(), &text);
            }
        } else if self.noted_home().is_some() {
            let _ = fs::remove_file(self.note());
        }
    }

    /// Before a mod with files goes in. A mod of this manager being on already says that the game is its own.
    pub(crate) fn no_other_manager(&self) -> Res<()> {
        let how = "Open the manager there and press ALL OFF. Then switch it on here.";
        if let Some(home) = self.other_home() {
            return Err(format!("The game already has mods from another FBX Mod Manager folder: {}. {how} Nothing was changed.", home.display()));
        }
        let mine = has_files_in(&self.home, self.dll_now().as_deref()) || self.noted_home().is_some_and(|home| same(&home, &self.home));
        let theirs = || fs::read(self.dll()).is_ok_and(|dll| dll.windows(LIBRARY.len()).any(|w| w == LIBRARY));
        if !mine && theirs() {
            return Err(format!("The game already has Simulation++ from another FBX Mod Manager folder. {how} Nothing was changed."));
        }
        Ok(())
    }
}
