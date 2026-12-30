//! ROSTERS (after the Switch manager's rostereditor.py): the player's changes to a roster mod. The roster they are made on
//! is never touched. The changes are a list of their own in roster\edits.json, each with the player's number, his last
//! name in that roster, and the value from before; USE THIS ROSTER builds a mod "My roster" from the untouched roster plus
//! the list, for all copies of the files the game has.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::le90::Database;
use crate::{Loader, Mode, Res, at, read_json, sum, write_text};

pub const MOD: &str = "My roster";
/// Stands for the game's own roster; no folder can have this name.
pub(crate) const GAME: &str = "*";
/// Which roster "My roster" was built from, and the md5s of its files.
const BUILT: &str = "built.json";
const GAME_NAME: &str = "The game's own roster";
pub(crate) const STATS: &str = "FRONTEND/STATS/";
/// Each file and its two copies for the other modes of the game.
pub(crate) const COPIES: [&str; 3] = ["", "_INJ", "_LIVE"];
const PROFS: &str = "PLR_PROFS";
const RATINGS: &str = "PLR_ATT";
const SLOTS: &str = "D_ROSTER_HLPR";
/// The number of records nobody owns.
const NOBODY: u64 = 65535;
/// Bits of the packed fields: where they start and how many.
const HEIGHT: (usize, usize) = (9, 7);
const BATS: (usize, usize) = (23, 2);
const JERSEYS: [(usize, usize); 2] = [(128, 7), (135, 7)];
const CLUB: (usize, usize) = (0, 9);
const THROWS: (usize, usize) = (30, 1);
const POSITIONS: [&str; 9] = ["P", "C", "1B", "2B", "3B", "SS", "LF", "CF", "RF"];
/// The ratings that can be changed. The overall is not among them: the game works it out when it loads a roster.
const FIELDS: [(&str, &str); 25] = [
    ("CONTACT_LEFT", "Contact vs L"), ("CONTACT_RIGHT", "Contact vs R"), ("POWER_LEFT", "Power vs L"), ("POWER_RIGHT", "Power vs R"),
    ("PLATE_VISION", "Vision"), ("PLATE_DISCIPLINE", "Discipline"), ("BATTING_CLUTCH", "Clutch"), ("BUNTING_ABILITY", "Bunting"),
    ("SPEED", "Speed"), ("BASE_STEALING", "Stealing"), ("ARM_STRENGTH", "Arm strength"), ("ARM_ACCURACY", "Arm accuracy"),
    ("FIELDING_ABILITY", "Fielding"), ("REACTION_TIME", "Reaction"), ("DURABILITY", "Durability"), ("BLOCKING", "Blocking"),
    ("POTENTIAL", "Potential"), ("STAMINA", "Stamina"), ("PITCHING_CLUTCH", "Pitching clutch"), ("HITS_PER_BF", "Hits per 9 vs L"),
    ("HITS_PER_BF_RGHT", "Hits per 9 vs R"),
    ("HR_PER_BF", "HRs per 9"), ("K_PER_BF_LEFT", "Ks per 9 vs L"), ("K_PER_BF_RIGHT", "Ks per 9 vs R"), ("BB_PER_BF", "BBs per 9"),
];

/// A man: his number and his last name in the roster the changes are made on.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct Man {
    pub number: u64,
    pub last: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
struct Edit {
    #[serde(flatten)]
    man: Man,
    field: String,
    was: Value,
    now: Value,
}

#[derive(Default, Serialize, Deserialize)]
struct Layer {
    base: String,
    #[serde(default)]
    edits: Vec<Edit>,
    /// Two men who change places, in the order it was done.
    #[serde(default)]
    trades: Vec<[Man; 2]>,
    /// What the player calls it. Shown only: the folder is always "My roster".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
}

const NAME_RULE: &str = "Use letters, numbers, spaces and - ' . , & ( ) + only, up to 30 characters.";

/// The name as it is kept: Latin letters, digits and a few signs. An empty one stands for "My roster".
pub(crate) fn clean_name(text: &str) -> Res<String> {
    let letter = |c: char| c.is_ascii_digit() || (c.is_alphabetic() && u32::from(c) < 0x250);
    if !text.chars().all(|c| letter(c) || " -'.,&()+".contains(c)) {
        return Err(NAME_RULE.into());
    }
    let name = text.split(' ').filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    match name.chars().count() {
        0 => Ok(MOD.into()),
        1..=30 if name.chars().any(letter) => Ok(name),
        _ => Err(NAME_RULE.into()),
    }
}

/// One of the three pairs of files.
pub(crate) struct League {
    pub(crate) players: Database,
    rosters: Database,
    rows: BTreeMap<Man, usize>,
}

fn level(club: usize) -> Option<&'static str> {
    Some(match club {
        0..30 => "MLB",
        35..65 => "AAA",
        65..95 => "AA",
        95..125 => "A+",
        _ => return None,
    })
}

impl League {
    pub(crate) fn new(players: Vec<u8>, rosters: Vec<u8>) -> Res<Self> {
        let (players, rosters) = (Database::read(players)?, Database::read(rosters)?);
        let mut rows = BTreeMap::new();
        for row in 0..players.count(PROFS) {
            let number = players.int(PROFS, row, "PLAYER_ID")?;
            if number != NOBODY {
                rows.insert(Man { number, last: players.text(PROFS, row, "LAST_NAME")? }, row);
            }
        }
        if players.count(RATINGS) != players.count(PROFS) || rosters.get(SLOTS, 0, "PLAYER_NUMS")?.len() != 95 * 4 {
            return Err("The roster files are not laid out the way the game's are.".into());
        }
        Ok(Self { players, rosters, rows })
    }

    /// Whether the lists of the clubs name men there are, and the page ROSTERS can show everyone.
    pub(crate) fn sound(&self) -> Res<()> {
        let count = self.players.count(PROFS);
        for club in 0..self.rosters.count(SLOTS) {
            if self.rosters.get(SLOTS, club, "PLAYER_NUMS")?.chunks_exact(4).any(|n| u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize > count) {
                return Err("A club's list names a man who is not there.".into());
            }
        }
        let men: Vec<(Man, usize)> = self.rows.iter().map(|(man, row)| (man.clone(), *row)).collect();
        if men.is_empty() { return Err("There is nobody in it.".into()) }
        self.view(&men, &BTreeSet::new()).map(|_| ())
    }

    /// The league inside a save. Its clubs are only read there.
    pub(crate) fn from_save(data: Vec<u8>) -> Res<Self> {
        let league = Self { rosters: Database::read_save(data.clone())?, players: Database::read_save(data)?, rows: BTreeMap::new() };
        // the lists of the clubs have to name men who play there; else this is not what it seems
        let (mut right, mut wrong) = (0, 0);
        for club in 0..125 {
            for n in league.rosters.get(SLOTS, club, "PLAYER_NUMS")?.chunks_exact(4) {
                let row = u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize;
                if row > 0 { if league.club(row - 1).is_ok_and(|c| c == club) { right += 1 } else { wrong += 1 } }
            }
        }
        if right < 2000 || wrong * 10 > right {
            return Err("This save has a layout the manager does not know, so it is left alone.".into());
        }
        Ok(league)
    }

    /// Everyone somebody owns, by his place in the list: numbers are not one man's alone in a save.
    pub(crate) fn everyone(&self) -> Res<Vec<(Man, usize)>> {
        let mut out = Vec::new();
        for row in 0..self.players.count(PROFS) {
            let man = Man { number: self.players.int(PROFS, row, "PLAYER_ID")?, last: self.players.text(PROFS, row, "LAST_NAME")? };
            if man.number != NOBODY && !man.last.is_empty() { out.push((man, row)) }
        }
        Ok(out)
    }

    /// Clubs and players for the page.
    pub(crate) fn view(&self, men: &[(Man, usize)], changed: &BTreeSet<&Man>) -> Res<Value> {
        let mut clubs = Vec::new();
        for club in 0..self.rosters.count("D_TEAM_PROF") {
            if let Some(level) = level(club) {
                let text = |field| self.rosters.text("D_TEAM_PROF", club, field);
                clubs.push(json!({"t": club, "level": level, "full": format!("{} {}", text("CITY_NAME")?, text("TEAM_NAME")?).trim(), "short": text("SHORT_NAME")?}));
            }
        }
        let mut places = BTreeMap::new();
        for club in 0..self.rosters.count(SLOTS) {
            for (at, n) in self.rosters.get(SLOTS, club, "PLAYER_NUMS")?.chunks_exact(4).enumerate() {
                let row = u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize;
                if row > 0 { places.entry(row - 1).or_insert((club, at)); }
            }
        }
        let mut players = Vec::new();
        for (man, row) in men {
            let slot = places.get(row).filter(|(club, _)| self.club(*row).is_ok_and(|his| his == *club));
            players.push(json!({"row": row, "number": man.number, "last": man.last, "first": self.value(*row, "FIRST_NAME")?, "shown": self.value(*row, "LAST_NAME")?,
                "jersey": self.value(*row, "JERSEY")?, "pos": POSITIONS.get(self.position(*row)?).unwrap_or(&"?"), "overall": self.players.int(RATINGS, *row, "RANK")?,
                "bats": self.value(*row, "BATS")?, "throws": self.value(*row, "THROWS")?, "club": slot.map(|(club, _)| club), "slot": slot.map(|(_, at)| at), "changed": changed.contains(man)}));
        }
        Ok(json!({"clubs": clubs, "players": players, "fields": FIELDS}))
    }

    /// Every value of one player that can be changed.
    pub(crate) fn values(&self, row: usize) -> Res<BTreeMap<String, Value>> {
        FIELDS.iter().map(|(field, _)| *field).chain(["FIRST_NAME", "LAST_NAME", "JERSEY", "HEIGHT", "BATS", "THROWS"])
            .map(|field| Ok((field.to_string(), self.value(row, field)?))).collect()
    }

    pub(crate) fn overall(&self, row: usize) -> Res<u64> {
        self.players.int(RATINGS, row, "RANK")
    }

    fn club(&self, row: usize) -> Res<usize> {
        self.players.bits(PROFS, row, "SIGNED_PACK", CLUB).map(usize::from)
    }

    fn position(&self, row: usize) -> Res<usize> {
        self.players.int(PROFS, row, "POSITION").map(|n| n as usize)
    }

    fn value(&self, row: usize, field: &str) -> Res<Value> {
        Ok(match field {
            "FIRST_NAME" | "LAST_NAME" => json!(self.players.text(PROFS, row, field)?),
            "JERSEY" => json!(self.players.bits(PROFS, row, "UNSIGNED_PACK", JERSEYS[0])?),
            "HEIGHT" => json!(self.players.bits(PROFS, row, "UNSIGNED_PACK", HEIGHT)?),
            "BATS" => json!(["R", "L", "S", "?"][usize::from(self.players.bits(PROFS, row, "UNSIGNED_PACK", BATS)?)]),
            "THROWS" => json!(["R", "L"][usize::from(self.players.bits(PROFS, row, "SIGNED_PACK", THROWS)?)]),
            _ => json!(self.players.int(RATINGS, row, field)?),
        })
    }

    /// Writes one value; the sentence says why it cannot be.
    pub(crate) fn put(&mut self, row: usize, field: &str, value: &Value) -> Res<()> {
        let number = |low: u64, high: u64| value.as_u64().filter(|n| (low..=high).contains(n)).ok_or_else(|| format!("Type a whole number from {low} to {high}."));
        let hand = |hands: &str| value.as_str().filter(|v| v.len() == 1).and_then(|v| hands.find(v)).ok_or("That is not a hand.");
        match field {
            "FIRST_NAME" | "LAST_NAME" => {
                let name = value.as_str().unwrap_or_default().trim();
                if name.is_empty() || name.contains(char::is_control) {
                    return Err("A name needs at least one letter.".into());
                }
                self.players.put_text(PROFS, row, field, name)?;
                self.players.put_int(PROFS, row, &format!("{field}_ID"), 0) // else the game would show the old one
            }
            "JERSEY" => {
                let number = number(0, 99)? as u16;
                JERSEYS.iter().try_for_each(|bits| self.players.put_bits(PROFS, row, "UNSIGNED_PACK", *bits, number))
            }
            "HEIGHT" => self.players.put_bits(PROFS, row, "UNSIGNED_PACK", HEIGHT, number(60, 90)? as u16),
            "BATS" => self.players.put_bits(PROFS, row, "UNSIGNED_PACK", BATS, hand("RLS")? as u16),
            "THROWS" => self.players.put_bits(PROFS, row, "SIGNED_PACK", THROWS, hand("RL")? as u16),
            _ if FIELDS.iter().any(|(name, _)| *name == field) => {
                let number = number(0, 99)?;
                if field == "POTENTIAL" && number < self.players.int(RATINGS, row, "RANK")? {
                    return Err("The potential cannot be below the overall.".into());
                }
                self.players.put_int(RATINGS, row, field, number)
            }
            _ => Err("That cannot be changed here.".into()),
        }
    }

    /// The club's row and the place in its list where this man stands.
    fn slot(&self, row: usize) -> Res<Option<(usize, usize)>> {
        let club = self.club(row)?;
        if club >= self.rosters.count(SLOTS) {
            return Ok(None);
        }
        let list = self.rosters.get(SLOTS, club, "PLAYER_NUMS")?;
        let at = list.chunks_exact(4).position(|n| u32::from_le_bytes([n[0], n[1], n[2], n[3]]) as usize == row + 1);
        Ok(at.map(|at| (club, at)))
    }

    /// Two men change places. Men of the same kind only, so that every place and line-up stays filled as it was.
    fn trade(&mut self, a: usize, b: usize) -> Res<()> {
        let (Some(at_a), Some(at_b)) = (self.slot(a)?, self.slot(b)?) else {
            return Err("Both players need a club.".into());
        };
        if at_a.0 == at_b.0 {
            return Err("Both play for the same club already.".into());
        }
        if self.position(a)? != self.position(b)? {
            return Err("Only players of the same position can be traded for each other, so that no line-up has a hole.".into());
        }
        if (level(at_a.0) == Some("MLB")) != (level(at_b.0) == Some("MLB")) || level(at_a.0).is_none() || level(at_b.0).is_none() {
            return Err("A player of an MLB club can only be traded for another one of an MLB club, because the others have no MLB contract.".into());
        }
        for (row, (club, at)) in [(a, at_b), (b, at_a)] {
            self.rosters.get_mut(SLOTS, club, "PLAYER_NUMS")?[at * 4..at * 4 + 4].copy_from_slice(&(row as u32 + 1).to_le_bytes());
            self.players.put_bits(PROFS, row, "SIGNED_PACK", CLUB, club as u16)?;
        }
        Ok(())
    }

    /// Carries out the changes. Returns a sentence for each that does not fit this roster.
    fn apply(&mut self, layer: &Layer) -> Vec<String> {
        let mut notes = Vec::new();
        let gone = |man: &Man| format!("{} (number {}) is not in this roster any more, so his changes were left out.", man.last, man.number);
        let mut missing = BTreeSet::new();
        for edit in &layer.edits {
            let Some(row) = self.rows.get(&edit.man).copied() else { missing.insert(edit.man.clone()); continue };
            if self.value(row, &edit.field).is_ok_and(|now| now != edit.was) {
                notes.push(format!("{}: the roster itself changed since; your value counts ({}).", edit.man.last, label(&edit.field)));
            }
            if let Err(e) = self.put(row, &edit.field, &edit.now) {
                notes.push(format!("{}, {}: {e}", edit.man.last, label(&edit.field)));
            }
        }
        for [a, b] in &layer.trades {
            match (self.rows.get(a).copied(), self.rows.get(b).copied()) {
                (Some(x), Some(y)) => if let Err(e) = self.trade(x, y) {
                    notes.push(format!("The trade of {} for {} was left out. {e}", a.last, b.last));
                },
                (x, y) => missing.extend([(a, x), (b, y)].into_iter().filter(|(_, row)| row.is_none()).map(|(man, _)| man.clone())),
            }
        }
        missing.iter().map(gone).chain(notes).collect()
    }
}

pub(crate) fn label(field: &str) -> String {
    FIELDS.iter().find(|(name, _)| *name == field).map_or_else(|| field.to_lowercase().replace('_', " "), |(_, label)| label.to_lowercase())
}

impl Loader {
    fn layer_path(&self) -> PathBuf {
        self.home.join("roster").join("edits.json")
    }

    fn layer(&self) -> Res<Layer> {
        let path = self.layer_path();
        if path.exists() { read_json(&path) } else { Ok(Layer::default()) }
    }

    fn save_layer(&self, layer: &Layer) -> Res<()> {
        let path = self.layer_path();
        at(fs::create_dir_all(path.parent().unwrap_or(&self.home)), "make", &path)?;
        write_text(&path, &serde_json::to_string_pretty(layer).map_err(|e| e.to_string())?)
    }

    /// The game's own file. A mod may have changed it: then the original is kept.
    pub(crate) fn own_file(&self, rel: &str) -> Option<PathBuf> {
        let path = if self.state.originals.contains_key(rel) { self.original(rel) } else { self.game().ok()?.join(rel) };
        path.is_file().then_some(path)
    }

    /// The roster files of a mod that has all of them.
    fn roster_files(&self, id: &str) -> Option<BTreeMap<String, PathBuf>> {
        if id == GAME {
            let all = COPIES.iter().flat_map(|c| ["PLAYERS", "ROSTERS"].map(|f| format!("{STATS}{f}{c}.BIN")));
            return all.map(|rel| self.own_file(&rel).map(|path| (rel, path))).collect();
        }
        let form = self.roster_form(id);
        self.make_missing(&form).ok()?; // made from the game's own files, the first time it is looked at
        let files = self.files(&form).ok()?;
        let whole = COPIES.iter().all(|c| ["PLAYERS", "ROSTERS"].iter().all(|f| files.contains_key(&format!("{STATS}{f}{c}.BIN"))));
        whole.then_some(files)
    }

    /// The md5s of the roster files "My roster" is built from.
    fn base_sums(&self, base: &str) -> Res<BTreeMap<String, String>> {
        self.roster_files(base).unwrap_or_default().into_iter().map(|(rel, path)| Ok((rel, sum(&path)?))).collect()
    }

    /// Whether the roster has other files now than when "My roster" was built from it.
    fn base_is_newer(&self, base: &str) -> Res<bool> {
        let path = self.home.join("roster").join(BUILT);
        if !path.exists() || !self.home.join("mods").join(MOD).exists() {
            return Ok(false);
        }
        let (built, sums): (String, BTreeMap<String, String>) = read_json(&path)?;
        Ok(built == base && sums != self.base_sums(base)?)
    }

    /// What the page calls a roster, and its version.
    fn roster_name(&self, id: &str) -> (String, String) {
        match self.info(id) {
            _ if id == GAME => (GAME_NAME.into(), "1".into()),
            // ours comes with the manager and has no number of its own for the player
            Ok(info) if info.makes.is_some() || self.absorbed().is_ok_and(|inside| inside.contains(id)) => (info.name, info.version),
            Ok(info) => (format!("{} {}", info.name, info.version), info.version),
            Err(_) => (id.into(), "1".into()),
        }
    }

    pub(crate) fn rosters(&self) -> Res<Vec<String>> {
        self.game()?;
        let mods = self.mods()?.into_iter().filter(|id| id != MOD && self.roster_main(id) == *id); // each roster once, not each of its forms
        Ok(std::iter::once(GAME.to_string()).chain(mods).filter(|id| self.roster_files(id).is_some()).collect())
    }

    /// The roster the changes are made on: the one chosen, else the one that is on, else the game's own.
    fn base(&self, layer: &Layer) -> Res<String> {
        let all = self.rosters()?;
        let on = || all.iter().find(|id| *id != GAME && self.mode(&self.roster_form(id)) == Ok(Mode::On)).or(all.first());
        let noted = self.roster_main(&layer.base);
        all.iter().find(|id| **id == noted).or_else(on).cloned()
            .ok_or_else(|| "The roster files were not found in the game.".into())
    }

    fn league(&self, base: &str, copy: &str) -> Res<League> {
        let files = self.roster_files(base).ok_or_else(|| format!("{base} is not a whole roster."))?;
        let read = |name: &str| { let path = &files[&format!("{STATS}{name}{copy}.BIN")]; at(fs::read(path), "read", path) };
        League::new(read("PLAYERS")?, read("ROSTERS")?)
    }

    /// Clubs and players as they are with the changes, for the page.
    pub fn roster_state(&self) -> Res<Value> {
        let layer = self.layer()?;
        let base = self.base(&layer)?;
        let mut league = self.league(&base, "")?;
        let notes = league.apply(&layer);
        let changed: BTreeSet<&Man> = layer.edits.iter().map(|e| &e.man).chain(layer.trades.iter().flatten()).collect();
        let men: Vec<(Man, usize)> = league.rows.iter().map(|(man, row)| (man.clone(), *row)).collect();
        let mut out = league.view(&men, &changed)?;
        let names: Vec<Value> = self.rosters()?.into_iter().map(|id| json!({"id": id, "name": self.roster_name(&id).0})).collect();
        let on = self.mods()?.iter().any(|m| m == MOD) && self.mode(MOD)? != Mode::Off;
        for (key, value) in [("base", json!(base)), ("bases", json!(names)), ("notes", json!(notes)), ("name", json!(self.my_roster_name())), ("on", json!(on)), ("added", json!(self.added_rosters().iter().any(|r| r.folder == base))), ("newer", json!(self.base_is_newer(&base)?)), ("waiting", json!(self.home.join("roster").join("waiting").exists())),
                             ("trades", json!(layer.trades)), ("changes", json!(layer.edits.len() + layer.trades.len()))] {
            out[key] = value;
        }
        Ok(out)
    }

    /// Everything of one player that can be changed.
    pub fn roster_player(&self, man: &Man) -> Res<Value> {
        let layer = self.layer()?;
        let mut league = self.league(&self.base(&layer)?, "")?;
        let row = *league.rows.get(man).ok_or("This player is not in this roster any more.")?;
        let was = league.values(row)?;
        league.apply(&layer);
        Ok(json!({"was": was, "now": league.values(row)?, "overall": league.overall(row)?}))
    }

    /// Something changed that USE THIS ROSTER has not put into the game yet.
    fn keep_layer(&self, layer: &Layer) -> Res<()> {
        self.save_layer(layer)?;
        let mark = self.home.join("roster").join("waiting");
        at(fs::write(&mark, ""), "write", &mark)
    }

    pub fn roster_base(&self, id: &str) -> Res<()> {
        if !self.rosters()?.iter().any(|m| m == id) {
            return Err("That roster is not there any more.".into());
        }
        let mut layer = self.layer()?;
        layer.base = id.into();
        self.keep_layer(&layer)
    }

    /// Notes these values for a player. A value as in the roster itself takes the change out again.
    pub fn roster_edit(&self, man: &Man, values: &BTreeMap<String, Value>) -> Res<()> {
        let mut layer = self.layer()?;
        layer.base = self.base(&layer)?;
        let mut league = self.league(&layer.base, "")?;
        let row = *league.rows.get(man).ok_or("This player is not in this roster any more.")?;
        for (field, now) in values {
            let was = league.value(row, field)?;
            league.put(row, field, now).map_err(|e| format!("{}: {e}", label(field)))?;
            let now = league.value(row, field)?;
            layer.edits.retain(|e| e.man != *man || e.field != *field);
            if now != was {
                layer.edits.push(Edit { man: man.clone(), field: field.clone(), was, now });
            }
        }
        self.keep_layer(&layer)
    }

    /// Takes the changes of one player's values out. His trades stay.
    pub fn roster_forget(&self, man: &Man) -> Res<()> {
        let mut layer = self.layer()?;
        layer.edits.retain(|e| e.man != *man);
        self.keep_layer(&layer)
    }

    pub fn roster_trade(&self, a: &Man, b: &Man) -> Res<()> {
        let mut layer = self.layer()?;
        layer.base = self.base(&layer)?;
        let mut league = self.league(&layer.base, "")?;
        league.apply(&layer);
        let row = |man| league.rows.get(man).copied().ok_or("This player is not in this roster any more.");
        let (x, y) = (row(a)?, row(b)?);
        league.trade(x, y)?;
        layer.trades.push([a.clone(), b.clone()]);
        self.keep_layer(&layer)
    }

    /// Takes one trade back; later ones of the same men stay and are carried out without it.
    pub fn roster_untrade(&self, at: usize) -> Res<()> {
        let mut layer = self.layer()?;
        if at >= layer.trades.len() {
            return Err("That trade is not there any more.".into());
        }
        layer.trades.remove(at);
        self.keep_layer(&layer)
    }

    /// What the player calls the roster of their own. A name in the file that is not allowed counts as none.
    pub(crate) fn my_roster_name(&self) -> String {
        self.layer().ok().and_then(|layer| layer.name).and_then(|name| clean_name(&name).ok()).unwrap_or_else(|| MOD.into())
    }

    /// Gives the roster another name and returns it as it is kept. No file of the game is touched.
    pub fn roster_rename(&self, text: &str) -> Res<String> {
        let name = clean_name(text)?;
        let same = |other: &str| other.to_lowercase() == name.to_lowercase();
        let taken = self.mods()?.iter().filter(|id| *id != MOD).any(|id| same(id) || self.info(id).is_ok_and(|info| same(&info.name)));
        if name != MOD && (taken || same(GAME_NAME) || same("The game's own")) {
            return Err("You already have a mod with that name.".into());
        }
        let mut layer = self.layer()?;
        layer.name = (name != MOD).then(|| name.clone());
        self.save_layer(&layer)?;
        // the one that is built already is called so at once
        let path = self.home.join("mods").join(MOD).join("mod.json");
        if path.is_file() {
            let mut doc: Value = read_json(&path)?;
            doc["name"] = json!(name);
            write_text(&path, &format!("{doc:#}\n"))?;
        }
        Ok(name)
    }

    /// Builds the mod "My roster" and switches it on, in place of any other roster. All or nothing. Returns the notes.
    pub fn roster_use(&mut self) -> Res<Vec<String>> {
        self.roster_may_go_in()?;
        drop(self.hold_game_closed()?);
        let mut layer = self.layer()?;
        layer.base = self.base(&layer)?;
        let files = self.roster_files(&layer.base).ok_or("That roster is not there any more.")?;
        let work = self.home.join("roster").join("new");
        let old = self.home.join("roster").join("old");
        for folder in [&work, &old] {
            if folder.exists() { at(fs::remove_dir_all(folder), "clear", folder)?; }
        }
        let to = work.join("files").join(STATS);
        at(fs::create_dir_all(&to), "make", &to)?;
        let mut notes = Vec::new();
        for copy in COPIES {
            let mut league = self.league(&layer.base, copy)?;
            let said = league.apply(&layer);
            for line in said {
                // the same sentence for another copy says nothing new; only the plain one tells of changed values
                if copy.is_empty() { notes.push(line) } else if !notes.contains(&line) && !line.contains("changed since") { notes.push(format!("In the game's {} copy of the roster: {line}", &copy[1..])) }
            }
            for (name, database) in [("PLAYERS", league.players), ("ROSTERS", league.rosters)] {
                let path = to.join(format!("{name}{copy}.BIN"));
                at(fs::write(&path, &database.bytes), "write", &path)?;
            }
        }
        for (rel, path) in &files {
            let target = work.join("files").join(rel);
            if !target.exists() {
                at(fs::create_dir_all(target.parent().unwrap_or(&work)).and_then(|()| fs::copy(path, &target)), "write", &target)?;
            }
        }
        let (name, version) = self.roster_name(&layer.base);
        let doc = json!({"name": self.my_roster_name(), "version": version, "description": format!("{name} with your changes from ROSTERS ({}).", layer.edits.len() + layer.trades.len())});
        write_text(&work.join("mod.json"), &format!("{doc:#}\n"))?;

        let before = self.as_now()?;
        let mine = self.home.join("mods").join(MOD);
        let mut put_in = || -> Res<()> {
            if mine.exists() {
                if self.mode(MOD)? != Mode::Off { self.uninstall(MOD)?; }
                at(fs::rename(&mine, &old), "move", &mine)?;
            }
            at(fs::rename(&work, &mine), "write", &mine)?;
            let here = self.files(MOD)?;
            for id in self.mods()? {
                let clash = id != MOD && self.files(&id).is_ok_and(|theirs| theirs.keys().any(|rel| here.contains_key(rel)));
                if clash && self.mode(&id)? != Mode::Off { self.uninstall(&id)?; }
            }
            self.install(MOD).map(|_| ())
        };
        if let Err(e) = put_in() {
            let back = || -> Res<()> {
                if self.mods()?.iter().any(|m| m == MOD) && self.mode(MOD)? != Mode::Off { self.uninstall(MOD)?; }
                if old.exists() {
                    if mine.exists() { at(fs::remove_dir_all(&mine), "clear", &mine)?; }
                    at(fs::rename(&old, &mine), "put back", &mine)?;
                }
                self.go(&before).map(|_| ())
            };
            let mut back = back;
            return Err(match back() {
                Ok(()) => format!("{e} Your mods are switched as they were before."),
                Err(_) => format!("{e} Look at the switches again before you play."),
            });
        }
        let _ = fs::remove_dir_all(&old);
        let _ = fs::remove_file(self.home.join("roster").join("waiting"));
        // only for a hint on the page: the roster is in, whatever becomes of this
        if let Ok(sums) = self.base_sums(&layer.base) {
            let _ = write_text(&self.home.join("roster").join(BUILT), &json!((&layer.base, sums)).to_string());
        }
        self.save_layer(&layer)?;
        self.note_mine()?;
        Ok(notes)
    }
}
