//! Puts mods into the game folder and takes them out again, byte for byte.
//!
//! A mod is a folder in `mods` with `mod.json` (name, version, description) and `files`, which mirrors the game
//! folder, or `env` in mod.json (switches FastballX is started with), or
//! `code.json` (places in the game's program, see code.rs), or `data.json` (places in the game's files, see data.rs),
//! or `parts` in mod.json with a library in `native` (see parts.rs). The game folder is read from FastballX's launcher.ini each time. Originals are kept once in `originals`,
//! notes in `state.json`; neither holds the game's path, so moving the game to another disk changes nothing.

mod added;
mod again;
mod backups;
mod careers;
pub mod choice;
mod clean;
mod code;
mod data;
pub mod dialog;
pub mod equipment;
mod fixes;
pub mod front;
mod import;
mod keep;
mod le90;
mod made;
mod menus;
pub mod motions;
pub mod music;
pub mod names;
mod net;
mod other;
mod pack;
mod parts;
mod picture;
pub mod port;
mod render;

mod report;
mod retired;
mod roster;
mod running;
mod saves;
mod sets;
mod take;
pub mod sha256;
mod share;
mod undo;
mod update;
mod zip;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead, BufReader, Read, Write};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use md5::{Digest, Md5};
use serde::{Deserialize, Serialize};

pub use parts::{Along, Group, Part, Shown};

/// Errors are sentences for the user.
pub type Res<T> = Result<T, String>;
/// File in the game folder ("FRONTEND/STATS/PLAYERS.BIN", upper case) -> md5.
type Sums = BTreeMap<String, String>;

/// The switches FastballX leaves to the player; a mod may set no others.
const SWITCHES: [&str; 3] = ["KYTY_", "ASTROHYBRID_", "APS5_"];
const TEMP: &str = ".ps5mod-new";
/// FastballX works on its own copies of these (engine/tools/make_run.py), so changing them here would do nothing.
const COPIED: [&str; 10] = [
    "EBOOT.BIN", "CHANGELIST.TXT", "FILELIST_PS5.BIN", "AMPR_EMU.INDEX", "SCE_SYS/", "SCE_MODULE/", "BOOT/",
    "FAKELIB/", "PS5/SCE_SYS/", "PS5/SCE_MODULE/",
];

#[derive(Deserialize)]
struct Config {
    fastballx: PathBuf,
    #[serde(default)]
    known_originals: Sums,
}

impl Config {
    /// Without config.json (a first start): FastballX beside the manager or around it. Not found: an empty path, and every
    /// question about the game answers that its folder has to be chosen.
    fn load(home: &Path) -> Res<Self> {
        let path = home.join("config.json");
        let mut config = if path.exists() { read_json(&path)? } else { Self { fastballx: PathBuf::new(), known_originals: Sums::new() } };
        if config.fastballx.as_os_str().is_empty() {
            let near = [Some(home.join("FastballX")), home.parent().map(Path::to_path_buf), home.parent().map(|up| up.join("FastballX"))];
            config.fastballx = near.into_iter().flatten().find(|folder| folder.join("FastballX.exe").is_file()).unwrap_or_default();
        }
        Ok(config)
    }
}

/// Notes in config.json where FastballX is, after a look whether it is really there.
pub fn choose_fastballx(home: &Path, folder: &Path) -> Res<()> {
    if !folder.join("FastballX.exe").is_file() {
        return Err(format!("FastballX.exe is not in {}. Choose the folder it is in.", folder.display()));
    }
    let path = home.join("config.json");
    let mut doc: serde_json::Value = if path.exists() { read_json(&path)? } else { serde_json::json!({}) };
    doc["fastballx"] = serde_json::json!(folder);
    write_text(&path, &serde_json::to_string_pretty(&doc).map_err(|e| e.to_string())?)
}

#[derive(Default, Serialize, Deserialize)]
struct State {
    originals: Sums,
    installed: BTreeMap<String, Sums>,
    /// The data mod whose bytes are being written right now. Still there after a power cut: "off" then repairs.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    writing: Option<String>,
    /// The code mods that are on, for after a repair or update of FastballX (again.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    code_on: Option<again::CodeOn>,
    #[serde(flatten)]
    more: parts::Notes,
}

#[derive(Deserialize)]
pub struct Info {
    pub name: String,
    pub version: String,
    pub description: String,
    /// Switches FastballX is started with while the mod is on, such as V-Sync.
    #[serde(default)]
    pub env: BTreeMap<String, String>,
    /// What the player is asked before the mod goes off, when that has a consequence for the saves.
    #[serde(default)]
    pub ask_off: Option<String>,
    /// The md5 of the game's own files this mod was made for. With another file in the game it does not go in.
    #[serde(default)]
    pub originals: Sums,
    /// The files are not in the mod's folder, they are made here from the player's own game: "equipment".
    #[serde(default)]
    pub makes: Option<String>,
    /// The part of another mod this one belongs to: it goes in and out with that part (menus.rs).
    #[serde(default)]
    pub part: Option<String>,
    /// How many dB louder than the game's own music the mod's library can play a song. More than that would count as none there.
    #[serde(default)]
    pub loudest: Option<i32>,
}

/// Whose file it is, judged by its md5.
#[derive(Debug, PartialEq)]
pub enum Owner {
    Original,
    Mod(String),
    Unknown,
    Missing,
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Mode {
    Off,
    On,
    Partly,
    Foreign,
}

/// A running game: what FastballX says about it, one JSON object per line.
pub struct Game {
    pub said: Box<dyn BufRead + Send>,
    pub pid: u32,
}

impl Game {
    fn until(&mut self, kind: &str) -> Res<serde_json::Value> {
        let mut line = String::new();
        while matches!(self.said.read_line(&mut line), Ok(n) if n > 0) {
            let event: serde_json::Value = serde_json::from_str(&line).unwrap_or_default();
            line.clear();
            if event["type"] == "error" {
                return Err(event["text"].as_str().unwrap_or("FastballX could not start the game.").to_string());
            }
            if event["type"] == kind {
                return Ok(event);
            }
        }
        Err("FastballX stopped without saying why. Open FastballX to see more.".into())
    }

    /// Waits for the end of the game; an error is what went wrong.
    pub fn wait(mut self) -> Res<()> {
        let end = self.until("ended")?;
        if end["ok"] == true {
            return Ok(());
        }
        Err(format!("The game ended with an error ({}). {}", end["code"].as_str().unwrap_or("?"), end["text"].as_str().unwrap_or("")))
    }
}

struct Job {
    rel: String,
    source: PathBuf,
    sum: String,
}

pub struct Loader {
    home: PathBuf,
    config: Config,
    state: State,
}

/// Adds what was being done to a system error.
fn at<T>(result: io::Result<T>, what: &str, path: &Path) -> Res<T> {
    result.map_err(|e| format!("Could not {what} {}: {e}", path.display()))
}

pub fn sum(path: &Path) -> Res<String> {
    let mut file = at(File::open(path), "read", path)?;
    let (mut hash, mut buffer) = (Md5::new(), vec![0; 1 << 20]);
    let size = at(file.metadata(), "read", path)?.len();
    let told = motions::Told::large("Checking the game's large files", size, true);
    let mut done = 0u64;
    loop {
        match at(file.read(&mut buffer), "read", path)? {
            0 => break,
            n => { hash.update(&buffer[..n]); done += n as u64; told.at(done); }
        }
    }
    Ok(hash.finalize().iter().map(|b| format!("{b:02x}")).collect())
}

fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Res<T> {
    let text = at(fs::read_to_string(path), "read", path)?;
    serde_json::from_str(text.trim_start_matches('\u{feff}')).map_err(|e| format!("{} is not right: {e}", path.display()))
}

/// The name beside the target that a new file has until it is complete.
fn beside(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(TEMP);
    name.into()
}

/// Copies to the name beside the target, down to the disk, and checks the copy.
fn copy_beside(source: &Path, target: &Path, want: &str) -> Res<PathBuf> {
    let part = beside(target);
    let copied = (|| {
        motions::copy(source, &part)?;
        let file = at(OpenOptions::new().write(true).open(&part), "write", &part)?;
        at(file.sync_all(), "write", &part)?;
        drop(file);
        if sum(&part)? == want { Ok(()) } else { Err(format!("The copy of {} came out wrong.", source.display())) }
    })();
    // a disk that ran full is not left full
    copied.inspect_err(|_| drop(fs::remove_file(&part)))?;
    Ok(part)
}

/// Writes a small text so that a power cut leaves the old one or the new one.
fn write_text(path: &Path, text: &str) -> Res<()> {
    let part = beside(path);
    let mut file = at(File::create(&part), "write", &part)?;
    let written = file.write_all(text.as_bytes()).and_then(|()| file.sync_all());
    drop(file);
    at(written.and_then(|()| fs::rename(&part, path)), "write", path).inspect_err(|_| drop(fs::remove_file(&part)))
}

fn copied(rel: &str) -> bool {
    COPIED.iter().any(|c| if c.ends_with('/') { rel.starts_with(c) } else { rel == *c })
}

fn collect(folder: &Path, out: &mut Vec<PathBuf>) -> Res<()> {
    for entry in at(fs::read_dir(folder), "read", folder)? {
        let path = at(entry, "read", folder)?.path();
        if path.is_dir() { collect(&path, out)? } else { out.push(path) }
    }
    Ok(())
}

impl Loader {
    pub fn new(home: &Path) -> Res<Self> {
        let state = home.join("state.json");
        Ok(Self {
            home: home.to_owned(),
            config: Config::load(home)?,
            state: if state.exists() { read_json(&state)? } else { State::default() },
        })
    }

    fn save(&self) -> Res<()> {
        let text = serde_json::to_string_pretty(&self.state).map_err(|e| e.to_string())?;
        write_text(&self.home.join("state.json"), &text)?;
        self.leave_note();
        Ok(())
    }

    // ---- where things are

    pub fn game(&self) -> Res<PathBuf> {
        let ini = self.config.fastballx.join("launcher.ini");
        let text = fs::read_to_string(&ini).map_err(|_| {
            if self.config.fastballx.as_os_str().is_empty() { "FastballX was not found. Choose its folder in SETTINGS.".into() }
            else { format!("FastballX was not found in {}. Choose its folder in SETTINGS.", self.config.fastballx.display()) }
        })?;
        let folder = text
            .lines()
            .filter_map(|line| line.trim_start_matches('\u{feff}').split_once('='))
            .find(|(key, _)| key.trim() == "game_folder")
            .map(|(_, value)| PathBuf::from(value.trim()))
            .filter(|folder| !folder.as_os_str().is_empty())
            .ok_or("FastballX does not know the game folder yet. Start it once and choose the folder.")?;
        if !folder.join("eboot.bin").is_file() {
            return Err(format!("The game is not in {}. Start FastballX and choose the game folder there.", folder.display()));
        }
        Ok(folder)
    }

    /// Windows gives no write access to a running program, and starts none while someone holds that access: with the
    /// returned file open the game is closed and stays closed.
    pub fn hold_game_closed(&self) -> Res<Option<File>> {
        let exe = self.program().join("mlb26.exe");
        match OpenOptions::new().read(true).write(true).open(&exe) {
            Ok(file) => Ok(Some(file)),
            Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(e) if matches!(e.raw_os_error(), Some(5 | 32)) => {
                Err("The game is running. Close it first, then try again.".into())
            }
            Err(e) => Err(format!("Could not check whether the game runs: {e}")),
        }
    }

    pub fn mods(&self) -> Res<Vec<String>> {
        let folder = self.home.join("mods");
        let mut out = Vec::new();
        if !folder.exists() {
            return Ok(out); // a first start without any mods
        }
        for entry in at(fs::read_dir(&folder), "read", &folder)? {
            let entry = at(entry, "read", &folder)?;
            if entry.path().join("mod.json").is_file() {
                out.push(entry.file_name().to_string_lossy().into_owned());
            }
        }
        out.sort();
        Ok(out)
    }

    pub fn info(&self, name: &str) -> Res<Info> {
        let mut info: Info = read_json(&self.home.join("mods").join(name).join("mod.json"))?;
        // our own versions that are not public keep the old folder and its texts: nobody has to see that
        if names::is(name) { info.name = names::NOW.into(); info.description = names::shown(&info.description).into(); }
        match info.env.keys().find(|key| !SWITCHES.iter().any(|s| key.starts_with(s))) {
            Some(key) => Err(format!("{name} wants to set {key}, which is not one of FastballX's switches.")),
            None => Ok(info),
        }
    }

    /// The mod's own notes.txt, or nothing.
    pub fn notes(&self, name: &str) -> String {
        fs::read_to_string(self.home.join("mods").join(name).join("notes.txt")).unwrap_or_default()
    }

    pub fn fastballx_version(&self) -> String {
        let text = fs::read_to_string(self.config.fastballx.join("VERSION")).unwrap_or_default();
        text.split('+').next().unwrap_or_default().trim().to_string()
    }

    fn ini(&self, key: &str) -> Option<String> {
        let text = fs::read_to_string(self.config.fastballx.join("launcher.ini")).ok()?;
        text.lines().filter_map(|l| l.trim_start_matches('\u{feff}').split_once('=')).find(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().to_string())
    }

    /// The switches of all mods that are on.
    pub fn env(&self) -> Res<BTreeMap<String, String>> {
        let mut out = BTreeMap::new();
        for name in self.mods()?.into_iter().filter(|name| !picture::is_old(name)) {
            let Ok(info) = self.info(&name) else { continue }; // a broken mod does not stop PLAY
            if !info.env.is_empty() && self.mode(&name)? != Mode::Off {
                out.extend(info.env);
            }
        }
        self.add_vsync(&mut out)?;
        Ok(out)
    }

    /// Opens FastballX's own window, for its settings, saves and repairs.
    pub fn open_fastballx(&self) -> Res<()> {
        let exe = self.config.fastballx.join("FastballX.exe");
        let started = Command::new(&exe).current_dir(&self.config.fastballx).envs(self.env()?).spawn();
        at(started, "start", &exe).map(|_| ())
    }

    /// Starts the game with FastballX's own command, the one its PLAY button uses, and returns once the game runs.
    /// The game goes on when this program ends.
    pub fn play(&mut self) -> Res<Game> {
        self.game()?;
        if !self.program().join("mlb26.exe").is_file() {
            return Err("FastballX has not built the game yet. Open FastballX once and let it do that.".into());
        }
        self.before_start()?;
        let engine = self.config.fastballx.join("engine");
        let python = engine.join("python").join("python.exe");
        let mut command = Command::new(&python);
        command.args(["-I", "-X", "utf8", "-m", "installer", "play"]);
        if let Some(size) = self.ini("resolution").filter(|size| !size.is_empty()) {
            command.args(["--resolution", &size]);
        }
        command.current_dir(&engine).envs(self.env()?).creation_flags(0x0800_0000); // no console window
        command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null());
        let mut child = at(command.spawn(), "start", &python)?;
        let said = Box::new(BufReader::new(child.stdout.take().ok_or("FastballX gave no answer.")?));
        let mut game = Game { said, pid: 0 };
        game.pid = game.until("started")?["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()).unwrap_or(0);
        Ok(game)
    }

    /// The places a code mod changes in the game's program; none for other mods.
    pub fn code(&self, name: &str) -> Res<Vec<code::Place>> {
        code::read(&self.home.join("mods").join(name).join("code.json"))
    }

    /// The first other code mod in the program that touches one of these places.
    fn code_rival(&self, name: &str, places: &[code::Place]) -> Res<Option<String>> {
        for other in self.mods()?.into_iter().filter(|other| other != name) {
            // a broken mod cannot be judged, and does not stop the others
            let Ok(theirs) = self.code(&other) else { continue };
            if code::overlap(places, &theirs) && code::mode(&self.program(), &theirs)? == Mode::On {
                return Ok(Some(other));
            }
        }
        Ok(None)
    }

    /// The places a data mod changes inside the game's files; none for other mods.
    pub fn data(&self, name: &str) -> Res<Vec<data::Place>> {
        let places = data::read(&self.home.join("mods").join(name))?;
        if let Some(p) = places.iter().find(|p| copied(&p.file)) {
            return Err(format!("{name}: {} cannot be changed this way, FastballX uses its own copy of it.", p.file));
        }
        Ok(places)
    }

    /// Where the old bytes of a data mod are kept.
    fn safe(&self, name: &str) -> PathBuf {
        self.home.join("originals").join("places").join(format!("{name}.bin"))
    }

    /// Whether writing this mod was interrupted.
    fn cut_off(&self, name: &str) -> bool {
        self.state.writing.as_deref() == Some(name)
    }

    /// Saves the old bytes, notes the mod, writes, and takes the note away. The caller holds the game closed.
    fn write_places(&mut self, name: &str, places: &[data::Place], on: bool) -> Res<usize> {
        if let Some(other) = self.state.writing.clone().filter(|other| other != name) {
            return Err(format!("Changing {other} was interrupted. Turn {other} off first."));
        }
        let (game, safe) = (self.game()?, self.safe(name));
        let repair = self.cut_off(name) && !on;
        let work = data::prepare(&game, &safe, places, on, repair)?;
        if !work.is_empty() {
            self.state.writing = Some(name.to_string());
            self.save()?;
            data::write(&game, &safe, places, &work, on)?;
        }
        if self.state.writing.is_some() && (on || repair || !work.is_empty()) {
            self.state.writing = None;
            self.save()?;
        }
        Ok(work.len())
    }

    /// The first mod that is on and has one of these places: another data mod, or one that replaces the whole file.
    fn data_rival(&self, name: &str, places: &[data::Place]) -> Res<Option<String>> {
        let files = data::files(places);
        for (other, theirs) in &self.state.installed {
            if other != name && files.iter().any(|f| theirs.contains_key(f)) && self.mode(other)? != Mode::Off {
                return Ok(Some(other.clone()));
            }
        }
        for other in self.mods()?.into_iter().filter(|other| other != name) {
            // a broken mod cannot be judged, and does not stop the others
            let Ok(theirs) = self.data(&other) else { continue };
            if data::overlap(places, &theirs) && matches!(data::mode(&self.game()?, &self.safe(&other), &theirs), Mode::On | Mode::Partly) {
                return Ok(Some(other));
            }
        }
        Ok(None)
    }

    /// The first data mod that is on and changes something inside this file.
    fn data_mod_in(&self, rel: &str) -> Res<Option<String>> {
        for other in self.mods()? {
            let Ok(theirs) = self.data(&other) else { continue };
            if theirs.iter().any(|p| p.file == rel) && matches!(data::mode(&self.game()?, &self.safe(&other), &theirs), Mode::On | Mode::Partly) {
                return Ok(Some(other));
            }
        }
        Ok(None)
    }

    /// FastballX's folder with the converted game.
    fn program(&self) -> PathBuf {
        self.config.fastballx.join("game")
    }

    pub fn files(&self, name: &str) -> Res<BTreeMap<String, PathBuf>> {
        if self.has_parts(name)? {
            return Ok(BTreeMap::new());
        }
        if let Some(made) = self.made_files(name)? {
            return Ok(made);
        }
        let root = self.home.join("mods").join(name).join("files");
        let has_code = !self.code(name)?.is_empty();
        if has_code && root.exists() {
            return Err(format!("{name} has both files and code.json. Make two mods of it."));
        }
        let has_data = !self.data(name)?.is_empty();
        if has_data && (has_code || root.exists()) {
            return Err(format!("{name} has data.json and files or code.json. Make two mods of it."));
        }
        let no_files = !root.exists() && (has_code || has_data || !self.info(name)?.env.is_empty());
        let mut paths = Vec::new();
        if !no_files {
            collect(&root, &mut paths)?;
        }
        let mut out = BTreeMap::new();
        for path in paths {
            let rel = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().replace('\\', "/").to_uppercase();
            if copied(&rel) {
                return Err(format!("{name}: {rel} cannot be changed this way, FastballX uses its own copy of it."));
            }
            out.insert(rel, path);
        }
        if out.is_empty() && !no_files {
            return Err(format!("{name} has nothing in its files folder."));
        }
        Ok(out)
    }

    fn pick(&self, name: &str) -> Res<String> {
        let all: BTreeSet<String> = self.mods()?.into_iter().chain(self.state.installed.keys().cloned()).chain(self.noted()).collect();
        all.into_iter()
            .find(|m| m.to_lowercase() == name.to_lowercase())
            .ok_or_else(|| format!("There is no mod called \"{name}\"."))
    }

    pub(crate) fn original(&self, rel: &str) -> PathBuf {
        self.home.join("originals").join(rel)
    }

    /// The md5 of the game's file as it is now, and whose it is. A file never seen before counts as the original,
    /// unless config.json knows better.
    pub fn look(&self, rel: &str) -> Res<(String, Owner)> {
        let path = self.game()?.join(rel);
        if !path.is_file() {
            return Ok((String::new(), Owner::Missing));
        }
        let now = sum(&path)?;
        if let Some((name, _)) = self.state.installed.iter().find(|(_, files)| files.get(rel) == Some(&now)) {
            return Ok((now, Owner::Mod(name.clone())));
        }
        let want = self.state.originals.get(rel).or_else(|| self.config.known_originals.get(rel));
        let owner = if want.is_none_or(|w| *w == now) { Owner::Original } else { Owner::Unknown };
        Ok((now, owner))
    }

    pub fn mode(&self, name: &str) -> Res<Mode> {
        if let Some(mode) = self.parts_mode(name)? {
            return Ok(mode);
        }
        let places = self.code(name)?;
        if !places.is_empty() {
            let mode = code::mode(&self.program(), &places)?;
            let rival = mode == Mode::Foreign && self.code_rival(name, &places)?.is_some();
            return Ok(if rival { Mode::Off } else { mode });
        }
        let places = self.data(name)?;
        if !places.is_empty() {
            let mode = data::mode(&self.game()?, &self.safe(name), &places);
            if mode == Mode::Foreign && self.cut_off(name) {
                return Ok(Mode::Partly);
            }
            let rival = mode == Mode::Foreign && self.data_rival(name, &places)?.is_some();
            return Ok(if rival { Mode::Off } else { mode });
        }
        let (mut ours, mut originals) = (0, 0);
        let Some(files) = self.state.installed.get(name) else { return Ok(Mode::Off) };
        if files.is_empty() {
            return Ok(Mode::On); // a mod of switches only
        }
        if self.is_moving(name) {
            return Ok(Mode::Partly);
        }
        let game = self.game()?;
        for rel in files.keys() {
            if self.unchanged(rel, &game.join(rel)) {
                ours += 1; // a file of a gigabyte is not read each time somebody looks
                continue;
            }
            match self.look(rel)?.1 {
                Owner::Original => originals += 1,
                Owner::Mod(m) if m == name => ours += 1,
                _ => return Ok(Mode::Foreign),
            }
        }
        Ok(match (ours, originals) {
            (0, _) => Mode::Off,
            (_, 0) if self.sizes_fit(name)? => Mode::On,
            _ => Mode::Partly,
        })
    }

    /// Every file any mod here touches, for the status command.
    pub fn touched(&self) -> Res<BTreeSet<String>> {
        let mut out: BTreeSet<String> = self.state.originals.keys().cloned().collect();
        for name in self.mods()? {
            out.extend(self.files(&name)?.into_keys());
        }
        Ok(out)
    }

    // ---- doing it

    /// Makes sure the safety copy of the game's own file is there, before the file is changed.
    fn keep_original(&mut self, game: &Path, rel: String, now: String) -> Res<()> {
        let safe = self.original(&rel);
        if !(safe.is_file() && sum(&safe)? == now) {
            if let Some(folder) = safe.parent() {
                at(fs::create_dir_all(folder), "make", folder)?;
            }
            let part = copy_beside(&game.join(&rel), &safe, &now).map_err(|e| format!("{e} Nothing was changed."))?;
            at(fs::rename(&part, &safe), "write", &safe)?;
        }
        self.state.originals.insert(rel, now);
        Ok(())
    }

    /// Writes and checks every new file beside its target before the first one is swapped in.
    fn swap(&self, jobs: &[Job]) -> Res<()> {
        let game = self.game()?;
        let result = self.swap_in(&game, jobs);
        if result.is_err() {
            for job in jobs {
                let _ = fs::remove_file(beside(&game.join(&job.rel)));
            }
        }
        result
    }

    fn swap_in(&self, game: &Path, jobs: &[Job]) -> Res<()> {
        for job in jobs {
            let part = copy_beside(&job.source, &game.join(&job.rel), &job.sum)
                .map_err(|e| format!("{e} Nothing was changed."))?;
            // the game's own index lists file times: keep the original's
            let time = at(fs::metadata(self.original(&job.rel)).and_then(|m| m.modified()), "read", &part)?;
            at(OpenOptions::new().write(true).open(&part).and_then(|f| f.set_modified(time)), "write", &part)?;
        }
        for (done, job) in jobs.iter().enumerate() {
            let target = game.join(&job.rel);
            fs::rename(beside(&target), &target).map_err(|e| {
                format!("{} could not be replaced ({e}); {done} of {} files were. Turn the mod off to get the \
                         originals back.", job.rel, jobs.len())
            })?;
        }
        for job in jobs {
            if sum(&game.join(&job.rel))? != job.sum {
                return Err(format!("{} did not arrive as it should. Turn the mod off.", job.rel));
            }
        }
        Ok(())
    }

    /// Returns how many files (or places in the program) were changed.
    pub fn install(&mut self, name: &str) -> Res<usize> {
        let name = self.pick(name)?;
        let files = self.files(&name)?;
        if let Some(other) = self.replaced_by(&name)? {
            return Err(format!("{other} already does what {name} does. Turn off {other} first."));
        }
        if !files.is_empty() || self.by_parts(&name) {
            self.no_other_manager()?;
        }
        let env = self.info(&name)?.env;
        if !picture::is_old(&name) && self.vsync_rival(&env)? {
            return Err(format!("{name} and V-Sync in SETTINGS both set the same switch. Turn off V-Sync there first."));
        }
        for other in self.mods()?.iter().filter(|other| **other != name && !picture::is_old(other)) {
            let Ok(theirs) = self.info(other) else { continue };
            if theirs.env.keys().any(|key| env.contains_key(key)) && self.mode(other)? != Mode::Off {
                return Err(format!("{name} and {other} both set the same switch. Turn off {other} first."));
            }
        }
        if self.by_parts(&name) {
            // the roster first: when it cannot go in, nothing else is changed
            let before = self.rosters_on(&name)?;
            let want = self.wanted_roster(&name, &self.wishes_now(&name)?)?;
            self.put_roster(&name, want.as_deref())?;
            let count = self.parts_on(&name).inspect_err(|_| drop(self.put_roster(&name, before.first().map(String::as_str))))?;
            self.along_in(&name);
            return Ok(count);
        }
        let places = self.code(&name)?;
        if !places.is_empty() {
            let held = self.hold_game_closed()?;
            if let Some(other) = self.code_rival(&name, &places)? {
                return Err(format!("{name} and {other} both change the same place in the game. Turn off {other} first."));
            }
            return code::switch(&self.program(), &self.home.join("originals").join("program"), self.game().ok().as_deref(), held, &places, true)
                .inspect(|_| drop(self.remember_code(&name, true)));
        }
        let places = self.data(&name)?;
        if !places.is_empty() {
            let _closed = self.hold_game_closed()?;
            if let Some(other) = self.data_rival(&name, &places)? {
                return Err(format!("{name} and {other} both change the same place in the game. Turn off {other} first."));
            }
            return self.write_places(&name, &places, true);
        }
        if files.is_empty() {
            self.state.installed.insert(name, Sums::new()); // counts from the next start of the game
            self.save()?;
            return Ok(0);
        }
        let closed = self.hold_game_closed()?;
        let game = self.game()?;
        if self.info(&name)?.makes.is_some() {
            if self.mode(&name)? == Mode::On {
                return Ok(0); // what was made may be gone by now
            }
            self.make(&name)?;
        }
        if self.other_sizes(&files)? {
            if closed.is_none() {
                return Err("FastballX has not built the game yet. Open FastballX once and let it do that.".into());
            }
            for (rel, md5) in self.info(&name)?.originals {
                self.config.known_originals.entry(rel.to_uppercase()).or_insert(md5);
            }
            return self.set_sized(&name, &files);
        }
        let mut jobs = Vec::new();
        let mut new = Sums::new();
        let mut before = Sums::new();
        let active = self.mode(&name)? != Mode::Off;
        for (rel, source) in files {
            for (other, theirs) in &self.state.installed {
                if *other != name && theirs.contains_key(&rel) && self.mode(other)? != Mode::Off {
                    return Err(format!("{name} and {other} both change {rel}. Turn off {other} first."));
                }
            }
            if let Some(other) = self.data_mod_in(&rel)? {
                return Err(format!("{name} and {other} both change {rel}. Turn off {other} first."));
            }
            let want = sum(&source)?;
            new.insert(rel.clone(), want.clone());
            let (now, owner) = self.look(&rel)?;
            match owner {
                Owner::Missing => return Err(format!("The game has no file {rel}. Nothing was changed.")),
                Owner::Mod(_) => continue, // checked against the noted form below
                Owner::Unknown => {
                    return Err(format!("{rel} is neither the original nor from one of these mods: something else \
                                        changed it. Nothing was changed."));
                }
                Owner::Original => {}
            }
            before.insert(rel.clone(), now);
            jobs.push(Job { rel, source, sum: want });
        }
        if active && self.state.installed.get(&name) != Some(&new) {
            return Err(format!("{name} is on in an older form. Turn it off first, then on again."));
        }
        for (rel, now) in before {
            self.keep_original(&game, rel, now)?;
        }
        // noted before the swap: after a power cut every file is still known
        self.hold_on(&new, true);
        self.state.installed.insert(name, new);
        self.save()?;
        self.swap(&jobs)?;
        Ok(jobs.len())
    }

    /// Returns how many files were put back.
    pub fn uninstall(&mut self, name: &str) -> Res<usize> {
        let name = self.pick(name)?;
        if self.by_parts(&name) {
            self.along_out(&name, &parts::Wishes::new())?;
            let before = self.rosters_on(&name).unwrap_or_default();
            if !before.is_empty() && self.library_there(&name)? {
                self.put_roster(&name, None)?; // off means the game as it was made; the pick is kept
            }
            return self.parts_off(&name).inspect_err(|_| {
                drop(self.put_roster(&name, before.first().map(String::as_str)));
                self.along_in(&name);
            });
        }
        let places = self.code(&name)?;
        if !places.is_empty() {
            let held = self.hold_game_closed()?;
            if self.mode(&name)? == Mode::Off {
                self.remember_code(&name, false)?;
                return Ok(0);
            }
            return code::switch(&self.program(), &self.home.join("originals").join("program"), self.game().ok().as_deref(), held, &places, false)
                .inspect(|_| drop(self.remember_code(&name, false)));
        }
        let places = self.data(&name)?;
        if !places.is_empty() {
            let _closed = self.hold_game_closed()?;
            if self.mode(&name)? == Mode::Off && !self.cut_off(&name) {
                return Ok(0);
            }
            return self.write_places(&name, &places, false);
        }
        let only_switches = self.state.installed.get(&name).is_some_and(|files| files.is_empty());
        let _closed = if only_switches { None } else { self.hold_game_closed()? };
        if self.is_moving(&name) || self.is_sized(&name)? {
            return self.set_sized(&name, &BTreeMap::new());
        }
        let mut jobs = Vec::new();
        for rel in self.state.installed.get(&name).into_iter().flat_map(|files| files.keys()) {
            match self.look(rel)?.1 {
                Owner::Original => continue,
                Owner::Mod(m) if m == name => {}
                _ => return Err(format!("{rel} was changed by something else since. Nothing was changed.")),
            }
            let source = self.original(rel);
            let want = self.state.originals.get(rel).cloned().unwrap_or_default();
            if !source.is_file() || sum(&source)? != want {
                return Err(format!("The safety copy of {rel} is missing or damaged. Nothing was changed."));
            }
            jobs.push(Job { rel: rel.clone(), source, sum: want });
        }
        self.swap(&jobs)?;
        if let Some(files) = self.state.installed.remove(&name) {
            self.save()?;
            self.let_go(files.keys());
        }
        Ok(jobs.len())
    }
}
