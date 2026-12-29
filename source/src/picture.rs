//! SETTINGS > PICTURE: the size the game is drawn in, which FastballX keeps in its launcher.ini, and V-Sync, a switch
//! FastballX is started with. V-Sync was a mod before.

use std::collections::BTreeMap;
use std::fs;
use std::path::PathBuf;

use serde::Serialize;

use crate::{Loader, Mode, Res, write_text};

/// The sizes FastballX knows. Without the line in its file it takes the first.
const SIZES: [&str; 4] = ["1080", "1440", "1800", "2160"];
const LINE: &str = "resolution";
const KEY: &str = "vsync";
/// The mod this was before. A folder of it is no entry of the list any more.
const OLD: &str = "V-Sync";
const SWITCH: (&str, &str) = ("KYTY_GPU_PRESENT_MODE", "Fifo");

/// For the page.
#[derive(Serialize)]
pub struct Shown {
    /// What stands in FastballX's file, or what it takes without the line. None: its folder has to be chosen first.
    pub resolution: Option<String>,
    pub vsync: bool,
}

/// Whether this folder was the mod that is a setting now.
pub(crate) fn is_old(name: &str) -> bool { name.eq_ignore_ascii_case(OLD) }

fn key(line: &str) -> Option<(&str, &str)> {
    line.trim_start_matches('\u{feff}').split_once('=').filter(|(key, _)| key.trim() == LINE)
}

fn found(text: &str) -> Option<&str> {
    text.lines().find_map(key).map(|(_, value)| value.trim())
}

/// The same text with this size; nothing else in it changes.
fn with(text: &str, size: &str) -> String {
    let mut done = false;
    let mut out: String = text.split_inclusive('\n').map(|line| match key(line) {
        Some((_, value)) if !done => {
            done = true;
            let end = &value[value.trim_end_matches(['\r', '\n']).len()..];
            format!("{}{size}{end}", &line[..line.len() - value.len()])
        }
        _ => line.to_string(),
    }).collect();
    if !done {
        let end = if text.contains("\r\n") || !text.contains('\n') { "\r\n" } else { "\n" };
        if !out.is_empty() && !out.ends_with('\n') { out.push_str(end); }
        out.push_str(&format!("{LINE}={size}{end}"));
    }
    out
}

impl Loader {
    fn launcher_ini(&self) -> PathBuf {
        self.config.fastballx.join("launcher.ini")
    }

    pub fn picture(&self) -> Res<Shown> {
        let text = fs::read_to_string(self.launcher_ini()).ok();
        Ok(Shown { resolution: text.map(|text| found(&text).unwrap_or(SIZES[0]).to_string()), vsync: self.vsync()? })
    }

    pub fn set_resolution(&self, size: &str) -> Res<()> {
        if !SIZES.contains(&size) {
            return Err("FastballX does not have that resolution.".into());
        }
        let path = self.launcher_ini();
        if !path.is_file() {
            return Err("Choose the folder of FastballX first.".into());
        }
        let _game = self.hold_game_closed()?;
        // it holds the old values and would write them back
        let _fastballx = self.hold_fastballx_closed().map_err(|_| "Close FastballX first, then choose again.")?;
        let cannot = |e: &dyn std::fmt::Display| format!("FastballX's settings could not be changed: {e}. Nothing was changed.");
        if fs::metadata(&path).map_err(|e| cannot(&e))?.permissions().readonly() {
            return Err(cannot(&format!("{} is read-only", path.display())));
        }
        let text = fs::read_to_string(&path).map_err(|e| cannot(&e))?;
        if found(&text) == Some(size) {
            return Ok(());
        }
        write_text(&path, &with(&text, size)).map_err(|e| cannot(&e))
    }

    /// The player's choice. Before there is one: as the old mod was switched, and off without it.
    pub(crate) fn vsync(&self) -> Res<bool> {
        if let Some(on) = self.setting(KEY) { return Ok(on) }
        Ok(self.state.installed.keys().any(|name| is_old(name)))
    }

    pub fn set_vsync(&self, on: bool) -> Res<()> {
        if on {
            for name in self.mods()?.into_iter().filter(|name| !is_old(name)) {
                let sets = self.info(&name).is_ok_and(|info| info.env.contains_key(SWITCH.0));
                if sets && self.mode(&name)? != Mode::Off {
                    return Err(format!("{name} sets the same switch. Turn off {name} first."));
                }
            }
        }
        self.set_setting(KEY, on)
    }

    /// Before PLAY: from now on it no longer hangs on the old mod's folder.
    pub(crate) fn keep_vsync(&self) -> Res<()> {
        if self.setting(KEY).is_none() && self.vsync()? { self.set_setting(KEY, true) } else { Ok(()) }
    }

    /// Whether V-Sync is on and a mod with these switches would set it too.
    pub(crate) fn vsync_rival(&self, env: &BTreeMap<String, String>) -> Res<bool> {
        Ok(env.contains_key(SWITCH.0) && self.vsync()?)
    }

    pub(crate) fn add_vsync(&self, env: &mut BTreeMap<String, String>) -> Res<()> {
        if self.vsync()? { env.insert(SWITCH.0.into(), SWITCH.1.into()); }
        Ok(())
    }

    /// For the problem report.
    pub(crate) fn picture_line(&self) -> String {
        let shown = self.picture().ok();
        let size = shown.as_ref().and_then(|s| s.resolution.as_deref()).unwrap_or("unknown");
        format!("Picture: resolution {size}, V-Sync {}", if shown.as_ref().is_some_and(|s| s.vsync) { "on" } else { "off" })
    }
}

#[cfg(test)]
mod tests {
    use super::{found, with};

    #[test]
    fn one_line_and_nothing_else() {
        for (before, after) in [
            ("# c = d\r\ngame_folder=C:\\a = b\r\nresolution=2160\r\nx=1\r\n", "# c = d\r\ngame_folder=C:\\a = b\r\nresolution=1440\r\nx=1\r\n"),
            ("a=1\nresolution = 1080 \nb=2", "a=1\nresolution =1440\nb=2"),
            ("\u{feff}resolution=1080\r\na=1", "\u{feff}resolution=1440\r\na=1"),
            ("a=1\r\nresolution=1080", "a=1\r\nresolution=1440"),
            ("resolution=\r\n", "resolution=1440\r\n"),
            ("resolution=5\nresolution=6\n", "resolution=1440\nresolution=6\n"),
            ("a=1\r\n", "a=1\r\nresolution=1440\r\n"),
            ("a=1\n", "a=1\nresolution=1440\n"),
            ("a=1", "a=1\r\nresolution=1440\r\n"),
            ("", "resolution=1440\r\n"),
            ("#resolution=1080\nmy_resolution=7\n", "#resolution=1080\nmy_resolution=7\nresolution=1440\n"),
        ] {
            assert_eq!(with(before, "1440"), after);
            assert_eq!(found(after), Some("1440"));
        }
    }
}
