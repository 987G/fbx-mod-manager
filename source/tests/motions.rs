//! The real motions: a made-up game folder with small files, and packs made here.
use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::PathBuf;

use md5::{Digest, Md5};
use ps5_mods::{Loader, Mode, port};
use serde_json::{Value, json};

const CORE: &str = "PS4/ANIMATION/MLBPITCHINGCORE.XBN";
const BBS: &str = "PS4/ANIMATION/PITCHERSTREAM.BBS";
const SLIDE: &str = "PITCHERSLIDE.XBN";
const SIM: &str = "Simulation++";

struct Rig(PathBuf);
impl Drop for Rig { fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); } }

fn md5(b: &[u8]) -> String { Md5::digest(b).iter().map(|x| format!("{x:02x}")).collect() }
fn core() -> Vec<u8> { (0..5_000_000u32).map(|i| (i * 7 + i / 251) as u8).collect() }
fn bbs() -> Vec<u8> { (0..900u32).flat_map(|i| i.to_le_bytes()).collect() }
/// Finished file: pieces of the original, what is new between and behind them.
fn new_core() -> Vec<u8> { let o = core(); [&o[..], &vec![9u8; 5_500_000], &o[100..2_000_000], b"end", &o[7..9]].concat() }
fn new_bbs() -> Vec<u8> { let o = bbs(); [b"many", &o[4..], b"more of them"].concat() }

fn pack() -> (Value, Vec<u8>) {
    let print = |b: &[u8]| json!({"size": b.len(), "md5": md5(b)});
    let head = json!({"version": "1", "part": "deliveries", "game": [25056, 26047], "files": [
        {"path": CORE, "original": print(&core()), "finished": print(&new_core()), "steps": [[0, 5_000_000], [-1, 5_500_000], [100, 1_999_900], [-1, 3], [7, 2]]},
        {"path": BBS, "original": print(&bbs()), "finished": print(&new_bbs()), "steps": [[-1, 4], [4, 3596], [-1, 12]]},
        {"path": SLIDE, "original": null, "finished": print(b"slide steps"), "steps": [[-1, 11]]}]});
    // the last one from the finished core file
    let mut head = head;
    head["files"][2]["finished"] = print(&[&new_core()[4_999_995..5_000_003], b"slide steps"].concat());
    head["files"][2]["from"] = json!(CORE);
    head["files"][2]["steps"] = json!([[4_999_995, 8], [-1, 11]]);
    (head, [&vec![9u8; 5_500_000][..], b"end", b"many", b"more of them", b"slide steps"].concat())
}
fn sort8(b: &[u8]) -> Vec<u8> {
    let rows = b.len() / 8;
    let at = |row: usize, n: usize| u16::from_le_bytes([b[row * 8 + 2 * n], b[row * 8 + 2 * n + 1]]);
    let less = |row: usize, n: usize| at(row, n).wrapping_sub(if row > 0 { at(row - 1, n) } else { 0 }).to_le_bytes();
    (0..8).flat_map(|k| (0..rows).map(move |row| less(row, k / 2)[k % 2])).chain(b[rows * 8..].iter().copied()).collect()
}
fn write_pack(mut head: Value, packed: &[u8]) -> Vec<u8> {
    let blocks: Vec<(Vec<u8>, usize)> = packed.chunks(4 << 20).enumerate().map(|(n, c)| (miniz_oxide::deflate::compress_to_vec_zlib(&if n % 2 == 1 { sort8(c) } else { c.to_vec() }, 6), c.len())).collect();
    head["blocks"] = json!(blocks.iter().enumerate().map(|(n, (b, raw))| (b.len(), raw, n % 2)).collect::<Vec<_>>());
    let text = head.to_string();
    [b"FBXMOT1\n", &(text.len() as u32).to_le_bytes()[..], text.as_bytes(), &blocks.iter().flat_map(|(b, _)| b.clone()).collect::<Vec<_>>()].concat()
}

impl Rig {
    fn new(name: &str) -> Self {
        let r = Rig(std::env::temp_dir().join(format!("ps5-motions-{}-{name}", std::process::id())));
        r.put("game/eboot.bin", b"e"); r.put("fbx/game/mlb26.exe", b"x"); r.put("fbx/FastballX.exe", b"f");
        r.put(&format!("game/{CORE}"), &core()); r.put(&format!("game/{BBS}"), &bbs());
        r.new_list();
        r.put("fbx/launcher.ini", format!("game_folder={}\r\n", r.0.join("game").display()).as_bytes());
        r.put("home/config.json", json!({"fastballx": r.0.join("fbx")}).to_string().as_bytes());
        let part = |id: &str| json!({"id": id, "group": "g", "name": id, "about": "a", "ready": true});
        r.put(&format!("home/mods/{SIM}/mod.json"), json!({"name": SIM, "version": "0.1", "description": "d", "groups": [{"id": "g", "name": "G"}], "parts": [part("speed"), part("deliveries")]}).to_string().as_bytes());
        r.put(&format!("home/mods/{SIM}/native/version.dll"), b"library");
        let (head, packed) = pack();
        r.put("pack", &write_pack(head, &packed));
        r
    }
    fn put(&self, path: &str, b: &[u8]) { let p = self.0.join(path); fs::create_dir_all(p.parent().unwrap()).unwrap(); fs::write(p, b).unwrap(); }
    fn get(&self, path: &str) -> Vec<u8> { fs::read(self.0.join(path)).unwrap_or_default() }
    fn loader(&self) -> Loader { Loader::new(&self.0.join("home")).unwrap() }
    /// As FastballX writes it.
    fn list_with(core: usize, bbs: usize) -> Vec<u8> { format!("A/X.BIN\x005\0\r{CORE}\0{core}\0\r{BBS}\0{bbs}\0\rZ\x001\0").into_bytes() }
    fn new_list(&self) { self.put("fbx/game/app0/FILELIST_PS5.BIN", &Self::list_with(5_000_000, 3600)); }
    fn list(&self) -> Vec<u8> { self.get("fbx/game/app0/FILELIST_PS5.BIN") }
    fn original(&self) -> bool {
        self.get(&format!("game/{CORE}")) == core() && self.get(&format!("game/{BBS}")) == bbs() && self.list() == Self::list_with(5_000_000, 3600)
            && !self.0.join("fbx/game/simpp/motions.txt").exists()
    }
    fn inside(&self) -> bool {
        self.get(&format!("game/{CORE}")) == new_core() && self.get(&format!("game/{BBS}")) == new_bbs() && self.list() == Self::list_with(new_core().len(), new_bbs().len())
            && self.marks() && self.get(&format!("fbx/game/simpp/{SLIDE}")) == [&new_core()[4_999_995..5_000_003], b"slide steps"].concat()
    }
    /// What the library is told, worked out here anew.
    fn marks(&self) -> bool {
        let fnv = |b: &[u8]| b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, x| (h ^ *x as u64).wrapping_mul(0x100_0000_01b3));
        let line = |path: &str, old: usize, b: &[u8]| {
            let four: Vec<String> = [0, b.len() / 3, b.len() / 3 * 2, b.len().saturating_sub(65536)].iter().map(|&a| format!("{a}:{:016x}", fnv(&b[a..(a + 65536).min(b.len())]))).collect();
            format!("{path}\t{old}\t{}\t{}\t{}\n", b.len(), md5(b), four.join("\t"))
        };
        let want = format!("motions 1\t1\n{}{}game\t25056\t26047\n", line(CORE, core().len(), &new_core()), line(BBS, bbs().len(), &new_bbs()));
        String::from_utf8(self.get("fbx/game/simpp/motions.txt")).unwrap() == want
    }
    fn act(&self, what: &str, body: Value) -> Result<Value, String> { port::act(&self.0.join("home"), what, body.to_string().as_bytes()).unwrap() }
    fn add(&self) -> Result<Value, String> { self.act("motions/add", json!({"path": self.0.join("pack")})) }
    fn state(&self) -> String { self.act("motions", json!({})).unwrap()["state"].as_str().unwrap().replace("other", "none") }
    fn part(&self, on: bool) -> Result<(), String> { self.loader().set_parts(SIM, &[("deliveries".to_string(), on)].into()).map(|_| ()) }
    /// Never the longer table beside the game's own clips, unless the list says that something is wrong.
    fn safe(&self) -> bool {
        let (table, clips) = (self.get(&format!("game/{BBS}")) == new_bbs(), self.get(&format!("game/{CORE}")) == new_core());
        clips || !table || self.list() != Self::list_with(core().len(), new_bbs().len())
    }
    fn no_leftovers(&self) {
        fn look(p: &std::path::Path) { for e in fs::read_dir(p).unwrap().flatten() { let n = e.file_name().to_string_lossy().to_string(); assert!(!n.ends_with(".ps5mod-new") && n != "motions.new", "{n}"); if e.path().is_dir() { look(&e.path()) } } }
        look(&self.0);
    }
}

#[test]
fn in_and_out_again() {
    let r = Rig::new("round");
    r.loader().install(SIM).unwrap();
    assert!(r.original() && r.state() == "none");
    let shown = r.add().unwrap();
    assert_eq!((shown["state"].as_str(), shown["version"].as_str()), (Some("in"), Some("1")));
    assert!(r.inside() && r.loader().mode(SIM) == Ok(Mode::On));
    r.no_leftovers();
    assert!(r.act("motions/progress", json!({})).unwrap()["done"].is_number()); // one line for the whole program, and other tests run beside this one
    r.loader().before_play().unwrap();
    // another part's switch leaves them, their own takes them out and in
    r.loader().set_parts(SIM, &[("speed".to_string(), false)].into()).unwrap();
    assert!(r.inside());
    r.part(false).unwrap();
    assert!(r.original() && r.state() == "there" && r.loader().mode(SIM) == Ok(Mode::On));
    r.part(true).unwrap();
    assert!(r.inside());
    // ALL OFF is the game as it was; ALL ON brings them back
    r.loader().all_off().unwrap();
    assert!(r.original() && !r.0.join("fbx/game/simpp").exists() && !r.0.join("fbx/game/version.dll").exists());
    r.loader().all_on().unwrap();
    assert!(r.inside());
    // twice is once
    r.add().unwrap();
    assert!(r.inside());
    r.act("motions/remove", json!({})).unwrap();
    assert!(r.original() && r.state() == "none" && !r.0.join("home/motions").exists() && r.loader().mode(SIM) == Ok(Mode::On));
    r.no_leftovers();
}

#[test]
fn built_while_everything_is_off() {
    let r = Rig::new("off");
    assert_eq!(r.add().unwrap()["state"], "there");
    assert!(r.original());
    r.loader().install(SIM).unwrap();
    assert!(r.inside());
}

#[test]
fn a_new_list_after_an_update_of_fastballx() {
    let r = Rig::new("update");
    r.loader().install(SIM).unwrap();
    r.add().unwrap();
    r.new_list();
    port::start(&r.0.join("home")); // the manager is opened
    assert!(r.inside());
    r.new_list();
    r.loader().before_play().unwrap(); // or stays open, and PLAY is pressed
    assert!(r.inside() && r.loader().mode(SIM) == Ok(Mode::On));
    // ALL OFF straight after the update
    r.new_list();
    r.loader().all_off().unwrap();
    assert!(r.original());
    // a list that says something else is nobody's to mend
    r.loader().install(SIM).unwrap();
    r.put("fbx/game/app0/FILELIST_PS5.BIN", &Rig::list_with(77, 78));
    assert_eq!(r.loader().mend_list(), Ok(0));
    assert!(r.loader().before_play().is_err());
    // the game runs: nothing is touched
    r.new_list();
    let game = OpenOptions::new().read(true).share_mode(1).open(r.0.join("fbx/game/mlb26.exe")).unwrap();
    assert!(r.loader().mend_list().unwrap_err().contains("running"));
    drop(game);
    r.loader().mend_list().unwrap();
    assert!(r.inside());
}

#[test]
fn broken_off_at_every_step() {
    for (n, path) in [format!("game/{CORE}"), format!("game/{BBS}"), "fbx/game/app0/FILELIST_PS5.BIN".to_string()].iter().enumerate() {
        let r = Rig::new(&format!("cut{n}"));
        r.loader().install(SIM).unwrap();
        r.part(false).unwrap();
        r.add().unwrap();
        // held by another program: it can be read, not replaced
        let held = || OpenOptions::new().read(true).share_mode(1).open(r.0.join(path)).unwrap();
        let file = held();
        assert!(r.part(true).is_err(), "{path}");
        assert!(r.safe(), "going in, {path}");
        drop(file);
        r.part(true).unwrap();
        assert!(r.inside(), "after {path}");
        let file = held();
        assert!(r.part(false).is_err(), "{path}");
        assert!(r.safe(), "going out, {path}");
        drop(file);
        r.part(false).unwrap();
        assert!(r.original(), "after {path}");
        r.part(true).unwrap();
        let file = held();
        assert!(r.loader().all_off().is_err());
        assert!(r.safe());
        drop(file);
        r.loader().all_off().unwrap();
        assert!(r.original());
        r.no_leftovers();
    }
}

#[test]
fn what_is_refused_changes_nothing() {
    let r = Rig::new("no");
    r.loader().install(SIM).unwrap();
    let refused = |bytes: &[u8], says: &str| {
        r.put("pack", bytes);
        let e = r.add().unwrap_err();
        assert!(e.contains(says), "{e}");
        assert!(r.original() && r.state() == "none" && r.loader().mode(SIM) == Ok(Mode::On));
        r.no_leftovers();
    };
    let (head, packed) = pack();
    let good = write_pack(head.clone(), &packed);
    refused(b"", "not whole");
    refused(b"PK\x03\x04 some other file, long enough", "not whole");
    refused(&good[..good.len() - 9], "not whole");
    refused(&good[..40], "not whole");
    let mut spoiled = packed.clone();
    spoiled[5] ^= 1;
    refused(&write_pack(head.clone(), &spoiled), "came out wrong");
    let mut elsewhere = head.clone();
    elsewhere["files"][0]["path"] = json!("PS4/ANIMATION/../../X.XBN");
    refused(&write_pack(elsewhere, &packed), "not whole");
    let mut huge = head.clone();
    huge["files"][2]["finished"]["size"] = json!(1u64 << 60);
    huge["files"][2]["steps"] = json!([[-1, 1u64 << 60]]);
    refused(&write_pack(huge, &packed), "not whole");
    let game = OpenOptions::new().read(true).share_mode(1).open(r.0.join("fbx/game/mlb26.exe")).unwrap();
    refused(&good, "running");
    drop(game);
    // somebody put another file in by hand
    let mut other = bbs();
    other.push(1);
    r.put(&format!("game/{BBS}"), &other);
    r.put("pack", &good);
    let e = r.add().unwrap_err();
    assert!(e.contains("PITCHERSTREAM.BBS") && e.contains("Nothing was changed"), "{e}");
    assert_eq!((r.get(&format!("game/{BBS}")), r.get(&format!("game/{CORE}")) == core()), (other, true));
}

#[test]
fn changed_since_by_somebody_else() {
    let r = Rig::new("foreign");
    r.loader().install(SIM).unwrap();
    r.add().unwrap();
    r.put(&format!("game/{BBS}"), b"something else");
    r.new_list();
    assert_eq!(r.loader().mode(SIM), Ok(Mode::Foreign));
    assert!(r.loader().before_play().is_err() && r.loader().uninstall(SIM).is_err());
    assert_eq!(r.get(&format!("game/{BBS}")), b"something else");
}

#[test]
fn cut_off_while_building() {
    let r = Rig::new("cutbuild");
    r.loader().install(SIM).unwrap();
    r.add().unwrap();
    r.put("home/motions.new/PS4/ANIMATION/MLBPITCHINGCORE.XBN", b"half");
    port::start(&r.0.join("home"));
    assert!(r.inside() && !r.0.join("home/motions.new").exists());
    // gone between taking the parts out and putting them in: the game is as it was made, nothing half
    r.loader().uninstall(SIM).unwrap();
    assert!(r.original());
    assert_eq!(r.act("motions/is", json!({"path": r.0.join("pack")})).unwrap()["yes"], true);
    assert_eq!(r.act("motions/is", json!({"path": r.0.join("home/config.json")})).unwrap()["yes"], false);
    assert_eq!(r.act("motions/is", json!({"path": r.0.join("nothing")})).unwrap()["yes"], false);
}

#[test]
fn marks_for_motions_from_before_them() {
    let r = Rig::new("marks");
    let marks = r.0.join("fbx/game/simpp/motions.txt");
    let start = || port::start(&r.0.join("home"));
    r.loader().install(SIM).unwrap();
    start();
    assert!(!marks.exists(), "no motions, no marks");
    r.add().unwrap();
    fs::remove_file(&marks).unwrap();
    start();
    assert!(r.inside());
    // not for files that are not ours any more
    fs::remove_file(&marks).unwrap();
    r.put(&format!("game/{BBS}"), b"something else");
    start();
    assert!(!marks.exists());
}

#[test]
fn somebody_elses_files_are_named() {
    let r = Rig::new("other");
    let shown = r.act("motions", json!({})).unwrap();
    assert_eq!(shown["state"], "other");
    assert!(shown["problem"].as_str().unwrap().contains("put those back first"));
}

const NAMES: &str = "FRONTEND/CREATEPLAYER/CREATEPLAYERANIMDEFNS.XML";
const OLD_NAMES: &[u8] = b"<a>\n<b/>\n</a>\n";
const NEW_NAMES: &[u8] = b"<a>\n<b/>\n<ours/>\n</a>\n";
/// The small pack that the manager brings, for the made-up motions of these tests.
fn names_pack(table: &str) -> Vec<u8> {
    let print = |b: &[u8]| json!({"size": b.len(), "md5": md5(b)});
    write_pack(json!({"version": "1", "part": "deliveries", "table": table, "files": [{"path": NAMES, "original": print(OLD_NAMES), "finished": print(NEW_NAMES), "steps": [[0, 9], [-1, 8], [9, 5]]}]}), b"<ours/>\n")
}
impl Rig {
    fn with_names(name: &str) -> Self {
        let r = Rig::new(name);
        r.put(&format!("game/{NAMES}"), OLD_NAMES);
        r.put("fbx/game/app0/FILELIST_PS5.BIN", &Self::names_list(5_000_000, 3600, OLD_NAMES.len()));
        r
    }
    fn names_list(core: usize, bbs: usize, names: usize) -> Vec<u8> { [Self::list_with(core, bbs), format!("\r{NAMES}\0{names}\0").into_bytes()].concat() }
    /// Whether everything is in, or out, the names too or not.
    fn stands(&self, inside: bool, names: bool) -> bool {
        let (core, bbs) = if inside { (new_core(), new_bbs()) } else { (core(), bbs()) };
        let xml = if names { NEW_NAMES } else { OLD_NAMES };
        self.get(&format!("game/{CORE}")) == core && self.get(&format!("game/{BBS}")) == bbs && self.get(&format!("game/{NAMES}")) == xml
            && self.list() == Self::names_list(core.len(), bbs.len(), xml.len()) && (!inside || self.marks())
    }
    fn complete(&self) -> Result<(), String> { self.loader().complete_names_from(&names_pack(&md5(&new_bbs()))) }
}

#[test]
fn names_for_motions_that_are_in_already() {
    let r = Rig::with_names("names");
    r.loader().install(SIM).unwrap();
    r.complete().unwrap();
    assert!(r.stands(false, false), "no motions, no names");
    r.add().unwrap();
    assert!(r.stands(true, false), "the made-up motions are not those the names in the manager belong to");
    r.loader().complete_names_from(&names_pack(&md5(b"others"))).unwrap();
    assert!(r.stands(true, false));
    r.complete().unwrap();
    assert!(r.stands(true, true) && r.loader().mode(SIM) == Ok(Mode::On) && r.state() == "in");
    r.complete().unwrap();
    r.loader().before_play().unwrap();
    assert!(r.stands(true, true));
    // they go in and out with the rest
    r.part(false).unwrap();
    assert!(r.stands(false, false) && r.loader().mode(SIM) == Ok(Mode::On));
    r.part(true).unwrap();
    assert!(r.stands(true, true));
    // a new list of FastballX
    r.put("fbx/game/app0/FILELIST_PS5.BIN", &Rig::names_list(5_000_000, 3600, OLD_NAMES.len()));
    port::start(&r.0.join("home"));
    assert!(r.stands(true, true));
    r.loader().all_off().unwrap();
    assert!(r.stands(false, false));
    r.loader().all_on().unwrap();
    assert!(r.stands(true, true));
    r.act("motions/remove", json!({})).unwrap();
    assert!(r.stands(false, false) && !r.0.join("home/motions").exists());
    r.no_leftovers();
}

#[test]
fn names_while_off_or_running_or_broken_off() {
    let r = Rig::with_names("names2");
    r.add().unwrap();
    r.complete().unwrap();
    assert!(r.stands(false, false) && r.state() == "there");
    r.loader().install(SIM).unwrap();
    assert!(r.stands(true, true));

    let r = Rig::with_names("names3");
    r.loader().install(SIM).unwrap();
    r.add().unwrap();
    let game = OpenOptions::new().read(true).share_mode(1).open(r.0.join("fbx/game/mlb26.exe")).unwrap();
    r.complete().unwrap();
    assert!(r.stands(true, false) && r.loader().mode(SIM) == Ok(Mode::On), "the game runs: later");
    drop(game);
    for path in [format!("game/{NAMES}"), "fbx/game/app0/FILELIST_PS5.BIN".to_string()] {
        let r = Rig::with_names("names4");
        r.loader().install(SIM).unwrap();
        r.add().unwrap();
        let file = OpenOptions::new().read(true).share_mode(1).open(r.0.join(&path)).unwrap();
        assert!(r.complete().is_err(), "{path}");
        assert!(r.stands(true, false) && r.loader().mode(SIM) == Ok(Mode::On), "{path}");
        r.loader().before_play().unwrap();
        r.no_leftovers();
        drop(file);
        r.complete().unwrap();
        assert!(r.stands(true, true), "after {path}");
        r.loader().all_off().unwrap();
        assert!(r.stands(false, false));
        r.no_leftovers();
    }
}

#[test]
fn motions_go_without_the_names_when_the_list_is_somebody_elses() {
    let r = Rig::with_names("names5");
    r.loader().install(SIM).unwrap();
    r.add().unwrap();
    r.put(&format!("game/{NAMES}"), b"another one");
    r.complete().unwrap();
    assert_eq!((r.get(&format!("game/{NAMES}")), r.loader().mode(SIM)), (b"another one".to_vec(), Ok(Mode::On)));
    r.loader().before_play().unwrap();
    r.loader().all_off().unwrap();
    assert_eq!((r.get(&format!("game/{NAMES}")), r.get(&format!("game/{CORE}")) == core()), (b"another one".to_vec(), true));
    r.no_leftovers();
}

#[test]
fn a_pack_may_bring_the_names_itself() {
    let r = Rig::with_names("names6");
    let (mut head, packed) = pack();
    let print = |b: &[u8]| json!({"size": b.len(), "md5": md5(b)});
    head["files"].as_array_mut().unwrap().push(json!({"path": NAMES, "original": print(OLD_NAMES), "finished": print(NEW_NAMES), "steps": [[0, 9], [-1, 8], [9, 5]]}));
    r.put("pack", &write_pack(head, &[&packed[..], b"<ours/>\n"].concat()));
    r.loader().install(SIM).unwrap();
    r.add().unwrap();
    assert!(r.stands(true, true));
    r.complete().unwrap();
    r.loader().all_off().unwrap();
    assert!(r.stands(false, false));
    // the names alone are no pack
    r.put("pack", &names_pack(&md5(&new_bbs())));
    assert!(r.add().unwrap_err().contains("not whole"));
}

#[test]
fn a_newer_library_in_the_mods_folder() {
    let r = Rig::with_names("newer");
    let (dll, diary) = ("fbx/game/version.dll", r.0.join("fbx/game/simpp/status.txt"));
    let renew = || r.act("library/renew", json!({}));
    assert_eq!(renew().unwrap()["renewed"], false);
    r.loader().install(SIM).unwrap();
    r.add().unwrap();
    r.complete().unwrap();
    r.loader().set_parts(SIM, &[("speed".to_string(), false)].into()).unwrap();
    assert_eq!(renew().unwrap()["renewed"], false);
    r.put(&format!("home/mods/{SIM}/native/version.dll"), b"newer library");
    let mut doc: Value = serde_json::from_slice(&r.get(&format!("home/mods/{SIM}/mod.json"))).unwrap();
    doc["version"] = json!("0.1.1");
    r.put(&format!("home/mods/{SIM}/mod.json"), doc.to_string().as_bytes());
    let game = OpenOptions::new().read(true).share_mode(1).open(r.0.join("fbx/game/mlb26.exe")).unwrap();
    assert!(renew().unwrap_err().contains("running"));
    assert_eq!(r.get(dll), b"library");
    drop(game);
    assert_eq!(renew().unwrap()["renewed"], true);
    assert_eq!(r.get(dll), b"newer library");
    assert!(r.stands(true, true) && r.loader().mode(SIM) == Ok(Mode::On));
    let speed = |r: &Rig| String::from_utf8(r.get("fbx/game/simulation.ini")).unwrap().contains("speed=0");
    assert!(speed(&r), "the wishes stay");
    assert_eq!(renew().unwrap()["renewed"], false);
    // what the library writes goes with it, and one that is off stays off
    fs::write(&diary, b"simpp 1").unwrap();
    r.loader().all_off().unwrap();
    assert!(!diary.parent().unwrap().exists() && r.stands(false, false));
    r.put(&format!("home/mods/{SIM}/native/version.dll"), b"newest");
    assert_eq!(renew().unwrap()["renewed"], false);
    assert!(r.get(dll).is_empty());
    r.no_leftovers();
}

#[test]
fn the_first_pack_and_another_update_file_are_refused() {
    let r = Rig::with_names("faulty");
    r.loader().install(SIM).unwrap();
    let (mut head, packed) = pack();
    r.put("pack", &write_pack(head.clone(), &packed));
    head["files"][1]["finished"]["md5"] = json!("0dae628817cd64f23e2919c95bc578ef");
    let good = r.get("pack");
    r.put("pack", &write_pack(head, &packed));
    let e = r.add().unwrap_err();
    assert!(e.contains("some pitchers never throw") && e.contains("Nothing was changed"), "{e}");
    assert!(r.stands(false, false) && r.state() == "none");
    r.put("pack", &good);
    r.put("game/PS4/ANIMATION/MLBPITCHINGCORE_PATCH.XBN", b"another one");
    assert!(r.add().unwrap_err().contains("PATCH"));
    assert!(r.stands(false, false) && r.state() == "none");
    fs::remove_file(r.0.join("game/PS4/ANIMATION/MLBPITCHINGCORE_PATCH.XBN")).unwrap();
    // without the names the page says so, with them nothing
    let shown = r.add().unwrap();
    assert!(shown["state"] == "in" && shown["problem"].as_str().unwrap().contains("player editor"));
    r.complete().unwrap();
    assert_eq!(r.act("motions", json!({})).unwrap()["problem"], Value::Null);
    // one that is built already is named too
    let list = String::from_utf8(r.get("home/motions/motions.json")).unwrap().replace(&md5(&new_bbs()), "0dae628817cd64f23e2919c95bc578ef");
    r.put("home/motions/motions.json", list.as_bytes());
    assert!(r.act("motions", json!({})).unwrap()["problem"].as_str().unwrap().contains("Download the new one"));
}

#[test]
fn a_half_copy_goes_with_all_off() {
    let r = Rig::with_names("half");
    r.loader().install(SIM).unwrap();
    r.add().unwrap();
    for path in [CORE, BBS] { r.put(&format!("game/{path}.ps5mod-new"), b"half"); }
    r.loader().all_off().unwrap();
    assert!(r.stands(false, false));
    r.no_leftovers();
    r.put(&format!("game/{CORE}.ps5mod-new"), b"half");
    r.loader().all_off().unwrap(); // when everything is off already
    r.no_leftovers();
}

// ---- a mod of files only, with files of another size

const TEX: &str = "PS5/LIVECONTENT/LIVE.TEX";
const ITEMS: &str = "FRONTEND/RTTS/INVENTORYDATA.XML";
const SAME: &str = "FRONTEND/EQUIPMENT/MLBEQUIPMENT.JSON";
const GEAR: &str = "All equipment";
fn old_tex() -> Vec<u8> { (0..700_000u32).map(|i| (i * 11 + i / 97) as u8).collect() }
fn new_tex() -> Vec<u8> { [&old_tex()[..], b"ours behind it"].concat() }
impl Rig {
    fn with_gear(name: &str) -> Self {
        let r = Rig::new(name);
        for (rel, old, new) in [(TEX, old_tex(), new_tex()), (ITEMS, b"<items/>".to_vec(), b"<items><a/></items>".to_vec()), (SAME, b"{12}".to_vec(), b"{34}".to_vec())] {
            r.put(&format!("game/{rel}"), &old);
            r.put(&format!("home/mods/{GEAR}/files/{rel}"), &new);
        }
        r.put(&format!("home/mods/{GEAR}/mod.json"), json!({"name": GEAR, "version": "1", "description": "d"}).to_string().as_bytes());
        r.put("fbx/game/app0/FILELIST_PS5.BIN", &Self::gear_list((5_000_000, 3600), false));
        r
    }
    fn gear_list(motions: (usize, usize), gear: bool) -> Vec<u8> {
        let (tex, items) = if gear { (new_tex().len(), 19) } else { (old_tex().len(), 8) };
        [Self::list_with(motions.0, motions.1), format!("\r{ITEMS}\0{items}\0\r{SAME}\x004\0\r{TEX}\0{tex}\0").into_bytes()].concat()
    }
    fn gear(&self, gear: bool, motions: bool) -> bool {
        let sizes = if motions { (new_core().len(), new_bbs().len()) } else { (core().len(), bbs().len()) };
        let (tex, items, same) = if gear { (new_tex(), &b"<items><a/></items>"[..], b"{34}") } else { (old_tex(), &b"<items/>"[..], b"{12}") };
        self.get(&format!("game/{TEX}")) == tex && self.get(&format!("game/{ITEMS}")) == items && self.get(&format!("game/{SAME}")) == same
            && self.list() == Self::gear_list(sizes, gear) && self.get(&format!("game/{CORE}")).len() == sizes.0 && (!motions || self.marks())
    }
    fn mode(&self, name: &str) -> Mode { self.loader().mode(name).unwrap() }
}

#[test]
fn files_of_another_size_without_a_library() {
    let r = Rig::with_gear("gear");
    assert_eq!((r.mode(GEAR), r.loader().install(GEAR)), (Mode::Off, Ok(3)));
    assert!(r.gear(true, false) && r.mode(GEAR) == Mode::On);
    assert_eq!(r.loader().install(GEAR), Ok(0));
    r.loader().before_play().unwrap();
    assert_eq!(r.loader().uninstall(GEAR), Ok(3));
    assert!(r.gear(false, false) && r.mode(GEAR) == Mode::Off);
    r.no_leftovers();
    // looking does not read the large file
    r.loader().install(GEAR).unwrap();
    let held = OpenOptions::new().read(true).share_mode(0).open(r.0.join(format!("game/{TEX}"))).unwrap();
    assert_eq!((r.mode(GEAR), r.loader().before_play()), (Mode::On, Ok(())));
    drop(held);
    // a new list of FastballX: at the manager's start, or before PLAY
    r.put("fbx/game/app0/FILELIST_PS5.BIN", &Rig::gear_list((5_000_000, 3600), false));
    assert_eq!(r.mode(GEAR), Mode::Partly);
    port::start(&r.0.join("home"));
    assert!(r.gear(true, false) && r.mode(GEAR) == Mode::On);
    r.put("fbx/game/app0/FILELIST_PS5.BIN", &Rig::gear_list((5_000_000, 3600), false));
    r.loader().before_play().unwrap();
    assert!(r.gear(true, false));
    // straight off after such an update
    r.put("fbx/game/app0/FILELIST_PS5.BIN", &Rig::gear_list((5_000_000, 3600), false));
    r.loader().all_off().unwrap();
    assert!(r.gear(false, false));
}

#[test]
fn beside_the_motions() {
    let r = Rig::with_gear("gearboth");
    r.loader().install(SIM).unwrap();
    r.add().unwrap();
    assert!(r.gear(false, true));
    r.loader().install(GEAR).unwrap();
    assert!(r.gear(true, true) && r.mode(SIM) == Mode::On && r.mode(GEAR) == Mode::On, "the marks of the motions stay");
    assert_eq!(r.get("home/originals/native/FILELIST_PS5.BIN"), Rig::gear_list((5_000_000, 3600), false), "the kept list is FastballX's own");
    r.loader().before_play().unwrap();
    r.part(false).unwrap();
    assert!(r.gear(true, false) && r.mode(GEAR) == Mode::On);
    r.part(true).unwrap();
    assert!(r.gear(true, true));
    r.put("fbx/game/app0/FILELIST_PS5.BIN", &Rig::gear_list((5_000_000, 3600), false));
    r.loader().before_play().unwrap();
    assert!(r.gear(true, true));
    r.loader().uninstall(GEAR).unwrap();
    assert!(r.gear(false, true) && r.mode(SIM) == Mode::On);
    r.loader().all_on().unwrap();
    assert!(r.gear(true, true));
    r.loader().all_off().unwrap();
    assert!(r.gear(false, false));
    r.no_leftovers();
}

#[test]
fn gear_broken_off_at_every_step() {
    for (n, path) in [format!("game/{TEX}"), format!("game/{ITEMS}"), format!("game/{SAME}"), "fbx/game/app0/FILELIST_PS5.BIN".to_string()].iter().enumerate() {
        let r = Rig::with_gear(&format!("gearcut{n}"));
        let held = || OpenOptions::new().read(true).share_mode(1).open(r.0.join(path)).unwrap();
        let file = held();
        assert!(r.loader().install(GEAR).is_err(), "{path}");
        assert!(r.mode(GEAR) == Mode::Partly && r.loader().before_play().is_err(), "{path}");
        drop(file);
        r.loader().all_off().unwrap();
        assert!(r.gear(false, false), "in, then off, {path}");
        r.loader().install(GEAR).unwrap();
        let file = held();
        assert!(r.loader().uninstall(GEAR).is_err(), "{path}");
        assert!(r.loader().before_play().is_err(), "{path}");
        drop(file);
        r.loader().uninstall(GEAR).unwrap();
        assert!(r.gear(false, false), "out, {path}");
        r.no_leftovers();
    }
}

#[test]
fn gear_and_somebody_elses_files() {
    let r = Rig::with_gear("gearother");
    r.loader().install(GEAR).unwrap();
    r.put(&format!("game/{TEX}"), b"another one");
    assert_eq!(r.mode(GEAR), Mode::Foreign);
    assert!(r.loader().before_play().is_err() && r.loader().uninstall(GEAR).is_err());
    assert_eq!(r.get(&format!("game/{TEX}")), b"another one");
    // a list that does not know the file
    let r = Rig::with_gear("gearlist");
    r.new_list();
    assert!(r.loader().install(GEAR).unwrap_err().contains("does not have it"));
    assert_eq!((r.get(&format!("game/{TEX}")) == old_tex(), r.mode(GEAR)), (true, Mode::Off));
    r.no_leftovers();
    // the game runs
    let r = Rig::with_gear("gearruns");
    let game = OpenOptions::new().read(true).share_mode(1).open(r.0.join("fbx/game/mlb26.exe")).unwrap();
    assert!(r.loader().install(GEAR).unwrap_err().contains("running"));
    drop(game);
    assert!(r.gear(false, false));
}

#[test]
fn a_mod_says_what_it_was_made_for_and_what_to_ask() {
    let r = Rig::with_gear("gearmade");
    let doc = |md5: String| json!({"name": GEAR, "version": "1", "description": "d", "ask_off": "Really?", "originals": {TEX: md5}}).to_string();
    r.put(&format!("home/mods/{GEAR}/mod.json"), doc(md5(b"another version of the game")).as_bytes());
    assert!(r.loader().install(GEAR).unwrap_err().contains("neither the original"));
    assert!(r.gear(false, false) && r.mode(GEAR) == Mode::Off);
    r.no_leftovers();
    r.put(&format!("home/mods/{GEAR}/mod.json"), doc(md5(&old_tex())).as_bytes());
    r.loader().install(GEAR).unwrap();
    assert!(r.gear(true, false));
    assert_eq!(r.loader().info(GEAR).unwrap().ask_off.as_deref(), Some("Really?"));
}

// ---- the second hold on the game's own files

impl Rig {
    fn hold(&self) -> std::path::PathBuf { self.0.join("game - original files, do not delete (FBX Mod Manager)") }
    /// Everything is on; then the player deletes the manager's folder and unpacks a new one.
    fn deleted_folder(name: &str) -> Self {
        let r = Rig::with_gear(name);
        r.loader().install(SIM).unwrap();
        r.add().unwrap();
        r.loader().install(GEAR).unwrap();
        assert!(r.gear(true, true));
        r.unpack_anew();
        r
    }
    fn unpack_anew(&self) {
        let (home, new) = (self.0.join("home"), self.0.join("home new"));
        fn copy(from: &std::path::Path, to: &std::path::Path) {
            fs::create_dir_all(to).unwrap();
            for e in fs::read_dir(from).unwrap().flatten() { let to = to.join(e.file_name()); if e.path().is_dir() { copy(&e.path(), &to) } else { fs::copy(e.path(), &to).unwrap(); } }
        }
        copy(&home.join("mods"), &new.join("mods"));
        fs::copy(home.join("config.json"), new.join("config.json")).unwrap();
        fs::remove_dir_all(&home).unwrap();
        fs::rename(&new, &home).unwrap();
        fs::remove_file(self.0.join("fbx/game/version.dll")).unwrap();
    }
    fn left(&self) -> Result<Value, String> { self.act("manager/left", json!({})) }
}

#[test]
fn a_new_manager_puts_the_game_right() {
    let r = Rig::deleted_folder("holdnew");
    assert!(r.hold().join(TEX).is_file() && r.hold().join(CORE).is_file() && r.gear(true, true));
    assert_eq!(r.left().unwrap()["said"].as_array().unwrap().len(), 1);
    assert!(r.gear(false, false) && !r.hold().exists() && !r.0.join("fbx/game/simpp/motions.txt").exists());
    r.no_leftovers();
    assert_eq!(r.left().unwrap()["said"].as_array().unwrap().len(), 0, "said once");
    // and everything can go in again
    r.loader().install(SIM).unwrap();
    r.add().unwrap();
    r.loader().install(GEAR).unwrap();
    assert!(r.gear(true, true));
    r.loader().all_off().unwrap();
    assert!(r.gear(false, false) && !r.hold().exists(), "off leaves nothing beside the game");
}

#[test]
fn all_off_in_a_new_manager_does_it_too() {
    let r = Rig::deleted_folder("holdoff");
    r.loader().all_off().unwrap();
    assert!(r.gear(false, false) && !r.hold().exists());
}

#[test]
fn a_file_of_somebody_else_stays() {
    let r = Rig::deleted_folder("holdother");
    r.put(&format!("game/{TEX}"), b"another one");
    r.left().unwrap();
    assert_eq!(r.get(&format!("game/{TEX}")), b"another one");
    assert!(r.get(&format!("game/{ITEMS}")) == b"<items/>" && r.get(&format!("game/{CORE}")) == core());
    assert_eq!(r.get(r.hold().join(TEX).strip_prefix(&r.0).unwrap().to_str().unwrap()), old_tex(), "its original is still held");
}

#[test]
fn a_damaged_hold_changes_nothing() {
    let r = Rig::deleted_folder("holdbad");
    fs::write(r.hold().join(TEX), b"broken").unwrap();
    assert!(r.left().unwrap_err().contains("Nothing was changed"));
    assert!(r.gear(true, true));
}

#[test]
fn putting_right_is_cut_off() {
    for (n, rel) in [TEX, ITEMS, CORE, BBS].iter().enumerate() {
        let r = Rig::deleted_folder(&format!("holdcut{n}"));
        let held = OpenOptions::new().read(true).share_mode(1).open(r.0.join(format!("game/{rel}"))).unwrap();
        assert!(r.left().is_err(), "{rel}");
        drop(held);
        port::start(&r.0.join("home")); // the next start goes on with it
        assert!(r.gear(false, false), "{rel}");
        r.no_leftovers();
    }
}

#[test]
fn what_went_in_before_there_was_a_hold() {
    let r = Rig::with_gear("holdold");
    r.loader().install(SIM).unwrap();
    r.add().unwrap();
    r.loader().install(GEAR).unwrap();
    fs::remove_dir_all(r.hold()).unwrap(); // as an older manager left it
    port::start(&r.0.join("home"));
    assert!(r.hold().join(TEX).is_file() && r.hold().join(CORE).is_file() && r.gear(true, true) && r.mode(GEAR) == Mode::On);
    r.unpack_anew();
    r.left().unwrap();
    assert!(r.gear(false, false));
    // no hold and no folder: the game is left as it is
    let r = Rig::deleted_folder("holdnone");
    fs::remove_dir_all(r.hold()).unwrap();
    r.left().unwrap();
    assert!(r.gear(true, true));
}

#[test]
fn a_hold_that_cannot_be_made_stops_nothing() {
    let r = Rig::with_gear("holdnot");
    fs::write(r.hold(), b"a file where the folder should be").unwrap();
    r.loader().install(GEAR).unwrap();
    assert!(r.gear(true, false));
    r.loader().uninstall(GEAR).unwrap();
    assert!(r.gear(false, false));
}

#[test]
fn a_copy_where_no_link_can_be_made() {
    let r = Rig::with_gear("holdcopy");
    r.loader().install(SIM).unwrap();
    r.add().unwrap();
    r.loader().install(GEAR).unwrap();
    assert!(r.loader().hold_missing().is_empty() && r.act("hold/copy", json!({})) == Ok(json!({"files": 0})));
    // as after an update with the manager on another drive: everything is on, and nothing is held
    fs::remove_dir_all(r.hold()).unwrap();
    assert_eq!(r.act("hold/missing", json!({})), Ok(json!({"files": 5})));
    // cut off at the second file: the first one counts, and the next start goes on
    fs::create_dir_all(r.hold().join(TEX)).unwrap(); // a folder in the way
    assert!(r.act("hold/copy", json!({})).is_err());
    fs::remove_dir(r.hold().join(TEX)).unwrap();
    assert!(r.loader().hold_missing().len() < 5);
    r.act("hold/copy", json!({})).unwrap();
    assert!(r.loader().hold_missing().is_empty() && r.gear(true, true));
    r.no_leftovers();
    // a damaged safety copy is never held for good
    fs::remove_dir_all(r.hold()).unwrap();
    r.put(&format!("home/originals/{TEX}"), b"broken");
    assert!(r.act("hold/copy", json!({})).unwrap_err().contains("damaged") && !r.hold().join(TEX).exists());
    r.put(&format!("home/originals/{TEX}"), &old_tex());
    r.act("hold/copy", json!({})).unwrap();
    r.unpack_anew();
    r.left().unwrap();
    assert!(r.gear(false, false) && !r.hold().exists());
}
