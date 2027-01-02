//! MUSIC+: songs of the player's own for batters, relievers, the Road to the Show player and the clubs' parks, and where
//! each song starts. Shown only with a mod that plays them.
use std::collections::BTreeMap;
use std::io::Cursor;
use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui::{self, Color32, Rect, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use rodio::{Decoder, MixerDeviceSink, Source};
use serde_json::{Value, json};

use crate::league::*;
use crate::look::*;
use ps5_mods::music::{LEAST, LOUDEST, QUIETEST, SONG, STEP, UNTOUCHED, VOLUME};

use crate::settings::{HINT, Said, field};
use crate::{App, text, trial};

/// The moments a song can have: its key, its name, and when it plays for a player and for a club.
const ROLES: [(&str, &str, &str, &str); 4] = [("walkup", "Walk-up", "Plays when he walks up to bat.", ""), ("homer", "Home run", "Plays when he hits one out.", "Plays when the club hits one out. The player's own song comes first, if there is one."),
    ("entrance", "Coming in to pitch", "Plays when he comes in from the bullpen.", ""), ("inning", "Between innings", "", "Plays between innings.")];

/// What a slider belongs to: all songs of a moment, or one song in one list (the key of its place, as the core names it).
#[derive(Clone, PartialEq)]
enum Loud { Kind(&'static str), Song { role: &'static str, file: String, place: String } }
/// Listening here starts this much below full, so that a louder song can be heard as louder without being cut.
const ROOM: i32 = 20;

#[derive(Clone, PartialEq)]
enum Who { Rtts, Man(Player) }
#[derive(Default)]
pub struct Music {
    data: Option<League>, club: Option<u64>, man: Option<Who>, query: String, said: Said,
    /// The song that is open: its moment and its file. Its player stands right under it.
    open: Option<(String, String)>,
    /// Where the last message belongs: "list", or the moment whose card was pressed.
    place: String, heights: BTreeMap<String, f32>,
    sink: Option<MixerDeviceSink>, player: Option<rodio::Player>, playing: Option<String>, bytes: Option<(String, Arc<[u8]>)>, wish: u64, asked: Option<Instant>,
    /// Where the sound that plays now began.
    offset: f64,
    /// How long a song is, once it was read; the one that was asked for last; and where the hand holds the bar.
    lengths: BTreeMap<String, f64>, measured: Option<String>, scrub: Option<f64>,
    saving: bool, next: Option<Value>,
    /// The slider that is moved, a moment or a song, and where it stands until it is saved.
    moved: Option<(Loud, i32)>,
    /// The slider under the mouse, since when, and what the wheel has turned short of a step.
    over: Option<(Loud, f64, f32)>,
}
type Song = Decoder<Cursor<Arc<[u8]>>>;

/// A volume as the page shows it. A plain number: for the library, a step above 10 is not a dB.
fn signed(volume: i32) -> String { if volume == 0 { "0".into() } else { format!("{volume:+}") } }
fn clock(s: f64) -> String { let t = tenths(s); format!("{}:{:02}.{}", t / 600, t / 10 % 60, t % 10) }
fn tenths(s: f64) -> u64 { (s * 10.0).round().max(0.0) as u64 }
fn name_of(file: &str) -> &str { if file.to_lowercase().ends_with(".mp3") { &file[..file.len() - 4] } else { file } }

impl Music {
    /// The moments of whoever is picked.
    fn roles(&self) -> &'static [&'static str] {
        match &self.man { Some(Who::Rtts) => &["walkup", "homer", "entrance"], Some(Who::Man(p)) if p.pos == "P" => &["entrance"], Some(Who::Man(_)) => &["walkup", "homer"], None => &["homer", "inning"] }
    }
    fn tell(&mut self, place: &str, said: Said) { (self.place, self.said) = (place.into(), said); }
    /// Where a song starts in this list.
    fn start(&self, role: &str, file: &str) -> f64 { let Some(Loud::Song { place, .. }) = self.here(role, file) else { return 0.0 }; self.data.as_ref().and_then(|d| d.raw["starts"][place].as_f64()).unwrap_or(0.0) }
    fn songs(&self) -> Vec<String> { self.data.as_ref().and_then(|d| d.raw["songs"].as_array()).into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect() }
    fn volume(&self, of: &Loud) -> i32 {
        if let Some((moved, db)) = &self.moved && moved == of { return *db }
        let Some(d) = &self.data else { return 0 };
        match of { Loud::Kind(role) => d.raw["kinds"][*role].as_i64().map_or(UNTOUCHED, |db| db as i32), Loud::Song { place, .. } => d.raw["own"][place].as_i64().unwrap_or(0) as i32 }
    }
    /// The open song in its list.
    fn here(&self, role: &str, file: &str) -> Option<Loud> {
        let role = ROLES.iter().find(|r| r.0 == role)?.0;
        let key = match &self.man { Some(Who::Rtts) => "rtts".into(), Some(Who::Man(p)) => format!("id:{}|{}", p.number, p.last), None => format!("team:{}", self.club?) };
        Some(Loud::Song { role, file: file.into(), place: format!("{key}\t{role}\t{file}") })
    }
    fn top(&self) -> i32 { self.data.as_ref().and_then(|d| d.raw["loudest"].as_i64()).map_or(LOUDEST, |db| db as i32).max(STEP) }
    /// What plays on this page gets as much louder or quieter as the song will be in the game.
    fn sound(&self) {
        let (Some(p), Some(file)) = (&self.player, &self.playing) else { return };
        let db = match self.open.as_ref().and_then(|o| self.here(&o.0, file)) { Some(of @ Loud::Song { role, .. }) if VOLUME => (self.volume(&Loud::Kind(role)) + self.volume(&of)).min(self.top()), _ => 0 };
        p.set_volume(if cfg!(feature = "trial") { 0.0 } else { 10f32.powf((db.min(ROOM) - ROOM) as f32 / 20.0) });
    }
    fn plays(&self, file: &str) -> bool { self.playing.as_deref() == Some(file) && self.player.as_ref().is_some_and(|p| !p.empty()) }
    fn sounding(&self) -> bool { self.player.as_ref().is_some_and(|p| !p.empty()) }
    fn at(&self) -> f64 { self.player.as_ref().map_or(0.0, |p| ((self.offset + p.get_pos().as_secs_f64()) * 10.0).floor() / 10.0) }
    fn whose(&self) -> Value { match &self.man { Some(Who::Rtts) => json!("rtts"), Some(Who::Man(p)) => json!({"man": p.man()}), None => json!({"club": self.club}) } }
    /// The songs of whoever is picked, for one moment.
    fn mine(&self, role: &str) -> Vec<String> {
        let Some(d) = &self.data else { return vec![] };
        let all = match &self.man {
            Some(Who::Rtts) => &d.raw["rtts"][role],
            Some(Who::Man(p)) => d.raw["player_songs"].as_array().into_iter().flatten().find(|x| x["number"] == p.number && x["last"] == p.last.as_str()).map_or(&Value::Null, |x| &x["songs"][role]),
            None => &d.raw["club_songs"][self.club.unwrap_or(u64::MAX).to_string()][role],
        };
        all.as_array().into_iter().flatten().filter_map(|s| s.as_str().map(String::from)).collect()
    }
}

impl App {
    pub fn open_music(&mut self) { self.page = crate::Page::Music; self.mus.said = Said::default(); if self.mus.man.is_none() && self.mus.club.is_none() { self.mus.man = Some(Who::Rtts); } self.load_music(); }
    fn load_music(&mut self) {
        self.back.beside(|me| me.logged("music", b"{}").map(League::read), |app, got| {
            match got { Ok(d) => app.mus.data = Some(d), Err(e) => { app.mus.data = None; app.mus.tell("list", Said::bad(e)); } }
            if app.mus.open.as_ref().is_some_and(|o| !app.mus.songs().contains(&o.1)) { app.mus.open = None; }
        });
    }
    pub fn stop_music(&mut self) { self.mus.wish += 1; self.mus.player = None; self.mus.playing = None; self.mus.asked = None; self.mus.sink = None; }

    /// Plays a song from its start, or from `at`.
    fn play_song(&mut self, file: &str, at: Option<f64>) {
        self.mus.wish += 1;
        let (mine, from) = (self.mus.wish, at.unwrap_or_else(|| self.mus.open.as_ref().map_or(0.0, |o| self.mus.start(&o.0, file))));
        let (file, kept) = (file.to_string(), self.mus.bytes.clone().filter(|b| b.0 == file).map(|b| b.1));
        let name = file.clone();
        self.back.beside(move |me| -> Result<(Arc<[u8]>, Song), String> {
            let bad = || format!("{name} cannot be read.");
            let bytes: Arc<[u8]> = match kept { Some(b) => b, None => ps5_mods::port::file(&me.home, &format!("song?name={}", crate::settings::encoded(&name))).ok_or_else(bad)?.1.into() };
            let n = bytes.len() as u64;
            // a damaged song must not take the window with it
            let mut song = std::panic::catch_unwind(|| Decoder::builder().with_data(Cursor::new(bytes.clone())).with_byte_len(n).with_seekable(true).with_hint("mp3").build()).map_err(|_| bad())?.map_err(|_| bad())?;
            if from > 0.0 { let _ = song.try_seek(Duration::from_secs_f64(from)); }
            Ok((bytes, song))
        }, move |app, got| {
            if mine != app.mus.wish { return } // stopped, or another song, while it was read
            let at = app.mus.open.as_ref().map_or("list".to_string(), |o| o.0.clone());
            let (bytes, song) = match got { Ok(v) => v, Err(e) => { app.mus.tell(&at, Said::bad(e)); return } };
            app.mus.bytes = Some((file.clone(), bytes));
            if app.mus.sink.is_none() {
                match rodio::DeviceSinkBuilder::open_default_sink() { Ok(mut s) => { s.log_on_drop(false); app.mus.sink = Some(s); } Err(_) => { app.mus.tell(&at, Said::bad("Windows has no speakers or headphones to play it on.")); return } }
            }
            let Some(sink) = &app.mus.sink else { return };
            let player = rodio::Player::connect_new(sink.mixer());
            app.mus.offset = from;
            (app.mus.player, app.mus.playing, app.mus.asked) = (Some(player), Some(file), (!app.running()).then(Instant::now));
            app.mus.sound();
            if let Some(player) = &app.mus.player { player.append(song); }
        });
    }
    /// Reads how long a song is, for its bar. One that can't be read has none.
    fn measure(&mut self, file: &str) {
        if self.mus.lengths.contains_key(file) || self.mus.measured.as_deref() == Some(file) { return }
        self.mus.measured = Some(file.into());
        let name = file.to_string();
        self.back.beside(move |me| -> Option<(String, Arc<[u8]>, f64)> {
            let bytes: Arc<[u8]> = ps5_mods::port::file(&me.home, &format!("song?name={}", crate::settings::encoded(&name)))?.1.into();
            let n = bytes.len() as u64;
            let song = std::panic::catch_unwind(|| Decoder::builder().with_data(Cursor::new(bytes.clone())).with_byte_len(n).with_seekable(true).with_hint("mp3").build()).ok()?.ok()?;
            let long = song.total_duration()?.as_secs_f64();
            Some((name, bytes, long))
        }, |app, got| if let Some((file, bytes, long)) = got { if app.mus.playing.is_none() { app.mus.bytes = Some((file.clone(), bytes)); } app.mus.lengths.insert(file, long); });
    }
    /// The bar of the open song: drag it, and the song plays from there. The line is where it starts in the game.
    fn mu_scrub(&mut self, ui: &mut Ui, file: &str, start: f64, now: f64) {
        self.measure(file);
        let Some(long) = self.mus.lengths.get(file).copied().filter(|long| *long > 1.0) else { return };
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 26.0));
        let r = ui.interact(rect, ui.scope_id().with("mu-scrub"), Sense::click_and_drag());
        let (left, right, y) = (rect.left() + 9.0, rect.right() - 9.0, rect.center().y);
        let place = |at: f64| left + (right - left) * (at / long).clamp(0.0, 1.0) as f32;
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on() || r.clicked()) {
            self.mus.scrub = Some(f64::from((p.x.clamp(left, right) - left) / (right - left)) * (long - 1.0));
        }
        let at = self.mus.scrub.unwrap_or(now);
        let p = ui.painter();
        p.rect_filled(Rect::from_min_max(pos2(left, y - 2.5), pos2(right, y + 2.5)), 2.5, white(0.14));
        p.rect_filled(Rect::from_x_y_ranges(left..=place(at), y - 2.5..=y + 2.5), 2.5, MINT);
        p.vline(place(start), y - 9.0..=y + 9.0, Stroke::new(2.0, TEXT));
        p.circle(pos2(place(at), y), if r.hovered() || r.dragged() { 9.0 } else { 8.0 }, MINT, Stroke::new(2.0, INK));
        trial::seen(ui, "mu-scrub", rect);
        if !r.is_pointer_button_down_on() && let Some(to) = self.mus.scrub.take() { self.play_song(file, Some(tenths(to) as f64 / 10.0)); }
    }
    /// A game that starts while a song plays here ends the song, also one that was not started with the manager's PLAY.
    pub fn watch_music(&mut self, ctx: &eframe::egui::Context) {
        if self.mus.playing.is_none() { return }
        if !self.mus.sounding() { self.stop_music(); return }
        ctx.request_repaint_after(Duration::from_millis(50));
        if self.mus.asked.is_some_and(|t| t.elapsed() >= Duration::from_secs(1)) {
            self.mus.asked = None;
            let mine = self.mus.wish;
            self.back.call("running", json!({}), Box::new(move |app, got| {
                if mine != app.mus.wish { return }
                if got.is_ok_and(|r| r["running"] == true) { app.stop_music(); app.look(); } else { app.mus.asked = Some(Instant::now()); }
            }));
        }
    }
    /// Saves where a song starts. It is shown at once and the sound goes on; of quick presses the last one counts.
    fn set_start(&mut self, role: &str, file: &str, seconds: f64) -> f64 {
        let to = tenths(seconds) as f64 / 10.0;
        let here = self.mus.here(role, file);
        if let (Some(Loud::Song { place, .. }), Some(starts)) = (here, self.mus.data.as_mut().and_then(|d| d.raw["starts"].as_object_mut())) { starts.insert(place, json!(to)); }
        self.mus.said = Said::ok(format!("Saved. It starts at {} now.", clock(to)));
        self.mus.place = self.mus.open.as_ref().map_or(String::new(), |o| o.0.clone());
        self.mus.next = Some(json!({"whose": self.mus.whose(), "kind": role, "song": file, "seconds": to}));
        self.save_start();
        to
    }
    fn save_start(&mut self) {
        if self.mus.saving { return }
        let Some(wish) = self.mus.next.take() else { return };
        self.mus.saving = true;
        self.back.call("music/start", wish, Box::new(|app, got| {
            app.mus.saving = false;
            if let Err(e) = got { app.mus.said = Said::bad(e); app.mus.next = None; app.load_music(); } // it stands where the press was
            app.save_start();
        }));
    }
    fn set_songs(&mut self, role: &str, songs: Vec<String>, words: String) {
        let place = role.to_string();
        self.back.call("music/pick", json!({"whose": self.mus.whose(), "role": role, "songs": songs}), Box::new(move |app, got| { app.mus.tell(&place, got.map_or_else(Said::bad, |_| Said::ok(words))); app.load_music(); app.look(); }));
    }

    /// Only as many columns as there is something to show: the list, a club's players, and the songs.
    pub fn music_page(&mut self, ui: &mut Ui, room: Rect) {
        let runs = self.runs.clone();
        let none = None::<fn(&mut Ui, &mut App)>;
        let mut inner = ui.new_child(UiBuilder::new().max_rect(room));
        let ui = &mut inner;
        let mut foot = 0.0;
        if self.mus.data.is_none() {
            let t = if self.mus.said.0.is_empty() { "Reading the songs …".to_string() } else { self.mus.said.0.clone() };
            column(ui, &runs, "mu-left", Rect::from_min_size(room.min, vec2(room.width().min(420.0), room.height())), &mut foot, self, |ui, _| hint(ui, &t, TEXT), none);
            return;
        }
        let gap = if room.width() < 1000.0 { 12.0 } else { 16.0 };
        let list = (room.width() * 0.27).clamp(240.0, 400.0);
        let left = Rect::from_min_size(room.min, vec2(list, room.height()));
        column(ui, &runs, "mu-left", left, &mut foot, self, |ui, app| app.mu_left(ui), none);
        let mut rest = Rect::from_min_max(pos2(left.right() + gap, room.top()), room.max);
        let team = self.mus.man != Some(Who::Rtts) && self.mus.data.as_ref().is_some_and(|d| d.club(self.mus.club).is_some());
        // beside the songs when there is room for both; else the players stand under the songs
        let beside = team && rest.width() >= 760.0;
        if beside {
            let wide = (rest.width() * 0.32).clamp(290.0, 380.0);
            column(ui, &runs, "mu-team", Rect::from_min_size(rest.min, vec2(wide, rest.height())), &mut foot, self, |ui, app| app.mu_team(ui, true), none);
            rest.min.x += wide + gap;
        }
        // no wider than its cards are comfortable to read
        let cards = self.mus.roles().len().max(1) as f32;
        rest.max.x = rest.max.x.min(rest.min.x + cards * 470.0 + (cards - 1.0) * 14.0 + 44.0);
        column(ui, &runs, "mu-songs", rest, &mut foot, self, |ui, app| {
            app.mu_songs(ui, beside);
            if team && !beside { ui.add_space(10.0); app.mu_team(ui, false); }
        }, none);
    }

    fn mu_said(&self, ui: &mut Ui, place: &str) { if self.mus.place == place && !self.mus.said.0.is_empty() { ui.add_space(8.0); words(ui, &self.mus.said.0, ty(Cut::Body, 15.0, self.mus.said.color()).line(1.3)); } }

    fn mu_left(&mut self, ui: &mut Ui) {
        let count = self.mus.songs().len();
        let top = ui.cursor().min;
        let right = top.x + ui.available_width();
        title(ui, "MUSIC+", &crate::many(count, "SONG", "SONGS"));
        // one switch for all songs, here and nowhere else
        let songs = self.state["songs"].clone();
        let some = songs["picked"].as_u64() > Some(0);
        let on = some && songs["off"] != true;
        if switch(ui, "mu-switch", Rect::from_min_size(pos2(right - 74.0, top.y - 1.0), vec2(74.0, 32.0)), if on { Look::On } else { Look::Off }, some && self.busy.is_none(), false).clicked() {
            self.change("songs/set", json!({"on": !on}), |app, got| { if let Err(e) = got { app.mus.tell("list", Said::bad(e)); } app.look(); });
        }
        let (problem, remark) = (text(&songs, "problem"), text(&songs, "remark"));
        if !some { hint(ui, "Pick a song first, then they play.", TEXT); }
        else if !problem.is_empty() { hint(ui, &format!("Your songs can't play yet: {problem}"), WARN); }
        else if !on { hint(ui, "Your songs are off. The game's own music plays.", WARN); }
        else if songs["on"] == true && !remark.is_empty() { hint(ui, remark, TEXT); }
        hint(ui, "Put MP3s into the songs folder, then pick them here. This is new and still being tested.", dim());
        ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            if button(ui, &self.runs, "mu-folder", "OPEN SONGS FOLDER", Kind::Mint, true, true).clicked() { self.back.call("open", json!({"what": "songs"}), Box::new(|app, got| if let Err(e) = got { app.mus.tell("list", Said::bad(e)); })); }
            if button(ui, &self.runs, "mu-again", "LOOK AGAIN", Kind::Ghost, true, true).clicked() { self.load_music(); }
        });
        self.mu_said(ui, "list");
        ui.add_space(14.0);
        let wide = ui.available_width();
        if VOLUME { self.mu_volumes(ui, wide); ui.add_space(14.0); }
        self.mu_own(ui, wide);
        ui.add_space(14.0);
        words(ui, "CLUBS", HEAD);
        ui.add_space(6.0);
        field(ui, "mu-search", &mut self.mus.query, wide, 60, "Search clubs and players", None, true);
        ui.add_space(8.0);
        ui.spacing_mut().item_spacing.y = 4.0;
        let find = self.mus.query.trim().to_lowercase();
        let (mut club, mut man) = (None, None);
        if let Some(d) = &self.mus.data {
            let (clubs, players) = if find.is_empty() { (d.clubs.iter().filter(|c| c.level == "MLB").collect(), vec![]) } else { d.found(&find) };
            if clubs.is_empty() && players.is_empty() { hint(ui, "Nothing found.", dim()); }
            let teams: Vec<u64> = d.players.iter().filter(|p| p.changed).filter_map(|p| p.club).collect();
            for c in clubs {
                let own = has(&d.raw["club_songs"][c.t.to_string()]) || teams.contains(&c.t);
                let lit = self.mus.club == Some(c.t) && self.mus.man != Some(Who::Rtts);
                if plain_row(ui, &format!("mu-club:{}", c.t), lit, &c.full, if own { "SONGS" } else { "" }, own, wide) { club = Some(c.t); }
            }
            for p in players { if self.mu_row(ui, p, "list") { man = Some(p.clone()); } }
        }
        if club.is_some() { self.mu_turn(None, club); }
        if let Some(p) = man { let club = p.club.or(self.mus.club); self.mu_turn(Some(Who::Man(p)), club); }
        ui.spacing_mut().item_spacing.y = 0.0;
    }
    /// One slider for each moment.
    fn mu_volumes(&mut self, ui: &mut Ui, wide: f32) {
        words(ui, "VOLUME", HEAD);
        ui.add_space(4.0);
        for (role, name, ..) in ROLES { self.mu_volume(ui, wide, name, &Loud::Kind(role)); }
        hint(ui, "At 0, a song is as loud as the game's own music. Open a song to give it a volume of its own.", dim());
    }
    /// A name, where it stands, and the slider under both. The line across it is 0.
    fn mu_volume(&mut self, ui: &mut Ui, wide: f32, name: &str, of: &Loud) {
        let now = self.mus.volume(of);
        let (least, top) = (match of { Loud::Kind(_) => QUIETEST, Loud::Song { .. } => SONG }, self.mus.top());
        let at = ui.cursor().min;
        let shown = lay(ui, &signed(now), ty(Cut::Bold, 14.0, MINT), wide, Some(1));
        paint(ui.painter(), at, lay(ui, name, ty(Cut::Body, 15.0, TEXT), wide - shown.size().x - 10.0, Some(1)));
        paint(ui.painter(), pos2(at.x + wide - shown.size().x, at.y + 1.0), shown);
        ui.add_space(18.0);
        let (_, rect) = ui.allocate_space(vec2(wide, 24.0));
        let key = match of { Loud::Kind(role) => format!("mu-volume:{role}"), Loud::Song { .. } => "mu-volume:song".into() };
        let r = ui.interact(rect, ui.scope_id().with(&key), if self.busy.is_none() { Sense::click_and_drag() } else { Sense::hover() });
        let (left, right, y) = (rect.left() + 9.0, rect.right() - 9.0, rect.center().y);
        let place = |db: i32| left + (right - left) * (db - least) as f32 / (top - least) as f32;
        let near = |db: f32| (db / STEP as f32).round() as i32 * STEP;
        let mut to = now;
        if let Some(p) = r.interact_pointer_pos().filter(|_| r.is_pointer_button_down_on() || r.clicked()) {
            let x = p.x.clamp(left, right);
            to = near(least as f32 + (top - least) as f32 * (x - left) / (right - left));
            r.request_focus();
        }
        if r.has_focus() {
            ui.memory_mut(|m| m.set_focus_lock_filter(r.id, egui::EventFilter { horizontal_arrows: true, ..Default::default() }));
            to += STEP * ui.input(|i| i.num_presses(egui::Key::ArrowRight) as i32 - i.num_presses(egui::Key::ArrowLeft) as i32);
        }
        // The wheel moves the slider, not the page, once the mouse has rested on it: one that only slides past under it stays as it is.
        if r.hovered() {
            let now = ui.input(|i| i.time);
            if self.mus.over.as_ref().is_none_or(|o| o.0 != *of) { self.mus.over = Some((of.clone(), now, 0.0)); }
            if let Some((_, since, turned)) = &mut self.mus.over && now - *since > 0.25 {
                *turned += ui.input(|i| i.events.iter().map(|e| match e { egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } => delta.y / 50.0, egui::Event::MouseWheel { delta, .. } => delta.y, _ => 0.0 }).sum::<f32>());
                to += turned.trunc() as i32 * STEP;
                *turned = turned.fract();
                ui.input_mut(|i| i.smooth_scroll_delta.y = 0.0);
            }
        } else if self.mus.over.as_ref().is_some_and(|o| o.0 == *of) { self.mus.over = None; }
        let to = to.clamp(least, top);
        if to != now { self.mus.moved = Some((of.clone(), to)); self.mus.sound(); }
        let p = ui.painter();
        p.rect_filled(Rect::from_min_max(pos2(left, y - 2.5), pos2(right, y + 2.5)), 2.5, white(0.14));
        p.rect_filled(Rect::from_x_y_ranges(left..=place(to), y - 2.5..=y + 2.5), 2.5, MINT);
        p.vline(place(0), y - 7.0..=y + 7.0, Stroke::new(2.0, white(0.4)));
        p.circle(pos2(place(to), y), if r.hovered() || r.dragged() { 9.0 } else { 8.0 }, MINT, Stroke::new(2.0, if r.has_focus() { TEXT } else { INK }));
        trial::seen(ui, &key, rect);
        // saved once the hand is off it, not at every step
        if !r.is_pointer_button_down_on() && let Some((moved, db)) = self.mus.moved.take_if(|m| m.0 == *of) {
            let wish = match &moved { Loud::Kind(role) => json!({"kind": role, "db": db}), Loud::Song { role, file, .. } => json!({"whose": self.mus.whose(), "kind": role, "song": file, "db": db}) };
            if let Some(d) = &mut self.mus.data { match &moved { Loud::Kind(role) => d.raw["kinds"][*role] = json!(db), Loud::Song { place, .. } => d.raw["own"][place.as_str()] = json!(db) } }
            self.back.call("music/volume", wish, Box::new(|app, got| if let Err(e) = got { app.mus.tell("list", Said::bad(e)); app.load_music(); }));
        }
    }
    /// The player's own career stands out above the clubs.
    fn mu_own(&mut self, ui: &mut Ui, wide: f32) {
        let on = self.mus.man == Some(Who::Rtts);
        let count = self.mus.data.as_ref().map_or(0, |d| d.raw["rtts"].as_object().into_iter().flatten().map(|(_, s)| s.as_array().map_or(0, Vec::len)).sum::<usize>());
        let (_, rect) = ui.allocate_space(vec2(wide, 60.0));
        let r = ui.interact(rect, ui.scope_id().with("mu-rtts"), Sense::click());
        if on { self.runs.focus(ui.painter(), rect, 0.0); }
        else { ui.painter().rect(rect, 0.0, Color32::from_rgba_unmultiplied(16, 40, 44, 230), Stroke::new(1.0, if r.hovered() { MINT } else { teal_line() }), StrokeKind::Inside); }
        ring(ui, &r, 0.0);
        let (ink, soft) = if on { (INK, Color32::from_rgba_unmultiplied(4, 18, 15, 210)) } else { (TEXT, dim()) };
        let big = ty(Cut::Head, 19.0, ink).spaced(0.01);
        let name = ["YOUR ROAD TO THE SHOW PLAYER", "YOUR PLAYER"].into_iter().find(|n| lay(ui, n, big, f32::INFINITY, None).size().x <= wide - 28.0).unwrap_or("YOUR PLAYER");
        beside(ui, rect.left() + 14.0, rect.top() + 21.0, name, big, wide - 28.0);
        beside(ui, rect.left() + 14.0, rect.top() + 42.0, &match count { 0 => "No songs yet".to_string(), n => crate::many(n, "song picked", "songs picked") }, ty(Cut::Body, 14.0, soft), wide - 28.0);
        trial::seen(ui, "mu-rtts", rect);
        if r.clicked() { self.mu_turn(Some(Who::Rtts), self.mus.club); }
    }
    /// Shows somebody else: the open song and the last message belong to who was there before.
    fn mu_turn(&mut self, man: Option<Who>, club: Option<u64>) {
        if self.mus.man == man && self.mus.club == club { return }
        self.stop_music();
        (self.mus.man, self.mus.club, self.mus.open, self.mus.said) = (man, club, None, Said::default());
    }
    fn mu_row(&self, ui: &mut Ui, p: &Player, at: &str) -> bool {
        player_row(ui, &format!("mu-{at}:{}", p.row), matches!(&self.mus.man, Some(Who::Man(m)) if m.same(p)), p, "", "", if p.changed { "SONGS" } else { "" })
    }
    fn mu_team(&mut self, ui: &mut Ui, named: bool) {
        let Some(club) = self.mus.data.as_ref().and_then(|d| d.club(self.mus.club)).cloned() else { return };
        title(ui, if named { &club.full } else { "Its players" }, "");
        let wide = ui.available_width();
        if plain_row(ui, "mu-park", self.mus.man.is_none(), "The whole club", if has(self.mus.data.as_ref().map_or(&Value::Null, |d| &d.raw["club_songs"][club.t.to_string()])) { "SONGS" } else { "" }, true, wide) { self.mu_turn(None, Some(club.t)); }
        let mut man = None;
        if let Some(d) = &self.mus.data {
            let men = d.team(club.t);
            for (head, pitch) in [("POSITION PLAYERS", false), ("PITCHERS", true)] {
                ui.add_space(12.0);
                words(ui, head, HEAD);
                ui.add_space(6.0);
                ui.spacing_mut().item_spacing.y = 4.0;
                for p in men.iter().filter(|p| (p.slot < 30) == pitch) { if self.mu_row(ui, p, "man") { man = Some((*p).clone()); } }
                ui.spacing_mut().item_spacing.y = 0.0;
            }
        }
        if let Some(p) = man { self.mu_turn(Some(Who::Man(p)), Some(club.t)); }
    }

    /// Who is picked, and a card for each moment they can have songs for.
    fn mu_songs(&mut self, ui: &mut Ui, beside: bool) {
        let club = self.mus.data.as_ref().and_then(|d| d.club(self.mus.club)).map(|c| c.full.clone());
        let who = match (&self.mus.man, &club) { (Some(Who::Rtts), _) => "Your player".into(), (Some(Who::Man(p)), _) => p.name(), (None, Some(_)) if beside => "The whole club".into(), (None, Some(c)) => c.clone(), _ => { hint(ui, "Pick a club.", dim()); return } };
        title(ui, &who, "");
        hint(ui, "Your songs play in the home club's park. What you change here counts from the next game you start with PLAY.", dim());
        ui.add_space(6.0);
        let roles = self.mus.roles();
        let full = ui.available_width();
        let gap = 14.0;
        let n = (((full + gap) / (262.0 + gap)).floor() as usize).clamp(1, roles.len());
        let wide = (full - gap * (n - 1) as f32) / n as f32;
        for line in roles.chunks(n) {
            let top = ui.cursor().min;
            let mut tall: f32 = 0.0;
            // cards of a line are equally high; the height comes from the frame before
            let even = line.iter().map(|r| self.mus.heights.get(*r).copied().unwrap_or(0.0)).fold(0.0, f32::max);
            for (k, role) in line.iter().enumerate() {
                let at = Rect::from_min_size(top + vec2(k as f32 * (wide + gap), 0.0), vec2(wide, 4000.0));
                let behind = ui.painter().add(Shape::Noop);
                let mut card = ui.new_child(UiBuilder::new().max_rect(at.shrink(16.0)).id_salt(*role));
                self.mu_card(&mut card, role);
                let need = card.min_rect().height() + 32.0;
                if self.mus.heights.insert(role.to_string(), need).is_none_or(|h| (h - need).abs() > 0.5) { ui.ctx().request_repaint(); }
                tall = tall.max(need);
                ui.painter().set(behind, Shape::Rect(egui::epaint::RectShape::new(Rect::from_min_size(at.min, vec2(wide, need.max(even))), 0.0, Color32::from_rgba_unmultiplied(10, 34, 40, 200), Stroke::new(1.0, teal_line()), StrokeKind::Inside)));
            }
            ui.allocate_space(vec2(full, tall));
            ui.add_space(gap);
        }
    }

    fn mu_card(&mut self, ui: &mut Ui, role: &str) {
        let (_, name, his, club) = ROLES.iter().find(|r| r.0 == role).copied().unwrap_or(ROLES[0]);
        words(ui, &name.to_uppercase(), HEAD);
        ui.add_space(3.0);
        words(ui, if self.mus.man.is_none() { club } else if self.mus.man == Some(Who::Rtts) { OWN.iter().find(|o| o.0 == role).map_or(his, |o| o.1) } else { his }, HINT);
        ui.add_space(10.0);
        let songs = self.mus.songs();
        let mine = self.mus.mine(role);
        for s in &mine {
            let here = songs.contains(s);
            let open = self.mus.open.as_ref().is_some_and(|o| o.0 == role && o.1 == *s);
            let end = if !here { "not in the folder".into() } else if open { String::new() } else { if self.mus.start(role, s) > 0.0 { format!("from {}", clock(self.mus.start(role, s))) } else { "from the start".into() } };
            let behind = ui.painter().add(Shape::Noop);
            let top = ui.cursor().min;
            let wide = ui.available_width();
            if plain_row(ui, &format!("mu-song:{role}:{s}"), open, name_of(s), &end, false, wide) {
                self.stop_music();
                self.mus.said = Said::default();
                self.mus.open = if open { None } else { Some((role.into(), s.clone())) };
            }
            if open {
                egui::Frame::NONE.inner_margin(egui::Margin { left: 14, right: 12, top: 8, bottom: 12 }).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    if here { self.mu_start(ui, role, s); } else { hint(ui, "Put the MP3 back into the songs folder, or remove it here.", WARN); }
                    self.mu_said(ui, role);
                    ui.add_space(10.0);
                    if button(ui, &self.runs, &format!("mu-off:{role}:{s}"), "REMOVE FROM THIS LIST", Kind::Ghost, true, true).clicked() {
                        self.stop_music();
                        self.mus.open = None;
                        self.set_songs(role, mine.iter().filter(|x| *x != s && songs.contains(x)).cloned().collect(), "It is off this list.".into());
                    }
                });
                let all = Rect::from_min_max(top, pos2(top.x + wide, ui.cursor().top()));
                ui.painter().set(behind, Shape::Rect(egui::epaint::RectShape::new(all, 0.0, Color32::from_rgb(4, 22, 28), Stroke::new(1.0, MINT.gamma_multiply(0.6)), StrokeKind::Inside)));
            }
            ui.add_space(6.0);
        }
        if mine.len() > 1 { hint(ui, "They take turns.", dim()); }
        let mut options = vec![(String::new(), if songs.is_empty() { "No songs in the folder yet" } else if mine.is_empty() { "Pick a song …" } else { "Add another song …" }.to_string())];
        options.extend(songs.iter().filter(|s| !mine.contains(s)).map(|s| (s.clone(), name_of(s).to_string())));
        let left = options.len() > 1;
        if !left && !songs.is_empty() { options[0].1 = "All your songs are in this list".into(); }
        let wide = ui.available_width();
        if let Some(s) = select(ui, &format!("mu-add:{role}"), &options, "", wide, None, left) {
            self.stop_music();
            self.mus.open = Some((role.into(), s.clone()));
            self.set_songs(role, mine.iter().cloned().chain([s.clone()]).collect(), "Added. It plays from the next game on.".into());
        }
        if self.mus.open.as_ref().is_none_or(|o| o.0 != role) { self.mu_said(ui, role); }
    }

    /// The player of the open song: where it starts in this list.
    fn mu_start(&mut self, ui: &mut Ui, role: &str, file: &str) {
        let (on, start) = (self.mus.plays(file), self.mus.start(role, file));
        let shown = self.mus.scrub.unwrap_or(if on { self.mus.at() } else { start });
        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 42.0));
        let big = ty(Cut::Body, 32.0, if on { TEXT } else { MINT });
        beside(ui, rect.left(), rect.center().y, &clock(shown), big, 200.0);
        let x = rect.left() + lay(ui, "00:00.0", big, 300.0, None).size().x + 14.0;
        beside(ui, x, rect.center().y, &if on { format!("starts at {}", clock(start)) } else { "where it starts".into() }, ty(Cut::Body, 14.0, white(0.72)), rect.right() - x);
        self.mu_scrub(ui, file, start, shown);
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 6.0;
            if on { if button(ui, &self.runs, "mu-stop", "STOP", Kind::Ghost, true, true).clicked() { self.stop_music(); } }
            else if button(ui, &self.runs, "mu-play", "PLAY", Kind::Mint, true, true).clicked() { self.play_song(file, None); }
            if button(ui, &self.runs, "mu-here", "START HERE", Kind::Mint, true, on).clicked() { let at = self.mus.at(); self.set_start(role, file, at); }
        });
        ui.add_space(6.0);
        for row in [[-5.0, -0.5, -0.1_f64], [0.1, 0.5, 5.0]] {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 6.0;
                for by in row {
                    let sign = if by > 0.0 { "+" } else { "−" };
                    if button(ui, &self.runs, &format!("mu-by:{by}"), &format!("{sign}{} s", by.abs()), Kind::Ghost, true, true).clicked() { let to = self.set_start(role, file, start + by); self.play_song(file, Some(to)); }
                }
            });
            ui.add_space(6.0);
        }
        ui.add_space(8.0);
        words(ui, "Drag the bar or press PLAY, then press START HERE at the right place. The same song in another list has its own start.", HINT);
        if let Some(of) = self.mus.here(role, file).filter(|_| VOLUME) {
            ui.add_space(12.0);
            let wide = ui.available_width();
            self.mu_volume(ui, wide, "This song's volume here", &of);
            let Loud::Song { role, .. } = of else { return };
            let (all, own, top) = (self.mus.volume(&Loud::Kind(role)), self.mus.volume(&of), self.mus.top());
            let name = ROLES.iter().find(|r| r.0 == role).map_or("", |r| r.1);
            let sum = all + own;
            words(ui, &format!("Plays at {}{}: {name} {}, this song {}.", signed(sum.clamp(LEAST, top)), if sum > top { ", the loudest" } else if sum < LEAST { ", the quietest" } else { "" }, signed(all), signed(own)), ty(Cut::Bold, 14.0, TEXT).line(1.3));
            words(ui, "Only in this list. The same song in another list has its own volume.", HINT);
        }
    }
}

/// The same moments, said to the person whose career it is.
const OWN: [(&str, &str); 3] = [("walkup", "Plays when you walk up to bat."), ("homer", "Plays when you hit one out."), ("entrance", "Plays when you come in from the bullpen.")];
fn has(v: &Value) -> bool { v.as_object().is_some_and(|o| !o.is_empty()) }
