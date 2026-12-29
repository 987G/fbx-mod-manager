//! ROSTER OF A RUNNING SAVE: values of players inside a franchise or a career. The league in a save has the tables of a
//! roster (le90.rs, read_save), so the same rules hold. A save is never changed in place: the saves are copied, changed
//! there, backed up and swapped (backups.rs), and the last change can be taken back.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::careers::{pack, unpack};
use crate::roster::{League, label};
use crate::{Loader, Res, at, saves};

/// The save that was opened last, so that it is not unpacked again for every player.
static OPEN: Mutex<Option<(PathBuf, SystemTime, League)>> = Mutex::new(None);

/// New values for one player of a save.
#[derive(Deserialize)]
pub struct Change {
    row: usize,
    number: u64,
    last: String,
    values: BTreeMap<String, Value>,
}

fn is_save(name: &str) -> bool {
    ["FRAN", "CARR"].iter().any(|kind| name.strip_prefix(kind).is_some_and(|id| id.len() == 16 && id.bytes().all(|b| b.is_ascii_digit() || (b'A'..=b'F').contains(&b))))
}

fn sentence(why: String) -> String {
    if why.ends_with('.') { why } else { format!("This save cannot be used, because {why}.") }
}

impl Loader {
    /// The franchises and careers in the saves the game uses, the last one saved first.
    pub fn running_saves(&self) -> Res<Vec<Value>> {
        let _closed = self.hold_game_closed()?;
        let mut out: Vec<(u64, Value)> = fs::read_dir(self.saves_folder().join("savedata")).into_iter().flatten().flatten().filter_map(|entry| {
            let (id, path) = (entry.file_name().into_string().ok().filter(|name| is_save(name))?, entry.path());
            let title = fs::read(path.join("TITLE")).unwrap_or_default();
            let title = String::from_utf8_lossy(title.split(|b| *b == 0).next().unwrap_or_default()).trim().to_string();
            let time = fs::metadata(path.join("SAVE_000")).and_then(|m| m.modified()).ok()?;
            let saved = time.duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs());
            let kind = if id.starts_with("FRAN") { "Franchise" } else { "Road to the Show" };
            Some((saved, json!({"id": id, "name": format!("{kind}: {}", if title.is_empty() { &id } else { &title }), "saved": saved})))
        }).collect();
        out.sort_by_key(|(saved, _)| std::cmp::Reverse(*saved));
        Ok(out.into_iter().map(|(_, value)| value).collect())
    }

    /// Runs `act` on the league of a save.
    fn with_league<T>(&self, id: &str, act: impl FnOnce(&League) -> Res<T>) -> Res<T> {
        let _closed = self.hold_game_closed()?;
        let folder = self.saves_folder().join("savedata").join(id);
        if !is_save(id) || !folder.is_dir() {
            return Err("That save is not there any more.".into());
        }
        let time = at(fs::metadata(folder.join("SAVE_000")).and_then(|m| m.modified()), "read", &folder)?;
        let mut open = OPEN.lock().unwrap_or_else(PoisonError::into_inner);
        if !open.as_ref().is_some_and(|(path, when, _)| *path == folder && *when == time) {
            *open = None;
            *open = Some((folder.clone(), time, League::from_save(unpack(&folder).map_err(sentence)?)?));
        }
        open.as_ref().map_or_else(|| Err("That save could not be read.".into()), |(_, _, league)| act(league))
    }

    pub fn running_state(&self, id: &str) -> Res<Value> {
        self.with_league(id, |league| league.view(&league.everyone()?, &BTreeSet::new()))
    }

    pub fn running_player(&self, id: &str, row: usize) -> Res<Value> {
        self.with_league(id, |league| {
            let values = league.values(row)?;
            Ok(json!({"was": values, "now": values, "overall": league.overall(row)?}))
        })
    }

    /// Writes these values into one save. The saves of now are backed up first; all or nothing.
    pub fn running_write(&mut self, id: &str, changes: &[Change]) -> Res<()> {
        if !is_save(id) || changes.is_empty() {
            return Err("There is nothing to write.".into());
        }
        let result = self.change_saves(saves::PLAYERS, |copy| {
            let folder = copy.join("savedata").join(id);
            let mut league = League::from_save(unpack(&folder).map_err(sentence)?)?;
            let men = league.everyone()?;
            for change in changes {
                let him = |(man, row): &&(_, usize)| { let man: &crate::roster::Man = man; *row == change.row && man.number == change.number && man.last == change.last };
                men.iter().find(him).ok_or_else(|| format!("{} is not at his place in this save any more. Open the save again.", change.last))?;
                for (field, value) in &change.values {
                    league.put(change.row, field, value).map_err(|e| format!("{}, {}: {e}", change.last, label(field)))?;
                }
            }
            pack(&folder, &league.players.bytes).map_err(sentence)
        });
        *OPEN.lock().unwrap_or_else(PoisonError::into_inner) = None; // its files kept their time
        result
    }

    /// Takes the last change of players back: all saves go back to the copy made before it.
    pub fn running_undo(&mut self) -> Res<()> {
        let last = self.save_backups().into_iter().find(|b| b.why.starts_with(saves::PLAYERS)).ok_or("There is no change to take back.")?;
        *OPEN.lock().unwrap_or_else(PoisonError::into_inner) = None;
        self.restore_saves(&last.id)
    }
}
