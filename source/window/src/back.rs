//! What the window asks the manager for: every look and change goes through here, one at a time, beside the drawing.
//! The same requests as the page's (window.rs in the core), so both windows do the same things.
use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use eframe::egui::Context;
use ps5_mods::{Loader, Mode, Res, front, port};
use serde_json::{Value, json};

use crate::{App, apart};

pub type Done = Box<dyn FnOnce(&mut App, Res<Value>) + Send>;
type Work = Box<dyn FnOnce(&mut App) + Send>;
/// By then the library of a mod with parts has long written its report, which it does first of all.
const REPORT_TIME: Duration = Duration::from_secs(60);

#[derive(Clone)]
pub struct Back {
    pub home: PathBuf,
    turn: Arc<Mutex<()>>,
    /// The game PLAY started: whether it still runs, and what went wrong with the last one.
    game: Arc<Mutex<(bool, String)>>,
    /// Why the songs could not be put into the game or taken out, until it works.
    songs: Arc<Mutex<String>>,
    ctx: Context,
    send: Sender<Work>,
}

impl Back {
    pub fn new(home: PathBuf, ctx: Context) -> (Back, Receiver<Work>) {
        let (send, get) = mpsc::channel();
        (Back { home, turn: Arc::default(), game: Arc::default(), songs: Arc::default(), ctx, send }, get)
    }

    pub fn ctx(&self) -> &Context { &self.ctx }

    /// Does `work` beside the window and hands what it gives to `then` in the window.
    pub fn beside<T: Send + 'static>(&self, work: impl FnOnce(&Back) -> T + Send + 'static, then: impl FnOnce(&mut App, T) + Send + 'static) {
        let me = self.clone();
        std::thread::spawn(move || {
            let result = work(&me);
            let _ = me.send.send(Box::new(move |app| then(app, result)));
            me.ctx.request_repaint();
        });
    }

    pub fn call(&self, what: &str, body: Value, then: Done) {
        let what = what.to_string();
        self.beside(move |me| {
            let bytes = body.to_string().into_bytes();
            // a panic must not leave the window waiting for ever
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| me.logged(&what, &bytes))).unwrap_or_else(|_| Err("Something went wrong inside the manager. SETTINGS, REPORT A PROBLEM shows more.".into()))
        }, then);
    }

    /// Something for the core alone, in line with the other changes.
    pub fn quiet<T>(&self, work: impl FnOnce(&std::path::Path) -> Res<T>) -> Res<T> { let _asked = ps5_mods::motions::Asked::new(); let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner); work(&self.home) }

    /// Ends only once no change is half done.
    pub fn finish(&self) { drop(self.turn.lock().unwrap_or_else(PoisonError::into_inner)); }

    pub fn logged(&self, what: &str, body: &[u8]) -> Res<Value> {
        // everything but the looks that run beside a change says how far its large files are
        let asked = (!["state", "running"].contains(&what)).then(ps5_mods::motions::Asked::new);
        let result = self.act(what, body);
        drop(asked);
        if !["state", "running"].contains(&what) { port::log(&self.home, what, body, &result); }
        result
    }

    /// The songs go in or out with what is picked. A problem there stops nothing else; the page MUSIC+ tells it.
    fn settle_songs(&self) {
        let done = Loader::new(&self.home).and_then(|mut loader| apart::songs(&mut loader, &self.home));
        *self.songs.lock().unwrap_or_else(PoisonError::into_inner) = done.err().unwrap_or_default();
    }

    /// Whether the game runs, and what went wrong with the last one PLAY started. Reads no game files.
    fn game(&self, loader: &Loader) -> (bool, String) {
        let (ours, last) = self.game.lock().unwrap_or_else(PoisonError::into_inner).clone();
        (ours || loader.hold_game_closed().is_err(), last)
    }

    /// A new version of a mod with a library was unzipped over the old one while it was on: the game still has the old one.
    fn older(&self, id: &str, version: &str) -> Option<String> {
        let state: Value = serde_json::from_slice(&fs::read(self.home.join("state.json")).ok()?).ok()?;
        state["libraries"][id]["version"].as_str().filter(|v| *v != version).map(String::from)
    }

    fn state(&self) -> Res<Value> {
        let mut loader = Loader::new(&self.home)?;
        let (folder, mut problem) = match loader.game() {
            Ok(folder) => (folder.display().to_string(), None),
            Err(e) => (String::new(), Some(e)),
        };
        let mut mods = Vec::new();
        let mut songs = Value::Null;
        let inside = loader.hidden()?;
        for id in loader.mods()?.into_iter().filter(|id| !inside.contains(id)) {
            let mut one = || -> Res<Value> {
                let info = loader.info(&id)?;
                let mode = match loader.mode(&id) {
                    Ok(Mode::On) => "on",
                    Ok(Mode::Partly) => "partly",
                    Ok(Mode::Foreign) => "foreign",
                    Ok(Mode::Off) | Err(_) => "off", // an error here is the missing game folder, said above the list
                };
                let files: Vec<String> = loader.files(&id)?.into_keys().collect();
                let mut value = json!({"id": id, "name": info.name, "version": info.version, "description": info.description,
                          "mode": mode, "files": files, "env": info.env, "places": loader.code(&id)?.len(), "parts": loader.data(&id)?.len(), "notes": loader.notes(&id), "ask_off": info.ask_off});
                if let Some((groups, parts)) = loader.show_parts(&id)? {
                    value["groups"] = json!(groups);
                    value["parts"] = json!(parts);
                    value["parts_note"] = json!(loader.parts_note(&id));
                    value["parts_problem"] = json!(loader.parts_problem(&id));
                    value["rosters"] = json!(loader.roster_choice(&id)?);
                    if value["parts"].as_array().is_some_and(|all| all.iter().any(|p| p["id"] == "deliveries")) && let Some(Ok(v)) = crate::motions::core(&self.home, "motions", b"{}") { value["motions"] = v; }
                }
                port::card(&self.home, &loader, &id, &mut value);
                if let Some(said) = apart::hide(&self.home, &mut value) { songs = said; }
                if value["mode"] == "on" && let Some(old) = self.older(&id, &info.version) { value["older"] = json!(old); }
                Ok(value)
            };
            match one() {
                Ok(value) => mods.push(value),
                Err(e) => problem = Some(e), // a broken mod folder does not hide the others
            }
        }
        let (running, last) = self.game(&loader);
        if songs.is_object() { let kept = self.songs.lock().unwrap_or_else(PoisonError::into_inner).clone(); if !kept.is_empty() { songs["problem"] = json!(kept); } }
        mods.sort_by_key(|m| !m["id"].as_str().is_some_and(ps5_mods::names::is)); // the main one first, the others as they were
        Ok(json!({"mods": mods, "songs": songs, "game": {"folder": folder, "fastballx": loader.fastballx_version(), "running": running, "problem": problem, "last": last}}))
    }

    fn act(&self, what: &str, body: &[u8]) -> Res<Value> {
        let done = self.act_plain(what, body);
        if done.is_ok() && ["switch", "parts", "all", "all/back", "sets/use", "music/pick", "songs/set"].contains(&what) { let _turn = self.turn.lock().unwrap_or_else(PoisonError::into_inner); self.settle_songs(); }
        done
    }
    fn act_plain(&self, what: &str, body: &[u8]) -> Res<Value> {
        // Windows' own dialog can stand open for long, and nothing else has to wait for it
        let _turn = (what != "fastballx/choose").then(|| self.turn.lock().unwrap_or_else(PoisonError::into_inner));
        match what {
            "motions/add" | "motions/remove" | "motions/get" => return crate::motions::core(&self.home, what, body).unwrap_or_else(|| Err("This manager can't do that yet.".into())),
            "state" => return self.state(),
            "running" => return Ok(json!({"running": self.game(&Loader::new(&self.home)?).0})),
            "switch" => {
                let wish: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
                let (Some(id), Some(on)) = (wish["id"].as_str(), wish["on"].as_bool()) else { return Err("That is not a mod.".into()) };
                let mut loader = Loader::new(&self.home)?;
                if let Some(count) = apart::switch(&mut loader, &self.home, id, on)? { return Ok(json!({"count": count})) }
                return Ok(json!({"count": if on { loader.install(id)? } else { loader.uninstall(id)? }}));
            }
            "parts" => {
                let wish: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
                let set: Option<BTreeMap<String, bool>> = serde_json::from_value(wish["set"].clone()).ok();
                let (Some(id), Some(set)) = (wish["mod"].as_str(), set) else { return Err("Those are not parts of a mod.".into()) };
                let mut loader = Loader::new(&self.home)?;
                if let Some(along) = apart::set_parts(&loader, &self.home, id, &set)? { return Ok(along) }
                return Ok(json!(loader.set_parts(id, &set)?));
            }
            "play" => { self.settle_songs(); self.play()? }
            "songs/set" => { let wish: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?; apart::turn_off(&self.home, wish["on"] != true)?; }
            "music/pick" => {
                let before = apart::how_many(&self.home);
                let done = port::act(&self.home, what, body).unwrap_or_else(|| Err("There is nothing here.".into()))?;
                apart::picked_more(&self.home, before)?;
                return Ok(done);
            }
            "fastballx" => Loader::new(&self.home)?.open_fastballx()?,
            "folder" => { Command::new("explorer.exe").arg(self.home.join("mods")).spawn().map_err(|e| e.to_string())?; }
            // these reach every mod: what belongs together is put right before or after the core has done its part
            "all" if serde_json::from_slice::<Value>(body).is_ok_and(|w| w["on"] == true) => {
                let mut loader = Loader::new(&self.home)?;
                apart::turn_off(&self.home, false)?;
                let more = apart::before_all_on(&mut loader, &self.home)?;
                let (count, refused) = loader.all_on()?;
                return Ok(json!({"count": count + more, "refused": refused}));
            }
            "all" | "all/back" | "sets/use" => {
                // the game exactly as it was: the songs go off, what is picked stays
                if what != "sets/use" && apart::how_many(&self.home) > 0 { apart::turn_off(&self.home, true)?; }
                let done = port::act(&self.home, what, body).unwrap_or_else(|| Err("There is nothing here.".into()));
                apart::settle(&mut Loader::new(&self.home)?, &self.home)?;
                return done;
            }
            "roster/choose" => {
                let wish: Value = serde_json::from_slice(body).map_err(|e| e.to_string())?;
                if apart::choose_roster(&Loader::new(&self.home)?, &self.home, wish["id"].as_str().unwrap_or_default())?.is_none() { return port::act(&self.home, what, body).unwrap_or_else(|| Err("There is nothing here.".into())) }
            }
            _ => return port::act(&self.home, what, body).unwrap_or_else(|| Err("There is nothing here.".into())),
        }
        Ok(json!({}))
    }

    fn play(&self) -> Res<()> {
        let started = SystemTime::now();
        let game = Loader::new(&self.home)?.play()?;
        *self.game.lock().unwrap_or_else(PoisonError::into_inner) = (true, String::new());
        let (pid, note) = (game.pid, self.home.join("window").join("front.txt"));
        std::thread::spawn(move || fs::write(note, front::give_way(pid, std::process::id())));
        let me = self.clone();
        let look = move || {
            let _turn = me.turn.lock().unwrap_or_else(PoisonError::into_inner);
            let _ = Loader::new(&me.home).and_then(|mut loader| loader.look_for_report(started));
        };
        let (ended, end) = mpsc::channel::<()>();
        let early = look.clone();
        std::thread::spawn(move || if end.recv_timeout(REPORT_TIME) == Err(RecvTimeoutError::Timeout) { early() });
        let me = self.clone();
        std::thread::spawn(move || {
            let last = game.wait().err().unwrap_or_default();
            drop(ended);
            look(); // before the window hears of the end and asks for the state
            *me.game.lock().unwrap_or_else(PoisonError::into_inner) = (false, last);
        });
        Ok(())
    }
}
