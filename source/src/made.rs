//! Mods whose files are made here, from the player's own game: their folder has only a mod.json with "makes". What is made lies in
//! `made`, beside the mods, so that an update of the manager can swap the mod's folder without touching it. From there it goes in
//! and out as the files of any mod do.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::motions::{self, Quiet, step};
use crate::{Loader, Res, at, equipment, menus, pack, read_json, sum, write_text};

const LIST: &str = "made.json";

struct Maker {
    /// The word in mod.json.
    kind: &'static str,
    /// Raised when the files come out different: they are made anew at the next switching on.
    version: u32,
    files: &'static [&'static str],
    /// Room for the finished files, and how much the maker reads, for the progress.
    room: u64,
    reads: u64,
    what: &'static str,
    /// The file in the mod's folder it is made with, if any: another one, and the files are made anew.
    data: Option<&'static str>,
    /// The mod's folder, where the files go, and how much is read.
    make: fn(&Loader, &Path, &Path, &mut dyn FnMut(u64)) -> Res<Vec<equipment::Made>>,
}

const EQUIPMENT: Maker = Maker {
    kind: "equipment",
    version: 3, // 3: pictures of the gear itself
    files: &[equipment::INVENTORY, equipment::OWNED, equipment::PICTURES],
    room: equipment::ROOM,
    reads: equipment::READS,
    what: "Making the equipment and its pictures from your game",
    data: None,
    make: |loader, _, folder, told| equipment::build(&loader.game()?, folder, true, told),
};

const ROSTER_FILES: [&str; 9] = ["FRONTEND/STATS/PLAYERS.BIN", "FRONTEND/STATS/PLAYERS_INJ.BIN", "FRONTEND/STATS/PLAYERS_LIVE.BIN",
    "FRONTEND/STATS/ROSTERS.BIN", "FRONTEND/STATS/ROSTERS_INJ.BIN", "FRONTEND/STATS/ROSTERS_LIVE.BIN",
    "FRONTEND/STATS/STATS.BIN", "FRONTEND/STATS/STATS_INJ.BIN", "FRONTEND/STATS/STATS_LIVE.BIN"];
const ROSTER: Maker = Maker {
    kind: "roster",
    version: 1,
    files: &ROSTER_FILES,
    room: 35_000_000,
    reads: 1,
    what: "Making the roster from your game's own files",
    data: Some(pack::FILE),
    make: |loader, from, folder, _| pack::make(loader, from, folder, &ROSTER_FILES),
};

pub(crate) const MENU_FILES: [&str; 2] = ["PS5/UI/CREATEPLAYEROPTIONS.PS5_EN", "PS5/UI/FRONTEND/FRONTEND.PS5"];
const MENUS: Maker = Maker {
    kind: "menus",
    version: 1,
    files: &MENU_FILES,
    room: 13_000_000,
    reads: 12_637_952,
    what: "Putting the new pitches into your game's menus",
    data: Some(menus::FILE),
    make: |loader, from, folder, told| menus::make(loader, from, folder, &MENU_FILES, told),
};

#[derive(Deserialize, Serialize)]
struct List {
    version: u32,
    /// The md5 of what it was made with.
    #[serde(default)]
    data: String,
    /// Path in the game folder -> size and md5.
    files: BTreeMap<String, (u64, String)>,
}

fn maker(kind: &str) -> Res<&'static Maker> {
    #[cfg(test)]
    if kind == tests::TRY.kind { return Ok(&tests::TRY) }
    if let Some(maker) = [&EQUIPMENT, &ROSTER, &MENUS].into_iter().find(|m| m.kind == kind) { Ok(maker) } else { Err("This mod needs a newer FBX Mod Manager.".into()) }
}

/// The part of a path that says which drive it is on.
fn drive(path: &Path) -> Option<String> {
    path.components().next().map(|c| c.as_os_str().to_string_lossy().to_lowercase())
}

/// Room for what goes into the game and what is kept here, together when both are on one drive.
pub(crate) fn room_for(game: &Path, into_game: u64, home: &Path, kept: u64) -> Res<()> {
    if drive(game) == drive(home) { return motions::room(game, into_game + kept) }
    motions::room(game, into_game)?;
    motions::room(home, kept)
}

impl Loader {
    fn made_folder(&self, kind: &str) -> PathBuf {
        self.home.join("made").join(kind)
    }

    /// The files of a mod that has them made here, whether they are there yet or not. None: it is another kind of mod.
    pub(crate) fn made_files(&self, name: &str) -> Res<Option<BTreeMap<String, PathBuf>>> {
        let Some(kind) = self.info(name)?.makes else { return Ok(None) };
        let (maker, folder) = (maker(&kind)?, self.made_folder(&kind));
        Ok(Some(maker.files.iter().map(|rel| ((*rel).to_string(), folder.join(rel))).collect()))
    }

    fn made_list(&self, maker: &Maker) -> Option<List> {
        let folder = self.made_folder(maker.kind);
        let list: List = read_json(&folder.join(LIST)).ok()?;
        let there = |rel: &&str| list.files.get(*rel).is_some_and(|(size, _)| fs::metadata(folder.join(rel)).is_ok_and(|m| m.len() == *size));
        (list.version == maker.version && maker.files.iter().all(there)).then_some(list)
    }

    /// The md5 of a made file, as it was summed when it was made.
    pub(crate) fn made_sum(&self, path: &Path) -> Option<String> {
        let rel = path.strip_prefix(self.home.join("made")).ok()?.to_string_lossy().replace('\\', "/");
        let (kind, rel) = rel.split_once('/')?;
        self.made_list(maker(kind).ok()?)?.files.remove(rel).map(|(_, md5)| md5)
    }

    fn made_with(&self, maker: &Maker, name: &str) -> Res<String> {
        maker.data.map_or(Ok(String::new()), |file| sum(&self.home.join("mods").join(name).join(file)))
    }

    /// Whether what is made was made with something else than what its mod holds now.
    pub(crate) fn made_otherwise(&self, name: &str) -> bool {
        let with = || -> Option<bool> {
            let maker = maker(&self.info(name).ok()?.makes?).ok()?;
            Some(self.made_list(maker)?.data != self.made_with(maker, name).ok()?)
        };
        with() == Some(true)
    }

    /// Makes them when they are not there at all, or made with something else.
    pub(crate) fn make_missing(&self, name: &str) -> Res<()> {
        let Some(kind) = self.info(name)?.makes else { return Ok(()) };
        let maker = maker(&kind)?;
        let with = self.made_with(maker, name)?;
        // while it is in the game, what is there belongs to it
        if self.made_list(maker).is_some_and(|list| list.data == with || self.mode(name) == Ok(crate::Mode::On)) { return Ok(()) }
        self.make(name)
    }

    /// Makes the files of such a mod when they are not there, or not whole. Nothing in the game is changed.
    pub(crate) fn make(&self, name: &str) -> Res<()> {
        let Some(kind) = self.info(name)?.makes else { return Ok(()) };
        let maker = maker(&kind)?;
        let (game, folder) = (self.game()?, self.made_folder(&kind));
        let data = self.made_with(maker, name)?;
        if let Some(list) = self.made_list(maker).filter(|list| list.data == data) {
            // a file that is not what it was is noticed here, and not only when it is in the game's place
            if list.files.iter().all(|(rel, (_, md5))| sum(&folder.join(rel)).as_ref() == Ok(md5)) { return Ok(()) }
        }
        let clear = |path: &Path| if path.exists() { at(fs::remove_dir_all(path), "clear", path) } else { Ok(()) };
        clear(&folder)?;
        let mut kept = 0;
        for rel in maker.files {
            if !self.original(rel).is_file() { kept += fs::metadata(game.join(rel)).map_or(0, |m| m.len()); }
        }
        room_for(&game, maker.room, &self.home, maker.room + kept)?;
        let new = self.home.join("made").join(format!("{kind}.new"));
        clear(&new)?;
        at(fs::create_dir_all(&new), "make", &new)?;
        let _quiet = Quiet;
        step(maker.what, 0.0);
        let mut done = 0u64;
        #[allow(clippy::cast_precision_loss)]
        let made = (maker.make)(self, &self.home.join("mods").join(name), &new, &mut |n| { done += n; step(maker.what, (done as f64 / maker.reads.max(1) as f64).min(1.0)); });
        let kept = made.and_then(|files| {
            let files = files.into_iter().map(|m| (m.path.to_string(), (m.size, m.md5))).collect();
            write_text(&new.join(LIST), &serde_json::to_string_pretty(&List { version: maker.version, data, files }).map_err(|e| e.to_string())?)?;
            at(fs::rename(&new, &folder), "write", &folder)
        });
        kept.inspect_err(|_| drop(fs::remove_dir_all(&new)))
    }

    /// What a manager that was cut off while making files left behind.
    pub(crate) fn tidy_made(&self) {
        for entry in fs::read_dir(self.home.join("made")).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().ends_with(".new") { let _ = fs::remove_dir_all(entry.path()); }
        }
    }

    /// Deletes what was made for a mod that is removed.
    pub(crate) fn forget_made(&self, kind: &str) {
        if maker(kind).is_ok() { let _ = fs::remove_dir_all(self.made_folder(kind)); }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Mode;
    use serde_json::json;

    const SMALL: &str = "FRONTEND/RTTS/INVENTORYDATA.XML";
    const BIG: &str = "PS5/LIVECONTENT/LIVE.TEX";
    const NAME: &str = "Made Gear";
    pub const TRY: Maker = Maker { kind: "try", version: 3, files: &[SMALL, BIG], room: 1000, reads: 8, what: "Making", data: None, make: |loader, _, folder, told| {
        let game = loader.game()?;
        let mut out = Vec::new();
        for (rel, more) in [(SMALL, "<new/>"), (BIG, "ours")] {
            let old = fs::read_to_string(game.join(rel)).map_err(|e| e.to_string())?;
            if !old.starts_with("own") { return Err(format!("{rel} is not the game's own. Nothing was changed.")) }
            let (path, text) = (folder.join(rel), old + more);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, &text).unwrap();
            told(4);
            out.push(equipment::Made { path: rel, size: text.len() as u64, md5: sum(&path)? });
        }
        Ok(out)
    } };

    struct Rig(PathBuf);
    impl Drop for Rig { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }
    impl Rig {
        fn new(name: &str) -> Self {
            let r = Rig(std::env::temp_dir().join(format!("ps5-made-{}-{name}", std::process::id())));
            for (path, text) in [("game/eboot.bin", "e"), ("fbx/game/mlb26.exe", "x"), ("fbx/FastballX.exe", "f")] { r.put(path, text); }
            r.put(&format!("game/{SMALL}"), "own list");
            r.put(&format!("game/{BIG}"), "own pictures");
            r.put("fbx/game/app0/FILELIST_PS5.BIN", &Self::list(8, 12));
            r.put("fbx/launcher.ini", &format!("game_folder={}\r\n", r.0.join("game").display()));
            r.put("home/config.json", &json!({"fastballx": r.0.join("fbx")}).to_string());
            r.doc("try");
            r
        }
        fn doc(&self, makes: &str) { self.put(&format!("home/mods/{NAME}/mod.json"), &json!({"name": NAME, "version": "1", "description": "d", "makes": makes}).to_string()); }
        fn list(small: usize, big: usize) -> String { format!("\r{SMALL}\0{small}\0\r{BIG}\0{big}\0") }
        fn put(&self, path: &str, text: &str) { let p = self.0.join(path); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(p, text).unwrap(); }
        fn get(&self, path: &str) -> String { fs::read_to_string(self.0.join(path)).unwrap_or_default() }
        fn loader(&self) -> Loader { Loader::new(&self.0.join("home")).unwrap() }
        fn off(&self) -> bool { self.get(&format!("game/{SMALL}")) == "own list" && self.get(&format!("game/{BIG}")) == "own pictures" && self.get("fbx/game/app0/FILELIST_PS5.BIN") == Self::list(8, 12) }
        fn on(&self) -> bool { self.get(&format!("game/{SMALL}")) == "own list<new/>" && self.get(&format!("game/{BIG}")) == "own picturesours" && self.get("fbx/game/app0/FILELIST_PS5.BIN") == Self::list(14, 16) }
        fn made(&self) -> bool { self.0.join("home/made/try/made.json").exists() }
    }

    #[test]
    fn made_once_and_kept() {
        let r = Rig::new("once");
        assert_eq!(r.loader().mode(NAME), Ok(Mode::Off));
        assert!(!r.made() && r.loader().files(NAME).unwrap().len() == 2);
        assert_eq!(r.loader().install(NAME), Ok(2));
        assert!(r.on() && r.made() && !r.0.join("home/made/try.new").exists());
        assert_eq!((r.loader().install(NAME), r.loader().mode(NAME), r.loader().before_play()), (Ok(0), Ok(Mode::On), Ok(())));
        r.loader().all_off().unwrap();
        assert!(r.off() && r.made());
        // kept: it is not made again
        let time = fs::metadata(r.0.join("home/made/try/made.json")).unwrap().modified().unwrap();
        r.loader().all_on().unwrap();
        assert!(r.on() && fs::metadata(r.0.join("home/made/try/made.json")).unwrap().modified().unwrap() == time);
        // deleted while it is on: nothing breaks, and it can go off and on
        fs::remove_dir_all(r.0.join("home/made")).unwrap();
        assert_eq!((r.loader().mode(NAME), r.loader().install(NAME)), (Ok(Mode::On), Ok(0)));
        r.loader().uninstall(NAME).unwrap();
        assert!(r.off());
        r.loader().install(NAME).unwrap();
        assert!(r.on());
    }

    #[test]
    fn made_again_when_it_is_damaged_or_of_an_older_manager() {
        let r = Rig::new("again");
        r.loader().install(NAME).unwrap();
        r.loader().uninstall(NAME).unwrap();
        r.put(&format!("home/made/try/{BIG}"), "own picturesOURS");
        r.loader().install(NAME).unwrap();
        assert!(r.on());
        r.loader().uninstall(NAME).unwrap();
        let list = r.get("home/made/try/made.json").replace("\"version\": 3", "\"version\": 2");
        r.put("home/made/try/made.json", &list);
        r.loader().install(NAME).unwrap();
        assert!(r.on() && r.get("home/made/try/made.json").contains("\"version\": 3"));
    }

    #[test]
    fn refused_and_cut_off() {
        let r = Rig::new("refused");
        r.put(&format!("game/{BIG}"), "another version");
        assert!(r.loader().install(NAME).unwrap_err().contains("not the game's own"));
        assert!(r.get(&format!("game/{SMALL}")) == "own list" && !r.0.join("home/made/try").exists() && !r.0.join("home/made/try.new").exists());
        assert_eq!(r.loader().mode(NAME), Ok(Mode::Off));
        r.put(&format!("game/{BIG}"), "own pictures");
        // half made by a manager that was cut off
        r.put(&format!("home/made/try.new/{BIG}"), "half");
        crate::port::start(&r.0.join("home"));
        assert!(!r.0.join("home/made/try.new").exists());
        r.put(&format!("home/made/try.new/{BIG}"), "half");
        r.loader().install(NAME).unwrap();
        assert!(r.on() && !r.0.join("home/made/try.new").exists());
        // for a manager to come
        let r = Rig::new("later");
        r.doc("something else");
        assert!(r.loader().install(NAME).unwrap_err().contains("newer"));
        assert!(r.off());
    }

    #[test]
    fn the_equipment_that_is_really_made() {
        let r = Rig::new("real");
        r.doc("equipment");
        assert_eq!(r.loader().files(NAME).unwrap().into_keys().collect::<Vec<_>>(), [equipment::INVENTORY, equipment::OWNED, equipment::PICTURES]);
        assert!(r.loader().install(NAME).unwrap_err().contains("Nothing was changed"));
        assert!(r.off() && !r.0.join("home/made/equipment").exists());
    }

    /// A pack as make.py writes it: every file gets "!" for its last letter; the copies come from the plain one.
    fn pack(r: &Rig, letter: u8) {
        let (mut head, mut ops) = (Vec::new(), Vec::new());
        for (from, to) in [("PLAYERS", vec!["PLAYERS", "PLAYERS_INJ", "PLAYERS_LIVE"]), ("ROSTERS", vec!["ROSTERS", "ROSTERS_INJ", "ROSTERS_LIVE"]), ("STATS", vec!["STATS", "STATS_LIVE"]), ("STATS_INJ", vec!["STATS_INJ"])] {
            let path = |name: &str| format!("FRONTEND/STATS/{name}.BIN");
            let own = format!("own {from:<12}");
            let mut new = own.clone().into_bytes();
            *new.last_mut().unwrap() = letter;
            let step = [u8::try_from(own.len() - 1).unwrap(), 2, letter];
            head.push(json!({"from": path(from), "md5": crate::data::md5(own.as_bytes()), "size": own.len(), "to": to.into_iter().map(path).collect::<Vec<_>>(), "result": crate::data::md5(&new), "ops": step.len()}));
            ops.extend(step);
        }
        let head = json!({"results": head}).to_string().into_bytes();
        let raw = [&u32::try_from(head.len()).unwrap().to_le_bytes()[..], &head, &ops].concat();
        let all = [b"FBXROST1", &u32::try_from(raw.len()).unwrap().to_le_bytes()[..], &miniz_oxide::deflate::compress_to_vec_zlib(&raw, 6)].concat();
        fs::write(r.0.join(format!("home/mods/{NAME}/{}", pack::FILE)), all).unwrap();
    }

    #[test]
    fn a_roster_from_its_pack() {
        let r = Rig::new("pack");
        r.doc("roster");
        let name = |rel: &str| rel.rsplit_once('/').unwrap().1.strip_suffix(".BIN").unwrap().to_string();
        for rel in ROSTER_FILES { r.put(&format!("game/{rel}"), &format!("own {:<12}", name(rel))); }
        let all = || ROSTER_FILES.map(|rel| r.get(&format!("game/{rel}")));
        let own = all();
        pack(&r, b'!');
        // looked at before it was ever on: made, and the game stays as it is
        r.loader().make_missing(NAME).unwrap();
        assert!(r.0.join("home/made/roster/made.json").exists() && all() == own);
        r.loader().install(NAME).unwrap();
        let on = all();
        assert!(on.iter().all(|text| text.ends_with('!')) && on[1] == on[0] && on[5] == on[3] && on[8] == on[6] && on[7] != on[6]);
        assert_eq!((r.loader().mode(NAME), r.loader().install(NAME)), (Ok(Mode::On), Ok(0)));
        // a new pack while the old one is in the game: what is there still belongs to it, and it goes out whole
        pack(&r, b'?');
        r.loader().make_missing(NAME).unwrap();
        assert_eq!(r.loader().mode(NAME), Ok(Mode::On));
        r.loader().uninstall(NAME).unwrap();
        assert_eq!(all(), own);
        r.loader().install(NAME).unwrap();
        assert!(all().iter().all(|text| text.ends_with('?')));
        // the made files are gone: made again from the kept originals
        fs::remove_dir_all(r.0.join("home/made")).unwrap();
        r.loader().make_missing(NAME).unwrap();
        assert!(r.0.join("home/made/roster/made.json").exists());
        r.loader().all_off().unwrap();
        assert_eq!(all(), own);
    }

    #[test]
    fn a_roster_for_another_version_of_the_game() {
        let r = Rig::new("pack-other");
        r.doc("roster");
        for rel in ROSTER_FILES { r.put(&format!("game/{rel}"), "something else"); }
        pack(&r, b'!');
        assert!(r.loader().install(NAME).unwrap_err().contains("version 01.018.000"));
        assert!(ROSTER_FILES.iter().all(|rel| r.get(&format!("game/{rel}")) == "something else") && !r.0.join("home/made/roster").exists());
        fs::write(r.0.join(format!("home/mods/{NAME}/{}", pack::FILE)), b"FBXROST1 and nonsense").unwrap();
        assert!(r.loader().install(NAME).unwrap_err().contains("is damaged"));
        assert!(!r.0.join("home/made/roster").exists() && !r.0.join("home/made/roster.new").exists());
    }
}
