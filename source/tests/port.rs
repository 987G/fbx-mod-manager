//! What came from the Switch manager, on a made-up game folder in the temp folder.
use std::fs;
use std::io::Read;
use std::path::PathBuf;

use ps5_mods::{Loader, Mode, port};
use serde_json::{Value, json};

struct Rig(PathBuf);

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Rig {
    fn new(name: &str) -> Self {
        let rig = Rig(std::env::temp_dir().join(format!("ps5-port-{}-{name}", std::process::id())));
        for (path, text) in [("home/mods/sync/mod.json", r#"{"name":"V-Sync","version":"1","description":"d","env":{"KYTY_X":"1"}}"#),
                             ("game/eboot.bin", "e"), ("game/A/X.BIN", "orig"), ("fbx/game/mlb26.exe", "x"), ("fbx/FastballX.exe", "f"),
                             ("fbx/game/_sd/savedata/CARR1/DATA", "now"), ("fbx/game/logs/anyps5.log", "Loading C:\\Users\\Someone\\a.prx\n")] {
            rig.put(path, text);
        }
        rig.put("fbx/launcher.ini", &format!("game_folder={}\r\n", rig.0.join("game").display()));
        rig.put("home/config.json", &json!({"fastballx": rig.0.join("fbx")}).to_string());
        rig
    }
    fn put(&self, path: &str, text: &str) {
        let path = self.0.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    fn read(&self, path: &str) -> String { fs::read_to_string(self.0.join(path)).unwrap_or_default() }
    fn there(&self, path: &str) -> bool { self.0.join(path).exists() }
    fn home(&self) -> PathBuf { self.0.join("home") }
    fn loader(&self) -> Loader { Loader::new(&self.home()).unwrap() }
    fn act(&self, what: &str, body: Value) -> Result<Value, String> {
        port::act(&self.home(), what, body.to_string().as_bytes()).unwrap()
    }
    fn import(&self, name: &str, files: &[(&str, &str)]) -> Result<String, String> {
        self.loader().import(name, &zip(files))
    }
    fn mods(&self) -> Vec<String> { self.loader().mods().unwrap() }
}

/// A zip with stored entries, any name allowed.
fn zip(files: &[(&str, &str)]) -> Vec<u8> {
    let crc = |data: &[u8]| !data.iter().fold(!0u32, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }));
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, text) in files {
        let start = out.len() as u32;
        let mut both = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        for n in [crc(text.as_bytes()), text.len() as u32, text.len() as u32, name.len() as u32] { both.extend(n.to_le_bytes()); }
        out.extend(b"PK\x03\x04"); out.extend(&both); out.extend(name.as_bytes()); out.extend(text.as_bytes());
        list.extend(b"PK\x01\x02\x14\x00"); list.extend(&both); list.extend([0; 10]); list.extend(start.to_le_bytes()); list.extend(name.as_bytes());
    }
    let start = out.len() as u32;
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    for _ in 0..2 { out.extend((files.len() as u16).to_le_bytes()); }
    out.extend((list.len() as u32).to_le_bytes()); out.extend(start.to_le_bytes()); out.extend([0, 0]);
    out
}

const SAVE: &str = "fbx/game/_sd/savedata/CARR1/DATA";
const DOC: &str = r#"{"name":"New","version":"2","description":"d","author":"Ann"}"#;

// ---- save backups

#[test]
fn restore_and_back_again() {
    let r = Rig::new("restore");
    r.put("home/saves/2026-12-01-1200 before x/savedata/CARR1/DATA", "old");
    r.put("home/saves/2026-12-01-1200 before x/savedata/CARR2/DATA", "gone since");
    r.put("home/saves/README.txt", "no backup");
    r.put("home/saves/mine/DATA", "no backup of ours");
    assert_eq!(r.act("saves", json!({})).unwrap()["backups"], json!([{"id": "2026-12-01-1200 before x", "when": "2026-12-01-1200", "why": "before x", "size": 13}]));
    r.act("saves/restore", json!({"id": "2026-12-01-1200 before x"})).unwrap();
    assert_eq!((r.read(SAVE), r.there("fbx/game/_sd/savedata/CARR2/DATA")), ("old".into(), true));
    let all = r.loader().save_backups();
    assert_eq!((all.len(), all[0].why.as_str()), (2, "before a backup was put back"));
    r.act("saves/restore", json!({"id": all[0].id})).unwrap();
    assert_eq!((r.read(SAVE), r.there("fbx/game/_sd/savedata/CARR2")), ("now".into(), false));
    for left in ["fbx/game/_sd.ps5mod-new", "fbx/game/_sd.ps5mod-old", "home/saves/restore.json"] {
        assert!(!r.there(left), "{left}");
    }
}

/// Each kind of copy counts for itself: many of one do not push out another.
#[test]
fn copies_do_not_push_each_other_out() {
    let r = Rig::new("kinds");
    let mut names: Vec<String> = Vec::new();
    for (why, count) in [("by hand", 6), ("before Simulation++ 0.9", 6), ("before a backup was put back", 4)] {
        names.extend((1..=count).map(|n| format!("2026-12-0{n}-1200 {why}")));
    }
    for name in &names { r.put(&format!("home/saves/{name}/DATA"), "x"); }
    r.put("home/state.json", &json!({"originals": {}, "installed": {}, "backups": names}).to_string());
    for n in 0..5 { // five times other mods
        r.put(SAVE, &n.to_string());
        r.put("home/saves-met.json", &json!({"other": n.to_string()}).to_string());
        assert!(r.loader().play().is_err()); // no Python here
    }
    let count = |why: &str| r.loader().save_backups().iter().filter(|b| b.why.starts_with(why)).count();
    assert_eq!((count("by hand"), count("before Simulation++ 0.9"), count("before a backup was put back"), count("before the first game")), (6, 5, 3, 3));
    assert!(!r.there("home/saves/2026-12-01-1200 before Simulation++ 0.9") && r.there("home/saves/2026-12-02-1200 before Simulation++ 0.9"));
}

/// The copy put back is not deleted by the one made for that, and keeps its place by date.
#[test]
fn the_copy_put_back_keeps_its_place() {
    let r = Rig::new("place");
    let names: Vec<String> = (1..=3).map(|n| format!("2026-12-0{n}-1200 before a backup was put back")).collect();
    for name in &names { r.put(&format!("home/saves/{name}/DATA"), name); }
    r.put("home/state.json", &json!({"originals": {}, "installed": {}, "backups": names}).to_string());
    r.loader().restore_saves(&names[0]).unwrap();
    assert_eq!(r.read("fbx/game/_sd/DATA"), names[0]);
    let state: Value = serde_json::from_str(&r.read("home/state.json")).unwrap();
    let left: Vec<&str> = state["backups"].as_array().unwrap().iter().map(|v| v.as_str().unwrap()).collect();
    assert_eq!((left.len(), left[..3].to_vec()), (4, names.iter().map(String::as_str).collect()));
}

#[test]
fn the_chosen_backup_stays_among_five() {
    let r = Rig::new("five");
    let mut ids = Vec::new();
    for n in 0..5 {
        r.put(SAVE, &format!("save {n}"));
        ids.push(r.loader().backup_saves().unwrap().unwrap().file_name().unwrap().to_string_lossy().into_owned());
    }
    r.put(SAVE, "now");
    r.loader().restore_saves(&ids[0]).unwrap();
    assert_eq!(r.read(SAVE), "save 0");
    assert!(r.there(&format!("home/saves/{}", ids[0])));
    assert!(r.loader().save_backups().iter().any(|b| r.read(&format!("home/saves/{}/savedata/CARR1/DATA", b.id)) == "now"));
}

#[test]
fn restore_refuses() {
    let r = Rig::new("refuse");
    r.put("home/saves/2026-12-01-1200 x/DATA", "old");
    fs::create_dir_all(r.0.join("home/saves/2026-12-01-1100 empty")).unwrap();
    let no = |id: &str, text: &str| {
        let e = r.loader().restore_saves(id).unwrap_err();
        assert!(e.contains(text), "{e}");
        assert_eq!(r.read(SAVE), "now");
        assert!(!r.there("home/saves/restore.json") && !r.there("fbx/game/_sd.ps5mod-new"));
    };
    no("../saves/2026-12-01-1200 x", "not there any more");
    no("2026-12-01-1100 empty", "no saves in it");
    for (exe, text) in [("fbx/game/mlb26.exe", "game is running"), ("fbx/FastballX.exe", "FastballX is open")] {
        use std::os::windows::fs::OpenOptionsExt;
        let _held = fs::OpenOptions::new().read(true).share_mode(1).open(r.0.join(exe)).unwrap();
        no("2026-12-01-1200 x", text);
    }
    let held = fs::File::open(r.0.join(SAVE)).unwrap(); // a file in use: the folder cannot be moved
    no("2026-12-01-1200 x", "");
    drop(held);
    fs::create_dir_all(r.0.join("fbx/game/_sd.ps5mod-old")).unwrap();
    let e = r.loader().restore_saves("2026-12-01-1200 x").unwrap_err();
    assert!(e.contains("in the way"), "{e}");
}

/// Every place a power cut can leave behind.
#[test]
fn cut_short() {
    let (live, new, old) = ("fbx/game/_sd/DATA", "fbx/game/_sd.ps5mod-new/DATA", "fbx/game/_sd.ps5mod-old/DATA");
    for (n, phase, there, want) in [
        (0, "copying", vec![live, new], "live"),
        (1, "ready", vec![live, new], "live"),
        (2, "ready", vec![old, new], "new"),
        (3, "ready", vec![live, old], "live"),
        (4, "copying", vec![old], "old"),
        (5, "ready", vec![new], "new"),
        (6, "ready", vec![live, new, old], "new"),
        (7, "?", vec![old, new], "old"),
    ] {
        let r = Rig::new(&format!("cut{n}"));
        fs::remove_dir_all(r.0.join("fbx/game/_sd")).unwrap();
        for path in there {
            r.put(path, if path == live { "live" } else if path == new { "new" } else { "old" });
        }
        r.put("home/saves/restore.json", &format!(r#"{{"phase":"{phase}"}}"#));
        r.loader().finish_restore().unwrap();
        assert_eq!(r.read(live), want, "case {n}");
        assert!(!r.there(new) && !r.there(old) && !r.there("home/saves/restore.json"), "case {n}");
        if n == 6 {
            assert_eq!(r.loader().save_backups()[0].why, "made while a backup was put back");
        }
    }
}

#[test]
fn the_switch_for_automatic_backups() {
    let r = Rig::new("auto");
    assert_eq!(r.act("saves", json!({})).unwrap()["auto"], true);
    r.put("home/settings.json", r#"{"other":1}"#);
    r.act("saves/auto", json!({"on": false})).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&r.read("home/settings.json")).unwrap(), json!({"other": 1, "auto_save_backups": false}));
    assert!(r.act("saves/auto", json!({"on": "no"})).is_err());
}

/// PLAY itself: FastballX's Python is missing here, so the start ends after the backup.
#[test]
fn a_copy_before_the_first_game_with_other_mods() {
    let r = Rig::new("met");
    let count = || r.loader().save_backups().len();
    assert!(r.loader().play().is_err());
    assert_eq!(count(), 1);
    assert!(r.loader().play().is_err());
    assert_eq!(count(), 1, "the same mods");
    r.loader().install("sync").unwrap();
    assert!(r.loader().play().is_err());
    assert_eq!(count(), 2);
    r.act("saves/auto", json!({"on": false})).unwrap();
    r.loader().uninstall("sync").unwrap();
    assert!(r.loader().play().is_err());
    assert_eq!(count(), 2, "switched off");
}

// ---- adding and removing mods

#[test]
fn adds_flat_and_in_a_folder() {
    let r = Rig::new("add");
    let flat = [("mod.json", DOC), ("files/A/X.BIN", "mod!"), ("changelog.txt", "2: more"), ("preview.png", "png")];
    assert_eq!(r.import("My mod.zip", &flat), Ok("My mod".into()));
    assert_eq!(r.import("My mod.zip", &flat), Ok("My mod (2)".into()));
    assert_eq!(r.import("x.zip", &[("Top/mod.json", DOC), ("Top/files/A/X.BIN", "mod!"), ("__MACOSX/a", ""), ("Top/Thumbs.db", "")]), Ok("Top".into()));
    assert_eq!(r.mods(), ["My mod", "My mod (2)", "Top", "sync"]);
    assert!(!r.there("home/mods/Top/Thumbs.db") && !r.there("home/mods/.import"));
    assert_eq!((r.loader().mode("Top"), r.read("game/A/X.BIN")), (Ok(Mode::Off), "orig".into()), "never switched on");
    let mut card = json!({});
    port::card(&r.home(), &r.loader(), "My mod", &mut card);
    assert_eq!(card, json!({"author": "Ann", "changes": "2: more", "picture": true, "music": false, "added": true}));
    assert_eq!(port::file(&r.home(), "picture?id=My%20mod"), Some(("image/png", b"png".to_vec())));
    assert_eq!(port::file(&r.home(), "picture?id=..%2Fmods%2FMy%20mod"), None);
    r.loader().install("Top").unwrap();
    assert_eq!(r.read("game/A/X.BIN"), "mod!");
}

#[test]
fn refuses_what_is_not_safe() {
    let r = Rig::new("unsafe");
    let long = format!("{}/x", "a".repeat(3));
    for (files, text) in [
        (vec![("mod.json", DOC), ("../evil", "")], "unsafe entry"),
        (vec![("mod.json", DOC), ("/evil", "")], "absolute path"),
        (vec![("mod.json", DOC), ("a\\evil", "")], "backslash"),
        (vec![("mod.json", DOC), ("C:evil", "")], "drive letter"),
        (vec![("mod.json", DOC), ("files/nul.txt", "")], "device name"),
        (vec![("mod.json", DOC), ("a.", "")], "dot or space"),
        (vec![("mod.json", DOC), ("A", ""), ("a", "")], "same name"),
        (vec![("mod.json", DOC), ("run.EXE", "")], "holds a program"),
        (vec![("mod.json", DOC), ("native/version.dll", "")], "holds a program"),
        (vec![("readme.txt", ""), (long.as_str(), "")], "no mod.json"),
        (vec![("a/mod.json", DOC), ("b/mod.json", DOC)], "no mod.json"),
        (vec![("mod.json", "{"), ("files/A/X.BIN", "m")], "cannot be used"),
        (vec![("mod.json", DOC)], "cannot be used"),
        (vec![("mod.json", DOC), ("files/eboot.bin", "m")], "cannot be used"),
        (vec![("mod.json", r#"{"name":"n","version":"1","description":"d","env":{"PATH":"x"}}"#)], "cannot be used"),
        (vec![("mod.json", r#"{"name":"n","version":"1","description":"d","parts":[]}"#)], "program of its own"),
    ] {
        let e = r.import("x.zip", &files).unwrap_err();
        assert!(e.contains(text), "{e}");
        assert_eq!(r.mods(), ["sync"]);
        assert_eq!(fs::read_dir(r.0.join("home/mods")).unwrap().count(), 1, "nothing left behind");
    }
    assert!(r.loader().import("x.zip", b"no zip").unwrap_err().contains("not a usable zip"));
    assert!(r.import("...zip", &[("mod.json", DOC), ("files/A/X.BIN", "m")]).is_err());
}

#[test]
fn asks_before_a_mod_that_changes_the_program() {
    let r = Rig::new("ask");
    fs::write(r.0.join("fbx/game/mlb26.exe"), vec![0u8; 0x400]).unwrap();
    let data = zip(&[("Top/mod.json", DOC), ("Top/code.json", "{}")]);
    let send = |what: &str| port::act(&r.home(), what, &data).unwrap();
    assert_eq!(send("import?name=a.zip"), Ok(json!({"ask": true})));
    assert_eq!(r.mods(), ["sync"]);
    assert!(send("import?name=a.zip&sure").unwrap_err().contains("cannot be used"), "an empty code.json, checked after the yes");
    let harmless = zip(&[("mod.json", DOC), ("files/A/X.BIN", "mod!")]);
    assert_eq!(port::act(&r.home(), "import?name=b%26c.zip", &harmless).unwrap(), Ok(json!({"id": "b&c"})));
}

/// Whether a code mod is on is read from the program, so a copy of one that is on would be on at once.
#[test]
fn no_second_copy_of_a_code_mod_that_is_on() {
    let r = Rig::new("copy");
    let exe = r.0.join("fbx/game/mlb26.exe");
    fs::write(&exe, program()).unwrap();
    let files = [("mod.json", DOC), ("code.json", CODE)];
    assert_eq!(r.import("Code.zip", &files), Ok("Code".into()));
    assert_eq!(r.loader().mode("Code"), Ok(Mode::Off));
    assert_eq!(r.import("Code.zip", &files), Ok("Code (2)".into()), "off: two copies do no harm");
    assert_eq!(r.loader().install("Code"), Ok(1));
    assert!(r.import("Code.zip", &files).unwrap_err().contains("already in the game"));
    assert_eq!(r.mods(), ["Code", "Code (2)", "sync"]);
}

#[test]
fn removes_only_what_is_off() {
    let r = Rig::new("remove");
    r.loader().install("sync").unwrap();
    assert!(r.act("mods/remove", json!({"id": "sync"})).unwrap_err().contains("turn it off first"));
    assert!(r.act("mods/remove", json!({"id": "../mods/sync"})).is_err());
    assert!(r.act("mods/remove", json!({"id": ""})).is_err());
    assert!(r.there("home/mods/sync/mod.json"));
}

/// Puts a made-up mod into the real Recycle Bin, so it runs only when asked for: cargo test -- --ignored
#[test]
#[ignore]
fn removes_to_the_recycle_bin() {
    let r = Rig::new("bin");
    r.import("Bin test.zip", &[("mod.json", DOC), ("files/A/X.BIN", "mod!")]).unwrap();
    assert_eq!(r.act("mods/remove", json!({"id": "Bin test"})), Ok(json!({"name": "New"})));
    assert_eq!((r.mods(), r.loader().was_added("Bin test")), (vec!["sync".to_string()], false));
}

// a made-up program, as in loader.rs, and a mod for it
const CODE: &str = r#"{"game":"1","exe":"mlb26.exe","patches":[{"name":"p","rva":4098,"old":"0203","new":"aabb","what":"w"}]}"#;

/// A program with one section: 0x1000 in memory (0x10 long there), 0x200 bytes in the file from 0x400.
fn program() -> Vec<u8> {
    let mut p = vec![0u8; 0x600];
    p[..2].copy_from_slice(b"MZ");
    p[0x3c] = 0x80;
    p[0x80..0x84].copy_from_slice(b"PE\0\0");
    p[0x86] = 1; // sections
    for (i, value) in [0x10u32, 0x1000, 0x200, 0x400].into_iter().enumerate() {
        p[0x98 + 8 + i * 4..][..4].copy_from_slice(&value.to_le_bytes());
    }
    for (i, b) in p[0x400..].iter_mut().enumerate() {
        *b = i as u8;
    }
    p
}

// ---- many mods at once

impl Rig {
    /// Three mods of files: a and b on the same file, c on another; and a code mod.
    fn many(name: &str) -> Self {
        let r = Rig::new(name);
        r.put("game/A/Y.BIN", "orig");
        fs::write(r.0.join("fbx/game/mlb26.exe"), program()).unwrap();
        for (id, file) in [("a", "X"), ("b", "X"), ("c", "Y")] {
            r.put(&format!("home/mods/{id}/mod.json"), DOC);
            r.put(&format!("home/mods/{id}/files/A/{file}.BIN"), &format!("mod{id}"));
        }
        r.put("home/mods/code/mod.json", DOC);
        r.put("home/mods/code/code.json", CODE);
        r
    }
    fn on(&self) -> Vec<String> {
        let loader = self.loader();
        self.mods().into_iter().filter(|m| loader.mode(m) == Ok(Mode::On)).collect()
    }
}

#[test]
fn all_on_all_off_and_back() {
    let r = Rig::many("all");
    r.loader().install("a").unwrap(); // else a and b are the player's choice
    let before = fs::read(r.0.join("fbx/game/mlb26.exe")).unwrap();
    let on = r.act("all", json!({"on": true})).unwrap();
    assert_eq!((&on["count"], on["refused"].as_array().unwrap().len()), (&json!(3), 1));
    assert!(on["refused"][0].as_str().unwrap().starts_with("b stayed off: b and a both change"), "{on}");
    assert_eq!(r.on(), ["a", "c", "code", "sync"]);
    assert_eq!(r.act("all", json!({"on": false})), Ok(json!({"count": 4, "left": []})));
    assert!(r.on().is_empty() && fs::read(r.0.join("fbx/game/mlb26.exe")).unwrap() == before);
    r.act("all", json!({"on": true})).unwrap();
    r.loader().install("a").unwrap();
    assert_eq!(r.act("all/back", json!({})), Ok(json!({"files": 2})));
    assert_eq!((r.read("game/A/X.BIN"), r.read("game/A/Y.BIN")), ("orig".into(), "orig".into()));
    // something else changed a file: it is left alone, and said
    r.loader().install("c").unwrap();
    r.put("game/A/Y.BIN", "else");
    assert_eq!(r.act("all", json!({"on": false})).unwrap()["left"], json!(["c"]));
    assert!(r.act("all/back", json!({})).unwrap_err().contains("left alone: c"));
    assert_eq!(r.read("game/A/Y.BIN"), "else");
}

/// Which of several that clash comes on is not decided by their names.
#[test]
fn all_on_leaves_the_choice_to_the_player() {
    let r = Rig::many("choice");
    r.put("home/mods/d/mod.json", DOC);
    r.put("home/mods/d/files/A/X.BIN", "modd");
    assert_eq!(r.act("all", json!({"on": true})), Ok(json!({"count": 3, "refused": ["a, b and d can't be on together. Pick one."]})));
    assert_eq!((r.on(), r.read("game/A/X.BIN")), (vec!["c".to_string(), "code".into(), "sync".into()], "orig".into()));
    r.put("home/mods/d/files/A/Y.BIN", "modd"); // now c is on, and in the way of d
    let refused = r.act("all", json!({"on": true})).unwrap()["refused"].clone();
    assert_eq!(refused[0], "a and b can't be on together. Pick one.");
    assert!(refused[1].as_str().unwrap().starts_with("d stayed off:"), "{refused}");
    r.loader().uninstall("c").unwrap();
    let refused = r.act("all", json!({"on": true})).unwrap()["refused"].clone();
    assert!(refused.as_array().unwrap().len() == 1 && refused[0].as_str().unwrap().ends_with("can't all be on together. Switch on the ones you want."), "{refused}");
}

#[test]
fn swaps_both_or_neither() {
    let r = Rig::many("swap");
    r.loader().install("a").unwrap();
    assert!(r.loader().install("b").unwrap_err().ends_with("Turn off a first."), "the page reads the name from this sentence");
    r.act("swap", json!({"off": "a", "on": "b"})).unwrap();
    assert_eq!((r.on(), r.read("game/A/X.BIN")), (vec!["b".to_string()], "modb".into()));
    r.put("home/mods/a/files/A/X.BIN", "another size");
    assert!(r.act("swap", json!({"off": "b", "on": "a"})).unwrap_err().ends_with("Your mods are switched as they were before."));
    assert_eq!((r.on(), r.read("game/A/X.BIN")), (vec!["b".to_string()], "modb".into()));
    assert!(r.act("swap", json!({"off": "b", "on": "../a"})).is_err());
}

#[test]
fn sets_of_mods() {
    let r = Rig::many("sets");
    for id in ["a", "code"] { r.loader().install(id).unwrap(); }
    r.act("sets/save", json!({"name": " My set "})).unwrap();
    r.act("all", json!({"on": false})).unwrap();
    for id in ["b", "c", "sync"] { r.loader().install(id).unwrap(); }
    r.act("sets/save", json!({"name": "Other"})).unwrap();
    assert_eq!(r.act("sets/use", json!({"name": "My set"})), Ok(json!({"missing": []})));
    assert_eq!(r.on(), ["a", "code"]);
    // one mod of the set cannot come on: everything stays
    r.put("home/mods/c/files/A/Y.BIN", "another size");
    assert!(r.act("sets/use", json!({"name": "Other"})).unwrap_err().contains("another size"));
    assert_eq!(r.on(), ["a", "code"]);
    fs::remove_dir_all(r.0.join("home/mods/c")).unwrap();
    assert_eq!(r.act("sets/use", json!({"name": "Other"})), Ok(json!({"missing": ["c"]})));
    assert_eq!(r.on(), ["b", "sync"]);
    r.act("sets/delete", json!({"name": "Other"})).unwrap();
    assert_eq!(r.loader().sets().unwrap().keys().collect::<Vec<_>>(), ["My set"]);
    assert!(r.act("sets/save", json!({"name": "  "})).is_err() && r.act("sets/use", json!({"name": "x"})).is_err());
}

// ---- sharing

#[test]
fn a_shared_mod_can_be_added() {
    let r = Rig::many("share");
    for (path, text) in [("notes.txt", "n"), ("run.exe", "p"), ("work/a", ""), ("work/b", ""), ("LICENSE-x.txt", "l")] {
        r.put(&format!("home/mods/code/{path}"), text);
    }
    r.put("home/mods/code/mod.json", r#"{"name":"New","version":"2","description":"d","secret":"C:\\me"}"#);
    let (path, left) = r.loader().share("code").unwrap();
    assert_eq!(left, ["run.exe", "work/ (2 files)"]);
    let data = fs::read(path).unwrap();
    assert_eq!(r.loader().import("code.zip", &data), Ok("code (2)".into()));
    assert_eq!(r.read("home/mods/code (2)/code.json"), CODE);
    assert!(!r.read("home/mods/code (2)/mod.json").contains("secret") && r.there("home/mods/code (2)/LICENSE-x.txt"));
    assert!(r.loader().share("a").unwrap_err().contains("whole files of the game"));
    assert!(r.loader().share("../mods/code").is_err());
}

// ---- a running save

/// The unpacked save of a made-up league: 3,100 men, 25 for each of 124 clubs, with short copies of the tables around it.
fn save_of_a_league() -> Vec<u8> {
    let text = |t: &str| { let mut b = t.as_bytes().to_vec(); b.resize(16, 0); b };
    let man = |n: usize| [vec![0x5A; 28], ((n / 25) as u32).to_le_bytes().to_vec(), (1000 + n as u16).to_le_bytes().to_vec(), vec![7, 0, 8, 0], text("Al"), text(&format!("Man{n}")), vec![u8::from(n % 25 > 9)]].concat();
    let profs = |count: usize| (0..count).map(man).collect::<Vec<_>>();
    let ratings = |count: usize| vec![[vec![60], vec![70; 25]].concat(); count];
    let slots = |clubs: usize| (0..clubs).map(|club| {
        let mut list = vec![0u8; 380];
        for k in 0..25 { if club < 124 { let at = 4 * if k > 9 { 30 + k } else { k }; list[at..at + 4].copy_from_slice(&((club * 25 + k + 1) as u32).to_le_bytes()); } }
        list
    }).collect::<Vec<_>>();
    let clubs = |count: usize| (0..count).map(|n| [text(&format!("City{n}")), text("Team"), vec![b'S', 0]].concat()).collect::<Vec<_>>();
    let prof: &[(&str, u16)] = &[("UNSIGNED_PACK", 28), ("SIGNED_PACK", 4), ("PLAYER_ID", 2), ("FIRST_NAME_ID", 2), ("LAST_NAME_ID", 2), ("FIRST_NAME", 16), ("LAST_NAME", 16), ("POSITION", 1)];
    let rate = FIELDS.map(|f| (f, 1));
    let team: &[(&str, u16)] = &[("CITY_NAME", 16), ("TEAM_NAME", 16), ("SHORT_NAME", 2)];
    let list: &[(&str, u16)] = &[("PLAYER_NUMS", 380)];
    let mut out = le90(&[("D_ROSTER_HLPR", list, slots(2)), ("D_TEAM_PROF", team, clubs(2)), ("D_PLR_PROFILE", prof, profs(80)), ("D_PLAYER_ATTS", &rate, ratings(80))]);
    out.extend([0xFF; 77]); // what lies between is not known to the reader
    let more = le90(&[("D_PLR_PROFILE", prof, profs(3100)), ("D_PLAYER_ATTS", &rate, ratings(3100)), ("D_TEAM_PROF", team, clubs(154)), ("D_ROSTER_HLPR", list, slots(154))]);
    let data = more.windows(6).position(|w| w == b"[DATA]").unwrap() + 6;
    out.extend(&more[data..]);
    out
}

#[test]
fn players_of_a_running_save() {
    let r = Rig::new("running");
    let before = save_of_a_league();
    let folder = r.career(&before);
    let unpacked = || miniz_oxide::inflate::decompress_to_vec_zlib(&fs::read(folder.join("SAVE_000")).unwrap()).unwrap();
    assert_eq!(r.act("running/list", json!({})).unwrap()["saves"][0]["name"], "Road to the Show: Test Player, Team 2026");
    let state = r.act("running/open", json!({"id": ID})).unwrap();
    let him = &state["players"][26];
    assert_eq!((state["players"].as_array().unwrap().len(), &him["last"], &him["club"], &him["slot"]), (3100, &json!("Man26"), &json!(1), &json!(1)));
    let write = |row: usize, last: &str, values: Value| r.act("running/write", json!({"id": ID, "changes": [{"row": row, "number": 1000 + row, "last": last, "values": values}]}));
    write(26, "Man26", json!({"SPEED": 70})).unwrap();
    assert!(unpacked() == before, "written without a change: the same league");
    write(26, "Man26", json!({"SPEED": 71, "POTENTIAL": 90})).unwrap();
    assert_eq!(unpacked().iter().zip(&before).filter(|(a, b)| a != b).count(), 2);
    assert_eq!(r.act("running/player", json!({"id": ID, "row": 26})).unwrap()["now"]["SPEED"], 71);
    for (row, last, values) in [(26, "Man27", json!({"SPEED": 1})), (26, "Man26", json!({"SPEED": 100})), (26, "Man26", json!({"RANK": 1})), (9999, "Man26", json!({}))] {
        assert!(write(row, last, values).is_err());
    }
    let made = r.loader().save_backups();
    assert_eq!((made.len(), made[0].why.starts_with("before players in a save were changed")), (2, true));
    r.act("running/undo", json!({})).unwrap();
    assert!(unpacked() == before);
    // a save that is something else stays closed
    r.career(&career(1));
    assert!(r.act("running/open", json!({"id": ID})).unwrap_err().contains("does not know"));
    assert!(r.act("running/open", json!({"id": "../CARR"})).is_err());
}

// ---- music+

/// The page is there for a mod with a ready part "music", and for no other.
#[test]
fn the_page_needs_a_mod_that_plays() {
    let r = Rig::new("musicpage");
    let shown = |parts: &str| {
        r.put("home/mods/S/mod.json", &format!(r#"{{"name":"S","version":"1","description":"d","parts":{parts}}}"#));
        let mut card = json!({});
        port::card(&r.home(), &r.loader(), "S", &mut card);
        card["music"] == true
    };
    assert!(shown(r#"[{"id":"x","ready":true},{"id":"music","ready":true}]"#));
    assert!(!shown(r#"[{"id":"music","ready":false}]"#) && !shown(r#"[{"id":"x","ready":true}]"#) && !shown("[]"));
}

#[test]
fn songs_for_players_and_parks() {
    let r = Rig::roster("music");
    for song in ["Ann - One.mp3", "Two.MP3", "Öde.mp3", "note.txt"] { r.put(&format!("home/music/songs/{song}"), "mp3"); }
    let pick = |whose: Value, role: &str, songs: Value| r.act("music/pick", json!({"whose": whose, "role": role, "songs": songs}));
    assert_eq!(r.act("music", json!({})).unwrap()["songs"], json!(["Ann - One.mp3", "Two.MP3", "Öde.mp3"]));
    pick(json!({"man": man(2)}), "walkup", json!(["Ann - One.mp3", "Two.MP3"])).unwrap();
    pick(json!({"man": man(0)}), "entrance", json!(["Öde.mp3"])).unwrap();
    pick(json!("rtts"), "walkup", json!(["Two.MP3"])).unwrap();
    pick(json!({"club": 1}), "homer", json!(["Two.MP3"])).unwrap();
    pick(json!({"man": man(2)}), "homer", json!(["Öde.mp3"])).unwrap();
    pick(json!({"man": man(2)}), "homer", json!([])).unwrap();
    r.act("music/start", json!({"song": "Two.MP3", "seconds": 31.26})).unwrap();
    assert!(r.loader().play().is_err()); // no Python here: the start ends after the list
    let list = r.read("fbx/game/music.tsv");
    let song = |name: &str| r.home().join("music/songs").join(name).display().to_string().replace('/', "\\");
    let has = |key: &str, role: &str, name: &str, start: &str| list.replace('/', "\\").contains(&format!("\n{key}\t{role}\t{}\t{start}\t10\n", song(name)));
    assert!(has("id:12|Cole", "walkup", "Ann - One.mp3", "0") && has("id:12|Cole", "walkup", "Two.MP3", "31.3"), "{list}");
    assert!(has("id:10|Able", "entrance", "Öde.mp3", "0") && has("rtts", "walkup", "Two.MP3", "31.3") && has("team:1", "homer", "Two.MP3", "31.3"), "{list}");
    assert_eq!(list.lines().count(), 6);
    for (whose, role, songs) in [(json!("rtts"), "inning", json!([])), (json!({"club": 1}), "walkup", json!([])), (json!("rtts"), "walkup", json!(["../x.mp3"])), (json!({}), "walkup", json!([]))] {
        assert!(pick(whose, role, songs).is_err());
    }
    assert!(r.act("music/start", json!({"song": "Two.MP3", "seconds": -1})).is_err());
    // the volume of a moment and of a song: together behind the song's start, and nothing there in the middle
    let ends = || { assert!(r.loader().play().is_err()); r.read("fbx/game/music.tsv").lines().skip(1).map(|l| { let c: Vec<_> = l.split('\t').collect(); (c[1].to_string(), c[2].ends_with("Two.MP3"), c.get(4).map_or(0, |db| db.parse::<i32>().unwrap())) }).collect::<Vec<_>>() };
    let loud = |kind: &str, song: &str, db: i32| if song.is_empty() { r.act("music/volume", json!({"kind": kind, "db": db})) } else {
        // in every list that has the song
        for (whose, role) in [(json!("rtts"), "walkup"), (json!({"man": man(2)}), "walkup"), (json!({"club": 1}), "homer")] { r.act("music/volume", json!({"whose": whose, "kind": role, "song": song, "db": db}))?; }
        Ok(json!({}))
    };
    let kinds = ["walkup", "homer", "entrance", "inning"];
    assert!(ends().iter().all(|(_, _, db)| *db == 10), "nobody has touched a slider");
    loud("walkup", "", 4).unwrap();
    loud("", "Two.MP3", -6).unwrap();
    assert!(ends().iter().all(|(role, two, db)| *db == if role == "walkup" { 4 } else { 10 } + if *two { -6 } else { 0 }));
    loud("walkup", "", 18).unwrap();
    assert!(loud("", "Two.MP3", 20).unwrap_err().contains("+18"));
    loud("", "Two.MP3", 18).unwrap();
    assert!(ends().iter().all(|(role, two, db)| *db == if role == "walkup" || *two { 18 } else { 10 }), "never more than the library takes");
    loud("", "Two.MP3", 0).unwrap();
    for role in kinds { loud(role, "", 0).unwrap(); }
    assert!(ends().iter().all(|(_, _, db)| *db == 0), "0 is a choice, too, and stays one");
    assert!(r.read("fbx/game/music.tsv").lines().skip(1).all(|l| l.split('\t').count() == 4));
    // one place: the same file in the other lists stays as it is, also when its start is changed
    r.act("music/volume", json!({"whose": "rtts", "kind": "walkup", "song": "Two.MP3", "db": 6})).unwrap();
    r.act("music/start", json!({"song": "Two.MP3", "seconds": 12})).unwrap();
    assert_eq!(ends().iter().map(|(_, _, db)| *db).filter(|db| *db != 0).collect::<Vec<_>>(), [6]);
    assert!(r.act("music/volume", json!({"whose": "rtts", "kind": "homer", "song": "Two.MP3", "db": 6})).is_err(), "it is not in that list");
    // off the list and on again: it starts afresh
    pick(json!("rtts"), "walkup", json!([])).unwrap();
    pick(json!("rtts"), "walkup", json!(["Two.MP3"])).unwrap();
    assert!(ends().iter().all(|(_, _, db)| *db == 0));
    // what counted for the file everywhere goes to each of its places, and then they part
    let mut before: serde_json::Value = serde_json::from_str(&r.read("home/music/picks.json")).unwrap();
    before["louder"] = json!({"Two.MP3": 8});
    r.put("home/music/picks.json", &before.to_string());
    let eights = || ends().iter().filter(|(_, two, db)| *two && *db == 8).count();
    assert_eq!(eights(), 3);
    r.act("music/volume", json!({"whose": "rtts", "kind": "walkup", "song": "Two.MP3", "db": 0})).unwrap();
    assert_eq!(eights(), 2);
    loud("", "Two.MP3", 0).unwrap();
    r.act("music/start", json!({"song": "Two.MP3", "seconds": 31.3})).unwrap();
    // a library that takes more says so, and only then the sliders go that far
    assert!(loud("walkup", "", 40).unwrap_err().contains("+18"));
    for (says, top) in [(40, 40), (41, 41), (50, 50), (90, 50)] {
        r.put("home/mods/Real Baseball Overhaul/mod.json", &format!("{{\"name\":\"n\",\"version\":\"1\",\"description\":\"d\",\"loudest\":{says}}}"));
        assert_eq!(r.act("music", json!({})).unwrap()["loudest"], top);
        assert!(loud("inning", "", top + 1).is_err());
    }
    loud("walkup", "", 40).unwrap();
    assert!(ends().iter().all(|(role, _, db)| *db == if role == "walkup" { 40 } else { 0 }));
    r.put("home/mods/Real Baseball Overhaul/mod.json", "{\"name\":\"n\",\"version\":\"1\",\"description\":\"d\",\"loudest\":40}");
    // a song goes as far up, never past the top together, and far enough down for the loudest moment
    loud("", "Two.MP3", 40).unwrap();
    assert!(ends().iter().all(|(role, two, db)| *db == if role == "walkup" || *two { 40 } else { 0 }));
    loud("", "Two.MP3", -50).unwrap();
    assert!(ends().iter().all(|(role, two, db)| *db == match (role == "walkup", *two) { (true, true) => -10, (true, false) => 40, (false, true) => -24, _ => 0 }));
    assert!(loud("", "Two.MP3", -52).is_err() && loud("", "Two.MP3", 42).is_err());
    loud("", "Two.MP3", 40).unwrap();
    loud("walkup", "", -12).unwrap();
    fs::remove_dir_all(r.home().join("mods/Real Baseball Overhaul")).unwrap();
    assert!(r.act("music", json!({})).unwrap()["own"].as_object().unwrap().iter().all(|(at, db)| *db == if at.ends_with("Two.MP3") { 18 } else { 0 }), "the slider shows what counts");
    assert!(ends().iter().all(|(role, two, db)| !*two || *db == if role == "walkup" { 6 } else { 18 }));
    r.put("home/mods/Real Baseball Overhaul/mod.json", "{\"name\":\"n\",\"version\":\"1\",\"description\":\"d\",\"loudest\":40}");
    loud("", "Two.MP3", 0).unwrap();
    loud("walkup", "", 40).unwrap();
    fs::remove_dir_all(r.home().join("mods/Real Baseball Overhaul")).unwrap();
    assert!(ends().iter().all(|(role, _, db)| *db == if role == "walkup" { 18 } else { 0 }), "back with an older library");
    // the one slider of the first trial counts for every moment until one of them is moved
    let mut old: serde_json::Value = serde_json::from_str(&r.read("home/music/picks.json")).unwrap();
    old.as_object_mut().unwrap().remove("kinds");
    old["volume"] = json!(6);
    r.put("home/music/picks.json", &old.to_string());
    assert!(ends().iter().all(|(_, _, db)| *db == 6));
    loud("homer", "", -4).unwrap();
    assert!(ends().iter().all(|(role, _, db)| *db == if role == "homer" { -4 } else { 6 }));
    assert!(loud("walkup", "", 60).is_err() && r.act("music/volume", json!({"whose": "rtts", "kind": "walkup", "song": "gone.mp3", "db": 2})).is_err() && r.act("music/volume", json!({})).is_err());
    assert_eq!(port::file(&r.home(), "song?name=Two.MP3"), Some(("audio/mpeg", b"mp3".to_vec())));
    assert_eq!(port::file(&r.home(), "song?name=..%2Fpicks.json"), None);
    // without picks the list goes; one of somebody else stays
    for (whose, role) in [(json!({"man": man(2)}), "walkup"), (json!({"man": man(0)}), "entrance"), (json!("rtts"), "walkup"), (json!({"club": 1}), "homer")] { pick(whose, role, json!([])).unwrap(); }
    assert!(r.loader().play().is_err());
    assert!(!r.there("fbx/game/music.tsv"));
    r.put("fbx/game/music.tsv", "mine");
    pick(json!("rtts"), "walkup", json!(["Two.MP3"])).unwrap();
    assert!(r.loader().play().is_err());
    assert_eq!(r.read("fbx/game/music.tsv"), "mine");
}

// ---- a first start on another PC

#[test]
fn a_first_start() {
    let r = Rig::new("first");
    fs::remove_file(r.0.join("home/config.json")).unwrap();
    fs::remove_dir_all(r.0.join("home/mods")).unwrap();
    assert_eq!(r.act("fastballx/where", json!({})).unwrap()["found"], false);
    for ask in ["roster", "roster/use", "all/back", "report/make", "saves", "careers", "sets", "saves/make"] {
        if let Err(e) = r.act(ask, json!({})) { assert!(e.contains("Choose its folder in SETTINGS"), "{ask}: {e}"); }
    }
    assert!(r.act("fastballx/set", json!({"folder": r.0.join("game")})).unwrap_err().contains("FastballX.exe is not in"));
    r.act("fastballx/set", json!({"folder": format!("\"{}\" ", r.0.join("fbx").display())})).unwrap();
    assert_eq!(r.act("fastballx/where", json!({})).unwrap()["found"], true);
    assert_eq!(r.act("saves/make", json!({})), Ok(json!({"made": true})));
}

// ---- the report

#[test]
fn a_report_without_names() {
    let r = Rig::new("report");
    port::start(&r.home());
    port::log(&r.home(), "switch", br#"{"id":"x"}"#, &Err(format!("Could not read {}", r.home().join("mods").display())));
    let made = r.act("report/make", json!({})).unwrap();
    let names: Vec<&str> = made["files"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["summary.txt", "manager.log", "game.log"]);
    let text = |name: &str| r.act("report/file", json!({"name": name})).unwrap()["text"].as_str().unwrap().to_string();
    assert!(text("manager.log").contains(r"Could not read [manager]\mods"), "{}", text("manager.log"));
    assert_eq!(text("game.log"), "Loading C:\\[...]\\a.prx\n");
    assert!(text("summary.txt").contains("V-Sync 1: off") && text("summary.txt").contains("start.log: there is none"));
    assert!(r.act("report/file", json!({"name": "../config.json"})).is_err());
    let path = r.loader().save_report(&r.loader().gather_report()).unwrap();
    let mut start = [0; 4];
    fs::File::open(&path).unwrap().read_exact(&mut start).unwrap();
    assert_eq!(&start, b"PK\x03\x04");
    assert!(path.starts_with(r.home().join("reports")));
}

#[test]
fn other_requests_are_not_ours() {
    let r = Rig::new("other");
    assert!(port::act(&r.home(), "nothing", b"").is_none());
    assert!(port::file(&r.home(), "config.json").is_none());
    assert!(r.act("open", json!({"what": "C:\\"})).is_err());
}

// ---- careers

/// The two tables of a save around the tokens, as the game writes them.
fn career(tokens: u16) -> Vec<u8> {
    let name = |t: &str| { let mut n = t.as_bytes().to_vec(); n.resize(16, 0); n };
    let field = |t: &str, each: u16, many: u16| { let mut f = t.as_bytes().to_vec(); f.resize(22, 0); for n in [0, each, many, each * many, 0] { f.extend(n.to_le_bytes()); } f };
    let mut out = b"start".to_vec();
    out.extend(name("D_CR_TRNG_DATA"));
    out.extend((32u32 * 3 + 4).to_le_bytes());
    out.extend(3u32.to_le_bytes());
    for f in [field("OTHER", 1, 5), field("SHOW_TOKENS", 2, 1), field("LAST", 4, 1)] { out.extend(f); }
    out.extend(name("D_CR_TRNG_DATA"));
    out.extend(1u32.to_le_bytes());
    out.extend(b"12345");
    out.extend(tokens.to_le_bytes());
    out.extend(b"last");
    out.extend(name("D_NEXT"));
    out
}

const ID: &str = "CARR00000000047F0B45";

impl Rig {
    fn career(&self, data: &[u8]) -> PathBuf {
        let folder = self.0.join("fbx/game/_sd/savedata").join(ID);
        fs::create_dir_all(&folder).unwrap();
        let raw = miniz_oxide::deflate::compress_to_vec_zlib(data, 9);
        fs::write(folder.join("META"), ps5_mods::sha256::sha256(&raw)).unwrap();
        fs::write(folder.join("SAVE_000"), raw).unwrap();
        fs::write(folder.join("TITLE"), b"Test Player, Team 2026\0").unwrap();
        folder
    }
}

#[test]
fn tokens_change_two_bytes_of_one_save() {
    let r = Rig::new("tokens");
    let folder = r.career(&career(23));
    let time = || fs::metadata(folder.join("SAVE_000")).unwrap().modified().unwrap();
    let old = std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_700_000_000);
    fs::OpenOptions::new().write(true).open(folder.join("SAVE_000")).unwrap().set_modified(old).unwrap();
    let list = r.act("careers", json!({})).unwrap();
    assert_eq!((&list["careers"][0]["label"], &list["careers"][0]["points"]), (&json!("Test Player, Team 2026"), &json!(23)));
    assert_eq!(r.act("careers/tokens", json!({"id": ID, "amount": 1000})), Ok(json!({"points": 1023})));
    let raw = fs::read(folder.join("SAVE_000")).unwrap();
    assert_eq!(miniz_oxide::inflate::decompress_to_vec_zlib(&raw).unwrap(), career(1023), "only the tokens");
    assert_eq!(time(), old, "the time of the last save stays");
    assert_eq!(fs::read(folder.join("META")).unwrap(), ps5_mods::sha256::sha256(&raw));
    assert_eq!((r.read(SAVE), fs::read(folder.join("TITLE")).unwrap()), ("now".into(), b"Test Player, Team 2026\0".to_vec()));
    let made = r.loader().save_backups();
    assert_eq!((made.len(), made[0].why.as_str()), (1, "before tokens were added"));
    r.loader().restore_saves(&made[0].id).unwrap();
    assert_eq!(r.act("careers", json!({})).unwrap()["careers"][0]["points"], 23);
    let no = |amount: u64, text: &str| { let e = r.act("careers/tokens", json!({"id": ID, "amount": amount})).unwrap_err(); assert!(e.contains(text), "{e}"); };
    no(0, "from 1 to 29,977");
    no(29978, "from 1 to 29,977");
    no(1 << 40, "from 1 to 29,977");
    assert!(r.act("careers/tokens", json!({"id": "../CARR1", "amount": 1})).is_err());
}

/// NEVER RUN OUT: filled up before PLAY, with a backup, and only for the player it was switched on for.
#[test]
fn never_run_out() {
    let r = Rig::new("keep");
    let folder = r.career(&career(23));
    let points = || r.act("careers", json!({})).unwrap()["careers"][0].clone();
    assert_eq!(points()["keep"], false);
    assert!(r.loader().play().is_err()); // no Python here: the start ends after the saves
    assert_eq!(points()["points"], 23, "off by default");
    r.act("careers/keep", json!({"id": ID, "on": true})).unwrap();
    assert_eq!((&points()["keep"], &points()["points"]), (&json!(true), &json!(23)), "not before PLAY");
    assert!(r.loader().play().is_err());
    assert_eq!(points()["points"], 30000);
    let made = r.loader().save_backups().len();
    assert!(r.loader().play().is_err());
    assert_eq!(r.loader().save_backups().len(), made, "nothing to fill up, nothing touched");
    // another player's career in the same folder
    r.career(&career(5));
    fs::write(folder.join("TITLE"), b"Somebody Else, Team 2026\0").unwrap();
    assert!(r.loader().play().is_err());
    assert_eq!((&points()["keep"], &points()["points"]), (&json!(false), &json!(5)));
    // it cannot be done: the game does not start, and the saves stay
    fs::write(folder.join("TITLE"), b"Test Player, Team 2026\0").unwrap();
    use std::os::windows::fs::OpenOptionsExt;
    let open = fs::OpenOptions::new().read(true).share_mode(1).open(r.0.join("fbx/FastballX.exe")).unwrap();
    let e = r.loader().play().err().unwrap();
    assert!(e.contains("so the game was not started. FastballX is open."), "{e}");
    drop(open);
    assert_eq!(points()["points"], 5);
    r.act("careers/keep", json!({"id": ID, "on": false})).unwrap();
    assert!(r.loader().play().is_err());
    assert_eq!(points()["points"], 5);
}

#[test]
fn a_save_that_is_not_as_expected_stays() {
    let r = Rig::new("oddsave");
    let two = [career(1), career(2)].concat();
    let folder = r.career(&two);
    assert!(r.act("careers/tokens", json!({"id": ID, "amount": 1})).unwrap_err().contains("a layout the manager does not know"));
    fs::write(folder.join("META"), [0; 32]).unwrap();
    assert!(r.act("careers", json!({})).unwrap()["careers"][0]["problem"].as_str().unwrap().contains("damaged"));
    assert!(r.loader().save_backups().is_empty() && !r.there("fbx/game/_sd.ps5mod-new"));
}

// ---- the roster editor

/// An LE90 file: tables with their fields (name, bytes) and records.
fn le90(tables: &[(&str, &[(&str, u16)], Vec<Vec<u8>>)]) -> Vec<u8> {
    let name = |t: &str, n: usize| { let mut b = t.as_bytes().to_vec(); b.resize(n, 0); b };
    let mut desc = b"[DESC]".to_vec();
    let mut data = b"[DATA]".to_vec();
    for (table, fields, records) in tables {
        desc.extend(name(table, 16));
        desc.extend([0; 4]);
        desc.extend((fields.len() as u32).to_le_bytes());
        for (field, size) in *fields {
            desc.extend(name(field, 22));
            for n in [0, 0, 1, *size, 0] { desc.extend(n.to_le_bytes()); }
        }
        data.extend(name(table, 16));
        data.extend((records.len() as u32).to_le_bytes());
        for r in records { assert_eq!(r.len(), fields.iter().map(|f| usize::from(f.1)).sum::<usize>()); data.extend(r); }
    }
    [b"LE90".to_vec(), (desc.len() as u32).to_le_bytes().to_vec(), desc, data].concat()
}

const MEN: [(u16, &str, usize, u8); 6] = [(10, "Able", 0, 0), (11, "Baker", 1, 0), (12, "Cole", 0, 5), (13, "Drew", 1, 5), (14, "Evans", 35, 5), (65535, "Nobody", 511, 0)];
const FIELDS: [&str; 26] = ["RANK", "CONTACT_LEFT", "CONTACT_RIGHT", "POWER_LEFT", "POWER_RIGHT", "PLATE_VISION", "PLATE_DISCIPLINE", "BATTING_CLUTCH", "BUNTING_ABILITY", "SPEED", "BASE_STEALING", "ARM_STRENGTH", "ARM_ACCURACY",
    "FIELDING_ABILITY", "REACTION_TIME", "DURABILITY", "BLOCKING", "POTENTIAL", "STAMINA", "PITCHING_CLUTCH", "HITS_PER_BF", "HITS_PER_BF_RGHT", "HR_PER_BF", "K_PER_BF_LEFT", "K_PER_BF_RIGHT", "BB_PER_BF"];

impl Rig {
    fn roster(name: &str) -> Self {
        let r = Rig::new(name);
        let text = |t: &str| { let mut b = t.as_bytes().to_vec(); b.resize(16, 0); b };
        let profs = MEN.iter().map(|(number, last, club, pos)| [vec![0xA5; 28], (*club as u32 | 0x2AAA_AA00 & !0x1FF).to_le_bytes().to_vec(), number.to_le_bytes().to_vec(), vec![7, 0, 8, 0], text("Al"), text(last), vec![*pos]].concat()).collect();
        let ratings = MEN.iter().map(|_| [vec![60], vec![70; 25]].concat()).collect();
        let players = le90(&[("PLR_PROFS", &[("UNSIGNED_PACK", 28), ("SIGNED_PACK", 4), ("PLAYER_ID", 2), ("FIRST_NAME_ID", 2), ("LAST_NAME_ID", 2), ("FIRST_NAME", 16), ("LAST_NAME", 16), ("POSITION", 1)], profs),
            ("PLR_ATT", &FIELDS.map(|f| (f, 1)), ratings)]);
        let slots = (0..36).map(|club| {
            let mut list = vec![0u8; 380];
            for (row, (_, _, his, pos)) in MEN.iter().enumerate() { if *his == club { list[if *pos == 0 { 0 } else { 30 * 4 }] = row as u8 + 1; } }
            list
        }).collect();
        let clubs = (0..36).map(|n| [text(&format!("City{n}")), text("Team"), vec![b'S', 0]].concat()).collect();
        let rosters = le90(&[("D_TEAM_PROF", &[("CITY_NAME", 16), ("TEAM_NAME", 16), ("SHORT_NAME", 2)], clubs), ("D_ROSTER_HLPR", &[("PLAYER_NUMS", 380)], slots)]);
        r.put("home/mods/Base/mod.json", DOC);
        for copy in ["", "_INJ", "_LIVE"] {
            for (file, data) in [("PLAYERS", &players), ("ROSTERS", &rosters)] {
                for place in ["home/mods/Base/files", "game"] {
                    r.put(&format!("{place}/FRONTEND/STATS/{file}{copy}.BIN"), "");
                    fs::write(r.0.join(format!("{place}/FRONTEND/STATS/{file}{copy}.BIN")), data).unwrap();
                }
            }
            r.put(&format!("home/mods/Base/files/FRONTEND/STATS/STATS{copy}.BIN"), "stat");
            r.put(&format!("game/FRONTEND/STATS/STATS{copy}.BIN"), "game");
        }
        r
    }
    fn stat(&self, place: &str, file: &str) -> Vec<u8> { fs::read(self.0.join(place).join("FRONTEND/STATS").join(file)).unwrap() }
    fn differ(&self, file: &str) -> usize {
        self.stat("home/mods/Base/files", file).iter().zip(self.stat("game", file)).filter(|(a, b)| **a != *b).count()
    }
}

fn man(n: usize) -> Value { json!({"number": MEN[n].0, "last": MEN[n].1}) }

#[test]
fn a_roster_without_changes_is_the_same() {
    let r = Rig::roster("rosame");
    r.loader().install("Base").unwrap();
    let state = r.act("roster", json!({})).unwrap();
    assert_eq!((&state["base"], state["players"].as_array().unwrap().len(), &state["changes"]), (&json!("Base"), 5, &json!(0)), "the record nobody owns is not shown");
    assert_eq!(r.act("roster/use", json!({})), Ok(json!({"notes": []})));
    assert_eq!(r.on(), ["My roster"], "in place of the one it is made from");
    for file in ["PLAYERS.BIN", "PLAYERS_INJ.BIN", "PLAYERS_LIVE.BIN", "ROSTERS.BIN", "STATS.BIN"] { assert_eq!(r.differ(file), 0, "{file}"); }
}

/// Without any roster mod the changes are made on the game's own files, also while a mod has changed those.
#[test]
fn the_games_own_roster() {
    let r = Rig::roster("rogame");
    let own = r.stat("game", "PLAYERS.BIN");
    assert_eq!(r.act("roster", json!({})).unwrap()["base"], "*");
    r.act("roster/edit", json!({"man": man(0), "values": {"SPEED": 1}})).unwrap();
    r.act("roster/use", json!({})).unwrap();
    assert_eq!((r.on(), r.differ("PLAYERS.BIN"), r.differ("PLAYERS_INJ.BIN"), r.stat("game", "STATS.BIN")), (vec!["My roster".to_string()], 1, 1, b"game".to_vec()));
    r.act("roster/edit", json!({"man": man(0), "values": {"SPEED": 2}})).unwrap();
    r.act("roster/use", json!({})).unwrap();
    assert_eq!(r.differ("PLAYERS.BIN"), 1, "from the original, not from the changed file");
    r.act("roster/forget", json!({"man": man(0)})).unwrap();
    r.act("roster/use", json!({})).unwrap();
    r.loader().uninstall("My roster").unwrap();
    assert_eq!(r.stat("game", "PLAYERS.BIN"), own);
}

#[test]
fn a_change_touches_only_its_bytes_in_all_copies() {
    let r = Rig::roster("roedit");
    let base = r.stat("home/mods/Base/files", "PLAYERS.BIN");
    r.act("roster/edit", json!({"man": man(0), "values": {"K_PER_BF_RIGHT": 88}})).unwrap();
    r.act("roster/use", json!({})).unwrap();
    for copy in ["", "_INJ", "_LIVE"] { assert_eq!((r.differ(&format!("PLAYERS{copy}.BIN")), r.differ(&format!("ROSTERS{copy}.BIN"))), (1, 0)); }
    // everything of the other kinds, and back
    r.act("roster/edit", json!({"man": man(0), "values": {"JERSEY": 7, "HEIGHT": 80, "BATS": "S", "THROWS": "R", "FIRST_NAME": "Bo", "LAST_NAME": "Zimmer", "POTENTIAL": 99}})).unwrap();
    let now = r.act("roster/player", json!({"man": man(0)})).unwrap();
    assert_eq!((&now["now"]["JERSEY"], &now["now"]["HEIGHT"], &now["now"]["BATS"], &now["now"]["LAST_NAME"], &now["was"]["LAST_NAME"]), (&json!(7), &json!(80), &json!("S"), &json!("Zimmer"), &json!("Able")));
    r.act("roster/use", json!({})).unwrap();
    assert!(r.differ("PLAYERS.BIN") > 10 && r.differ("PLAYERS.BIN") < 45);
    r.act("roster/forget", json!({"man": man(0)})).unwrap();
    r.act("roster/use", json!({})).unwrap();
    assert_eq!(r.differ("PLAYERS_LIVE.BIN"), 0);
    assert_eq!(r.stat("home/mods/Base/files", "PLAYERS.BIN"), base, "never touched");
    for (field, value) in [("K_PER_BF_RIGHT", json!(100)), ("K_PER_BF_RIGHT", json!("x")), ("POTENTIAL", json!(59)), ("RANK", json!(99)), ("LAST_NAME", json!("Abcdefghijklmnop")), ("LAST_NAME", json!("李")), ("BATS", json!("RL")), ("FIRST_NAME", json!(" "))] {
        assert!(r.act("roster/edit", json!({"man": man(0), "values": {field: value}})).is_err(), "{field}");
    }
    assert!(r.act("roster/edit", json!({"man": man(5), "values": {"SPEED": 1}})).is_err(), "nobody");
}

#[test]
fn trades() {
    let r = Rig::roster("rotrade");
    let club = |n: usize| r.act("roster", json!({})).unwrap()["players"].as_array().unwrap().iter().find(|p| p["number"] == MEN[n].0).unwrap()["club"].clone();
    for (a, b, text) in [(0, 2, "same club"), (0, 3, "same position"), (2, 4, "MLB club")] {
        assert!(r.act("roster/trade", json!({"a": man(a), "b": man(b)})).unwrap_err().contains(text));
    }
    r.act("roster/trade", json!({"a": man(0), "b": man(1)})).unwrap();
    assert_eq!((club(0), club(1)), (json!(1), json!(0)));
    r.act("roster/use", json!({})).unwrap();
    assert_eq!((r.differ("ROSTERS.BIN"), r.differ("ROSTERS_INJ.BIN"), r.differ("PLAYERS.BIN")), (2, 2, 2));
    r.act("roster/untrade", json!({"at": 0})).unwrap();
    r.act("roster/use", json!({})).unwrap();
    assert_eq!((r.differ("ROSTERS.BIN"), r.differ("PLAYERS.BIN")), (0, 0));
}

#[test]
fn after_an_update_of_the_roster() {
    let r = Rig::roster("roupdate");
    r.act("roster/base", json!({"id": "Base"})).unwrap();
    r.act("roster/edit", json!({"man": man(0), "values": {"SPEED": 1}})).unwrap();
    r.act("roster/edit", json!({"man": man(1), "values": {"SPEED": 2}})).unwrap();
    r.act("roster/use", json!({})).unwrap();
    assert_eq!(r.act("roster", json!({})).unwrap()["newer"], false);
    for copy in ["", "_INJ", "_LIVE"] { // Able is somebody else now, and Baker's speed is another
        let path = r.0.join(format!("home/mods/Base/files/FRONTEND/STATS/PLAYERS{copy}.BIN"));
        let mut data = fs::read(&path).unwrap();
        let at = data.windows(4).position(|w| w == b"Able").unwrap();
        data[at] = b'X';
        let end = data.len() - 5 * 26 + 9;
        data[end] = 50;
        fs::write(&path, data).unwrap();
    }
    assert_eq!(r.act("roster", json!({})).unwrap()["newer"], true, "the roster was updated");
    let notes = r.act("roster/use", json!({})).unwrap()["notes"].clone();
    assert_eq!(r.act("roster", json!({})).unwrap()["newer"], false);
    assert_eq!(notes.as_array().unwrap().len(), 2, "{notes}");
    assert!(notes[0].as_str().unwrap().contains("Able (number 10) is not in this roster any more"), "{notes}");
    assert!(notes[1].as_str().unwrap().contains("Baker: the roster itself changed"), "{notes}");
    assert_eq!(r.differ("PLAYERS.BIN"), 1);
}

/// One of the files cannot come into the game: the roster that was on is on again.
#[test]
fn my_roster_or_the_one_before() {
    let r = Rig::roster("roback");
    r.loader().install("Base").unwrap();
    r.act("roster/edit", json!({"man": man(0), "values": {"SPEED": 1}})).unwrap();
    r.act("roster/use", json!({})).unwrap();
    r.act("roster/edit", json!({"man": man(0), "values": {"SPEED": 2}})).unwrap();
    r.put("home/mods/Base/files/FRONTEND/STATS/STATS.BIN", "another size");
    assert!(r.act("roster/use", json!({})).unwrap_err().ends_with("Your mods are switched as they were before."));
    assert_eq!((r.on(), r.differ("PLAYERS.BIN")), (vec!["My roster".to_string()], 1));
    assert_eq!(r.act("roster", json!({})).unwrap()["waiting"], true);
}

// ---- the roster as a choice inside Simulation++

/// "Base" and another form of it for part p, both inside the mod S, which is on.
fn inside(name: &str) -> Rig {
    let r = Rig::roster(name);
    fs::write(r.0.join("fbx/game/mlb26.exe"), program()).unwrap();
    let copy = |from: PathBuf, to: PathBuf| for e in fs::read_dir(&from).unwrap().flatten() { fs::create_dir_all(&to).unwrap(); fs::copy(e.path(), to.join(e.file_name())).unwrap(); };
    copy(r.0.join("home/mods/Base/files/FRONTEND/STATS"), r.0.join("home/mods/Form/files/FRONTEND/STATS"));
    r.put("home/mods/Form/mod.json", DOC);
    r.put("home/mods/Form/files/FRONTEND/STATS/STATS.BIN", "form"); // so that the two can be told apart
    r.put("home/mods/S/native/version.dll", "lib");
    r.put("home/mods/S/mod.json", &json!({"name": "S", "version": "1", "description": "d", "groups": [{"id": "g", "name": "G"}],
        "parts": [{"id": "p", "group": "g", "name": "P", "about": "t", "needs": [], "ready": true}],
        "rosters": [{"id": "base", "name": "The base", "mod": "Base", "with": {"p": "Form"}}]}).to_string());
    r.loader().install("S").unwrap();
    r
}

#[test]
fn my_roster_inside_a_mod() {
    let r = inside("inmine");
    let stats = || r.read("game/FRONTEND/STATS/STATS.BIN");
    assert_eq!(stats(), "form");
    let bases = r.act("roster", json!({})).unwrap();
    let ids: Vec<&str> = bases["bases"].as_array().unwrap().iter().map(|b| b["id"].as_str().unwrap()).collect();
    assert_eq!((ids, &bases["base"]), (vec!["*", "Base"], &json!("Base")), "one entry for both forms");
    r.act("roster/edit", json!({"man": man(0), "values": {"SPEED": 1}})).unwrap();
    r.act("roster/use", json!({})).unwrap();
    let picked = || r.loader().roster_choice("S").unwrap().unwrap().picked;
    assert_eq!((picked().as_str(), stats().as_str()), ("mine", "form"), "built from the form that is wanted");
    r.act("roster/choose", json!({"id": "base"})).unwrap();
    assert_eq!((picked().as_str(), r.on()), ("base", vec!["Form".to_string(), "S".into()]));
    r.act("roster/choose", json!({"id": "mine"})).unwrap();
    // off: the game's own; the page ROSTERS says what to do
    r.loader().uninstall("S").unwrap();
    assert_eq!((stats().as_str(), r.on().len()), ("game", 0));
    assert!(r.act("roster/use", json!({})).unwrap_err().contains("Switch S on first"));
    r.loader().install("S").unwrap();
    assert_eq!(r.on(), ["My roster", "S"]);
}

#[test]
fn sets_and_all_with_a_roster_inside() {
    let r = inside("insets");
    let stats = || r.read("game/FRONTEND/STATS/STATS.BIN");
    r.act("sets/save", json!({"name": "one"})).unwrap();
    r.act("roster/choose", json!({"id": "own"})).unwrap();
    r.act("sets/save", json!({"name": "two"})).unwrap();
    assert_eq!(stats(), "game");
    assert_eq!(r.act("sets/use", json!({"name": "one"})), Ok(json!({"missing": []})));
    assert_eq!((stats().as_str(), r.on()), ("form", vec!["Form".to_string(), "S".into()]));
    assert_eq!(r.act("all", json!({"on": false})), Ok(json!({"count": 1, "left": []})));
    assert_eq!((stats().as_str(), r.on().len()), ("game", 0));
    let on = r.act("all", json!({"on": true})).unwrap();
    assert_eq!((&on["refused"], stats().as_str()), (&json!([]), "form"), "the rosters are not mods that clash");
    assert!(r.on().contains(&"Form".to_string()) && !r.on().contains(&"Base".to_string()));
    r.act("sets/use", json!({"name": "two"})).unwrap();
    assert_eq!(stats(), "game");
    r.act("all/back", json!({})).unwrap();
    // a set of before the rosters moved in: it names them as mods, and that does no harm
    let mut old: Value = serde_json::from_str(&r.read("home/sets.json")).unwrap();
    old["old"] = json!({"mods": {"Base": true, "Form": false, "S": true}, "parts": {"S": {"p": true}}});
    r.put("home/sets.json", &old.to_string());
    assert_eq!(r.act("sets/use", json!({"name": "old"})), Ok(json!({"missing": []})));
    assert!(r.on().contains(&"S".to_string()));
}

// ---- game fixes with ALL ON, ALL OFF and sets

#[test]
fn all_and_sets_know_the_fixes() {
    let r = Rig::many("allfixes");
    let on = || r.act("fixes", json!({})).unwrap()["on"] == true;
    assert!(on());
    r.act("sets/save", json!({"name": "with"})).unwrap();
    r.act("all", json!({"on": false})).unwrap();
    assert!(!on(), "ALL OFF is the original game");
    r.act("all", json!({"on": true})).unwrap();
    assert!(on());
    r.act("fixes/set", json!({"on": false})).unwrap();
    r.act("sets/save", json!({"name": "without"})).unwrap();
    r.act("sets/use", json!({"name": "with"})).unwrap();
    assert!(on());
    r.act("sets/use", json!({"name": "without"})).unwrap();
    assert!(!on());
    // a set from before: it names the old mod
    let mut old: Value = serde_json::from_str(&r.read("home/sets.json")).unwrap();
    old["old"] = json!({"mods": {"Bug Fixes": true, "c": true}});
    r.put("home/sets.json", &old.to_string());
    assert_eq!(r.act("sets/use", json!({"name": "old"})), Ok(json!({"missing": []})));
    assert!(on());
    r.act("report/make", json!({})).unwrap();
    assert!(r.act("report/file", json!({"name": "summary.txt"})).unwrap()["text"].as_str().unwrap().contains("Game fixes: on"));
}

// ---- the player's own name for the roster

#[test]
fn a_name_for_the_roster() {
    let r = Rig::roster("roname");
    let name = |text: &str| r.act("roster/name", json!({"name": text})).map(|v| v["name"].as_str().unwrap().to_string());
    let shown = || r.act("roster", json!({})).unwrap()["name"].as_str().unwrap().to_string();
    assert_eq!(shown(), "My roster");
    for (text, kept) in [("  Brew   Crew 2027 ", "Brew Crew 2027"), ("Peña & Núñez (A+)", "Peña & Núñez (A+)"), ("O'Neill-Test, v1.2", "O'Neill-Test, v1.2"), ("CON", "CON"), ("x".repeat(30).as_str(), "x".repeat(30).as_str()), ("Žižek", "Žižek")] {
        assert_eq!(name(text).as_deref(), Ok(kept));
        assert_eq!(shown(), kept);
    }
    for bad in ["⚾", "\"quoted\"", "<b>x</b>", "a/b", "a\\b", "..", "- . -", "a\nb", "a\tb", "a\0b", "a:b", "a*b", "a|b", "100%", "\u{202e}abc", "e\u{301}", "ᴀ", "名前", "a\u{a0}b", "x".repeat(31).as_str()] {
        assert!(name(bad).unwrap_err().starts_with("Use letters"), "{bad:?}");
        assert_eq!(shown(), "Žižek", "nothing is changed by {bad:?}");
    }
    r.put("home/mods/Other/mod.json", &json!({"name": "Nice Name", "version": "1", "description": "d"}).to_string());
    for taken in ["nice name", "OTHER", "The game's own", "the game's own roster"] { assert!(name(taken).unwrap_err().contains("already have"), "{taken}"); }
    // empty: the usual one
    assert_eq!(name("   ").as_deref(), Ok("My roster"));
    // it reaches the mod, stays over a second time, and only the shown name is it
    name("Brew Crew").unwrap();
    r.act("roster/edit", json!({"man": man(0), "values": {"SPEED": 1}})).unwrap();
    r.act("roster/use", json!({})).unwrap();
    let info = || r.loader().info("My roster").unwrap().name;
    assert_eq!((info().as_str(), r.on()), ("Brew Crew", vec!["My roster".to_string()]));
    r.act("roster/use", json!({})).unwrap();
    assert_eq!(info(), "Brew Crew");
    let game = r.stat("game", "PLAYERS.BIN");
    name("Other Crew").unwrap();
    assert_eq!((info().as_str(), r.on(), r.stat("game", "PLAYERS.BIN") == game), ("Other Crew", vec!["My roster".to_string()], true), "another name at once, and nothing in the game changes");
    assert!(r.there("home/mods/My roster") && !r.there("home/mods/Other Crew"));
    assert_eq!(r.act("roster", json!({})).unwrap()["changes"], 1);
}

#[test]
fn a_roster_from_before_the_names() {
    let r = Rig::roster("rooldname");
    r.act("roster/edit", json!({"man": man(0), "values": {"SPEED": 1}})).unwrap();
    r.act("roster/use", json!({})).unwrap();
    let edits = r.read("home/roster/edits.json");
    assert!(!edits.contains("\"name\""), "nothing is written that was not chosen");
    assert_eq!(r.act("roster", json!({})).unwrap()["name"], "My roster");
    // somebody wrote a name into the file by hand
    let mut doc: Value = serde_json::from_str(&edits).unwrap();
    doc["name"] = json!("<b>\n");
    r.put("home/roster/edits.json", &doc.to_string());
    assert_eq!(r.act("roster", json!({})).unwrap()["name"], "My roster");
    r.act("roster/use", json!({})).unwrap();
    assert_eq!(r.loader().info("My roster").unwrap().name, "My roster");
}

#[test]
fn the_name_in_the_choice() {
    let r = inside("inname");
    r.act("roster/edit", json!({"man": man(0), "values": {"SPEED": 1}})).unwrap();
    r.act("roster/name", json!({"name": "Brew Crew"})).unwrap();
    r.act("roster/use", json!({})).unwrap();
    let c = r.loader().roster_choice("S").unwrap().unwrap();
    assert!(c.picked == "mine" && c.options.iter().any(|o| o.id == "mine" && o.name == "Brew Crew"));
}

// ---- PICTURE: resolution and V-Sync

const OLD_SYNC: &str = r#"{"name":"V-Sync","version":"1","description":"d","env":{"KYTY_GPU_PRESENT_MODE":"Fifo"}}"#;

#[test]
fn the_resolution_is_fastballx_own() {
    let r = Rig::new("size");
    let base = r.read("fbx/launcher.ini");
    let shown = || r.act("picture", json!({})).unwrap()["resolution"].clone();
    let set = |size: &str| r.act("picture/resolution", json!({"size": size}));
    assert_eq!(shown(), "1080", "FastballX takes this without the line");
    assert_eq!(r.read("fbx/launcher.ini"), base, "looking changes nothing");
    for size in ["2160", "1440", "1800", "1080"] {
        set(size).unwrap();
        assert_eq!((shown(), r.read("fbx/launcher.ini")), (json!(size), format!("{base}resolution={size}\r\n")));
    }
    let now = r.read("fbx/launcher.ini");
    for bad in ["", "720", "4K", "1080 ", "1080\r\nx=1", "01080"] { assert!(set(bad).is_err(), "{bad:?}"); }
    assert!(r.act("picture/resolution", json!({"size": 1080})).is_err());
    assert_eq!(r.read("fbx/launcher.ini"), now);
    // a value it does not know is shown and left until the player picks
    r.put("fbx/launcher.ini", &format!("{base}resolution=900\r\n"));
    assert_eq!((shown(), r.read("fbx/launcher.ini")), (json!("900"), format!("{base}resolution=900\r\n")));
    set("1440").unwrap();
    assert_eq!(r.read("fbx/launcher.ini"), format!("{base}resolution=1440\r\n"));
}

#[test]
fn the_resolution_when_it_cannot_be_changed() {
    use std::os::windows::fs::OpenOptionsExt;
    let r = Rig::new("sizeno");
    let ini = r.0.join("fbx/launcher.ini");
    let before = r.read("fbx/launcher.ini");
    let set = || r.act("picture/resolution", json!({"size": "1440"})).unwrap_err();
    for (file, says) in [("fbx/FastballX.exe", "Close FastballX first"), ("fbx/game/mlb26.exe", "The game is running")] {
        let open = fs::OpenOptions::new().read(true).share_mode(1).open(r.0.join(file)).unwrap();
        assert!(set().contains(says));
        drop(open);
    }
    let mut rights = fs::metadata(&ini).unwrap().permissions();
    rights.set_readonly(true);
    fs::set_permissions(&ini, rights.clone()).unwrap();
    assert!(set().contains("read-only"));
    #[allow(clippy::permissions_set_readonly_false)]
    rights.set_readonly(false);
    fs::set_permissions(&ini, rights).unwrap();
    assert_eq!(r.read("fbx/launcher.ini"), before);
    fs::remove_file(&ini).unwrap();
    assert!(set().contains("folder of FastballX"));
    assert!(!ini.exists() && r.act("picture", json!({})).unwrap()["resolution"].is_null());
}

#[test]
fn v_sync_is_a_setting() {
    let r = Rig::new("vsync");
    let sent = || r.loader().env().unwrap().get("KYTY_GPU_PRESENT_MODE").cloned();
    let shown = || r.act("picture", json!({})).unwrap()["vsync"] == true;
    let set = |on: bool| r.act("picture/vsync", json!({"on": on}));
    assert!(!shown() && sent().is_none(), "off for a new player");
    set(true).unwrap();
    assert_eq!((shown(), sent().as_deref()), (true, Some("Fifo")));
    // the game as it was made or all mods: neither is about this
    r.loader().all_off().unwrap();
    assert!(shown());
    // another mod with the same switch
    r.put("home/mods/other/mod.json", r#"{"name":"Other","version":"1","description":"d","env":{"KYTY_GPU_PRESENT_MODE":"Mailbox"}}"#);
    assert!(r.loader().install("other").unwrap_err().contains("V-Sync in SETTINGS"));
    set(false).unwrap();
    r.loader().install("other").unwrap();
    assert!(set(true).unwrap_err().contains("other"));
    assert_eq!((shown(), sent().as_deref()), (false, Some("Mailbox")));
}

#[test]
fn v_sync_that_was_a_mod() {
    let r = Rig::new("vsyncold");
    let shown = || r.act("picture", json!({})).unwrap()["vsync"] == true;
    let sent = || r.loader().env().unwrap().contains_key("KYTY_GPU_PRESENT_MODE");
    r.put("home/mods/V-Sync/mod.json", OLD_SYNC);
    assert!(!shown() && !sent(), "it was off and stays off");
    assert!(r.loader().hidden().unwrap().contains("V-Sync"));
    r.put("home/state.json", r#"{"originals":{},"installed":{"V-Sync":{}}}"#);
    assert!(shown() && sent(), "it was on and stays on");
    // an old set that names it still works and leaves it alone; so do ALL ON and ALL OFF
    r.put("home/sets.json", r#"{"old":{"mods":{"V-Sync":false,"sync":true}},"older":{"mods":{"V-Sync":true}}}"#);
    assert_eq!(r.loader().use_set("old").unwrap(), Vec::<String>::new());
    assert!(shown() && r.on().contains(&"sync".to_string()));
    r.loader().all_off().unwrap();
    r.loader().all_on().unwrap();
    assert!(shown());
    // the player's choice counts from then on, also without the folder
    r.act("picture/vsync", json!({"on": false})).unwrap();
    assert!(!shown() && !sent());
    fs::remove_dir_all(r.0.join("home/mods/V-Sync")).unwrap();
    assert_eq!(r.loader().use_set("older").unwrap(), Vec::<String>::new());
    assert!(!shown());
}

// ---- the report names nobody

#[test]
fn a_report_without_the_player_and_the_songs() {
    let r = Rig::new("reportnames");
    let user = std::env::var("USERNAME").unwrap_or_default();
    r.put("fbx/game/_sd/savedata/CARR0123456789ABCDEF/TITLE", "Zebulon Quux, Brewers 2027\0");
    r.put("home/saves/2026-12-01-1200 by hand/savedata/CARR0123456789ABCDEE/TITLE", "Gone Oldplayer, Cubs 2026\0");
    r.put("fbx/game/logs/pitching.log", "music: Nobody (rtts) walks up: song My Tune.mp3, from 1.0 s\nQuux is up, then Oldplayer\n");
    let files = |r: &Rig| -> Vec<String> { r.act("report/make", json!({})).unwrap()["files"].as_array().unwrap().iter().map(|f| f["name"].as_str().unwrap().to_string()).collect() };
    assert!(!files(&r).iter().any(|f| f.contains("before")), "no game before: nothing about it");
    r.put("fbx/game/logs/pitching.previous.log", "45.0 s of x\nmusic: 45.0 s of My Tune.mp3 for Quux are ready (+1 dB)\n");
    r.put("fbx/game/logs/stderr.previous.log", "Zebulon Quux\nNobody swings, NOBODY out\n");
    r.put("fbx/game/logs/anyps5.previous.log", &format!("Loading C:\\Users\\{user}\\Music\\My Tune.mp3\n"));
    let names = files(&r);
    assert_eq!(names.iter().filter(|f| f.contains("before")).count(), 3, "{names:?}");
    for name in &names {
        let text = r.act("report/file", json!({"name": name})).unwrap()["text"].as_str().unwrap().to_string();
        for bad in ["Quux", "Zebulon", "Oldplayer", "Nobody", "My Tune"] { assert!(!text.contains(bad), "{name} has {bad}: {text}"); }
        if user.len() > 2 && name.starts_with("game-before") { assert!(!text.contains(&user), "{name}: {text}"); }
    }
}

// ---- ADD A ROSTER

fn raw(r: &Rig, what: &str, body: &[u8]) -> Result<Value, String> { port::act(&r.home(), what, body).unwrap() }
/// A zip with files of any bytes, not packed.
fn zip_of(files: &[(&str, &[u8])]) -> Vec<u8> {
    let crc = |data: &[u8]| !data.iter().fold(!0u32, |c, b| (0..8).fold(c ^ u32::from(*b), |c, _| if c & 1 == 1 { c >> 1 ^ 0xEDB8_8320 } else { c >> 1 }));
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let (n, start) = (data.len() as u32, out.len() as u32);
        let mut head = vec![20, 0, 0, 0, 0, 0, 0, 0, 0, 0];
        for v in [crc(data), n, n] { head.extend(v.to_le_bytes()); }
        head.extend((name.len() as u16).to_le_bytes());
        head.extend([0, 0]);
        out.extend([b"PK\x03\x04", &head[..], name.as_bytes(), data].concat());
        list.extend([b"PK\x01\x02\x14\0", &head[..], &[0; 10], &start.to_le_bytes(), name.as_bytes()].concat());
    }
    let (at, long, count) = (out.len() as u32, list.len() as u32, (files.len() as u16).to_le_bytes());
    out.extend(list);
    out.extend([b"PK\x05\x06\0\0\0\0", &count[..], &count, &long.to_le_bytes(), &at.to_le_bytes(), &[0, 0]].concat());
    out
}

/// The files of the rig's roster "Base", with a jersey or so different from the game's.
fn others(r: &Rig) -> (Vec<u8>, Vec<u8>) {
    let mut players = r.stat("game", "PLAYERS.BIN");
    let last = players.len() - 5;
    players[last] ^= 1; // a rating
    (players, r.stat("game", "ROSTERS.BIN"))
}
fn lay(r: &Rig, rel: &str, data: &[u8]) { r.put(rel, ""); fs::write(r.0.join(rel), data).unwrap(); }
fn at_(r: &Rig, rels: &[&str]) -> Value { json!(rels.iter().map(|rel| r.0.join(rel).to_string_lossy().into_owned()).collect::<Vec<_>>()) }

#[test]
fn a_roster_from_the_switch_version() {
    let r = Rig::roster("addswitch");
    let (players, rosters) = others(&r);
    let zip = zip_of(&[("Pack/mod.json", br#"{"name": "Max: 2027 roster!", "version": "3"}"#), ("Pack/romfs/FRONTEND/STATS/PLAYERS.BIN", &players), ("Pack/romfs/FRONTEND/STATS/ROSTERS.BIN", &rosters),
        ("Pack/romfs/FRONTEND/STATS/STATS_INJ.BIN", b"numb"), ("Pack/romfs/TEXTURES/A.TEX", b"x"), ("Pack/exefs/a.dll", b"x")]);
    lay(&r, "in/Some.zip", &zip);
    assert_eq!(raw(&r, "import?name=Some.zip", &zip), Ok(json!({"roster": true})), "asked for on HOME, it goes the same way");
    let before = r.act("roster", json!({})).unwrap()["bases"].as_array().unwrap().len();
    let paths = at_(&r, &["in/Some.zip"]);
    assert_eq!(r.act("roster/see", json!({"paths": paths})), Ok(json!({"name": "Max 2027 roster", "left": true})));
    assert!(!r.there("home/mods/Max 2027 roster"), "only looked at");
    let done = r.act("roster/add", json!({"paths": paths, "name": "Max's"})).unwrap();
    assert_eq!((&done["id"], &done["inside"], &done["left"]), (&json!("Max's"), &Value::Null, &json!(true)));
    let there = |file: &str| r.stat("home/mods/Max's/files", file);
    for copy in ["", "_INJ", "_LIVE"] {
        assert_eq!((there(&format!("PLAYERS{copy}.BIN")) == players, there(&format!("ROSTERS{copy}.BIN")) == rosters, there(&format!("STATS{copy}.BIN"))), (true, true, b"numb".to_vec()), "{copy}");
    }
    assert!(!r.there("home/mods/Max's/files/TEXTURES") && !r.there("home/mods/Max's/exefs") && !r.there("home/mods/.import"));
    assert_eq!(r.act("roster", json!({})).unwrap()["bases"].as_array().unwrap().len(), before + 1);
    // into the game and out again, byte for byte
    let all = |r: &Rig| ["PLAYERS", "PLAYERS_INJ", "PLAYERS_LIVE", "ROSTERS", "ROSTERS_INJ", "ROSTERS_LIVE", "STATS", "STATS_INJ", "STATS_LIVE"].map(|f| r.stat("game", &format!("{f}.BIN")));
    let own = all(&r);
    assert!(r.on().is_empty(), "never on by itself");
    r.loader().install("Max's").unwrap();
    assert!(r.stat("game", "PLAYERS_LIVE.BIN") == players && r.stat("game", "STATS.BIN") == b"numb");
    let two = r.loader().install("Base").unwrap_err();
    assert!(two.contains("Turn off Max's first"), "one roster at a time: {two}");
    r.loader().all_off().unwrap();
    assert!(all(&r) == own);
    // the same again
    assert!(r.act("roster/see", json!({"paths": paths})).unwrap_err().contains("already have this roster: Max's"));
}

#[test]
fn a_roster_from_files_and_folders() {
    let r = Rig::roster("addfiles");
    let (players, rosters) = others(&r);
    let see = |paths: &Value| r.act("roster/see", json!({"paths": paths}));
    lay(&r, "in/dump/app0/deep/frontend/stats/players_live.bin", &players);
    lay(&r, "in/dump/app0/deep/frontend/stats/rosters_live.bin", &rosters);
    lay(&r, "in/dump/app0/deep/frontend/stats/PLAYERS.BIN", b"half a pair");
    lay(&r, "in/dump/app0/eboot.bin", b"x");
    assert_eq!(see(&at_(&r, &["in/dump"])), Ok(json!({"name": "dump", "left": true})));
    r.act("roster/add", json!({"paths": at_(&r, &["in/dump"]), "name": "Dumped"})).unwrap();
    assert!(r.stat("home/mods/Dumped/files", "PLAYERS.BIN") == players, "half a pair is not used");
    assert!(!r.there("home/mods/Dumped/files/FRONTEND/STATS/STATS.BIN"), "without STATS the game's own stay");
    r.act("roster/base", json!({"id": "Dumped"})).unwrap();
    assert_eq!(r.act("roster", json!({})).unwrap()["added"], json!(true));
    for (name, said) in [("dumped", "already have"), ("", "Type a name"), ("a/b", "letters, numbers"), ("con", "Windows"), ("My roster", "already have")] {
        let got = r.act("roster/add", json!({"paths": at_(&r, &["in/dump"]), "name": name})).unwrap_err();
        assert!(got.contains(said), "{name}: {got}");
    }
    // loose, and what does not fit: each time a sentence, and no new mod
    let mut second = players.clone();
    let last = second.len() - 6;
    second[last] ^= 1;
    lay(&r, "in/loose/PLAYERS.BIN", &second);
    lay(&r, "in/loose/ROSTERS.BIN", &rosters);
    assert_eq!(see(&at_(&r, &["in/loose/PLAYERS.BIN", "in/loose/ROSTERS.BIN"])).unwrap()["name"], json!("loose"));
    let own = r.stat("game", "PLAYERS.BIN");
    let mut foreign = players.clone();
    foreign[40] ^= 1; // in the description of the tables
    let mut wild = rosters.clone();
    let end = wild.len() - 1;
    wild[end] = 0x7f; // a man who is not there
    for (n, (p, q, said)) in [(&players[..players.len() - 1], &rosters[..], "another update"), (&foreign[..], &rosters[..], "another update"), (b"nonsense".as_slice(), &rosters[..], "another update"),
        (&own[..], &rosters[..], "the game's own roster"), (&players[..], &wild[..], "damaged")].into_iter().enumerate() {
        lay(&r, &format!("in/bad{n}/PLAYERS.BIN"), p);
        lay(&r, &format!("in/bad{n}/ROSTERS.BIN"), q);
        let got = see(&at_(&r, &[&format!("in/bad{n}")])).unwrap_err();
        assert!(got.contains(said), "{n}: {got}");
        assert!(r.act("roster/add", json!({"paths": at_(&r, &[&format!("in/bad{n}")]), "name": "Bad"})).is_err());
    }
    assert!(see(&at_(&r, &["in/loose/PLAYERS.BIN"])).unwrap_err().contains("Half of the roster"));
    assert!(see(&at_(&r, &["in/dump/app0/eboot.bin"])).unwrap_err().contains("There is no roster"));
    assert!(see(&at_(&r, &["in"])).unwrap_err().contains("more than one roster"));
    lay(&r, "in/broken.zip", b"PK nonsense");
    assert!(see(&at_(&r, &["in/broken.zip"])).unwrap_err().contains("not a usable zip"));
    assert!(!r.there("home/mods/Bad") && !r.there("home/mods/.import") && r.on().is_empty());
}

#[test]
fn what_is_taken_for_a_roster() {
    let r = Rig::roster("addwhat");
    let import = |files: &[(&str, &[u8])]| raw(&r, "import?name=x.zip", &zip_of(files));
    let (p, q) = ("FRONTEND/STATS/PLAYERS.BIN", "FRONTEND/STATS/ROSTERS.BIN");
    let doc = br#"{"name": "X", "version": "1", "description": ""}"#.as_slice();
    assert_eq!(import(&[(p, b"x"), (q, b"x")]), Ok(json!({"roster": true})), "without mod.json");
    assert_eq!(import(&[("mod.json", doc), (&format!("files/{p}"), b"x"), (&format!("files/{q}"), b"x")]), Ok(json!({"roster": true})));
    assert!(import(&[("mod.json", doc), ("romfs/A.TEX", b"x")]).unwrap_err().contains("Switch version"));
    // more than a roster: a mod as ever
    assert_ne!(import(&[("mod.json", doc), (&format!("files/{p}"), b"x"), (&format!("files/{q}"), b"x"), ("files/A.TEX", b"x")]), Ok(json!({"roster": true})));
}

#[test]
fn an_added_roster_in_the_choice_of_another_mod() {
    let r = inside("addchoice");
    let (players, rosters) = others(&r);
    lay(&r, "in/new/PLAYERS.BIN", &players);
    lay(&r, "in/new/ROSTERS.BIN", &rosters);
    let before = r.loader().roster_choice("S").unwrap().unwrap().picked;
    let done = r.act("roster/add", json!({"paths": at_(&r, &["in/new"]), "name": "Added one"})).unwrap();
    assert!(done["inside"].is_string());
    let choice = r.loader().roster_choice("S").unwrap().unwrap();
    assert!(choice.options.iter().any(|o| o.id == "added:Added one" && o.name == "Added one"));
    assert_eq!(choice.picked, before, "adding picks nothing");
    assert!(r.loader().absorbed().unwrap().contains("Added one"), "no line of its own on HOME");
    r.act("roster/choose", json!({"id": "added:Added one"})).unwrap();
    assert!(r.act("roster/remove", json!({"id": "Added one"})).unwrap_err().contains("picked on HOME"));
    assert!(r.act("roster/remove", json!({"id": "Base"})).is_err());
}

// ---- a mod that no longer comes with the manager

#[test]
fn a_mod_of_ours_that_is_gone() {
    use md5::{Digest, Md5};
    let made = |name: &str| { let r = Rig::new(name); fs::write(r.0.join("fbx/game/mlb26.exe"), program()).unwrap(); r.put("home/mods/Old/mod.json", DOC); r.put("home/mods/Old/code.json", CODE); r };
    let sum = |text: &str| Md5::digest(text.as_bytes()).iter().map(|b| format!("{b:02x}")).collect::<String>();
    let (ours, other) = (sum(CODE), sum("else"));
    let exe = |r: &Rig| fs::read(r.0.join("fbx/game/mlb26.exe")).unwrap();
    // on, and in a set: off, away, and the set has no word about it
    let r = made("goneon");
    r.loader().install("Old").unwrap();
    assert!(exe(&r) != program());
    r.act("sets/save", json!({"name": "one"})).unwrap();
    assert_eq!(r.loader().retire_these(&[("Old", &[&ours], "It is gone.", "")]).unwrap(), ["It is gone."]);
    assert!(exe(&r) == program() && !r.there("home/mods/Old") && !r.mods().contains(&"Old".to_string()));
    assert_eq!(r.act("sets/use", json!({"name": "one"})), Ok(json!({"missing": []})));
    assert!(r.loader().retire_these(&[("Old", &[&ours], "It is gone.", "")]).unwrap().is_empty(), "said once");
    // taken away by hand before: nothing is said, and the sets forget it
    let r = made("gonebefore");
    r.act("sets/save", json!({"name": "one"})).unwrap();
    fs::remove_dir_all(r.0.join("home/mods/Old")).unwrap();
    assert!(r.loader().retire_these(&[("Old", &[&ours], "x", "")]).unwrap().is_empty());
    assert_eq!(r.act("sets/use", json!({"name": "one"})), Ok(json!({"missing": []})));
    // the same with it still in the game: its places are known without the folder
    let r = made("goneleft");
    r.loader().install("Old").unwrap();
    fs::remove_dir_all(r.0.join("home/mods/Old")).unwrap();
    assert!(exe(&r) != program());
    assert_eq!(r.loader().retire_these(&[("Old", &[&ours], "x", CODE)]).unwrap(), ["x"]);
    assert!(exe(&r) == program());
    assert!(r.loader().retire_these(&[("Old", &[&ours], "x", CODE)]).unwrap().is_empty(), "said once");
    // off: only away
    let r = made("goneoff");
    assert_eq!(r.loader().retire_these(&[("Old", &[&ours], "x", "")]).unwrap().len(), 1);
    assert!(exe(&r) == program() && !r.there("home/mods/Old"));
    // somebody else's mod of that name, and ours with something added: left alone, on as it was
    let r = made("goneother");
    r.loader().install("Old").unwrap();
    assert!(r.loader().retire_these(&[("Old", &[&other], "x", "")]).unwrap().is_empty());
    r.put("home/mods/Old/notes.txt", "mine");
    assert!(r.loader().retire_these(&[("Old", &[&ours], "x", "")]).unwrap().is_empty());
    assert!(r.there("home/mods/Old") && r.on() == ["Old"]);
    assert_eq!(r.act("mods/retire", json!({})), Ok(json!({"said": []})));
}

/// The old numbers of a mod lie in the manager's folder. When that was deleted, they come out of the game's own program.
#[test]
fn old_numbers_from_the_game_itself() {
    let r = Rig::new("lostnumbers");
    fs::write(r.0.join("fbx/game/mlb26.exe"), program()).unwrap();
    let fnv = |b: &[u8]| b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, x| (h ^ u64::from(*x)).wrapping_mul(0x100_0000_01b3));
    r.put("home/mods/Sum/mod.json", DOC);
    r.put("home/mods/Sum/code.json", &CODE.replace("\"0203\"", &format!("\"fnv64:{:016x}\"", fnv(&[2, 3]))));
    let exe = || fs::read(r.0.join("fbx/game/mlb26.exe")).unwrap();
    r.loader().install("Sum").unwrap();
    fs::remove_dir_all(r.0.join("home/originals")).unwrap();
    let on = exe();
    assert!(r.loader().uninstall("Sum").unwrap_err().contains("not in the originals folder any more"));
    let mut game = vec![0u8; 0x6980 + 0x1100];
    fs::write(r.0.join("game/eboot.bin"), &game).unwrap();
    assert!(r.loader().uninstall("Sum").is_err() && exe() == on, "other numbers than the mod names are not taken");
    game[0x6980 + 4098..][..2].copy_from_slice(&[2, 3]);
    fs::write(r.0.join("game/eboot.bin"), &game).unwrap();
    r.loader().uninstall("Sum").unwrap();
    assert!(exe() == program());
}
