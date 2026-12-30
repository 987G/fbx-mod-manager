//! The roster as a choice inside a mod with parts: `rosters` in its mod.json names roster mods, which then are no entries
//! of the list any more. The one picked goes into the game with the mod and comes out with it; "off" means the game as it
//! was made. A roster can have another form for while a part is on. The files are put in by the same install() as ever.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};

use crate::parts::Wishes;
use crate::{Loader, Mode, Res, roster};

/// The choice that needs no mod: the game's own roster.
const OWN: &str = "own";
/// The player's changes from the page ROSTERS.
const MINE: &str = "mine";

/// One roster of `rosters` in mod.json.
#[derive(Clone, Deserialize)]
pub(crate) struct Roster {
    pub id: String,
    pub name: String,
    /// The folder of its mod.
    #[serde(rename = "mod")]
    pub folder: String,
    /// Part -> the folder that is taken while this part is on.
    #[serde(default)]
    pub with: BTreeMap<String, String>,
    /// Never in the game before the player has picked it.
    #[serde(default)]
    pub ask: bool,
}

impl Roster {
    fn folders(&self) -> impl Iterator<Item = &String> { std::iter::once(&self.folder).chain(self.with.values()) }
    fn form(&self, on: &Wishes) -> &String {
        self.with.iter().find(|(part, _)| on.get(*part) == Some(&true)).map_or(&self.folder, |(_, folder)| folder)
    }
}

/// What is wrong with the list, if anything.
pub(crate) fn fault(all: &[Roster]) -> Option<String> {
    let mut seen: BTreeSet<&str> = [OWN, MINE].into();
    let bad = |folder: &String| folder.is_empty() || folder.starts_with('.') || folder.contains(['/', '\\', ':']) || folder == roster::MOD;
    all.iter().find(|r| r.name.is_empty() || !seen.insert(&r.id) || r.folders().any(bad)).map(|r| format!("the roster \"{}\"", r.id))
}

#[derive(Serialize)]
pub struct Option_ { pub id: String, pub name: String }

/// For the page: what can be picked, and what is.
#[derive(Serialize)]
pub struct Choice { pub options: Vec<Option_>, pub picked: String }

impl Loader {
    fn there(&self, folder: &str) -> bool { self.home.join("mods").join(folder).join("mod.json").is_file() }

    /// The mod that has the rosters inside, and its list. A broken mod has none.
    pub(crate) fn roster_owner(&self) -> Res<Option<(String, Vec<Roster>)>> {
        Ok(self.mods()?.into_iter().find_map(|name| self.rosters_in(&name).ok().filter(|all| !all.is_empty()).map(|all| (name, all))))
    }

    /// The mods that are a choice inside another one, and so no entries of the list.
    pub fn absorbed(&self) -> Res<BTreeSet<String>> {
        let Some((_, all)) = self.roster_owner()? else { return Ok(BTreeSet::new()) };
        Ok(all.iter().flat_map(Roster::folders).cloned().chain([roster::MOD.to_string()]).collect())
    }

    fn picked(&self, all: &[Roster]) -> String {
        let known = |id: &String| id == OWN || (id == MINE && self.there(roster::MOD)) || all.iter().any(|r| r.id == *id && self.there(&r.folder));
        if let Some(id) = self.state.more.roster.as_ref().filter(|id| known(id)) { return id.clone() }
        // the first time: the player's own changes if they are in the game, else the first roster there is
        if self.there(roster::MOD) && self.mode(roster::MOD) == Ok(Mode::On) { return MINE.into() }
        // one the player added is only taken when it is picked
        all.iter().find(|r| self.there(&r.folder) && !r.ask && !r.id.starts_with(crate::added::ADDED)).map_or(OWN.into(), |r| r.id.clone())
    }

    pub fn roster_choice(&self, name: &str) -> Res<Option<Choice>> {
        let all = self.rosters_in(name)?;
        if all.is_empty() { return Ok(None) }
        let mut options: Vec<Option_> = all.iter().filter(|r| self.there(&r.folder)).map(|r| Option_ { id: r.id.clone(), name: r.name.clone() }).collect();
        if self.there(roster::MOD) { options.push(Option_ { id: MINE.into(), name: self.my_roster_name() }) }
        options.push(Option_ { id: OWN.into(), name: "The game's own".into() });
        Ok(Some(Choice { options, picked: self.picked(&all) }))
    }

    /// The folder that belongs into the game with these parts; None: the game's own roster.
    pub(crate) fn wanted_roster(&self, name: &str, on: &Wishes) -> Res<Option<String>> {
        let all = self.rosters_in(name)?;
        let picked = self.picked(&all);
        if picked == MINE { return Ok(Some(roster::MOD.into())) }
        Ok(all.iter().find(|r| r.id == picked).map(|r| r.form(on).clone()).filter(|folder| self.there(folder)))
    }

    /// The form of this roster that fits the parts that are on now; itself when it has no other.
    pub(crate) fn roster_form(&self, folder: &str) -> String {
        let form = || -> Option<String> {
            let (name, all) = self.roster_owner().ok()??;
            let r = all.iter().find(|r| r.folder == folder)?;
            Some(r.form(&self.wishes_now(&name).ok()?).clone()).filter(|f| self.there(f))
        };
        form().unwrap_or_else(|| folder.to_string())
    }

    /// The roster this folder is another form of; itself when it is none.
    pub(crate) fn roster_main(&self, folder: &str) -> String {
        let all = self.roster_owner().ok().flatten().map(|(_, all)| all).unwrap_or_default();
        all.iter().find(|r| r.with.values().any(|f| f == folder)).map_or_else(|| folder.to_string(), |r| r.folder.clone())
    }

    /// Which of the rosters inside `name` are in the game now.
    pub(crate) fn rosters_on(&self, name: &str) -> Res<Vec<String>> {
        if self.rosters_in(name)?.is_empty() { return Ok(Vec::new()) }
        let mut out = Vec::new();
        for folder in self.absorbed()?.into_iter().filter(|f| self.there(f)) {
            if self.mode(&folder)? != Mode::Off { out.push(folder) }
        }
        Ok(out)
    }

    /// Makes the game hold this roster of `name` and no other of them; None: the game's own. All or nothing.
    pub(crate) fn put_roster(&mut self, name: &str, want: Option<&str>) -> Res<()> {
        let before = self.rosters_on(name)?;
        if before.iter().map(String::as_str).eq(want) && want.is_none_or(|w| self.mode(w) == Ok(Mode::On)) { return Ok(()) }
        drop(self.hold_game_closed()?);
        let mut go = |off: &[String], on: Option<&str>| -> Res<()> {
            for folder in off { self.uninstall(folder)?; }
            on.map_or(Ok(()), |on| self.install(on).map(|_| ()))
        };
        go(&before, want).map_err(|e| {
            let half: Vec<String> = want.map(String::from).into_iter().collect();
            match go(&half, before.first().map(String::as_str)) {
                Ok(()) => format!("{e} The roster is as it was before."),
                Err(_) => format!("{e} Look at the roster again before you play."),
            }
        })
    }

    /// Picks a roster. It goes in at once while its mod is on, else with it.
    pub fn choose_roster(&mut self, id: &str) -> Res<()> {
        let (name, _) = self.roster_owner()?.ok_or("There is no roster to pick.")?;
        if !self.roster_choice(&name)?.is_some_and(|c| c.options.iter().any(|o| o.id == id)) {
            return Err("That roster is not there any more.".into());
        }
        let old = self.state.more.roster.replace(id.to_string());
        let put = self.settle_roster();
        if put.is_err() { self.state.more.roster = old }
        put.and_then(|()| self.save())
    }

    /// While the mod with the rosters is on, the game holds the one that is picked.
    pub(crate) fn settle_roster(&mut self) -> Res<()> {
        let Some((name, _)) = self.roster_owner()? else { return Ok(()) };
        if !self.library_on(&name)? { return Ok(()) }
        let want = self.wanted_roster(&name, &self.wishes_now(&name)?)?;
        self.put_roster(&name, want.as_deref())
    }

    /// Before the page ROSTERS puts "My roster" in: it belongs to a mod that has to be on.
    pub(crate) fn roster_may_go_in(&self) -> Res<()> {
        match self.roster_owner()? {
            Some((name, _)) if !self.library_on(&name)? => Err(format!("The roster belongs to {name}. Switch {name} on first, then press this again.")),
            _ => Ok(()),
        }
    }

    pub(crate) fn note_mine(&mut self) -> Res<()> {
        if self.roster_owner()?.is_none() { return Ok(()) }
        self.state.more.roster = Some(MINE.into());
        self.save()
    }

    pub(crate) fn roster_picked(&self) -> Option<String> {
        self.roster_owner().ok().flatten().map(|(_, all)| self.picked(&all))
    }
}
