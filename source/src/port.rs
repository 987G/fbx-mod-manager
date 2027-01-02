//! The requests of the page for what came from the Switch manager: save backups, reports, adding and removing mods, and
//! the pictures and version notes of the cards. window.rs hands over every request it does not know.

use std::fs;
use std::path::Path;
use std::process::Command;
use std::sync::{Mutex, PoisonError};

use serde_json::{Value, json};

use crate::careers::CEILING;
use crate::report::{self, Item};
use crate::music::Whose;
use crate::roster::Man;
use crate::running::Change;
use crate::import::changes_program;
use crate::{Loader, Res, at, choose_fastballx, dialog, read_json};

/// A zip the page sends may be this long.
pub const LONGEST: u64 = 2 << 30;
/// The report that is on the page now.
/// The new version that is being downloaded, and how much of it is there.
pub fn fetching() -> Option<(String, f32)> { crate::update::FETCHING.lock().unwrap_or_else(PoisonError::into_inner).clone() }

static REPORT: Mutex<Vec<Item>> = Mutex::new(Vec::new());

fn decoded(text: &str) -> String {
    let (bytes, mut out, mut n) = (text.as_bytes(), Vec::new(), 0);
    while n < bytes.len() {
        let code = (bytes[n] == b'%').then(|| text.get(n + 1..n + 3).and_then(|t| u8::from_str_radix(t, 16).ok())).flatten();
        out.push(code.unwrap_or(bytes[n]));
        n += if code.is_some() { 3 } else { 1 };
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// A line for the manager's log: what was asked for and how it ended.
pub fn log(home: &Path, what: &str, body: &[u8], result: &Res<Value>) {
    if result.is_ok() && ["saves", "music", "sets", "report/file", "careers", "roster", "roster/player", "roster/see", "running/list", "running/open", "running/player", "fastballx/where", "fixes", "picture", "manager/other", "hold/missing", "code/again", "update/check", "motions", "motions/is", "motions/progress"].contains(&what) {
        return; // only looked at
    }
    // a zip is never written out, whatever its size, nor is anything that is not plain text
    let body = match std::str::from_utf8(body) {
        Ok(text) if text.len() < 2000 && !what.starts_with("import") && !text.contains(char::is_control) => text.to_string(),
        _ => format!("{} bytes", body.len()),
    };
    report::note(home, &match result {
        Ok(_) => format!("{} {body}: done", decoded(what)),
        Err(e) => format!("{} {body}: {e}", decoded(what)),
    });
}

/// At the manager's start: a restore that was cut short is ended.
pub fn start(home: &Path) {
    let result = Loader::new(home).and_then(|mut loader| { loader.finish_restore()?; loader.tidy_motions(); loader.tidy_made(); loader.hold_what_is_in(); if loader.game().is_ok() { loader.mend_list()?; loader.complete_marks(); loader.complete_names()?; } Ok(()) });
    report::note(home, &format!("FBX Mod Manager {} started", env!("CARGO_PKG_VERSION")));
    if let Err(e) = result {
        report::note(home, &e);
    }
}

/// Adds to a mod's state what its card shows beside the rest.
pub fn card(home: &Path, loader: &Loader, id: &str, value: &mut Value) {
    let folder = home.join("mods").join(id);
    value["author"] = read_json::<Value>(&folder.join("mod.json")).map_or(Value::Null, |doc| doc["author"].clone());
    value["changes"] = json!(fs::read_to_string(folder.join("changelog.txt")).unwrap_or_default());
    value["picture"] = json!(picture(&folder).is_some());
    // the page MUSIC+ is there for a mod that can play the songs
    let plays = |doc: Value| doc["parts"].as_array().is_some_and(|parts| parts.iter().any(|p| p["id"] == "music" && p["ready"] == true));
    value["music"] = json!(read_json::<Value>(&folder.join("mod.json")).is_ok_and(plays));
    value["added"] = json!(loader.was_added(id));
}

fn picture(folder: &Path) -> Option<std::path::PathBuf> {
    ["preview.png", "preview.jpg"].iter().map(|name| folder.join(name)).find(|path| path.is_file())
}

/// A file the page asks for: (content type, bytes). None: there is no such file.
pub fn file(home: &Path, page: &str) -> Option<(&'static str, Vec<u8>)> {
    if let Some(id) = page.strip_prefix("picture?id=").map(decoded) {
        // only the name of a folder in mods
        if id.contains(['/', '\\', ':']) || id.starts_with('.') { return None }
        let path = picture(&home.join("mods").join(id))?;
        let kind = if path.extension().is_some_and(|e| e == "png") { "image/png" } else { "image/jpeg" };
        return Some((kind, fs::read(path).ok()?));
    }
    if let Some(name) = page.strip_prefix("song?name=").map(decoded) {
        return Some(("audio/mpeg", Loader::new(home).ok()?.song(&name)?));
    }
    match page {
        "rosters.js" => Some(("text/javascript", include_bytes!("../web/rosters.js").to_vec())),
        "music.js" => Some(("text/javascript", include_bytes!("../web/music.js").to_vec())),
        "support.css" => Some(("text/css", include_bytes!("../web/support.css").to_vec())),
        "support.js" => Some(("text/javascript", include_bytes!("../web/support.js").to_vec())),
        _ => None,
    }
}

/// Answers one request; None when it is none of these.
pub fn act(home: &Path, what: &str, body: &[u8]) -> Option<Res<Value>> {
    let wish: Value = if what.starts_with("import?") { Value::Null } else { serde_json::from_slice(body).unwrap_or_default() };
    let text = |key: &str| wish[key].as_str().unwrap_or_default().to_string();
    let items = || REPORT.lock().unwrap_or_else(PoisonError::into_inner);
    let result = match what {
        "saves" => Loader::new(home).map(|loader| {
            let all: Vec<Value> = loader.save_backups().iter().map(|b| json!({"id": b.id, "when": b.when, "why": b.why, "size": b.size})).collect();
            json!({"auto": loader.auto_backups(), "backups": all})
        }),
        "saves/auto" => match wish["on"].as_bool() {
            Some(on) => Loader::new(home).and_then(|loader| loader.set_auto_backups(on)).map(|()| json!({})),
            None => Err("That is not a choice.".into()),
        },
        "saves/make" => Loader::new(home).and_then(|mut loader| loader.backup_saves()).map(|made| json!({"made": made.is_some()})),
        "saves/restore" => Loader::new(home).and_then(|mut loader| loader.restore_saves(&text("id"))).map(|()| json!({})),
        "report/make" => Loader::new(home).map(|loader| {
            let all = loader.gather_report();
            let files: Vec<Value> = all.iter().map(|i| json!({"name": i.name, "about": i.about, "size": i.text.len()})).collect();
            *items() = all;
            json!({"files": files})
        }),
        "report/file" => items().iter().find(|i| i.name == text("name")).map(|i| json!({"text": i.text}))
            .ok_or_else(|| "The report has no such file.".to_string()),
        "report/save" => Loader::new(home).and_then(|loader| {
            let all = items();
            if all.is_empty() { return Err("That report is not there any more; open REPORT A PROBLEM again.".into()) }
            let path = loader.save_report(&all)?;
            show(&["/select,", &path.display().to_string()].concat());
            Ok(json!({"path": path.display().to_string()}))
        }),
        "mods/remove" => Loader::new(home).and_then(|mut loader| loader.remove_mod(&text("id"))).map(|name| json!({"name": name})),
        "all" => match wish["on"].as_bool() {
            Some(true) => Loader::new(home).and_then(|mut loader| loader.all_on()).map(|(count, refused)| json!({"count": count, "refused": refused})),
            Some(false) => Loader::new(home).and_then(|mut loader| loader.all_off()).map(|(count, left)| json!({"count": count, "left": left})),
            None => Err("That is not a choice.".into()),
        },
        "all/back" => Loader::new(home).and_then(|mut loader| loader.put_back()).map(|files| json!({"files": files})),
        "fixes" => Loader::new(home).and_then(|loader| loader.fixes()).map(|shown| json!(shown)),
        "fixes/set" => match wish["on"].as_bool() {
            Some(on) => Loader::new(home).and_then(|mut loader| loader.set_fixes(on)).map(|()| json!({})),
            None => Err("That is not a choice.".into()),
        },
        "motions" => Loader::new(home).and_then(|loader| loader.motions()).map(|shown| json!(shown)),
        "motions/add" => Loader::new(home).and_then(|mut loader| loader.add_motions(std::path::Path::new(&text("path")))).map(|shown| json!(shown)),
        "motions/remove" => Loader::new(home).and_then(|mut loader| loader.remove_motions()).map(|shown| json!(shown)),
        "library/renew" => Loader::new(home).and_then(|mut loader| loader.renew_library()).map(|renewed| json!({"renewed": renewed})),
        "motions/is" => Ok(json!({"yes": crate::motions::is_pack(std::path::Path::new(&text("path")))})),
        "motions/progress" => { let (step, done) = crate::motions::progress(); Ok(json!({"step": step, "done": done})) }
        "picture" => Loader::new(home).and_then(|loader| loader.picture()).map(|shown| json!(shown)),
        "picture/resolution" => Loader::new(home).and_then(|loader| loader.set_resolution(&text("size"))).map(|()| json!({})),
        "picture/vsync" => match wish["on"].as_bool() {
            Some(on) => Loader::new(home).and_then(|loader| loader.set_vsync(on)).map(|()| json!({})),
            None => Err("That is not a choice.".into()),
        },
        "roster/choose" => Loader::new(home).and_then(|mut loader| loader.choose_roster(&text("id"))).map(|()| json!({})),
        "swap" => Loader::new(home).and_then(|mut loader| loader.swap_mods(&text("off"), &text("on"))).map(|()| json!({})),
        "sets" => Loader::new(home).and_then(|loader| loader.sets()).map(|all| json!({"sets": all})),
        "sets/save" => Loader::new(home).and_then(|loader| loader.save_set(&text("name"))).map(|()| json!({})),
        "sets/delete" => Loader::new(home).and_then(|loader| loader.delete_set(&text("name"))).map(|()| json!({})),
        "sets/use" => Loader::new(home).and_then(|mut loader| loader.use_set(&text("name"))).map(|missing| json!({"missing": missing})),
        "mods/share" => Loader::new(home).and_then(|loader| loader.share(&text("id"))).map(|(path, left)| {
            show(&["/select,", &path.display().to_string()].concat());
            json!({"path": path.display().to_string(), "left": left})
        }),
        "careers" => Loader::new(home).and_then(|loader| loader.careers()).map(|all| {
            let all: Vec<Value> = all.into_iter().map(|c| json!({"id": c.id, "label": c.label, "saved": c.saved, "points": c.points.as_ref().ok(), "problem": c.points.as_ref().err(), "keep": c.keep})).collect();
            json!({"careers": all, "ceiling": CEILING})
        }),
        "careers/keep" => match wish["on"].as_bool() {
            Some(on) => Loader::new(home).and_then(|loader| loader.keep_tokens(&text("id"), on)).map(|()| json!({})),
            None => Err("That is not a choice.".into()),
        },
        "fastballx/where" => Loader::new(home).map(|loader| json!({"folder": loader.config.fastballx.display().to_string(), "found": loader.config.fastballx.join("FastballX.exe").is_file()})),
        "fastballx/set" => choose_fastballx(home, Path::new(text("folder").trim().trim_matches('"'))).map(|()| json!({})),
        "fastballx/choose" => match dialog::folder("Choose the folder that FastballX.exe is in.") {
            Some(folder) => choose_fastballx(home, &folder).map(|()| json!({"chosen": true})),
            None => Ok(json!({"chosen": false})),
        },
        "careers/tokens" => match wish["amount"].as_u64() {
            Some(amount) => Loader::new(home).and_then(|mut loader| loader.add_tokens(&text("id"), u16::try_from(amount).unwrap_or(u16::MAX))).map(|now| json!({"points": now})),
            None => Err("Type a whole number of tokens, 1 or more.".into()),
        },
        "roster" => Loader::new(home).and_then(|loader| loader.roster_state()),
        "update/check" => Loader::new(home).and_then(|loader| loader.update_check()),
        "update/finish" => Loader::new(home).and_then(|mut loader| loader.update_finish()).map(|said| json!({"said": said})),
        "update/get" => Loader::new(home).and_then(|loader| loader.update_get()),
        "motions/get" => Loader::new(home).and_then(|mut loader| loader.motions_get()),
        "code/again" => Loader::new(home).and_then(|mut loader| loader.code_again()).map(|said| json!({"said": said})),
        "hold/missing" => Loader::new(home).map(|loader| json!({"files": loader.hold_missing().len()})),
        "hold/copy" => Loader::new(home).and_then(|loader| loader.hold_copy()).map(|files| json!({"files": files})),
        "manager/left" => Loader::new(home).and_then(|mut loader| loader.left_behind()).map(|said| json!({"said": said})),
        "manager/other" => Loader::new(home).map(|loader| loader.other_manager()),
        "manager/take" => Loader::new(home).and_then(|mut loader| loader.take_over()).map(|said| json!({"said": said})),
        "mods/retire" => Loader::new(home).and_then(|mut loader| loader.retire()).map(|said| json!({"said": said})),
        "roster/see" => Loader::new(home).and_then(|loader| loader.roster_see(&places(&wish))),
        "roster/add" => Loader::new(home).and_then(|mut loader| loader.roster_add(&places(&wish), &text("name"))),
        "roster/remove" => Loader::new(home).and_then(|mut loader| loader.roster_remove(&text("id"))).map(|name| json!({"name": name})),
        "roster/base" => Loader::new(home).and_then(|loader| loader.roster_base(&text("id"))).map(|()| json!({})),
        "roster/player" => man(&wish["man"]).and_then(|man| Loader::new(home)?.roster_player(&man)),
        "roster/name" => Loader::new(home).and_then(|loader| loader.roster_rename(&text("name"))).map(|name| json!({"name": name})),
        "roster/forget" => man(&wish["man"]).and_then(|man| Loader::new(home)?.roster_forget(&man)).map(|()| json!({})),
        "roster/edit" => man(&wish["man"]).and_then(|man| {
            let values = serde_json::from_value(wish["values"].clone()).map_err(|_| "Those are not values of a player.")?;
            Loader::new(home)?.roster_edit(&man, &values)
        }).map(|()| json!({})),
        "roster/trade" => man(&wish["a"]).and_then(|a| Loader::new(home)?.roster_trade(&a, &man(&wish["b"])?)).map(|()| json!({})),
        "roster/untrade" => Loader::new(home).and_then(|loader| loader.roster_untrade(wish["at"].as_u64().map_or(usize::MAX, |n| n as usize))).map(|()| json!({})),
        "roster/use" => Loader::new(home).and_then(|mut loader| loader.roster_use()).map(|notes| json!({"notes": notes})),
        "running/list" => Loader::new(home).and_then(|loader| loader.running_saves()).map(|all| json!({"saves": all})),
        "running/open" => Loader::new(home).and_then(|loader| loader.running_state(&text("id"))),
        "running/player" => Loader::new(home).and_then(|loader| loader.running_player(&text("id"), wish["row"].as_u64().map_or(usize::MAX, |n| n as usize))),
        "running/write" => serde_json::from_value::<Vec<Change>>(wish["changes"].clone()).map_err(|_| "Those are not values of players.".to_string())
            .and_then(|changes| Loader::new(home)?.running_write(&text("id"), &changes)).map(|()| json!({})),
        "running/undo" => Loader::new(home).and_then(|mut loader| loader.running_undo()).map(|()| json!({})),
        "music" => Loader::new(home).and_then(|loader| loader.music_state()),
        "music/pick" => serde_json::from_value::<Whose>(wish["whose"].clone()).map_err(|_| "That is nobody who can have a song.".to_string())
            .and_then(|whose| Loader::new(home)?.music_pick(whose, &text("role"), &serde_json::from_value::<Vec<String>>(wish["songs"].clone()).map_err(|_| "Those are not songs.")?)).map(|()| json!({})),
        "music/volume" => (if wish["whose"].is_null() { Ok(None) } else { serde_json::from_value::<Whose>(wish["whose"].clone()).map(Some).map_err(|_| "That is nobody who can have a song.".to_string()) })
            .and_then(|whose| Loader::new(home)?.music_volume(&text("kind"), whose.as_ref(), &text("song"), wish["db"].as_i64().and_then(|db| i32::try_from(db).ok()).unwrap_or(i32::MAX))).map(|()| json!({})),
        "music/start" => (if wish["whose"].is_null() { Ok(None) } else { serde_json::from_value::<Whose>(wish["whose"].clone()).map(Some).map_err(|_| "That is nobody who can have a song.".to_string()) })
            .and_then(|whose| Loader::new(home)?.music_start(&text("kind"), whose.as_ref(), &text("song"), wish["seconds"].as_f64().unwrap_or(-1.0))).map(|()| json!({})),
        "open" => open(home, &text("what")),
        _ => match what.strip_prefix("import?name=") {
            Some(_) if crate::added::is_roster(body) != Ok(false) => crate::added::is_roster(body).map(|_| json!({"roster": true})),
            Some(name) if !name.ends_with("&sure") && changes_program(body) => Ok(json!({"ask": true})),
            Some(name) => Loader::new(home).and_then(|mut loader| loader.import(&decoded(name.trim_end_matches("&sure")), body)).map(|id| json!({"id": id})),
            None => return None,
        },
    };
    Some(result)
}

/// The files and folders the player chose.
fn places(wish: &Value) -> Vec<std::path::PathBuf> { wish["paths"].as_array().into_iter().flatten().filter_map(Value::as_str).map(Into::into).collect() }

fn man(value: &Value) -> Res<Man> {
    serde_json::from_value(value.clone()).map_err(|_| "That is not a player.".into())
}

fn open(home: &Path, what: &str) -> Res<Value> {
    let folder = match what {
        "saves" | "originals" | "reports" => home.join(what),
        "songs" => home.join("music").join("songs"),
        _ => return Err("There is no such folder.".into()),
    };
    at(fs::create_dir_all(&folder), "make", &folder)?;
    show(&folder.display().to_string());
    Ok(json!({}))
}

fn show(what: &str) {
    use std::os::windows::process::CommandExt;
    let _ = Command::new("explorer.exe").raw_arg(if let Some(path) = what.strip_prefix("/select,") { format!("/select,\"{path}\"") } else { format!("\"{what}\"") }).spawn();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_holds_no_zip() {
        let home = std::env::temp_dir().join(format!("ps5-mods-{}-log", std::process::id()));
        fs::create_dir_all(&home).unwrap();
        let mut zip = b"PK\x03\x04Somebody's private text".to_vec();
        zip.resize(300, b'x');
        log(&home, "import?name=a%20b.zip", &zip, &Ok(json!({})));
        log(&home, "import?name=text.zip", b"PK only letters", &Ok(json!({})));
        log(&home, "switch", br#"{"id":"A","on":true}"#, &Ok(json!({})));
        let text = fs::read_to_string(home.join("manager.log")).unwrap();
        assert!(text.contains("import?name=a b.zip 300 bytes: done") && text.contains(r#"switch {"id":"A","on":true}: done"#), "{text}");
        assert!(!text.contains("PK") && !text.contains("private"), "{text}");
        let _ = fs::remove_dir_all(&home);
    }
}
