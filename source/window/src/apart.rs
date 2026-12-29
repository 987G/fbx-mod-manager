//! The player's songs. They are played by a part of Simulation++'s library, but songs are no simulation: nobody sees that
//! part or has to switch it. A song is picked: it is on. None is: it is off. Without Simulation++ the library is in the game
//! with only this part on, and what was on in the other parts waits in one small file. One switch on the page MUSIC+ turns them all off, and so
//! does ALL OFF, so that the game is exactly as it was. The core knows nothing of this: it sees parts, as before.
use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use ps5_mods::{Loader, Mode, Res};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::text;

const FILE: &str = "apart.json";
/// Whether the player's songs are switched off.
const SWITCH: &str = "songs.json";

/// What comes back when the rest of the mod is switched on again.
#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Debug)]
struct Waiting { parts: BTreeMap<String, bool>, #[serde(default)] roster: Option<String> }

fn waiting(home: &Path, id: &str) -> Option<Waiting> {
    let all: BTreeMap<String, Waiting> = serde_json::from_slice(&fs::read(home.join(FILE)).ok()?).ok()?;
    all.get(id).cloned()
}
fn wait(home: &Path, id: &str, what: Option<Waiting>) -> Res<()> {
    let path = home.join(FILE);
    let mut all: BTreeMap<String, Waiting> = fs::read(&path).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    match what { Some(w) => { all.insert(id.into(), w); } None => if all.remove(id).is_none() { return Ok(()) } }
    if all.is_empty() { return fs::remove_file(&path).map_err(|e| format!("Could not remove {}: {e}", path.display())) }
    // first beside it: a file cut off half way must not be read
    let new = home.join("apart.new");
    fs::write(&new, serde_json::to_vec_pretty(&all).map_err(|e| e.to_string())?).and_then(|()| fs::rename(&new, &path)).map_err(|e| format!("Could not write {}: {e}", path.display()))
}

struct Part { id: String, name: String, needs: Vec<String>, on: bool }
/// A mod with such a part, as it is now.
struct Now { own: String, rest: Vec<Part>, library: bool, own_on: bool }
impl Now {
    fn rest_on(&self) -> bool { self.library && self.rest.iter().any(|p| p.on) }
    fn alone(&self) -> bool { self.library && self.own_on && !self.rest_on() }
    fn wishes(&self) -> BTreeMap<String, bool> { self.rest.iter().map(|p| (p.id.clone(), p.on)).collect() }
    fn all(&self, on: bool) -> BTreeMap<String, bool> { self.rest.iter().map(|p| (p.id.clone(), on)).collect() }
}
/// The part of its own in this mod, if it has one that is ready.
fn own_part(home: &Path, id: &str) -> Option<String> {
    let doc: Value = serde_json::from_str(fs::read_to_string(home.join("mods").join(id).join("mod.json")).ok()?.trim_start_matches('\u{feff}')).ok()?;
    // the mark, or the id it had before there was one
    doc["parts"].as_array()?.iter().find(|p| (p["own"] == true || p["id"] == "music") && p["ready"] == true).map(|p| text(p, "id").to_string())
}
fn now(loader: &Loader, home: &Path, id: &str) -> Res<Option<Now>> {
    let Some(own) = own_part(home, id) else { return Ok(None) };
    let Some((_, parts)) = loader.show_parts(id)? else { return Ok(None) };
    let library = loader.mode(id).is_ok_and(|m| m != Mode::Off);
    let own_on = parts.iter().any(|p| p.part.id == own && p.on);
    let rest = parts.into_iter().filter(|p| p.part.ready && p.part.id != own).map(|p| Part { id: p.part.id, name: p.part.name, needs: p.part.needs, on: p.on }).collect();
    Ok(Some(Now { own, rest, library, own_on }))
}
/// The mods that have a part of its own.
fn mods(loader: &Loader, home: &Path) -> Res<Vec<String>> { Ok(loader.mods()?.into_iter().filter(|id| own_part(home, id).is_some()).collect()) }

/// Takes the part out of a mod's state: gives what is to be said about the songs instead.
pub fn hide(home: &Path, value: &mut Value) -> Option<Value> {
    let id = text(value, "id").to_string();
    let own = own_part(home, &id)?;
    let parts = value["parts"].as_array_mut()?;
    let part = parts.iter().position(|p| p["id"] == own.as_str()).map(|n| parts.remove(n))?;
    let left: Vec<String> = parts.iter().map(|p| text(p, "group").to_string()).collect();
    if let Some(groups) = value["groups"].as_array_mut() { groups.retain(|g| left.iter().any(|l| l == text(g, "id"))); }
    let on = value["mode"] != "off" && part["on"] == true;
    let rest_on = value["parts"].as_array().into_iter().flatten().any(|p| p["ready"] == true && p["on"] == true);
    let mut problem = part["problem"].clone();
    if on && !rest_on {
        // only the songs run: the simulation is off, and its parts are shown as they wait
        value["mode"] = json!("off");
        value["parts_note"] = Value::Null;
        if problem.is_null() { problem = value["parts_problem"].take(); }
        value["parts_problem"] = Value::Null;
        if let Some(w) = waiting(home, &id) {
            for p in value["parts"].as_array_mut().into_iter().flatten() { if p["ready"] == true { p["on"] = json!(w.parts.get(text(p, "id")).copied().unwrap_or(true)); } }
            if let Some(r) = w.roster { if value["rosters"].is_object() { value["rosters"]["picked"] = json!(r); } }
        }
    }
    value["held"] = json!(on);
    Some(json!({"on": on, "picked": picked(home), "off": is_off(home), "problem": problem, "remark": part["remark"]}))
}

/// How many songs are picked, for anybody.
fn picked(home: &Path) -> usize {
    fn count(v: &Value) -> usize { match v { Value::Array(a) if a.iter().all(Value::is_string) => a.len(), Value::Array(a) => a.iter().map(|x| count(&x["songs"])).sum(), Value::Object(o) => o.values().map(count).sum(), _ => 0 } }
    let doc: Value = fs::read(home.join("music").join("picks.json")).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    count(&doc["rtts"]) + count(&doc["clubs"]) + count(&doc["players"])
}
fn is_off(home: &Path) -> bool { fs::read(home.join(SWITCH)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v| v["off"] == true) }
pub fn turn_off(home: &Path, off: bool) -> Res<()> {
    let path = home.join(SWITCH);
    fs::write(&path, json!({"off": off}).to_string()).map_err(|e| format!("Could not write {}: {e}", path.display()))
}
/// The first start of a manager with this rule: whoever has songs picked but the library out of the game (after ALL OFF)
/// keeps a game without it, until they say otherwise.
pub fn first(home: &Path) {
    if home.join(SWITCH).exists() { return }
    let out = Loader::new(home).is_ok_and(|l| mods(&l, home).is_ok_and(|all| all.iter().any(|id| l.mode(id) == Ok(Mode::Off))));
    let _ = turn_off(home, out && picked(home) > 0);
}
/// Songs were picked or taken away; a new one switches them on.
pub fn picked_more(home: &Path, before: usize) -> Res<()> { if picked(home) > before { turn_off(home, false) } else { Ok(()) } }
pub fn how_many(home: &Path) -> usize { picked(home) }

/// Puts the songs' part where the rule wants it.
pub fn songs(loader: &mut Loader, home: &Path) -> Res<()> {
    let want = picked(home) > 0 && !is_off(home);
    let Some(id) = mods(loader, home)?.into_iter().next() else { return Ok(()) };
    let Some(now) = now(loader, home, &id)? else { return Ok(()) };
    if want == (now.library && now.own_on) || !want && !now.library { return Ok(()) }
    turn(loader, home, &id, &now, true, want).map(|_| ())
}

/// Puts the waiting parts back into the mod's own memory; the library is out of the game or about to run everything.
fn bring_back(loader: &mut Loader, home: &Path, id: &str, now: &Now) -> Res<()> {
    let w = waiting(home, id).unwrap_or_else(|| Waiting { parts: now.all(true), roster: None });
    let set: BTreeMap<String, bool> = now.rest.iter().map(|p| (p.id.clone(), w.parts.get(&p.id).copied().unwrap_or(true))).collect();
    // nothing was on: then switching the mod on means all of it
    let set = if set.values().any(|on| *on) { set } else { now.all(true) };
    loader.set_parts(id, &set)?;
    if let Some(r) = w.roster { loader.choose_roster(&r)?; }
    wait(home, id, None)
}
/// Switches everything but the own part off and notes what was on. The library may be in the game or not.
fn set_aside(loader: &mut Loader, home: &Path, id: &str, now: &Now) -> Res<()> {
    let roster = loader.roster_choice(id)?.map(|c| json!(c)["picked"].as_str().unwrap_or_default().to_string()).filter(|r| !r.is_empty());
    wait(home, id, Some(Waiting { parts: now.wishes(), roster: roster.clone() }))?;
    // the roster belongs to the simulation: without it, the game has its own
    let done = match &roster { Some(_) => loader.choose_roster("own"), None => Ok(()) }.and_then(|()| loader.set_parts(id, &now.all(false)).map(|_| ()));
    if let Err(e) = done {
        if let Some(r) = roster { let _ = loader.choose_roster(&r); }
        wait(home, id, None)?;
        return Err(e);
    }
    Ok(())
}

/// Switches a mod that has such a part. None: it has none, the core does it.
pub fn switch(loader: &mut Loader, home: &Path, id: &str, on: bool) -> Res<Option<usize>> {
    let Some(now) = now(loader, home, id)? else { return Ok(None) };
    turn(loader, home, id, &now, false, on)
}
/// `own`: the songs' part; else all the rest of the mod.
fn turn(loader: &mut Loader, home: &Path, main: &str, now: &Now, own: bool, on: bool) -> Res<Option<usize>> {
    let one = |on: bool| BTreeMap::from([(now.own.clone(), on)]);
    match (own, on) {
        (true, true) if now.library => { loader.set_parts(main, &one(true))?; }
        (true, true) => {
            set_aside(loader, home, main, now)?;
            if let Err(e) = loader.set_parts(main, &one(true)).and_then(|_| loader.install(main)) {
                let _ = loader.set_parts(main, &one(false));
                let _ = bring_back(loader, home, main, now);
                return Err(e);
            }
        }
        (true, false) if now.alone() => { loader.uninstall(main)?; loader.set_parts(main, &one(false))?; bring_back(loader, home, main, now)?; }
        (true, false) => { loader.set_parts(main, &one(false))?; }
        (false, true) if now.alone() => bring_back(loader, home, main, now)?,
        (false, true) if !now.library => { loader.set_parts(main, &one(false))?; return loader.install(main).map(Some) }
        (false, false) if now.library && now.own_on => { if now.rest_on() { set_aside(loader, home, main, now)?; } }
        _ => return Ok(None),
    }
    Ok(Some(1))
}

/// Sets parts of a mod that waits while only its own part runs. None: the core does it.
pub fn set_parts(loader: &Loader, home: &Path, id: &str, set: &BTreeMap<String, bool>) -> Res<Option<Value>> {
    let Some(now) = now(loader, home, id)?.filter(Now::alone) else { return Ok(None) };
    let mut w = waiting(home, id).unwrap_or_else(|| Waiting { parts: now.all(true), roster: None });
    let before = w.parts.clone();
    for (part, on) in set { if now.rest.iter().any(|p| p.id == *part) { w.parts.insert(part.clone(), *on); } }
    // what is on needs its needs; what is off takes its users along
    loop {
        let old = w.parts.clone();
        for p in &now.rest {
            let is = |id: &String| w.parts.get(id).copied().unwrap_or(true);
            let missing: Vec<String> = p.needs.iter().filter(|n| now.rest.iter().any(|q| q.id == **n) && !is(n)).cloned().collect();
            if is(&p.id) && !missing.is_empty() {
                if set.get(&p.id) == Some(&true) { for m in missing { w.parts.insert(m, true); } } else if missing.iter().any(|m| set.get(m) == Some(&false) || old.get(m) == Some(&false)) { w.parts.insert(p.id.clone(), false); }
            }
        }
        if w.parts == old { break }
    }
    let also = |on: bool| -> Vec<String> { now.rest.iter().filter(|p| !set.contains_key(&p.id) && w.parts.get(&p.id) == Some(&on) && before.get(&p.id).copied().unwrap_or(true) != on).map(|p| p.name.clone()).collect() };
    let along = json!({"also_on": also(true), "also_off": also(false)});
    wait(home, id, Some(w))?;
    Ok(Some(along))
}
/// Picks the roster of a mod that waits. None: the core does it.
pub fn choose_roster(loader: &Loader, home: &Path, roster: &str) -> Res<Option<()>> {
    for id in mods(loader, home)? {
        let Some(now) = now(loader, home, &id)?.filter(Now::alone) else { continue };
        if loader.roster_choice(&id)?.is_none() { continue }
        let mut w = waiting(home, &id).unwrap_or_else(|| Waiting { parts: now.all(true), roster: None });
        w.roster = Some(roster.into());
        return wait(home, &id, Some(w)).map(Some);
    }
    Ok(None)
}

/// Before ALL ON: a mod that waits while only the songs run comes back.
pub fn before_all_on(loader: &mut Loader, home: &Path) -> Res<usize> {
    let mut count = 0;
    for id in mods(loader, home)? { if let Some(now) = now(loader, home, &id)?.filter(Now::alone) { bring_back(loader, home, &id, &now)?; count += 1; } }
    Ok(count)
}
/// After ALL OFF, a set or putting the game back: what waited is no longer waiting, unless the own part still runs alone.
pub fn settle(loader: &mut Loader, home: &Path) -> Res<()> {
    for id in mods(loader, home)? {
        // the library's file is gone though nobody switched it off here (a virus scanner took it): the core's note about it
        // goes too, or another manager folder could never take over
        if loader.mode(&id) == Ok(Mode::Off) { let _ = loader.uninstall(&id); }
        if waiting(home, &id).is_none() { continue }
        let Some(now) = now(loader, home, &id)? else { continue };
        if now.alone() { continue }
        if now.library { wait(home, &id, None)?; } else { bring_back(loader, home, &id, &now)?; }
    }
    Ok(())
}

/// The names a set of mods stands for; a mod in it that only ran for the songs is not meant.
pub fn set_names(set: &Value, mods: &[Value]) -> Vec<String> {
    let only_songs = |id: &str| set["parts"][id].as_object().is_some_and(|p| p.get("music") == Some(&json!(true)) && p.iter().all(|(k, on)| k == "music" || *on == false));
    set["mods"].as_object().into_iter().flatten().filter(|(id, on)| **on == true && !only_songs(id)).map(|(id, _)| mods.iter().find(|m| m["id"] == id.as_str()).map_or(id.as_str(), |m| text(m, "name")).to_string()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stand-in game and a mod with three parts, one of them music.
    fn made(name: &str) -> (std::path::PathBuf, std::path::PathBuf) {
        let root = std::env::temp_dir().join(format!("fbx-apart-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let (home, game) = (root.join("home"), root.join("fbx/game"));
        for d in [home.join("mods/S/native"), game.join("_sd")] { fs::create_dir_all(d).unwrap(); }
        fs::write(game.join("mlb26.exe"), "x").unwrap();
        fs::write(home.join("mods/S/native/version.dll"), "l").unwrap();
        fs::write(home.join("config.json"), json!({"fastballx": root.join("fbx")}).to_string()).unwrap();
        let part = |id: &str, group: &str, needs: &[&str]| json!({"id": id, "group": group, "name": id.to_uppercase(), "about": "", "needs": needs, "ready": true});
        fs::write(home.join("mods/S/mod.json"), json!({"name": "Sim", "version": "1", "description": "d", "groups": [{"id": "g", "name": "G"}, {"id": "m", "name": "M"}],
            "parts": [part("a", "g", &[]), part("b", "g", &["a"]), part("music", "m", &[])]}).to_string()).unwrap();
        (home, game)
    }
    fn wishes(game: &Path) -> String { fs::read_to_string(game.join("simulation.ini")).unwrap_or_default().lines().filter(|l| l.ends_with("=1")).collect::<Vec<_>>().join(" ") }
    fn library(game: &Path) -> bool { game.join("version.dll").is_file() }
    fn pick(home: &Path, n: usize) { fs::create_dir_all(home.join("music")).unwrap(); let before = picked(home); fs::write(home.join("music/picks.json"), json!({"players": [{"number": 1, "last": "A", "songs": {"homer": vec!["x.mp3"; n]}}], "rtts": {}, "clubs": {}, "starts": {"x.mp3": 3.5}}).to_string()).unwrap(); picked_more(home, before).unwrap(); rule(home); }
    fn rule(home: &Path) { songs(&mut Loader::new(home).unwrap(), home).unwrap(); }
    fn go(home: &Path, on: bool) {
        let mut l = Loader::new(home).unwrap();
        if switch(&mut l, home, "S", on).unwrap().is_none() { if on { l.install("S").unwrap(); } else { l.uninstall("S").unwrap(); } }
        rule(home);
    }
    fn all_off(home: &Path) { turn_off(home, true).unwrap(); let mut l = Loader::new(home).unwrap(); l.all_off().unwrap(); settle(&mut l, home).unwrap(); rule(home); }
    fn all_on(home: &Path) { turn_off(home, false).unwrap(); let mut l = Loader::new(home).unwrap(); before_all_on(&mut l, home).unwrap(); l.all_on().unwrap(); rule(home); }

    #[test]
    fn songs_follow_the_picks() {
        let (home, game) = made("rule");
        first(&home);
        rule(&home);
        assert!(!library(&game), "no song, no mod: nothing in the game");
        pick(&home, 1);
        assert!(library(&game) && wishes(&game) == "music=1", "{}", wishes(&game));
        go(&home, true);
        assert_eq!((wishes(&game).as_str(), home.join(FILE).exists()), ("a=1 b=1 music=1", false));
        // a part switched while songs are picked, then the simulation off and on: it comes back as it was
        Loader::new(&home).unwrap().set_parts("S", &BTreeMap::from([("b".to_string(), false)])).unwrap();
        go(&home, false);
        assert!(library(&game) && wishes(&game) == "music=1");
        go(&home, true);
        assert_eq!(wishes(&game), "a=1 music=1");
        pick(&home, 2);
        assert_eq!(wishes(&game), "a=1 music=1");
        pick(&home, 0);
        assert_eq!(wishes(&game), "a=1", "the last song taken away");
        go(&home, false);
        assert!(!library(&game));
        pick(&home, 1);
        assert_eq!(wishes(&game), "music=1");
        pick(&home, 0);
        assert!(!library(&game) && !home.join(FILE).exists());
        go(&home, true);
        assert_eq!(wishes(&game), "a=1", "what was on before only the songs ran");
        let _ = fs::remove_dir_all(home.parent().unwrap());
    }

    #[test]
    fn off_and_sets() {
        let (home, game) = made("pause");
        first(&home);
        pick(&home, 1);
        go(&home, true);
        all_off(&home);
        assert!(!library(&game) && is_off(&home) && picked(&home) == 1, "the game as it was, the picks stay");
        go(&home, true);
        assert_eq!(wishes(&game), "a=1 b=1", "still off");
        all_off(&home);
        pick(&home, 0);
        assert!(!library(&game));
        pick(&home, 1);
        assert_eq!(wishes(&game), "music=1", "a new song switches them on");
        all_off(&home);
        turn_off(&home, false).unwrap(); rule(&home);
        assert_eq!(wishes(&game), "music=1", "used again");
        // off by hand: stays off after a restart and when a song goes, not when one comes
        pick(&home, 2);
        turn_off(&home, true).unwrap(); rule(&home);
        assert!(!library(&game));
        first(&home); rule(&home);
        assert!(!library(&game) && is_off(&home));
        pick(&home, 1);
        assert!(!library(&game) && is_off(&home));
        pick(&home, 2);
        assert_eq!(wishes(&game), "music=1");
        all_off(&home);
        all_on(&home);
        assert_eq!(wishes(&game), "a=1 b=1 music=1");
        // old sets, with and without the part, do not disturb the rule
        let mut l = Loader::new(&home).unwrap();
        l.set_parts("S", &BTreeMap::from([("music".to_string(), false)])).unwrap();
        l.save_set("old without").unwrap();
        rule(&home);
        l = Loader::new(&home).unwrap();
        l.save_set("old with").unwrap();
        l.use_set("old without").unwrap(); settle(&mut l, &home).unwrap(); rule(&home);
        assert_eq!(wishes(&game), "a=1 b=1 music=1");
        pick(&home, 0);
        l = Loader::new(&home).unwrap();
        l.use_set("old with").unwrap(); settle(&mut l, &home).unwrap(); rule(&home);
        assert_eq!(wishes(&game), "a=1 b=1");
        let _ = fs::remove_dir_all(home.parent().unwrap());
    }

    #[test]
    fn a_vanished_library_blocks_nobody() {
        let (home, game) = made("gone");
        first(&home);
        go(&home, true);
        fs::remove_file(game.join("version.dll")).unwrap();
        all_off(&home);
        // a second manager folder for the same game
        let second = home.parent().unwrap().join("second");
        fs::create_dir_all(second.join("mods/S/native")).unwrap();
        for f in ["config.json", "mods/S/mod.json", "mods/S/native/version.dll"] { fs::copy(home.join(f), second.join(f)).unwrap(); }
        go(&second, true);
        assert!(library(&game) && wishes(&game) == "a=1 b=1");
        let _ = fs::remove_dir_all(home.parent().unwrap());
    }

    #[test]
    fn waiting_parts() {
        let (home, game) = made("wait");
        first(&home);
        pick(&home, 1);
        let l = Loader::new(&home).unwrap();
        assert_eq!(set_parts(&l, &home, "S", &BTreeMap::from([("a".to_string(), false)])).unwrap().unwrap(), json!({"also_on": [], "also_off": ["B"]}));
        assert_eq!(set_parts(&l, &home, "S", &BTreeMap::from([("b".to_string(), true)])).unwrap().unwrap(), json!({"also_on": ["A"], "also_off": []}));
        assert_eq!(wishes(&game), "music=1", "the game's file is left alone");
        let _ = fs::remove_dir_all(home.parent().unwrap());
    }

    #[test]
    fn updating() {
        // an earlier manager, everything off but songs picked: the game stays as it is
        let (home, game) = made("old-off");
        fs::create_dir_all(home.join("music")).unwrap();
        let picks = r#"{"players":[],"rtts":{"walkup":["x.mp3"]},"clubs":{"3":{"homer":["x.mp3"]}},"starts":{"x.mp3":31.9}}"#;
        fs::write(home.join("music/picks.json"), picks).unwrap();
        first(&home); rule(&home);
        assert!(!library(&game) && is_off(&home) && picked(&home) == 2);
        // and one where it ran, with the music switched off by hand once
        let (home, game) = made("old-on");
        fs::create_dir_all(home.join("music")).unwrap();
        fs::write(home.join("music/picks.json"), picks).unwrap();
        let mut l = Loader::new(&home).unwrap();
        l.set_parts("S", &BTreeMap::from([("music".to_string(), false)])).unwrap();
        l.install("S").unwrap();
        first(&home); rule(&home);
        assert_eq!((wishes(&game).as_str(), is_off(&home), fs::read_to_string(home.join("music/picks.json")).unwrap().as_str()), ("a=1 b=1 music=1", false, picks));
        let _ = fs::remove_dir_all(home.parent().unwrap());
    }

    #[test]
    fn nobody_sees_the_part() {
        let (home, _) = made("hide");
        let part = |id: &str, on: bool| json!({"id": id, "group": if id == "music" { "m" } else { "g" }, "name": id, "ready": true, "on": on, "problem": null, "remark": null, "about": "x"});
        for (mode, a, music, shown, plays) in [("on", true, true, "on", true), ("on", true, false, "on", false), ("on", false, true, "off", true), ("off", true, true, "off", false)] {
            let mut v = json!({"id": "S", "name": "Sim", "mode": mode, "music": true, "groups": [{"id": "g"}, {"id": "m"}], "parts": [part("a", a), part("music", music)]});
            let songs = hide(&home, &mut v).unwrap();
            assert_eq!((text(&v, "mode"), songs["on"] == true, v["parts"].as_array().unwrap().len(), v["groups"].as_array().unwrap().len()), (shown, plays, 1, 1));
        }
        assert_eq!(set_names(&json!({"mods": {"S": true, "T": true}, "parts": {"S": {"a": false, "music": true}}}), &[json!({"id": "T", "name": "Tee"})]), ["Tee"]);
        let _ = fs::remove_dir_all(home.parent().unwrap());
    }
}
