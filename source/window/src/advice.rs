//! What a player is told once: after the first start that Real Baseball Overhaul is there to be switched on, and the first time it is
//! on, which settings in the game go with it. One question at a time, and the one about the motions comes after both.

use serde_json::{Value, json};

use crate::{App, text};

/// Written once the settings were read.
const SETTINGS: &str = "settings-shown.json";
/// Written once the big mod was recommended.
const FIRST: &str = "first-start.json";
const TITLE: &str = "Recommended game settings";
const RECOMMEND: &str = "This is the main mod. It changes how pitching, hitting, fielding and umpires work, based on big league data, and it comes with a 2027 roster.\n\nYou can turn off single parts, or all of it, at any time.";

/// By the names the game has for them.
fn settings() -> String {
    "For Real Baseball Overhaul, set these in the game:\n\n\
     • Gameplay Style: Simulation\n\
     • Fastball Pitch Speed and Offspeed Pitch Speed: +5 each. Lower than that, pitches are slower than in real life.\n\
     • Hitting and pitching difficulty: Dynamic, if your usual level is too hard now. The game then moves you up or down as you play.\n\n\
     Expect hitting to be much harder than before, and pitching maybe a little easier, but both to feel much more rewarding.".into()
}

/// `fresh`: this folder had no state when the manager started, so it is somebody's first time here.
#[derive(Default)]
pub struct Advice { fresh: bool, later: bool, asked: bool }
impl Advice { pub fn new(fresh: bool) -> Self { Advice { fresh, ..Advice::default() } } }

pub(crate) fn has(m: &Value, on: bool) -> bool { m["parts"].as_array().is_some_and(|all| all.iter().any(|p| p["id"] == "pitch_speed" && (!on || p["on"] == true))) }

impl App {
    /// After every look at the state: the next thing to say, if nothing else is being said.
    pub fn offers(&mut self) {
        if !self.quiet() || self.adv.asked { return }
        if self.first_time().is_none() && !self.settings_due() { self.offer_motions(); return }
        self.adv.asked = true;
        // what a start still has to say stands in the queue before this, and one thing after it
        self.back.call("running", json!({}), Box::new(|app, _| app.back.call("running", json!({}), Box::new(|app, _| {
            app.adv.asked = false;
            if !app.quiet() { return } // the next look tries again
            if let Some(id) = app.first_time() { app.recommend(id) } else if app.settings_due() { app.show_settings(true) }
        }))));
    }
    pub(crate) fn quiet(&self) -> bool {
        self.loaded && self.ask.is_none() && self.free() && self.sheet.is_none() && !self.running() && self.mot_idle() && self.upd.news.is_none()
    }
    /// The mod to recommend: nothing is on yet, and nobody was asked before.
    fn first_time(&self) -> Option<String> {
        if !self.adv.fresh || self.back.home.join(FIRST).exists() || self.mods().iter().any(|m| text(m, "mode") != "off") { return None }
        self.mods().iter().find(|m| has(m, false)).map(|m| text(m, "id").to_string())
    }
    fn settings_due(&self) -> bool {
        !self.adv.later && !self.back.home.join(SETTINGS).exists() && self.mods().iter().any(|m| text(m, "mode") == "on" && has(m, true))
    }
    fn recommend(&mut self, id: String) {
        self.ask("Switch on Real Baseball Overhaul?", RECOMMEND, "SWITCH IT ON", move |app, yes| {
            let _ = std::fs::write(app.back.home.join(FIRST), json!({"yes": yes}).to_string());
            if yes { app.toggle(&id); }
        });
        if let Some(ask) = &mut self.ask { ask.no = "NOT NOW".into(); }
    }
    /// `first`: shown by itself. From the card it only closes.
    pub fn show_settings(&mut self, first: bool) {
        self.ask(TITLE, settings(), "GOT IT", move |app, yes| {
            if yes { let _ = std::fs::write(app.back.home.join(SETTINGS), "{}"); } else if first { app.adv.later = true; }
            app.offers();
        });
        if let Some(ask) = &mut self.ask { ask.no = if first { "REMIND ME LATER" } else { "CLOSE" }.into(); }
    }
}
