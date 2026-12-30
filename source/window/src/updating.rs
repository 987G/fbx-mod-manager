//! New versions of the manager: it looks once a start, fetches quietly, and one click puts the new one in. The core does the work
//! (update.rs); here are when it is asked, the button beside PLAY and the box in SETTINGS.
use std::fs;
use std::path::Path;

use eframe::egui::{Rect, Ui, UiBuilder, ViewportCommand, vec2};
use ps5_mods::{Loader, port};
use serde_json::{Value, json};

use crate::look::*;
use crate::settings::Said;
use crate::{App, Tone, text};

const FILE: &str = "updates.json";
fn is_off(home: &Path) -> bool { fs::read(home.join(FILE)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v| v["off"] == true) }

#[derive(Default)]
pub struct Updating { finished: bool, asked: bool, working: bool, ready: Option<String>, /** what the update that just ended has to say; stays until something is changed */ pub news: Option<String>, pub motions: Value, said: Said, before: Option<Option<String>> }

impl App {
    /// The first thing at a start: whether an update still has to change the mods. Everything else waits for it.
    pub fn updates(&mut self) -> bool {
        if self.upd.finished { return true }
        if self.busy.is_some() || !self.loaded { return false }
        if self.running() { return true } // the next start goes on with it
        self.upd.finished = true;
        self.begin("Looking at your mods …");
        self.back.call("update/finish", json!({}), Box::new(|app, got| {
            let said = match got { Ok(v) => v["said"].as_str().map(|t| (t.to_string(), Tone::Plain)), Err(e) => Some((e, Tone::Error)) };
            match said { Some(news) => { if news.1 == Tone::Plain { app.upd.news = Some(news.0.clone()); } app.end(move |_| news); } None => { app.busy = None; app.look(); } }
        }));
        false
    }

    /// Once a start, beside everything else: nothing in the window waits for the internet.
    pub fn look_for_update(&mut self) {
        if self.upd.asked { return }
        self.upd.asked = true;
        if !is_off(&self.back.home) { self.ask_github(false); }
    }
    fn ask_github(&mut self, by_hand: bool) {
        if self.upd.working { return }
        self.upd.working = true;
        if by_hand { self.upd.said = Said::plain("Looking for a new version …"); }
        self.back.beside(|me| {
            let act = |what: &str| { let got = port::act(&me.home, what, b"{}").unwrap_or_else(|| Err(String::new())); port::log(&me.home, what, b"{}", &got); got };
            let mut v = act("update/check")?;
            if v["manager"].is_string() && v["ready"] != true { act("update/get")?; v["ready"] = json!(true); }
            Ok(v)
        }, move |app, got: Result<Value, String>| {
            app.upd.working = false;
            match got {
                Ok(v) => {
                    app.upd.ready = v["manager"].as_str().map(String::from);
                    app.upd.motions = v["motions"].clone();
                    app.upd.said = match (&app.upd.ready, v["stays"].as_str()) { (_, Some(why)) => Said::plain(why), (Some(new), _) => Said::ok(format!("Version {new} is here. The button beside PLAY puts it in.")), _ => Said::plain("You have the newest version.") };
                }
                Err(e) => if by_hand { app.upd.said = Said::bad(e) }, // without the internet everything else works as ever
            }
        });
    }

    /// The button beside PLAY; returns how much room it takes.
    pub fn update_button(&mut self, ui: &mut Ui, right: f32, mid: f32) {
        let Some(new) = self.upd.ready.clone() else { return };
        let on = self.free() && !self.running() && self.mot_idle();
        let place = Rect::from_min_size(eframe::egui::pos2(right - 200.0, mid - 22.0), vec2(200.0, 44.0));
        let mut inner = ui.new_child(UiBuilder::new().max_rect(place).id_salt("update"));
        let runs = self.runs.clone();
        if wide_button(&mut inner, &runs, "update-now", &format!("UPDATE TO {new}"), Kind::Ghost, 200.0, on).on_hover_text("The manager starts again with the new version. Your mods stay switched as they are.").clicked() { self.update_now(new); }
    }
    pub fn has_update(&self) -> bool { self.upd.ready.is_some() }

    fn update_now(&mut self, new: String) { self.change_version(new, false); }
    fn change_version(&mut self, new: String, back: bool) {
        self.stop_music();
        self.begin(format!("Changing to version {new} …"));
        self.back.beside(move |me| me.quiet(|home| { let mut loader = Loader::new(home)?; if back { loader.update_back() } else { loader.update_swap() } }), |app, got| match got.and_then(|exe| std::process::Command::new(&exe).arg("--again").spawn().map_err(|e| format!("The new version could not be started ({e}). Start the manager again yourself."))) {
            Ok(_) => app.back.ctx().send_viewport_cmd(ViewportCommand::Close),
            Err(e) => app.end(move |_| (e, Tone::Error)),
        });
    }

    pub fn updates_box(&mut self, ui: &mut Ui) {
        words(ui, &format!("This is version {}. New ones come from the manager's page on GitHub; nothing about you or your game is sent there.", env!("CARGO_PKG_VERSION")), crate::settings::PANEL_NOTE);
        let on = !is_off(&self.back.home);
        if crate::settings::check(ui, "updates", on, "Look for new versions at every start and get them ready", true) {
            if let Err(e) = fs::write(self.back.home.join(FILE), json!({"off": on}).to_string()) { self.upd.said = Said::bad(e.to_string()); }
            else if !on { self.ask_github(true); }
        }
        ui.add_space(10.0);
        if button(ui, &self.runs, "updates-look", "LOOK NOW", Kind::Ghost, false, !self.upd.working).clicked() { self.ask_github(true); }
        let said = self.upd.said.clone();
        crate::settings::said(ui, &said);
        let Some(before) = self.upd.before.get_or_insert_with(|| Loader::new(&self.back.home).ok().and_then(|l| l.update_before())).clone() else { return };
        ui.add_space(12.0);
        words(ui, &format!("Version {before} is still here, in case the new one doesn't work for you."), crate::settings::PANEL_NOTE);
        ui.add_space(8.0);
        let free = self.free() && !self.running() && self.mot_idle();
        if button(ui, &self.runs, "updates-back", &format!("GO BACK TO {before}"), Kind::Ghost, false, free).clicked() { self.change_version(before, true); }
    }

    /// A newer file of the real pitching motions than the one that is built.
    pub fn newer_motions(&self) -> bool { self.upd.motions["newer"] == true && !text(&self.upd.motions, "version").is_empty() }
}
