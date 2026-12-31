//! ROSTERS, two ways: the roster new saves start with (the changes are kept beside it; USE THIS ROSTER builds the mod
//! "My roster" from them), and the players inside a running save (kept in this window until WRITE INTO THE SAVE).
use std::collections::BTreeMap;

use eframe::egui::{self, Color32, Key, Rect, Ui, vec2};
use serde_json::{Map, Value, json};

use crate::league::*;
use crate::look::*;
use crate::settings::{Said, field, label};
use crate::{App, many, text};

const LEVELS: [&str; 5] = ["MLB", "AAA", "AA", "A+", "NO CLUB"];
/// The big league club each farm club belongs to, by its place in the game: 35 to 64 AAA, 65 to 94 AA, 95 to 124 A+.
const ORG: [u64; 90] = [
    4, 5, 3, 16, 18, 0, 19, 2, 17, 1, 6, 15, 23, 20, 21, 24, 22, 8, 9, 7, 26, 28, 27, 14, 10, 12, 25, 29, 11, 13,
    17, 26, 4, 1, 18, 2, 6, 23, 0, 7, 19, 29, 5, 21, 11, 20, 22, 15, 3, 16, 13, 8, 24, 27, 9, 25, 10, 14, 12, 28,
    21, 28, 27, 6, 12, 7, 16, 9, 24, 8, 20, 22, 0, 17, 2, 18, 19, 10, 3, 23, 1, 14, 15, 5, 29, 13, 25, 26, 11, 4
];
/// The club of the same organization at this level (0 MLB to 3 A+).
fn same_club(club: u64, level: usize) -> Option<u64> {
    let org = if club < 30 { club } else { *ORG.get(usize::try_from(club).ok()?.checked_sub(35)?)? };
    if level == 0 { return Some(org) }
    let first = 30 * level.checked_sub(1)?;
    ORG.get(first..first + 30)?.iter().position(|o| *o == org).map(|at| (35 + first + at) as u64)
}
const PITCHING: [&str; 8] = ["STAMINA", "PITCHING_CLUTCH", "HITS_PER_BF", "HITS_PER_BF_RGHT", "HR_PER_BF", "K_PER_BF_LEFT", "K_PER_BF_RIGHT", "BB_PER_BF"];
pub const NAME_RULE: &str = "Use letters, numbers, spaces and - ' . , & ( ) + only, up to 30 characters.";
const NEW_HINT: &str = "Your changes make a roster of your own. The one you start from stays as it is.";
const SAVE_HINT: &str = "You change players inside a franchise or career you are playing. Clubs, contracts and statistics stay as they are. New: try it on a save you can spare first. Your saves are backed up before every change.";

struct Pending { number: u64, last: String, values: Map<String, Value> }
#[derive(Default)]
pub struct Rosters {
    in_save: bool, data: Option<League>, level: usize, club: Option<u64>, man: Option<Player>, player: Option<Value>, form: BTreeMap<String, String>, query: String, trade: Option<Player>, said: Said, by_player: bool, foot2: f32,
    saves: Option<Vec<(String, String)>>, save: Option<String>, pending: BTreeMap<u64, Pending>, undo: bool, typed: Option<String>, name_said: String, turn: u64, foot: f32,
}

/// The same rule as in the core, which has the last word.
pub fn name_fits(t: &str) -> bool {
    let t = t.split(' ').filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" ");
    let letter = |c: char| c.is_ascii_alphanumeric() || ('\u{c0}'..='\u{24f}').contains(&c) && c != '×' && c != '÷';
    t.is_empty() || t.chars().count() <= 30 && t.chars().all(|c| letter(c) || " -'.,&()+".contains(c)) && t.chars().any(letter)
}
fn shown(v: &Value) -> String { v.as_str().map_or_else(|| v.to_string(), String::from) }

impl Rosters {
    fn is(&self, a: &Player, b: &Player) -> bool { if self.in_save { a.row == b.row } else { a.same(b) } }
    fn picked(&self) -> Option<&Player> { let man = self.man.as_ref()?; self.data.as_ref()?.players.iter().find(|p| self.is(p, man)) }
    /// Puts the waiting values of a player into his line of the list; `was` first when they are taken back.
    fn show_values(&mut self, row: u64, was: Option<&Value>) {
        let wait = self.pending.get(&row);
        let Some(p) = self.data.as_mut().and_then(|d| d.players.iter_mut().find(|p| p.row == row)) else { return };
        for v in was.and_then(Value::as_object).into_iter().chain(wait.map(|w| &w.values)) {
            if let Some(t) = v.get("FIRST_NAME").and_then(Value::as_str) { p.first = t.into(); }
            if let Some(t) = v.get("LAST_NAME").and_then(Value::as_str) { p.shown = t.into(); }
            if let Some(n) = v.get("JERSEY").and_then(Value::as_u64) { p.jersey = n; }
            if let Some(t) = v.get("BATS").and_then(Value::as_str) { p.bats = t.into(); }
            if let Some(t) = v.get("THROWS").and_then(Value::as_str) { p.throws = t.into(); }
        }
        p.changed = wait.is_some();
        p.renamed();
    }
    fn fill(&mut self) { self.form = self.player.as_ref().and_then(|d| d["now"].as_object()).into_iter().flatten().map(|(k, v)| (k.clone(), shown(v))).collect(); }
}

impl App {
    pub fn open_rosters(&mut self) {
        self.page = crate::Page::Rosters;
        if self.ros.pending.is_empty() { (self.ros.said, self.ros.by_player) = (Said::default(), false); }
        self.load_rosters();
    }
    fn load_rosters(&mut self) {
        self.ros.turn += 1;
        let turn = self.ros.turn;
        if !self.ros.in_save {
            self.back.beside(|me| me.logged("roster", b"{}").map(League::read), move |app, got| {
                if turn != app.ros.turn { return }
                match got { Ok(d) => app.ros.data = Some(d), Err(e) => { app.ros.data = None; app.ros.said = Said::bad(e); } }
                app.load_player();
            });
            return;
        }
        self.back.call("running/list", json!({}), Box::new(move |app, got| {
            if turn != app.ros.turn { return }
            let saves: Vec<(String, String)> = match got { Ok(v) => v["saves"].as_array().into_iter().flatten().map(|s| (text(s, "id").into(), text(s, "name").into())).collect(), Err(e) => { app.ros.data = None; app.ros.said = Said::bad(e); return } };
            if !saves.iter().any(|s| Some(&s.0) == app.ros.save.as_ref()) { app.ros.save = saves.first().map(|s| s.0.clone()); app.ros.pending.clear(); app.ros.data = None; }
            app.ros.saves = Some(saves);
            let Some(id) = app.ros.save.clone() else { app.ros.data = None; return };
            if app.ros.data.is_none() { app.ros.said = Said::plain("Opening the save …"); }
            app.back.beside(move |me| me.logged("running/open", json!({"id": id}).to_string().as_bytes()).map(League::read), move |app, got| {
                if turn != app.ros.turn { return }
                match got {
                    Ok(d) => { if app.ros.said.0 == "Opening the save …" { app.ros.said = Said::default(); } app.ros.data = Some(d); for row in app.ros.pending.keys().copied().collect::<Vec<_>>() { app.ros.show_values(row, None); } }
                    Err(e) => { app.ros.data = None; app.ros.said = Said::bad(e); }
                }
                app.load_player();
            });
        }));
    }
    /// Fetches the values of the picked player.
    fn load_player(&mut self) {
        let Some(p) = self.ros.picked().cloned() else { self.ros.player = None; return };
        let (turn, save) = (self.ros.turn, self.ros.in_save);
        let (what, body) = if save { ("running/player", json!({"id": self.ros.save, "row": p.row})) } else { ("roster/player", json!({"man": p.man()})) };
        self.back.call(what, body, Box::new(move |app, got| {
            if turn != app.ros.turn || app.ros.picked().is_none_or(|now| !app.ros.is(now, &p)) { return }
            match got {
                Ok(mut d) => {
                    if let Some(wait) = app.ros.pending.get(&p.row).filter(|_| save) { for (k, v) in &wait.values { d["now"][k] = v.clone(); } }
                    app.ros.player = Some(d);
                    app.ros.fill();
                }
                Err(e) => { app.ros.player = None; app.ros.said = Said::bad(e); }
            }
        }));
    }
    /// A change that is kept at once; the page is read again after it.
    fn ros_send(&mut self, what: &str, body: Value, done: impl FnOnce(&mut App, &Value) -> String + Send + 'static) {
        if self.busy.is_some() { return }
        let again = what != "roster/edit";
        self.ros.by_player = ["roster/edit", "roster/forget"].contains(&what);
        self.change(what, body, move |app, got| {
            match got {
                Ok(v) => { app.ros.said = Said::ok(done(app, &v)); app.load_rosters(); }
                Err(e) => { app.ros.said = Said::bad(e); if again { app.load_rosters(); } } // what was typed stays
            }
        });
    }
    fn pick_man(&mut self, p: Player) {
        if let Some(a) = self.ros.trade.take() {
            let words = format!("{} and {} change clubs.", a.name(), p.name());
            self.ros_send("roster/trade", json!({"a": a.man(), "b": p.man()}), move |_, _| words);
            return;
        }
        if p.club.is_some() { self.ros.club = p.club; }
        self.ros.man = Some(p);
        self.ros.player = None;
        (self.ros.said, self.ros.by_player) = (Said::default(), true);
        self.load_player();
    }
    /// Leaves what is not written yet only when the player says so.
    fn leave_save(&mut self, then: impl FnOnce(&mut App) + 'static) {
        if self.ros.pending.is_empty() { then(self); return }
        self.ask("Leave these changes?", "Your changes to this save are not written yet. They are lost if you go on.", "GO ON", |app, yes| if yes { app.ros.pending.clear(); then(app); });
    }
    fn change_way(&mut self, in_save: bool) {
        if self.ros.in_save == in_save || self.busy.is_some() { return }
        self.leave_save(move |app| {
            let foot = app.ros.foot;
            app.ros = Rosters { in_save, foot, turn: app.ros.turn, save: app.ros.save.take(), typed: app.ros.typed.take(), ..Default::default() };
            app.load_rosters();
        });
    }

    pub fn rosters_page(&mut self, ui: &mut Ui, room: Rect) {
        if self.ros.data.is_none() {
            let mut foot = 0.0;
            let runs = self.runs.clone();
            columns(room, |ui, n, rect| if n == 0 { column(ui, &runs, "ros-teams", rect, &mut foot, self, |ui, app| {
                app.ros_head(ui, "");
                if app.ros.in_save && app.ros.saves.as_ref().is_some_and(|s| !s.is_empty()) { app.save_select(ui); }
                let none = app.ros.in_save && app.ros.saves.as_ref().is_some_and(Vec::is_empty);
                let t = if none { "There is no franchise or career in your saves." } else if app.ros.said.0.is_empty() { "Reading the rosters …" } else { &app.ros.said.0 };
                hint(ui, t, if app.ros.said.1 == 2 { WARN } else { TEXT });
            }, None::<fn(&mut Ui, &mut App)>) }, ui);
            return;
        }
        let runs = self.runs.clone();
        let mut foot = self.ros.foot.max(60.0);
        let (mut none, mut low, some) = (0.0, self.ros.foot2.max(50.0), self.ros.player.is_some());
        columns(room, |ui, n, rect| match n {
            0 => column(ui, &runs, "ros-teams", rect, &mut foot, self, |ui, app| app.ros_clubs(ui), Some(|ui: &mut Ui, app: &mut App| app.ros_foot(ui))),
            1 => column(ui, &runs, "ros-team", rect, &mut none, self, |ui, app| app.ros_team(ui), None::<fn(&mut Ui, &mut App)>),
            _ => column(ui, &runs, "ros-player", rect, &mut low, self, |ui, app| app.ros_player(ui), some.then_some(|ui: &mut Ui, app: &mut App| app.ros_player_foot(ui))),
        }, ui);
        (self.ros.foot, self.ros.foot2) = (foot, low);
    }

    fn ros_head(&mut self, ui: &mut Ui, count: &str) {
        title(ui, "ROSTERS", count);
        let now = self.ros.in_save;
        let mut to = None;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
            for (save, key, name) in [(false, "ros-way:new", "FOR NEW SAVES"), (true, "ros-way:save", "IN A RUNNING SAVE")] { if pill(ui, &self.runs, key, name, true, now == save).clicked() { to = Some(save); } }
        });
        if let Some(save) = to { self.change_way(save); }
        ui.add_space(8.0);
        hint(ui, if self.ros.in_save { SAVE_HINT } else { NEW_HINT }, dim());
    }
    fn save_select(&mut self, ui: &mut Ui) {
        let all = self.ros.saves.clone().unwrap_or_default();
        let now = self.ros.save.clone().unwrap_or_default();
        if let Some(id) = labelled(ui, "SAVE", |ui, w| select(ui, "ros-base", &all, &now, w, None, true)) {
            self.leave_save(move |app| { (app.ros.save, app.ros.data, app.ros.man, app.ros.player, app.ros.undo, app.ros.said) = (Some(id), None, None, None, false, Said::default()); app.load_rosters(); });
        }
    }

    fn ros_clubs(&mut self, ui: &mut Ui) {
        let save = self.ros.in_save;
        let raw = |app: &App, key: &str| app.ros.data.as_ref().map_or(Value::Null, |d| d.raw[key].clone());
        let count = if save { many(self.ros.pending.len(), "PLAYER", "PLAYERS") } else { many(raw(self, "changes").as_u64().unwrap_or(0) as usize, "CHANGE", "CHANGES") };
        self.ros_head(ui, &count);
        if save { self.save_select(ui); } else {
            let bases: Vec<(String, String)> = raw(self, "bases").as_array().into_iter().flatten().map(|b| (text(b, "id").into(), text(b, "name").into())).collect();
            let base = raw(self, "base");
            if let Some(id) = labelled(ui, "START FROM", |ui, w| select(ui, "ros-base", &bases, base.as_str().unwrap_or(""), w, None, true)) { self.ros_send("roster/base", json!({"id": id}), |_, _| "Your changes are shown on this roster now.".into()); }
            let kept = raw(self, "name").as_str().unwrap_or("").to_string();
            let mut typed = self.ros.typed.clone().unwrap_or_else(|| kept.clone());
            let good = name_fits(&typed);
            let r = labelled(ui, "NAME", |ui, w| field(ui, "ros-name", &mut typed, w, 30, "My roster", (!good).then_some(Color32::from_rgb(0xff, 0x8a, 0x7a)), true));
            if r.changed() { self.ros.typed = Some(typed.clone()); self.ros.name_said.clear(); }
            if r.lost_focus() && self.ros.typed.is_some() && name_fits(&typed) && self.ros.typed.as_deref() != Some(&kept) { self.keep_name(typed.clone(), |_| {}); }
            let bad = if !name_fits(&typed) { NAME_RULE } else { &self.ros.name_said };
            if !bad.is_empty() { hint(ui, bad, Color32::from_rgb(0xff, 0xb3, 0xa7)); }
            let (free, added) = (self.busy.is_none(), raw(self, "added") == true);
            let mut act = 0;
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                if button(ui, &self.runs, "ros-add", "ADD A ROSTER", Kind::Ghost, true, free).on_hover_text("From a zip or its BIN files, also from the Switch version. You can drop them onto this window too.").clicked() { act = 1; }
                if button(ui, &self.runs, "ros-add-folder", "FROM A FOLDER", Kind::Ghost, true, free).on_hover_text("Finds the roster in a folder, whatever else is in it.").clicked() { act = 2; }
                if added && button(ui, &self.runs, "ros-remove", "REMOVE IT", Kind::Ghost, true, free).on_hover_text("Sends the roster you start from to the Recycle Bin.").clicked() { act = 3; }
            });
            ui.add_space(6.0);
            if !added { hint(ui, "Have you downloaded a roster? Press ADD A ROSTER and choose its zip. It has to be made for this update of the game.", white(0.76)); ui.add_space(6.0); }
            match act {
                1 | 2 => self.choose_roster_files(act == 2),
                3 => if let Some(id) = base.as_str().map(String::from) {
                    let name = bases.iter().find(|b| b.0 == id).map_or(id.clone(), |b| b.1.clone());
                    self.confirm(format!("REMOVE {name}?"), "The roster goes to the Recycle Bin. You can put it back from there.", "REMOVE", move |app, yes| if yes {
                        app.ros_send("roster/remove", json!({"id": id}), |app, v| { app.look(); format!("{} is in the Recycle Bin.", text(v, "name")) });
                    });
                },
                _ => {}
            }
        }
        ui.add_space(4.0);
        let wide = ui.available_width();
        field(ui, "ros-search", &mut self.ros.query, wide, 60, "Search clubs and players", None, true);
        ui.add_space(8.0);
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(5.0, 5.0);
            for (n, name) in LEVELS.iter().enumerate() {
                if small_pill(ui, &self.runs, &format!("ros-level:{name}"), name, self.ros.level == n && self.ros.query.is_empty()).clicked() { self.ros.level = n; self.ros.query.clear(); self.ros.club = self.ros.club.and_then(|club| same_club(club, n)); }
            }
        });
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        let find = self.ros.query.trim().to_lowercase();
        let (mut club, mut man) = (None, None);
        if let Some(d) = &self.ros.data {
            let (clubs, players) = if !find.is_empty() { d.found(&find) } else if self.ros.level == 4 {
                let mut free: Vec<&Player> = d.players.iter().filter(|p| p.club.is_none()).collect();
                free.sort_by_key(|p| std::cmp::Reverse(p.overall));
                (vec![], free)
            } else { (d.clubs.iter().filter(|c| c.level == LEVELS[self.ros.level]).collect(), vec![]) };
            if clubs.is_empty() && players.is_empty() { hint(ui, "Nothing found.", dim()); }
            for c in clubs { if plain_row(ui, &format!("ros-club:{}", c.t), self.ros.club == Some(c.t), &c.full, &c.short, false, wide) { club = Some(c.t); } }
            for p in players { if self.ros_row(ui, p, "", "list") { man = Some(p.clone()); } }
        }
        if club.is_some() { self.ros.club = club; }
        if let Some(p) = man { self.pick_man(p); }
        ui.spacing_mut().item_spacing.y = 0.0;
        if save { return }
        let trades = raw(self, "trades");
        let trades: Vec<&Value> = trades.as_array().into_iter().flatten().collect();
        if !trades.is_empty() { ui.add_space(14.0); words(ui, "TRADES", HEAD); ui.add_space(6.0); }
        for (n, t) in trades.iter().enumerate() {
            let name = |m: &Value| self.ros.data.as_ref().and_then(|d| d.players.iter().find(|p| m["number"] == p.number && m["last"] == p.last.as_str()).map(Player::name)).unwrap_or_else(|| text(m, "last").into());
            let g = lay(ui, &format!("{} for {}", name(&t[0]), name(&t[1])), ty(Cut::Body, 14.0, TEXT).line(1.3), wide - 110.0, None);
            let (_, rect) = ui.allocate_space(vec2(wide, g.size().y.max(32.0) + 6.0));
            paint(ui.painter(), egui::pos2(rect.left(), rect.center().y - g.size().y / 2.0), g);
            let mut right = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(egui::Layout::right_to_left(egui::Align::Center)));
            if button(&mut right, &self.runs, &format!("ros-untrade:{n}"), "TAKE BACK", Kind::Ghost, true, self.busy.is_none()).clicked() { self.ros_send("roster/untrade", json!({"at": n}), |_, _| "The trade is taken back.".into()); }
        }
        let bases = raw(self, "bases");
        ui.add_space(8.0);
        if raw(self, "newer") == true {
            let base = raw(self, "base");
            let name = bases.as_array().into_iter().flatten().find(|b| b["id"] == base).map_or("The roster", |b| text(b, "name"));
            hint(ui, &format!("{name} was updated. Press USE THIS ROSTER to get your changes on the new version."), WARN);
        }
        for n in raw(self, "notes").as_array().into_iter().flatten().filter_map(Value::as_str) { hint(ui, n, WARN); }
    }
    fn ros_row(&self, ui: &mut Ui, p: &Player, role: &str, at: &str) -> bool {
        player_row(ui, &format!("ros-{at}:{}", p.row), self.ros.man.as_ref().is_some_and(|m| self.ros.is(m, p)), p, role, &format!("{}/{} · {}", p.bats, p.throws, p.overall), if p.changed { "CHANGED" } else { "" })
    }

    fn keep_name(&mut self, name: String, then: impl FnOnce(&mut App) + Send + 'static) {
        let sent = name.clone();
        self.back.call("roster/name", json!({"name": name}), Box::new(move |app, got| match got {
            Ok(v) => { if let Some(d) = &mut app.ros.data { d.raw["name"] = v["name"].clone(); } if app.ros.typed.as_ref() == Some(&sent) { app.ros.typed = None; } then(app); }
            Err(e) => app.ros.name_said = e,
        }));
    }
    fn use_roster(&mut self) {
        if self.busy.is_some() { return }
        if let Some(name) = self.ros.typed.clone() {
            if !name_fits(&name) { self.ros.by_player = false; self.ros.said = Said::bad(NAME_RULE); return }
            self.keep_name(name, |app| if app.ros.typed.is_none() { app.use_roster() });
            return;
        }
        self.ros.by_player = false;
        self.ros.said = Said::plain("Building your roster …");
        let name = self.ros.data.as_ref().map_or(String::new(), |d| text(&d.raw, "name").into());
        self.ros_send("roster/use", json!({}), move |app, r| {
            app.look();
            [format!("{name} is on.")].into_iter().chain(r["notes"].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from))).collect::<Vec<_>>().join(" ")
        });
    }
    fn ros_foot(&mut self, ui: &mut Ui) {
        let free = self.busy.is_none();
        let small = |ui: &mut Ui, t: &str| words(ui, t, crate::settings::HINT);
        if self.ros.in_save {
            small(ui, "Close the game and FastballX first. The manager backs up your saves before it writes.");
            if !self.ros.pending.is_empty() {
                ui.add_space(8.0);
                if button(ui, &self.runs, "ros-write", "WRITE INTO THE SAVE", Kind::Mint, false, free).clicked() { self.write_save(); }
            } else if self.ros.undo {
                ui.add_space(8.0);
                if button(ui, &self.runs, "ros-undo", "UNDO", Kind::Ghost, false, free).clicked() {
                    self.ask("Take the last change back?", "All your saves go back to how they were right before it. If you have played since, that is gone too; it is kept in a backup.", "TAKE IT BACK", |app, yes| if yes {
                        app.ros_send("running/undo", json!({}), |app, _| { app.ros.undo = false; "The change is taken back.".into() });
                    });
                }
            }
        } else {
            small(ui, "Close the game first. It counts for what you start after that; running saves keep their players.");
            ui.add_space(8.0);
            let d = self.ros.data.as_ref().map(|d| &d.raw);
            let in_it = d.is_some_and(|d| d["on"] == true && d["waiting"] != true && d["newer"] != true);
            if button(ui, &self.runs, "ros-use", if in_it { "PUT IT IN AGAIN" } else { "USE THIS ROSTER" }, Kind::Mint, false, free).clicked() { self.use_roster(); }
        }
        if !self.ros.by_player { let s = self.ros.said.clone(); crate::settings::said(ui, &s); }
    }
    fn write_save(&mut self) {
        let changes: Vec<Value> = self.ros.pending.iter().map(|(row, p)| json!({"row": row, "number": p.number, "last": p.last, "values": p.values})).collect();
        let n = changes.len();
        self.ros.by_player = false;
        self.ros.said = Said::plain("Writing into the save …");
        let id = self.ros.save.clone();
        self.ros_send("running/write", json!({"id": id, "changes": changes}), move |app, _| { app.ros.pending.clear(); app.ros.undo = true; format!("{n} {} changed in the save.", if n == 1 { "player is" } else { "players are" }) });
    }

    fn ros_team(&mut self, ui: &mut Ui) {
        let Some(club) = self.ros.data.as_ref().and_then(|d| d.club(self.ros.club)).cloned() else { hint(ui, "Pick a club.", dim()); return };
        title(ui, &club.full, &club.level);
        if let Some(t) = &self.ros.trade { hint(ui, &format!("Pick the {} who comes for {}, from any club.", t.pos, t.name()), MINT); }
        let mut man = None;
        if let Some(d) = &self.ros.data {
            let men = d.team(club.t);
            for (head, pitch) in [("PITCHERS", true), ("POSITION PLAYERS", false)] {
                ui.add_space(8.0);
                words(ui, head, HEAD);
                ui.add_space(6.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                for p in men.iter().filter(|p| (p.slot < 30) == pitch) { if self.ros_row(ui, p, if !pitch { "" } else if p.slot < 5 { "SP" } else if p.slot == 5 { "CP" } else { "RP" }, "man") { man = Some((*p).clone()); } }
                ui.spacing_mut().item_spacing.y = 0.0;
            }
        }
        if let Some(p) = man { self.pick_man(p); }
    }

    fn ros_player(&mut self, ui: &mut Ui) {
        let (Some(p), Some(d)) = (self.ros.picked().cloned(), self.ros.player.clone()) else { hint(ui, "Pick a player.", dim()); return };
        title(ui, &p.name(), &format!("{} · #{} · {}", p.pos, p.jersey, p.overall));
        let club = self.ros.data.as_ref().and_then(|l| l.club(p.club)).map(|c| c.full.clone());
        hint(ui, club.as_deref().unwrap_or("No club"), dim());
        let save = self.ros.in_save;
        let own = |f: &str| PITCHING.contains(&f) == (p.pos == "P") || ["POTENTIAL", "DURABILITY"].contains(&f);
        let rated: Vec<(String, String)> = self.ros.data.as_ref().and_then(|l| l.raw["fields"].as_array().cloned()).unwrap_or_default().iter().map(|f| (shown(&f[0]), shown(&f[1]))).filter(|f| own(&f.0)).collect();
        let hands = |all: &str| all.chars().map(|c| (c.to_string(), c.to_string())).collect::<Vec<_>>();
        let mut enter = false;
        let mut cell = |ui: &mut Ui, app: &mut App, f: &str, name: &str, wide: f32| {
            let changed = d["now"][f] != d["was"][f];
            let edge = changed.then_some(MINT);
            let r = ui.allocate_ui(vec2(wide, 60.0), |ui| ui.vertical(|ui| {
                ui.set_width(wide);
                label(ui, name);
                let v = app.ros.form.entry(f.to_string()).or_default();
                if f == "BATS" || f == "THROWS" { if let Some(to) = select(ui, &format!("ros-{f}"), &hands(if f == "BATS" { "RLS" } else { "RL" }), v, wide, edge, true) { *v = to; } }
                else {
                    let r = field(ui, &format!("ros-{f}"), v, wide, if f.ends_with("NAME") { 15 } else { 3 }, "", edge, true);
                    enter |= r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                }
            })).response;
            if changed { r.on_hover_text(format!("{}{}", if save { "In the save: " } else { "In the roster itself: " }, shown(&d["was"][f]))); }
        };
        let full = ui.available_width();
        for (f, name) in [("FIRST_NAME", "First name"), ("LAST_NAME", "Last name")] { cell(ui, self, f, name, full); ui.add_space(8.0); }
        let n = ((full + 12.0) / 142.0).floor().max(1.0);
        let wide = ((full - 12.0 * (n - 1.0)) / n).floor();
        let mut all: Vec<(String, String)> = [("JERSEY", "Number"), ("BATS", "Bats"), ("THROWS", "Throws"), ("HEIGHT", "Height (inches)")].map(|(a, b)| (a.into(), b.into())).into();
        all.extend(rated);
        for line in all.chunks(n as usize) {
            // the names of a line can need two lines: the fields still stand side by side
            let tall = line.iter().map(|(_, name)| lay(ui, &name.to_uppercase(), ty(Cut::Body, 13.0, dim()).spaced(0.08), wide, None).size().y).fold(0.0, f32::max);
            ui.horizontal_top(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                for (f, name) in line {
                    let h = lay(ui, &name.to_uppercase(), ty(Cut::Body, 13.0, dim()).spaced(0.08), wide, None).size().y;
                    ui.vertical(|ui| { ui.add_space(tall - h); cell(ui, self, f, name, wide); });
                }
            });
            ui.add_space(8.0);
        }
        if self.mods().iter().any(|m| ps5_mods::names::is(text(m, "id"))) {
            hint(ui, if p.pos == "P" { "With Real Baseball Overhaul, a real pitcher's speed, break and pitches come from real life. Ratings you change count on top of the MLB numbers." } else { "With Real Baseball Overhaul, real players start from their MLB numbers. A higher rating counts on top of them." }, dim());
        }
        hint(ui, if save { "The overall in the save stays as it is until the game works it out again." } else { "The game works out the overall itself from the ratings when it loads a roster." }, dim());
        if enter && self.busy.is_none() { self.save_player(p, d); }
    }

    fn ros_player_foot(&mut self, ui: &mut Ui) {
        let (Some(p), Some(d)) = (self.ros.picked().cloned(), self.ros.player.clone()) else { return };
        let save = self.ros.in_save;
        let free = self.busy.is_none();
        let changed = d["now"].as_object().into_iter().flatten().any(|(k, v)| *v != d["was"][k]);
        let mut act = 0;
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            if button(ui, &self.runs, "ros-save", "SAVE PLAYER", Kind::Mint, true, free).clicked() { act = 1; }
            if p.club.is_some() && !save && button(ui, &self.runs, "ros-trade", if self.ros.trade.is_some() { "STOP THE TRADE" } else { "TRADE THIS PLAYER" }, Kind::Ghost, true, free).clicked() { act = 2; }
            if changed && button(ui, &self.runs, "ros-forget", "PUT THIS PLAYER BACK", Kind::Ghost, true, free).clicked() { act = 3; }
        });
        if self.ros.by_player { let s = self.ros.said.clone(); crate::settings::said(ui, &s); }
        match act {
            1 if free => self.save_player(p, d),
            2 => self.ros.trade = if self.ros.trade.is_some() { None } else { Some(p) },
            3 if save => {
                self.ros.by_player = true;
                self.ros.pending.remove(&p.row);
                self.ros.show_values(p.row, Some(&d["was"]));
                let mut d = d; d["now"] = d["was"].clone();
                self.ros.player = Some(d);
                self.ros.fill();
                self.ros.said = Said::plain(format!("{} is back to how it was.", self.ros.picked().map_or(String::new(), Player::name)));
            }
            3 => { let name = p.name(); self.ros_send("roster/forget", json!({"man": p.man()}), move |_, _| format!("{name} is back to how it was.")) }
            _ => {}
        }
    }

    fn save_player(&mut self, p: Player, d: Value) {
        self.ros.by_player = true;
        let mut values = Map::new();
        for (f, t) in &self.ros.form {
            let v = if d["was"][f].is_number() { t.trim().parse::<u64>().map_or(json!(t), |n| json!(n)) } else { json!(t.trim()) };
            if v != d["now"][f] { values.insert(f.clone(), v); }
        }
        if values.is_empty() { self.ros.said = Said::plain("Nothing was changed."); return }
        if values.contains_key("FIRST_NAME") || values.contains_key("LAST_NAME") {
            let words = format!("Real Baseball Overhaul knows real players by their name. If {} gets another one, the real pitches and the real swing are lost.", p.name());
            self.ask("Change the name?", words, "CHANGE THE NAME", move |app, yes| if yes { app.send_player(p, d, values) });
        } else { self.send_player(p, d, values); }
    }
    fn send_player(&mut self, p: Player, d: Value, values: Map<String, Value>) {
        if !self.ros.in_save {
            let name = p.name();
            self.ros_send("roster/edit", json!({"man": p.man(), "values": values}), move |_, _| format!("{name} is changed. USE THIS ROSTER puts it into the game."));
            return;
        }
        for (f, v) in &values {
            let bad = match f.as_str() {
                "FIRST_NAME" | "LAST_NAME" => { let t = v.as_str().unwrap_or(""); (t.is_empty() || t.chars().count() > 15 || t.chars().any(|c| !(' '..='\u{ff}').contains(&c))).then_some("A name has 1 to 15 plain letters.") }
                "BATS" | "THROWS" => None,
                "HEIGHT" => (!v.as_u64().is_some_and(|n| (60..=90).contains(&n))).then_some("The height goes from 60 to 90 inches."),
                "POTENTIAL" if v.as_u64().is_some_and(|n| n <= 99 && Some(n) < d["overall"].as_u64()) => Some("The potential cannot be below the overall."),
                _ => (!v.as_u64().is_some_and(|n| n <= 99)).then_some("Type whole numbers from 0 to 99."),
            };
            if let Some(words) = bad { self.ros.said = Said::bad(words); return }
        }
        let mut all = self.ros.pending.remove(&p.row).map_or_else(Map::new, |w| w.values);
        all.extend(values);
        all.retain(|f, v| *v != d["was"][f]);
        let mut d = d;
        d["now"] = d["was"].clone();
        for (f, v) in &all { d["now"][f] = v.clone(); }
        if !all.is_empty() { self.ros.pending.insert(p.row, Pending { number: p.number, last: p.last, values: all }); }
        self.ros.show_values(p.row, Some(&d["was"]));
        self.ros.player = Some(d);
        self.ros.fill();
        self.ros.said = Said::plain(format!("{} is noted. WRITE INTO THE SAVE puts it in.", self.ros.picked().map_or(String::new(), Player::name)));
    }
}

/// A name of 86 wide before something that takes the rest.
fn labelled<R>(ui: &mut Ui, name: &str, body: impl FnOnce(&mut Ui, f32) -> R) -> R {
    let r = ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 0.0;
        let (_, rect) = ui.allocate_space(vec2(86.0, 40.0));
        beside(ui, rect.left(), rect.center().y, name, ty(Cut::Body, 13.0, dim()), 80.0);
        let w = ui.available_width();
        body(ui, w)
    }).inner;
    ui.add_space(6.0);
    r
}

#[cfg(test)]
mod tests {
    #[test]
    fn every_club_has_one_at_each_level() {
        for org in 0..30 {
            let all: Vec<u64> = (0..4).map(|level| super::same_club(org, level).unwrap()).collect();
            assert!(all[0] == org && (35..65).contains(&all[1]) && (65..95).contains(&all[2]) && (95..125).contains(&all[3]));
            for club in &all { assert_eq!((0..4).map(|level| super::same_club(*club, level).unwrap()).collect::<Vec<_>>(), all); }
        }
        assert_eq!((super::same_club(0, 4), super::same_club(32, 1), super::same_club(140, 1)), (None, None, None));
    }
    use super::*;
    #[test]
    fn names() {
        for good in ["", "My roster", "Jörg's (2) & Co.", "Žiga 27"] { assert!(name_fits(good), "{good}"); }
        for bad in ["a/b", "x\\y", "---", "a:b", "né×", "😀", "1234567890123456789012345678901"] { assert!(!name_fits(bad), "{bad}"); }
    }
}
