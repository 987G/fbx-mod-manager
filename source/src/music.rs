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
use crate::{Loader, Res, at, read_json, write_text};

/// The song list, beside the game's program.
const LIST: &str = "music.tsv";
/// Its first line, by which the manager knows it as its own.
const MARK: &str = "#music+ of FBX Mod Manager";
const PLAYER_ROLES: [&str; 3] = ["walkup", "entrance", "homer"];
const CLUB_ROLES: [&str; 2] = ["homer", "inning"];
/// A start past an hour is a typo.
const LONGEST: f64 = 3600.0;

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
    starts: BTreeMap<String, f64>,
}

/// Whose songs they are.
#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Whose {
    Rtts,
    Club(usize),
    Man(Man),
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
        out["starts"] = json!(picks.starts);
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
        self.save_picks(&picks)
    }

    pub fn music_start(&self, song: &str, seconds: f64) -> Res<()> {
        if !self.songs().contains(song) || !(0.0..=LONGEST).contains(&seconds) {
            return Err("A song starts between 0 and 3600 seconds.".into());
        }
        let mut picks = self.picks()?;
        if seconds == 0.0 { picks.starts.remove(song); } else { picks.starts.insert(song.into(), (seconds * 10.0).round() / 10.0); }
        self.save_picks(&picks)
    }

    /// The bytes of one song, for listening in the page.
    pub(crate) fn song(&self, name: &str) -> Option<Vec<u8>> {
        self.songs().contains(name).then(|| fs::read(self.songs_folder().join(name)).ok()).flatten()
    }

    /// The lines of the song list. Of several songs another one comes first each time (`turn`); the game goes on from there.
    fn song_list(&self, picks: &Picks, turn: usize) -> String {
        let (here, folder) = (self.songs(), self.songs_folder());
        let mut out = String::new();
        let mut add = |key: &str, roles: &Roles| for (role, songs) in roles {
            let mut songs: Vec<&String> = songs.iter().filter(|song| here.contains(*song)).collect();
            if !songs.is_empty() {
                let first = turn % songs.len();
                songs.rotate_left(first);
            }
            for song in songs {
                out += &format!("{key}\t{role}\t{}\t{}\n", folder.join(song).display(), picks.starts.get(song).unwrap_or(&0.0));
            }
        };
        add("rtts", &picks.rtts);
        for picked in &picks.players {
            add(&format!("id:{}|{}", picked.man.number, picked.man.last), &picked.songs);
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
        let list = self.song_list(&self.picks()?, turn);
        match (list.is_empty(), there.is_some()) {
            (true, true) => at(fs::remove_file(&path), "take away", &path),
            (true, false) => Ok(()),
            (false, _) => write_text(&path, &format!("{MARK}\n{list}")),
        }
    }
}
