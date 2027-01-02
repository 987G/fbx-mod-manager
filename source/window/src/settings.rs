//! SETTINGS, the sheets that open over a page, and adding, sharing and removing mods.
use std::collections::{BTreeMap, VecDeque};
use std::path::PathBuf;

use eframe::egui::{self, Color32, Id, Key, Rect, ScrollArea, Sense, Shape, Stroke, StrokeKind, Ui, UiBuilder, pos2, vec2};
use ps5_mods::{Res, port};
use serde_json::{Value, json};

use crate::look::*;
use crate::{App, Page, Tone, listed, many, text, trial};

/// What was just said under a box: 1 went well, 2 did not.
#[derive(Default, Clone)]
pub struct Said(pub String, pub u8);
impl Said {
    pub fn ok(t: impl Into<String>) -> Said { Said(t.into(), 1) }
    pub fn bad(t: impl Into<String>) -> Said { Said(t.into(), 2) }
    pub fn plain(t: impl Into<String>) -> Said { Said(t.into(), 0) }
    pub fn color(&self) -> Color32 { [TEXT, MINT, WARN][self.1 as usize] }
}

#[derive(Default)]
pub struct Settings {
    folder: String, folder_said: Said, focus_choose: bool,
    picture: Value, picture_said: Said,
    fixes: Value, fixes_said: Said,
    saves: Value, saves_problem: String, saves_said: Said,
    careers: Option<Res<Value>>, amounts: BTreeMap<String, String>, career_said: (String, Said),
    help_said: Said,
}

pub enum Sheet {
    Notice(String, Vec<String>),
    Restore { backups: Vec<Value>, chosen: usize },
    Report { files: Option<Res<Vec<Value>>>, shown: String, lines: Vec<String>, said: Said, busy: bool },
    Sets { all: Value, name: String, sure: bool, said: Said },
    Roster { paths: Vec<String>, name: String, left: bool, busy: bool, said: Said },
}

pub fn thousands(n: u64) -> String {
    let s = n.to_string();
    s.char_indices().flat_map(|(i, c)| ((i > 0 && (s.len() - i) % 3 == 0).then_some(',')).into_iter().chain([c])).collect()
}
/// 17 MB, 240 KB; never 0 for something.
fn size(bytes: u64) -> String {
    if bytes >= 1_000_000 { format!("{} MB", thousands((bytes + 500_000) / 1_000_000)) } else if bytes > 0 { format!("{} KB", ((bytes + 500) / 1000).max(1)) } else { "empty".into() }
}
/// "2026-12-23-0438" -> "23 December 2026, 04:38"
fn date(stamp: &str) -> String {
    const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let p: Vec<&str> = stamp.split('-').collect();
    let read = || Some(format!("{} {} {}, {}:{}", p.get(2)?.parse::<u32>().ok()?, MONTHS.get(p.get(1)?.parse::<usize>().ok()?.checked_sub(1)?)?, p[0], p.get(3)?.get(..2)?, p[3].get(2..4)?));
    read().unwrap_or_else(|| stamp.into())
}
/// A moment in seconds since 1970, on this PC's clock.
fn moment(seconds: u64) -> String {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let t = seconds * 10_000_000 + 116_444_736_000_000_000;
    let file = FILETIME { dwLowDateTime: t as u32, dwHighDateTime: (t >> 32) as u32 };
    // SAFETY: plain structs of numbers, for which zeros are valid; they live until the calls return
    let s = unsafe { let (mut a, mut b): (SYSTEMTIME, SYSTEMTIME) = std::mem::zeroed(); FileTimeToSystemTime(&file, &mut a); SystemTimeToTzSpecificLocalTime(std::ptr::null(), &a, &mut b); b };
    date(&format!("{}-{:02}-{}-{:02}{:02}", s.wYear, s.wMonth, s.wDay, s.wHour, s.wMinute))
}
fn by_hand(b: &Value) -> bool { text(b, "why").starts_with("by hand") }
/// Without the number that only keeps folder names apart.
fn why(b: &Value) -> &str {
    let w = text(b, "why");
    w.strip_suffix(')').and_then(|s| s.rsplit_once(" (")).filter(|(_, n)| !n.is_empty() && n.bytes().all(|c| c.is_ascii_digit())).map_or(w, |(s, _)| s)
}
/// The number of tokens that was typed ("1,000" and "1000"), or None for anything that is no whole number from 1 on.
fn amount(typed: &str) -> Option<u64> {
    let t = typed.trim();
    let groups: Vec<&str> = t.split(',').collect();
    let good = groups.iter().all(|g| !g.is_empty() && g.bytes().all(|c| c.is_ascii_digit())) && (groups.len() == 1 || groups[0].len() <= 3 && groups[1..].iter().all(|g| g.len() == 3));
    good.then(|| groups.concat().parse().ok()).flatten().filter(|n| *n > 0)
}
pub fn encoded(name: &str) -> String { name.bytes().map(|b| if b.is_ascii_alphanumeric() || b".-_".contains(&b) { (b as char).to_string() } else { format!("%{b:02X}") }).collect() }

/// Windows' own window for choosing zips, more than one if wanted.
pub fn choose_files(filter: &str, title: &str) -> Vec<PathBuf> {
    use windows_sys::Win32::UI::Controls::Dialogs::{GetOpenFileNameW, OFN_ALLOWMULTISELECT, OFN_EXPLORER, OFN_FILEMUSTEXIST, OFN_NOCHANGEDIR, OPENFILENAMEW};
    use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<u16>>();
    let (filter, title, mut names) = (wide(filter), wide(title), vec![0u16; 1 << 16]);
    // SAFETY: a struct of plain numbers and pointers, for which all zeros is valid; the texts live until the call returns
    let ok = unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = GetForegroundWindow();
        (o.lpstrFilter, o.lpstrTitle, o.lpstrFile, o.nMaxFile) = (filter.as_ptr(), title.as_ptr(), names.as_mut_ptr(), names.len() as u32);
        o.Flags = OFN_ALLOWMULTISELECT | OFN_EXPLORER | OFN_FILEMUSTEXIST | OFN_NOCHANGEDIR;
        GetOpenFileNameW(&mut o) != 0
    };
    if !ok { return vec![] }
    let parts: Vec<PathBuf> = names.split(|c| *c == 0).take_while(|p| !p.is_empty()).map(|p| { use std::os::windows::ffi::OsStringExt; std::ffi::OsString::from_wide(p).into() }).collect();
    match parts.as_slice() { [one] => vec![one.clone()], [folder, files @ ..] => files.iter().map(|f| folder.join(f)).collect(), [] => vec![] }
}

pub const HINT: Type = ty(Cut::Body, 13.0, Color32::from_rgba_premultiplied(168, 168, 168, 168)).line(1.35);
pub const PANEL_NOTE: Type = ty(Cut::Body, 15.0, SOFT).line(1.4);

pub fn said(ui: &mut Ui, s: &Said) { if !s.0.is_empty() { ui.add_space(10.0); words(ui, &s.0, ty(Cut::Body, 16.0, s.color()).line(1.3)); } }

/// A field to type in, 40 high.
pub fn field(ui: &mut Ui, key: &str, value: &mut String, wide: f32, longest: usize, hint: &str, edge: Option<Color32>, enabled: bool) -> egui::Response {
    let (_, rect) = ui.allocate_space(vec2(wide, 40.0));
    let id = Id::unique(("field", key));
    let on = ui.memory(|m| m.has_focus(id));
    ui.painter().rect(rect, 0.0, Color32::from_black_alpha(115), if on { Stroke::new(2.0, MINT) } else { Stroke::new(1.0, edge.unwrap_or(white(0.16))) }, StrokeKind::Inside);
    let mut inner = ui.new_child(UiBuilder::new().max_rect(rect.shrink2(vec2(12.0, 0.0)).translate(vec2(0.0, 2.0))).layout(egui::Layout::left_to_right(egui::Align::Center)));
    if !enabled { inner.set_opacity(0.5); }
    let r = inner.add_enabled(enabled, egui::TextEdit::singleline(value).id(id).font(ty(Cut::Body, 16.0, TEXT).format().font_id).frame(egui::Frame::NONE).margin(egui::Margin::ZERO).char_limit(longest)
        .hint_text(egui::RichText::new(hint).color(white(0.4))).desired_width(f32::INFINITY));
    trial::seen(ui, key, rect);
    r
}
pub fn label(ui: &mut Ui, t: &str) { words(ui, &t.to_uppercase(), ty(Cut::Body, 13.0, dim()).spaced(0.08)); ui.add_space(4.0); }

pub fn check(ui: &mut Ui, key: &str, on: bool, t: &str, enabled: bool) -> bool {
    let g = lay(ui, t, ty(Cut::Body, 15.0, TEXT).line(1.3), ui.available_width() - 40.0, None);
    let (_, rect) = ui.allocate_space(vec2(34.0 + g.size().x, g.size().y.max(32.0)));
    let r = ui.interact(rect, ui.scope_id().with(key), if enabled { Sense::click() } else { Sense::hover() });
    faint(ui, |ui| {
        if !enabled { ui.set_opacity(0.5); }
        let b = Rect::from_center_size(pos2(rect.left() + 11.0, rect.center().y), vec2(22.0, 22.0));
        ui.painter().rect(b, 3.0, if on { MINT } else { Color32::from_black_alpha(115) }, Stroke::new(1.5, if on { MINT } else { white(0.55) }), StrokeKind::Inside);
        if on { ui.painter().add(Shape::line(vec![b.min + vec2(5.0, 11.5), b.min + vec2(9.5, 16.0), b.min + vec2(17.0, 6.5)], Stroke::new(2.5, INK))); }
        paint(ui.painter(), pos2(rect.left() + 34.0, rect.center().y - g.size().y / 2.0), g);
        if r.has_focus() { ui.painter().rect_stroke(b.expand(2.0), 4.0, Stroke::new(3.0, TEXT), StrokeKind::Outside); }
    });
    trial::seen(ui, key, rect);
    r.clicked()
}

impl App {
    /// Runs a change of the SETTINGS page; `then` gets its answer with the window free again.
    pub fn change(&mut self, what: &str, body: Value, then: impl FnOnce(&mut App, Res<Value>) + Send + 'static) {
        if self.busy.is_some() { return }
        self.busy = Some(std::time::Instant::now());
        self.back.call(what, body, Box::new(move |app, got| { app.busy = None; then(app, got); }));
    }
    pub fn open_settings(&mut self) {
        self.page = Page::Settings;
        (self.set.saves_said, self.set.help_said) = Default::default();
        self.read_picture(false);
        self.read_fixes(false);
        self.read_folder(false);
        self.read_careers();
        self.read_saves();
    }
    pub fn read_folder(&mut self, first: bool) {
        self.back.call("fastballx/where", json!({}), Box::new(move |app, got| if let Ok(at) = got {
            app.set.folder = text(&at, "folder").into();
            if first && at["found"] == false { app.open_settings(); app.set.focus_choose = true; }
        }));
    }
    fn read_picture(&mut self, keep: bool) {
        self.back.call("picture", json!({}), Box::new(move |app, got| match got {
            Ok(p) => {
                if !keep {
                    app.set.picture_said = Said::plain(match p["resolution"].as_str() { None => "Choose the folder of FastballX above first.".into(), Some(r) if SIZES.iter().any(|s| s.0 == r) => String::new(),
                        Some(r) => format!("FastballX's file says \"{r}\", which is none of these. Pick one.") });
                }
                app.set.picture = p;
            }
            Err(e) => app.set.picture_said = Said::bad(e),
        }));
    }
    fn read_fixes(&mut self, keep: bool) {
        self.back.call("fixes", json!({}), Box::new(move |app, got| match got {
            Ok(f) => { if !keep { app.set.fixes_said = Said::plain(text(&f, "note")); } app.set.fixes = f; }
            Err(e) => app.set.fixes_said = Said::bad(e),
        }));
    }
    fn read_saves(&mut self) {
        self.back.call("saves", json!({}), Box::new(|app, got| match got { Ok(s) => { app.set.saves = s; app.set.saves_problem.clear(); } Err(e) => app.set.saves_problem = e }));
    }
    fn read_careers(&mut self) { self.back.call("careers", json!({}), Box::new(|app, got| app.set.careers = Some(got))); }

    fn set_folder(&mut self, what: &str, body: Value) {
        self.set.folder_said = Said::default();
        self.change(what, body, |app, got| match got {
            Err(e) => app.set.folder_said = Said::bad(e),
            Ok(v) => {
                if v["chosen"] != false { app.set.folder_said = Said::ok("FastballX is found."); }
                app.read_folder(false);
                app.read_picture(false);
                app.read_saves();
                app.read_careers();
                app.look();
            }
        });
    }
    fn change_picture(&mut self, what: &str, body: Value, done: String) {
        self.change(what, body, move |app, got| { app.set.picture_said = got.map_or_else(Said::bad, |_| Said::ok(done)); app.read_picture(true); });
    }
    fn change_saves(&mut self, what: &str, body: Value, doing: &str, done: impl FnOnce(&Value) -> String + Send + 'static) {
        if self.busy.is_some() { return }
        self.set.saves_said = Said::plain(doing);
        self.change(what, body, move |app, got| { app.set.saves_said = got.map_or_else(Said::bad, |v| Said::ok(done(&v))); app.read_saves(); app.read_careers(); });
    }

    pub fn settings_page(&mut self, ui: &mut Ui, room: Rect) {
        let mut inner = ui.new_child(UiBuilder::new().max_rect(room));
        let free = self.busy.is_none();
        ScrollArea::vertical().auto_shrink(false).id_salt("settings").show(&mut inner, |ui| {
            let wide = (ui.available_width() - 16.0).min(1000.0);
            ui.set_max_width(wide);
            ui.add_space(14.0);
            words(ui, "SETTINGS", ty(Cut::Head, (ui.ctx().content_rect().width() * 0.044).clamp(40.0, 60.0), TEXT).italic().line(1.0));
            ui.add_space(12.0);
            let note = |ui: &mut Ui, t: &str| { words(ui, t, PANEL_NOTE); ui.add_space(8.0); };

            self.set_box(ui, "FASTBALLX", |app, ui| {
                note(ui, "The manager works with FastballX, which runs the PS5 version of the game on your PC. Choose the folder that FastballX.exe is in. The game's own folder is the one you chose in FastballX.");
                label(ui, "Folder of FastballX");
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(10.0, 8.0);
                    let w = (ui.available_width() - 280.0).max(240.0);
                    let r = field(ui, "fbx-folder", &mut app.set.folder, w, 1000, "", None, true);
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    let choose = button(ui, &app.runs, "fbx-choose", "CHOOSE FOLDER", Kind::Mint, false, free);
                    if std::mem::take(&mut app.set.focus_choose) { choose.request_focus(); }
                    if choose.clicked() { app.set_folder("fastballx/choose", json!({})); }
                    if button(ui, &app.runs, "fbx-save", "SAVE", Kind::Ghost, false, free).clicked() || enter { let folder = app.set.folder.clone(); app.set_folder("fastballx/set", json!({"folder": folder})); }
                });
                said(ui, &app.set.folder_said);
            });

            self.set_box(ui, "PICTURE", |app, ui| {
                words(ui, "RESOLUTION", ty(Cut::Body, 15.0, TEXT).spaced(0.06));
                ui.add_space(8.0);
                let now = app.set.picture["resolution"].as_str().map(String::from);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(6.0, 6.0);
                    if now.is_none() || !free { ui.set_opacity(0.5); }
                    for (size, name) in SIZES {
                        if pill(ui, &app.runs, &format!("size:{size}"), name, true, now.as_deref() == Some(size)).clicked() && now.is_some() {
                            app.change_picture("picture/resolution", json!({"size": size}), format!("The game is drawn in {name} from the next PLAY."));
                        }
                    }
                });
                ui.add_space(10.0);
                note(ui, "4K looks best. 1440p or 1080p runs smoother, which helps with hitting. It counts from the next PLAY, and FastballX uses the same setting.");
                let on = app.set.picture["vsync"] == true;
                if check(ui, "vsync", on, "V-Sync", free) { app.change_picture("picture/vsync", json!({"on": !on}), format!("V-Sync is {} from the next PLAY.", if on { "off" } else { "on" })); }
                ui.add_space(4.0);
                note(ui, "Stops the picture from tearing, but shows it a little later, which you notice when hitting. Then set FastballX's frame rate limit to \"display\" (F1 in the game).");
                words(ui, "ALL OFF leaves both as they are: they are settings of FastballX and change nothing in the game.", PANEL_NOTE);
                said(ui, &app.set.picture_said);
            });

            self.set_box(ui, "GAME FIXES", |app, ui| {
                let on = app.set.fixes["on"] == true;
                if check(ui, "fixes", on, "Fix these bugs in the game", free && app.set.fixes.is_object()) {
                    app.change("fixes/set", json!({"on": !on}), move |app, got| { app.set.fixes_said = got.map_or_else(Said::bad, |_| Said::ok(if on { "The fixes are off." } else { "The fixes are on." })); app.read_fixes(true); app.look(); });
                }
                ui.add_space(4.0);
                for t in app.set.fixes["fixes"].as_array().into_iter().flatten().filter_map(Value::as_str) {
                    let g = lay(ui, t, PANEL_NOTE, ui.available_width() - 20.0, None);
                    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), g.size().y + 4.0), Sense::hover());
                    ui.painter().circle_filled(rect.min + vec2(8.0, 12.5), 2.5, SOFT);
                    paint(ui.painter(), rect.min + vec2(20.0, 2.0), g);
                }
                ui.add_space(6.0);
                words(ui, "ALL OFF switches this off too, because it brings back the original game. ALL ON or a set of mods brings it back.", PANEL_NOTE);
                said(ui, &app.set.fixes_said);
            });

            self.set_box(ui, "UPDATES", |app, ui| app.updates_box(ui));

            self.set_box(ui, "SAVE BACKUPS", |app, ui| {
                note(ui, "The manager copies your saves before the first game with other mods, and before the first game with a new version of a mod made of parts. Of the first kind it keeps the newest 3, of the second the newest 5, and 3 of those it makes before a restore. The ones you make with BACK UP NOW stay until you delete them.");
                let last = if !app.set.saves_problem.is_empty() { app.set.saves_problem.clone() } else {
                    app.set.saves["backups"].as_array().map_or(String::new(), |all| all.first().map_or("None has been made yet.".into(), |b| format!("The last one was made on {}{}.", date(text(b, "when")), if by_hand(b) { String::new() } else { format!(", {}", why(b)) })))
                };
                note(ui, &last);
                let auto = app.set.saves["auto"] == true;
                if check(ui, "saves-auto", auto, "Back up my saves before the first game with other mods", free) { app.change_saves("saves/auto", json!({"on": !auto}), "", |_| String::new()); }
                ui.add_space(12.0);
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 10.0);
                    if button(ui, &app.runs, "saves-restore", "RESTORE A BACKUP", Kind::Mint, false, free).clicked() {
                        app.change("saves", json!({}), |app, got| match got {
                            Ok(s) => { let backups = s["backups"].as_array().cloned().unwrap_or_default(); app.sheet = Some(if backups.is_empty() { Sheet::Notice("RESTORE A BACKUP".into(), vec!["There is no backup of your saves.".into()]) } else { Sheet::Restore { backups, chosen: 0 } }); app.set.saves = s; }
                            Err(e) => app.set.saves_problem = e,
                        });
                    }
                    if button(ui, &app.runs, "saves-make", "BACK UP NOW", Kind::Ghost, false, free).clicked() { app.change_saves("saves/make", json!({}), "Backing up your saves …", |v| if v["made"] == true { "Your saves are backed up." } else { "There are no saves yet." }.into()); }
                    if button(ui, &app.runs, "saves-open", "OPEN BACKUPS", Kind::Ghost, false, free).on_hover_text("The folder with the copies.").clicked() { app.simple("open", json!({"what": "saves"})); }
                });
                said(ui, &app.set.saves_said);
            });

            self.set_box(ui, "ROAD TO THE SHOW CAREERS", |app, ui| {
                note(ui, "These are your careers with the tokens they have for upgrades. Close the game and FastballX before you add some. The manager backs up your saves first, and RESTORE A BACKUP puts them back.");
                note(ui, "New: try it on a career you can spare first. Your saves are backed up before every change.");
                note(ui, "NEVER RUN OUT fills a career up to 30,000 tokens before every PLAY; a backup is made each time. A new save in the game makes another career here, with a switch of its own.");
                let none = match &app.set.careers {
                    None => Some("Reading your careers …".to_string()), Some(Err(e)) => Some(e.clone()),
                    Some(Ok(v)) if v["careers"].as_array().is_none_or(Vec::is_empty) => Some("There is no Road to the Show career in your saves.".into()), _ => None,
                };
                if let Some(t) = none { words(ui, &t, PANEL_NOTE); }
                let all = app.set.careers.as_ref().and_then(|c| c.as_ref().ok()).and_then(|v| v["careers"].as_array().cloned()).unwrap_or_default();
                for c in &all { app.career(ui, c, free); }
            });

            self.set_box(ui, "FOLDERS AND HELP", |app, ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.spacing_mut().item_spacing = vec2(12.0, 10.0);
                    if button(ui, &app.runs, "mods-folder", "OPEN MODS FOLDER", Kind::Ghost, false, true).clicked() { app.simple("folder", json!({})); }
                    if button(ui, &app.runs, "originals", "OPEN GAME FILE BACKUPS", Kind::Ghost, false, true).on_hover_text("The game's original files the manager keeps while mods change them.").clicked() { app.simple("open", json!({"what": "originals"})); }
                    if button(ui, &app.runs, "report", "REPORT A PROBLEM", Kind::Ghost, false, true).on_hover_text("Makes a file with the logs that you can send with a report; the manager sends nothing by itself.").clicked() {
                        app.sheet = Some(Sheet::Report { files: None, shown: String::new(), lines: vec![], said: Said::default(), busy: false });
                        app.back.call("report/make", json!({}), Box::new(|app, got| if let Some(Sheet::Report { files, .. }) = &mut app.sheet { *files = Some(got.map(|v| v["files"].as_array().cloned().unwrap_or_default())); }));
                    }
                    if button(ui, &app.runs, "put-back", "PUT THE GAME BACK TO HOW IT WAS", Kind::Ghost, false, free).clicked() {
                        app.confirm("PUT THE GAME BACK?", "This switches off every mod and checks that every file a mod changed is the game's own again.\n\nYour mods stay here, so you can switch them on again later. Your saves are not touched.", "PUT IT BACK", |app, yes| if yes {
                            app.set.help_said = Said::plain("Putting the game back …");
                            app.change("all/back", json!({}), |app, got| {
                                app.set.help_said = got.map_or_else(Said::bad, |v| { let n = v["files"].as_u64().unwrap_or(0) as usize; Said::ok(if n > 0 { format!("All mods are off. {} the game's own again.", many(n, "file is", "files are")) } else { "All mods are off.".into() }) });
                                app.look();
                            });
                        });
                    }
                });
                said(ui, &app.set.help_said);
            });
            ui.add_space(20.0);
        });
    }

    fn set_box(&mut self, ui: &mut Ui, title: &str, body: impl FnOnce(&mut App, &mut Ui)) {
        let behind = ui.painter().add(Shape::Noop);
        let r = egui::Frame::NONE.inner_margin(egui::Margin { left: 22, right: 22, top: 18, bottom: 20 }).show(ui, |ui| {
            ui.set_width(ui.available_width());
            words(ui, title, ty(Cut::Head, 28.0, TEXT).italic().line(1.0));
            ui.add_space(10.0);
            body(self, ui);
        }).response.rect;
        ui.painter().set(behind, self.runs.panel_shape(r));
        ui.add_space(16.0);
    }

    fn career(&mut self, ui: &mut Ui, c: &Value, free: bool) {
        let id = text(c, "id").to_string();
        let problem = text(c, "problem").to_string();
        ui.add_space(8.0);
        let r = egui::Frame::NONE.fill(Color32::from_rgba_unmultiplied(16, 20, 22, 219)).stroke(Stroke::new(1.0, line())).inner_margin(egui::Margin { left: 14, right: 14, top: 12, bottom: 14 });
        r.show(ui, |ui| {
            ui.set_width(ui.available_width());
            let tokens = |n: u64| format!("{} token{}", thousands(n), if n == 1 { "" } else { "s" });
            let points = c["points"].as_u64().map(tokens).unwrap_or_default();
            let big = ty(Cut::Body, 17.0, TEXT).line(1.3);
            let right = lay(ui, &points, big.color(MINT), f32::INFINITY, None);
            let name = lay(ui, text(c, "label"), big, ui.available_width() - right.size().x - 20.0, None);
            let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), name.size().y), Sense::hover());
            paint(ui.painter(), pos2(rect.right() - right.size().x, rect.top()), right);
            paint(ui.painter(), rect.min, name);
            if let Some(s) = c["saved"].as_u64().filter(|s| *s > 0) { words(ui, &format!("Last saved on {}", moment(s)), HINT); }
            if !problem.is_empty() { ui.add_space(6.0); words(ui, &format!("Its tokens cannot be read, because {problem}."), ty(Cut::Body, 15.0, WARN).line(1.35)); }
            ui.add_space(10.0);
            label(ui, "Tokens to add");
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing = vec2(12.0, 8.0);
                let can = problem.is_empty();
                let typed = self.set.amounts.entry(id.clone()).or_insert_with(|| "1,000".into());
                let r = field(ui, &format!("tokens:{id}"), typed, 130.0, 9, "", None, can);
                let typed = typed.clone();
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                let go = button(ui, &self.runs, &format!("add-tokens:{id}"), "ADD TOKENS", Kind::Mint, false, can && free).clicked();
                if go || enter {
                    match amount(&typed) {
                        None => self.set.career_said = (id.clone(), Said::bad("Type a whole number of tokens, 1 or more.")),
                        Some(n) => { let id2 = id.clone(); self.change("careers/tokens", json!({"id": id, "amount": n}), move |app, got| {
                            app.set.career_said = (id2, got.map_or_else(Said::bad, |v| Said::ok(format!("Added. This career has {} now.", tokens(v["points"].as_u64().unwrap_or(0))))));
                            app.read_saves(); app.read_careers();
                        }); }
                    }
                }
                ui.add_space(10.0);
                let keep = c["keep"] == true;
                if check(ui, &format!("keep:{id}"), keep, "Never run out", free && (can || keep)) {
                    let id2 = id.clone();
                    self.change("careers/keep", json!({"id": id, "on": !keep}), move |app, got| {
                        app.set.career_said = (id2, got.map_or_else(Said::bad, |_| Said::ok(if keep { "Its tokens are not filled up any more." } else { "Its tokens are filled up before every PLAY from now on." })));
                        app.read_careers();
                    });
                }
            });
            if self.set.career_said.0 == id { let s = self.set.career_said.1.clone(); said(ui, &s); }
        });
    }

    // ---- the sheets
    pub fn show_sheet(&mut self, ctx: &egui::Context) {
        let Some(mut sheet) = self.sheet.take() else { return };
        let full = ctx.content_rect();
        let small = matches!(sheet, Sheet::Notice(..) | Sheet::Roster { .. });
        let title = match &sheet { Sheet::Notice(t, _) => t.clone(), Sheet::Restore { .. } => "RESTORE A BACKUP".into(), Sheet::Report { .. } => "REPORT A PROBLEM".into(), Sheet::Sets { .. } => "SETS OF MODS".into(), Sheet::Roster { .. } => "ADD A ROSTER".into() };
        let mut next = Next::Stay;
        egui::Modal::new(Id::unique("sheet")).backdrop_color(Color32::from_black_alpha(178)).frame(egui::Frame::NONE.fill(Color32::from_rgb(4, 24, 34)).inner_margin(26.0)).show(ctx, |ui| {
            let wide = (if small { 468.0_f32 } else { 708.0 }).min(full.width() - 84.0);
            ui.set_width(wide);
            let most = full.height() - 100.0;
            let out = ScrollArea::vertical().max_height(most).min_scrolled_height(self.sheet_height.min(most)).id_salt("sheet").show(ui, |ui| {
                ui.set_width(wide - if small { 0.0 } else { 14.0 });
                words(ui, &title, ty(Cut::Head, 34.0, TEXT).italic().line(1.0));
                ui.add_space(12.0);
                next = self.sheet_body(ui, &mut sheet);
            });
            if (out.content_size.y - self.sheet_height).abs() > 0.5 { self.sheet_height = out.content_size.y; ui.ctx().request_repaint(); }
            sheet_edge(ui);
        });
        if ctx.input(|i| i.key_pressed(Key::Escape)) && self.ask.is_none() { next = Next::Close; }
        match next {
            Next::Stay => if self.sheet.is_none() { self.sheet = Some(sheet) },
            Next::Close => {}
            Next::Then(f) => f(self),
        }
    }

    fn sheet_body(&mut self, ui: &mut Ui, sheet: &mut Sheet) -> Next {
        let para = |ui: &mut Ui, t: &str| { words(ui, t, ty(Cut::Body, 17.0, TEXT).line(1.4)); ui.add_space(12.0); };
        let mut next = Next::Stay;
        match sheet {
            Sheet::Notice(_, all) => for t in all { para(ui, t); },
            Sheet::Restore { backups, chosen } => {
                para(ui, "These are the backups of your saves. Close the game and FastballX before you put one back.");
                for (n, b) in backups.iter().enumerate() {
                    let on = n == *chosen;
                    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 58.0));
                    let r = ui.interact(rect, ui.scope_id().with(("backup", n)), Sense::click());
                    ui.painter().rect(rect, 0.0, Color32::from_rgba_unmultiplied(16, 20, 22, 219), Stroke::new(1.0, if on { MINT } else { line() }), StrokeKind::Inside);
                    ring(ui, &r, 0.0);
                    let c = pos2(rect.left() + 25.0, rect.center().y);
                    ui.painter().circle_stroke(c, 10.0, Stroke::new(1.5, if on { MINT } else { white(0.55) }));
                    if on { ui.painter().circle_filled(c, 5.5, MINT); }
                    let w = rect.width() - 62.0;
                    paint(ui.painter(), rect.min + vec2(48.0, 9.0), lay(ui, &date(text(b, "when")), ty(Cut::Body, 16.0, TEXT), w, Some(1)));
                    let how = if by_hand(b) { "Made with BACK UP NOW".into() } else { format!("Made by itself, {}", why(b)) };
                    paint(ui.painter(), rect.min + vec2(48.0, 32.0), lay(ui, &format!("{how} · {}", size(b["size"].as_u64().unwrap_or(0))), HINT, w, Some(1)));
                    trial::seen(ui, &format!("backup:{n}"), rect);
                    if r.clicked() { *chosen = n; }
                    ui.add_space(4.0);
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 12.0;
                    if button(ui, &self.runs, "sheet:go", "CONTINUE", Kind::Mint, false, true).clicked() {
                        let b = backups[*chosen].clone();
                        next = Next::Then(Box::new(move |app| app.confirm("RESTORE A BACKUP", format!("Your saves go back to how they were on {}.\n\nThe saves you have now are backed up first, so you can go back to them the same way.", date(text(&b, "when"))), "PUT IT BACK", move |app, yes| if yes {
                            app.change_saves("saves/restore", json!({"id": b["id"]}), "Putting the backup of your saves back …", |_| "The backup is back in place; the saves you had before it are in a backup of their own.".into());
                        })));
                    }
                    if button(ui, &self.runs, "sheet:close", "CANCEL", Kind::Ghost, false, true).clicked() { next = Next::Close; }
                });
                return next;
            }
            Sheet::Report { files, shown, lines, said: s, busy } => {
                para(ui, "The manager sends nothing by itself. It makes one file with its logs and the game's, and you decide who gets it.");
                para(ui, "Your name in Windows, your PC's name, what you typed in the game, and e-mail and network addresses are taken out. Names of mods and files can still be in it, so read it before you post it: press a file to see it.");
                match files {
                    None => para(ui, "Gathering the files …"),
                    Some(Err(e)) => para(ui, e),
                    Some(Ok(all)) => for f in all.iter() {
                        let name = text(f, "name").to_string();
                        let (_, rect) = ui.allocate_space(vec2(ui.available_width(), 34.0));
                        let r = ui.interact(rect, ui.scope_id().with(("file", &name)), Sense::click());
                        let lit = r.hovered() || r.has_focus() || *shown == name;
                        ui.painter().rect(rect, 0.0, Color32::from_rgba_unmultiplied(16, 20, 22, 219), Stroke::new(1.0, if lit { MINT } else { line() }), StrokeKind::Inside);
                        let y = rect.center().y;
                        let bytes = size(f["size"].as_u64().unwrap_or(0));
                        let small = ty(Cut::Body, 14.0, dim());
                        let w = lay(ui, &bytes, small, f32::INFINITY, None).size().x;
                        beside(ui, rect.right() - 12.0 - w, y, &bytes, small, f32::INFINITY);
                        let end = beside(ui, rect.left() + 12.0, y, &name, ty(Cut::Body, 15.0, TEXT), rect.width() * 0.45);
                        let x = end.max(rect.left() + 176.0) + 14.0;
                        beside(ui, x, y, text(f, "about"), small, rect.right() - 26.0 - w - x);
                        trial::seen(ui, &format!("file:{name}"), rect);
                        if r.clicked() {
                            if *shown == name { shown.clear(); } else {
                                *shown = name.clone();
                                *lines = vec!["…".into()];
                                self.back.call("report/file", json!({"name": name}), Box::new(move |app, got| if let Some(Sheet::Report { shown, lines, .. }) = &mut app.sheet { if *shown == name {
                                    *lines = got.map_or_else(|e| vec![e], |v| text(&v, "text").lines().map(String::from).collect());
                                } }));
                            }
                        }
                        ui.add_space(4.0);
                    },
                }
                if !shown.is_empty() {
                    ui.add_space(6.0);
                    egui::Frame::NONE.fill(Color32::from_black_alpha(140)).stroke(Stroke::new(1.0, line())).inner_margin(10.0).show(ui, |ui| {
                        ScrollArea::both().id_salt(("text", shown.as_str())).max_height(200.0).min_scrolled_height(200.0).auto_shrink(false).show_rows(ui, 17.0, lines.len(), |ui, rows| for n in rows {
                            ui.add(egui::Label::new(egui::RichText::new(&lines[n]).font(egui::FontId::monospace(12.5)).color(SOFT)).extend());
                        });
                    });
                }
                ui.add_space(12.0);
                if button(ui, &self.runs, "report-save", "SAVE REPORT FILE", Kind::Mint, false, !*busy && matches!(files, Some(Ok(_)))).clicked() {
                    *busy = true;
                    self.back.call("report/save", json!({}), Box::new(|app, got| if let Some(Sheet::Report { said, busy, .. }) = &mut app.sheet { *busy = false; *said = got.map_or_else(Said::bad, |v| Said::ok(format!("Saved as {}", text(&v, "path")))); }));
                }
                said(ui, s);
                ui.add_space(12.0);
                para(ui, "Write what went wrong and send the file with it, for example on Discord.");
            }
            Sheet::Roster { paths, name, left, busy, said: s } => {
                para(ui, "This roster fits your game. It works for new saves; a save you already play keeps its roster.");
                if *left { ui.add_space(8.0); para(ui, "Only the roster is taken. The other files with it are left out."); }
                ui.add_space(14.0);
                label(ui, "Name");
                let good = crate::rosters::name_fits(name) && !name.trim().is_empty();
                let r = field(ui, "roster-name", name, ui.available_width(), 30, "", (!good).then_some(Color32::from_rgb(0xff, 0x8a, 0x7a)), !*busy);
                if r.changed() { *s = Said::default(); }
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if !good { crate::league::hint(ui, crate::rosters::NAME_RULE, Color32::from_rgb(0xff, 0xb3, 0xa7)); }
                said(ui, s);
                ui.add_space(14.0);
                if (button(ui, &self.runs, "roster-add", "ADD THIS ROSTER", Kind::Mint, false, good && !*busy).clicked() || enter) && good && !*busy {
                    (*busy, *s) = (true, Said::plain("Adding the roster …"));
                    self.add_roster(paths, name);
                }
                ui.add_space(10.0);
            }
            Sheet::Sets { all, name, sure, said: s } => {
                para(ui, "A set remembers which mods and parts are on. USE switches everything the way it was when you kept it.");
                let sets = all.as_object().cloned().unwrap_or_default();
                if sets.is_empty() { para(ui, "There are no sets yet."); }
                for (set, v) in &sets {
                    let on = crate::apart::set_names(v, self.mods());
                    let about = lay(ui, &if on.is_empty() { "No mods".into() } else { listed(&on) }, HINT, ui.available_width() - 190.0, None);
                    let h = about.size().y + 40.0;
                    let (_, rect) = ui.allocate_space(vec2(ui.available_width(), h));
                    ui.painter().rect(rect, 0.0, Color32::from_rgba_unmultiplied(16, 20, 22, 219), Stroke::new(1.0, line()), StrokeKind::Inside);
                    paint(ui.painter(), rect.min + vec2(12.0, 9.0), lay(ui, set, ty(Cut::Body, 16.0, TEXT), rect.width() - 190.0, Some(1)));
                    paint(ui.painter(), rect.min + vec2(12.0, 31.0), about);
                    let place = Rect::from_min_max(pos2(rect.right() - 160.0, rect.center().y - 16.0), pos2(rect.right() - 12.0, rect.center().y + 16.0));
                    let ui = &mut ui.new_child(UiBuilder::new().max_rect(place).layout(egui::Layout::right_to_left(egui::Align::Center)));
                    if button(ui, &self.runs, &format!("set-delete:{set}"), "DELETE", Kind::Ghost, true, true).clicked() {
                        self.back.call("sets/delete", json!({"name": set}), Box::new(|app, got| match got { Ok(_) => app.open_sets(), Err(e) => app.sets_said(Said::bad(e)) }));
                    }
                    if button(ui, &self.runs, &format!("set-use:{set}"), "USE", Kind::Mint, true, self.busy.is_none()).clicked() {
                        let set = set.clone();
                        let off: Vec<String> = self.all_ids().into_iter().filter(|id| v["mods"][id] == false).collect();
                        next = Next::Then(Box::new(move |app| app.before_off(&off, move |app| { let name = set.clone(); app.job("sets/use", json!({"name": set}), format!("Switching to {set} …"), move |app, r| {
                            let missing: Vec<String> = r["missing"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|id| app.mod_of(id).map_or(id, |m| text(m, "name")).to_string()).collect();
                            if missing.is_empty() { (format!("{name} is in use."), Tone::Plain) } else { (format!("{name} is in use, but {} {} not in your mods any more.", listed(&missing), if missing.len() == 1 { "is" } else { "are" }), Tone::Error) }
                        }); })));
                    }
                }
                for _ in &sets { ui.add_space(4.0); }
                ui.add_space(12.0);
                label(ui, "Keep what is on now as");
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 10.0;
                    let r = field(ui, "set-name", name, ui.available_width() - 170.0, 40, "", None, true);
                    if r.changed() { *sure = false; *s = Said::default(); }
                    let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                    if button(ui, &self.runs, "set-keep", "KEEP", Kind::Mint, false, true).clicked() || enter {
                        let wish = name.trim().to_string();
                        if sets.contains_key(&wish) && !*sure { *sure = true; *s = Said::plain(format!("There is a set called {wish}. Press KEEP again to replace it.")); }
                        else { self.back.call("sets/save", json!({"name": wish}), Box::new(|app, got| match got { Ok(_) => app.open_sets(), Err(e) => app.sets_said(Said::bad(e)) })); }
                    }
                });
                said(ui, s);
                ui.add_space(12.0);
            }
        }
        if button(ui, &self.runs, "sheet:close", "CLOSE", Kind::Ghost, false, true).clicked() { next = Next::Close; }
        next
    }

    fn sets_said(&mut self, s: Said) { if let Some(Sheet::Sets { said, .. }) = &mut self.sheet { *said = s; } }
    pub fn open_sets(&mut self) {
        self.back.call("sets", json!({}), Box::new(|app, got| match got {
            Ok(v) => app.sheet = Some(Sheet::Sets { all: v["sets"].clone(), name: String::new(), sure: false, said: Said::default() }),
            Err(e) => app.end(move |_| (e, Tone::Error)),
        }));
    }

    // ---- many mods at once
    /// Runs one job with the list greyed out; `done` gives the sentence.
    pub fn job(&mut self, what: &str, body: Value, doing: String, done: impl FnOnce(&App, &Value) -> (String, Tone) + Send + 'static) {
        if self.busy.is_some() { return }
        self.begin(doing);
        self.back.call(what, body, Box::new(move |app, got| app.end(move |app| match got { Ok(v) => done(app, &v), Err(e) => (e, Tone::Error) })));
    }
    pub fn all_on(&mut self) {
        self.job("all", json!({"on": true}), "Switching all mods on …".into(), |_, r| {
            let refused: Vec<&str> = r["refused"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let n = r["count"].as_u64().unwrap_or(0) as usize;
            let first = if n > 0 { format!("{} switched on.", many(n, "mod", "mods")) } else { "No other mod could be switched on.".into() };
            ([vec![first.as_str()], refused.clone()].concat().join(" "), if refused.is_empty() { Tone::Plain } else { Tone::Error })
        });
    }
    /// A mod can have a question before it goes off, when that has a consequence for the saves. Asked once for all of them.
    pub fn before_off(&mut self, ids: &[String], then: impl FnOnce(&mut App) + 'static) {
        let asks: Vec<(String, String)> = self.mods().iter().filter(|m| text(m, "mode") != "off" && ids.iter().any(|id| id == text(m, "id")) && !text(m, "ask_off").is_empty())
            .map(|m| (text(m, "name").to_string(), text(m, "ask_off").to_string())).collect();
        if asks.is_empty() { then(self); return }
        let title = format!("Switch off {}?", listed(&asks.iter().map(|a| a.0.clone()).collect::<Vec<_>>()));
        self.ask(title, asks.into_iter().map(|a| a.1).collect::<Vec<_>>().join("\n\n"), "SWITCH IT OFF", move |app, yes| if yes && app.busy.is_none() { then(app); });
    }
    fn all_ids(&self) -> Vec<String> { self.mods().iter().map(|m| text(m, "id").to_string()).collect() }
    pub fn all_off(&mut self) {
        let all = self.all_ids();
        self.before_off(&all, App::send_all_off);
    }
    fn send_all_off(&mut self) {
        self.job("all", json!({"on": false}), "Switching all mods off …".into(), |app, r| {
            let left: Vec<String> = r["left"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
            if left.is_empty() { return (if app.state["songs"]["picked"].as_u64() > Some(0) { "All mods are off, and so are your songs. The page MUSIC+ has their switch." } else { "All mods are off." }.into(), Tone::Plain) }
            let one = left.len() == 1;
            (format!("Something else has changed what {} {}, so {} left alone. The other mods are off.", listed(&left), if one { "uses" } else { "use" }, if one { "it was" } else { "they were" }), Tone::Error)
        });
    }
    /// Switching a mod on failed; when another one is in the way, offers to switch that one off.
    pub fn offer_swap(&mut self, m: &Value, e: String) {
        let other = self.mods().iter().find(|o| e.ends_with(&format!("Turn off {} first.", text(o, "id")))).map(|o| (text(o, "id").to_string(), text(o, "name").to_string()));
        let Some((off, other)) = other else { self.end(move |_| (e, Tone::Error)); return };
        self.busy = None;
        let more = self.mod_of(&off).map_or(String::new(), |m| text(m, "ask_off").to_string());
        let (on, name) = (text(m, "id").to_string(), text(m, "name").to_string());
        self.ask(format!("Switch off {other}?"), format!("{name} and {other} change the same things in the game, so only one of them can be on.{}{more}", if more.is_empty() { "" } else { "\n\n" }), "SWITCH THEM", move |app, yes| {
            if !yes { app.end(move |_| (format!("{name} stayed off."), Tone::Plain)); return }
            app.job("swap", json!({"off": off, "on": on}), format!("Switching {other} off and {name} on …"), move |_, _| (format!("{name} is on, and {other} is off."), Tone::Plain));
        });
    }

    // ---- zips
    pub fn choose_and_add(&mut self) { self.back.beside(|_| choose_files("Zip files\0*.zip\0", "Add a mod from a zip"), |app, files| app.add(files)); }
    // ---- a roster somebody has as files
    pub fn choose_roster_files(&mut self, folder: bool) {
        self.back.beside(move |_| if folder { ps5_mods::dialog::folder("Choose the folder with the roster in it").into_iter().collect() } else { choose_files("Rosters (zip or BIN files)\0*.zip;*.bin\0", "Add a roster: a zip, or PLAYERS and ROSTERS together") }, |app, files| app.see_roster(files));
    }
    pub fn see_roster(&mut self, places: Vec<PathBuf>) {
        if places.is_empty() || !self.free() || self.sheet.is_some() { return }
        let paths: Vec<String> = places.iter().map(|p| p.to_string_lossy().into_owned()).collect();
        self.begin("Reading the roster …");
        self.back.call("roster/see", json!({"paths": paths}), Box::new(move |app, got| {
            app.end(|_| ("Ready.".into(), Tone::Plain));
            app.sheet = Some(match got {
                Ok(v) => Sheet::Roster { paths, name: text(&v, "name").into(), left: v["left"] == true, busy: false, said: Said::default() },
                Err(e) => Sheet::Notice("ADD A ROSTER".into(), vec![e]),
            });
        }));
    }
    fn add_roster(&mut self, paths: &[String], name: &str) {
        self.back.call("roster/add", json!({"paths": paths, "name": name}), Box::new(|app, got| match got {
            Ok(v) => {
                let name = text(&v, "name");
                let first = match v["inside"].as_str() { Some(inside) => format!("{name} is added. Pick it on HOME, in the card of {inside}."), None => format!("{name} is added. Switch it on on HOME.") };
                if v["inside"].is_null() { app.picked = text(&v, "id").into(); app.top_card = true; }
                app.sheet = Some(Sheet::Notice("ROSTER ADDED".into(), vec![first, "It works for new saves; a save you already play keeps its roster.".into()]));
                app.look();
                if app.page == Page::Rosters { app.open_rosters(); }
            }
            Err(e) => if let Some(Sheet::Roster { busy, said, .. }) = &mut app.sheet { (*busy, *said) = (false, Said::bad(e)); },
        }));
    }
    pub fn add(&mut self, files: Vec<PathBuf>) {
        if files.is_empty() || !self.free() || self.sheet.is_some() { return }
        if let Some(pack) = files.iter().find(|p| crate::motions::is_pack(p)).cloned() { self.page = Page::Home; self.add_motions(pack); return }
        let bin = |p: &PathBuf| p.is_dir() || p.extension().is_some_and(|e| e.eq_ignore_ascii_case("bin"));
        if self.page == Page::Rosters || files.iter().any(bin) { self.see_roster(files); return }
        self.page = Page::Home;
        self.add_next(files.into(), vec![], vec![], false);
    }
    fn add_next(&mut self, mut files: VecDeque<PathBuf>, mut added: Vec<String>, mut problems: Vec<String>, sure: bool) {
        let Some(path) = files.front().cloned() else {
            if let Some(id) = added.last() { self.picked = id.clone(); self.top_card = true; self.focus_row = true; }
            self.end(move |app| {
                let names: Vec<String> = added.iter().map(|id| app.mod_of(id).map_or(id.as_str(), |m| text(m, "name")).to_string()).collect();
                let it = if names.len() == 1 { "it" } else { "them" };
                let first = if names.is_empty() { None } else { Some(format!("{} added. Switch {it} on to use {it}.", listed(&names))) };
                (first.into_iter().chain(problems.clone()).collect::<Vec<_>>().join(" "), if problems.is_empty() { Tone::Plain } else { Tone::Error })
            });
            return;
        };
        let name = path.file_name().unwrap_or_default().to_string_lossy().into_owned();
        self.begin(format!("Adding {name} …"));
        if !name.to_lowercase().ends_with(".zip") { files.pop_front(); problems.push(format!("{name} is not a zip.")); self.add_next(files, added, problems, false); return }
        let what = format!("import?name={}{}", encoded(&name), if sure { "&sure" } else { "" });
        self.back.beside(move |me| {
            let small = std::fs::metadata(&path).is_ok_and(|m| m.is_file() && m.len() <= port::LONGEST);
            match std::fs::read(&path).ok().filter(|_| small) {
                Some(bytes) => me.logged(&what, &bytes),
                None => Err(format!("{} could not be read, or it is larger than 2 GB.", path.file_name().unwrap_or_default().to_string_lossy())),
            }
        }, move |app, got| match got {
            Ok(v) if v["ask"] == true => {
                app.busy = None;
                app.confirm("ADD THIS MOD?", format!("The mod in {name} changes the game's program. Add it only if you trust the person who made it.\n\nIt stays off until you switch it on."), "ADD IT", move |app, yes| {
                    if !yes { files.pop_front(); problems.push(format!("{name} was not added.")); }
                    app.add_next(files, added, problems, yes);
                });
            }
            Ok(v) if v["roster"] == true => {
                let path = files.pop_front();
                if files.is_empty() && added.is_empty() && problems.is_empty() { app.busy = None; app.see_roster(path.into_iter().collect()); }
                else { problems.push(format!("{name} holds a roster. Add it by itself.")); app.add_next(files, added, problems, false); }
            }
            Ok(v) => { files.pop_front(); added.push(text(&v, "id").into()); app.add_next(files, added, problems, false); }
            Err(e) => { files.pop_front(); problems.push(e); app.add_next(files, added, problems, false); }
        });
    }
    pub fn share(&mut self, id: String) {
        self.back.call("mods/share", json!({"id": id}), Box::new(|app, got| {
            let mut all = vec![];
            match got {
                Ok(r) => {
                    all.push("The zip is saved, and its folder is open. Nothing is sent. Other players can add it with ADD A MOD FROM A ZIP.".to_string());
                    let left: Vec<String> = r["left"].as_array().into_iter().flatten().filter_map(|v| v.as_str().map(String::from)).collect();
                    if !left.is_empty() { all.push(format!("Left out, because a zip like this holds no programs and no whole files of the game: {}.", listed(&left))); }
                }
                Err(e) => all.push(e),
            }
            app.sheet = Some(Sheet::Notice("SHARE".into(), all));
        }));
    }
    pub fn remove(&mut self, id: String, name: &str) {
        let more = self.mod_of(&id).filter(|m| text(m, "mode") != "off").map_or(String::new(), |m| text(m, "ask_off").to_string());
        let words = format!("The mod's folder goes to the Recycle Bin. You can put it back from there.{}{more}", if more.is_empty() { "" } else { "\n\n" });
        self.confirm(format!("REMOVE {name}?"), words, "REMOVE", move |app, yes| if yes {
            app.job("mods/remove", json!({"id": id}), "Removing the mod …".into(), |_, v| (format!("{} is in the Recycle Bin.", text(v, "name")), Tone::Plain));
        });
    }
}

const SIZES: [(&str, &str); 4] = [("1080", "1080p"), ("1440", "1440p"), ("1800", "1800p"), ("2160", "4K")];
enum Next { Stay, Close, Then(Box<dyn FnOnce(&mut App)>) }
pub fn sheet_edge(ui: &Ui) {
    ui.painter().rect_stroke(ui.min_rect().expand(24.5), 0.0, Stroke::new(3.0, MINT.lerp_to_gamma(Color32::from_rgb(0x56, 0xc6, 0xea), 0.4)), StrokeKind::Inside);
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn words_and_numbers() {
        assert_eq!((amount("1,000"), amount(" 1000 "), amount("10,00"), amount("0"), amount("-5"), amount(""), amount("1.5")), (Some(1000), Some(1000), None, None, None, None, None));
        assert_eq!((size(0), size(300), size(17_400_000)), ("empty".into(), "1 KB".into(), "17 MB".into()));
        assert_eq!(date("2026-12-23-0438"), "23 December 2026, 04:38");
        assert_eq!(date("odd"), "odd");
        assert_eq!(thousands(1234567), "1,234,567");
        assert_eq!(why(&json!({"why": "before other mods (2)"})), "before other mods");
        assert_eq!(encoded("Jörg's mod.zip"), "J%C3%B6rg%27s%20mod.zip");
    }
}
