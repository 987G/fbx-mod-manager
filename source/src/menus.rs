//! The game's menus with the pitches a library brings (`menus.json` in the folder of a small mod). Such a mod says with `part` in its
//! mod.json which part it belongs to, and is no entry of the list: it goes in after the library of the mod with that part, and comes
//! out before it. Without it the part works all the same, only the pitches cannot be picked, so a game whose menus are another
//! version stops nothing: the part's card says it.

use std::fs;
use std::path::Path;

use md5::{Digest, Md5};
use serde::Deserialize;

use crate::equipment::Made;
use crate::parts::Wishes;
use crate::{Loader, Mode, Res, at};

pub const FILE: &str = "menus.json";
const LARGEST: usize = 64 << 20;

#[derive(Deserialize)]
struct Steps { files: Vec<One> }
#[derive(Deserialize)]
struct One { file: String, original_md5: String, original_size: usize, new_md5: String, new_size: usize, steps: Vec<Step> }
/// A piece of the game's own file, or bytes of ours in hex.
#[derive(Deserialize)]
#[serde(untagged)]
enum Step { Own { from: usize, length: usize }, New { new: String } }

fn sum(bytes: &[u8]) -> String { Md5::digest(bytes).iter().map(|b| format!("{b:02x}")).collect() }

fn hex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.is_ascii() { return None }
    (0..text.len()).step_by(2).map(|i| u8::from_str_radix(&text[i..i + 2], 16).ok()).collect()
}

/// None: the steps do not fit the file.
fn build(own: &[u8], steps: &[Step], size: usize) -> Option<Vec<u8>> {
    if size > LARGEST { return None }
    let mut out = Vec::with_capacity(size);
    for step in steps {
        match step {
            Step::Own { from, length } => out.extend_from_slice(own.get(*from..from.checked_add(*length)?)?),
            Step::New { new } => out.extend(hex(new)?),
        }
        if out.len() > size { return None }
    }
    (out.len() == size).then_some(out)
}

/// Makes the files in `folder`, from the game's own. All are checked before the first one is written.
pub(crate) fn make(loader: &Loader, from: &Path, folder: &Path, files: &[&'static str], told: &mut dyn FnMut(u64)) -> Res<Vec<Made>> {
    let path = from.join(FILE);
    let damaged = || format!("{} is damaged. Get the mod again. Nothing was changed.", path.display());
    let all: Steps = serde_json::from_slice(&at(fs::read(&path), "read", &path)?).map_err(|_| damaged())?;
    if all.files.len() != files.len() { return Err(damaged()) }
    let mut out = Vec::new();
    for name in files {
        let one = all.files.iter().find(|one| one.file == *name).ok_or_else(damaged)?;
        let own = loader.own_file(name).ok_or_else(|| format!("{name} is missing in the game folder."))?;
        let own = at(fs::read(&own), "read", &own)?;
        if own.len() != one.original_size || sum(&own) != one.original_md5 {
            return Err("The new pitches can't be picked in the menus, because your game has other menu files than version 01.018.000. Everything else works.".into());
        }
        let new = build(&own, &one.steps, one.new_size).filter(|new| sum(new) == one.new_md5).ok_or_else(damaged)?;
        told(own.len() as u64);
        out.push((*name, new, one.new_md5.clone()));
    }
    out.into_iter().map(|(name, bytes, md5)| {
        let to = folder.join(name);
        if let Some(up) = to.parent() { at(fs::create_dir_all(up), "make", up)?; }
        at(fs::write(&to, &bytes), "write", &to)?;
        Ok(Made { path: name, size: bytes.len() as u64, md5 })
    }).collect()
}

impl Loader {
    /// Whether this mod belongs to a part of another one, and so is no entry of the list.
    pub(crate) fn is_along(&self, name: &str) -> bool { self.info(name).is_ok_and(|info| info.part.is_some()) }

    /// Part -> mod, for the parts of `name`. All there are when its list of parts cannot be read.
    fn along(&self, name: &str) -> Vec<(String, String)> {
        let parts = self.wishes_now(name).ok();
        let of = |m: String| self.info(&m).ok()?.part.filter(|part| parts.as_ref().is_none_or(|parts| parts.contains_key(part))).map(|part| (part, m));
        self.mods().unwrap_or_default().into_iter().filter_map(of).collect()
    }

    /// The mod whose card has the switch for this one: itself, or the one that it belongs to.
    pub(crate) fn card_of(&self, name: &str) -> String {
        if !self.is_along(name) { return name.to_string() }
        let mods = self.mods().unwrap_or_default().into_iter().filter(|m| self.by_parts(m));
        mods.into_iter().find(|m| self.along(m).iter().any(|(_, x)| x == name)).unwrap_or_else(|| name.to_string())
    }

    fn along_there(&self, mod_: &str) -> bool { matches!(self.mode(mod_), Ok(Mode::On | Mode::Partly)) }

    /// Whether the switches `before` and `after` differ in a part that has such a mod.
    pub(crate) fn along_moves(&self, name: &str, before: &Wishes, after: &Wishes) -> bool {
        self.along(name).iter().any(|(part, _)| before.get(part) != after.get(part))
    }

    /// Takes them out again, but not those whose part is on in `keep`. Before the library goes.
    pub(crate) fn along_out(&mut self, name: &str, keep: &Wishes) -> Res<()> {
        let other = |m: &String| m != name && self.library_on(m).unwrap_or(false);
        if self.mods()?.iter().any(other) { return Ok(()) } // they belong to the one that is on
        for (part, m) in self.along(name) {
            if keep.get(&part) == Some(&true) { continue }
            if self.along_there(&m) { self.uninstall(&m)?; }
            if self.state.more.left_out.remove(&m).is_some() { self.save()?; }
        }
        Ok(())
    }

    /// Brings those whose part is on. What keeps one out is noted, and stops nothing. After the library is in.
    pub(crate) fn along_in(&mut self, name: &str) {
        let Ok(on) = self.wishes_now(name) else { return };
        if !self.library_on(name).unwrap_or(false) { return }
        for (_, m) in self.along(name).into_iter().filter(|(part, _)| on.get(part) == Some(&true)) {
            let old = self.made_otherwise(&m);
            if self.mode(&m) == Ok(Mode::On) && !old { self.leave_out(&m, None); continue }
            let out = if self.along_there(&m) { self.uninstall(&m).map(|_| ()) } else { Ok(()) };
            let put = out.and_then(|()| self.install(&m));
            self.leave_out(&m, put.err());
        }
    }

    fn leave_out(&mut self, m: &str, why: Option<String>) {
        let was = match &why {
            Some(why) => self.state.more.left_out.insert(m.to_string(), why.clone()),
            None => self.state.more.left_out.remove(m),
        };
        if was != why { let _ = self.save(); }
    }

    /// Before PLAY: as the switches say, also after a repair of FastballX that took the library away.
    pub(crate) fn along_settle(&mut self) {
        for name in self.mods().unwrap_or_default().into_iter().filter(|name| self.by_parts(name)).collect::<Vec<_>>() {
            let keep = if self.library_on(&name).unwrap_or(false) { self.wishes_now(&name).unwrap_or_default() } else { Wishes::new() };
            let _ = self.along_out(&name, &keep);
            self.along_in(&name);
        }
    }

    /// After ALL OFF none may be left, whatever became of the mod it belonged to.
    pub(crate) fn along_sweep(&mut self) -> Res<()> {
        for m in self.mods()?.into_iter().filter(|m| self.is_along(m)).collect::<Vec<_>>() {
            if self.along_there(&m) { self.uninstall(&m)?; }
            self.leave_out(&m, None);
        }
        Ok(())
    }

    /// What a part's card says when its menus did not go in.
    pub(crate) fn along_note(&self, part: &str) -> Option<String> {
        self.state.more.left_out.iter().find(|(m, _)| self.info(m).is_ok_and(|info| info.part.as_deref() == Some(part))).map(|(_, why)| why.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::path::PathBuf;

    const FILES: [&str; 2] = crate::made::MENU_FILES;
    const OWN: [&str; 2] = ["own options text", "own frontend, the large one"];
    const NEW: [&str; 2] = ["own options text+2", "own NEW frontend, the large one."];
    const RBO: &str = "Overhaul";
    const MENUS: &str = "Menus";

    struct Rig(PathBuf);
    impl Drop for Rig { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    impl Rig {
        fn new(name: &str) -> Self {
            let r = Rig(std::env::temp_dir().join(format!("ps5-menus-{}-{name}", std::process::id())));
            for (path, text) in [("game/eboot.bin", "e"), ("fbx/game/mlb26.exe", "x"), ("fbx/FastballX.exe", "f")] { r.put(path, text); }
            for (file, own) in FILES.iter().zip(OWN) { r.put(&format!("game/{file}"), own); }
            r.put("fbx/game/app0/FILELIST_PS5.BIN", &Self::list(&OWN));
            r.put("fbx/launcher.ini", &format!("game_folder={}\r\n", r.0.join("game").display()));
            r.put("home/config.json", &json!({"fastballx": r.0.join("fbx")}).to_string());
            r.put(&format!("home/mods/{RBO}/native/version.dll"), "lib");
            let part = |id: &str| json!({"id": id, "group": "g", "name": id, "about": "t", "needs": [], "ready": true});
            r.put(&format!("home/mods/{RBO}/mod.json"), &json!({"name": RBO, "version": "1", "description": "d", "groups": [{"id": "g", "name": "G"}], "parts": [part("pitches"), part("umpires")]}).to_string());
            r.put(&format!("home/mods/{MENUS}/mod.json"), &json!({"name": MENUS, "version": "1", "description": "d", "makes": "menus", "part": "pitches"}).to_string());
            r.steps("2b32");
            r
        }
        /// "2b32" is "+2".
        fn steps(&self, more: &str) {
            let first = format!("{}{}", OWN[0], String::from_utf8(hex(more).unwrap()).unwrap());
            let one = |i: usize, new: &str, steps: serde_json::Value| json!({"file": FILES[i], "original_md5": sum(OWN[i].as_bytes()), "original_size": OWN[i].len(), "new_md5": sum(new.as_bytes()), "new_size": new.len(), "steps": steps});
            self.put(&format!("home/mods/{MENUS}/{FILE}"), &json!({"name": "n", "version": 1, "files": [
                one(0, &first, json!([{"from": 0, "length": 16}, {"new": more}])),
                one(1, NEW[1], json!([{"from": 0, "length": 4}, {"new": "4e455720"}, {"from": 4, "length": 23}, {"new": "2e"}]))]}).to_string());
        }
        fn list(texts: &[&str; 2]) -> String { FILES.iter().zip(texts).map(|(f, t)| format!("\r{f}\0{}\0", t.len())).collect() }
        fn put(&self, path: &str, text: &str) { let p = self.0.join(path); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(p, text).unwrap(); }
        fn get(&self, path: &str) -> String { fs::read_to_string(self.0.join(path)).unwrap_or_default() }
        fn loader(&self) -> Loader { Loader::new(&self.0.join("home")).unwrap() }
        fn holds(&self, texts: &[&str; 2]) -> bool { FILES.iter().zip(texts).all(|(f, t)| self.get(&format!("game/{f}")) == *t) && self.get("fbx/game/app0/FILELIST_PS5.BIN") == Self::list(texts) }
        fn library(&self) -> bool { self.0.join("fbx/game/version.dll").exists() }
        fn part(&self, id: &str, on: bool) { self.loader().set_parts(RBO, &[(id.to_string(), on)].into()).unwrap(); }
        fn note(&self) -> Option<String> { self.loader().show_parts(RBO).unwrap().unwrap().1.into_iter().find(|p| p.part.id == "pitches").unwrap().remark }
    }

    #[test]
    fn with_the_part_and_its_mod() {
        let r = Rig::new("with");
        assert!(r.loader().hidden().unwrap().contains(MENUS) && r.holds(&OWN));
        r.loader().install(RBO).unwrap();
        assert!(r.holds(&NEW) && r.library() && r.note().is_none());
        r.part("umpires", false);
        assert!(r.holds(&NEW), "another part has nothing to do with it");
        r.part("pitches", false);
        assert!(r.holds(&OWN) && r.library(), "the part is off: the game's own menus");
        r.loader().before_play().unwrap();
        assert!(r.holds(&OWN));
        r.part("pitches", true);
        assert!(r.holds(&NEW));
        r.loader().before_play().unwrap();
        r.loader().uninstall(RBO).unwrap();
        assert!(r.holds(&OWN) && !r.library());
        r.part("pitches", false);
        r.part("pitches", true);
        assert!(r.holds(&OWN), "switches while the mod is off change no file");
        r.loader().all_on().unwrap();
        assert!(r.holds(&NEW) && r.library());
        let (count, left) = r.loader().all_off().unwrap();
        assert_eq!((count, left.len()), (1, 0), "it is not counted as a mod");
        assert!(r.holds(&OWN) && !r.library());
    }

    /// The list names exactly the sizes of the files that are in the game.
    fn fits(r: &Rig) -> bool {
        let now: Vec<String> = FILES.iter().map(|f| r.get(&format!("game/{f}"))).collect();
        r.get("fbx/game/app0/FILELIST_PS5.BIN") == Rig::list(&[&now[0], &now[1]])
    }

    #[test]
    fn the_list_and_the_menus_always_fit() {
        let list = "fbx/game/app0/FILELIST_PS5.BIN";
        let r = Rig::new("list");
        r.loader().install(RBO).unwrap();
        // a repair or an update of FastballX: its list is new, our files stay
        r.put(list, &Rig::list(&OWN));
        assert!(!fits(&r));
        crate::port::start(&r.0.join("home")); // the manager is opened
        assert!(r.holds(&NEW), "opened");
        r.put(list, &Rig::list(&OWN));
        r.loader().before_play().unwrap(); // or it was open all the time
        assert!(r.holds(&NEW), "PLAY");
        // everything off straight after the repair
        r.put(list, &Rig::list(&OWN));
        r.loader().all_off().unwrap();
        assert!(r.holds(&OWN), "ALL OFF");
    }

    #[test]
    fn a_switch_of_the_menus_that_is_cut_short() {
        use std::os::windows::fs::OpenOptionsExt;
        let list = "fbx/game/app0/FILELIST_PS5.BIN".to_string();
        for path in [format!("game/{}", FILES[0]), format!("game/{}", FILES[1]), list] {
            for on in [true, false] {
                let r = Rig::new(&format!("cut-{on}-{}", path.len()));
                if !on { r.loader().install(RBO).unwrap(); }
                let held = fs::OpenOptions::new().read(true).share_mode(1).open(r.0.join(&path)).unwrap(); // nobody can replace it
                let said = if on { r.loader().install(RBO).map(drop) } else { r.loader().uninstall(RBO).map(drop) };
                let between = fits(&r);
                let refused = r.loader().before_play();
                println!("{path} on={on}: fit right after {between}, switch {said:?}, PLAY while held {refused:?}, fit {}", fits(&r));
                assert!(refused.is_err() || fits(&r), "{path} {on}: the game would start with sizes that do not fit");
                if let Err(e) = &refused { assert!(e.contains(RBO) && !e.contains(MENUS), "only the card of the other mod is there to be switched: {e}"); }
                drop(held);
                let after = r.loader().before_play();
                println!("   free again: PLAY {after:?}, fit {}", fits(&r));
                assert!(after.is_err() || fits(&r), "{path} {on}: free again");
                crate::port::start(&r.0.join("home"));
                let _ = r.loader().uninstall(RBO);
                let _ = r.loader().all_off();
                assert!(r.holds(&OWN), "{path} {on}: the way back");
            }
        }
    }

    #[test]
    fn other_menus_stop_nothing() {
        let r = Rig::new("other");
        r.put(&format!("game/{}", FILES[1]), "own frontend of a newer game");
        r.loader().install(RBO).unwrap();
        let same = |r: &Rig| r.get(&format!("game/{}", FILES[0])) == OWN[0] && r.get(&format!("game/{}", FILES[1])) == "own frontend of a newer game";
        assert!(r.library() && same(&r), "both or none");
        assert!(r.note().unwrap().contains("can't be picked"));
        r.loader().before_play().unwrap();
        assert!(same(&r));
        r.part("pitches", false);
        assert!(r.note().is_none());
        r.part("pitches", true);
        assert!(r.note().is_some());
        // the game is repaired: in with the next PLAY
        r.put(&format!("game/{}", FILES[1]), OWN[1]);
        r.loader().before_play().unwrap();
        assert!(r.holds(&NEW) && r.note().is_none());
        r.loader().all_off().unwrap();
        assert!(r.holds(&OWN));
        // steps that are damaged
        r.put(&format!("home/mods/{MENUS}/{FILE}"), "{}");
        r.loader().install(RBO).unwrap();
        assert!(r.library() && r.holds(&OWN) && r.note().unwrap().contains("damaged"));
    }

    #[test]
    fn new_steps_and_a_lost_library() {
        let r = Rig::new("lost");
        r.loader().install(RBO).unwrap();
        r.steps("2b33");
        r.loader().before_play().unwrap();
        assert_eq!(r.get(&format!("game/{}", FILES[0])), "own options text+3", "another menus.json counts from the next PLAY");
        // a repair of FastballX took the library: no menus with pitches that the game cannot throw
        fs::remove_file(r.0.join("fbx/game/version.dll")).unwrap();
        r.loader().before_play().unwrap();
        assert!(r.holds(&OWN));
        r.loader().install(RBO).unwrap();
        assert!(r.library() && r.get(&format!("game/{}", FILES[0])) == "own options text+3");
        // the mod's folder is gone
        r.loader().all_off().unwrap();
        r.loader().install(RBO).unwrap();
        fs::remove_dir_all(r.0.join("home/mods").join(RBO)).unwrap();
        r.loader().all_off().unwrap();
        assert!(r.holds(&OWN) && r.loader().hidden().unwrap().contains(MENUS));
    }

    #[test]
    fn the_steps() {
        let steps = |text: &str| serde_json::from_str::<Vec<Step>>(text).unwrap();
        assert_eq!(build(b"abcdef", &steps(r#"[{"new":"5859"},{"from":2,"length":3},{"from":0,"length":1}]"#), 6).unwrap(), b"XYcdea");
        for (bad, size) in [(r#"[{"from":4,"length":3}]"#, 3), (r#"[{"from":18446744073709551615,"length":2}]"#, 2), (r#"[{"new":"5"}]"#, 1), (r#"[{"new":"zz"}]"#, 1), (r#"[{"from":0,"length":3}]"#, 4), (r#"[{"from":0,"length":3}]"#, 2)] {
            assert!(build(b"abcdef", &steps(bad), size).is_none(), "{bad}");
        }
    }
}
