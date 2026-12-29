//! What ROSTERS and MUSIC+ share: the clubs and players of a roster, their rows, and the three columns.
use eframe::egui::{self, Color32, Rect, Response, ScrollArea, Sense, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use serde_json::{Value, json};

use crate::look::*;
use crate::{text, trial};

#[derive(Clone, Default, PartialEq)]
pub struct Player { pub row: u64, pub number: u64, pub last: String, pub first: String, pub shown: String, pub jersey: u64, pub pos: String, pub bats: String, pub throws: String, pub overall: u64,
    pub club: Option<u64>, pub slot: u64, pub changed: bool, low: String }
impl Player {
    pub fn name(&self) -> String { format!("{} {}", self.first, self.shown) }
    pub fn man(&self) -> Value { json!({"number": self.number, "last": self.last}) }
    pub fn same(&self, o: &Player) -> bool { self.number == o.number && self.last == o.last }
    pub fn renamed(&mut self) { self.low = self.name().to_lowercase(); }
}
#[derive(Clone)]
pub struct Club { pub t: u64, pub level: String, pub full: String, pub short: String }
pub struct League { pub clubs: Vec<Club>, pub players: Vec<Player>, pub raw: Value }
impl League {
    pub fn read(mut raw: Value) -> League {
        let list = |v: &mut Value, key: &str| match v[key].take() { Value::Array(a) => a, _ => vec![] };
        let clubs = list(&mut raw, "clubs").iter().map(|c| Club { t: c["t"].as_u64().unwrap_or(0), level: text(c, "level").into(), full: text(c, "full").into(), short: text(c, "short").into() }).collect();
        let players = list(&mut raw, "players").iter().map(|p| {
            let (n, s) = (|k: &str| p[k].as_u64().unwrap_or(0), |k: &str| text(p, k).to_string());
            let mut one = Player { row: n("row"), number: n("number"), last: s("last"), first: s("first"), shown: s("shown"), jersey: n("jersey"), pos: s("pos"), bats: s("bats"), throws: s("throws"),
                overall: n("overall"), club: p["club"].as_u64(), slot: n("slot"), changed: p["changed"] == true, low: String::new() };
            one.renamed();
            one
        }).collect();
        League { clubs, players, raw }
    }
    pub fn club(&self, t: Option<u64>) -> Option<&Club> { self.clubs.iter().find(|c| Some(c.t) == t) }
    pub fn found<'a>(&'a self, words: &str) -> (Vec<&'a Club>, Vec<&'a Player>) {
        (self.clubs.iter().filter(|c| c.full.to_lowercase().contains(words)).collect(), self.players.iter().filter(|p| p.low.contains(words)).take(60).collect())
    }
    pub fn team(&self, t: u64) -> Vec<&Player> {
        let mut men: Vec<&Player> = self.players.iter().filter(|p| p.club == Some(t)).collect();
        men.sort_by_key(|p| p.slot);
        men
    }
}

pub const HEAD: Type = ty(Cut::Bold, 17.0, MINT).italic().spaced(0.08);
const NAME: Type = ty(Cut::Body, 15.0, TEXT);
const META: Type = ty(Cut::Body, 13.0, Color32::from_rgba_premultiplied(168, 168, 168, 168));

/// One line of a list, 34 high, that can be pressed. None while it is out of sight.
fn row(ui: &mut Ui, key: &str, lit: bool, wide: f32) -> Option<(Rect, Response)> {
    let (_, rect) = ui.allocate_space(vec2(wide, 34.0));
    if !ui.is_rect_visible(rect) { return None }
    let r = ui.interact(rect, ui.scope_id().with(key), Sense::click());
    let edge = if r.hovered() || r.has_focus() { MINT } else { line() };
    ui.painter().rect(rect, 0.0, Color32::from_rgba_unmultiplied(16, 20, 22, 219), Stroke::new(1.0, edge), StrokeKind::Inside);
    if lit { ui.painter().rect_filled(Rect::from_min_size(rect.min, vec2(4.0, 34.0)), 0.0, MINT); }
    trial::seen(ui, key, rect);
    Some((rect, r))
}
/// A name with something small at its right end.
pub fn plain_row(ui: &mut Ui, key: &str, lit: bool, name: &str, end: &str, tagged: bool, wide: f32) -> bool {
    let Some((rect, r)) = row(ui, key, lit, wide) else { return false };
    let y = rect.center().y;
    let mut right = rect.right() - 10.0;
    if tagged && !end.is_empty() { let w = lay(ui, end, ty(Cut::Bold, 12.0, dim()).spaced(0.07), f32::INFINITY, None).size().x + 15.0; tag(ui, pos2(right - w, y - 10.0), end, dim(), white(0.24), Color32::TRANSPARENT); right -= w + 8.0; }
    else if !end.is_empty() { let w = lay(ui, end, META, f32::INFINITY, None).size().x; beside(ui, right - w, y, end, META, f32::INFINITY); right -= w + 8.0; }
    let room = right - rect.left() - 12.0;
    beside(ui, rect.left() + 12.0, y, name, NAME, room);
    let hit = r.clicked();
    if r.hovered() && lay(ui, name, NAME, f32::INFINITY, None).size().x > room { r.on_hover_text(name); }
    hit
}
pub fn player_row(ui: &mut Ui, key: &str, lit: bool, p: &Player, role: &str, end: &str, mark: &str) -> bool {
    let wide = ui.available_width();
    let Some((rect, r)) = row(ui, key, lit, wide) else { return false };
    let y = rect.center().y;
    beside(ui, rect.left() + 12.0, y, if role.is_empty() { &p.pos } else { role }, NAME.color(MINT), 38.0);
    beside(ui, rect.left() + 52.0, y, &format!("#{}", p.jersey), NAME.color(MINT), 38.0);
    let mut right = rect.right() - 10.0;
    if !mark.is_empty() { let w = lay(ui, mark, ty(Cut::Bold, 12.0, dim()).spaced(0.07), f32::INFINITY, None).size().x + 15.0; tag(ui, pos2(right - w, y - 10.0), mark, dim(), white(0.24), Color32::TRANSPARENT); right -= w + 8.0; }
    if !end.is_empty() { let w = lay(ui, end, META, f32::INFINITY, None).size().x; beside(ui, right - w, y, end, META, f32::INFINITY); right -= w + 8.0; }
    beside(ui, rect.left() + 94.0, y, &p.name(), NAME, right - rect.left() - 94.0);
    r.clicked()
}

/// The title of a column; `count` in mint beside it.
pub fn title(ui: &mut Ui, name: &str, count: &str) {
    let g = lay(ui, &name.to_uppercase(), ty(Cut::Head, 30.0, TEXT).italic().line(1.0), ui.available_width() - 90.0, None);
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 14.0), Sense::hover());
    let last = g.rows.last().map_or(0.0, |r| r.rect().right());
    let y = rect.top() + g.size().y - 15.0;
    paint(ui.painter(), rect.min + vec2(0.0, 1.0), g);
    beside(ui, rect.left() + last + 14.0, y, count, ty(Cut::Bold, 14.0, MINT).spaced(0.06), rect.width() - last - 14.0);
    ui.painter().hline(rect.left() - 16.0..=rect.right() + 16.0, rect.bottom() - 3.0, Stroke::new(1.0, white(0.08)));
    ui.add_space(6.0);
}
pub fn hint(ui: &mut Ui, t: &str, color: Color32) { words(ui, t, ty(Cut::Body, 14.0, color).line(1.35)); ui.add_space(6.0); }

/// Where the three columns lie: side by side, or one under the other in a narrow window.
pub fn columns(room: Rect, mut paint: impl FnMut(&mut Ui, usize, Rect), ui: &mut Ui) {
    let mut inner = ui.new_child(UiBuilder::new().max_rect(room));
    if room.width() >= 980.0 {
        let w = (room.width() - 32.0) / 3.1;
        let (a, b) = (room.left() + w * 1.0, room.left() + w * 1.0 + 16.0 + w * 1.1);
        for (n, (l, r)) in [(room.left(), a), (a + 16.0, b), (b + 16.0, room.right())].into_iter().enumerate() { paint(&mut inner, n, Rect::from_min_max(pos2(l, room.top()), pos2(r, room.bottom()))); }
        return;
    }
    ScrollArea::vertical().auto_shrink(false).id_salt("columns").show(&mut inner, |ui| for n in 0..3 {
        let (_, rect) = ui.allocate_space(vec2(ui.available_width() - 6.0, room.height().max(420.0)));
        paint(ui, n, rect);
        ui.add_space(14.0);
    });
}
/// One column: a panel that scrolls, over a foot that stays in sight. `foot_height` is kept from one frame to the next.
pub fn column<T>(ui: &mut Ui, runs: &Runs, key: &str, rect: Rect, foot_height: &mut f32, with: &mut T, body: impl FnOnce(&mut Ui, &mut T), foot: Option<impl FnOnce(&mut Ui, &mut T)>) {
    runs.panel(ui.painter(), rect);
    let low = if foot.is_some() { *foot_height } else { 1.0 };
    let view = Rect::from_min_max(rect.min + vec2(1.0, 1.0), pos2(rect.right() - 1.0, rect.bottom() - low));
    let mut inner = ui.new_child(UiBuilder::new().max_rect(view).id_salt(key));
    inner.set_clip_rect(view.intersect(ui.clip_rect()));
    ScrollArea::vertical().auto_shrink(false).id_salt(key).show(&mut inner, |ui| {
        egui::Frame::NONE.inner_margin(egui::Margin { left: 16, right: 16, top: 12, bottom: 12 }).show(ui, |ui| { ui.set_width(ui.available_width()); body(ui, with); });
    });
    trial::seen(ui, &format!("column:{key}"), view);
    let Some(foot) = foot else { return };
    let place = Rect::from_min_max(pos2(rect.left(), rect.bottom() - low), rect.max);
    ui.painter().rect_filled(place.shrink2(vec2(1.0, 0.0)), 0.0, Color32::from_rgb(4, 20, 22));
    ui.painter().hline(place.x_range(), place.top(), Stroke::new(1.0, white(0.12)));
    let mut inner = ui.new_child(UiBuilder::new().max_rect(Rect::from_min_size(place.min + vec2(16.0, 9.0), vec2(place.width() - 32.0, 600.0))).id_salt((key, "foot")));
    inner.set_clip_rect(place.intersect(ui.clip_rect()));
    foot(&mut inner, with);
    let need = inner.min_rect().height() + 22.0;
    if (need - *foot_height).abs() > 0.5 { *foot_height = need; ui.ctx().request_repaint(); }
}

/// A list to choose one from; gives the choice.
pub fn select(ui: &mut Ui, key: &str, options: &[(String, String)], now: &str, wide: f32, edge: Option<Color32>, enabled: bool) -> Option<String> {
    let mut picked = None;
    let shown = options.iter().find(|o| o.0 == now).map_or("", |o| o.1.as_str());
    let font = ty(Cut::Body, 15.0, TEXT).format().font_id;
    ui.scope(|ui| {
        let v = &mut ui.style_mut().visuals.widgets;
        for w in [&mut v.inactive, &mut v.hovered, &mut v.active, &mut v.open] {
            w.weak_bg_fill = Color32::from_rgb(3, 16, 20);
            w.bg_stroke = Stroke::new(1.0, edge.unwrap_or(white(0.16)));
            w.corner_radius = 0.0.into();
            w.expansion = 0.0;
        }
        v.hovered.bg_stroke.color = MINT;
        ui.spacing_mut().interact_size.y = 40.0;
        ui.spacing_mut().button_padding = vec2(10.0, 0.0);
        let r = ui.add_enabled_ui(enabled, |ui| egui::ComboBox::from_id_salt(key).width(wide).height(360.0).truncate().selected_text(egui::RichText::new(shown).font(font.clone())).show_ui(ui, |ui| {
            ui.spacing_mut().interact_size.y = 28.0;
            for (id, name) in options {
                let r = ui.selectable_label(id == now, egui::RichText::new(name).font(font.clone()));
                trial::seen(ui, &format!("{key}={id}"), r.rect);
                if r.clicked() && id != now { picked = Some(id.clone()); }
            }
        })).inner;
        trial::seen(ui, key, r.response.rect);
    });
    picked
}
