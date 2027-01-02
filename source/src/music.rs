//! MUSIC+ (after the Switch manager's app/music): which of the player's own MP3s a batter walks up to, a reliever comes in
//! to, and a club's park plays for a home run or between innings. The songs lie in music\songs, the picks in
//! music\picks.json. Before PLAY they become the song list the game's library reads: key, role, file, start in seconds,
//! with tabs between. Nothing is downloaded, and no file of the game is changed.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::roster::{League, Man};
use crate::{Loader, Res, at, names, read_json, write_text};

/// The song list, beside the game's program.
const LIST: &str = "music.tsv";
/// Its first line, by which the manager knows it as its own.
const MARK: &str = "#music+ of FBX Mod Manager";
const KINDS: [&str; 4] = ["walkup", "homer", "entrance", "inning"];
const PLAYER_ROLES: [&str; 3] = ["walkup", "entrance", "homer"];
const CLUB_ROLES: [&str; 2] = ["homer", "inning"];
/// A start past an hour is a typo.
const LONGEST: f64 = 3600.0;

/// How loud the songs are beside the game's own music, in dB: the ends of the slider. 0 is as loud, which one hardly hears over the crowd.
pub const QUIETEST: i32 = -12;
/// false: no slider on the page and no line in the song list, whatever was saved.
pub const VOLUME: bool = true;
/// The top with a library that says nothing of it: none of those takes more. Others name theirs in mod.json ("loudest").
pub const LOUDEST: i32 = 18;
pub const STEP: i32 = 1;
/// A song's own slider goes down to here, so that it can be quiet in the loudest moment, and up as far as the moments' do.
pub const SONG: i32 = -50;
/// No library is believed more than this.
const MOST: i32 = 50;
/// Where the slider of a moment stands for somebody who has never moved it.
pub const UNTOUCHED: i32 = 10;
/// The least that a moment and a song may come to together.
pub const LEAST: i32 = -24;

/// Role -> songs, as names in the songs folder.
type Roles = BTreeMap<String, Vec<String>>;

#[derive(Serialize, Deserialize)]
struct Picked {
    #[serde(flatten)]
    man: Man,
    songs: Roles,
}

#[derive(Default, Serialize, Deserialize)]
#[serde(default)]
struct Picks {
    players: Vec<Picked>,
    /// The player of the Road to the Show career, whoever that is.
    rtts: Roles,
    /// Number of the club -> its park's songs.
    clubs: BTreeMap<String, Roles>,
    /// Song -> its start wherever it plays: from before 0.8.1. It counts where a place has none of its own.
    starts: BTreeMap<String, f64>,
    /// Place -> where the song starts there.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    begins: BTreeMap<String, f64>,
    /// Moment -> how loud its songs are, in dB.
    kinds: BTreeMap<String, i32>,
    /// Place -> the volume of the song there, added to that of the moment. The same file somewhere else has its own.
    own: BTreeMap<String, i32>,
    /// Song -> volume, wherever it plays: from the third trial of 0.8.0. It goes to every place the song has (`spread`).
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    louder: BTreeMap<String, i32>,
    /// One for all moments, from the first trial of 0.8.0. It counts where a moment has none of its own.
    #[serde(skip_serializing_if = "is_none")]
    volume: i32,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
fn is_none(db: &i32) -> bool { *db == 0 }

/// Where a song plays: whose it is (as in the song list), the moment, the file.
fn place(key: &str, role: &str, song: &str) -> String { format!("{key}\t{role}\t{song}") }
fn key_of(man: &Man) -> String { format!("id:{}|{}", man.number, man.last) }

impl Picks {
    /// Everybody who has songs, as the song list names them.
    fn everyone(&self) -> Vec<(String, &Roles)> {
        std::iter::once(("rtts".to_string(), &self.rtts)).chain(self.players.iter().map(|p| (key_of(&p.man), &p.songs))).chain(self.clubs.iter().map(|(club, songs)| (format!("team:{club}"), songs))).collect()
    }
    fn places(&self) -> Vec<(String, String, String)> {
        self.everyone().into_iter().flat_map(|(key, roles)| roles.iter().flat_map(move |(role, songs)| { let key = key.clone(); songs.iter().map(move |song| (key.clone(), role.clone(), song.clone())) }).collect::<Vec<_>>()).collect()
    }
    /// A song's own volume where it plays.
    fn at(&self, key: &str, role: &str, song: &str, top: i32) -> i32 {
        self.own.get(&place(key, role, song)).or_else(|| self.louder.get(song)).copied().unwrap_or(0).clamp(SONG, top)
    }
    /// Where a song starts in this place.
    fn from(&self, key: &str, role: &str, song: &str) -> f64 { self.begins.get(&place(key, role, song)).or_else(|| self.starts.get(song)).copied().unwrap_or(0.0) }
    /// What counted for a file everywhere becomes the own volume of each of its places.
    fn spread(&mut self) {
        if self.louder.is_empty() { return }
        for (key, role, song) in self.places() { let db = self.at(&key, &role, &song, MOST); if db != 0 { self.own.insert(place(&key, &role, &song), db); } }
        self.louder.clear();
    }
    fn kind(&self, role: &str, top: i32) -> i32 { self.kinds.get(role).copied().unwrap_or(if self.volume == 0 { UNTOUCHED } else { self.volume }).clamp(QUIETEST, top) }
    /// What stands behind a song's start in the list.
    fn together(&self, key: &str, role: &str, song: &str, top: i32) -> i32 {
        if VOLUME { (self.kind(role, top) + self.at(key, role, song, top)).clamp(LEAST, top) } else { 0 }
    }
}

/// Whose songs they are.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Whose {
    Rtts,
    Club(usize),
    Man(Man),
}

impl Whose {
    /// As the song list names them.
    fn key(&self) -> String { match self { Whose::Rtts => "rtts".into(), Whose::Club(club) => format!("team:{club}"), Whose::Man(man) => key_of(man) } }
}

fn is_song(name: &str) -> bool {
    name.to_lowercase().ends_with(".mp3") && !name.contains(['/', '\\', ':', '\t', '\n', '\r'])
}

impl Loader {
    pub fn songs_folder(&self) -> PathBuf {
        self.home.join("music").join("songs")
    }

    fn songs(&self) -> BTreeSet<String> {
        fs::read_dir(self.songs_folder()).into_iter().flatten().flatten()
            .filter(|e| e.path().is_file()).filter_map(|e| e.file_name().into_string().ok()).filter(|name| is_song(name)).collect()
    }

    fn picks(&self) -> Res<Picks> {
        let path = self.home.join("music").join("picks.json");
        if path.exists() { read_json(&path) } else { Ok(Picks::default()) }
    }

    fn save_picks(&self, picks: &Picks) -> Res<()> {
        let folder = self.home.join("music");
        at(fs::create_dir_all(&folder), "make", &folder)?;
        write_text(&folder.join("picks.json"), &serde_json::to_string_pretty(picks).map_err(|e| e.to_string())?)
    }

    /// Songs, picks and the players of the roster that is in the game now.
    pub fn music_state(&self) -> Res<Value> {
        let picks = self.picks()?;
        let game = self.game()?.join("FRONTEND").join("STATS");
        let read = |name: &str| at(fs::read(game.join(name)), "read", &game.join(name));
        let league = League::new(read("PLAYERS.BIN")?, read("ROSTERS.BIN")?)?;
        let with: BTreeSet<&Man> = picks.players.iter().map(|p| &p.man).collect();
        let mut out = league.view(&league.everyone()?, &with)?;
        out["songs"] = json!(self.songs());
        out["starts"] = json!(picks.places().iter().map(|(key, role, song)| (place(key, role, song), picks.from(key, role, song))).collect::<BTreeMap<_, _>>());
        out["kinds"] = json!(KINDS.map(|role| (role, picks.kind(role, self.loudest()))).into_iter().collect::<BTreeMap<_, _>>());
        out["own"] = json!(picks.places().iter().map(|(key, role, song)| (place(key, role, song), picks.at(key, role, song, self.loudest()))).collect::<BTreeMap<_, _>>());
        out["loudest"] = json!(self.loudest());
        out["rtts"] = json!(picks.rtts);
        out["club_songs"] = json!(picks.clubs);
        out["player_songs"] = json!(picks.players);
        Ok(out)
    }

    /// Sets the songs for one role, in the order they were picked; none clears it.
    pub fn music_pick(&self, whose: Whose, role: &str, songs: &[String]) -> Res<()> {
        let roles = if matches!(whose, Whose::Club(_)) { CLUB_ROLES.as_slice() } else { PLAYER_ROLES.as_slice() };
        let here = self.songs();
        if !roles.contains(&role) {
            return Err("There is no such moment for a song.".into());
        }
        if let Some(gone) = songs.iter().find(|song| !here.contains(*song)) {
            return Err(format!("{gone} is not in the songs folder any more."));
        }
        let mut picks = self.picks()?;
        picks.spread();
        let set = |all: &mut Roles| if songs.is_empty() { all.remove(role); } else { all.insert(role.into(), songs.to_vec()); };
        match whose {
            Whose::Rtts => set(&mut picks.rtts),
            Whose::Club(club) => set(picks.clubs.entry(club.to_string()).or_default()),
            Whose::Man(man) => match picks.players.iter_mut().find(|p| p.man == man) {
                Some(picked) => set(&mut picked.songs),
                None => { let mut all = Roles::new(); set(&mut all); picks.players.push(Picked { man, songs: all }); }
            },
        }
        picks.players.retain(|p| !p.songs.is_empty());
        picks.clubs.retain(|_, songs| !songs.is_empty());
        let there: BTreeSet<String> = picks.places().iter().map(|(key, role, song)| place(key, role, song)).collect();
        picks.own.retain(|at, _| there.contains(at));
        picks.begins.retain(|at, _| there.contains(at));
        self.save_picks(&picks)
    }

    /// Where a song of somebody starts in one moment (`whose`), or everywhere.
    pub fn music_start(&self, kind: &str, whose: Option<&Whose>, song: &str, seconds: f64) -> Res<()> {
        if !self.songs().contains(song) || !(0.0..=LONGEST).contains(&seconds) {
            return Err("A song starts between 0 and 3600 seconds.".into());
        }
        let mut picks = self.picks()?;
        let seconds = (seconds * 10.0).round() / 10.0;
        if let Some(whose) = whose {
            let key = whose.key();
            if !picks.places().iter().any(|(k, r, s)| *k == key && r == kind && s == song) { return Err("That song is not in this list any more.".into()) }
            picks.begins.insert(place(&key, kind, song), seconds);
        } else {
            let end = format!("\t{song}");
            picks.begins.retain(|at, _| !at.ends_with(&end));
            if seconds == 0.0 { picks.starts.remove(song); } else { picks.starts.insert(song.into(), seconds); }
        }
        self.save_picks(&picks)
    }

    /// How loud the songs of a moment are, or one song of somebody in one moment (`whose`), in whole dB.
    pub fn music_volume(&self, kind: &str, whose: Option<&Whose>, song: &str, db: i32) -> Res<()> {
        let top = self.loudest();
        let least = if whose.is_none() { QUIETEST } else { SONG };
        if !(least..=top).contains(&db) { return Err(format!("The volume goes from {least} to +{top}.")) }
        let mut picks = self.picks()?;
        if !KINDS.contains(&kind) { return Err("There is no such moment for a song.".into()) }
        picks.spread();
        if let Some(whose) = whose {
            let key = whose.key();
            if !picks.places().iter().any(|(k, r, s)| *k == key && r == kind && s == song) { return Err("That song is not in this list any more.".into()) }
            if db == 0 { picks.own.remove(&place(&key, kind, song)); } else { picks.own.insert(place(&key, kind, song), db); }
        } else {
            // the one for all moments becomes theirs, and is gone
            picks.kinds = KINDS.iter().map(|role| ((*role).to_string(), if *role == kind { db } else { picks.kind(role, self.loudest()) })).filter(|(_, db)| *db != UNTOUCHED).collect();
            picks.volume = 0;
        }
        self.save_picks(&picks)
    }

    /// The top of the sliders, as the library that is there takes it.
    fn loudest(&self) -> i32 {
        [names::NOW, names::OLD].iter().find_map(|name| self.info(name).ok()?.loudest).map_or(LOUDEST, |db| db.clamp(0, MOST) / STEP * STEP)
    }

    /// The bytes of one song, for listening in the page.
    pub(crate) fn song(&self, name: &str) -> Option<Vec<u8>> {
        self.songs().contains(name).then(|| fs::read(self.songs_folder().join(name)).ok()).flatten()
    }

    /// The lines of the song list. Of several songs another one comes first each time (`turn`); the game goes on from there.
    fn song_list(&self, picks: &Picks, turn: usize) -> String {
        let (here, folder, top) = (self.songs(), self.songs_folder(), self.loudest());
        let mut out = String::new();
        let mut add = |key: &str, roles: &Roles| for (role, songs) in roles {
            let mut songs: Vec<&String> = songs.iter().filter(|song| here.contains(*song)).collect();
            if !songs.is_empty() {
                let first = turn % songs.len();
                songs.rotate_left(first);
            }
            for song in songs {
                // as loud as the game's own: nothing behind the start, as it always was
                let loud = match picks.together(key, role, song, top) { 0 => String::new(), db => format!("\t{db}") };
                out += &format!("{key}\t{role}\t{}\t{}{loud}\n", folder.join(song).display(), picks.from(key, role, song));
            }
        };
        add("rtts", &picks.rtts);
        for picked in &picks.players {
            add(&key_of(&picked.man), &picked.songs);
        }
        for (club, songs) in &picks.clubs {
            add(&format!("team:{club}"), songs);
        }
        out
    }

    /// Before PLAY: writes the song list, or takes it away when there are no songs. A list of somebody else stays.
    pub(crate) fn write_songs(&self) -> Res<()> {
        let path = self.program().join(LIST);
        let there = fs::read_to_string(&path).ok();
        if path.exists() && !there.as_ref().is_some_and(|text| text.starts_with(MARK)) {
            return Ok(());
        }
        let turn = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |t| t.as_secs() as usize);
        let picks = self.picks()?;
        let list = self.song_list(&picks, turn);
        match (list.is_empty(), there.is_some()) {
            (true, true) => at(fs::remove_file(&path), "take away", &path),
            (true, false) => Ok(()),
            (false, _) => write_text(&path, &format!("{MARK}\n{list}")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_start_of_its_own_in_each_list() {
        let mut p: Picks = serde_json::from_str(r#"{"rtts": {"walkup": ["a.mp3"], "homer": ["a.mp3"]}, "starts": {"a.mp3": 230.8}}"#).unwrap();
        assert_eq!((p.from("rtts", "walkup", "a.mp3"), p.from("rtts", "homer", "a.mp3")), (230.8, 230.8), "what was set before counts everywhere");
        p.begins.insert(place("rtts", "homer", "a.mp3"), 0.0);
        let p: Picks = serde_json::from_str(&serde_json::to_string(&p).unwrap()).unwrap();
        assert_eq!((p.from("rtts", "walkup", "a.mp3"), p.from("rtts", "homer", "a.mp3")), (230.8, 0.0));
    }
}
