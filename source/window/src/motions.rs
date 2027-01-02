//! The real pitching motions: a download of its own beside the manager. Its box stands on the card of the mod with the
//! part "Deliveries". The core builds the two files from the player's own; here are the box, the progress and the ways in.
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Rect, Sense, Stroke, StrokeKind, Ui, vec2};
use ps5_mods::{Res, port};
use serde_json::{Value, json};

use crate::home::{ABOUT, NOTE, SUB};
use crate::look::*;
use crate::settings::choose_files;
use crate::{App, Tone, text};

#[derive(Default)]
pub struct Motions { run: Option<Run>, problem: String, offered: bool }
struct Run { step: String, done: f32, asked: Instant, waiting: bool }

/// What the core says to one of the requests "motions…"; None: this core has none of it, and nothing is shown.
pub fn core(home: &Path, what: &str, body: &[u8]) -> Option<Res<Value>> {
    #[cfg(feature = "trial")]
    if let Some(answer) = pretend::act(what) { return Some(answer) }
    port::act(home, what, body)
}

/// Whether the player gave us the motions: then they do not go the way of a mod or a roster.
pub fn is_pack(path: &Path) -> bool { path.is_file() && path.extension().is_some_and(|e| e.eq_ignore_ascii_case("fbxmotions")) }

fn gigabytes(bytes: u64) -> String {
    if bytes >= 1_000_000_000 { format!("{:.1} GB", bytes as f64 / 1e9) } else { format!("{} MB", (bytes + 500_000) / 1_000_000) }
}

/// Written once the motions were offered.
const OFFERED: &str = "motions-offered.json";

impl App {
    pub fn choose_motions(&mut self) {
        self.back.beside(|_| choose_files("The pitching motions (fbxmotions)\0*.fbxmotions\0", "Choose the file with the pitching motions"), |app, files| if let Some(path) = files.into_iter().next() { app.add_motions(path); });
    }

    pub fn mot_idle(&self) -> bool { self.mot.run.is_none() }

    /// Simulation++ is on without the real motions: offered once, ever. After that the card alone speaks of them.
    pub fn offer_motions(&mut self) {
        if self.mot.offered || !self.may_offer() { return }
        self.mot.offered = true;
        // what a start still has to say stands in the queue before this, and one thing after it
        self.back.call("running", json!({}), Box::new(|app, _| app.back.call("running", json!({}), Box::new(|app, _| {
            if !app.may_offer() { app.mot.offered = false; return } // the next look tries again
            app.ask("Get the real pitching motions too?", "This is probably the biggest upgrade in the whole mod, and it took a ton of work, so please try it out. About 750 big league pitchers throw with their real windup and delivery, and about 500 more have at least their real arm angle and extension.\n\nIt's a 120 MB download, needs about 2 GB of free space and takes a minute or two.\n\nFranchises and careers you save with them need Real Baseball Overhaul on. Without it, those pitchers throw with a standard windup.", "DOWNLOAD THEM", |app, yes| {
                let _ = std::fs::write(app.back.home.join(OFFERED), json!({"yes": yes}).to_string());
                if yes { app.get_motions(); }
            });
            if let Some(ask) = &mut app.ask { ask.no = "NOT NOW".into(); }
        }))));
    }
    /// Not while anything else is being said: the line after an update stays until the player changes something.
    fn may_offer(&self) -> bool {
        let part = |m: &Value| m["parts"].as_array().is_some_and(|all| all.iter().any(|p| p["id"] == "deliveries" && p["on"] == true));
        self.quiet() && !self.back.home.join(OFFERED).exists()
            && self.mods().iter().any(|m| m["motions"]["state"] == "none" && text(m, "mode") == "on" && part(m))
    }

    /// Downloads the newest file and builds it.
    fn get_motions(&mut self) { self.build_motions("motions/get", json!({})); }
    pub fn add_motions(&mut self, path: PathBuf) { self.build_motions("motions/add", json!({"path": path})); }
    fn build_motions(&mut self, what: &str, body: Value) {
        if !self.free() || self.sheet.is_some() { return }
        self.begin("Building the pitching motions from your game's own files …");
        self.mot.problem.clear();
        self.mot.run = Some(Run { step: "Starting".into(), done: 0.0, asked: Instant::now(), waiting: false });
        self.back.call(what, body, Box::new(|app, got| {
            app.mot.run = None;
            app.mot.problem = got.as_ref().err().cloned().unwrap_or_default(); // stands in the box until the next try
            app.end(move |app| match got {
                Ok(_) if app.motions()["state"] == "in" => ("The real pitching motions are in the game.".into(), Tone::Plain),
                Ok(_) => ("The real pitching motions are ready. They go into the game with Real Baseball Overhaul and its part Deliveries.".into(), Tone::Plain),
                Err(e) => (e, Tone::Error),
            });
        }));
    }

    fn remove_motions(&mut self) {
        self.confirm("REMOVE THE MOTIONS?", "Your game gets its own animation files back, and the space is free again. Pitchers in franchises and careers you saved with the motions throw with the game's own deliveries again, as long as Real Baseball Overhaul is on. To have the motions back, you need the downloaded file.", "REMOVE", |app, yes| if yes {
            app.job("motions/remove", json!({}), "Putting the game's own animation files back …".into(), |_, _| ("The game has its own pitching motions again.".into(), Tone::Plain));
        });
    }

    fn motions(&self) -> Value { self.mods().iter().map(|m| &m["motions"]).find(|v| v.is_object()).cloned().unwrap_or_default() }

    /// Asks how far it is, past the queue of the changes: the one that runs is this one.
    pub fn watch_motions(&mut self, ctx: &egui::Context) {
        let Some(run) = &mut self.mot.run else { return };
        ctx.request_repaint_after(Duration::from_millis(100));
        if run.waiting || run.asked.elapsed() < Duration::from_millis(250) { return }
        (run.waiting, run.asked) = (true, Instant::now());
        self.back.beside(|me| core(&me.home, "motions/progress", b"{}"), |app, got| if let Some(run) = &mut app.mot.run {
            run.waiting = false;
            if let Some(Ok(v)) = got {
                let done = v["done"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0) as f32;
                // the bar begins anew with every step, so it never stands full while there is still work
                if !text(&v, "step").is_empty() { (run.step, run.done) = (text(&v, "step").into(), done); }
            }
        });
    }

    pub fn motions_box(&mut self, ui: &mut Ui, m: &Value) {
        let v = &m["motions"];
        let state = text(v, "state");
        let problem = if self.mot.problem.is_empty() { text(v, "problem").to_string() } else { self.mot.problem.clone() };
        let free = self.busy.is_none();
        let mut act = 0;
        egui::Frame::NONE.fill(Color32::from_rgba_unmultiplied(10, 34, 40, 200)).stroke(Stroke::new(1.0, teal_line())).inner_margin(egui::Margin { left: 14, right: 14, top: 12, bottom: 14 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            let on = state == "in";
            let head = words(ui, "REAL PITCHING MOTIONS", SUB);
            if on { let wide = lay(ui, "REAL PITCHING MOTIONS", SUB, f32::INFINITY, None).size().x; beside(ui, head.rect.left() + wide + 12.0, head.rect.center().y, "IN THE GAME", ty(Cut::Bold, 13.0, MINT).spaced(0.06), 160.0); }
            ui.add_space(4.0);
            let about = |ui: &mut Ui, t: &str| { words(ui, t, ABOUT.color(white(0.76))); };
            if let Some(run) = &self.mot.run {
                about(ui, "This takes a minute or so. Leave the manager open.");
                ui.add_space(10.0);
                bar(ui, run.done);
                ui.add_space(6.0);
                words(ui, &run.step, NOTE);
                return;
            }
            let size = v["bytes"].as_u64().filter(|n| *n > 0);
            match state {
                "in" => about(ui, "Pitchers throw with their own windup, arm angle and release. ALL OFF gives your game its own files back."),
                "there" => about(ui, "They are ready, but not in the game. Switch Real Baseball Overhaul and its part Deliveries on to use them."),
                _ => about(ui, "Pitchers throw with their own windup, arm angle and release. They are a separate download of 120 MB. The manager builds the motions on your PC from your game's own files, and needs about 2 GB of free space for it. Franchises and careers you save with them remember them: with Real Baseball Overhaul off, those pitchers throw with a standard windup until you switch it on again."),
            }
            if problem.is_empty() && self.newer_motions() { ui.add_space(8.0); words(ui, "There are newer ones.", NOTE.color(MINT)); }
            if !problem.is_empty() { ui.add_space(8.0); words(ui, &problem, NOTE.color(WARN)); }
            if let Some(size) = size.filter(|_| ["in", "there"].contains(&state)) { ui.add_space(4.0); about(ui, &format!("They take {} in the manager's folder.", gigabytes(size))); }
            ui.add_space(10.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                let built = ["in", "there"].contains(&state);
                if built && button(ui, &self.runs, "motions-remove", "REMOVE THEM", Kind::Ghost, true, free).clicked() { act = 3; }
                // with a fault in what is built, the way to another file stays open
                if !built || !text(v, "problem").is_empty() || self.newer_motions() {
                    let label = if built { "GET THE NEW ONES" } else { "DOWNLOAD THEM (120 MB)" };
                    if button(ui, &self.runs, "motions-down", label, Kind::Mint, true, free).on_hover_text("Downloads them from the manager's page on GitHub and builds them.").clicked() { act = 2; }
                    if button(ui, &self.runs, "motions-add", "ADD A FILE", Kind::Ghost, true, free).on_hover_text("Choose the file you downloaded. You can drop it onto this window too.").clicked() { act = 1; }
                }
            });
        });
        match act {
            1 => self.choose_motions(),
            2 => self.get_motions(),
            3 => self.remove_motions(),
            _ => {}
        }
    }
}

pub fn bar(ui: &mut Ui, done: f32) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 14.0), Sense::hover());
    ui.painter().rect(rect, 7.0, Color32::from_black_alpha(153), Stroke::new(1.0, teal_line()), StrokeKind::Inside);
    let inner = rect.shrink(2.0);
    if done > 0.0 { ui.painter().rect_filled(Rect::from_min_size(inner.min, vec2((inner.width() * done).max(10.0), inner.height())), 5.0, MINT); }
}

/// For the trials: a core that takes six seconds and changes nothing.
#[cfg(feature = "trial")]
mod pretend {
    use std::sync::Mutex;
    use super::*;
    static STATE: Mutex<Option<String>> = Mutex::new(None);
    static SINCE: Mutex<Option<Instant>> = Mutex::new(None);
    pub fn act(what: &str) -> Option<Res<Value>> {
        let first = std::env::var("FBX_MOTIONS").ok()?;
        let state = || STATE.lock().unwrap().clone().unwrap_or(first.clone());
        Some(Ok(match what {
            "motions" => json!({"state": state(), "version": "1", "bytes": 655_000_000u64, "problem": if state() == "other" { json!("Your game has pitching motions of somebody else. Put the game's own files back first.") } else { Value::Null }}),
            "motions/progress" => { let t = SINCE.lock().unwrap().map_or(0.0, |s| s.elapsed().as_secs_f64() / 6.0); json!({"step": if t < 0.4 { "Checking your game's files" } else { "Building the motions" }, "done": t.min(1.0)}) }
            "motions/add" => {
                *SINCE.lock().unwrap() = Some(Instant::now());
                std::thread::sleep(Duration::from_secs(6));
                if first == "fails" { return Some(Err("There is not enough free space: 1.0 GB is needed, 0.4 GB is there. Nothing was changed.".into())) }
                *STATE.lock().unwrap() = Some("in".into());
                json!({})
            }
            "motions/remove" => { *STATE.lock().unwrap() = Some("none".into()); json!({}) }
            _ => return None,
        }))
    }
}
