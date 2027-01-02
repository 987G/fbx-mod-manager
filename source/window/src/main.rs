//! FBX Mod Manager's own window. Everything it does goes through the core (ps5_mods); here is only what is seen and pressed.
#![windows_subsystem = "windows"]

mod advice;
mod apart;
mod back;
mod frame;
mod home;
mod league;
mod look;
mod motions;
mod music;
mod rosters;
mod settings;
mod smoke;
mod trial;
mod updating;

use std::collections::{BTreeMap, HashMap};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::os::windows::fs::OpenOptionsExt;
use std::path::Path;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Context, CornerRadius, Id, Key, Mesh, Rect, Sense, Shape, Stroke, StrokeKind, TextureHandle, Ui, UiBuilder, Vec2, pos2, vec2};
use ps5_mods::{Res, port};
use serde_json::{Value, json};

use back::Back;
use look::*;

#[derive(Clone, Copy, PartialEq)]
pub enum Page { Home, Settings, Rosters, Music }
#[derive(Clone, Copy, PartialEq)]
pub enum Tone { Plain, Busy, Error }
/// A question inside the window; the answer goes to `then`.
pub struct Ask { pub title: String, pub text: String, pub yes: String, pub no: String, pub fresh: bool, pub then: Box<dyn FnOnce(&mut App, bool)> }
type News = Box<dyn FnOnce(&App) -> (String, Tone) + Send>;
/// A mod's picture: whole, and a dark, blurred copy.
pub struct Picture { pub whole: TextureHandle, pub blurred: TextureHandle }

pub struct App {
    back: Back,
    done: Receiver<Box<dyn FnOnce(&mut App) + Send>>,
    runs: Runs,
    smoke: smoke::Smoke,
    page: Page,
    state: Value,
    loaded: bool,
    picked: String,
    /// The list row takes the keyboard in the next frame.
    focus_row: bool,
    top_card: bool,
    busy: Option<Instant>,
    kept: bool,
    news: Option<News>,
    notes: Vec<String>,
    noted: BTreeMap<String, String>,
    asked: u64,
    status: (String, Tone),
    ask: Option<Ask>,
    pictures: HashMap<String, Option<Picture>>,
    card_height: f32,
    checked: Instant,
    checking: bool,
    had_focus: bool,
    home: home::Extra,
    set: settings::Settings,
    sheet: Option<settings::Sheet>,
    sheet_height: f32,
    ros: rosters::Rosters,
    mus: music::Music,
    mot: motions::Motions,
    adv: advice::Advice,
    /// Tried once a start: a newer version of a mod was unzipped over the one that is on.
    renewed: bool,
    held: bool,
    /// Asked once a start: mods of ours that are gone.
    retired: bool,
    upd: updating::Updating,
    /// How far the large files of the change that runs are: what is done, how much of it, when it was asked last.
    large: (String, f32, Option<Instant>),
    /// The work the bar shows, since when, and how much was done then: for the time that is left.
    pace: Option<(String, Instant, f32)>,
    /// Asked once a start: another folder's manager that has its mods in this game.
    moved: bool,
}

pub fn text<'a>(v: &'a Value, key: &str) -> &'a str { v[key].as_str().unwrap_or_default() }
pub fn listed(names: &[String]) -> String {
    match names { [] => String::new(), [one] => one.clone(), [most @ .., last] => format!("{} and {last}", most.join(", ")) }
}
pub fn many(n: usize, one: &str, more: &str) -> String { format!("{n} {}", if n == 1 { one } else { more }) }

impl App {
    fn new(cc: &eframe::CreationContext, home: &Path) -> App {
        frame::take(cc);
        let ctx = &cc.egui_ctx;
        ctx.set_fonts(fonts());
        ctx.all_styles_mut(|s| {
            s.visuals = egui::Visuals::dark();
            s.visuals.panel_fill = BACK;
            s.visuals.override_text_color = Some(TEXT);
            s.visuals.selection.bg_fill = Color32::from_rgb(0x12, 0x68, 0x6a);
            s.visuals.selection.stroke = Stroke::new(1.0, MINT);
            s.visuals.extreme_bg_color = Color32::from_black_alpha(115);
            s.visuals.popup_shadow = egui::Shadow::NONE;
            s.visuals.window_fill = Color32::from_rgb(4, 22, 31);
            s.spacing.item_spacing = vec2(8.0, 0.0);
            s.spacing.scroll = egui::style::ScrollStyle::solid();
            s.spacing.scroll.bar_width = 10.0;
            s.spacing.scroll.foreground_color = false;
            for (w, part) in [(&mut s.visuals.widgets.inactive, 0.55), (&mut s.visuals.widgets.hovered, 0.8), (&mut s.visuals.widgets.active, 1.0)] { w.bg_fill = MINT.gamma_multiply(part); }
            s.animation_time = 0.1;
        });
        let (back, done) = Back::new(home.to_owned(), ctx.clone());
        let fresh = !home.join("state.json").exists();
        let mut app = App { back, done, runs: Runs::new(ctx), smoke: smoke::Smoke::new(ctx), page: Page::Home, state: json!({"mods": [], "game": {}}), loaded: false, picked: String::new(),
            focus_row: true, top_card: true, busy: None, kept: false, news: None, notes: vec![], noted: BTreeMap::new(), asked: 0, status: ("Reading the mods …".into(), Tone::Busy), ask: None,
            pictures: HashMap::new(), card_height: 400.0, checked: Instant::now(), checking: false, had_focus: true, home: Default::default(), mot: Default::default(), adv: advice::Advice::new(fresh), renewed: false, held: false, retired: false, moved: false, upd: Default::default(), large: Default::default(), pace: None, set: Default::default(), sheet: None, sheet_height: 300.0, ros: Default::default(), mus: Default::default() };
        app.look();
        app.read_folder(true); // a first start: nothing works before the folder is known
        app
    }

    pub fn mods(&self) -> &[Value] { self.state["mods"].as_array().map_or(&[], Vec::as_slice) }
    pub fn mod_of(&self, id: &str) -> Option<&Value> { self.mods().iter().find(|m| m["id"] == id) }
    pub fn running(&self) -> bool { self.state["game"]["running"] == true }
    pub fn free(&self) -> bool { self.busy.is_none() && self.ask.is_none() }

    pub fn say(&mut self, words: impl Into<String>, tone: Tone) {
        let mut words = words.into();
        if tone != Tone::Busy && !self.notes.is_empty() { words = format!("{} {words}", std::mem::take(&mut self.notes).join(" ")); }
        // the program speaks of folders, the window of names
        for m in self.mods() {
            let (id, name) = (text(m, "id"), text(m, "name"));
            if id != name && !name.contains(id) { words = words.replace(id, name); }
        }
        self.kept = tone == Tone::Error;
        self.status = (words, tone);
    }

    /// From here on no other change can be started, and an older look is not shown any more.
    pub fn begin(&mut self, words: impl Into<String>) { self.upd.news = None;
        self.busy = Some(Instant::now());
        self.asked += 1;
        self.news = None;
        self.say(words, Tone::Busy);
    }
    /// The change is over: what the next look says instead of "Ready.".
    pub fn end(&mut self, news: impl FnOnce(&App) -> (String, Tone) + Send + 'static) {
        self.busy = None;
        self.news = Some(Box::new(news));
        self.look();
    }

    pub fn look(&mut self) {
        self.asked += 1;
        let nr = self.asked;
        self.back.call("state", json!({}), Box::new(move |app, got| app.looked(nr, got)));
    }
    fn looked(&mut self, nr: u64, got: Res<Value>) {
        if let Ok(fresh) = &got {
            for m in fresh["mods"].as_array().into_iter().flatten() {
                let (id, note) = (text(m, "id").to_string(), text(m, "parts_note").to_string());
                if !note.is_empty() && self.noted.get(&id) != Some(&note) { self.notes.push(note.clone()); }
                self.noted.insert(id, note);
            }
        }
        if nr != self.asked { return }
        let problem = got.as_ref().err().cloned();
        let ran = self.running();
        if let Ok(fresh) = got { self.state = fresh; self.loaded = true; self.fetch_pictures(); }
        if self.mod_of(&self.picked).is_none() { self.picked = self.mods().first().map_or(String::new(), |m| text(m, "id").into()); self.top_card = true; }
        let last = text(&self.state["game"], "last").to_string();
        if ran && !self.running() && !last.is_empty() { self.kept = false; } // how the game ended is more important than an older problem
        if let Some(news) = self.news.take() { let (words, tone) = news(self); self.say(words, tone); }
        else if let Some(e) = problem { self.say(e, Tone::Error); }
        else if self.kept { /* still being read */ }
        else if self.running() {
            self.say(if self.mods().iter().any(home::has_parts) { "The game is running. Parts you switch now count from its next start. Close it before you switch other mods." }
                else { "The game is running. Close it before you switch mods that change files or game code." }, Tone::Plain);
        }
        else if let Some((name, old)) = self.mods().iter().find_map(|m| Some((text(m, "name").to_string(), m["older"].as_str()?.to_string()))).filter(|_| last.is_empty()) {
            self.say(format!("The game still has version {old} of {name}. Switch {name} off, then on again."), Tone::Error);
        }
        else if last.is_empty() { self.say(self.upd.news.clone().unwrap_or_else(|| "Ready.".into()), Tone::Plain) } else { self.say(last, Tone::Error) }
        if !self.updates() { return }
        self.look_for_update();
        self.move_in();
        self.retire();
        self.renew();
        self.code_again();
        self.hold_second();
        self.offers();
    }

    /// While the game runs only that is asked, so its files are not read beside it; after it, everything is looked at again.
    fn check(&mut self) {
        if self.busy.is_some() || self.checking { return }
        self.checked = Instant::now();
        if !self.running() { self.look(); return }
        self.checking = true;
        self.back.call("running", json!({}), Box::new(|app, got| {
            app.checking = false;
            if app.busy.is_none() && got.is_ok_and(|r| r["running"] == false) { app.look(); }
        }));
    }

    /// Somebody unpacked this version beside the old one: it takes the game over, and nobody has to open the old one again.
    fn move_in(&mut self) {
        if self.moved || self.busy.is_some() || self.running() || !self.loaded || self.ask.is_some() || self.sheet.is_some() { return }
        self.moved = true;
        self.back.call("manager/other", json!({}), Box::new(|app, got| {
            let Some(home) = got.ok().and_then(|v| v["home"].as_str().map(String::from)) else {
                app.back.call("manager/left", json!({}), Box::new(|app, got| match got {
                    Ok(v) => app.tell("YOUR OLD MANAGER FOLDER IS GONE", &v),
                    Err(e) => app.say(e, Tone::Error),
                }));
                return;
            };
            app.ask("Move your mods here?", format!("Your mods were switched on in another FBX Mod Manager folder:\n{home}\n\nThis one can take over. The same mods are on afterwards, and your songs, rosters, sets and save backups come along. You don't need the old folder any more after that."), "MOVE THEM HERE", |app, yes| {
                if !yes || app.busy.is_some() { return }
                app.job("manager/take", json!({}), "Moving your mods here …".into(), |_, v| {
                    let more: Vec<String> = v["said"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect();
                    (std::iter::once("Your mods are here now, switched as before.".to_string()).chain(more).collect::<Vec<_>>().join(" "), Tone::Plain)
                });
            });
        }));
    }

    /// What a start found, on a sheet; two such things share one.
    fn tell(&mut self, title: &str, v: &Value) {
        let said: Vec<String> = v["said"].as_array().into_iter().flatten().filter_map(|t| t.as_str().map(String::from)).collect();
        if !said.is_empty() {
            match &mut self.sheet { Some(settings::Sheet::Notice(_, all)) => all.extend(said), None => self.sheet = Some(settings::Sheet::Notice(title.into(), said)), Some(_) => self.say(said.join(" "), Tone::Error) }
        }
        self.look();
    }

    /// Mods that no longer come with the manager leave the game and the list. With the game running the next start does it.
    fn retire(&mut self) {
        if self.retired || !self.moved || self.busy.is_some() || self.running() || !self.loaded { return }
        self.retired = true;
        self.back.call("mods/retire", json!({}), Box::new(|app, got| match got {
            Ok(v) => app.tell("ONE MOD LESS", &v),
            Err(e) => app.say(e, Tone::Error),
        }));
    }

    /// The game still has the version from before an update: offers once a start to put the new one in. Never without a click,
    /// because with the real motions in the game hundreds of megabytes are written again. After "no" the note about it stays.
    fn renew(&mut self) {
        if self.renewed || self.busy.is_some() || self.running() || self.ask.is_some() || self.sheet.is_some() { return }
        let Some((name, old, new)) = self.mods().iter().find_map(|m| Some((text(m, "name").to_string(), m["older"].as_str()?.to_string(), text(m, "version").to_string()))) else { return };
        self.renewed = true;
        self.ask(format!("Put {name} {new} into the game?"), format!("You updated the manager while {name} was on, so the game still has version {old} of it. Your switches stay as they are. With the real pitching motions this takes up to half a minute."), "PUT IT IN", move |app, yes| {
            if !yes || app.busy.is_some() { return }
            app.begin(format!("Putting {name} {new} into the game …"));
            app.back.call("library/renew", json!({}), Box::new(move |app, got| app.end(move |_| match got {
                Ok(v) if v["renewed"] == true => (format!("The game has {name} {new} now."), Tone::Plain),
                Ok(_) => ("Ready.".into(), Tone::Plain),
                Err(e) => (e, Tone::Error),
            })));
        });
    }

    /// After every look: FastballX may have built the program anew while this window was open.
    fn code_again(&mut self) {
        if !self.moved || self.busy.is_some() || self.running() || !self.loaded || self.ask.is_some() || self.sheet.is_some() { return }
        self.back.call("code/again", json!({}), Box::new(|app, got| match got {
            Ok(v) if v["said"].as_array().is_some_and(|said| !said.is_empty()) => app.tell("AFTER FASTBALLX'S UPDATE OR REPAIR", &v),
            Ok(_) => {}
            Err(e) => app.say(e, Tone::Error),
        }));
    }

    /// Once a start: the game's own files get their second place, also when manager and game are on different drives. A copy of
    /// up to some gigabytes, one time only; not beside a running game.
    fn hold_second(&mut self) {
        if self.held || self.busy.is_some() || self.running() || self.ask.is_some() || self.sheet.is_some() { return }
        self.held = true;
        self.back.call("hold/missing", json!({}), Box::new(|app, got| {
            if !got.is_ok_and(|v| v["files"].as_u64() > Some(0)) { return }
            if app.busy.is_some() || app.running() { app.held = false; return }
            let before = app.status.0.clone();
            app.begin("Keeping your game's own files in a second place …");
            app.back.call("hold/copy", json!({}), Box::new(move |app, got| app.end(move |_| match got {
                Ok(_) => (if before.starts_with("FBX Mod Manager") { before } else { "Your game's own files are kept in a second place now, beside the game's folder.".into() }, Tone::Plain),
                Err(e) => (e, Tone::Error),
            })));
        }));
    }

    fn fetch_pictures(&mut self) {
        for m in self.mods().to_vec() {
            let id = text(&m, "id").to_string();
            if m["picture"] != true || self.pictures.contains_key(&id) { continue }
            self.pictures.insert(id.clone(), None);
            let name = id.clone();
            self.back.beside(move |me| {
                let folder = me.home.join("mods").join(&name);
                let bytes = ["preview.png", "preview.jpg"].iter().find_map(|f| fs::read(folder.join(f)).ok())?;
                let whole = image::load_from_memory(&bytes).ok()?;
                let whole = if whole.width().max(whole.height()) > 900 { whole.resize(900, 900, image::imageops::FilterType::Triangle) } else { whole }.to_rgba8();
                let mut small = image::imageops::blur(&image::imageops::thumbnail(&whole, 48, 27), 2.5);
                for p in small.pixels_mut() { for c in &mut p.0[..3] { *c = (*c as f32 * 0.32) as u8; } }
                let made = |i: &image::RgbaImage| egui::ColorImage::from_rgba_unmultiplied([i.width() as usize, i.height() as usize], i.as_raw());
                Some((made(&whole), made(&small)))
            }, move |app, got| if let Some((whole, small)) = got {
                let load = |name: String, image| app.back.ctx().load_texture(name, image, egui::TextureOptions::LINEAR.with_mipmap_mode(Some(egui::TextureFilter::Linear)));
                let picture = Picture { whole: load(format!("{id} whole"), whole), blurred: load(format!("{id} blurred"), small) };
                app.pictures.insert(id, Some(picture));
            });
        }
    }

    fn play(&mut self) {
        if !self.free() || self.running() { return }
        self.stop_music(); // before the game starts
        self.begin("Starting the game …");
        self.back.call("play", json!({}), Box::new(|app, got| match got {
            Ok(_) => { app.busy = None; app.look(); }
            Err(e) => app.end(move |_| (e, Tone::Error)),
        }));
    }
    /// A call without anything to wait for; only a problem is said.
    pub fn simple(&self, what: &str, body: Value) {
        self.back.call(what, body, Box::new(|app, got| if let Err(e) = got { app.say(e, Tone::Error); }));
    }

    // ---- the frame
    fn logo(&self, ui: &Ui, at: egui::Pos2) -> f32 {
        let k = 68.0 / 84.0;
        let r = |x0: f32, y0: f32, x1: f32, y1: f32| Rect::from_min_max(at + vec2(x0, y0) * k, at + vec2(x1, y1) * k);
        let p = ui.painter();
        let card = r(2.0, 2.0, 82.0, 42.0);
        p.rect_filled(card.translate(vec2(-2.0, 2.0)), 6.0, Color32::from_rgb(0x12, 0x68, 0x6a));
        p.rect_filled(card, 6.0, Color32::from_rgb(0x06, 0x30, 0x2f));
        let at = |x: f32, y: f32| at + vec2(x, y) * k;
        let (from, to) = (Color32::from_rgb(0x3f, 0xdc, 0xae), Color32::from_rgb(0x2f, 0xb7, 0xc6));
        p.rect_filled(r(58.0, 2.0, 82.0, 42.0), CornerRadius { nw: 0, sw: 0, ne: 6, se: 6 }, from.lerp_to_gamma(to, 0.5));
        p.add(Shape::convex_polygon(vec![at(48.0, 3.0), at(60.0, 3.0), at(60.0, 41.0), at(37.0, 41.0)], from.lerp_to_gamma(to, 0.4), Stroke::NONE));
        p.add(Shape::convex_polygon(vec![at(46.0, 3.0), at(50.5, 3.0), at(39.5, 41.0), at(35.0, 41.0)], TEXT, Stroke::NONE));
        p.rect_stroke(card, 6.0, Stroke::new(3.0 * k, TEXT), StrokeKind::Middle);
        let version = env!("CARGO_PKG_VERSION").trim_end_matches(".0");
        let wide = 84.0 * version.len() as f32 / 5.0;
        for (words, x, base, size, width, hot) in [("FBX", 10.0, 35.5, 32.0, 64.0, false), ("MOD", 1.0, 80.0, 40.0, 82.0, false), ("MANAGER", 91.0, 80.0, 96.0, 226.0, false), (version, 323.0, 80.0, 96.0, wide, true)] {
            squeezed(ui, words, at(x, base), size * k, width * k, hot);
        }
        (323.0 + wide + 6.0) * k
    }

    fn top(&mut self, ui: &mut Ui, gut: f32) {
        let start = ui.cursor().min + vec2(gut, 20.0);
        let wide = ui.max_rect().width() - 2.0 * gut;
        let mark = self.logo(ui, start);
        let music = self.mods().iter().any(|m| m["music"] == true);
        let mut items = vec![("nav:home", "HOME", Some(Page::Home)), ("nav:settings", "SETTINGS", Some(Page::Settings)), ("nav:rosters", "ROSTERS", Some(Page::Rosters))];
        if music { items.push(("nav:music", "MUSIC+", Some(Page::Music))); }
        items.extend([("fastballx", "OPEN FASTBALLX", None), ("folder", "OPEN MODS FOLDER", None)]);
        let room = |small: bool| 10.0 * items.len() as f32 + 42.0 + items.iter().map(|(_, l, _)| {
            let (size, pad, least) = if small { (16.0, 14.0, 96.0) } else { (19.0, 20.0, 130.0) };
            (lay(ui, l, ty(Cut::Head, size, TEXT).spaced(0.03).italic(), f32::INFINITY, None).size().x + 2.0 * pad).max(least)
        }).sum::<f32>();
        // measured, so that no button ever lies on the logo, whatever its number
        let small = wide < mark + 24.0 + room(false);
        let below = wide < mark + 24.0 + room(true);
        let need = room(small);
        let h = if small { 34.0 } else { 42.0 };
        let place = if below { Rect::from_min_size(start + vec2(0.0, 80.0), vec2(wide, h)) } else { Rect::from_min_size(pos2(start.x + wide - need, start.y + 68.0 - h), vec2(need + 1.0, h)) };
        let mut pressed = None;
        let corner = frame::buttons(ui, &self.runs);
        frame::tell(ui.ctx(), place.bottom().max(start.y + 72.0), &[corner, place]);
        {
            let ui = &mut ui.new_child(UiBuilder::new().max_rect(place).layout(egui::Layout::left_to_right(egui::Align::Center)));
            ui.spacing_mut().item_spacing.x = 10.0;
            for (key, label, page) in &items { if pill(ui, &self.runs, key, label, small, *page == Some(self.page)).clicked() { pressed = Some(*key); } }
            let (rect, r) = ui.allocate_exact_size(vec2(h, h), Sense::click());
            ui.painter().rect(rect, h / 2.0, Color32::from_rgba_unmultiplied(8, 18, 32, 235), Stroke::new(2.0, if r.has_focus() { TEXT } else if r.hovered() { white(0.35) } else { Color32::TRANSPARENT }), StrokeKind::Inside);
            let (c, s) = (rect.center(), h / 42.0);
            let arc: Vec<_> = (0..=30).map(|i| { let a = (18.0 + i as f32 * 9.7_f32).to_radians(); c + vec2(a.cos(), a.sin()) * 7.2 * s }).collect();
            let tip = arc[30];
            ui.painter().add(Shape::line(arc, Stroke::new(2.3, TEXT)));
            ui.painter().add(Shape::line(vec![tip + vec2(0.8, -5.0) * s, tip + vec2(0.4, 0.4) * s, tip + vec2(-4.8, 0.2) * s], Stroke::new(2.3, TEXT)));
            trial::seen(ui, "refresh", rect);
            if r.on_hover_text("Look at the files again").clicked() { pressed = Some("refresh"); }
        }
        ui.allocate_space(vec2(0.0, if below { 108.0 + h } else { 102.0 }));
        if pressed.is_some_and(|p| p.starts_with("nav:") && p != "nav:music") { self.stop_music(); }
        match pressed {
            Some("nav:home") => { self.page = Page::Home; self.focus_row = true; }
            Some("nav:settings") => self.open_settings(),
            Some("nav:rosters") => self.open_rosters(),
            Some("nav:music") => self.open_music(),
            Some("refresh") => if self.busy.is_none() { self.pictures.retain(|_, p| p.is_some()); self.look() },
            Some(what) => self.simple(what, json!({})),
            None => {}
        }
    }

    /// "About 3 minutes left", once there is enough to judge by.
    fn time_left(&self) -> String {
        let Some((_, since, from)) = &self.pace else { return String::new() };
        // these go file by file, so nobody knows how long all of it takes
        if ["Checking", "Copying", "Putting"].iter().any(|w| self.large.0.starts_with(w)) { return "Please leave the manager open.".into() }
        let (gone, done) = (since.elapsed().as_secs_f32(), self.large.1 - from);
        if gone < 6.0 || done < 0.02 { return "This can take a few minutes. Please leave the manager open.".into() }
        let left = gone * (1.0 - self.large.1) / done;
        match (left / 60.0).round() as u32 { 0 => "Less than a minute left".into(), 1 => "About a minute left".into(), n => format!("About {n} minutes left") }
    }

    /// While a change runs: whether files of a gigabyte are on their way. The motions have a bar of their own.
    fn watch_large(&mut self, ctx: &Context) {
        if self.busy.is_none_or(|since| since.elapsed() < Duration::from_millis(500)) || !self.mot_idle() { self.large = Default::default(); self.pace = None; return }
        ctx.request_repaint_after(Duration::from_millis(100));
        if self.large.2.is_some_and(|asked| asked.elapsed() < Duration::from_millis(250)) { return }
        self.large.2 = Some(Instant::now());
        self.back.beside(|me| motions::core(&me.home, "motions/progress", b"{}"), |app, got| if let (Some(Ok(v)), true) = (got, app.busy.is_some()) {
            let was = app.large.1;
            app.large.0 = text(&v, "step").into();
            app.large.1 = v["done"].as_f64().unwrap_or(0.0).clamp(0.0, 1.0) as f32;
            if app.pace.as_ref().is_none_or(|(what, ..)| *what != app.large.0 || app.large.1 < was) { app.pace = Some((app.large.0.clone(), Instant::now(), app.large.1)); }
        });
    }

    fn bar(&mut self, ui: &mut Ui, gut: f32) {
        let narrow = ui.max_rect().width() < 760.0;
        let play = vec2(if narrow { 170.0 } else { 230.0 }, 64.0);
        let t = ty(Cut::Body, 19.0, if self.status.1 == Tone::Error { WARN } else { TEXT }).line(1.3);
        let wide = ui.max_rect().width() - 2.0 * gut - play.x - 40.0 - if self.update_below() { 214.0 } else { 0.0 };
        self.watch_large(ui.ctx());
        // large work has a bar of its own here, where it is seen on every page
        let working = !self.large.0.is_empty();
        let doing = if working { self.large.0.clone() } else { self.status.0.clone() };
        let words = lay(ui, &doing, t, wide - if working { 90.0 } else { 20.0 }, Some(8));
        let tall = words.size().y + if working { 42.0 } else { 0.0 };
        let h = tall.max(play.y) + 22.0;
        egui::Panel::bottom("bar").exact_size(h).show_separator_line(false).frame(egui::Frame::NONE.fill(Color32::from_rgba_unmultiplied(0, 6, 9, 232))).show(ui, |ui| {
            let full = ui.max_rect();
            ui.painter().hline(full.x_range(), full.top(), Stroke::new(1.0, teal_line()));
            let mid = full.center().y;
            let beat = if self.status.1 == Tone::Busy { ui.ctx().request_repaint_after(Duration::from_millis(60)); 0.35 + 0.65 * (ui.input(|i| i.time) * 3.14).cos().abs() as f32 } else { 1.0 };
            let top = mid - tall / 2.0;
            let first = top + 12.0;
            ui.painter().circle_filled(pos2(full.left() + gut + 5.0, first), 5.0, if self.status.1 == Tone::Error { WARN } else { MINT }.gamma_multiply(beat));
            paint(ui.painter(), pos2(full.left() + gut + 20.0, top + 1.0), words.clone());
            if working {
                let track = Rect::from_min_size(pos2(full.left() + gut, top + words.size().y + 7.0), vec2(wide.max(80.0), 12.0));
                ui.painter().rect_filled(track, 6.0, white(0.12));
                ui.painter().rect_filled(Rect::from_min_size(track.min, vec2((track.width() * self.large.1).max(12.0), 12.0)), 6.0, MINT);
                let percent = lay(ui, &format!("{:.0} %", self.large.1 * 100.0), ty(Cut::Bold, 19.0, MINT), 80.0, Some(1));
                paint(ui.painter(), pos2(track.right() - percent.size().x, top + 1.0), percent);
                paint(ui.painter(), pos2(track.left(), track.bottom() + 3.0), lay(ui, &self.time_left(), ty(Cut::Body, 14.0, dim()), track.width(), Some(1)));
                trial::seen(ui, "progress", track);
            }
            let on = self.free() && !self.running();
            let rect = Rect::from_min_size(pos2(full.right() - gut - play.x, mid - play.y / 2.0), play);
            let r = ui.interact(rect, Id::unique("play"), if on { Sense::click() } else { Sense::hover() });
            let hot = on && (r.hovered() || r.has_focus());
            faint(ui, |ui| {
                if !on { ui.set_opacity(0.55); }
                self.runs.focus(ui.painter(), rect, 0.0);
                if !hot { ui.painter().rect_filled(rect.shrink(3.0), 0.0, Color32::from_rgb(0x0a, 0x43, 0x46)); }
                let color = if hot { INK } else { TEXT };
                let size = if narrow { 30.0 } else { 38.0 };
                let t = ty(Cut::Head, size, color).italic();
                let left = rect.center().x - (lay(ui, "PLAY", t, f32::INFINITY, None).size().x + 38.0) / 2.0;
                let c = pos2(left + 10.0, rect.center().y);
                ui.painter().add(Shape::convex_polygon(vec![c + vec2(-10.0, -13.0), c + vec2(13.0, 0.0), c + vec2(-10.0, 13.0)], color, Stroke::NONE));
                beside(ui, left + 38.0, rect.center().y, "PLAY", t, f32::INFINITY);
            });
            if on { ring(ui, &r, 0.0); }
            trial::seen(ui, "play", rect);
            self.update_button(ui, rect.left() - 14.0, mid);
            if on && r.clicked() { self.play(); }
        });
    }

    fn question(&mut self, ctx: &Context) {
        let Some(ask) = &mut self.ask else { return };
        let mut answer = None;
        let fresh = std::mem::take(&mut ask.fresh);
        egui::Modal::new(Id::unique("ask")).backdrop_color(Color32::from_black_alpha(178)).frame(egui::Frame::NONE.fill(Color32::from_rgb(4, 22, 31)).inner_margin(26.0)).show(ctx, |ui| {
            ui.set_width(468.0_f32.min(ctx.content_rect().width() - 84.0));
            words(ui, &ask.title.to_uppercase(), ty(Cut::Head, 30.0, TEXT).italic().line(1.05));
            ui.add_space(12.0);
            words(ui, &ask.text, ty(Cut::Body, 17.0, TEXT).line(1.4));
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 12.0;
                if button(ui, &self.runs, "ask:yes", &ask.yes, Kind::Mint, false, true).clicked() { answer = Some(true); }
                let no = button(ui, &self.runs, "ask:no", &ask.no, Kind::Ghost, false, true);
                if fresh { no.request_focus(); } // the keyboard starts on what changes nothing
                if no.clicked() { answer = Some(false); }
            });
            settings::sheet_edge(ui);
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) { answer = Some(false); }
        if let Some(yes) = answer { if let Some(ask) = self.ask.take() { (ask.then)(self, yes); } }
    }
    /// A question about a job of its own, with CANCEL.
    pub fn confirm(&mut self, title: impl Into<String>, words: impl Into<String>, yes: &str, then: impl FnOnce(&mut App, bool) + 'static) {
        self.ask(title, words, yes, then);
        if let Some(ask) = &mut self.ask { ask.no = "CANCEL".into(); }
    }
    pub fn ask(&mut self, title: impl Into<String>, words: impl Into<String>, yes: &str, then: impl FnOnce(&mut App, bool) + 'static) {
        self.ask = Some(Ask { title: title.into(), text: words.into(), yes: yes.into(), no: "CHANGE NOTHING".into(), fresh: true, then: Box::new(then) });
    }
}

/// Impact letters pressed to a given width, as in the game's own title.
fn squeezed(ui: &Ui, words: &str, base: egui::Pos2, size: f32, width: f32, hot: bool) {
    let mut job = egui::text::LayoutJob::simple_singleline(words.into(), egui::FontId::new(size, egui::FontFamily::Name("logo".into())), TEXT);
    job.wrap.max_width = f32::INFINITY;
    let (galley, atlas) = ui.fonts_mut(|f| (f.layout_job(job), f.font_image_resolution()));
    for (shift, shade) in [(vec2(-2.0, 2.0), true), (Vec2::ZERO, false)] {
        for row in &galley.rows {
            let from = &row.visuals.mesh;
            let ink = from.vertices.iter().fold(Rect::NOTHING, |mut r, v| { r.extend_with(v.pos); r });
            let mut mesh = Mesh { indices: from.indices.clone(), vertices: from.vertices.clone(), texture_id: egui::TextureId::default() };
            for v in &mut mesh.vertices {
                let t = ((v.pos.x - ink.left()) / ink.width(), (v.pos.y - ink.top()) / ink.height());
                v.color = if shade { Color32::from_rgb(0x12, 0x68, 0x6a) } else if hot { Color32::from_rgb(0x46, 0xe2, 0xb1).lerp_to_gamma(Color32::from_rgb(0x5c, 0xcb, 0xea), (t.0 + t.1) / 2.0) } else { TEXT };
                v.uv = pos2(v.uv.x / atlas[0] as f32, v.uv.y / atlas[1] as f32);
                v.pos = pos2(base.x + t.0 * width, base.y + v.pos.y - ink.bottom()) + shift;
            }
            ui.painter().add(Shape::mesh(mesh));
        }
    }
}

impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &Context, raw: &mut egui::RawInput) { trial::input(ctx, raw, self.loaded && self.busy.is_none()); }

    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        while let Ok(work) = self.done.try_recv() { work(self); }
        let (focus, pressed) = ctx.input(|i| (i.focused, i.pointer.any_pressed() || i.events.iter().any(|e| matches!(e, egui::Event::Key { pressed: true, .. }))));
        if pressed { self.kept = false; }
        if focus && !self.had_focus { self.check(); }
        self.had_focus = focus;
        self.watch_music(ctx);
        if self.running() {
            if self.checked.elapsed() >= Duration::from_secs(5) && !ctx.input(|i| i.viewport().minimized.unwrap_or(false)) { self.check(); }
            ctx.request_repaint_after(Duration::from_secs(5));
        }
    }

    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        self.smoke.paint(ui);
        let gut = (ui.max_rect().width() * 0.026).clamp(16.0, 48.0);
        self.bar(ui, gut);
        self.top(ui, gut);
        let room = ui.available_rect_before_wrap();
        let room = Rect::from_min_max(pos2(room.left() + gut, room.top()), pos2(room.right() - gut, room.bottom() - 14.0));
        match self.page {
            Page::Home => self.home_page(ui, room),
            Page::Settings => self.settings_page(ui, room),
            Page::Rosters => self.rosters_page(ui, room),
            Page::Music => self.music_page(ui, room),
        }
        let ctx = ui.ctx().clone();
        self.watch_motions(&ctx);
        self.show_sheet(&ctx);
        self.question(&ctx);
        let mut dropped: Vec<std::path::PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| Some(f.path().to_path_buf())).collect());
        dropped.extend(trial::dropped());
        if !dropped.is_empty() { self.add(dropped); }
        if ctx.input(|i| !i.raw.hovered_files.is_empty()) { ctx.debug_painter().rect_stroke(ctx.content_rect(), 0.0, Stroke::new(6.0, MINT), StrokeKind::Inside); }
    }

    fn on_exit(&mut self, _: Option<&eframe::glow::Context>) { self.back.finish(); } // never in the middle of a change
}

fn problem(words: &str) {
    if cfg!(feature = "trial") { println!("PROBLEM {words}"); return }
    let file = std::env::temp_dir().join("fbx-mod-manager-problem.txt");
    let _ = fs::write(&file, words);
    let _ = std::process::Command::new("notepad.exe").arg(&file).spawn();
}

fn run(home: &Path) -> Res<()> {
    let folder = home.join("window");
    let test = folder.join("write-test.txt");
    fs::create_dir_all(&folder).and_then(|()| fs::write(&test, "x")).and_then(|()| fs::remove_file(&test)).map_err(|e| {
        format!("FBX Mod Manager can't write into its own folder. Unpack the whole zip into a folder of your own, for example in Documents, and start it from there. ({e})")
    })?;
    // the first window keeps this file open for writing; a second start brings the first one to the front
    let note = folder.join("address.txt");
    let open = || OpenOptions::new().write(true).create(true).truncate(true).share_mode(1).open(&note);
    // after an update the old program needs a moment to end
    let again = std::env::args().any(|a| a == "--again");
    let mut first = open();
    for _ in 0..if again { 150 } else { 0 } { if first.is_ok() { break } std::thread::sleep(Duration::from_millis(100)); first = open(); }
    let Ok(mut first) = first else {
        if let Some(pid) = fs::read_to_string(&note).ok().and_then(|t| t.trim().parse().ok()) { if cfg!(feature = "trial") { println!("SECOND START, first is {pid}") } else { to_front(pid) } return Ok(()) }
        return Err("FBX Mod Manager is open already. Close its other window first.".into());
    };
    write!(first, "{}", std::process::id()).map_err(|e| e.to_string())?;
    let _ = ps5_mods::names::settle(home); // the step that finishes an update tries again, and says what is wrong
    port::start(home);
    apart::first(home);
    let size = first_size();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title("FBX Mod Manager").with_decorations(false).with_inner_size(size).with_min_inner_size([790.0_f32.min(size[0]), 475.0_f32.min(size[1])]).with_icon(icon()),
        centered: true, persist_window: false, ..Default::default()
    };
    let options = trial::aside(options);
    let home = home.to_owned();
    eframe::run_native("FBX Mod Manager", options, Box::new(move |cc| Ok(Box::new(App::new(cc, &home))))).map_err(|e| format!("The window could not be opened: {e}"))
}

/// 1400 x 875, or what fits on a smaller screen beside the taskbar.
fn first_size() -> [f32; 2] {
    use windows_sys::Win32::{Foundation::RECT, UI::WindowsAndMessaging::{SPI_GETWORKAREA, SystemParametersInfoW}};
    let mut r = RECT { left: 0, top: 0, right: 0, bottom: 0 };
    // SAFETY: Windows fills the one struct it is given. The window library has not asked for real pixels yet, so these
    // are the ones of the user's scaling.
    if unsafe { SystemParametersInfoW(SPI_GETWORKAREA, 0, (&raw mut r).cast(), 0) } == 0 { return [1400.0, 875.0] }
    [((r.right - r.left) as f32 - 24.0).clamp(640.0, 1400.0), ((r.bottom - r.top) as f32 - 24.0).clamp(400.0, 875.0)]
}

/// The card of the logo, small.
fn icon() -> egui::IconData {
    let n = 64i32;
    let mut rgba = Vec::new();
    for y in 0..n { for x in 0..n {
        let inside = |m: i32, r: i32| { let (dx, dy) = ((m + r - x).max(x - (n - 1 - m - r)).max(0), (m + 10 + r - y).max(y - (n - 11 - m - r)).max(0)); x >= m && x < n - m && y >= m + 10 && y < n - 10 - m && dx * dx + dy * dy <= r * r };
        let slant = 46 - y * 14 / 64;
        let c = if !inside(1, 9) { [0, 0, 0, 0] } else if !inside(4, 6) || (slant - 6..slant).contains(&x) { [255, 255, 255, 255] } else if x >= slant { [0x35, 0xc9, 0xba, 255] } else { [0x06, 0x30, 0x2f, 255] };
        rgba.extend(c);
    } }
    egui::IconData { rgba, width: n as u32, height: n as u32 }
}

fn to_front(pid: u32) {
    use windows_sys::Win32::Foundation::{HWND, LPARAM};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsIconic, IsWindowVisible, SW_RESTORE, SetForegroundWindow, ShowWindow};
    unsafe extern "system" fn visit(window: HWND, pid: LPARAM) -> i32 {
        let mut owner = 0;
        // SAFETY: plain questions about a window Windows itself just named
        unsafe {
            GetWindowThreadProcessId(window, &mut owner);
            if owner as LPARAM != pid || IsWindowVisible(window) == 0 { return 1 }
            if IsIconic(window) != 0 { ShowWindow(window, SW_RESTORE); }
            SetForegroundWindow(window);
        }
        0
    }
    // SAFETY: visit() has the form Windows asks for and gets the number it expects
    unsafe { EnumWindows(Some(visit), pid as LPARAM); }
}

fn main() {
    let exe = std::env::current_exe().unwrap_or_default();
    if let Err(e) = run(exe.parent().unwrap_or(Path::new("."))) { problem(&e); }
}
