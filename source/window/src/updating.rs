//! New versions of the manager: it looks once a start, fetches quietly, and one click puts the new one in. The core does the work
//! (update.rs); here are when it is asked, the button beside PLAY and the box in SETTINGS.
use std::fs;
use std::path::Path;
use std::time::{Duration, Instant};

use eframe::egui::{Rect, Stroke, StrokeKind, Ui, UiBuilder, ViewportCommand, pos2, vec2};
use ps5_mods::{Loader, port};
use serde_json::{Value, json};

use crate::look::*;
use crate::settings::Said;
use crate::{App, Page, Tone, text};

/// A manager that stays open looks again after this time.
const AGAIN: Duration = Duration::from_secs(3 * 3600);
/// Room of the banner on HOME, with the gap below it.
const BANNER: f32 = 84.0;
const PAGE: &str = "https://github.com/987G/fbx-mod-manager/releases/latest";
const FILE: &str = "updates.json";
fn is_off(home: &Path) -> bool { fs::read(home.join(FILE)).ok().and_then(|b| serde_json::from_slice::<Value>(&b).ok()).is_some_and(|v| v["off"] == true) }

#[derive(Default)]
pub struct Updating { finished: bool, asked: Option<Instant>, working: bool, ready: Option<String>, /** what the update that just ended has to say; stays until something is changed */ pub news: Option<String>, pub motions: Value, said: Said, before: Option<Option<String>> }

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

    /// At the start, and again now and then while the window stays open. Beside everything else: nothing in the window waits for the internet.
    pub fn look_for_update(&mut self) {
        if self.upd.ready.is_some() || self.upd.asked.is_some_and(|at| at.elapsed() < AGAIN) { return }
        self.upd.asked = Some(Instant::now());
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
                    app.upd.said = match (&app.upd.ready, v["stays"].as_str()) { (_, Some(why)) => Said::plain(why), (Some(new), _) => Said::ok(format!("Version {new} is here. UPDATE NOW on HOME puts it in.")), _ => Said::plain("You have the newest version.") };
                }
                Err(e) => if by_hand { app.upd.said = Said::bad(e) }, // without the internet everything else works as ever
            }
        });
    }

    /// The button beside PLAY; returns how much room it takes.
    pub fn update_button(&mut self, ui: &mut Ui, right: f32, mid: f32) {
        let Some(new) = self.upd.ready.clone().filter(|_| self.update_below()) else { return };
        let on = self.free() && !self.running() && self.mot_idle();
        let place = Rect::from_min_size(eframe::egui::pos2(right - 200.0, mid - 22.0), vec2(200.0, 44.0));
        let mut inner = ui.new_child(UiBuilder::new().max_rect(place).id_salt("update"));
        let runs = self.runs.clone();
        if wide_button(&mut inner, &runs, "update-now", &format!("UPDATE TO {new}"), Kind::Mint, 200.0, on).on_hover_text("The manager starts again with the new version. Your mods stay switched as they are.").clicked() { self.update_now(new); }
    }
    /// On HOME the banner has the button.
    pub fn update_below(&self) -> bool { self.upd.ready.is_some() && self.page != Page::Home }

    /// The top of HOME while a new version is on its way or ready. Gives back what is left of the page.
    pub fn update_banner(&mut self, ui: &mut Ui, room: Rect) -> Rect {
        let coming = port::fetching().filter(|_| self.upd.ready.is_none());
        let Some(new) = self.upd.ready.clone().or(coming.as_ref().map(|c| c.0.clone())) else { return room };
        let all = Rect::from_min_size(room.min, vec2(room.width(), BANNER - 14.0));
        self.runs.panel(ui.painter(), all);
        ui.painter().rect_stroke(all, 0.0, Stroke::new(2.0, MINT), StrokeKind::Inside);
        crate::trial::seen(ui, "update-banner", all);
        let narrow = all.width() < 700.0;
        let (now, news) = (if narrow { 150.0 } else { 190.0 }, if narrow { 0.0 } else { 140.0 });
        let left = all.left() + 18.0;
        let wide = all.right() - left - now - news - 44.0;
        let free = self.free() && !self.running() && self.mot_idle();
        let under = if coming.is_some() { "Downloading. You can go on using the manager." }
            else if self.running() { "Close the game to update." }
            else { "One click, usually done in a few seconds. Your mods stay switched as they are." };
        paint(ui.painter(), pos2(left, all.top() + 9.0), lay(ui, &format!("VERSION {new} IS OUT"), ty(Cut::Head, 24.0, TEXT).italic(), wide, Some(1)));
        paint(ui.painter(), pos2(left, all.top() + 41.0), lay(ui, under, ty(Cut::Body, 15.0, white(0.76)), wide, Some(1)));
        let runs = self.runs.clone();
        let mut at = |x: f32, w: f32, name: &str| ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(x, all.center().y - 22.0), vec2(w, 44.0))).id_salt(name));
        if let Some((_, done)) = coming {
            let mut place = at(all.right() - 16.0 - now - news, now + news, "banner-bar");
            place.add_space(4.0);
            crate::motions::bar(&mut place, done);
            words(&mut place, &format!("{:.0} %", done * 100.0), ty(Cut::Bold, 15.0, MINT));
            ui.ctx().request_repaint_after(Duration::from_millis(150));
        } else {
            let update = wide_button(&mut at(all.right() - 13.0 - now, now, "banner-now"), &runs, "update-now", "UPDATE NOW", Kind::Mint, now, free).clicked();
            if news > 0.0 && wide_button(&mut at(all.right() - 23.0 - now - news, news, "banner-news"), &runs, "update-news", "WHAT'S NEW", Kind::Ghost, news, true).clicked() {
                let _ = std::process::Command::new("explorer.exe").arg(PAGE).spawn();
            }
            if update { self.update_now(new); }
        }
        Rect::from_min_max(pos2(room.left(), room.top() + BANNER), room.max)
    }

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
