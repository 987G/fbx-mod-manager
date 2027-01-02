//! Real Baseball Overhaul was called Simulation++ until 0.6.13, and so was its folder, by which switches, sets and notes know
//! it. At the start of a newer manager the folder and all notes get the new name. The packages still bring the old folder: the
//! managers up to 0.6.13 take none without it.

use std::fs;
use std::path::Path;

use serde_json::Value;

use crate::sets::Set;
use crate::{Res, at, import, read_json, write_text};

pub const NOW: &str = "Real Baseball Overhaul";
pub const OLD: &str = "Simulation++";
/// The first version that knows the new name.
pub(crate) const SINCE: [u32; 3] = [0, 7, 0];
/// Where the name of a mod's folder is written down.
const NOTES: [&str; 7] = ["state.json", "sets.json", "saves-met.json", "apart.json", "added.json", "update/was.json", "update/fresh.json"];

pub fn is(name: &str) -> bool { name == NOW || name == OLD }

/// A text as the player sees it: never with the old name, also in capitals. For the eye only, never for a folder or a note.
pub fn shown(text: &str) -> std::borrow::Cow<'_, str> {
    if text.contains(OLD) || text.contains("SIMULATION++") { text.replace(OLD, NOW).replace("SIMULATION++", "REAL BASEBALL OVERHAUL").into() } else { text.into() }
}

/// Every key and every text that is exactly this name. Returns whether there was one.
fn swap(value: &mut Value, from: &str, to: &str) -> bool {
    match value {
        Value::String(text) if text == from => { *text = to.into(); true }
        Value::Array(all) => all.iter_mut().fold(false, |any, v| swap(v, from, to) | any),
        Value::Object(all) => {
            let mut any = all.values_mut().fold(false, |any, v| swap(v, from, to) | any);
            if let Some(v) = all.remove(from) {
                if !all.contains_key(to) { all.insert(to.into(), v); }
                any = true;
            }
            any
        }
        _ => false,
    }
}

/// Each step by itself can be repeated: what was cut off goes on at the next start.
pub(crate) fn change(home: &Path, from: &str, to: &str) -> Res<()> {
    let (a, b) = (home.join("mods").join(from), home.join("mods").join(to));
    if a.join("mod.json").is_file() {
        // both: a newer version was unzipped over this folder. It takes the older one's place, as it always did
        if b.exists() { import::recycle(&b)?; }
        at(fs::rename(&a, &b), "rename", &a)?;
    }
    let (a, b) = (home.join("update/new/mods").join(from), home.join("update/new/mods").join(to));
    if a.is_dir() {
        if b.exists() { at(fs::remove_dir_all(&b), "clear", &b)?; }
        at(fs::rename(&a, &b), "rename", &a)?;
    }
    for name in NOTES {
        let path = home.join(name);
        if !path.is_file() { continue }
        let mut doc: Value = read_json(&path)?;
        if swap(&mut doc, from, to) { write_text(&path, &serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?)?; }
    }
    Ok(())
}

/// Whether this folder keeps the old name: a version of ours that is not public, which other tools put in by that name.
fn keeps(home: &Path) -> bool {
    read_json::<Value>(&home.join("mods").join(OLD).join("mod.json")).is_ok_and(|doc| doc["version"].as_str().is_some_and(|v| v.starts_with("0.0.")))
}

/// At every start, before anything else looks at the mods.
pub fn settle(home: &Path) -> Res<()> { if keeps(home) { Ok(()) } else { change(home, OLD, NOW) } }

/// Another manager's switches, with the names of this one.
pub(crate) fn known_here(home: &Path, mut set: Set) -> Set {
    if keeps(home) { return set }
    if let Some(on) = set.mods.remove(OLD) { set.mods.insert(NOW.into(), on); }
    if let Some(parts) = set.parts.remove(OLD) { set.parts.insert(NOW.into(), parts); }
    set
}
