//! Adding a mod from a zip and removing one to the Recycle Bin (from the Switch manager's transfer.py). A zip is unpacked
//! only after every entry in it was checked; programs are not let in, and an added mod is never switched on.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::os::windows::ffi::OsStrExt;
use std::path::Path;

use serde_json::{Value, json};
use windows_sys::Win32::UI::Shell::{FO_DELETE, FOF_ALLOWUNDO, FOF_NOCONFIRMATION, FOF_NOERRORUI, FOF_SILENT, FOF_WANTNUKEWARNING, SHFILEOPSTRUCTW, SHFileOperationW};

use crate::zip::{self, Entry};
use crate::{Loader, Mode, Res, at, read_json, write_text};

const MAX_BYTES: u64 = 4 << 30;
const MAX_FILES: usize = 20000;
const JUNK: [&str; 3] = ["thumbs.db", "desktop.ini", ".ds_store"];
const PROGRAMS: [&str; 15] = ["exe", "dll", "bat", "cmd", "ps1", "py", "pyw", "vbs", "js", "msi", "com", "scr", "lnk", "prx", "sys"];
/// The names of mods that came from a zip.
const ADDED: &str = "added.json";

pub(crate) fn is_junk(name: &str) -> bool {
    let mut parts = name.trim_end_matches('/').split('/');
    parts.clone().next() == Some("__MACOSX") || parts.next_back().is_some_and(|last| JUNK.contains(&last.to_lowercase().as_str()))
}

/// Whether Windows keeps this name for a device.
pub(crate) fn device(p: &str) -> bool {
    let stem = p.split('.').next().unwrap_or("").trim_end().to_lowercase();
    let numbered = |s: &str| stem.strip_prefix(s).is_some_and(|n| n.chars().count() == 1 && "0123456789¹²³".contains(n));
    ["con", "prn", "aux", "nul", "conin$", "conout$"].contains(&stem.as_str()) || numbered("com") || numbered("lpt")
}

/// Why an entry must not be unpacked; None when it is safe.
pub(crate) fn problem(entry: &Entry, seen: &mut BTreeSet<String>) -> Option<&'static str> {
    let name = entry.name.as_str();
    if name.contains('\\') {
        return Some("a backslash in its path");
    }
    if name.contains(':') {
        return Some("a drive letter or stream name");
    }
    if name.starts_with('/') {
        return Some("an absolute path");
    }
    if name.contains(|c: char| "<>\"|?*".contains(c) || c < ' ') {
        return Some("a character Windows does not allow");
    }
    let path = name.strip_suffix('/').unwrap_or(name);
    if path.split('/').any(|p| ["", ".", ".."].contains(&p)) {
        return Some("an empty, . or .. part in its path");
    }
    if path.split('/').any(|p| p.ends_with(['.', ' '])) {
        return Some("a name ending in a dot or space");
    }
    if path.split('/').any(device) {
        return Some("a Windows device name");
    }
    if entry.attributes >> 16 & 0o170_000 == 0o120_000 {
        return Some("a symbolic link");
    }
    if entry.flags & 1 == 1 {
        return Some("it is encrypted");
    }
    (!seen.insert(path.to_lowercase())).then_some("a second entry with the same name")
}

pub(crate) fn check(entries: &[Entry]) -> Res<()> {
    let (mut seen, mut total, mut count) = (BTreeSet::new(), 0, 0);
    for entry in entries {
        if let Some(why) = problem(entry, &mut seen) {
            return Err(format!("This zip holds an unsafe entry \"{}\" ({why}), so nothing was added.", entry.name));
        }
        if entry.is_folder() {
            continue;
        }
        let end = Path::new(&entry.name).extension().map(|e| e.to_string_lossy().to_lowercase()).unwrap_or_default();
        if PROGRAMS.contains(&end.as_str()) {
            return Err(format!("This zip holds a program (\"{}\"); mods may only hold data, so nothing was added.", entry.name));
        }
        total += entry.size;
        count += 1;
    }
    if count > MAX_FILES {
        return Err(format!("This zip holds {count} files; the limit is {MAX_FILES}."));
    }
    if total > MAX_BYTES {
        return Err("This zip would unpack to more than 4 GiB, so it was not added.".into());
    }
    Ok(())
}

/// None when mod.json is at the top; the one top folder's name when it holds mod.json.
fn top_folder(files: &[&Entry]) -> Res<Option<String>> {
    if files.iter().any(|e| e.name == "mod.json") {
        return Ok(None);
    }
    let tops: BTreeSet<&str> = files.iter().map(|e| e.name.split('/').next().unwrap_or("")).collect();
    match tops.first() {
        Some(top) if tops.len() == 1 && files.iter().any(|e| e.name == format!("{top}/mod.json")) => Ok(Some(top.to_string())),
        _ => Err("This zip has no mod.json, so it is not a mod.".into()),
    }
}

/// Whether the mod in this zip changes the game's program: the player is asked before it is added.
pub fn changes_program(data: &[u8]) -> bool {
    let code = |e: &Entry| e.name.rsplit('/').next().is_some_and(|last| last.eq_ignore_ascii_case("code.json"));
    zip::entries(data).is_ok_and(|all| all.iter().any(code))
}

pub(crate) fn recycle(path: &Path) -> Res<()> {
    let from: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect(); // the list ends with two zeros
    // SAFETY: a struct of plain numbers and pointers, for which all zeros is valid.
    let mut job: SHFILEOPSTRUCTW = unsafe { std::mem::zeroed() };
    job.wFunc = FO_DELETE;
    job.pFrom = from.as_ptr();
    // it asks only when Windows would delete the folder for good, because it is too big for the bin
    job.fFlags = (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI | FOF_WANTNUKEWARNING) as _;
    // SAFETY: `job` and the text it points to live until the call returns.
    let code = unsafe { SHFileOperationW(&raw mut job) };
    if code != 0 || job.fAnyOperationsAborted != 0 {
        return Err(format!("Windows could not move {} to the Recycle Bin (code {code}); close anything using it, then try again.", path.display()));
    }
    Ok(())
}

impl Loader {
    fn added(&self) -> BTreeMap<String, bool> {
        read_json(&self.home.join(ADDED)).unwrap_or_default()
    }

    /// Whether the player added this mod from a zip.
    pub fn was_added(&self, name: &str) -> bool {
        self.added().contains_key(name)
    }

    pub(crate) fn note_added(&self, name: &str, there: bool) -> Res<()> {
        let mut all = self.added();
        if there { all.insert(name.into(), true); } else if all.remove(name).is_none() { return Ok(()) }
        write_text(&self.home.join(ADDED), &json!(all).to_string())
    }

    /// Unpacks the mod in a zip into the mods folder and returns the name of its folder. After an error nothing is left.
    pub fn import(&mut self, file: &str, data: &[u8]) -> Res<String> {
        let bad = |e: String| format!("{file} is not a usable zip ({e}).");
        let entries: Vec<Entry> = zip::entries(data).map_err(bad)?.into_iter().filter(|e| !is_junk(&e.name)).collect();
        check(&entries)?;
        let files: Vec<&Entry> = entries.iter().filter(|e| !e.is_folder()).collect();
        let top = top_folder(&files)?;
        let stem = if file.to_lowercase().ends_with(".zip") { &file[..file.len() - 4] } else { file };
        let base = top.as_deref().unwrap_or(stem).trim().trim_end_matches(['.', ' ']);
        if base.is_empty() || base.starts_with('.') || base.contains(|c: char| "<>\"|?*:/\\".contains(c) || c < ' ') {
            return Err(format!("\"{base}\" cannot be the name of a mod's folder. Rename the zip, then try again."));
        }
        let mods = self.home.join("mods");
        // a name an earlier mod had may still be noted in state.json
        let taken = |name: &str| mods.join(name).exists() || self.state.installed.keys().any(|k| k.eq_ignore_ascii_case(name));
        let mut name = base.to_string();
        for n in 2.. {
            if !taken(&name) { break }
            name = format!("{base} ({n})");
        }
        let part = String::from(".import"); // no mod.json directly in it, so it is no mod
        let temp = mods.join(&part);
        if temp.exists() {
            at(fs::remove_dir_all(&temp), "clear", &temp)?;
        }
        let result = self.unpack(data, &files, top.is_some(), &temp.join(&name), &format!("{part}/{name}")).map_err(|e| e.replace(&format!("{part}/"), ""));
        let result = result.and_then(|()| {
            self.note_added(&name, true)?; // before it is in the mods folder: never someone else's mod without the note
            at(fs::rename(temp.join(&name), mods.join(&name)), "write", &mods.join(&name)).inspect_err(|_| drop(self.note_added(&name, false)))
        });
        let _ = fs::remove_dir_all(&temp);
        result.map(|()| name)
    }

    fn unpack(&self, data: &[u8], files: &[&Entry], inside: bool, folder: &Path, id: &str) -> Res<()> {
        for entry in files {
            let rel = if inside { entry.name.split_once('/').map_or("", |(_, rest)| rest) } else { &entry.name };
            let target = folder.join(rel);
            if let Some(parent) = target.parent() {
                at(fs::create_dir_all(parent), "make", parent)?;
            }
            let bytes = zip::open(data, entry).map_err(|e| format!("This zip is not usable ({e}), so nothing was added."))?;
            at(fs::write(&target, bytes), "write", &target)?;
        }
        let bad = |e: String| format!("This zip's mod cannot be used: {e}");
        let doc: Value = read_json(&folder.join("mod.json")).map_err(bad)?;
        if doc.get("parts").is_some() || folder.join("native").exists() {
            return Err("This mod runs a program of its own, so it can't be added from a zip.".into());
        }
        // the same checks as before switching it on
        self.info(id).and_then(|_| self.files(id)).map_err(bad)?;
        // whether such a mod is on is read from the game itself: a second copy would be on at once, and off with the first
        if matches!(self.mode(id), Ok(Mode::On | Mode::Partly)) {
            return Err("What this mod changes is already in the game, from another of your mods, so it was not added. To replace that one, switch it off first.".into());
        }
        Ok(())
    }

    /// Sends a mod that is off to the Recycle Bin and returns its name.
    pub fn remove_mod(&mut self, name: &str) -> Res<String> {
        if !self.mods()?.iter().any(|m| m == name) {
            return Err("There is no such mod to remove.".into());
        }
        let shown = self.info(name).map_or(name.to_string(), |info| info.name);
        let mode = self.mode(name).map_err(|e| format!("Cannot tell whether {shown} is still in the game ({e}); fix that first, then remove it."))?;
        if mode == Mode::Foreign {
            return Err(format!("Something else has changed the places {shown} uses, so it is not certain that it is out of the game. It was not removed."));
        }
        if mode != Mode::Off || self.state.writing.as_deref() == Some(name) {
            return Err(format!("{shown} is switched on; turn it off first, then remove it."));
        }
        if self.state.installed.contains_key(name) {
            self.uninstall(name)?; // its files are the originals already; this forgets the note
        }
        let makes = self.info(name).ok().and_then(|info| info.makes);
        recycle(&self.home.join("mods").join(name))?;
        if let Some(kind) = makes { self.forget_made(&kind); }
        self.note_added(name, false)?;
        Ok(shown)
    }
}
