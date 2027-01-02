//! Many mods at once: all on, all off, the game back to how it was, two that clash swapped, and sets of mods the player
//! saves under a name. Every step is the loader's own switch with its checks; when one fails, all of them are taken back.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::json;

use crate::{code, data};
use crate::{Loader, Mode, Res, read_json, sum, write_text};

const FILE: &str = "sets.json";
/// Mod or part -> on.
type Switches = BTreeMap<String, bool>;

/// Which mods are on, and which parts of the mods made of parts.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
pub struct Set {
    pub mods: Switches,
    #[serde(default)]
    pub parts: BTreeMap<String, Switches>,
    /// The roster that is picked inside a mod with parts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub roster: Option<String>,
    /// The game fixes. A set from before them may name the old mod instead.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fixes: Option<bool>,
}

impl Loader {
    /// How everything is switched now. A mod that something else has changed is not in it.
    pub(crate) fn as_now(&self) -> Res<Set> {
        let mut now = Set { roster: self.roster_picked(), fixes: Some(self.fixes_wanted()?), ..Set::default() };
        let inside = self.hidden()?;
        for name in self.mods()?.into_iter().filter(|name| !inside.contains(name)) {
            match self.mode(&name) {
                Ok(Mode::Foreign) | Err(_) => continue, // left alone, as is a broken mod
                Ok(mode) => now.mods.insert(name.clone(), mode != Mode::Off),
            };
            if let Ok(Some((_, parts))) = self.show_parts(&name) {
                now.parts.insert(name, parts.into_iter().filter(|p| p.part.ready).map(|p| (p.part.id, p.on)).collect());
            }
        }
        Ok(now)
    }

    pub(crate) fn go(&mut self, to: &Set) -> Res<usize> {
        let now = self.as_now()?;
        let mut count = 0;
        // off first: what comes on may need the room
        for on in [false, true] {
            if on {
                for (name, wanted) in &to.parts {
                    let Some(have) = now.parts.get(name) else { continue };
                    let change: Switches = wanted.iter().filter(|(id, on)| have.get(*id).is_some_and(|was| was != *on)).map(|(id, on)| (id.clone(), *on)).collect();
                    if !change.is_empty() {
                        self.set_parts(name, &change)?;
                    }
                }
            }
            for (name, _) in to.mods.iter().filter(|(_, wish)| **wish == on) {
                let mode = match self.mode(name) {
                    Ok(mode) if now.mods.contains_key(name) => mode,
                    _ => continue,
                };
                if on && mode != Mode::On {
                    if mode == Mode::Partly { self.uninstall(name)?; }
                    self.install(name)?;
                    count += 1;
                } else if !on && mode != Mode::Off {
                    self.uninstall(name)?;
                    count += 1;
                }
            }
        }
        if let Some(id) = to.roster.as_ref().filter(|id| self.roster_picked().as_ref() != Some(*id)) {
            self.choose_roster(id)?;
        }
        self.settle_roster()?;
        if let Some(on) = to.fixes.filter(|on| self.fixes_wanted() != Ok(*on)) {
            self.set_fixes(on)?;
        }
        Ok(count)
    }

    /// Switches everything as in `to`, or nothing. Returns how many mods were switched.
    fn reach(&mut self, to: &Set) -> Res<usize> {
        drop(self.hold_game_closed()?);
        let _ = self.code_again(); // what a repair of FastballX took out belongs to "before"
        let before = self.as_now()?;
        let count = self.go(to).map_err(|e| match self.go(&before) {
            Ok(_) => format!("{e} Your mods are switched as they were before."),
            Err(_) => format!("{e} Look at the switches again before you play."),
        })?;
        self.forget_code(|name| to.mods.get(name) == Some(&false))?;
        Ok(count)
    }

    /// Whether two mods can never be on together. A broken mod cannot be judged.
    fn clash(&self, a: &str, b: &str) -> bool {
        let files = |name: &str| self.files(name).unwrap_or_default().into_keys().collect::<BTreeSet<_>>();
        let places = |name: &str| self.data(name).unwrap_or_default();
        let env = |name: &str| self.info(name).map(|info| info.env).unwrap_or_default();
        let inside = |places: &[data::Place], files: &BTreeSet<String>| data::files(places).iter().any(|f| files.contains(f));
        let (fa, fb, da, db) = (files(a), files(b), places(a), places(b));
        !fa.is_disjoint(&fb) || inside(&da, &fb) || inside(&db, &fa) || data::overlap(&da, &db)
            || code::overlap(&self.code(a).unwrap_or_default(), &self.code(b).unwrap_or_default())
            || env(a).keys().any(|key| env(b).contains_key(key)) || self.same_work(a, b)
    }

    /// Switches every mod on that can be. Mods that are off and clash with each other stay off: which one is the player's
    /// choice. Returns how many came on, and why others did not.
    pub fn all_on(&mut self) -> Res<(usize, Vec<String>)> {
        drop(self.hold_game_closed()?);
        self.set_fixes(true)?;
        let (mut count, mut refused, mut off, mut on) = (0, Vec::new(), Vec::new(), Vec::new());
        let inside = self.hidden()?;
        for name in self.mods()?.into_iter().filter(|name| !inside.contains(name)) {
            if self.mode(&name).unwrap_or(Mode::Off) == Mode::Off { off.push(name) } else { on.push(name) }
        }
        let (stuck, mut open): (Vec<String>, Vec<String>) = off.into_iter().partition(|name| on.iter().any(|other| self.clash(name, other)));
        while let Some(first) = open.first().cloned() {
            // everything that clashes with this one, or with one of those
            let mut group = vec![open.remove(0)];
            let mut at = 0;
            while at < group.len() {
                let (with, rest) = open.into_iter().partition(|name| self.clash(&group[at], name));
                group.extend::<Vec<String>>(with);
                open = rest;
                at += 1;
            }
            if group.len() == 1 {
                match self.install(&first) {
                    Ok(_) => count += 1,
                    Err(e) => refused.push(format!("{first} stayed off: {e}")),
                }
                continue;
            }
            let last = group.pop().unwrap_or_default();
            let each = group.iter().all(|a| self.clash(a, &last) && group.iter().all(|b| a == b || self.clash(a, b)));
            refused.push(format!("{} and {last} can't {}", group.join(", "), if each { "be on together. Pick one." } else { "all be on together. Switch on the ones you want." }));
        }
        for name in stuck {
            match self.install(&name) {
                Ok(_) => count += 1,
                Err(e) => refused.push(format!("{name} stayed off: {e}")),
            }
        }
        Ok((count, refused))
    }

    /// Switches every mod off. Returns how many went off, and which were left alone because something else changed them.
    pub fn all_off(&mut self) -> Res<(usize, Vec<String>)> {
        let now = self.as_now()?;
        let inside = self.hidden()?;
        let left = self.mods()?.into_iter().filter(|name| !now.mods.contains_key(name) && !inside.contains(name)).collect();
        let to = Set { mods: now.mods.keys().map(|name| (name.clone(), false)).collect(), fixes: Some(false), ..Set::default() }; // the game as it was made
        let count = self.reach(&to)?;
        self.forget_code(|_| true)?;
        // a roster that a version without the choice left behind: its mod is off, so nothing above took it out
        if let Some((name, _)) = self.roster_owner()? && !self.rosters_on(&name)?.is_empty() { self.put_roster(&name, None)?; }
        self.along_sweep()?;
        self.sweep()?;
        if self.orphan() { self.clear_orphan()?; }
        let _ = self.put_right();
        if let Some(how) = self.lost_files() { return Err(format!("Everything else is off. {how}")) }
        Ok((count, left))
    }

    /// All mods off, and every file a mod ever changed looked at. Returns how many files are the originals again.
    pub fn put_back(&mut self) -> Res<usize> {
        let (_, left) = self.all_off()?;
        if !left.is_empty() {
            return Err(format!("The other mods are off, but something else has changed what these use, so they were left alone: {}.", left.join(", ")));
        }
        let game = self.game()?;
        for (rel, want) in &self.state.originals {
            if sum(&game.join(rel))? != *want {
                return Err(format!("All mods are off, but {rel} is not the game's own file: something else changed it. It was left alone."));
            }
        }
        Ok(self.state.originals.len())
    }

    /// Switches one mod off and another on, or neither.
    pub fn swap_mods(&mut self, off: &str, on: &str) -> Res<()> {
        let all = self.mods()?;
        if off == on || !all.iter().any(|m| m == off) || !all.iter().any(|m| m == on) {
            return Err("Those are not two of your mods.".into());
        }
        self.reach(&Set { mods: [(off.to_string(), false), (on.to_string(), true)].into(), ..Set::default() }).map(|_| ())
    }

    // ---- sets with a name

    pub fn sets(&self) -> Res<BTreeMap<String, Set>> {
        let path = self.home.join(FILE);
        if path.exists() { read_json(&path) } else { Ok(BTreeMap::new()) }
    }

    fn write_sets(&self, all: &BTreeMap<String, Set>) -> Res<()> {
        write_text(&self.home.join(FILE), &json!(all).to_string())
    }

    /// Keeps the switches of now under this name; a set of that name is replaced.
    /// A mod that is gone is no longer in anybody's sets, so none of them says that it is missing.
    pub(crate) fn forget_in_sets(&self, name: &str) -> Res<()> {
        let mut all = self.sets()?;
        let count = all.values_mut().filter_map(|set| set.mods.remove(name)).count();
        if count > 0 { self.write_sets(&all)?; }
        Ok(())
    }

    pub fn save_set(&self, name: &str) -> Res<()> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > 40 || name.contains(char::is_control) {
            return Err("Give the set a name of up to 40 characters.".into());
        }
        let mut all = self.sets()?;
        all.insert(name.into(), self.as_now()?);
        self.write_sets(&all)
    }

    pub fn delete_set(&self, name: &str) -> Res<()> {
        let mut all = self.sets()?;
        all.remove(name).ok_or("That set is not there any more.")?;
        self.write_sets(&all)
    }

    /// Switches everything as in the set. A mod that came after it stays as it is, unless it can't be on with one of the set. Returns its mods that are not here any more.
    pub fn use_set(&mut self, name: &str) -> Res<Vec<String>> {
        let set = self.sets()?.remove(name).ok_or("That set is not there any more.")?;
        let inside = self.hidden()?;
        let here: Vec<String> = self.mods()?.into_iter().filter(|name| !inside.contains(name)).collect();
        let missing = set.mods.iter().filter(|(id, on)| **on && !here.contains(id) && !inside.contains(*id) && !crate::fixes::is_old(id) && !crate::picture::is_old(id)).map(|(id, _)| id.clone()).collect();
        let fixes = set.fixes.or_else(|| set.mods.iter().find(|(name, _)| crate::fixes::is_old(name)).map(|(_, on)| *on));
        let mods = here.iter().filter_map(|id| match set.mods.get(id) {
            Some(on) => Some((id.clone(), *on)),
            None => set.mods.iter().any(|(other, on)| *on && here.contains(other) && self.clash(id, other)).then(|| (id.clone(), false)),
        }).collect();
        self.reach(&Set { mods, parts: set.parts, roster: set.roster, fixes })?;
        Ok(missing)
    }
}
