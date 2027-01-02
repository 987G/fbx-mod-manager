//! HOME: the game's four facts, the list of mods and the card of the picked one.
use std::collections::BTreeSet;

use eframe::egui::{self, Color32, EventFilter, Id, Key, Mesh, Rect, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use serde_json::{Map, Value, json};

use crate::look::*;
use crate::{App, Page, Tone, listed, many, text, trial};

#[derive(Default)]
pub struct Extra { list_more: bool, card_more: bool }

/// For a mod that changes the game's data, "parts" is a number.
pub fn has_parts(m: &Value) -> bool { m["parts"].is_array() }
fn parts(m: &Value) -> &[Value] { m["parts"].as_array().map_or(&[], Vec::as_slice) }
fn yes(v: &Value, key: &str) -> bool { v[key] == true }
fn flag(m: &Value) -> &'static str { match text(m, "mode") { "on" => "ON", "partly" => "PARTLY ON", "foreign" => "CHANGED", _ => "OFF" } }
fn initials(name: &str) -> String { name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase() }
fn kind(m: &Value) -> String {
    let files = m["files"].as_array().map_or(0, Vec::len);
    if files > 0 { many(files, "FILE", "FILES") } else if m["places"].as_u64() > Some(0) { "GAME CODE".into() }
    else if has_parts(m) { many(parts(m).iter().filter(|p| yes(p, "ready")).count(), "PART", "PARTS") }
    else if m["parts"].as_u64() > Some(0) { "PICTURES AND DATA".into() } else { "SETTING".into() }
}

/// The parts that are on and need one of `ids`, directly or through another part.
fn needing(m: &Value, ids: &[String]) -> Vec<(String, String)> {
    let mut found: BTreeSet<&str> = ids.iter().map(String::as_str).collect();
    loop {
        let before = found.len();
        for p in parts(m) {
            if yes(p, "ready") && yes(p, "on") && p["needs"].as_array().into_iter().flatten().any(|n| n.as_str().is_some_and(|n| found.contains(n))) { found.insert(text(p, "id")); }
        }
        if found.len() == before { break }
    }
    parts(m).iter().filter(|p| found.contains(text(p, "id")) && !ids.iter().any(|i| i == text(p, "id"))).map(|p| (text(p, "id").into(), text(p, "name").into())).collect()
}

/// Darkens the lower edge while more follows below it.
fn fade(ui: &Ui, rect: Rect) {
    let (clear, dark) = (Color32::from_rgba_unmultiplied(3, 15, 22, 0), Color32::from_rgba_unmultiplied(3, 15, 22, 244));
    let mut mesh = Mesh::default();
    for (p, c) in [(pos2(rect.left(), rect.bottom() - 56.0), clear), (pos2(rect.right(), rect.bottom() - 56.0), clear), (rect.right_bottom(), dark), (rect.left_bottom(), dark)] { mesh.colored_vertex(p, c); }
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(0, 2, 3);
    ui.painter().add(Shape::mesh(mesh));
}

pub const SUB: Type = ty(Cut::Bold, 19.0, TEAL_HI).italic();
pub const NOTE: Type = ty(Cut::Body, 15.0, TEXT).line(1.35);
pub const ABOUT: Type = ty(Cut::Body, 13.0, TEXT).line(1.35);

/// The height of the row of the main mod, Real Baseball Overhaul: it is what most people come for.
const MAIN: f32 = 116.0;
fn is_main(m: &Value) -> bool { ps5_mods::names::is(text(m, "id")) }

impl App {
    pub fn home_page(&mut self, ui: &mut Ui, room: Rect) {
        let room = self.update_banner(ui, room);
        let stacked = room.width() < 830.0;
        if !stacked {
            let below = self.facts(ui, room, 4);
            let gap = if room.width() < 1000.0 { 14.0 } else { 20.0 };
            let left = ((room.width() - gap) / 2.15).max(300.0);
            self.list(ui, Rect::from_min_size(below, vec2(left, room.bottom() - below.y)), false);
            self.card(ui, Rect::from_min_max(pos2(room.left() + left + gap, below.y), room.max), false);
            return;
        }
        ui.scope_builder(UiBuilder::new().max_rect(room), |ui| ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            let top = ui.cursor().min;
            let wide = ui.available_width() - 6.0;
            let below = self.facts(ui, Rect::from_min_size(top, vec2(wide, 400.0)), 2);
            let list = self.list(ui, Rect::from_min_size(below, vec2(wide, 5000.0)), true);
            let card = self.card(ui, Rect::from_min_size(pos2(top.x, list + 14.0), vec2(wide, 9000.0)), true);
            ui.allocate_space(vec2(1.0, card - top.y));
        }));
    }

    fn facts(&self, ui: &mut Ui, room: Rect, columns: usize) -> egui::Pos2 {
        let g = &self.state["game"];
        let or = |key| if text(g, key).is_empty() { if self.loaded { "Not found" } else { "…" } } else { text(g, key) };
        let on: Vec<&str> = self.mods().iter().filter(|m| text(m, "mode") != "off").map(|m| text(m, "name")).collect();
        let on: Vec<&str> = on.into_iter().chain((self.state["songs"]["on"] == true).then_some("Your songs")).collect();
        let on = if on.is_empty() { "None".into() } else { on.join(", ") };
        let folder = trial::folder(or("folder"));
        let cells = [("GAME FOLDER", folder.as_str()), ("FASTBALLX", or("fastballx")), ("GAME", if self.running() { "Running" } else { "Closed" }), ("MODS ON", on.as_str())];
        let (w, h) = (room.width() / columns as f32, 56.0);
        let all = Rect::from_min_size(room.min, vec2(room.width(), h * (4 / columns) as f32));
        self.runs.panel(ui.painter(), all);
        for (n, (k, v)) in cells.iter().enumerate() {
            let at = room.min + vec2(w * (n % columns) as f32, h * (n / columns) as f32);
            if n % columns > 0 { ui.painter().vline(at.x, at.y..=at.y + h, Stroke::new(1.0, white(0.08))); }
            if n >= columns { ui.painter().hline(at.x..=at.x + w, at.y, Stroke::new(1.0, white(0.08))); }
            paint(ui.painter(), at + vec2(16.0, 9.0), lay(ui, k, ty(Cut::Body, 13.0, dim()).spaced(0.08), w - 32.0, Some(1)));
            let value = lay(ui, v, ty(Cut::Body, 17.0, TEXT), w - 32.0, Some(1));
            let cut = value.elided;
            paint(ui.painter(), at + vec2(16.0, 27.0), value);
            let r = ui.interact(Rect::from_min_size(at, vec2(w, h)), Id::unique(("fact", n)), Sense::hover());
            if cut { r.on_hover_text(*v); }
        }
        pos2(room.left(), all.bottom() + 14.0)
    }

    /// Draws the list and gives back where it ends.
    fn list(&mut self, ui: &mut Ui, room: Rect, whole: bool) -> f32 {
        let mods = self.mods().to_vec();
        let on = mods.iter().filter(|m| text(m, "mode") != "off").count();
        let problem = text(&self.state["game"], "problem").to_string();
        let warned = (!problem.is_empty()).then(|| lay(ui, &problem, ty(Cut::Body, 15.0, WARN).line(1.35), room.width() - 51.0, None));
        let extra = warned.as_ref().map_or(0.0, |g| g.size().y + 26.0);
        let (head, foot) = (53.0, 32.0 + self.buttons_height(ui, room.width()));
        let main = mods.first().is_some_and(is_main);
        let rows = if mods.is_empty() { 60.0 } else { mods.len() as f32 * 78.0 - 6.0 + 20.0 + if main { MAIN - 72.0 } else { 0.0 } + if main && mods.len() > 1 { 30.0 } else { 0.0 } };
        let shown = if whole { rows } else { rows.min(room.height() - head - extra - foot).max(90.0) };
        let all = Rect::from_min_size(room.min, vec2(room.width(), head + extra + shown + foot));
        self.runs.panel(ui.painter(), all);
        let end = beside(ui, all.left() + 16.0, all.top() + 27.0, "MODS", ty(Cut::Head, 30.0, TEXT).italic(), 200.0);
        beside(ui, end + 14.0, all.top() + 27.0, &format!("{on} OF {} ON", mods.len()), ty(Cut::Bold, 15.0, MINT).spaced(0.08), 200.0);
        ui.painter().hline(all.x_range(), all.top() + head, Stroke::new(1.0, white(0.08)));
        if let Some(g) = warned {
            let box_ = Rect::from_min_size(all.min + vec2(12.0, head + 10.0), vec2(all.width() - 24.0, g.size().y + 16.0));
            ui.painter().rect_filled(box_, 0.0, Color32::from_black_alpha(102));
            ui.painter().rect_filled(Rect::from_min_size(box_.min, vec2(3.0, box_.height())), 0.0, WARN);
            paint(ui.painter(), box_.min + vec2(15.0, 8.0), g);
        }
        let view = Rect::from_min_size(all.min + vec2(1.0, head + extra), vec2(all.width() - 2.0, shown));
        let mut act = None;
        ui.scope_builder(UiBuilder::new().max_rect(view).id_salt("mods"), |ui| {
            ui.set_clip_rect(view.intersect(ui.clip_rect()));
            let out = ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 6.0;
                ui.add_space(10.0);
                if mods.is_empty() && self.loaded { ui.horizontal(|ui| { ui.add_space(20.0); words(ui, "No mods in the mods folder.", ty(Cut::Bold, 17.0, dim())); }); }
                for (n, m) in mods.iter().enumerate() {
                    if n == 1 && main {
                        let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
                        paint(ui.painter(), place.min + vec2(12.0, 4.0), lay(ui, "MORE MODS", ty(Cut::Bold, 14.0, dim()).spaced(0.08), place.width() - 24.0, Some(1)));
                    }
                    if let Some(a) = self.row(ui, n, m, mods.len()) { act = Some(a); }
                }
            });
            self.home.list_more = out.content_size.y - out.state.clamped_offset().y - out.inner_rect.height() > 8.0;
        });
        if self.home.list_more { fade(ui, Rect::from_min_max(view.min, pos2(view.right() - 12.0, view.bottom()))); }
        self.focus_row = false;
        let hint = view.bottom();
        ui.painter().hline(all.x_range(), hint, Stroke::new(1.0, white(0.08)));
        paint(ui.painter(), pos2(all.left() + 16.0, hint + 8.0), lay(ui, "↑ ↓ pick a mod · Space / Enter switch it on or off", ty(Cut::Body, 13.0, dim()), all.width() - 32.0, Some(1)));
        self.list_buttons(ui, Rect::from_min_max(pos2(all.left() + 16.0, hint + 32.0), pos2(all.right() - 16.0, all.bottom())));
        match act {
            Some(Act::Pick(id)) => { self.top_card |= self.picked != id; self.picked = id; self.focus_row = true; }
            Some(Act::Toggle(id)) => self.toggle(&id),
            None => {}
        }
        all.bottom()
    }

    const BUTTONS: [(&'static str, &'static str, Kind); 4] = [("add", "ADD A MOD FROM A ZIP", Kind::Mint), ("sets", "SETS OF MODS", Kind::Ghost), ("all:on", "ALL ON", Kind::Ghost), ("all:off", "ALL OFF", Kind::Ghost)];
    fn buttons_height(&self, ui: &Ui, wide: f32) -> f32 {
        let (mut x, mut lines) = (0.0, 1.0);
        for (_, label, _) in Self::BUTTONS {
            let w = lay(ui, label, ty(Cut::Head, 14.0, TEXT).spaced(0.04), f32::INFINITY, None).size().x + 24.0;
            if x > 0.0 && x + w > wide - 32.0 { lines += 1.0; x = 0.0; }
            x += w + 8.0;
        }
        lines * 40.0 + 8.0
    }
    fn list_buttons(&mut self, ui: &mut Ui, room: Rect) {
        let mut pressed = None;
        ui.scope_builder(UiBuilder::new().max_rect(room), |ui| ui.horizontal_wrapped(|ui| {
            ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
            for (key, label, kind) in Self::BUTTONS { if button(ui, &self.runs, key, label, kind, true, self.busy.is_none()).clicked() { pressed = Some(key); } }
        }));
        match pressed { Some("add") => self.choose_and_add(), Some("sets") => self.open_sets(), Some("all:on") => self.all_on(), Some("all:off") => self.all_off(), _ => {} }
    }

    fn row(&mut self, ui: &mut Ui, n: usize, m: &Value, count: usize) -> Option<Act> {
        let id = text(m, "id").to_string();
        let (on, lit) = (text(m, "mode") != "off", self.picked == id);
        let big = is_main(m);
        let high = if big { MAIN } else { 72.0 };
        let (place, _) = ui.allocate_exact_size(vec2(ui.available_width(), high), Sense::hover());
        let rect = Rect::from_min_max(place.min + vec2(10.0, 0.0), place.max - vec2(10.0, 0.0));
        let r = ui.interact(rect, Id::unique(("row", &id)), Sense::click());
        if lit && self.focus_row { r.request_focus(); ui.scroll_to_rect(rect.expand(10.0), None); }
        let p = ui.painter();
        if lit { self.runs.focus(p, rect, 0.0) } else if big {
            p.rect(rect, 0.0, if r.hovered() { Color32::from_rgba_unmultiplied(14, 66, 68, 240) } else { Color32::from_rgba_unmultiplied(9, 47, 52, 235) }, Stroke::new(1.5, MINT), StrokeKind::Inside);
        } else {
            p.rect(rect, 0.0, if r.hovered() { Color32::from_rgba_unmultiplied(30, 46, 50, 235) } else { Color32::from_rgba_unmultiplied(16, 20, 22, 219) }, Stroke::new(1.0, if r.hovered() { white(0.25) } else { line() }), StrokeKind::Inside);
        }
        p.rect_filled(Rect::from_min_size(rect.min, vec2(4.0, high)), 0.0, match (on, lit) { (true, true) => Color32::from_rgb(0x0d, 0x6b, 0x57), (true, false) => MINT, _ => white(0.1) });
        ring(ui, &r, 0.0);
        let side = if big { 88.0 } else { 64.0 };
        let art = Rect::from_min_size(rect.min + vec2(10.0, (high - side) / 2.0), vec2(side, side));
        if let Some(Some(pic)) = self.pictures.get(&id) {
            let s = pic.whole.resolution_vec2();
            let (u, v) = ((1.0 - (s.y / s.x).min(1.0)) / 2.0, (1.0 - (s.x / s.y).min(1.0)) / 2.0);
            p.image(pic.whole.id(), art, Rect::from_min_max(pos2(u, v), pos2(1.0 - u, 1.0 - v)), Color32::WHITE);
        } else {
            p.rect_filled(art, 3.0, if big { Color32::from_rgb(4, 26, 30) } else { Color32::from_rgb(9, 47, 52) });
            middle(ui, art, if big { "RBO".to_string() } else { initials(text(m, "name")) }.as_str(), ty(Cut::Head, if big { 32.0 } else { 24.0 }, if lit { TEXT } else { dim() }).italic());
        }
        let toggle = Rect::from_min_size(pos2(rect.right() - 86.0, rect.center().y - 16.0), vec2(74.0, 32.0));
        let (x, wide) = (art.right() + 12.0, toggle.left() - art.right() - 24.0);
        let ink = if lit { INK } else { TEXT };
        let title = text(m, "name").to_uppercase();
        // the main one as large as its place allows, never cut off
        let size = if big { [28.0, 25.0, 22.0].into_iter().find(|s| !lay(ui, &title, ty(Cut::Head, *s, ink).spaced(0.01), wide, Some(1)).elided).unwrap_or(20.0) } else { 20.0 };
        paint(ui.painter(), pos2(x, rect.top() + if big { 9.0 + (28.0 - size) / 2.0 } else { 5.0 }), lay(ui, &title, ty(Cut::Head, size, ink).spaced(0.01), wide, Some(1)));
        let whole = text(m, "description");
        let short = if big { whole.split_inclusive(". ").next().unwrap_or(whole).trim_end() } else { whole }; // the card says the rest
        let about = lay(ui, short, ty(Cut::Body, 14.0, if lit { Color32::from_rgba_unmultiplied(4, 18, 15, 217) } else { white(0.78) }), wide, Some(if big { 2 } else { 1 }));
        let cut = about.elided;
        paint(ui.painter(), pos2(x, rect.top() + if big { 44.0 } else { 28.0 }), about);
        let mut at = pos2(x, rect.top() + high - if big { 30.0 } else { 24.0 });
        if ["partly", "foreign"].contains(&text(m, "mode")) {
            at.x += 5.0 + tag(ui, at, flag(m), WARN, if lit { Color32::TRANSPARENT } else { WARN }, if lit { Color32::from_rgba_unmultiplied(4, 18, 15, 209) } else { Color32::TRANSPARENT });
        }
        let (c, e) = if lit { (Color32::from_rgba_unmultiplied(4, 18, 15, 217), Color32::from_rgba_unmultiplied(4, 18, 15, 102)) } else { (dim(), white(0.24)) };
        tag(ui, at, &kind(m), c, e, Color32::TRANSPARENT);
        trial::seen(ui, &format!("row:{id}"), Rect::from_min_max(rect.min, pos2(toggle.left() - 4.0, rect.max.y)));
        let free = self.busy.is_none();
        if switch(ui, &format!("switch:{id}"), toggle, if on { Look::On } else { Look::Off }, free, lit).clicked() { return Some(Act::Toggle(id)); }
        let focus = r.has_focus();
        if focus {
            ui.memory_mut(|mem| mem.set_focus_lock_filter(r.id, EventFilter { vertical_arrows: true, ..Default::default() }));
            let hit = |key: Key| ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Key { key: k, pressed: true, repeat, modifiers, .. } if *k == key && modifiers.is_none() && (!repeat || matches!(key, Key::ArrowUp | Key::ArrowDown)))));
            if hit(Key::Space) || hit(Key::Enter) { return free.then_some(Act::Toggle(id)); }
            let to = if hit(Key::ArrowUp) { n.checked_sub(1) } else if hit(Key::ArrowDown) { Some(n + 1) } else if hit(Key::Home) { Some(0) } else if hit(Key::End) { Some(count - 1) } else { None };
            if let Some(m) = to.and_then(|to| self.mods().get(to)) { return Some(Act::Pick(text(m, "id").into())); }
        }
        let by_mouse = r.clicked() && ui.input(|i| i.pointer.any_released());
        if cut { r.on_hover_text(text(m, "description")); }
        by_mouse.then_some(Act::Pick(id))
    }

    pub fn toggle(&mut self, id: &str) {
        if !self.free() { return }
        let Some(m) = self.mod_of(id).cloned() else { return };
        let (on, name) = (text(&m, "mode") == "off", text(&m, "name").to_string());
        self.top_card |= self.picked != id;
        self.picked = id.into();
        self.focus_row = self.page == Page::Home;
        if on { self.send_switch(m, on, name); return }
        self.before_off(&[id.to_string()], move |app| app.send_switch(m, on, name));
    }
    fn send_switch(&mut self, m: Value, on: bool, name: String) {
        let id = text(&m, "id").to_string();
        self.begin(format!("Switching {name} {} …", if on { "on" } else { "off" }));
        self.back.call("switch", json!({"id": id, "on": on}), Box::new(move |app, got| {
            app.focus_row = true;
            match got {
                Ok(v) => {
                    let n = v["count"].as_u64().unwrap_or(0) as usize;
                    let files = m["files"].as_array().map_or(0, Vec::len);
                    let how = if files > 0 { format!("{} changed and checked.", many(n, "file", "files")) }
                        else if m["places"].as_u64() > Some(0) { format!("{} in the game's program changed and checked.", many(n, "place", "places")) }
                        else if m["parts"].as_u64() > Some(0) { format!("{} of the game's files changed and checked.", many(n, "part", "parts")) }
                        else { "It counts from the next time you press PLAY.".into() };
                    let said = format!("{name} is {}. {how}", if on { "on" } else { "off" });
                    app.end(move |_| (said, Tone::Plain));
                }
                Err(e) if on => app.offer_swap(&m, e),
                Err(e) => app.end(move |_| (e, Tone::Error)),
            }
        }));
    }

    fn set_parts(&mut self, id: &str, name: &str, ids: Vec<String>, on: bool, group: bool) {
        if !self.free() { return }
        let Some(m) = self.mod_of(id).cloned() else { return };
        let others = if on { vec![] } else { needing(&m, &ids) };
        let (id, name) = (id.to_string(), name.to_string());
        if others.is_empty() { self.send_parts(id, name, ids, vec![], on); return }
        let (one, names) = (others.len() == 1, listed(&others.iter().map(|o| o.1.clone()).collect::<Vec<_>>()));
        let words = format!("{names} {} {}{name}. {} off as well.", if one { "needs" } else { "need" }, if group { "parts of " } else { "" }, if one { "It goes" } else { "They go" });
        self.ask(format!("Switch off {name}?"), words, if group || !one { "SWITCH ALL OFF" } else { "SWITCH BOTH OFF" }, move |app, yes| if yes { app.send_parts(id, name, ids, others, on) });
    }
    fn send_parts(&mut self, id: String, name: String, ids: Vec<String>, others: Vec<(String, String)>, on: bool) {
        let set: Map<String, Value> = ids.into_iter().chain(others.iter().map(|o| o.0.clone())).map(|p| (p, json!(on))).collect();
        let before = self.status.0.clone();
        self.begin(before);
        // shown at once; the look after it brings the program's word
        for m in self.state["mods"].as_array_mut().into_iter().flatten().filter(|m| m["id"] == id.as_str()) {
            for p in m["parts"].as_array_mut().into_iter().flatten() { if set.contains_key(text(p, "id")) { p["on"] = json!(on); } }
        }
        self.back.call("parts", json!({"mod": id, "set": set}), Box::new(move |app, got| match got {
            Ok(v) => app.end(move |app| {
                let also = |key: &str| v[key].as_array().into_iter().flatten().filter_map(|n| n.as_str().map(String::from)).collect::<Vec<_>>();
                let mut off: Vec<String> = others.into_iter().map(|o| o.1).collect();
                for n in also("also_off") { if !off.contains(&n) { off.push(n); } }
                let too = |names: &[String], word: &str| if names.is_empty() { String::new() } else { format!(" {} went {word} as well.", listed(names)) };
                let m = app.mod_of(&id);
                let tail = if m.is_some_and(|m| text(m, "mode") == "off") { format!(" It counts once {} is on.", text(m.unwrap(), "name")) } else if app.running() { " The game is running: this counts from its next start.".into() } else { String::new() };
                (format!("{name} is {}.{}{}{tail}", if on { "on" } else { "off" }, too(&also("also_on"), "on"), too(&off, "off")), Tone::Plain)
            }),
            Err(e) => app.end(move |_| (e, Tone::Error)),
        }));
    }

    fn pick_roster(&mut self, m: &Value, id: String, name: String) {
        if !self.free() || text(&m["rosters"], "picked") == id { return }
        let (off, of) = (text(m, "mode") == "off", text(m, "name").to_string());
        self.begin(format!("Putting in {name} …"));
        self.back.call("roster/choose", json!({"id": id}), Box::new(move |app, got| app.end(move |_| match got {
            Ok(_) if off => (format!("Roster: {name}. It goes in once {of} is on."), Tone::Plain),
            Ok(_) => (format!("Roster: {name}. It counts for what you start from now on."), Tone::Plain),
            Err(e) => (e, Tone::Error),
        })));
    }

    // ---- the card
    fn card(&mut self, ui: &mut Ui, room: Rect, whole: bool) -> f32 {
        let Some(m) = self.mod_of(&self.picked).cloned() else { return room.top() };
        let all = Rect::from_min_size(room.min, vec2(room.width(), if whole { self.card_height + 6.0 } else { room.height().min(self.card_height + 6.0) }));
        ui.painter().rect_filled(all, 0.0, Color32::from_rgba_unmultiplied(4, 28, 40, 226));
        let view = all.shrink(3.0);
        ui.scope_builder(UiBuilder::new().max_rect(view).id_salt("card"), |ui| {
            ui.set_clip_rect(view.intersect(ui.clip_rect()));
            if whole {
                let h = ui.vertical(|ui| self.card_body(ui, &m)).response.rect.height();
                self.card_height = h;
                return;
            }
            let mut area = ScrollArea::vertical().auto_shrink(false).id_salt("card scroll");
            if std::mem::take(&mut self.top_card) { area = area.vertical_scroll_offset(0.0); }
            let out = area.show(ui, |ui| self.card_body(ui, &m));
            if (out.content_size.y - self.card_height).abs() > 0.5 { self.card_height = out.content_size.y; ui.ctx().request_repaint(); }
            self.home.card_more = out.content_size.y - out.state.clamped_offset().y - out.inner_rect.height() > 4.0;
        });
        if !whole && self.home.card_more { fade(ui, Rect::from_min_max(view.min, pos2(view.right() - 12.0, view.bottom()))); }
        let (a, b) = (MINT, Color32::from_rgb(0x56, 0xc6, 0xea));
        let p = ui.painter();
        for (x, c) in [(all.left(), a), (all.right() - 3.0, b)] { p.rect_filled(Rect::from_min_size(pos2(x, all.top()), vec2(3.0, all.height())), 0.0, c); }
        for y in [all.top(), all.bottom() - 3.0] {
            let mut mesh = Mesh::default();
            for (q, c) in [(pos2(all.left(), y), a), (pos2(all.right(), y), b), (pos2(all.right(), y + 3.0), b), (pos2(all.left(), y + 3.0), a)] { mesh.colored_vertex(q, c); }
            mesh.add_triangle(0, 1, 2);
            mesh.add_triangle(0, 2, 3);
            p.add(Shape::mesh(mesh));
        }
        trial::seen(ui, "card", view);
        all.bottom()
    }

    fn card_body(&mut self, ui: &mut Ui, m: &Value) {
        let id = text(m, "id").to_string();
        let side = if ui.available_width() < 480.0 { 16.0 } else { 22.0 };
        if let Some(Some(pic)) = self.pictures.get(&id) {
            let h = (ui.ctx().content_rect().height() * 0.21).clamp(110.0, 200.0);
            let (strip, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
            let whole = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            ui.painter().image(pic.blurred.id(), strip, whole, Color32::WHITE);
            let (s, box_) = (pic.whole.resolution_vec2(), strip.shrink2(vec2(24.0, 10.0)));
            let size = s * (box_.width() / s.x).min(box_.height() / s.y);
            ui.painter().image(pic.whole.id(), Rect::from_center_size(box_.center(), size), whole, Color32::WHITE);
        }
        egui::Frame::NONE.inner_margin(egui::Margin { left: side as i8, right: side as i8, top: 14, bottom: 18 }).show(ui, |ui| {
            let mode = text(m, "mode").to_string();
            let on = mode != "off";
            self.card_head(ui, m, &id, &mode);
            if !text(m, "author").is_empty() { ui.add_space(8.0); words(ui, &format!("By {}", text(m, "author")), ty(Cut::Body, 15.0, dim())); }
            ui.add_space(10.0);
            words(ui, text(m, "description"), ty(Cut::Body, 17.0, SOFT).line(1.4));
            let note = |ui: &mut Ui, t: &str, c: Color32| { ui.add_space(8.0); words(ui, t, NOTE.color(c)); };
            let head = |ui: &mut Ui, t: &str| { ui.add_space(14.0); words(ui, &t.to_uppercase(), SUB); };
            let places = m["places"].as_u64().unwrap_or(0) as usize;
            if mode == "partly" { note(ui, "Only some of its files are in the game. Switch it off, then on again.", WARN); }
            if mode == "foreign" { note(ui, if places > 0 { "The game's program holds something else at its places. It is left alone." } else { "Something else has changed its files since. They are left alone." }, WARN); }
            if let Some(old) = m["older"].as_str() { note(ui, &format!("The game still has version {old} of it. Switch it off, then on again, to get this one."), WARN); }
            // the choice made most often, before the many parts; only for a mod that brings rosters
            if crate::advice::has(m, false) {
                ui.add_space(14.0);
                if button(ui, &self.runs, "game-settings", "RECOMMENDED GAME SETTINGS", Kind::Ghost, false, true).clicked() { self.show_settings(false); }
            }
            if has_parts(m) && m["rosters"].is_object() { ui.add_space(14.0); self.roster_row(ui, m); }
            if has_parts(m) && m["motions"].is_object() { ui.add_space(14.0); self.motions_box(ui, m); }
            if has_parts(m) { self.parts_box(ui, m, on); }
            let body = |ui: &mut Ui, t: &str| { ui.add_space(6.0); words(ui, t.trim_end(), ty(Cut::Body, 15.0, SOFT).line(1.5)); };
            if !text(m, "notes").is_empty() { head(ui, "Notes"); body(ui, text(m, "notes")); }
            let files: Vec<&str> = m["files"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if !files.is_empty() { head(ui, "Files it replaces"); body(ui, &files.join("\n")); }
            if places > 0 { head(ui, "What it changes"); note(ui, &format!("{} in the game's program. After a repair or update of FastballX the manager puts it back by itself.", many(places, "place", "places")), TEXT); }
            if let Some(n) = m["parts"].as_u64().filter(|n| *n > 0) {
                head(ui, "What it changes");
                note(ui, &format!("{} inside the game's files. The old parts are kept in \"originals\", so switching it off brings them back exactly.", many(n as usize, "small part", "small parts")), TEXT);
            }
            if m["added"] == true { note(ui, if places > 0 { "You added this mod from a zip, and it changes the game's program. Switch it on only if you trust the person who made it." } else { "You added this mod from a zip." }, if places > 0 { WARN } else { TEXT }); }
            if !text(m, "changes").trim().is_empty() { head(ui, "What changed"); body(ui, text(m, "changes")); }
            let (share, remove) = (!has_parts(m) && files.is_empty(), !on && m["held"] != true);
            if share || remove {
                ui.add_space(16.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
                    if share && button(ui, &self.runs, "share", "SHARE AS A ZIP", Kind::Ghost, true, self.busy.is_none()).clicked() { self.share(id.clone()); }
                    if remove && button(ui, &self.runs, "remove", "REMOVE THIS MOD", Kind::Ghost, true, self.busy.is_none()).clicked() { self.remove(id.clone(), text(m, "name")); }
                });
            }
        });
    }

    fn card_head(&mut self, ui: &mut Ui, m: &Value, id: &str, mode: &str) {
        let on = mode != "off";
        let size = (ui.ctx().content_rect().width() * 0.025).clamp(26.0, 42.0);
        let flag_text = ty(Cut::Bold, 14.0, if mode == "on" { INK } else { TEXT }).spaced(0.08);
        let flag_wide = lay(ui, flag(m), flag_text, f32::INFINITY, None).size().x + 27.0;
        let full = ui.available_width();
        let label = if on { "SWITCH OFF" } else { "SWITCH ON" };
        let go = 160.0f32;
        let beside = full - flag_wide - go - 24.0;
        let version = ty(Cut::Bold, 14.0, dim());
        let version_wide = lay(ui, text(m, "version"), version, f32::INFINITY, None).size().x + 18.0;
        let below = beside < 170.0;
        let name_wide = if below { full } else { beside };
        let name = lay(ui, &text(m, "name").to_uppercase(), ty(Cut::Head, size, TEXT).italic().line(1.0), name_wide - version_wide - 12.0, None);
        let h = name.size().y.max(44.0);
        let (rect, _) = ui.allocate_exact_size(vec2(full, if below { h + 52.0 } else { h }), Sense::hover());
        let mid = rect.top() + h / 2.0;
        let last = name.rows.last().map_or(0.0, |r| r.rect().right());
        let last_mid = mid + name.size().y / 2.0 - size / 2.0;
        paint(ui.painter(), pos2(rect.left(), mid - name.size().y / 2.0 + size * 0.055), name);
        let pin = Rect::from_min_size(pos2(rect.left() + last + 14.0, last_mid - 10.5), vec2(version_wide, 21.0));
        ui.painter().rect_stroke(pin, 10.5, Stroke::new(1.5, white(0.28)), StrokeKind::Inside);
        middle(ui, pin, text(m, "version"), version);
        let mid = if below { rect.bottom() - 22.0 } else { mid };
        let left = if below { rect.left() } else { rect.right() - go - 10.0 - flag_wide };
        let badge = Rect::from_min_size(pos2(left, mid - 13.0), vec2(flag_wide, 26.0));
        let (fill, edge) = if mode == "on" { (MINT, MINT) } else { (Color32::from_black_alpha(153), white(0.7)) };
        ui.painter().rect(badge, 13.0, fill, Stroke::new(2.0, edge), StrokeKind::Inside);
        middle(ui, badge, flag(m), flag_text);
        let mut inner = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(pos2(badge.right() + 10.0, mid - 22.0), vec2(go, 44.0))));
        if wide_button(&mut inner, &self.runs, "go", label, if on { Kind::Ghost } else { Kind::Mint }, go, self.busy.is_none()).clicked() { self.toggle(id); }
    }

    fn parts_box(&mut self, ui: &mut Ui, m: &Value, on: bool) {
        let id = text(m, "id").to_string();
        // a quick answer does not make the switches blink
        let free = self.busy.is_none_or(|t| t.elapsed().as_millis() < 300);
        for (t, c) in [("We test with everything on.", TEXT), (text(m, "parts_problem"), WARN), (if on { "" } else { "The mod is off. What you set here counts once it is on." }, TEXT)] {
            if !t.is_empty() { ui.add_space(8.0); words(ui, t, NOTE.color(c)); }
        }
        let mut act = None;
        for g in m["groups"].as_array().into_iter().flatten() {
            let mine: Vec<&Value> = parts(m).iter().filter(|p| p["group"] == g["id"]).collect();
            if mine.is_empty() { continue }
            let ready: Vec<&&Value> = mine.iter().filter(|p| yes(p, "ready")).collect();
            let lit = ready.iter().filter(|p| yes(p, "on")).count();
            let look = if lit == 0 { Look::Off } else if lit == ready.len() { Look::On } else { Look::Mixed };
            let count = if ready.is_empty() { "COMING LATER".into() } else { match look { Look::On => "ALL ON".into(), Look::Off => "ALL OFF".into(), Look::Mixed => format!("{lit} OF {} ON", ready.len()) } };
            ui.add_space(16.0);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 43.0), Sense::hover());
            let mid = rect.top() + 17.0;
            let end = beside(ui, rect.left(), mid, &text(g, "name").to_uppercase(), SUB, rect.width() - 190.0);
            beside(ui, end + 12.0, mid, &count, ty(Cut::Bold, 13.0, MINT).spaced(0.06), 120.0);
            ui.painter().hline(rect.x_range(), rect.bottom() - 1.0, Stroke::new(2.0, MINT));
            let key = format!("group:{}", text(g, "id"));
            if !ready.is_empty() && self.part_switch(ui, &key, pos2(rect.right() - 74.0, mid - 16.0), look, free, on) {
                let to = look != Look::On;
                let ids = ready.iter().filter(|p| yes(p, "on") != to).map(|p| text(p, "id").to_string()).collect();
                act = Some((text(g, "name").to_string(), ids, to, true));
            }
            for p in mine { if let Some(a) = self.part_row(ui, m, p, free, on) { act = Some(a); } }
        }
        if let Some((name, ids, to, group)) = act { self.set_parts(&id, &name, ids, to, group); }
    }

    fn part_switch(&self, ui: &mut Ui, key: &str, at: egui::Pos2, look: Look, free: bool, on: bool) -> bool {
        faint(ui, |ui| {
            if !on && look != Look::Off { ui.set_opacity(0.55); }
            switch(ui, key, Rect::from_min_size(at, vec2(74.0, 32.0)), look, free, false).clicked()
        })
    }

    fn part_row(&self, ui: &mut Ui, m: &Value, p: &Value, free: bool, on: bool) -> Option<(String, Vec<String>, bool, bool)> {
        let (ready, lit) = (yes(p, "ready"), yes(p, "on"));
        let idle = !on || !ready || !lit;
        let (name, about) = if idle { (white(0.52), white(0.52)) } else { (TEXT, white(0.76)) };
        let needs: Vec<String> = p["needs"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|n| parts(m).iter().find(|q| text(q, "id") == n).map_or(n, |q| text(q, "name")).to_string()).collect();
        let wide = ui.available_width() - 14.0 - 90.0;
        let mut lines = vec![lay(ui, text(p, "name"), ty(Cut::Bold, 15.0, name).line(1.25), wide, None), lay(ui, text(p, "about"), ABOUT.color(about), wide, None)];
        if !needs.is_empty() { lines.push(lay(ui, &format!("Needs {}.", listed(&needs)), ABOUT.color(about), wide, None)); }
        if ready && !text(p, "problem").is_empty() { lines.push(lay(ui, &format!("Did not start: {}", text(p, "problem")), ABOUT.color(WARN), wide, None)); }
        else if ready && !text(p, "remark").is_empty() { lines.push(lay(ui, text(p, "remark"), ABOUT, wide, None)); }
        let h = lines.iter().map(|g| g.size().y).sum::<f32>() + 17.0;
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), h), Sense::hover());
        let mut y = rect.top() + 8.0;
        for g in lines { let dy = g.size().y; paint(ui.painter(), pos2(rect.left() + 14.0, y), g); y += dy; }
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, white(0.09)));
        if !ready {
            let g = lay(ui, "Coming later", ty(Cut::Body, 13.0, white(0.6)), f32::INFINITY, None);
            paint(ui.painter(), pos2(rect.right() - g.size().x, rect.center().y - g.size().y / 2.0), g);
            return None;
        }
        self.part_switch(ui, &format!("part:{}", text(p, "id")), pos2(rect.right() - 74.0, rect.center().y - 16.0), if lit { Look::On } else { Look::Off }, free, on)
            .then(|| (text(p, "name").into(), vec![text(p, "id").into()], !lit, false))
    }

    fn roster_row(&mut self, ui: &mut Ui, m: &Value) {
        let c = &m["rosters"];
        let mut act = None;
        egui::Frame::NONE.fill(Color32::from_rgba_unmultiplied(10, 34, 40, 200)).stroke(Stroke::new(1.0, teal_line())).inner_margin(egui::Margin { left: 14, right: 14, top: 12, bottom: 14 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            words(ui, "ROSTER", SUB);
            ui.add_space(4.0);
            words(ui, "Counts for franchises, careers and exhibitions you start from now on. Running saves keep their players.", ABOUT.color(white(0.76)));
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(8.0, 8.0);
                for o in c["options"].as_array().into_iter().flatten() {
                    if pill(ui, &self.runs, &format!("roster:{}", text(o, "id")), text(o, "name"), true, o["id"] == c["picked"]).clicked() { act = Some((text(o, "id").to_string(), text(o, "name").to_string())); }
                }
            });
            if c["options"].as_array().is_some_and(|all| all.iter().any(|o| o["id"] == "real")) {
                ui.add_space(8.0);
                words(ui, "Real Rosters 2027: updated teams, contracts, lineups and ratings, including about 300 re-rated prospects.", ABOUT.color(white(0.76)));
            }
        });
        if let Some((id, name)) = act { self.pick_roster(m, id, name); }
    }
}

enum Act { Pick(String), Toggle(String) }
