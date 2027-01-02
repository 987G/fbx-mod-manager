//! Everything here runs on a made-up game folder in the temp folder.
use std::collections::BTreeMap;
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, SystemTime};

use ps5_mods::{Game, Loader, Mode, names};

type Snap = BTreeMap<PathBuf, (Vec<u8>, SystemTime)>;

struct Rig(PathBuf);

impl Drop for Rig {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

impl Rig {
    fn new(name: &str) -> Self {
        let rig = Rig(std::env::temp_dir().join(format!("ps5-mods-{}-{name}", std::process::id())));
        for d in ["home", "fbx/game", "gäme one/A"] {
            fs::create_dir_all(rig.0.join(d)).unwrap();
        }
        fs::write(rig.game().join("eboot.bin"), "e").unwrap();
        for n in ["X", "Y", "Z"] {
            let path = rig.file(n);
            fs::write(&path, format!("orig{n}")).unwrap();
            let old = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000);
            OpenOptions::new().write(true).open(&path).unwrap().set_modified(old).unwrap();
        }
        fs::write(rig.exe(), "x").unwrap();
        rig.ini(&rig.game());
        rig.config(serde_json::json!({}));
        rig.add("one", &[("A/X.BIN", "mod1X"), ("A/Y.BIN", "mod1Y")]);
        rig.add("two", &[("A/Y.BIN", "mod2Y"), ("A/Z.BIN", "mod2Z")]);
        rig
    }
    fn game(&self) -> PathBuf { self.0.join("gäme one") }
    fn file(&self, n: &str) -> PathBuf { self.game().join(format!("A/{n}.BIN")) }
    fn exe(&self) -> PathBuf { self.0.join("fbx/game/mlb26.exe") }
    fn ini(&self, game: &Path) {
        fs::write(self.0.join("fbx/launcher.ini"), format!("# x\r\ngame_folder={}\r\nresolution=2160\r\n", game.display())).unwrap();
    }
    fn config(&self, known: serde_json::Value) {
        let json = serde_json::json!({"fastballx": self.0.join("fbx"), "known_originals": known});
        fs::write(self.0.join("home/config.json"), json.to_string()).unwrap();
    }
    fn add(&self, name: &str, files: &[(&str, &str)]) {
        let folder = self.0.join("home/mods").join(name);
        for (rel, text) in files {
            let path = folder.join("files").join(rel);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        }
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("mod.json"), r#"{"name":"n","version":"1","description":"d"}"#).unwrap();
    }
    fn loader(&self) -> Loader { Loader::new(&self.0.join("home")).unwrap() }
    fn read(&self, n: &str) -> String { fs::read_to_string(self.file(n)).unwrap() }
    fn snap(&self) -> Snap {
        fs::read_dir(self.game().join("A")).unwrap().map(|e| e.unwrap().path())
            .map(|p| (p.clone(), (fs::read(&p).unwrap(), p.metadata().unwrap().modified().unwrap()))).collect()
    }
    fn stops(&self, text: &str, act: impl FnOnce(&mut Loader) -> Result<usize, String>) {
        let before = self.snap();
        let error = act(&mut self.loader()).unwrap_err();
        assert!(error.contains(text), "{error}");
        assert_eq!(self.snap(), before);
    }
}

#[test]
fn round_trip() {
    let r = Rig::new("round");
    let before = r.snap();
    assert_eq!(r.loader().install("ONE"), Ok(2));
    assert_eq!((r.read("X"), r.read("Y"), r.read("Z")), ("mod1X".into(), "mod1Y".into(), "origZ".into()));
    assert_eq!(r.loader().mode("one"), Ok(Mode::On));
    assert_eq!(r.loader().install("one"), Ok(0));
    assert_eq!(r.loader().uninstall("one"), Ok(2));
    assert_eq!(r.snap(), before);
    assert_eq!(r.loader().uninstall("one"), Ok(0));
}

#[test]
fn two_mods_on_one_file() {
    let r = Rig::new("clash");
    r.loader().install("one").unwrap();
    r.stops("both change A/Y.BIN. Turn off one", |l| l.install("two"));
    r.loader().uninstall("one").unwrap();
    assert_eq!(r.loader().install("two"), Ok(2));
}

#[test]
fn someone_elses_file() {
    let r = Rig::new("foreign");
    r.loader().install("one").unwrap();
    fs::write(r.file("Y"), "alien").unwrap();
    assert_eq!(r.loader().mode("one"), Ok(Mode::Foreign));
    r.stops("something else", |l| l.uninstall("one"));
    r.stops("something else", |l| l.install("one"));
}

#[test]
fn known_original_differs() {
    let r = Rig::new("known");
    r.config(serde_json::json!({"A/X.BIN": "0"}));
    r.stops("something else", |l| l.install("one"));
}

#[test]
fn stopped_halfway() {
    let r = Rig::new("half");
    let before = r.snap();
    let held = OpenOptions::new().read(true).share_mode(1).open(r.file("Y")).unwrap(); // others may read, not replace
    assert!(r.loader().install("one").unwrap_err().contains("1 of 2"));
    drop(held);
    assert_eq!(r.loader().mode("one"), Ok(Mode::Partly));
    assert_eq!(r.loader().install("one"), Ok(1));
    assert_eq!(r.loader().uninstall("one"), Ok(2));
    assert_eq!(r.snap(), before);
}

#[test]
fn game_running() {
    let r = Rig::new("running");
    fs::copy(r"C:\Windows\System32\PING.EXE", r.exe()).unwrap();
    let start = || Command::new(r.exe()).args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).spawn();
    let mut game = start().unwrap();
    r.stops("running", |l| l.install("one"));
    r.stops("running", |l| l.uninstall("one"));
    game.kill().unwrap();
    game.wait().unwrap();
    let held = r.loader().hold_game_closed().unwrap();
    assert!(start().is_err(), "the game must not start during an install");
    drop(held);
}

#[test]
fn game_folder_moved() {
    let r = Rig::new("moved");
    r.loader().install("one").unwrap();
    let new = r.0.join("elsewhere");
    fs::rename(r.game(), &new).unwrap();
    r.ini(&new);
    assert_eq!(r.loader().mode("one"), Ok(Mode::On));
    r.loader().uninstall("one").unwrap();
    assert_eq!(fs::read(new.join("A/X.BIN")).unwrap(), b"origX");
}

#[test]
fn refusals() {
    let r = Rig::new("refusals");
    r.add("big", &[("A/X.BIN", "longer than it was")]);
    r.stops("another size", |l| l.install("big"));
    r.add("new", &[("A/Q.BIN", "q")]);
    r.stops("no file", |l| l.install("new"));
    r.add("boot", &[("BOOT/C.TXT", "x")]);
    r.stops("own copy", |l| l.install("boot"));
    r.stops("no mod called", |l| l.install("nobody"));
}

#[test]
fn damaged_safety_copy() {
    let r = Rig::new("damaged");
    r.loader().install("one").unwrap();
    fs::write(r.0.join("home/originals/A/X.BIN"), "bad!!").unwrap();
    r.stops("damaged", |l| l.uninstall("one"));
}

#[test]
fn newer_form_of_a_mod() {
    let r = Rig::new("newer");
    let before = r.snap();
    r.loader().install("one").unwrap();
    r.add("one", &[("A/X.BIN", "ver2X")]);
    r.stops("older form", |l| l.install("one"));
    r.loader().uninstall("one").unwrap();
    assert_eq!(r.snap(), before);
    r.loader().install("one").unwrap();
    assert_eq!(r.read("X"), "ver2X");
}

#[test]
fn what_fastballx_says_about_the_game() {
    let wait = |text: &'static str| Game { said: Box::new(text.as_bytes()), pid: 0 }.wait();
    assert_eq!(wait("{\"type\": \"ended\", \"code\": \"0x0\", \"ok\": true, \"text\": \"\"}\n"), Ok(()));
    let bad = wait("junk\n{\"type\": \"ended\", \"code\": \"0xc0000005\", \"ok\": false, \"text\": \"Update it.\"}\n").unwrap_err();
    assert!(bad.contains("0xc0000005") && bad.contains("Update it."), "{bad}");
    assert_eq!(wait("{\"type\": \"error\", \"text\": \"No disk.\"}\n"), Err("No disk.".into()));
    assert!(wait("").unwrap_err().contains("without saying why"));
}

#[test]
fn a_mod_of_switches() {
    let r = Rig::new("switches");
    let json = |name: &str, text: &str| {
        fs::create_dir_all(r.0.join("home/mods").join(name)).unwrap();
        fs::write(r.0.join("home/mods").join(name).join("mod.json"), text).unwrap();
    };
    let sync = r#"{"name":"V","version":"1","description":"d","env":{"KYTY_X":"Fifo"}}"#;
    json("sync", sync);
    json("sync2", sync);
    json("bad", r#"{"name":"V","version":"1","description":"d","env":{"PATH":"x"}}"#);
    let before = r.snap();
    assert!(r.loader().env().unwrap().is_empty(), "a broken mod that is off does not stop PLAY");
    r.stops("not one of", |l| l.install("bad"));
    fs::remove_dir_all(r.0.join("home/mods/bad")).unwrap();
    assert!(r.loader().env().unwrap().is_empty());
    assert_eq!(r.loader().install("sync"), Ok(0));
    assert_eq!(r.loader().mode("sync"), Ok(Mode::On));
    assert_eq!(r.loader().env().unwrap()["KYTY_X"], "Fifo");
    r.stops("same switch", |l| l.install("sync2"));
    r.loader().install("one").unwrap(); // beside a mod with files
    r.loader().uninstall("one").unwrap();
    assert_eq!(r.loader().uninstall("sync"), Ok(0));
    assert_eq!(r.loader().mode("sync"), Ok(Mode::Off));
    assert!(r.loader().env().unwrap().is_empty());
    assert_eq!(r.snap(), before);
}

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

impl Rig {
    fn code(&self, name: &str, patches: &[(u32, &str, &str)]) {
        let patches: Vec<_> = patches.iter()
            .map(|(rva, old, new)| serde_json::json!({"name": "p", "rva": rva, "old": old, "new": new, "what": "w"})).collect();
        self.add(name, &[]);
        fs::write(self.0.join("home/mods").join(name).join("code.json"),
                  serde_json::json!({"game": "1", "exe": "mlb26.exe", "patches": patches}).to_string()).unwrap();
    }
    fn add_code(&self) {
        fs::write(self.exe(), program()).unwrap();
        self.code("c1", &[(0x1002, "0203", "aabb"), (0x1100, "0001", "ccdd")]); // the second in the unused rest
        self.code("c2", &[(0x1003, "03", "ee")]);
        self.code("c3", &[(0x1008, "08", "ee")]);
    }
    fn program_stays(&self, text: &str, act: impl FnOnce(&mut Loader) -> Result<usize, String>) {
        let before = fs::read(self.exe()).unwrap();
        self.stops(text, act);
        assert_eq!(fs::read(self.exe()).unwrap(), before);
        assert!(!self.0.join("fbx/game/mlb26.exe.ps5mod-new").exists());
    }
}

#[test]
fn code_round_trip() {
    let r = Rig::new("code");
    r.add_code();
    assert_eq!(r.loader().mode("c1"), Ok(Mode::Off));
    assert_eq!(r.loader().install("c1"), Ok(2));
    let mut want = program();
    want[0x402..0x404].copy_from_slice(&[0xaa, 0xbb]);
    want[0x500..0x502].copy_from_slice(&[0xcc, 0xdd]);
    assert_eq!(fs::read(r.exe()).unwrap(), want);
    assert_eq!(r.loader().mode("c1"), Ok(Mode::On)); // read from the program: nothing was noted
    assert!(!r.0.join("home/state.json").exists());
    assert_eq!(r.loader().install("c1"), Ok(0));
    assert_eq!(r.loader().install("c3"), Ok(1)); // beside another code mod
    let mut now = fs::read(r.exe()).unwrap();
    now[0x450] = 0x77; // FastballX writes the resolution
    fs::write(r.exe(), now).unwrap();
    assert_eq!((r.loader().uninstall("c1"), r.loader().uninstall("c3")), (Ok(2), Ok(1)));
    let mut want = program();
    want[0x450] = 0x77;
    assert_eq!(fs::read(r.exe()).unwrap(), want);
    assert_eq!(r.loader().uninstall("c1"), Ok(0));
}

#[test]
fn code_partly_and_foreign() {
    let r = Rig::new("codemix");
    r.add_code();
    let mut p = program();
    p[0x402..0x404].copy_from_slice(&[0xaa, 0xbb]);
    fs::write(r.exe(), &p).unwrap();
    assert_eq!(r.loader().mode("c1"), Ok(Mode::Partly));
    assert_eq!(r.loader().uninstall("c1"), Ok(1));
    assert_eq!(fs::read(r.exe()).unwrap(), program());
    p[0x500] = 0x99;
    fs::write(r.exe(), &p).unwrap();
    assert_eq!(r.loader().mode("c1"), Ok(Mode::Foreign));
    r.program_stays("something else", |l| l.install("c1"));
    r.program_stays("something else", |l| l.uninstall("c1"));
    fs::write(r.exe(), "not a program").unwrap();
    r.program_stays("not built the way", |l| l.install("c1"));
    fs::remove_file(r.exe()).unwrap();
    assert_eq!(r.loader().mode("c1"), Ok(Mode::Off));
    r.stops("not built the game yet", |l| l.install("c1"));
}

#[test]
fn code_two_mods_on_one_place() {
    let r = Rig::new("codeclash");
    r.add_code();
    r.loader().install("c1").unwrap();
    assert_eq!(r.loader().mode("c2"), Ok(Mode::Off));
    r.program_stays("Turn off c1 first", |l| l.install("c2"));
    let before = fs::read(r.exe()).unwrap();
    assert_eq!(r.loader().uninstall("c2"), Ok(0));
    assert_eq!(fs::read(r.exe()).unwrap(), before);
    r.loader().uninstall("c1").unwrap();
    assert_eq!(r.loader().install("c2"), Ok(1));
}

#[test]
fn code_refusals() {
    let r = Rig::new("coderefuse");
    r.add_code();
    for patches in [&[(0x1002, "0203", "aa")][..], &[(0x1002, "02", "xy")], &[(0x1002, "02", "02")], &[],
                    &[(0x1002, "0203", "aabb"), (0x1003, "03", "cc")]] {
        r.code("bad", patches);
        r.program_stays("is not right", |l| l.install("bad"));
    }
    r.code("bad", &[(0x11ff, "ff00", "aabb")]); // over the end of the section
    r.program_stays("not built the way", |l| l.install("bad"));
    r.code("both", &[(0x1002, "02", "aa")]);
    r.add("both", &[("A/X.BIN", "mod1X")]);
    r.program_stays("Make two mods", |l| l.install("both"));
}

#[test]
fn code_while_the_game_runs() {
    let r = Rig::new("coderuns");
    r.add_code();
    let ping = fs::read(r"C:\Windows\System32\PING.EXE").unwrap();
    fs::write(r.exe(), &ping).unwrap();
    let mut game = Command::new(r.exe()).args(["-n", "30", "127.0.0.1"]).stdout(Stdio::null()).spawn().unwrap();
    let results = (r.loader().mode("c1"), r.loader().install("c1"), r.loader().uninstall("c1"));
    game.kill().unwrap();
    game.wait().unwrap();
    assert!(results.0.is_ok(), "the state can be read beside the game");
    assert!(results.1.unwrap_err().contains("running") && results.2.unwrap_err().contains("running"));
    assert_eq!(fs::read(r.exe()).unwrap(), ping);
}

// ---- data mods: places inside the game's files

fn md5(bytes: &[u8]) -> String {
    use md5::{Digest, Md5};
    Md5::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

impl Rig {
    /// "origX" etc. become longer files with room for several places.
    fn data(&self, name: &str, places: &[(&str, usize, &str)]) {
        self.add(name, &[]);
        let (mut blob, mut rows) = (Vec::new(), Vec::new());
        for (n, at, new) in places {
            let all = fs::read(self.file(n)).unwrap();
            rows.push(serde_json::json!({"file": format!("A/{n}.BIN"), "size": all.len(), "at": at, "len": new.len(),
                "old": md5(&all[*at..at + new.len()]), "new": md5(new.as_bytes()), "from": blob.len()}));
            blob.extend(new.bytes());
        }
        let folder = self.0.join("home/mods").join(name);
        fs::write(folder.join("data.bin"), blob).unwrap();
        fs::write(folder.join("data.json"), serde_json::json!({"data": "data.bin", "places": rows}).to_string()).unwrap();
    }
}

#[test]
fn data_round_trip() {
    let r = Rig::new("data-round");
    r.data("pics", &[("Z", 1, "RI"), ("X", 0, "O"), ("X", 3, "GX")]);
    let before = r.snap();
    assert_eq!(r.loader().mode("pics"), Ok(Mode::Off));
    assert_eq!(r.loader().install("PICS"), Ok(3));
    assert_eq!((r.read("X"), r.read("Z")), ("OriGX".into(), "oRIgZ".into()));
    assert_eq!(r.loader().mode("pics"), Ok(Mode::On));
    assert!(r.snap().iter().all(|(p, (_, t))| before[p].1 == *t), "file times stay");
    assert_eq!(r.loader().install("pics"), Ok(0));
    assert_eq!(r.loader().uninstall("pics"), Ok(3));
    assert_eq!(r.snap(), before);
    assert_eq!(r.loader().uninstall("pics"), Ok(0));
    assert_eq!(r.loader().install("pics"), Ok(3));
}

#[test]
fn data_beside_other_mods() {
    let r = Rig::new("data-clash");
    r.data("pics", &[("X", 0, "O")]);
    r.data("near", &[("X", 1, "R")]);
    r.data("same", &[("X", 0, "QQ")]);
    r.loader().install("pics").unwrap();
    r.stops("pics both change A/X.BIN. Turn off pics", |l| l.install("one"));
    r.stops("both change the same place", |l| l.install("same"));
    assert_eq!(r.loader().mode("same"), Ok(Mode::Off));
    assert_eq!(r.loader().install("near"), Ok(1));
    assert_eq!(r.loader().uninstall("pics"), Ok(1));
    assert_eq!(r.read("X"), "oRigX");
    r.loader().uninstall("near").unwrap();
    r.loader().install("one").unwrap();
    r.stops("Turn off one first", |l| l.install("pics"));
    assert_eq!(r.loader().mode("pics"), Ok(Mode::Off));
}

#[test]
fn data_cut_off_or_foreign() {
    let r = Rig::new("data-cut");
    r.data("pics", &[("X", 0, "ORIG"), ("Z", 0, "O")]);
    let before = r.snap();
    r.loader().install("pics").unwrap();
    fs::write(r.file("X"), "ORigX").unwrap(); // a power cut in the middle of a place
    assert_eq!(r.loader().mode("pics"), Ok(Mode::Partly));
    assert_eq!(r.loader().uninstall("pics"), Ok(2));
    assert_eq!(r.read("X"), "origX");
    r.loader().install("pics").unwrap();
    fs::write(r.file("X"), "alien").unwrap();
    assert_eq!(r.loader().mode("pics"), Ok(Mode::Foreign));
    r.stops("something else", |l| l.uninstall("pics"));
    r.stops("something else", |l| l.install("pics"));
    fs::write(r.file("X"), "longer than it was").unwrap();
    r.stops("another size", |l| l.uninstall("pics"));
    fs::write(r.file("X"), "ORIGX").unwrap();
    fs::write(r.0.join("home/originals/places/pics.bin"), "bad").unwrap();
    r.stops("missing or damaged", |l| l.uninstall("pics"));
    assert_eq!(before.len(), r.snap().len());
}

#[test]
fn data_refusals() {
    let r = Rig::new("data-no");
    r.data("pics", &[("X", 0, "O")]);
    let json = r.0.join("home/mods/pics/data.json");
    let good = fs::read_to_string(&json).unwrap();
    for (from, to, says) in [("A/X.BIN", "../X.BIN", "file name"), ("A/X.BIN", "C:/X.BIN", "file name"), ("A/X.BIN", "EBOOT.BIN", "own copy"),
                             ("data.bin", "../data.bin", "the name"), (&md5(b"O"), "0", "the bytes for")] {
        assert!(good.contains(from), "{from}");
        fs::write(&json, good.replace(from, to)).unwrap();
        r.stops(says, |l| l.install("pics"));
    }
    fs::write(&json, &good).unwrap();
    let game = OpenOptions::new().read(true).share_mode(1).open(r.exe()).unwrap();
    r.stops("The game is running", |l| l.install("pics"));
    drop(game);
    let held = OpenOptions::new().read(true).share_mode(1).open(r.file("X")).unwrap();
    r.stops("Could not write", |l| l.install("pics"));
    drop(held);
    // nothing was written: "off" clears the note, and other mods can go on
    assert_eq!(r.loader().uninstall("pics"), Ok(0));
    r.data("near", &[("Y", 0, "O")]);
    assert_eq!(r.loader().install("near"), Ok(1));
    fs::create_dir_all(r.0.join("home/mods/pics/files/A")).unwrap();
    fs::write(r.0.join("home/mods/pics/files/A/Y.BIN"), "origY").unwrap();
    r.stops("Make two mods", |l| l.install("pics"));
}

#[test]
fn data_power_cut() {
    let r = Rig::new("data-power");
    r.data("pics", &[("X", 0, "ORIG"), ("Z", 0, "O")]);
    r.data("near", &[("Y", 0, "O")]);
    let before = r.snap();
    let state = r.0.join("home/state.json");
    r.loader().install("pics").unwrap();
    assert!(!fs::read_to_string(&state).unwrap_or_default().contains("writing"));
    // as a power cut leaves it: the note is there, one place holds garbage, the other is still old
    let mut note: serde_json::Value = serde_json::from_str(&fs::read_to_string(&state).unwrap()).unwrap();
    note["writing"] = "pics".into();
    fs::write(&state, note.to_string()).unwrap();
    for (n, text) in [("X", "\0\0?!X"), ("Z", "origZ")] {
        fs::write(r.file(n), text).unwrap();
        OpenOptions::new().write(true).open(r.file(n)).unwrap().set_modified(before[&r.file(n)].1).unwrap();
    }
    assert_eq!(r.loader().mode("pics"), Ok(Mode::Partly));
    r.stops("something else", |l| l.install("pics"));
    r.stops("Turn pics off first", |l| l.install("near"));
    // without whole saved bytes nothing is touched
    let safe = r.0.join("home/originals/places/pics.bin");
    let saved = fs::read(&safe).unwrap();
    fs::write(&safe, "bad").unwrap();
    r.stops("something else", |l| l.uninstall("pics"));
    fs::write(&safe, saved).unwrap();
    assert_eq!(r.loader().uninstall("pics"), Ok(1));
    assert_eq!(r.snap(), before);
    assert!(!fs::read_to_string(&state).unwrap().contains("writing"));
    assert_eq!(r.loader().install("near"), Ok(1));
}

// ---- mods made of parts

const SIM: &str = "Simulation++";

/// needs: b -> a, c -> b; "later" is not ready
fn sim_json() -> serde_json::Value {
    let part = |id: &str, group: &str, needs: &[&str], ready: bool|
        serde_json::json!({"id": id, "group": group, "name": id.to_uppercase(), "about": "t", "needs": needs, "ready": ready});
    serde_json::json!({"name": "Simulation++", "version": "1.0", "description": "d",
        "groups": [{"id": "g", "name": "G"}, {"id": "h", "name": "H"}],
        "parts": [part("a", "g", &[], true), part("b", "g", &["a"], true), part("c", "h", &["b"], true),
                  part("d", "h", &[], true), part("later", "h", &["a"], false)],
        "replaces": {"one": ["a", "b"], "c3": ["d"]}, "known_dlls": [md5(b"earlier ours").to_uppercase()]})
}

impl Rig {
    fn fbx(&self, rel: &str) -> PathBuf { self.0.join("fbx/game").join(rel) }
    fn sim_with(&self, json: &serde_json::Value) {
        let folder = self.0.join("home/mods").join(SIM);
        fs::create_dir_all(folder.join("native")).unwrap();
        fs::write(folder.join("native/version.dll"), "library 1.0").unwrap();
        fs::write(folder.join("mod.json"), json.to_string()).unwrap();
    }
    fn sim(name: &str) -> Self {
        let r = Rig::new(name);
        r.add_code(); // c1, c2, c3
        r.sim_with(&sim_json());
        r
    }
    fn wishes(&self) -> String { fs::read_to_string(self.fbx("simulation.ini")).unwrap() }
    fn set(&self, set: &[(&str, bool)]) -> Result<(Vec<String>, Vec<String>), String> {
        let set = set.iter().map(|(id, on)| (id.to_string(), *on)).collect();
        self.loader().set_parts(SIM, &set).map(|along| (along.also_on, along.also_off))
    }
    fn parts_on(&self) -> String {
        let shown = self.loader().show_parts(SIM).unwrap().unwrap().1;
        shown.into_iter().filter(|s| s.on).map(|s| s.part.id).collect::<Vec<_>>().join(" ")
    }
    fn status(&self, text: &str, seconds: i64) {
        fs::create_dir_all(self.fbx("logs")).unwrap();
        fs::write(self.fbx("logs/simulation.status"), text).unwrap();
        let ini = self.fbx("simulation.ini").metadata().unwrap().modified().unwrap();
        let time = if seconds < 0 { ini - Duration::from_secs(seconds.unsigned_abs()) } else { ini + Duration::from_secs(seconds as u64) };
        OpenOptions::new().write(true).open(self.fbx("logs/simulation.status")).unwrap().set_modified(time).unwrap();
    }
    fn problem(&self, id: &str) -> Option<String> {
        self.loader().show_parts(SIM).unwrap().unwrap().1.into_iter().find(|s| s.part.id == id).unwrap().problem
    }
    fn state(&self) -> serde_json::Value {
        serde_json::from_str(&fs::read_to_string(self.0.join("home/state.json")).unwrap()).unwrap()
    }
    fn put_state(&self, state: &serde_json::Value) { fs::write(self.0.join("home/state.json"), state.to_string()).unwrap(); }
    /// No half-written files anywhere.
    fn tidy(&self) {
        for folder in ["fbx/game", "home", "home/originals/native", "home/saves"] {
            for entry in fs::read_dir(self.0.join(folder)).into_iter().flatten().flatten() {
                assert!(!entry.file_name().to_string_lossy().ends_with(".ps5mod-new"), "{:?}", entry.path());
            }
        }
    }
    fn saves(&self) -> Vec<String> {
        let mut out: Vec<String> = fs::read_dir(self.0.join("home/saves")).into_iter().flatten()
            .map(|e| e.unwrap().file_name().into_string().unwrap()).collect();
        out.sort();
        out
    }
}

fn names(names: &[&str]) -> Vec<String> { names.iter().map(|n| n.to_string()).collect() }

#[test]
fn parts_round_trip() {
    let r = Rig::sim("parts");
    let before = r.snap();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Off));
    assert!(r.loader().files(SIM).unwrap().is_empty() && r.loader().code(SIM).unwrap().is_empty());
    assert_eq!(r.loader().install("simulation++"), Ok(1));
    assert_eq!(r.loader().mode(SIM), Ok(Mode::On));
    assert_eq!(fs::read(r.fbx("version.dll")).unwrap(), b"library 1.0");
    assert_eq!(r.wishes(), "a=1\nb=1\nc=1\nd=1\n");
    assert_eq!(r.loader().install(SIM), Ok(0));
    r.status("version\t1.0\n", 5);
    assert_eq!(r.loader().uninstall(SIM), Ok(1));
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Off));
    assert!(!r.fbx("version.dll").exists() && !r.fbx("logs/simulation.status").exists());
    assert_eq!(r.wishes(), "a=0\nb=0\nc=0\nd=0\n");
    assert_eq!(r.loader().uninstall(SIM), Ok(0));
    assert_eq!(r.snap(), before);
    r.tidy();
}

#[test]
fn parts_and_their_needs() {
    let r = Rig::sim("parts-needs");
    assert_eq!(r.set(&[("a", false)]), Ok((vec![], names(&["B", "C"]))));
    assert!(!r.fbx("simulation.ini").exists(), "the mod is off: nobody to tell");
    r.loader().install(SIM).unwrap(); // the choice from before counts
    assert_eq!(r.wishes(), "a=0\nb=0\nc=0\nd=1\n");
    assert_eq!(r.set(&[("c", true)]), Ok((names(&["A", "B"]), vec![])));
    assert_eq!(r.wishes(), "a=1\nb=1\nc=1\nd=1\n");
    assert_eq!(r.set(&[("b", false), ("c", false)]), Ok((vec![], vec![])), "named in the question: not told again");
    assert_eq!(r.set(&[("a", true), ("b", true), ("c", true)]), Ok((vec![], vec![])));
    assert!(r.set(&[("a", false), ("c", true)]).unwrap_err().contains("at once"));
    assert!(r.set(&[("later", true)]).unwrap_err().contains("LATER is not ready"));
    assert!(r.set(&[("x", true)]).unwrap_err().contains("no part called"));
    assert!(r.loader().set_parts("one", &BTreeMap::new()).unwrap_err().contains("no parts"));
    assert_eq!(r.parts_on(), "a b c d");
    r.set(&[("b", false)]).unwrap();
    r.loader().uninstall(SIM).unwrap();
    assert_eq!(r.parts_on(), "a d", "kept while the mod is off");
    r.loader().install(SIM).unwrap();
    assert_eq!(r.wishes(), "a=1\nb=0\nc=0\nd=1\n");
}

#[test]
fn parts_while_the_game_runs() {
    let r = Rig::sim("parts-run");
    r.loader().install(SIM).unwrap();
    let game = OpenOptions::new().read(true).share_mode(1).open(r.exe()).unwrap();
    r.set(&[("d", false)]).unwrap();
    assert_eq!(r.wishes(), "a=1\nb=1\nc=1\nd=0\n");
    r.stops("The game is running", |l| l.uninstall(SIM));
    assert!(r.fbx("version.dll").exists());
    drop(game);
    r.loader().uninstall(SIM).unwrap();
    let game = OpenOptions::new().read(true).share_mode(1).open(r.exe()).unwrap();
    r.stops("The game is running", |l| l.install(SIM));
    drop(game);
    fs::remove_file(r.exe()).unwrap();
    r.stops("not built the game yet", |l| l.install(SIM));
}

#[test]
fn parts_that_cannot_be_written() {
    let r = Rig::sim("parts-ini");
    r.loader().install(SIM).unwrap();
    let held = OpenOptions::new().read(true).share_mode(1).open(r.fbx("simulation.ini")).unwrap();
    assert!(r.set(&[("d", false)]).unwrap_err().contains("Nothing was changed"));
    assert_eq!(r.parts_on(), "a b c d");
    r.stops("Nothing was changed", |l| l.uninstall(SIM));
    drop(held);
    assert_eq!(r.loader().mode(SIM), Ok(Mode::On));
    assert_eq!(r.wishes(), "a=1\nb=1\nc=1\nd=1\n");
}

#[test]
fn parts_wrong_folders() {
    let r = Rig::sim("parts-wrong");
    let broken = |change: &dyn Fn(&mut serde_json::Value), says: &str| {
        let mut json = sim_json();
        change(&mut json);
        r.sim_with(&json);
        r.stops(says, |l| l.install(SIM));
        assert!(!r.fbx("version.dll").exists());
    };
    broken(&|j| j["parts"][1]["id"] = "a".into(), "two parts have the id a");
    for id in ["pitch-speed", "", "A", "version"] {
        broken(&|j| j["parts"][3]["id"] = id.into(), "the part id");
    }
    broken(&|j| j["parts"][0]["needs"] = serde_json::json!(["x"]), "needs x, which does not exist");
    broken(&|j| j["parts"][0]["needs"] = serde_json::json!(["later"]), "which is not ready");
    broken(&|j| j["parts"][0]["needs"] = serde_json::json!(["c"]), "circle");
    broken(&|j| j["parts"][0]["needs"] = serde_json::json!(["a"]), "circle");
    broken(&|j| j["parts"][0]["group"] = "x".into(), "the group x");
    broken(&|j| j["replaces"]["one"] = serde_json::json!(["x"]), "replaces names x");
    broken(&|j| j["parts"] = serde_json::json!([]), "names no parts");
    broken(&|j| j["version"] = "1/0".into(), "the version");
    broken(&|j| drop(j["parts"][0].as_object_mut().unwrap().remove("ready")), "is not right");
    r.sim_with(&sim_json());
    let folder = r.0.join("home/mods").join(SIM);
    for other in ["files", "code.json", "data.json"] {
        fs::create_dir(folder.join(other)).unwrap();
        r.stops("both parts and", |l| l.install(SIM));
        fs::remove_dir(folder.join(other)).unwrap();
    }
    for other in ["native/x.dll", "native/sub/version.dll"] {
        fs::create_dir_all(folder.join(other).parent().unwrap()).unwrap();
        fs::write(folder.join(other), "x").unwrap();
        r.stops("may not be there", |l| l.install(SIM));
        fs::remove_file(folder.join(other)).unwrap();
    }
    fs::remove_file(folder.join("native/version.dll")).unwrap();
    r.stops("has no native", |l| l.install(SIM));
    // a mod that breaks while it is on can still be switched off
    r.sim_with(&sim_json());
    r.loader().install(SIM).unwrap();
    fs::write(folder.join("mod.json"), "{").unwrap();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::On));
    assert_eq!(r.loader().before_play(), Ok(()));
    assert_eq!(r.loader().uninstall(SIM), Ok(1));
    assert_eq!(r.wishes(), "a=0\nb=0\nc=0\nd=0\n");
}

#[test]
fn parts_take_over_from_older_mods() {
    // none on, the first on, the second on, both on
    for (one, c3, want) in [(false, false, "a b c d"), (true, false, "a b"), (false, true, "d"), (true, true, "a b d")] {
        let r = Rig::sim(&format!("parts-move-{one}-{c3}"));
        let before = r.snap();
        if one { r.loader().install("one").unwrap(); }
        if c3 { r.loader().install("c3").unwrap(); }
        assert_eq!(r.parts_on(), want, "shown before the switch");
        r.loader().install(SIM).unwrap();
        assert_eq!(r.parts_on(), want);
        assert_eq!((r.loader().mode("one"), r.loader().mode("c3")), (Ok(Mode::Off), Ok(Mode::Off)));
        assert_eq!(r.snap(), before);
        assert_eq!(fs::read(r.exe()).unwrap(), program());
        r.stops("Simulation++ already does what one does", |l| l.install("one"));
        r.program_stays("Turn off Simulation++ first", |l| l.install("C3"));
        r.loader().install("c1").unwrap(); // not one of them
        // later the choice stays, and the older mod only goes
        r.loader().uninstall(SIM).unwrap();
        r.loader().install("c3").unwrap();
        r.loader().install(SIM).unwrap();
        assert_eq!((r.parts_on().as_str(), r.loader().mode("c3")), (want, Ok(Mode::Off)));
    }
}

#[test]
fn parts_beside_another_library() {
    let r = Rig::sim("parts-dll");
    fs::write(r.fbx("version.dll"), "alien").unwrap();
    r.loader().install("c3").unwrap();
    r.stops("not from this manager", |l| l.install(SIM));
    assert_eq!(fs::read(r.fbx("version.dll")).unwrap(), b"alien");
    assert_eq!(r.loader().mode("c3"), Ok(Mode::On));
    r.loader().uninstall("c3").unwrap();
    // an earlier one of ours comes back with "off", unless its safety copy is lost
    fs::write(r.fbx("version.dll"), "earlier ours").unwrap();
    assert_eq!(r.loader().install(SIM), Ok(1));
    assert_eq!(fs::read(r.0.join("home/originals/native/version.dll")).unwrap(), b"earlier ours");
    assert_eq!(r.loader().uninstall(SIM), Ok(1));
    assert_eq!(fs::read(r.fbx("version.dll")).unwrap(), b"earlier ours");
    r.loader().install(SIM).unwrap();
    fs::write(r.0.join("home/originals/native/version.dll"), "damaged").unwrap();
    assert_eq!(r.loader().uninstall(SIM), Ok(1));
    assert!(!r.fbx("version.dll").exists());
    // exchanged while the mod is on
    r.loader().install(SIM).unwrap();
    fs::write(r.fbx("version.dll"), "alien!").unwrap();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Foreign));
    r.stops("something else", |l| l.uninstall(SIM));
    r.stops("not from this manager", |l| l.install(SIM));
    fs::remove_file(r.fbx("version.dll")).unwrap();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Off));
    assert_eq!(r.loader().install(SIM), Ok(1));
    // a second mod of this kind
    fs::create_dir_all(r.0.join("home/mods/other/native")).unwrap();
    fs::copy(r.0.join("home/mods").join(SIM).join("mod.json"), r.0.join("home/mods/other/mod.json")).unwrap();
    fs::write(r.0.join("home/mods/other/native/version.dll"), "other").unwrap();
    r.stops("Turn off Simulation++ first", |l| l.install("other"));
}

#[test]
fn parts_failed_halfway() {
    let r = Rig::sim("parts-fail");
    r.loader().install("one").unwrap();
    r.loader().install("c3").unwrap();
    fs::write(r.fbx("version.dll"), "earlier ours").unwrap();
    let (files, exe) = (r.snap(), fs::read(r.exe()).unwrap());
    let same = |what: &str| {
        assert_eq!((r.snap(), fs::read(r.exe()).unwrap()), (files.clone(), exe.clone()), "{what}");
        assert_eq!(fs::read(r.fbx("version.dll")).unwrap(), b"earlier ours", "{what}");
        assert_eq!((r.loader().mode("one"), r.loader().mode("c3"), r.loader().mode(SIM)), (Ok(Mode::On), Ok(Mode::On), Ok(Mode::Off)));
        assert!(r.state().get("parts").is_none(), "{what}: the first choice is still open");
        r.tidy();
    };
    // the library cannot be replaced, after the older mods went
    let held = OpenOptions::new().read(true).share_mode(1).open(r.fbx("version.dll")).unwrap();
    let error = r.loader().install(SIM).unwrap_err();
    assert!(error.contains("Everything is as it was before"), "{error}");
    drop(held);
    same("library");
    // the wishes cannot be written
    fs::remove_file(r.fbx("simulation.ini")).unwrap();
    fs::create_dir(r.fbx("simulation.ini")).unwrap();
    let error = r.loader().install(SIM).unwrap_err();
    assert!(error.contains("Everything is as it was before"), "{error}");
    fs::remove_dir(r.fbx("simulation.ini")).unwrap();
    same("wishes");
    // the second older mod cannot be taken out
    let held = OpenOptions::new().read(true).share_mode(1).open(r.file("Y")).unwrap();
    assert!(r.loader().install(SIM).is_err());
    drop(held);
    r.loader().install("one").unwrap();
    same("older mod");
    // no room for the new library
    fs::create_dir(r.fbx("version.dll.ps5mod-new")).unwrap();
    assert!(r.loader().install(SIM).unwrap_err().contains("Nothing was changed"));
    fs::remove_dir(r.fbx("version.dll.ps5mod-new")).unwrap();
    same("room");
    r.loader().install(SIM).unwrap();
    assert_eq!(r.parts_on(), "a b d");
}

#[test]
fn parts_power_cut() {
    let r = Rig::sim("parts-power");
    fs::write(r.fbx("version.dll"), "earlier ours").unwrap();
    r.loader().install(SIM).unwrap();
    let mut noted = r.state();
    noted.as_object_mut().unwrap().remove("stamps");
    // noted, but the library not swapped in yet; the new one lies half written beside it
    r.put_state(&noted);
    fs::write(r.fbx("version.dll"), "earlier ours").unwrap();
    fs::write(r.fbx("version.dll.ps5mod-new"), "libr").unwrap();
    fs::remove_file(r.fbx("simulation.ini")).unwrap();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Off));
    r.loader().before_play().unwrap();
    assert_eq!(r.wishes(), "a=0\nb=0\nc=0\nd=0\n");
    assert_eq!(r.loader().install(SIM), Ok(1));
    assert_eq!(r.wishes(), "a=1\nb=1\nc=1\nd=1\n");
    r.tidy();
    // the same, but off
    r.put_state(&noted);
    fs::write(r.fbx("version.dll"), "earlier ours").unwrap();
    fs::write(r.fbx("version.dll.ps5mod-new"), "libr").unwrap();
    assert_eq!(r.loader().uninstall(SIM), Ok(0));
    assert_eq!(fs::read(r.fbx("version.dll")).unwrap(), b"earlier ours");
    r.tidy();
    // swapped in, but nothing noted after that
    fs::write(r.fbx("version.dll"), "library 1.0").unwrap();
    r.put_state(&noted);
    assert_eq!(r.loader().mode(SIM), Ok(Mode::On));
    r.loader().before_play().unwrap();
    assert!(r.state()["stamps"].is_object(), "quick again");
    // taken out, but the note is still there
    fs::remove_file(r.fbx("version.dll")).unwrap();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Off));
    assert_eq!(r.loader().uninstall(SIM), Ok(0));
    // the note got lost altogether: our own library is still not taken for somebody else's
    fs::write(r.fbx("version.dll"), "library 1.0").unwrap();
    fs::remove_file(r.0.join("home/state.json")).unwrap();
    assert_eq!(r.loader().install(SIM), Ok(0));
    assert_eq!(r.loader().uninstall(SIM), Ok(1));
    // cut after the choice was noted and the older mod went
    fs::remove_file(r.0.join("home/state.json")).unwrap();
    r.loader().install("one").unwrap();
    r.loader().install(SIM).unwrap();
    let mut state = r.state();
    for key in ["libraries", "stamps"] { state.as_object_mut().unwrap().remove(key); }
    r.put_state(&state);
    fs::remove_file(r.fbx("version.dll")).unwrap();
    r.loader().install(SIM).unwrap();
    assert_eq!(r.parts_on(), "a b");
}

#[test]
fn parts_looking_is_quick() {
    let r = Rig::sim("parts-quick");
    r.loader().install(SIM).unwrap();
    let held = OpenOptions::new().read(true).share_mode(0).open(r.fbx("version.dll")).unwrap(); // reading it would fail
    assert_eq!(r.loader().mode(SIM), Ok(Mode::On));
    assert_eq!(r.parts_on(), "a b c d");
    drop(held);
}

#[test]
fn parts_in_a_newer_version() {
    let r = Rig::sim("parts-newer");
    r.set(&[("b", false)]).unwrap();
    r.loader().install(SIM).unwrap();
    let mut json = sim_json();
    json["version"] = "1.1".into();
    json["parts"][4]["ready"] = true.into();
    let parts = json["parts"].as_array_mut().unwrap();
    parts.push(serde_json::json!({"id": "new_1", "group": "h", "name": "N", "about": "", "needs": ["b"], "ready": true}));
    r.sim_with(&json);
    r.stops("older form", |l| l.install(SIM));
    r.loader().uninstall(SIM).unwrap();
    r.loader().install(SIM).unwrap();
    assert_eq!(r.parts_on(), "a d later", "new parts start on, except where the player switched off what they need");
}

#[test]
fn parts_answers() {
    let r = Rig::sim("parts-status");
    r.loader().install(SIM).unwrap();
    let text = "\u{feff}version\t1.0\r\na\ton\t\r\nb\toff\tOther bytes at one place.\r\nc\toff\t\r\nlater\toff\tx\r\njunk\r\n";
    let why = Some("Other bytes at one place.".to_string());
    r.status(text, 5);
    assert_eq!((r.problem("a"), r.problem("b"), r.problem("c"), r.problem("later")), (None, why.clone(), None, None));
    r.status(text, -5);
    assert_eq!(r.problem("b"), None, "older than the wishes");
    r.status(text, 0);
    assert_eq!(r.problem("b"), None);
    r.status(&text.replace("1.0", "0.9"), 5);
    assert_eq!(r.problem("b"), None, "another version");
    r.status(&text.replace("version", "x"), 5);
    assert_eq!(r.problem("b"), None);
    r.status(text, 5);
    r.set(&[("b", false)]).unwrap();
    assert_eq!(r.problem("b"), None, "switched off");
    r.set(&[("b", true)]).unwrap();
    r.status(text, 5);
    assert_eq!(r.problem("b"), why);
    r.loader().uninstall(SIM).unwrap();
    assert_eq!(r.problem("b"), None);
}

#[test]
fn parts_no_report() {
    let r = Rig::sim("parts-silent");
    let look = |start| r.loader().look_for_report(start).unwrap();
    let said = || r.loader().parts_problem(SIM);
    let now = SystemTime::now();
    look(now);
    assert_eq!(said(), None, "the mod is off");
    r.loader().install(SIM).unwrap();
    look(now);
    assert!(said().unwrap().starts_with("Real Baseball Overhaul did not run in the last game. A FastballX update may"));
    let ini = r.fbx("simulation.ini").metadata().unwrap().modified().unwrap();
    r.status("version\t1.0\n", 0);
    assert_eq!(said(), None, "a report ends it, whoever started the game");
    look(ini + Duration::from_secs(3)); // within the slack
    assert_eq!(said(), None);
    look(ini + Duration::from_secs(100));
    assert!(said().is_some());
    r.status("version\t1.0\n", 101);
    look(ini + Duration::from_secs(100));
    assert!(r.state().get("silent").is_none());
    look(ini + Duration::from_secs(500));
    assert!(said().is_some());
    r.loader().uninstall(SIM).unwrap();
    r.loader().install(SIM).unwrap();
    assert_eq!(said(), None, "switched off in between");
}

#[test]
fn saves_before_play() {
    let r = Rig::sim("saves");
    let save = r.fbx("_sd/savedata/CARR1/SAVE");
    r.loader().install(SIM).unwrap();
    r.loader().before_play().unwrap();
    assert_eq!((r.saves(), r.loader().parts_note(SIM)), (vec![], None), "no saves yet");
    fs::create_dir_all(r.fbx("_sd/savedata/empty")).unwrap();
    r.loader().before_play().unwrap();
    assert_eq!(r.loader().backup_saves(), Ok(None));
    fs::create_dir_all(save.parent().unwrap()).unwrap();
    fs::write(&save, "career").unwrap();
    // a save that cannot be read: PLAY stops and nothing is left
    let held = OpenOptions::new().read(true).share_mode(0).open(&save).unwrap();
    let error = r.loader().play().err().unwrap();
    assert!(error.starts_with("Your saves could not be backed up, so the game was not started."), "{error}");
    assert_eq!((r.saves(), r.loader().parts_note(SIM)), (vec![], None));
    drop(held);
    // what a power cut left goes; PLAY itself then fails, as there is no FastballX here
    fs::create_dir_all(r.0.join("home/saves/unfinished.ps5mod-new/x")).unwrap();
    assert!(r.loader().play().err().unwrap().contains("Could not start"));
    let made = r.saves();
    assert_eq!(made.len(), 2, "{made:?}");
    assert!(made[0].ends_with(" before Simulation++ 1.0") && made[0].len() == "2026-12-28-0312 before Simulation++ 1.0".len(), "{made:?}");
    assert_eq!(fs::read(r.0.join("home/saves").join(&made[0]).join("savedata/CARR1/SAVE")).unwrap(), b"career");
    assert!(r.0.join("home/saves").join(&made[0]).join("savedata/empty").is_dir());
    assert_eq!(fs::read_to_string(r.0.join("home/saves/README.txt")).unwrap().lines().count(), 3);
    assert_eq!(r.loader().parts_note("one"), None);
    assert_eq!(r.loader().parts_note(SIM).as_deref(), Some("Your saves were backed up."));
    assert_eq!(r.loader().parts_note(SIM), None);
    r.loader().before_play().unwrap();
    assert_eq!(r.saves(), made, "once for a version");
    // a new version: once more
    r.loader().uninstall(SIM).unwrap();
    r.loader().before_play().unwrap();
    let mut json = sim_json();
    json["version"] = "1.1".into();
    r.sim_with(&json);
    r.loader().install(SIM).unwrap();
    r.loader().before_play().unwrap();
    assert!(r.saves().iter().any(|name| name.ends_with("before Simulation++ 1.1")));
}

#[test]
fn saves_newest_five() {
    let r = Rig::new("saves-five");
    fs::create_dir_all(r.fbx("_sd")).unwrap();
    for mine in ["2020-01-01-0000 mine", "a"] { fs::create_dir_all(r.0.join("home/saves").join(mine)).unwrap(); }
    fs::write(r.0.join("home/saves/README.txt"), "my own").unwrap();
    let mut made = Vec::new();
    for n in 0..7 {
        fs::write(r.fbx("_sd/SAVE"), n.to_string()).unwrap();
        made.push(r.loader().backup_saves().unwrap().unwrap());
    }
    // a name can come back within the same minute, so the contents tell which are left
    let left: std::collections::BTreeSet<String> = made.iter().filter_map(|folder| fs::read_to_string(folder.join("SAVE")).ok()).collect();
    assert_eq!(left.into_iter().collect::<String>(), "0123456", "those made by hand all stay");
    assert_eq!(r.saves().len(), 7 + 3);
    assert_eq!(fs::read(r.0.join("home/saves/README.txt")).unwrap(), b"my own");
    let game = OpenOptions::new().read(true).share_mode(1).open(r.exe()).unwrap();
    assert!(r.loader().backup_saves().unwrap_err().contains("running"));
    drop(game);
}

// ---- a part with files for the game folder

impl Rig {
    fn sim_files(name: &str) -> Self {
        let r = Rig::sim(name);
        let mut json = sim_json();
        json["parts"][3]["files"] = serde_json::json!(["a/x.bin", "A/Y.BIN"]);
        json["replaces"] = serde_json::json!({});
        r.sim_with(&json);
        let folder = r.0.join("home/mods").join(SIM).join("game/A");
        fs::create_dir_all(&folder).unwrap();
        fs::write(folder.join("X.BIN"), "a longer X").unwrap();
        fs::write(folder.join("Y.BIN"), "y").unwrap();
        fs::create_dir_all(r.fbx("app0")).unwrap();
        fs::write(r.fbx("app0/FILELIST_PS5.BIN"), r.list_text()).unwrap();
        r
    }
    /// As FastballX writes it: path, size, and a line end before the next path. The last one ends like another.
    fn list_text(&self) -> String {
        let rows = [("4", 77), ("A/X.BIN", 5), ("\rA/Y.BIN", 5), ("\rA/Z.BIN", 5), ("\rBA/X.BIN", 9)];
        rows.iter().map(|(path, size)| format!("{path}\0{size}\0")).collect()
    }
    fn list(&self) -> String { fs::read_to_string(self.fbx("app0/FILELIST_PS5.BIN")).unwrap() }
    fn list_on(&self) -> String {
        self.list_text().replacen("A/X.BIN\u{0}5\0", "A/X.BIN\u{0}10\0", 1).replacen("A/Y.BIN\u{0}5\0", "A/Y.BIN\u{0}1\0", 1)
    }
}

#[test]
fn part_files_follow_their_switch() {
    let r = Rig::sim_files("pf-round");
    let before = r.snap();
    assert_eq!(r.loader().install(SIM), Ok(3));
    assert_eq!((r.read("X"), r.read("Y"), r.read("Z")), ("a longer X".into(), "y".into(), "origZ".into()));
    assert_eq!((r.list(), r.loader().mode(SIM)), (r.list_on(), Ok(Mode::On)));
    assert_eq!(fs::read_to_string(r.0.join("home/originals/native/FILELIST_PS5.BIN")).unwrap(), r.list_text());
    assert_eq!(r.loader().install(SIM), Ok(0));
    let game = OpenOptions::new().read(true).share_mode(1).open(r.exe()).unwrap();
    r.set(&[("b", false)]).unwrap(); // a part without files may change while the game runs
    r.stops("The game is running", |l| l.set_parts(SIM, &[("d".to_string(), false)].into()).map(|_| 0));
    drop(game);
    assert_eq!(r.parts_on(), "a d");
    r.set(&[("d", false)]).unwrap();
    assert_eq!((r.snap(), r.list(), r.loader().mode(SIM)), (before.clone(), r.list_text(), Ok(Mode::On)));
    assert_eq!(r.wishes(), "a=1\nb=0\nc=0\nd=0\n");
    r.set(&[("d", true)]).unwrap();
    assert_eq!((r.list(), r.loader().mode(SIM)), (r.list_on(), Ok(Mode::On)));
    let held: Vec<_> = ["X", "Y"].iter().map(|n| OpenOptions::new().read(true).write(true).share_mode(0).open(r.file(n)).unwrap()).collect();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::On), "looking reads no whole files");
    drop(held);
    assert_eq!(r.loader().uninstall(SIM), Ok(3));
    assert_eq!((r.snap(), r.list()), (before.clone(), r.list_text()));
    r.set(&[("d", false)]).unwrap();
    assert_eq!(r.loader().install(SIM), Ok(1));
    assert_eq!(r.snap(), before);
    r.tidy();
}

#[test]
fn part_files_after_a_new_list() {
    let r = Rig::sim_files("pf-repair");
    let before = r.snap();
    let repair = || fs::write(r.fbx("app0/FILELIST_PS5.BIN"), r.list_text()).unwrap();
    r.loader().install(SIM).unwrap();
    repair();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Partly));
    assert_eq!((r.loader().before_play(), r.list()), (Ok(()), r.list_on()), "PLAY mends it by itself");
    repair();
    r.set(&[("d", true)]).unwrap();
    assert_eq!((r.list(), r.loader().mode(SIM), r.loader().before_play()), (r.list_on(), Ok(Mode::On), Ok(())));
    repair();
    assert_eq!(r.loader().install(SIM), Ok(0));
    assert_eq!((r.list(), r.loader().mode(SIM)), (r.list_on(), Ok(Mode::On)));
    repair();
    assert_eq!(r.loader().uninstall(SIM), Ok(3));
    assert_eq!((r.list(), r.snap()), (r.list_text(), before));
}

#[test]
fn part_files_refusals() {
    let r = Rig::sim_files("pf-no");
    let list = r.fbx("app0/FILELIST_PS5.BIN");
    let nothing = |r: &Rig| {
        assert!(!r.fbx("version.dll").exists());
        assert_eq!(r.loader().mode(SIM), Ok(Mode::Off));
        r.tidy();
    };
    for wrong in [r.list_text() + "A/X.BIN\u{0}5\0", r.list_text().replacen("A/X.BIN\u{0}5", "A/X.BIN\u{0}6", 1), r.list_text().replacen("A/X", "A/Q", 1)] {
        fs::write(&list, &wrong).unwrap();
        r.stops("list of the game's files", |l| l.install(SIM));
        assert_eq!(r.list(), wrong);
        nothing(&r);
    }
    fs::write(&list, r.list_text()).unwrap();
    r.loader().install("two").unwrap();
    r.stops("both change A/Y.BIN. Turn off two", |l| l.install(SIM));
    nothing(&r);
    r.loader().uninstall("two").unwrap();
    r.data("pics", &[("X", 0, "O")]);
    r.loader().install("pics").unwrap();
    r.stops("Turn off pics", |l| l.install(SIM));
    r.loader().uninstall("pics").unwrap();
    let folder = r.0.join("home/mods").join(SIM).join("game");
    fs::write(r.file("Y"), "y").unwrap(); // put there by hand: this is not the original
    r.stops("something else", |l| l.install(SIM)); // the original is known here from mod two
    nothing(&r);
    let fresh = Rig::sim_files("pf-no2");
    fs::write(fresh.file("Y"), "y").unwrap();
    fresh.stops("original is not known", |l| l.install(SIM));
    nothing(&fresh);
    fs::write(r.file("Y"), "origY").unwrap();
    fs::write(folder.join("stray"), "x").unwrap();
    r.stops("belongs to no part", |l| l.install(SIM));
    fs::remove_file(folder.join("stray")).unwrap();
    r.loader().install(SIM).unwrap();
    r.stops("both change A/X.BIN. Turn off Simulation++", |l| l.install("one"));
    r.stops("Turn off Simulation++", |l| l.install("pics"));
    fs::write(r.file("X"), "alien").unwrap();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Foreign));
    r.stops("something else", |l| l.uninstall(SIM));
    assert_eq!((r.wishes().as_str(), r.fbx("version.dll").exists()), ("a=1\nb=1\nc=1\nd=1\n", true));
    fs::write(r.file("X"), "origX").unwrap();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Partly));
    r.loader().uninstall(SIM).unwrap();
    fs::remove_file(folder.join("A/X.BIN")).unwrap();
    r.stops("has no game", |l| l.install(SIM));
    let mut json = sim_json();
    for bad in ["../X.BIN", "C:/X", "EBOOT.BIN", "", "a\\b"] {
        json["parts"][3]["files"] = serde_json::json!([bad]);
        r.sim_with(&json);
        r.stops("the file name", |l| l.install(SIM));
    }
}

#[test]
fn part_files_failed_halfway() {
    let r = Rig::sim_files("pf-fail");
    let before = r.snap();
    let hold = |path: PathBuf| OpenOptions::new().read(true).share_mode(1).open(path).unwrap();
    for (path, set) in [(r.file("Y"), false), (r.fbx("app0/FILELIST_PS5.BIN"), false), (r.file("Y"), true), (r.fbx("app0/FILELIST_PS5.BIN"), true)] {
        if set {
            r.set(&[("d", false)]).unwrap();
            r.loader().install(SIM).unwrap();
        }
        let held = hold(path);
        let error = if set { r.set(&[("d", true)]).unwrap_err() } else { r.loader().install(SIM).unwrap_err() };
        assert!(error.contains("Everything is as it was before"), "{error}");
        drop(held);
        assert_eq!((r.snap(), r.list()), (before.clone(), r.list_text()));
        assert_eq!(r.loader().mode(SIM), Ok(if set { Mode::On } else { Mode::Off }));
        r.tidy();
        r.loader().uninstall(SIM).unwrap();
    }
}

#[test]
fn part_files_power_cut() {
    let r = Rig::sim_files("pf-power");
    let before = r.snap();
    r.loader().install(SIM).unwrap();
    let mut noted = r.state();
    noted.as_object_mut().unwrap().remove("stamps");
    noted["moving"] = SIM.into();
    // switching off: both files are back, the list still has the sizes of ours
    r.loader().uninstall(SIM).unwrap();
    r.put_state(&noted);
    fs::write(r.fbx("app0/FILELIST_PS5.BIN"), r.list_on()).unwrap();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Partly));
    assert_eq!(r.loader().uninstall(SIM), Ok(0));
    assert_eq!((r.snap(), r.list(), r.loader().mode(SIM)), (before.clone(), r.list_text(), Ok(Mode::Off)));
    r.loader().install(SIM).unwrap();
    for on in [true, false] {
        // one of the two files swapped in, the list and the library not yet
        r.loader().uninstall(SIM).unwrap();
        r.put_state(&noted);
        fs::write(r.file("X"), "a longer X").unwrap();
        OpenOptions::new().write(true).open(r.file("X")).unwrap().set_modified(before[&r.file("X")].1).unwrap();
        assert_eq!(r.loader().mode(SIM), Ok(Mode::Partly));
        assert!(r.loader().before_play().is_err());
        if on {
            assert_eq!(r.loader().install(SIM), Ok(2));
            assert_eq!((r.list(), r.loader().mode(SIM)), (r.list_on(), Ok(Mode::On)));
        } else {
            assert_eq!(r.loader().uninstall(SIM), Ok(1));
            assert_eq!((r.snap(), r.list(), r.loader().mode(SIM)), (before.clone(), r.list_text(), Ok(Mode::Off)));
        }
    }
}

#[test]
fn an_older_mod_stays_while_its_parts_are_not_ready() {
    let r = Rig::sim("parts-not-ready");
    let mut json = sim_json();
    json["replaces"]["one"] = serde_json::json!(["later"]);
    r.sim_with(&json);
    r.loader().install("one").unwrap();
    r.loader().install(SIM).unwrap();
    assert_eq!((r.loader().mode("one"), r.loader().mode(SIM)), (Ok(Mode::On), Ok(Mode::On)));
    r.loader().uninstall("one").unwrap();
    r.loader().install("one").unwrap(); // and it can still be switched
}

#[test]
fn a_later_part_may_need_another_later_one() {
    let r = Rig::sim("parts-both-later");
    let mut json = sim_json();
    json["parts"].as_array_mut().unwrap().push(serde_json::json!({"id": "later2", "group": "h", "name": "L", "about": "", "needs": ["later"], "ready": false}));
    r.sim_with(&json);
    r.loader().install(SIM).unwrap();
    assert_eq!(r.parts_on(), "a b c d");
}

// ---- files of the library's own

impl Rig {
    /// A mod whose library has two files of its own.
    fn sim_own(name: &str) -> Self {
        let r = Rig::sim(name);
        r.put_own(&[("SLIDE.XBN", "slides"), ("b-2.bin", "b")]);
        r
    }
    fn own_source(&self) -> PathBuf { self.0.join("home/mods").join(SIM).join("native/simpp") }
    fn put_own(&self, files: &[(&str, &str)]) {
        let _ = fs::remove_dir_all(self.own_source());
        fs::create_dir_all(self.own_source()).unwrap();
        for (file, text) in files { fs::write(self.own_source().join(file), text).unwrap(); }
    }
    /// What lies in the library's folder; None: there is no such folder.
    fn own(&self) -> Option<String> {
        let mut out: Vec<String> = fs::read_dir(self.fbx("simpp")).ok()?.map(|e| e.unwrap().path())
            .map(|p| format!("{}={}", p.file_name().unwrap().to_string_lossy(), fs::read_to_string(&p).unwrap_or_default())).collect();
        out.sort();
        Some(out.join(" "))
    }
    fn version(&self, version: &str) {
        let mut json = sim_json();
        json["version"] = version.into();
        self.sim_with(&json);
    }
}

fn own_on() -> Option<String> { Some("SLIDE.XBN=slides b-2.bin=b".into()) }

#[test]
fn own_files_round_trip() {
    let r = Rig::sim_own("own-round");
    assert_eq!(r.loader().install(SIM), Ok(3));
    assert_eq!((r.own(), r.loader().mode(SIM), r.loader().before_play()), (own_on(), Ok(Mode::On), Ok(())));
    assert_eq!(r.state()["libraries"][SIM]["own"], serde_json::json!({"SLIDE.XBN": md5(b"slides"), "b-2.bin": md5(b"b")}));
    assert_eq!(r.loader().install(SIM), Ok(0));
    let game = OpenOptions::new().read(true).share_mode(1).open(r.exe()).unwrap();
    r.stops("The game is running", |l| l.uninstall(SIM));
    drop(game);
    assert_eq!(r.own(), own_on());
    let held = OpenOptions::new().read(true).share_mode(0).open(r.fbx("simpp/SLIDE.XBN")).unwrap();
    assert_eq!((r.loader().mode(SIM), r.loader().before_play()), (Ok(Mode::On), Ok(())), "looking reads no whole files");
    drop(held);
    assert_eq!(r.loader().uninstall(SIM), Ok(3));
    assert_eq!((r.own(), r.loader().mode(SIM)), (None, Ok(Mode::Off)));
    assert!(r.state().get("stamps").is_none());
    // what somebody else put there stays, and so does the folder; the library's own diary goes
    fs::create_dir_all(r.fbx("simpp")).unwrap();
    fs::write(r.fbx("simpp/status.txt"), "s").unwrap();
    r.loader().install(SIM).unwrap();
    r.loader().uninstall(SIM).unwrap();
    assert_eq!(r.own(), None);
    r.loader().install(SIM).unwrap();
    fs::write(r.fbx("simpp/notes.txt"), "s").unwrap();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::On));
    r.loader().uninstall(SIM).unwrap();
    assert_eq!(r.own().as_deref(), Some("notes.txt=s"));
    r.loader().install(SIM).unwrap();
    assert_eq!(r.own().as_deref(), Some("SLIDE.XBN=slides b-2.bin=b notes.txt=s"));
}

#[test]
fn own_files_and_part_files() {
    let r = Rig::sim_files("own-parts");
    r.put_own(&[("SLIDE.XBN", "slides")]);
    let before = r.snap();
    assert_eq!(r.loader().install(SIM), Ok(4));
    for on in [false, true] {
        r.set(&[("d", on)]).unwrap();
        assert_eq!((r.own().as_deref(), r.loader().mode(SIM)), (Some("SLIDE.XBN=slides"), Ok(Mode::On)));
    }
    assert_eq!(r.loader().uninstall(SIM), Ok(4));
    assert_eq!((r.own(), r.snap(), r.list()), (None, before, r.list_text()));
}

#[test]
fn own_files_names() {
    let r = Rig::sim("own-names");
    for bad in ["status.txt", "STATUS.TXT", "simulation.ini", "Simulation.status", "a b.bin", "\u{e4}.bin", ".hidden", "x.ps5mod-new", "sub/x.bin"] {
        r.put_own(&[]);
        let path = r.own_source().join(bad);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, "x").unwrap();
        r.stops("may not be there", |l| l.install(SIM));
        assert!(r.own().is_none() && !r.fbx("version.dll").exists(), "{bad}");
    }
}

#[test]
fn own_files_beside_somebody_elses() {
    let r = Rig::sim_own("own-foreign");
    r.loader().install("one").unwrap();
    let before = r.state();
    fs::create_dir(r.fbx("simpp")).unwrap();
    fs::write(r.fbx("simpp/b-2.bin"), "alien").unwrap();
    r.stops("There is a b-2.bin in the folder simpp beside the game that is not from this manager", |l| l.install(SIM));
    assert_eq!((r.own().as_deref(), r.state(), r.loader().mode(SIM)), (Some("b-2.bin=alien"), before, Ok(Mode::Off)));
    assert!(!r.fbx("version.dll").exists() && !r.fbx("simulation.ini").exists());
    fs::write(r.fbx("simpp/b-2.bin"), "b").unwrap(); // the same as ours: taken for ours
    assert_eq!(r.loader().install(SIM), Ok(2));
    assert_eq!((r.own(), r.loader().mode(SIM)), (own_on(), Ok(Mode::On)));
    r.loader().uninstall(SIM).unwrap();
    assert_eq!(r.own(), None);
}

#[test]
fn own_files_missing_or_changed() {
    let r = Rig::sim_own("own-partly");
    r.loader().install(SIM).unwrap();
    let slide = r.fbx("simpp/SLIDE.XBN");
    for change in [&|| fs::remove_file(&slide).unwrap() as (), &|| fs::write(&slide, "other").unwrap()] as [&dyn Fn(); 2] {
        change();
        assert_eq!(r.loader().mode(SIM), Ok(Mode::Partly));
        assert!(r.loader().before_play().unwrap_err().contains("are not complete"));
        assert_eq!(r.loader().install(SIM), Ok(1));
        assert_eq!((r.own(), r.loader().mode(SIM), r.loader().before_play()), (own_on(), Ok(Mode::On), Ok(())));
    }
    // the same contents with another time: PLAY looks closely once
    OpenOptions::new().write(true).open(&slide).unwrap().set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000_000)).unwrap();
    assert_eq!((r.loader().before_play(), r.loader().mode(SIM)), (Ok(()), Ok(Mode::On)));
    // a repair that fails leaves nothing half done, and can be done again
    fs::write(&slide, "other").unwrap();
    fs::create_dir(r.fbx("simpp/SLIDE.XBN.ps5mod-new")).unwrap();
    assert!(r.loader().install(SIM).unwrap_err().ends_with("Nothing was changed."));
    fs::remove_dir(r.fbx("simpp/SLIDE.XBN.ps5mod-new")).unwrap();
    let held = OpenOptions::new().read(true).share_mode(1).open(&slide).unwrap();
    assert!(r.loader().install(SIM).unwrap_err().contains("Could not replace"));
    drop(held);
    assert_eq!((r.own().as_deref(), r.loader().mode(SIM)), (Some("SLIDE.XBN=other b-2.bin=b"), Ok(Mode::Partly)));
    assert_eq!(r.loader().install(SIM), Ok(1));
    // off leaves what is not ours by its md5
    fs::write(&slide, "other").unwrap();
    assert_eq!(r.loader().uninstall(SIM), Ok(2));
    assert_eq!((r.own().as_deref(), r.loader().mode(SIM)), (Some("SLIDE.XBN=other"), Ok(Mode::Off)));
    r.stops("not from this manager", |l| l.install(SIM));
    // a library that is not ours stops no PLAY because of them
    fs::remove_file(&slide).unwrap();
    r.loader().install(SIM).unwrap();
    fs::remove_file(&slide).unwrap();
    fs::write(r.fbx("version.dll"), "alien").unwrap();
    assert_eq!((r.loader().mode(SIM), r.loader().before_play()), (Ok(Mode::Foreign), Ok(())));
    r.stops("something else", |l| l.uninstall(SIM));
    assert_eq!(r.own().as_deref(), Some("b-2.bin=b"));
}

#[test]
fn own_files_that_cannot_be_taken_out() {
    let r = Rig::sim_own("own-stuck");
    r.loader().install(SIM).unwrap();
    for share in [1, 0] {
        let held = OpenOptions::new().read(true).share_mode(share).open(r.fbx("simpp/b-2.bin")).unwrap();
        let error = r.loader().uninstall(SIM).unwrap_err();
        assert!(error.contains("Turn the mod off once more"), "{error}");
        assert_eq!(r.loader().mode(SIM), Ok(Mode::Partly));
        drop(held);
    }
    assert_eq!(r.loader().uninstall(SIM), Ok(1));
    assert_eq!((r.own(), r.loader().mode(SIM)), (None, Ok(Mode::Off)));
}

#[test]
fn own_files_in_a_newer_version() {
    let r = Rig::sim_own("own-newer");
    r.loader().install(SIM).unwrap();
    r.version("1.1");
    r.put_own(&[("SLIDE.XBN", "slides 2"), ("c.bin", "c")]);
    assert_eq!((r.loader().mode(SIM), r.loader().before_play()), (Ok(Mode::On), Ok(())), "the installed one is whole");
    r.stops("older form", |l| l.install(SIM));
    // also when its library is gone
    fs::remove_file(r.fbx("version.dll")).unwrap();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Partly));
    r.stops("older form", |l| l.install(SIM));
    assert_eq!(r.own(), own_on());
    assert_eq!(r.loader().uninstall(SIM), Ok(2));
    assert_eq!(r.loader().install(SIM), Ok(3));
    assert_eq!(r.own().as_deref(), Some("SLIDE.XBN=slides 2 c.bin=c"));
    // the same version with other contents
    r.put_own(&[("SLIDE.XBN", "slides 3"), ("c.bin", "c")]);
    r.stops("older form", |l| l.install(SIM));
    // and with one more: only that one is brought
    r.put_own(&[("SLIDE.XBN", "slides 2"), ("c.bin", "c"), ("d.bin", "d")]);
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Partly));
    assert_eq!(r.loader().install(SIM), Ok(1));
    assert_eq!(r.loader().mode(SIM), Ok(Mode::On));
    // a second mod of this kind waits until they are gone
    fs::remove_file(r.fbx("version.dll")).unwrap();
    fs::create_dir_all(r.0.join("home/mods/other/native")).unwrap();
    fs::copy(r.0.join("home/mods").join(SIM).join("mod.json"), r.0.join("home/mods/other/mod.json")).unwrap();
    fs::write(r.0.join("home/mods/other/native/version.dll"), "other").unwrap();
    r.stops("Turn off Simulation++ first", |l| l.install("other"));
}

#[test]
fn own_files_failed_halfway() {
    let r = Rig::sim_own("own-fail");
    r.loader().install("one").unwrap();
    fs::write(r.fbx("version.dll"), "earlier ours").unwrap();
    let files = r.snap();
    let same = |own: Option<&str>, what: &str| {
        assert_eq!((r.snap(), r.own().as_deref()), (files.clone(), own), "{what}");
        assert_eq!(fs::read(r.fbx("version.dll")).unwrap(), b"earlier ours", "{what}");
        assert_eq!((r.loader().mode("one"), r.loader().mode(SIM)), (Ok(Mode::On), Ok(Mode::Off)), "{what}");
        r.tidy();
    };
    // no room for the second file
    fs::create_dir_all(r.fbx("simpp/b-2.bin.ps5mod-new")).unwrap();
    let error = r.loader().install(SIM).unwrap_err();
    assert!(error.contains("b-2.bin") && error.ends_with("Nothing was changed."), "{error}");
    fs::remove_dir(r.fbx("simpp/b-2.bin.ps5mod-new")).unwrap();
    same(Some(""), "room");
    // the folder cannot be made
    fs::remove_dir(r.fbx("simpp")).unwrap();
    fs::write(r.fbx("simpp"), "a file").unwrap();
    assert!(r.loader().install(SIM).unwrap_err().ends_with("Nothing was changed."));
    fs::remove_file(r.fbx("simpp")).unwrap();
    same(None, "folder");
    // both are in, then the library cannot be replaced
    let held = OpenOptions::new().read(true).share_mode(1).open(r.fbx("version.dll")).unwrap();
    let error = r.loader().install(SIM).unwrap_err();
    assert!(error.contains("Everything is as it was before"), "{error}");
    drop(held);
    same(None, "library");
    // the older mod cannot be taken out
    let held = OpenOptions::new().read(true).share_mode(1).open(r.file("X")).unwrap();
    assert!(r.loader().install(SIM).is_err());
    drop(held);
    same(None, "older mod");
    assert_eq!(r.loader().install(SIM), Ok(3));
    assert_eq!(r.own(), own_on());
}

#[test]
fn own_files_power_cut() {
    let r = Rig::sim_own("own-power");
    r.loader().install(SIM).unwrap();
    let mut noted = r.state();
    noted.as_object_mut().unwrap().remove("stamps");
    // each stage of "on" after the note, and of "off" before the note goes: which files are there, and the library
    type Files = [(&'static str, &'static str)];
    let stages: [(&Files, bool, Mode); 6] = [
        (&[], false, Mode::Off),
        (&[("SLIDE.XBN.ps5mod-new", "sli")], false, Mode::Off),
        (&[("SLIDE.XBN", "slides"), ("b-2.bin.ps5mod-new", "b")], false, Mode::Partly),
        (&[("SLIDE.XBN", "slides"), ("b-2.bin", "b")], false, Mode::Partly),
        (&[("b-2.bin", "b")], false, Mode::Partly),
        (&[("SLIDE.XBN", "slides"), ("b-2.bin", "b")], true, Mode::Partly), // whole, but not looked at closely yet
    ];
    for (files, library, mode) in stages {
        for on in [true, false] {
            let _ = fs::remove_dir_all(r.fbx("simpp"));
            let _ = fs::remove_file(r.fbx("version.dll"));
            fs::create_dir(r.fbx("simpp")).unwrap();
            for (file, text) in files { fs::write(r.fbx("simpp").join(file), text).unwrap(); }
            if library { fs::write(r.fbx("version.dll"), "library 1.0").unwrap(); }
            r.put_state(&noted);
            assert_eq!(r.loader().mode(SIM), Ok(mode), "{files:?}");
            assert_eq!(r.loader().before_play().is_ok(), library || mode == Mode::Off, "{files:?}");
            if on {
                r.loader().install(SIM).unwrap();
                assert_eq!((r.own(), r.loader().mode(SIM), r.loader().before_play()), (own_on(), Ok(Mode::On), Ok(())), "{files:?}");
            } else {
                r.loader().uninstall(SIM).unwrap();
                assert_eq!((r.own(), r.loader().mode(SIM)), (None, Ok(Mode::Off)), "{files:?}");
            }
        }
    }
    // cut while the copies were made, before anything was noted
    fs::create_dir(r.fbx("simpp")).unwrap();
    for file in ["SLIDE.XBN.ps5mod-new", "old.bin.ps5mod-new"] { fs::write(r.fbx("simpp").join(file), "sli").unwrap(); }
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Off));
    assert_eq!(r.loader().install(SIM), Ok(3));
    assert_eq!(r.own(), own_on());
}

#[test]
fn own_files_and_the_state_of_manager_0_3() {
    let r = Rig::sim("own-old-state");
    r.loader().install(SIM).unwrap();
    assert!(r.state()["libraries"][SIM].get("own").is_none(), "without such files the state is written as before");
    // 0.3 wrote this state; the mod then gets such files, in the same version or in a new one
    r.put_own(&[("SLIDE.XBN", "slides"), ("b-2.bin", "b")]);
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Partly));
    assert_eq!(r.loader().install(SIM), Ok(2));
    assert_eq!((r.own(), r.loader().mode(SIM)), (own_on(), Ok(Mode::On)));
    // 0.3 saved the state in between: its note has no such field, the files are still there and are known again
    let mut state = r.state();
    state["libraries"][SIM].as_object_mut().unwrap().remove("own");
    r.put_state(&state);
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Partly));
    assert_eq!(r.loader().install(SIM), Ok(0));
    assert_eq!(r.loader().mode(SIM), Ok(Mode::On));
    r.put_state(&state);
    r.version("1.1");
    assert_eq!(r.loader().mode(SIM), Ok(Mode::On));
    r.stops("older form", |l| l.install(SIM));
}

#[test]
fn parts_remarks() {
    let r = Rig::sim("parts-remark");
    r.loader().install(SIM).unwrap();
    let said = |id: &str| r.loader().show_parts(SIM).unwrap().unwrap().1.into_iter().find(|s| s.part.id == id).map(|s| (s.problem, s.remark)).unwrap();
    let text = "version\t1.0\na\ton\tA file is missing.\nb\toff\tWhy.\nc\ton\t\nd\tmaybe\tx\n";
    let remark = (None, Some("A file is missing.".to_string()));
    r.status(text, 5);
    assert_eq!((said("a"), said("b")), (remark.clone(), (Some("Why.".into()), None)));
    assert_eq!((said("c"), said("d")), ((None, None), (None, None)));
    r.status(text, -5);
    assert_eq!(said("a"), (None, None), "older than the wishes");
    r.status(&text.replace("1.0", "0.9"), 5);
    assert_eq!(said("a"), (None, None), "another version");
    r.status(text, 5);
    r.set(&[("a", false)]).unwrap();
    r.status(text, 5);
    assert_eq!(said("a"), (None, None), "switched off");
    r.set(&[("a", true)]).unwrap();
    r.status(text, 5);
    assert_eq!(said("a"), remark);
    fs::remove_file(r.fbx("version.dll")).unwrap();
    assert_eq!(said("a"), (None, None), "no library");
}

#[test]
fn a_first_start_without_config() {
    let r = Rig::new("first-start");
    let home = r.0.join("home");
    fs::remove_file(home.join("config.json")).unwrap();
    assert!(r.loader().game().unwrap_err().contains("Choose its folder in SETTINGS"), "not found, and no crash");
    assert!(ps5_mods::choose_fastballx(&home, &home).unwrap_err().contains("FastballX.exe is not in"));
    assert!(!home.join("config.json").exists());
    fs::write(r.0.join("fbx/FastballX.exe"), "x").unwrap();
    ps5_mods::choose_fastballx(&home, &r.0.join("fbx")).unwrap();
    r.loader().game().unwrap();
}

#[test]
fn code_with_only_a_checksum_of_the_old_bytes() {
    let r = Rig::new("codesum");
    r.add_code();
    let sum = |bytes: &[u8]| format!("fnv64:{:016x}", bytes.iter().fold(0xcbf2_9ce4_8422_2325u64, |s, b| (s ^ u64::from(*b)).wrapping_mul(0x0100_0000_01b3)));
    r.code("s", &[(0x1002, &sum(&[2, 3]), "aabb"), (0x1100, &sum(&[0, 1]), "ccdd")]);
    assert_eq!((r.loader().mode("s"), r.loader().install("s"), r.loader().mode("s")), (Ok(Mode::Off), Ok(2), Ok(Mode::On)));
    let on = fs::read(r.exe()).unwrap();
    assert_eq!((r.loader().uninstall("s"), fs::read(r.exe()).unwrap() == program()), (Ok(2), true));
    r.loader().install("s").unwrap();
    // without the kept bytes nothing is guessed
    let kept = r.0.join("home/originals/program");
    let one = fs::read_dir(&kept).unwrap().next().unwrap().unwrap().path();
    fs::write(&one, "zz").unwrap();
    r.program_stays("not in the originals folder", |l| l.uninstall("s"));
    assert_eq!(fs::read(r.exe()).unwrap(), on);
    r.code("bad", &[(0x1002, &sum(&[0xaa, 0xbb]), "aabb")]); // old and new the same
    assert!(r.loader().code("bad").is_err());
    r.code("short", &[(0x1002, "fnv64:12", "aabb")]);
    assert!(r.loader().code("short").is_err());
}

#[test]
fn a_first_start_without_mods() {
    let r = Rig::new("nomods");
    fs::remove_dir_all(r.0.join("home/mods")).unwrap();
    assert_eq!(r.loader().mods(), Ok(Vec::new()));
    let _ = fs::remove_file(r.exe());
    assert!(r.loader().play().err().unwrap().contains("has not built the game yet"));
}

#[test]
fn a_part_that_waits_for_the_player() {
    let mut json = sim_json();
    let at = json["parts"].as_array().unwrap().iter().position(|p| p["id"] == "d").unwrap();
    json["parts"][at]["start"] = "off".into();
    // the first time: off; the player's choice stays over off and on
    let r = Rig::sim("waits");
    r.sim_with(&json);
    r.loader().install(SIM).unwrap();
    assert!(r.wishes().contains("d=0") && r.wishes().contains("a=1"));
    r.set(&[("d", true)]).unwrap();
    assert!(r.wishes().contains("d=1"));
    r.loader().uninstall(SIM).unwrap();
    r.loader().install(SIM).unwrap();
    assert!(r.wishes().contains("d=1"));
    // it comes with a new version, beside choices that are there already
    let r = Rig::sim("waits-later");
    let mut older = sim_json();
    older["parts"][at]["ready"] = false.into();
    r.sim_with(&older);
    r.loader().install(SIM).unwrap();
    assert!(!r.wishes().contains("d="));
    r.sim_with(&json);
    assert!(!r.parts_on().contains('d') && r.parts_on().contains('a'));
    r.sim_with(&sim_json());
    assert!(r.parts_on().contains('d'), "without the word a new part starts on, as before");
}

/// Rosters inside the mod: "r" with another form for part d, "u", and one that is not here.
fn with_rosters(r: &Rig) {
    with_rosters_again(r);
    for (name, text) in [("ros", "rosta"), ("ros-d", "rostd"), ("uzi", "rostu")] { r.add(name, &[("A/X.BIN", text)]); }
}
fn with_rosters_again(r: &Rig) {
    let mut json = sim_json();
    json["rosters"] = serde_json::json!([{"id": "r", "name": "R", "mod": "ros", "with": {"d": "ros-d"}}, {"id": "u", "name": "U", "mod": "uzi"}, {"id": "gone", "name": "G", "mod": "gone"}]);
    r.sim_with(&json);
}

#[test]
fn a_roster_goes_in_and_out_with_its_mod() {
    let r = Rig::sim("rosters");
    with_rosters(&r);
    let own = fs::read(r.file("X")).unwrap();
    let now = || String::from_utf8(fs::read(r.file("X")).unwrap()).unwrap();
    let c = r.loader().roster_choice(SIM).unwrap().unwrap();
    assert_eq!((c.picked.as_str(), c.options.iter().map(|o| o.id.as_str()).collect::<Vec<_>>()), ("r", vec!["r", "u", "own"]));
    assert!(r.loader().absorbed().unwrap().contains("ros-d"));
    let before = r.snap();
    // the first time the first one, in the form for part d
    r.loader().install(SIM).unwrap();
    assert_eq!(now(), "rostd");
    r.set(&[("d", false)]).unwrap();
    assert_eq!(now(), "rosta");
    r.set(&[("d", true)]).unwrap();
    assert_eq!(now(), "rostd");
    r.loader().choose_roster("u").unwrap();
    assert_eq!(now(), "rostu");
    r.set(&[("d", false)]).unwrap();
    assert_eq!(now(), "rostu");
    assert!(r.loader().choose_roster("gone").unwrap_err().contains("not there"));
    // off is the game as it was made, and the pick is kept
    r.loader().uninstall(SIM).unwrap();
    assert_eq!(fs::read(r.file("X")).unwrap(), own);
    assert_eq!(r.snap(), before);
    r.loader().install(SIM).unwrap();
    assert_eq!(now(), "rostu");
    r.loader().choose_roster("own").unwrap();
    assert_eq!(fs::read(r.file("X")).unwrap(), own);
    // picked while the mod is off: it waits
    r.loader().uninstall(SIM).unwrap();
    r.loader().choose_roster("r").unwrap();
    assert_eq!(fs::read(r.file("X")).unwrap(), own);
    r.loader().install(SIM).unwrap();
    assert_eq!(now(), "rosta", "part d is still off");
}

#[test]
fn a_roster_that_waits_until_it_is_picked() {
    let r = Rig::sim("rosters-ask");
    let own = fs::read(r.file("X")).unwrap();
    // the mod was on before it had a roster at all: an update of it leaves the game's own
    r.sim_with(&sim_json());
    r.loader().install(SIM).unwrap();
    let mut json = sim_json();
    json["rosters"] = serde_json::json!([{"id": "real", "name": "Real", "mod": "ros", "ask": true}]);
    r.sim_with(&json);
    r.add("ros", &[("A/X.BIN", "rosta")]);
    let picked = || r.loader().roster_choice(SIM).unwrap().unwrap().picked;
    assert_eq!(picked(), "own");
    for _ in 0..2 {
        r.loader().uninstall(SIM).unwrap();
        r.loader().install(SIM).unwrap();
        assert_eq!((fs::read(r.file("X")).unwrap(), picked().as_str()), (own.clone(), "own"));
    }
    r.loader().all_on().unwrap();
    assert_eq!(fs::read(r.file("X")).unwrap(), own, "ALL ON does not pick it either");
    r.loader().choose_roster("real").unwrap();
    assert_eq!((fs::read(r.file("X")).unwrap(), picked().as_str()), (b"rosta".to_vec(), "real"));
    r.loader().all_off().unwrap();
    assert_eq!(fs::read(r.file("X")).unwrap(), own);
    r.loader().install(SIM).unwrap();
    assert_eq!(fs::read(r.file("X")).unwrap(), b"rosta", "what was picked comes back");
}

#[test]
fn a_roster_that_an_older_version_left_behind() {
    let r = Rig::sim("rosters-left");
    let own = fs::read(r.file("X")).unwrap();
    with_rosters(&r);
    r.loader().install(SIM).unwrap();
    assert_ne!(fs::read(r.file("X")).unwrap(), own);
    // back to a version that has no rosters: it does not know the file is one
    let away = r.0.join("away");
    fs::rename(r.0.join("home/mods/ros-d"), &away).unwrap();
    r.sim_with(&sim_json());
    r.loader().all_off().unwrap();
    // and on to the new one again
    fs::rename(&away, r.0.join("home/mods/ros-d")).unwrap();
    with_rosters_again(&r);
    r.loader().all_off().unwrap();
    assert_eq!(fs::read(r.file("X")).unwrap(), own);
}

#[test]
fn a_roster_that_cannot_go_in_changes_nothing() {
    let r = Rig::sim("rosters-stop");
    with_rosters(&r);
    let game = OpenOptions::new().read(true).share_mode(1).open(r.exe()).unwrap();
    assert!(r.loader().install(SIM).unwrap_err().contains("running"));
    drop(game);
    r.loader().install(SIM).unwrap();
    let before = r.snap();
    let game = OpenOptions::new().read(true).share_mode(1).open(r.exe()).unwrap();
    assert!(r.loader().choose_roster("u").unwrap_err().contains("running"));
    assert!(r.set(&[("d", false)]).unwrap_err().contains("running"), "another form would be needed");
    drop(game);
    assert_eq!(r.snap(), before);
    assert!(r.parts_on().contains('d'));
    assert_eq!(r.loader().roster_choice(SIM).unwrap().unwrap().picked, "r");
    // a file somebody else changed: the mod stays off, nothing half done
    let r = Rig::sim("rosters-foreign");
    with_rosters(&r);
    r.config(serde_json::json!({"A/X.BIN": md5(b"another one")}));
    let before = r.snap();
    assert!(r.loader().install(SIM).unwrap_err().contains("A/X.BIN"));
    assert_eq!(r.snap(), before);
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Off));
}

// ---- game fixes: in the program itself, one switch

/// A game program that has the place of the debut sound; `rva` 5836041 holds 75 19.
fn big_program() -> Vec<u8> {
    let mut p = program();
    let at = 5_836_041usize - 0x1000 + 0x400;
    p.resize(at + 0x100, 0);
    for (i, value) in [0x60_0000u32, 0x1000, 0x60_0000, 0x400].into_iter().enumerate() { p[0x98 + 8 + i * 4..][..4].copy_from_slice(&value.to_le_bytes()); }
    p.resize(0x400 + 0x60_0000, 0);
    p[at..at + 2].copy_from_slice(&[0x75, 0x19]);
    p
}

#[test]
fn game_fixes_are_on_by_default() {
    let r = Rig::new("fixes");
    let own = big_program();
    fs::write(r.exe(), &own).unwrap();
    let now = || fs::read(r.exe()).unwrap();
    let shown = r.loader().fixes().unwrap();
    assert!(shown.on && shown.fixes.len() == 1 && shown.note.contains("PLAY"));
    assert_eq!(now(), own, "looking changes nothing");
    let _ = r.loader().play(); // there is no FastballX to start here, but what comes before it is done
    let mended = now();
    assert_ne!(mended, own);
    assert_eq!(mended.iter().zip(&own).filter(|(a, b)| a != b).count(), 2);
    r.loader().set_fixes(false).unwrap();
    assert_eq!(now(), own);
    let _ = r.loader().play();
    assert_eq!(now(), own, "off stays off");
    r.loader().set_fixes(true).unwrap();
    assert_eq!(now(), mended);
    // FastballX built the program anew: they come back with PLAY
    fs::write(r.exe(), &own).unwrap();
    let _ = r.loader().play();
    assert_eq!(now(), mended);
    // the game runs
    let game = OpenOptions::new().read(true).share_mode(1).open(r.exe()).unwrap();
    assert!(r.loader().set_fixes(false).unwrap_err().contains("running"));
    drop(game);
    assert!(r.loader().fixes().unwrap().on);
}

#[test]
fn game_fixes_leave_another_program_alone() {
    let r = Rig::new("fixes-foreign");
    let mut other = big_program();
    let at = 5_836_041usize - 0x1000 + 0x400;
    other[at] = 0x11;
    fs::write(r.exe(), &other).unwrap();
    let _ = r.loader().play();
    r.loader().set_fixes(false).unwrap();
    r.loader().set_fixes(true).unwrap();
    assert_eq!(fs::read(r.exe()).unwrap(), other);
    assert!(r.loader().fixes().unwrap().note.contains("left alone"));
}

#[test]
fn the_old_mod_is_taken_over() {
    let r = Rig::new("fixes-old");
    let own = big_program();
    fs::write(r.exe(), &own).unwrap();
    r.add("Bug Fixes", &[]);
    fs::write(r.0.join("home/mods/Bug Fixes/code.json"), include_str!("../src/fixes/debut_sound.json")).unwrap();
    assert!(!r.loader().fixes().unwrap().on, "it was off and stays off");
    assert!(r.loader().hidden().unwrap().contains("Bug Fixes"));
    r.loader().install("Bug Fixes").unwrap();
    assert!(r.loader().fixes().unwrap().on, "it was on");
    fs::remove_dir_all(r.0.join("home/mods/Bug Fixes")).unwrap();
    assert!(r.loader().fixes().unwrap().on);
    r.loader().set_fixes(false).unwrap();
    assert_eq!(fs::read(r.exe()).unwrap(), own);
}

// ---- a second manager folder on the same game

impl Rig {
    /// The same rig as another manager folder sees it.
    fn second(&self) -> Loader {
        let from = self.0.join("home");
        let to = self.0.join("home two");
        fn copy(from: &Path, to: &Path) {
            fs::create_dir_all(to).unwrap();
            for e in fs::read_dir(from).unwrap().flatten() {
                if e.path().is_dir() { copy(&e.path(), &to.join(e.file_name())) } else { fs::copy(e.path(), to.join(e.file_name())).unwrap(); }
            }
        }
        if !to.exists() {
            copy(&from.join("mods"), &to.join("mods"));
            fs::copy(from.join("config.json"), to.join("config.json")).unwrap();
        }
        Loader::new(&to).unwrap()
    }
    fn note(&self) -> String { fs::read_to_string(self.fbx("FBX Mod Manager.txt")).unwrap_or_default() }
}

#[test]
fn a_second_manager_keeps_its_hands_off() {
    let r = Rig::new("second");
    r.loader().install("one").unwrap();
    assert!(r.note().contains(&r.0.join("home").display().to_string()));
    let before = fs::read(r.file("Y")).unwrap();
    for name in ["one", "two"] {
        let e = r.second().install(name).unwrap_err();
        assert!(e.contains(&r.0.join("home").display().to_string()) && e.contains("offers to move them here"), "{e}");
    }
    assert_eq!(fs::read(r.file("Y")).unwrap(), before);
    assert!(!r.0.join("home two/originals").exists(), "the first one's file was not kept as an original");
    // everything off there: the note goes, and the second one may, and says so itself
    r.loader().uninstall("one").unwrap();
    assert_eq!(r.note(), "");
    r.second().install("two").unwrap();
    assert!(r.note().contains("home two"));
    assert!(r.loader().install("one").unwrap_err().contains("home two"));
    r.second().uninstall("two").unwrap();
    assert_eq!((fs::read(r.file("Y")).unwrap(), r.note().as_str()), (b"origY".to_vec(), ""));
}

#[test]
fn a_second_manager_and_simulation() {
    let r = Rig::sim("second-sim");
    fs::write(r.0.join("home/mods").join(SIM).join("native/version.dll"), "MZ Simulation++ for PS5 0.1").unwrap();
    r.loader().install(SIM).unwrap();
    let there = || fs::read(r.fbx("version.dll")).unwrap();
    let before = there();
    assert!(r.second().install(SIM).unwrap_err().contains("another FBX Mod Manager folder: "));
    // the first one is from before the note
    fs::remove_file(r.fbx("FBX Mod Manager.txt")).unwrap();
    assert_eq!(there(), before);
    // the first one itself is not disturbed, and leaves its note at the next start of the game
    r.loader().before_play().unwrap();
    assert!(r.note().contains("home"));
    r.loader().uninstall(SIM).unwrap();
    r.second().install(SIM).unwrap();
}

#[test]
fn a_note_that_means_nothing() {
    let r = Rig::new("second-old");
    for text in ["", "x", "x\r\nC:\\gone\\nowhere\r\n", "x\r\n\0\r\n"] {
        fs::write(r.fbx("FBX Mod Manager.txt"), text).unwrap();
        r.loader().install("one").unwrap();
        r.loader().uninstall("one").unwrap();
    }
    // the folder was moved: its own files are still its own
    r.loader().install("one").unwrap();
    fs::rename(r.0.join("home"), r.0.join("moved")).unwrap();
    let mut moved = Loader::new(&r.0.join("moved")).unwrap();
    moved.uninstall("one").unwrap();
    assert_eq!(fs::read(r.file("Y")).unwrap(), b"origY");
}

#[test]
fn a_settings_file_of_the_player_beside_the_library_stays() {
    let r = Rig::sim_own("own-settings");
    r.loader().install(SIM).unwrap();
    let file = r.fbx("simpp/settings.txt");
    fs::write(&file, "fair_timing_ms = 45\r\n").unwrap();
    let there = |when: &str| assert_eq!(fs::read_to_string(&file).unwrap(), "fair_timing_ms = 45\r\n", "{when}");
    assert_eq!(r.loader().mode(SIM), Ok(Mode::On), "it does not make the mod incomplete");
    r.loader().before_play().unwrap();
    there("PLAY");
    let parts: Vec<String> = r.loader().show_parts(SIM).unwrap().unwrap().1.into_iter().filter(|p| p.part.ready).map(|p| p.part.id).collect();
    for on in [false, true] {
        r.loader().set_parts(SIM, &[(parts[0].clone(), on)].into()).unwrap();
        there("a part");
    }
    r.loader().uninstall(SIM).unwrap();
    there("off");
    // an update: off, other files, on
    r.put_own(&[("b-2.bin", "newer")]);
    r.loader().install(SIM).unwrap();
    there("an update");
    r.loader().all_off().unwrap();
    there("ALL OFF");
}

// ---- a library that vanished by itself, and nothing left after ALL OFF

#[test]
fn a_library_that_vanished_bars_nobody() {
    let r = Rig::sim_own("vanished");
    r.loader().install(SIM).unwrap();
    assert!(r.second().install("one").unwrap_err().contains("another FBX Mod Manager folder"));
    fs::remove_file(r.fbx("version.dll")).unwrap(); // a virus scanner
    r.second().install("one").unwrap();
    r.second().uninstall("one").unwrap();
    // here ALL OFF clears up what is left of it
    r.loader().all_off().unwrap();
    assert!(r.state()["libraries"].as_object().is_none_or(|all| all.is_empty()), "{}", r.state());
    assert!(r.own().is_none() && !r.fbx("simulation.ini").exists() && r.note().is_empty());
    r.loader().install(SIM).unwrap();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::On));
}

#[test]
fn a_foreign_library_in_its_place_is_left_alone() {
    let r = Rig::sim("vanished-other");
    r.loader().install(SIM).unwrap();
    fs::write(r.fbx("version.dll"), "alien").unwrap();
    let _ = r.loader().all_off();
    assert_eq!(fs::read(r.fbx("version.dll")).unwrap(), b"alien");
    assert!(r.fbx("simulation.ini").exists(), "somebody is there who could read it");
}

#[test]
fn all_off_leaves_no_list_of_wishes() {
    let r = Rig::sim("nolist");
    r.loader().install(SIM).unwrap();
    let want = r.parts_on();
    r.loader().all_off().unwrap();
    assert!(!r.fbx("simulation.ini").exists() && !r.fbx("version.dll").exists());
    r.loader().install(SIM).unwrap();
    assert_eq!(r.parts_on(), want, "the choice is still known");
    // one mod off, not all: as before
    r.loader().uninstall(SIM).unwrap();
    // a list in which something is on is not ours to throw away
    fs::write(r.fbx("simulation.ini"), "a=0\nb=1\n").unwrap();
    r.loader().all_off().unwrap();
    assert_eq!(r.wishes(), "a=0\nb=1\n");
}

// ---- a new version in a folder of its own

#[test]
fn moving_in_from_the_old_folder() {
    let r = Rig::sim("take");
    r.add("mine", &[("A/Y.BIN", "mineY")]);
    let parts: Vec<String> = r.loader().show_parts(SIM).unwrap().unwrap().1.into_iter().filter(|p| p.part.ready).map(|p| p.part.id).collect();
    r.loader().install(SIM).unwrap();
    r.loader().install("mine").unwrap();
    r.loader().set_parts(SIM, &[(parts[parts.len() - 1].clone(), false)].into()).unwrap();
    r.loader().save_set("mine").unwrap();
    fs::create_dir_all(r.0.join("home/music/songs")).unwrap();
    fs::write(r.0.join("home/music/songs/a.mp3"), "song").unwrap();
    let on = |l: &Loader| l.show_parts(SIM).unwrap().unwrap().1.into_iter().filter(|p| p.part.ready && p.on).map(|p| p.part.id).collect::<Vec<_>>();
    assert!(on(&r.loader()).len() > 1);
    let (before, y) = (on(&r.loader()), fs::read(r.file("Y")).unwrap());
    let mut new = r.second();
    // the new one brings a newer library
    fs::write(r.0.join("home two/mods").join(SIM).join("native/version.dll"), "newer library").unwrap();
    assert!(new.other_manager()["home"].as_str().unwrap().ends_with("home"));
    assert!(new.take_over().unwrap().is_empty());
    let on = |l: &Loader| l.show_parts(names::NOW).unwrap().unwrap().1.into_iter().filter(|p| p.part.ready && p.on).map(|p| p.part.id).collect::<Vec<_>>();
    let new = Loader::new(&r.0.join("home two")).unwrap();
    assert_eq!((new.mode("mine"), new.mode(names::NOW), on(&new)), (Ok(Mode::On), Ok(Mode::On), before), "the same mods with the same switches, under the new name");
    assert_eq!((fs::read(r.file("Y")).unwrap(), fs::read(r.fbx("version.dll")).unwrap()), (y, b"newer library".to_vec()));
    assert!(r.note().contains("home two") && new.other_manager()["home"].is_null());
    assert!(new.sets().unwrap().contains_key("mine") && r.0.join("home two/music/songs/a.mp3").exists() && r.0.join("home/music/songs/a.mp3").exists());
    // nothing of the old one is left, and the originals are right
    assert_eq!((r.loader().mode("mine"), r.loader().mode(SIM)), (Ok(Mode::Off), Ok(Mode::Off)));
    r.second().all_off().unwrap();
    assert_eq!((fs::read(r.file("Y")).unwrap(), r.fbx("version.dll").exists(), r.note().as_str()), (b"origY".to_vec(), false, ""));
    assert!(r.second().take_over().unwrap().is_empty(), "nobody to take over from");
}

#[test]
fn moving_in_after_the_old_folder_was_deleted() {
    let r = Rig::sim_own("orphan");
    let lib = |home: &str, text: &str| fs::write(r.0.join(home).join("mods").join(SIM).join("native/version.dll"), text).unwrap();
    lib("home", "MZ Simulation++ for PS5 0.1");
    r.second();
    lib("home two", "MZ Simulation++ for PS5 0.2");
    r.loader().install(SIM).unwrap();
    for name in ["PITCHERSLIDE.XBN", "settings.txt"] { fs::write(r.fbx("simpp").join(name), "x").unwrap(); }
    for own in fs::read_dir(r.fbx("simpp")).unwrap().flatten().filter(|e| e.file_name() != "settings.txt" && e.file_name() != "PITCHERSLIDE.XBN") { fs::remove_file(own.path()).unwrap(); }
    fs::rename(r.0.join("home"), r.0.join("bin")).unwrap();
    // what a start finds, and ALL OFF without it
    let dll = fs::read(r.fbx("version.dll")).unwrap();
    assert!(r.second().left_behind().unwrap()[0].contains("folder that is gone") && !r.fbx("version.dll").exists());
    assert!(r.second().left_behind().unwrap().is_empty());
    fs::write(r.fbx("version.dll"), &dll).unwrap();
    r.second().all_off().unwrap();
    assert!(!r.fbx("version.dll").exists(), "ALL OFF is off");
    fs::write(r.fbx("version.dll"), &dll).unwrap();
    r.second().install(SIM).unwrap();
    assert_eq!((r.second().mode(SIM), fs::read(r.fbx("version.dll")).unwrap()), (Ok(Mode::On), b"MZ Simulation++ for PS5 0.2".to_vec()));
    assert!(r.fbx("simpp/settings.txt").exists(), "the player's own");
    r.second().all_off().unwrap();
    assert!(!r.fbx("version.dll").exists());
    // a library of somebody else is never touched
    fs::write(r.fbx("version.dll"), "a mod loader").unwrap();
    assert!(r.second().install(SIM).is_err());
    assert_eq!(fs::read(r.fbx("version.dll")).unwrap(), b"a mod loader");
}

impl Rig {
    /// What FastballX does: the program anew, its record last.
    fn build(&self, program: &[u8], when: u32) {
        fs::write(self.exe(), program).unwrap();
        fs::write(self.0.join("fbx/game/fastballx-install.json"), format!("{{\"installed\": {when}}}")).unwrap();
    }
    fn modes(&self) -> Vec<Mode> { ["c1", "c2", "c3"].iter().map(|n| self.loader().mode(n).unwrap()).collect() }
}

#[test]
fn code_comes_back_after_a_build() {
    use Mode::{Foreign, Off, On};
    let r = Rig::new("again");
    r.add_code();
    r.build(&program(), 1);
    r.loader().install("c1").unwrap();
    r.loader().install("c3").unwrap();
    assert_eq!(r.loader().code_again(), Ok(vec![]));
    // built anew: both come back, said once
    r.build(&program(), 2);
    assert_eq!(r.modes(), [Off, Off, Off]);
    let said = r.loader().code_again().unwrap();
    assert!(said.len() == 1 && said[0].contains("c1, c3"), "{said:?}");
    assert_eq!((r.modes(), r.loader().code_again()), (vec![On, Off, On], Ok(vec![])));
    // off by the player: stays off, with the same program and with a new one
    r.loader().uninstall("c3").unwrap();
    assert_eq!(r.loader().code_again(), Ok(vec![]));
    r.build(&program(), 3);
    r.loader().code_again().unwrap();
    assert_eq!(r.modes(), [On, Off, Off]);
    // an older manager took it out without a note: the record is the same, so it stays out
    fs::write(r.exe(), program()).unwrap();
    assert_eq!((r.loader().code_again(), r.modes()), (Ok(vec![]), vec![Off, Off, Off]));
    // and one that an older manager switched on is known from then on
    r.loader().install("c3").unwrap();
    fs::remove_file(r.0.join("home/state.json")).unwrap();
    r.loader().code_again().unwrap();
    r.build(&program(), 4);
    r.loader().code_again().unwrap();
    assert_eq!(r.modes(), [Off, Off, On]);
    // a new program that holds something else there: said once, the others come, and the next build brings it back
    r.loader().install("c1").unwrap();
    let mut other = program();
    other[0x500] = 0x99;
    r.build(&other, 5);
    let said = r.loader().code_again().unwrap();
    assert!(said.len() == 2 && said[0].contains(": c3.") && said[1].contains("c1 does not fit"), "{said:?}");
    assert_eq!((r.modes()[0], r.loader().code_again()), (Foreign, Ok(vec![])));
    r.build(&program(), 6);
    r.loader().code_again().unwrap();
    assert_eq!(r.modes(), [On, Off, On]);
}

#[test]
fn code_does_not_come_back_unasked() {
    use Mode::{Off, On};
    let r = Rig::new("againnot");
    r.add_code();
    r.build(&program(), 1);
    r.loader().install("c1").unwrap();
    r.loader().install("c3").unwrap();
    // while FastballX builds there is no record: nothing is touched, nothing forgotten
    r.build(&program(), 2);
    fs::remove_file(r.0.join("fbx/game/fastballx-install.json")).unwrap();
    assert_eq!((r.loader().code_again(), r.modes()), (Ok(vec![]), vec![Off, Off, Off]));
    // while the game runs neither
    r.build(&program(), 2);
    let game = OpenOptions::new().read(true).share_mode(1).open(r.exe()).unwrap();
    assert!(r.loader().code_again().unwrap_err().contains("is running"));
    drop(game);
    // one switched by hand before the others are back: they are not lost
    r.loader().install("c1").unwrap();
    r.loader().code_again().unwrap();
    assert_eq!(r.modes(), [On, Off, On]);
    // ALL OFF right after a build means off
    r.build(&program(), 3);
    r.loader().all_off().unwrap();
    r.loader().code_again().unwrap();
    r.build(&program(), 4);
    assert_eq!((r.loader().code_again(), r.modes()), (Ok(vec![]), vec![Off, Off, Off]));
    // a mod whose folder is gone is no trouble
    r.loader().install("c3").unwrap();
    r.build(&program(), 5);
    fs::remove_dir_all(r.0.join("home/mods/c3")).unwrap();
    assert_eq!(r.loader().code_again(), Ok(vec![]));
}

// ---- Simulation++ is called Real Baseball Overhaul

#[test]
fn the_new_name() {
    let r = Rig::sim("newname");
    let home = r.0.join("home");
    let on = |name: &str| r.loader().show_parts(name).unwrap().unwrap().1.into_iter().map(|p| (p.part.id, p.on)).collect::<Vec<_>>();
    let one = r.loader().show_parts(SIM).unwrap().unwrap().1.into_iter().rev().find(|p| p.part.ready).unwrap().part.id;
    r.loader().install(SIM).unwrap();
    r.loader().set_parts(SIM, &[(one, false)].into()).unwrap();
    r.loader().save_set("mine").unwrap();
    let (parts, set, dll) = (on(SIM), r.loader().sets().unwrap()["mine"].clone(), fs::read(r.fbx("version.dll")).unwrap());
    let state = || fs::read_to_string(home.join("state.json")).unwrap();
    let right = || {
        let (now, l) = (r.loader().sets().unwrap()["mine"].clone(), r.loader());
        assert!(!home.join("mods").join(SIM).exists() && !state().contains(SIM));
        assert_eq!((l.mode(names::NOW), on(names::NOW), fs::read(r.fbx("version.dll")).unwrap()), (Ok(Mode::On), parts.clone(), dll.clone()));
        assert_eq!((now.mods.get(names::NOW), now.parts.get(names::NOW), now.mods.get(SIM)), (set.mods.get(SIM), set.parts.get(SIM), None));
    };
    names::settle(&home).unwrap();
    right();
    names::settle(&home).unwrap(); // the next start
    right();
    // cut off after the folder: the notes still have the old name
    let (new, old) = (state(), state().replace(names::NOW, SIM));
    fs::write(home.join("state.json"), &old).unwrap();
    names::settle(&home).unwrap();
    assert_eq!(state(), new);
    right();
    // the switches still work, and everything goes out again
    r.loader().uninstall(names::NOW).unwrap();
    assert!(!r.fbx("version.dll").exists());
    r.loader().use_set("mine").unwrap();
    right();
}

#[test]
fn the_new_name_over_an_older_folder() {
    let r = Rig::sim("nameover");
    let home = r.0.join("home");
    r.loader().install(SIM).unwrap();
    names::settle(&home).unwrap();
    // the next version is unzipped over it: its folder has the old name, as in every package
    let (from, to) = (home.join("mods").join(names::NOW), home.join("mods").join(SIM));
    fs::create_dir_all(to.join("native")).unwrap();
    let doc = fs::read_to_string(from.join("mod.json")).unwrap();
    fs::write(to.join("mod.json"), doc.replacen("1.0", "1.1", 1)).unwrap();
    fs::write(to.join("native/version.dll"), "one point one").unwrap();
    names::settle(&home).unwrap();
    assert!(!to.exists() && fs::read(from.join("native/version.dll")).unwrap() == b"one point one");
    assert_eq!(r.loader().mods().unwrap().iter().filter(|m| names::is(m)).count(), 1);
    // a version of ours that is not public keeps its folder
    let r = Rig::sim("nameown");
    let home = r.0.join("home");
    let path = home.join("mods").join(SIM).join("mod.json");
    let doc = fs::read_to_string(&path).unwrap();
    fs::write(&path, doc.replacen("\"1.0\"", "\"0.0.9\"", 1)).unwrap();
    names::settle(&home).unwrap();
    assert!(path.exists() && !home.join("mods").join(names::NOW).exists());
    // but nobody sees the old name
    assert_eq!(r.loader().info(SIM).unwrap().name, names::NOW);
    assert_eq!(names::shown("Simulation++ is on. SIMULATION++"), "Real Baseball Overhaul is on. REAL BASEBALL OVERHAUL");
}

#[test]
fn a_set_leaves_mods_alone_that_came_after_it() {
    let r = Rig::new("setlater");
    r.loader().install("one").unwrap();
    r.loader().save_set("mine").unwrap();
    r.loader().uninstall("one").unwrap();
    r.add("late", &[("A/Z.BIN", "lateZ")]);
    r.add("rival", &[("A/X.BIN", "rivlX")]);
    for name in ["late", "rival"] { r.loader().install(name).unwrap(); }
    assert_eq!(r.loader().use_set("mine").unwrap(), Vec::<String>::new());
    // one that can't be on beside a mod of the set has to go; the other is not the set's business
    assert_eq!(["one", "late", "rival", "two"].map(|name| r.loader().mode(name).unwrap()), [Mode::On, Mode::On, Mode::Off, Mode::Off]);
    assert_eq!((r.read("X"), r.read("Z")), ("mod1X".into(), "lateZ".into()));
}
