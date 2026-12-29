//! Copies of the player's saves. Putting one back is left to the player (saves\README.txt says how).

use std::fs;
use std::path::Path;

use windows_sys::Win32::Foundation::SYSTEMTIME;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;

use crate::{Res, at, copy_beside, sum};

/// The kinds of copies, as their folders are called after the date. Any other is one before a new version of a mod.
pub const BY_HAND: &str = "by hand";
pub const OTHER_MODS: &str = "before the first game with other mods";
pub const RESTORE: &str = "before a backup was put back";
pub const TOKENS: &str = "before tokens were added";
pub const PLAYERS: &str = "before players in a save were changed";
/// The name a copy has until it is whole; what a power cut leaves of it is cleared away the next time.
const UNFINISHED: &str = "unfinished.ps5mod-new";
const README: &str = "These folders are copies of your saves. FBX Mod Manager deletes older ones it made by itself, never those you made with BACK UP NOW.\r\n\
    To go back to one: close the game, open FastballX's folder, then \"game\", and rename the folder \"_sd\" there to \"_sd-old\".\r\n\
    Copy the folder you want from here to that place and rename the copy to \"_sd\".\r\n";

/// Year-month-day-hour and minute on this PC's clock.
fn now() -> String {
    let mut t = SYSTEMTIME::default();
    // SAFETY: the call only fills in the struct it is given.
    unsafe { GetLocalTime(&raw mut t) };
    format!("{:04}-{:02}-{:02}-{:02}{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute)
}

/// Copies a folder with everything in it and checks every file. Returns how many files it has.
pub(crate) fn copy_folder(from: &Path, to: &Path) -> Res<usize> {
    at(fs::create_dir_all(to), "make", to)?;
    let mut count = 0;
    for entry in at(fs::read_dir(from), "read", from)? {
        let source = at(entry, "read", from)?.path();
        let target = to.join(source.file_name().unwrap_or_default());
        if source.is_dir() {
            count += copy_folder(&source, &target)?;
        } else {
            let part = copy_beside(&source, &target, &sum(&source)?)?;
            at(fs::rename(&part, &target), "write", &target)?;
            count += 1;
        }
    }
    Ok(count)
}

/// Copies the saves into a new folder below `folder` and returns its name. None: there are no saves yet.
pub fn copy(saves: &Path, folder: &Path, label: &str) -> Res<Option<String>> {
    if !saves.is_dir() {
        return Ok(None);
    }
    let part = folder.join(UNFINISHED);
    if part.exists() {
        at(fs::remove_dir_all(&part), "clear", &part)?;
    }
    let make = || -> Res<Option<String>> {
        if copy_folder(saves, &part)? == 0 {
            at(fs::remove_dir_all(&part), "clear", &part)?;
            return Ok(None);
        }
        let first = format!("{} {label}", now());
        let mut name = first.clone();
        for n in 2.. {
            if !folder.join(&name).exists() {
                break;
            }
            name = format!("{first} ({n})");
        }
        at(fs::rename(&part, folder.join(&name)), "write", &folder.join(&name))?;
        Ok(Some(name))
    };
    let made = make().inspect_err(|_| drop(fs::remove_dir_all(&part)))?;
    let readme = folder.join("README.txt");
    let old = fs::read_to_string(&readme).is_ok_and(|text| text != README && text.starts_with("These folders are copies of your saves. FBX Mod Manager"));
    if made.is_some() && (old || !readme.exists()) {
        let _ = fs::write(&readme, README); // the copy counts, not the text beside it
    }
    Ok(made)
}

/// How many copies of this kind stay; None: all, because the player made them.
fn kept(name: &str) -> (&'static str, Option<usize>) {
    match name.split_once(' ').map_or("", |(_, why)| why) {
        why if why.starts_with(BY_HAND) => (BY_HAND, None),
        why if why.starts_with(OTHER_MODS) => (OTHER_MODS, Some(3)),
        why if why.starts_with(RESTORE) => (RESTORE, Some(3)),
        why if why.starts_with(TOKENS) => (TOKENS, Some(3)),
        why if why.starts_with(PLAYERS) => (PLAYERS, Some(5)),
        _ => ("", Some(5)),
    }
}

/// Deletes the oldest of the copies this program made (`made`, oldest first), each kind for itself, and returns those
/// still there. `spare` is not deleted this time.
pub fn keep_newest(folder: &Path, made: &[String], spare: Option<&str>) -> Vec<String> {
    // the names come from state.json: only plain folder names in here are ours to delete
    let plain = |name: &&String| !name.is_empty() && !name.contains(['/', '\\', ':']) && !name.starts_with('.');
    let there: Vec<&String> = made.iter().filter(plain).filter(|name| folder.join(name).is_dir()).collect();
    let extra = |at: usize| {
        let (kind, most) = kept(there[at]);
        most.is_some_and(|most| there[at + 1..].iter().filter(|name| kept(name).0 == kind).count() >= most)
    };
    let gone = |at: usize| extra(at) && spare != Some(there[at].as_str()) && fs::remove_dir_all(folder.join(there[at])).is_ok();
    (0..there.len()).filter(|at| !gone(*at)).map(|at| there[at].clone()).collect()
}
