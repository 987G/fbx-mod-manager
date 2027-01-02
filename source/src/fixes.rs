//! GAME FIXES: small mistakes of the game itself, mended by default. They are part of this program and no mods: one switch in
//! SETTINGS. The bytes are written by the same code as those of code mods (code.rs), when PLAY is pressed or the switch is.

use serde::Serialize;

use crate::{Loader, Mode, Res, code};

const KEY: &str = "game_fixes";
/// The mod this was before. A folder of it is no entry of the list any more.
const OLD: &str = "Bug Fixes";

struct Fix {
    text: &'static str,
    code: &'static str,
}

/// What one notices, one sentence each.
const FIXES: [Fix; 1] = [Fix {
    text: "The crowd and the announcers are no longer silent for the rest of the game after a Road to the Show debut.",
    code: include_str!("fixes/debut_sound.json"),
}];

/// For the page.
#[derive(Serialize)]
pub struct Shown {
    pub on: bool,
    pub fixes: Vec<&'static str>,
    /// What to know about it now, or nothing.
    pub note: String,
}

fn places() -> Res<Vec<code::Place>> {
    let mut all = Vec::new();
    for fix in &FIXES { all.extend(code::parse(fix.code, "a game fix")?) }
    Ok(all)
}

/// Whether this folder was a mod that is a fix now.
pub(crate) fn is_old(name: &str) -> bool { name.eq_ignore_ascii_case(OLD) }

impl Loader {
    /// The mods that are no entries of the list: rosters inside another mod, and what is a setting now.
    pub fn hidden(&self) -> Res<std::collections::BTreeSet<String>> {
        let mut out = self.absorbed()?;
        out.extend(self.mods()?.into_iter().filter(|name| is_old(name) || crate::picture::is_old(name) || self.is_along(name)));
        Ok(out)
    }

    /// The player's choice. Before there is one: on, but whoever had the old mod switched off keeps it off.
    pub(crate) fn fixes_wanted(&self) -> Res<bool> {
        if let Some(on) = self.setting(KEY) { return Ok(on) }
        let had = self.mods()?.iter().any(|name| is_old(name));
        Ok(!had || code::mode(&self.program(), &places()?)? != Mode::Off)
    }

    pub fn fixes(&self) -> Res<Shown> {
        let on = self.fixes_wanted()?;
        let note = match code::mode(&self.program(), &places()?)? {
            Mode::Foreign => "This version of the game or of FastballX holds something else there, so it is left alone.",
            Mode::Off if on => "They go in when you press PLAY.",
            _ => "",
        };
        Ok(Shown { on, fixes: FIXES.iter().map(|fix| fix.text).collect(), note: note.into() })
    }

    /// Makes the game's program as it is wanted. Without a built program there is nothing to do yet.
    pub(crate) fn put_fixes(&self, on: bool) -> Res<()> {
        let places = places()?;
        let now = code::mode(&self.program(), &places)?;
        if now == Mode::Foreign && !on { return Ok(()) } // none of ours is in
        if now == if on { Mode::On } else { Mode::Off } { return Ok(()) }
        let held = self.hold_game_closed()?;
        code::switch(&self.program(), &self.home.join("originals").join("program"), self.game().ok().as_deref(), held, &places, on).map(|_| ())
    }

    pub fn set_fixes(&mut self, on: bool) -> Res<()> {
        if self.program().join("mlb26.exe").is_file() && code::mode(&self.program(), &places()?)? != Mode::Foreign {
            self.put_fixes(on)?;
        }
        self.set_setting(KEY, on)
    }

    /// Before PLAY. A game this does not fit is started all the same.
    pub(crate) fn fixes_before_start(&self) {
        if let Err(e) = self.fixes_wanted().and_then(|on| self.put_fixes(on)) {
            crate::report::note(&self.home, &format!("game fixes: {e}"));
        }
    }

    /// For the problem report.
    pub(crate) fn fixes_line(&self) -> String {
        let word = |mode| match mode { Mode::On => "in the game", Mode::Off => "not in the game", Mode::Partly => "partly in the game", Mode::Foreign => "something else is there" };
        let now = places().and_then(|p| code::mode(&self.program(), &p)).map_or_else(|e| e, |mode| word(mode).into());
        format!("Game fixes: {}, {now}", if self.fixes_wanted().unwrap_or(true) { "on" } else { "off" })
    }
}
