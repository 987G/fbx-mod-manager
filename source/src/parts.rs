//! Mods made of parts: `mod.json` lists parts the player switches one by one, and `native` brings the library
//! (version.dll, beside the game's program) that does the work inside the game.
//!
//! The manager only writes which parts are wanted; the library answers at each start of the game. The library's md5 is
//! noted in state.json before it is swapped in, so after a power cut the file there is still known as ours or as the
//! one from before.
//!
//! A part can also have files for the game folder, in the mod's `game` folder. They follow the part's switch and, unlike
//! those of whole-file mods, may have another size: the game believes FastballX's list of files about that, so the size
//! there changes with them.
//!
//! Files only the library itself reads lie in `native/simpp` and go to a folder of that name beside the library. They
//! come and go with the whole mod and are noted with it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::{Job, Loader, Mode, Owner, Res, Sums, at, TEMP, beside, collect, copied, copy_beside, read_json, saves, sum, write_text};
use crate::choice::{self, Roster};

const DLL: &str = "version.dll";
/// FastballX's own copy of the game's list of files and their sizes.
const LIST: &str = "app0/FILELIST_PS5.BIN";
/// The folder beside the library for files of its own. The library also writes there itself.
pub(crate) const OWN: &str = "simpp";
pub(crate) const WISHES: &str = talk::WISHES;
/// Part id -> on.
pub(crate) type Wishes = BTreeMap<String, bool>;
/// File systems round times: a report this much older than the start still counts as from that start.
const SLACK: Duration = Duration::from_secs(5);
/// Size and time of a file.
type Stamp = (u64, u64);

/// The two text files the manager and the library talk through. All that is known about their form is here.
mod talk {
    use std::collections::BTreeMap;

    /// Which parts are wanted. A missing file or line means off.
    pub const WISHES: &str = "simulation.ini";
    /// What became of them, written at each start of the game.
    pub const ANSWERS: &str = "logs/simulation.status";

    /// What the library writes into its own folder.
    pub const DIARY: &str = "status.txt";

    /// Whether a file of the library can have this name: plain, and none of the names used for talking.
    pub fn is_file_name(name: &str) -> bool {
        let taken = [WISHES, ANSWERS, DIARY].iter().filter_map(|path| path.rsplit('/').next()).any(|t| t.eq_ignore_ascii_case(name));
        let plain = name.bytes().all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b));
        plain && !taken && !name.starts_with('.') && !name.ends_with('.') && !name.to_ascii_lowercase().ends_with(super::TEMP)
    }

    /// Whether a part can have this id. "version" is a line of its own in the answers.
    pub fn is_id(id: &str) -> bool {
        !id.is_empty() && id != "version" && id.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
    }

    pub fn write<'a>(parts: impl Iterator<Item = (&'a str, bool)>) -> String {
        parts.map(|(id, on)| format!("{id}={}\n", u8::from(on))).collect()
    }

    /// The parts with a sentence, and whether they started. None: the answers are about another version.
    pub fn read(text: &str, version: &str) -> Option<BTreeMap<String, (bool, String)>> {
        let lines = || text.trim_start_matches('\u{feff}').lines().filter_map(|line| line.split_once('\t'));
        if lines().find(|(key, _)| *key == "version")?.1.trim() != version {
            return None;
        }
        let answers = lines().filter_map(|(id, rest)| Some((id, rest.split_once('\t')?))).filter(|(_, (word, _))| ["on", "off"].contains(word));
        let said = answers.map(|(id, (word, why))| (id.to_string(), (word == "on", why.trim().to_string())));
        Some(said.filter(|(_, (_, why))| !why.is_empty()).collect())
    }
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Group {
    pub id: String,
    pub name: String,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Part {
    pub id: String,
    pub group: String,
    pub name: String,
    pub about: String,
    #[serde(default)]
    pub needs: Vec<String>,
    /// Not ready: shown as coming later, always off.
    pub ready: bool,
    /// "off": a new part that waits for the player to switch it on. Without it, a new part starts on.
    #[serde(default, skip_serializing)]
    start: Option<String>,
    /// Files in the game folder that belong to this part ("PS4/ANIMATION/X.BBS").
    #[serde(default, skip_serializing)]
    files: Vec<String>,
}

#[derive(Deserialize)]
struct Raw {
    version: String,
    #[serde(default)]
    groups: Vec<Group>,
    parts: Option<Vec<Part>>,
    #[serde(default)]
    replaces: BTreeMap<String, Vec<String>>,
    #[serde(default)]
    known_dlls: Vec<String>,
    #[serde(default)]
    rosters: Vec<Roster>,
}

/// The checked mod.json of a mod with parts.
struct Doc {
    version: String,
    groups: Vec<Group>,
    parts: Vec<Part>,
    replaces: BTreeMap<String, Vec<String>>,
    known_dlls: Vec<String>,
    rosters: Vec<Roster>,
}

/// A part as the page and the command line show it.
#[derive(Serialize)]
pub struct Shown {
    #[serde(flatten)]
    pub part: Part,
    pub on: bool,
    /// Why the library did not start it, only while that answer still counts.
    pub problem: Option<String>,
    /// What the library says about a part it did start, under the same conditions.
    pub remark: Option<String>,
}

/// Names of the parts that went along with the ones asked for.
#[derive(Debug, Default, PartialEq, Serialize)]
pub struct Along {
    pub also_on: Vec<String>,
    pub also_off: Vec<String>,
}

/// The library of a mod that was put into FastballX's game folder.
#[derive(Clone, Serialize, Deserialize)]
struct Library {
    version: String,
    new: String,
    /// The md5 of an earlier library of ours that was there. "Off" and a failed "on" bring it back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    was: Option<String>,
    /// The files in the library's own folder: name -> md5.
    #[serde(default, skip_serializing_if = "Sums::is_empty")]
    own: Sums,
}

/// What state.json keeps for mods with parts.
#[derive(Default, Serialize, Deserialize)]
pub struct Notes {
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    libraries: BTreeMap<String, Library>,
    /// A ready part that is missing here is new and starts on, unless mod.json says `"start": "off"`.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    parts: BTreeMap<String, Wishes>,
    /// The roster that is picked (choice.rs). None: not yet.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) roster: Option<String>,
    /// Files of ours as they were at their last full check. While that matches, looking reads no whole files.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    stamps: BTreeMap<String, Stamp>,
    /// The mod whose game files are being changed right now. Still there after a power cut or an error.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    moving: Option<String>,
    /// Mod -> the start of the last game PLAY began in which its library did not report, in seconds since 1970.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    silent: BTreeMap<String, u64>,
    /// A mod that belongs to a part (menus.rs) -> what kept it out of the game.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub(crate) left_out: BTreeMap<String, String>,
    /// Mod -> the version whose first PLAY had a backup of the saves.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    backed_up: BTreeMap<String, String>,
    /// The folders in `saves` this program made, oldest first. Only these are ever deleted.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub(crate) backups: Vec<String>,
    /// The mod whose card still has to say that the saves were backed up.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    backup_unsaid: Option<String>,
}

impl Doc {
    fn ready(&self) -> impl Iterator<Item = &Part> {
        self.parts.iter().filter(|p| p.ready)
    }

    /// These parts and everything they need.
    fn with_needs(&self, mut ids: BTreeSet<String>) -> BTreeSet<String> {
        loop {
            let users = self.parts.iter().filter(|p| ids.contains(&p.id));
            let more: Vec<String> = users.flat_map(|p| &p.needs).filter(|n| !ids.contains(*n)).cloned().collect();
            if more.is_empty() {
                return ids;
            }
            ids.extend(more);
        }
    }

    /// These parts and every ready one that cannot be on without them.
    fn with_users(&self, mut ids: BTreeSet<String>) -> BTreeSet<String> {
        loop {
            let users = self.ready().filter(|p| !ids.contains(&p.id) && p.needs.iter().any(|n| ids.contains(n)));
            let more: Vec<String> = users.map(|p| p.id.clone()).collect();
            if more.is_empty() {
                return ids;
            }
            ids.extend(more);
        }
    }

    /// The first thing that is wrong with it.
    fn fault(&self) -> Option<String> {
        let plain = |c: char| c.is_ascii_alphanumeric() || ".+-_".contains(c);
        if self.version.is_empty() || !self.version.chars().all(plain) {
            return Some(format!("the version \"{}\"", self.version)); // it becomes part of a folder name
        }
        if self.parts.is_empty() {
            return Some("it names no parts".into());
        }
        let mut seen = BTreeSet::new();
        for id in self.parts.iter().map(|p| p.id.as_str()) {
            if !talk::is_id(id) {
                return Some(format!("the part id \"{id}\""));
            }
            if !seen.insert(id) {
                return Some(format!("two parts have the id {id}"));
            }
        }
        for p in &self.parts {
            if !self.groups.iter().any(|g| g.id == p.group) {
                return Some(format!("{} is in the group {}, which does not exist", p.id, p.group));
            }
            for need in &p.needs {
                match self.parts.iter().find(|other| other.id == *need) {
                    None => return Some(format!("{} needs {need}, which does not exist", p.id)),
                    Some(other) if p.ready && !other.ready => return Some(format!("{} needs {need}, which is not ready", p.id)),
                    Some(_) => {}
                }
            }
        }
        // set aside every part whose needs are all set aside; what stays needs itself in the end
        let mut left: Vec<&Part> = self.parts.iter().collect();
        loop {
            let ids: BTreeSet<&str> = left.iter().map(|p| p.id.as_str()).collect();
            let count = left.len();
            left.retain(|p| p.needs.iter().any(|n| ids.contains(n.as_str())));
            if left.len() == count {
                break;
            }
        }
        if let Some(p) = left.first() {
            return Some(format!("the needs of {} go round in a circle", p.id));
        }
        let mut claimed = BTreeSet::new();
        for file in self.parts.iter().flat_map(|p| &p.files) {
            let odd = file.contains([':', '\\']) || file.split('/').any(|part| part.is_empty() || part.starts_with('.'));
            if odd || copied(file) || !claimed.insert(file) {
                return Some(format!("the file name {file}"));
            }
        }
        let stray = self.replaces.values().flatten().find(|id| !seen.contains(id.as_str()));
        stray.map(|id| format!("replaces names {id}, which does not exist"))
    }
}

fn stamp(path: &Path) -> Option<Stamp> {
    let meta = fs::metadata(path).ok()?;
    let time = meta.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((meta.len(), u64::try_from(time.as_nanos()).ok()?))
}

/// Where the size of a file stands in the list ("<path>\0<size in digits>\0"). None unless it is there exactly once.
fn size_in(list: &[u8], rel: &str) -> Option<std::ops::Range<usize>> {
    let key = [rel.as_bytes(), b"\0"].concat();
    // the end of the entry before it, so that no longer path is taken for this one
    let own = |start: usize| start == 0 || matches!(list[start - 1], 0 | b'\r' | b'\n');
    let mut hits = list.windows(key.len()).enumerate().filter(|(start, w)| *w == key && own(*start)).map(|(start, _)| start + key.len());
    let (start, None) = (hits.next()?, hits.next()) else { return None };
    let digits = list[start..].iter().take_while(|b| b.is_ascii_digit()).count();
    (digits > 0 && list.get(start + digits) == Some(&0)).then_some(start..start + digits)
}

fn size(path: &Path) -> Res<u64> {
    at(fs::metadata(path), "read", path).map(|m| m.len())
}

/// What the stamp of a file in the library's own folder is noted under. Files of the game have upper case names there.
fn own_key(file: &str) -> String {
    format!("{OWN}/{file}")
}

/// Whether a stamp is one of the library or its own files.
fn of_library(key: &str) -> bool {
    key == DLL || key.strip_prefix(OWN).is_some_and(|rest| rest.starts_with('/'))
}

fn same(a: &str, b: &str) -> bool {
    a.to_lowercase() == b.to_lowercase()
}

impl Loader {
    pub(crate) fn rosters_in(&self, name: &str) -> Res<Vec<Roster>> {
        let mut all = self.parts(name)?.map(|doc| doc.rosters).unwrap_or_default();
        if !all.is_empty() { all.extend(self.added_rosters()); } // a mod that has a choice of rosters offers these too
        Ok(all)
    }

    pub(crate) fn wishes_now(&self, name: &str) -> Res<Wishes> {
        let doc = self.parts(name)?.ok_or_else(|| format!("{name} has no parts."))?;
        self.wishes(name, &doc)
    }

    pub(crate) fn library_there(&self, name: &str) -> Res<bool> {
        Ok(self.library_mode(name, true)? != Mode::Off)
    }

    pub(crate) fn library_on(&self, name: &str) -> Res<bool> {
        Ok(self.library_mode(name, true)? == Mode::On)
    }

    /// The parts of a mod; None for the other kinds.
    fn parts(&self, name: &str) -> Res<Option<Doc>> {
        let folder = self.home.join("mods").join(name);
        let path = folder.join("mod.json");
        if !path.is_file() {
            return Ok(None);
        }
        let raw: Raw = read_json(&path)?;
        let Some(mut parts) = raw.parts else { return Ok(None) };
        for file in parts.iter_mut().flat_map(|p| &mut p.files) {
            *file = file.to_uppercase();
        }
        let doc = Doc { version: raw.version, groups: raw.groups, parts, replaces: raw.replaces, known_dlls: raw.known_dlls, rosters: raw.rosters };
        if let Some(what) = doc.fault().or_else(|| choice::fault(&doc.rosters)) {
            return Err(format!("{} is not right: {what}.", path.display()));
        }
        if let Some(other) = ["files", "code.json", "data.json"].iter().find(|other| folder.join(other).exists()) {
            return Err(format!("{name} has both parts and {other}. Make two mods of it."));
        }
        Ok(Some(doc))
    }

    /// What a mod with parts brings for beside the game's program: the library, and the files of its own by name.
    fn native(&self, name: &str) -> Res<(PathBuf, BTreeMap<String, PathBuf>)> {
        let root = self.home.join("mods").join(name).join("native");
        let mut paths = Vec::new();
        if root.is_dir() {
            collect(&root, &mut paths)?;
        }
        let (mut library, mut own) = (None, BTreeMap::new());
        for path in paths {
            let rel = path.strip_prefix(&root).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            match rel.split_once('/') {
                None if rel.eq_ignore_ascii_case(DLL) => library = Some(path),
                Some((folder, file)) if folder.eq_ignore_ascii_case(OWN) && talk::is_file_name(file) => {
                    own.insert(file.to_string(), path);
                }
                _ => return Err(format!("{name}: {} may not be there, only {DLL} and plain files in {OWN}.", path.display())),
            }
        }
        // the one of the real motions, when the mod does not bring it itself and has their part
        if let Some((file, path, part)) = self.motion_own() && self.parts(name)?.is_some_and(|doc| doc.ready().any(|p| p.id == part)) {
            own.entry(file).or_insert(path);
        }
        Ok((library.ok_or_else(|| format!("{name} has no native\\{DLL}."))?, own))
    }

    /// Whether it is a mod with parts, and that its folder is right.
    pub(crate) fn has_parts(&self, name: &str) -> Res<bool> {
        let Some(doc) = self.parts(name)? else { return Ok(false) };
        self.native(name)?;
        let root = self.home.join("mods").join(name).join("game");
        let mut paths = Vec::new();
        if root.is_dir() {
            collect(&root, &mut paths)?;
        }
        let brought: BTreeSet<String> =
            paths.iter().map(|p| p.strip_prefix(&root).unwrap_or(p).to_string_lossy().replace('\\', "/").to_uppercase()).collect();
        if let Some(rel) = brought.iter().find(|rel| !doc.parts.iter().any(|p| p.files.contains(rel))) {
            return Err(format!("{name}: game\\{} belongs to no part.", rel.replace('/', "\\")));
        }
        if let Some(rel) = doc.ready().flat_map(|p| &p.files).find(|rel| !brought.contains(*rel)) {
            return Err(format!("{name} has no game\\{}.", rel.replace('/', "\\")));
        }
        Ok(true)
    }

    /// The files for the game folder that go with these parts.
    fn wanted_files(&self, name: &str, doc: &Doc, on: &Wishes) -> BTreeMap<String, PathBuf> {
        let root = self.home.join("mods").join(name).join("game");
        let on = || doc.ready().filter(|p| on.get(&p.id) == Some(&true));
        let files = on().flat_map(|p| &p.files).map(|rel| (rel.clone(), root.join(rel)));
        files.chain(on().flat_map(|p| self.motion_files(&p.id))).collect()
    }

    /// Whether switching goes through this module. A mod that is noted can be switched off with a broken folder too.
    pub(crate) fn by_parts(&self, name: &str) -> bool {
        self.state.more.libraries.contains_key(name) || matches!(self.parts(name), Ok(Some(_)))
    }

    /// The mods with parts that are on, or were being switched when the power went.
    pub(crate) fn noted(&self) -> Vec<String> {
        self.state.more.libraries.keys().cloned().collect()
    }

    pub(crate) fn dll(&self) -> PathBuf {
        self.program().join(DLL)
    }

    /// Where a file of the library's own lies.
    fn own(&self, file: &str) -> PathBuf {
        self.program().join(OWN).join(file)
    }

    /// Where the earlier library is kept.
    fn kept_dll(&self) -> PathBuf {
        self.home.join("originals").join("native").join(DLL)
    }

    /// Whether a file is as it was at its last full check, by size and time.
    pub(crate) fn unchanged(&self, key: &str, path: &Path) -> bool {
        self.state.more.stamps.get(key).copied().is_some_and(|noted| stamp(path) == Some(noted))
    }

    /// Whose library is there: On is this mod's, Off is none or the one from before. `quick` trusts size and time.
    fn library_mode(&self, name: &str, quick: bool) -> Res<Mode> {
        let Some(note) = self.state.more.libraries.get(name) else { return Ok(Mode::Off) };
        let path = self.dll();
        if !path.is_file() {
            return Ok(Mode::Off);
        }
        if quick && self.unchanged(DLL, &path) {
            return Ok(Mode::On);
        }
        let now = sum(&path)?;
        Ok(if now == note.new {
            Mode::On
        } else if note.was.as_ref() == Some(&now) {
            Mode::Off
        } else {
            Mode::Foreign
        })
    }

    /// The mode of a mod with parts; None for the other kinds.
    pub(crate) fn parts_mode(&self, name: &str) -> Res<Option<Mode>> {
        if self.state.more.libraries.contains_key(name) {
            return self.whole_mode(name, true).map(Some);
        }
        Ok(self.parts(name)?.map(|_| Mode::Off))
    }

    /// Whether any file noted for the library's own folder is there, whatever is in it.
    fn own_there(&self, name: &str) -> bool {
        self.state.more.libraries.get(name).is_some_and(|note| note.own.keys().any(|file| self.own(file).exists()))
    }

    /// On or Partly: whether the library's own files are there as noted. `quick` never reads them, it goes by size and
    /// time alone.
    fn own_mode(&self, name: &str, quick: bool) -> Mode {
        let Some(note) = self.state.more.libraries.get(name) else { return Mode::On };
        let right = |(file, md5): (&String, &String)| {
            if quick { self.unchanged(&own_key(file), &self.own(file)) } else { sum(&self.own(file)).as_ref() == Ok(md5) }
        };
        // another version in the mod's folder is judged by "on"; in this one no file may be missing from the note
        let unnoted = match (self.parts(name), self.native(name)) {
            (Ok(Some(doc)), Ok((_, own))) => doc.version == note.version && own.keys().any(|file| !note.own.contains_key(file)),
            _ => false,
        };
        if !unnoted && note.own.iter().all(right) { Mode::On } else { Mode::Partly }
    }

    /// Library, its own files and game files together.
    fn whole_mode(&self, name: &str, quick: bool) -> Res<Mode> {
        let library = self.library_mode(name, quick)?;
        let any = self.state.installed.get(name).is_some_and(|files| !files.is_empty()) || self.own_there(name);
        Ok(match (library, self.files_mode(name, quick)?) {
            (Mode::Foreign, _) | (_, Mode::Foreign) => Mode::Foreign,
            (Mode::On, Mode::On) => self.own_mode(name, quick),
            (Mode::Off, _) if !any => Mode::Off,
            _ => Mode::Partly,
        })
    }

    /// On: the game folder holds exactly the files of the parts that are on, and the list knows their sizes.
    fn files_mode(&self, name: &str, quick: bool) -> Res<Mode> {
        if quick && self.state.more.moving.as_deref() == Some(name) {
            return Ok(Mode::Partly); // without reading hundreds of megabytes each time somebody looks
        }
        let none = Sums::new();
        let noted = self.state.installed.get(name).unwrap_or(&none);
        let wanted: Option<BTreeSet<String>> = match (self.parts(name), self.state.more.parts.get(name)) {
            (Ok(Some(doc)), Some(on)) => Some(self.wanted_files(name, &doc, on).into_keys().collect()),
            _ => None, // the folder is broken: only what was noted can be judged
        };
        let mut right = wanted.is_none_or(|wanted| wanted.iter().eq(noted.keys()));
        if noted.is_empty() {
            return Ok(if right { Mode::On } else { Mode::Partly });
        }
        let game = self.game()?;
        for rel in noted.keys().filter(|rel| !(quick && self.unchanged(rel, &game.join(rel)))) {
            match self.look(rel)?.1 {
                Owner::Mod(m) if m == name => {}
                Owner::Original => right = false,
                _ => return Ok(Mode::Foreign),
            }
        }
        let path = self.program().join(LIST);
        if right && !(quick && self.unchanged(LIST, &path)) {
            let list = fs::read(&path).unwrap_or_default();
            for rel in noted.keys() {
                right &= size_in(&list, rel).is_some_and(|at| list[at] == *size(&game.join(rel)).unwrap_or(0).to_string().as_bytes());
            }
        }
        Ok(if right { Mode::On } else { Mode::Partly })
    }

    /// Makes the game folder hold these files of the mod and the originals of all its others, and the list their sizes.
    /// The caller holds the game closed. Returns how many files were changed.
    pub(crate) fn set_files(&mut self, name: &str, want: &BTreeMap<String, PathBuf>) -> Res<usize> {
        let have = self.state.installed.get(name).cloned().unwrap_or_default();
        if want.is_empty() && have.is_empty() {
            return Ok(0);
        }
        let game = self.game()?;
        // everything is right already: hundreds of megabytes need not be read for another part's switch
        if !want.is_empty() && self.files_mode(name, true)? == Mode::On && want.keys().eq(have.keys())
            && want.iter().all(|(rel, source)| self.known_sum(source).is_ok_and(|ours| have.get(rel) == Some(&ours))) {
            return Ok(0);
        }
        let (mut jobs, mut keep, mut new) = (Vec::new(), Vec::new(), Sums::new());
        let mut sizes = Vec::new(); // file, size of the original, size it will have
        for (rel, source) in want {
            for (other, theirs) in &self.state.installed {
                if other != name && theirs.contains_key(rel) && self.mode(other)? != Mode::Off {
                    return Err(format!("{name} and {other} both change {rel}. Turn off {other} first."));
                }
            }
            if let Some(other) = self.data_mod_in(rel)? {
                return Err(format!("{name} and {other} both change {rel}. Turn off {other} first."));
            }
            let ours = self.known_sum(source)?;
            let (now, owner) = self.look(rel)?;
            let mut original = self.original(rel);
            match owner {
                Owner::Mod(m) if m == name && now == ours => {}
                Owner::Mod(m) if m == name => return Err(format!("{name} is on in an older form. Turn it off first, then on again.")),
                Owner::Original if now == ours => {
                    return Err(format!("{rel} is already the one from {name}, but something else put it there, so the original is not \
                                        known. Take it out there first. Nothing was changed."));
                }
                Owner::Original => {
                    original = game.join(rel);
                    keep.push((rel.clone(), now));
                    jobs.push(Job { rel: rel.clone(), source: source.clone(), sum: ours.clone() });
                }
                Owner::Missing => return Err(format!("The game has no file {rel}. Nothing was changed.")),
                _ => return Err(format!("{rel} is neither the original nor from {name}: something else changed it. Nothing was changed.")),
            }
            sizes.push((rel.clone(), size(&original)?, size(source)?));
            new.insert(rel.clone(), ours);
        }
        for rel in have.keys().filter(|rel| !want.contains_key(*rel)) {
            let original = size(&self.original(rel)).map_err(|_| format!("The safety copy of {rel} is missing or damaged. Nothing was changed."))?;
            sizes.push((rel.clone(), original, original));
            match self.look(rel)?.1 {
                Owner::Original => continue,
                Owner::Mod(m) if m == name => {}
                _ => return Err(format!("{rel} was changed by something else since. Nothing was changed.")),
            }
            let source = self.original(rel);
            let old = self.state.originals.get(rel).cloned().unwrap_or_default();
            if sum(&source)? != old {
                return Err(format!("The safety copy of {rel} is missing or damaged. Nothing was changed."));
            }
            jobs.push(Job { rel: rel.clone(), source, sum: old });
        }
        // going back the other way round: never the game's own clips beside a table that names more of them
        let back = want.is_empty();
        if back { jobs.reverse(); }
        let path = self.program().join(LIST);
        // without a list there is nothing to set back: FastballX makes a new one
        let before = if path.is_file() || !want.is_empty() { Some(at(fs::read(&path), "read", &path)?) } else { None };
        let mut list = before.clone().unwrap_or_default();
        for (rel, original, new) in sizes.iter().filter(|_| before.is_some()) {
            let found = size_in(&list, rel).filter(|at| {
                // going back, the original's size is right whatever a power cut or a repair left there
                !want.contains_key(rel) || [original, new].iter().any(|n| list[at.clone()] == *n.to_string().as_bytes())
            });
            let at = found.ok_or_else(|| {
                format!("FastballX's list of the game's files does not have {rel} the way this mod expects. Nothing was changed. \
                         Tools > Repair in FastballX makes a new list.")
            })?;
            list.splice(at, new.to_string().into_bytes());
        }
        let part = beside(&path);
        let relist = before.as_ref().is_some_and(|before| *before != list);
        let ready = |loader: &mut Self| -> Res<()> {
            if relist {
                let kept = loader.home.join("originals").join("native").join("FILELIST_PS5.BIN");
                // with files of another mod in it the list is not FastballX's own any more
                let others = loader.state.installed.keys().filter(|other| *other != name).any(|other| loader.is_sized(other).unwrap_or(true));
                if have.is_empty() && !others {
                    let folder = loader.home.join("originals").join("native");
                    at(fs::create_dir_all(&folder), "make", &folder)?;
                    let copy = copy_beside(&path, &kept, &sum(&path)?)?;
                    at(fs::rename(&copy, &kept), "write", &kept)?;
                }
                at(fs::write(&part, &list), "write", &part)?;
                at(fs::OpenOptions::new().write(true).open(&part).and_then(|f| f.sync_all()), "write", &part)?;
                if at(fs::read(&part), "read", &part)? != list {
                    return Err("The new list of files came out wrong.".into());
                }
            }
            for (rel, now) in keep {
                loader.keep_original(&game, rel, now)?;
            }
            loader.hold_on(&new, true);
            // noted before the swap: after a power cut every file is still known
            let mut both = have.clone();
            both.extend(new.clone());
            loader.state.installed.insert(name.to_string(), both.clone());
            loader.state.more.stamps.retain(|key, _| of_library(key) || !(both.contains_key(key) || key == LIST));
            loader.state.more.moving = Some(name.to_string());
            loader.save()?;
            if both.keys().any(|rel| Self::has_marks(rel)) { loader.clear_marks(); }
            if relist && back { at(fs::rename(&part, &path), "replace", &path)?; }
            loader.swap(&jobs)?;
            if relist && !back { at(fs::rename(&part, &path), "replace", &path)?; }
            let motions: Vec<_> = want.keys().filter(|rel| loader.is_motion(rel)).map(|rel| (rel.clone(), game.join(rel))).collect();
            if !motions.is_empty() { loader.write_marks(&motions); }
            Ok(())
        };
        ready(self).inspect_err(|_| drop(fs::remove_file(&part)))?;
        if new.is_empty() {
            self.state.installed.remove(name);
        } else {
            self.state.installed.insert(name.to_string(), new);
        }
        self.state.more.moving = None;
        self.save()?;
        self.let_go(have.keys().filter(|rel| !want.contains_key(*rel)));
        Ok(jobs.len())
    }

    // ---- mods of files only, with files of another size

    pub(crate) fn is_moving(&self, name: &str) -> bool {
        self.state.more.moving.as_deref() == Some(name)
    }

    /// Size of the game's own file: of the safety copy, or of the one in the game when nothing was ever changed.
    fn size_before(&self, rel: &str) -> Res<Option<u64>> {
        let (kept, there) = (self.original(rel), self.game()?.join(rel));
        let known = self.state.originals.contains_key(rel) && kept.is_file();
        let path = if known { kept } else { there };
        if path.is_file() { size(&path).map(Some) } else { Ok(None) }
    }

    /// Whether one of these files is longer or shorter than the game's own.
    pub(crate) fn other_sizes(&self, files: &BTreeMap<String, PathBuf>) -> Res<bool> {
        for (rel, source) in files {
            if self.size_before(rel)?.is_some_and(|before| size(source).is_ok_and(|new| new != before)) { return Ok(true) }
        }
        Ok(false)
    }

    /// Whether a mod that is on has files of another size in the game, or left such a size in FastballX's list.
    pub(crate) fn is_sized(&self, name: &str) -> Res<bool> {
        let (game, list) = (self.game()?, fs::read(self.program().join(LIST)).unwrap_or_default());
        for rel in self.state.installed.get(name).into_iter().flat_map(|files| files.keys()) {
            let Some(before) = self.size_before(rel)? else { continue };
            let listed = size_in(&list, rel).is_some_and(|at| list[at] != *before.to_string().as_bytes());
            if listed || size(&game.join(rel)).is_ok_and(|now| now != before) { return Ok(true) }
        }
        Ok(false)
    }

    /// Whether FastballX's list has the sizes that the files of this mod have now. Files of the old size are not looked for.
    pub(crate) fn sizes_fit(&self, name: &str) -> Res<bool> {
        let (game, mut list) = (self.game()?, None);
        for rel in self.state.installed.get(name).into_iter().flat_map(|files| files.keys()) {
            let (Some(before), Ok(now)) = (self.size_before(rel)?, size(&game.join(rel))) else { continue };
            if now == before { continue }
            let list = list.get_or_insert_with(|| fs::read(self.program().join(LIST)).unwrap_or_default());
            if !size_in(list, rel).is_some_and(|at| list[at] == *now.to_string().as_bytes()) { return Ok(false) }
        }
        Ok(true)
    }

    /// Puts the files of a mod without parts in, or takes them out, with their sizes in the list. The caller holds the game closed.
    pub(crate) fn set_sized(&mut self, name: &str, want: &BTreeMap<String, PathBuf>) -> Res<usize> {
        let game = self.game()?;
        if !want.is_empty() && !self.state.installed.contains_key(name) {
            let list = fs::read(self.program().join(LIST)).unwrap_or_default();
            let (mut need, mut keep) = (0, 0);
            for (rel, source) in want {
                if size_in(&list, rel).is_none() {
                    return Err(format!("{rel} has another size than the game's own file, and FastballX's list of the game's files does not have it. Nothing was changed."));
                }
                need += size(source)?;
                if !self.original(rel).is_file() { keep += size(&game.join(rel)).unwrap_or(0); }
            }
            crate::made::room_for(&game, need, &self.home, keep)?;
        }
        let _quiet = crate::motions::Quiet;
        crate::motions::step(&if want.is_empty() { format!("Putting the game's own files back, for {name}") } else { format!("Putting the files of {name} into the game") }, 0.0);
        let count = self.set_files(name, want)?;
        // every file was read and compared on its way in
        let now: Vec<_> = want.keys().filter_map(|rel| Some((rel.clone(), stamp(&game.join(rel))?))).collect();
        if !now.is_empty() {
            self.state.more.stamps.extend(now);
            self.save()?;
        }
        Ok(count)
    }

    /// The mod that has this file in the game gets all files of its parts again, as far as they are not there yet.
    pub(crate) fn renew_files(&mut self, rel: &str) -> Res<()> {
        let Some(name) = self.noted().into_iter().find(|name| self.state.installed.get(name).is_some_and(|files| files.contains_key(rel))) else { return Ok(()) };
        let Some(doc) = self.parts(&name)? else { return Ok(()) };
        let on = self.wishes(&name, &doc)?;
        let want = self.wanted_files(&name, &doc, &on);
        let _closed = self.hold_game_closed()?;
        self.set_files(&name, &want).map(drop)
    }

    /// An update or a repair of FastballX writes its list anew while the files of our parts stay: their sizes are put in again.
    /// Only where the list has the original's size and the file is really ours. Returns how many were.
    pub fn mend_list(&mut self) -> Res<usize> {
        let path = self.program().join(LIST);
        if self.state.more.moving.is_some() || !path.is_file() { return Ok(0) }
        let (mut list, mut count) = (at(fs::read(&path), "read", &path)?, 0);
        let game = self.game()?;
        for files in self.state.installed.values() {
            for (rel, ours) in files.clone() {
                let file = game.join(&rel);
                let (Some(place), Ok(real), Ok(old)) = (size_in(&list, &rel), size(&file), size(&self.original(&rel))) else { continue };
                if real == old || list[place.clone()] != *old.to_string().as_bytes() { continue }
                if !self.unchanged(&rel, &file) && sum(&file)? != ours { continue }
                list.splice(place, real.to_string().into_bytes());
                count += 1;
            }
        }
        if count > 0 {
            let _closed = self.hold_game_closed()?;
            let part = beside(&path);
            let written = fs::write(&part, &list).and_then(|()| fs::OpenOptions::new().write(true).open(&part)?.sync_all()).and_then(|()| fs::rename(&part, &path));
            at(written, "write", &path).inspect_err(|_| drop(fs::remove_file(&part)))?;
            crate::report::note(&self.home, &format!("FastballX's list of files was new: {count} sizes put in again"));
        }
        Ok(count)
    }

    /// Does something while every mod with parts that is on is out of the game, and puts it back in. If it cannot go back in with
    /// what is new, the error says so and it stays off.
    pub(crate) fn with_parts_out(&mut self, work: impl FnOnce(&mut Self) -> Res<()>) -> Res<()> {
        let on: Vec<String> = self.noted().into_iter().filter(|name| self.mode(name).is_ok_and(|mode| mode != Mode::Off)).collect();
        for name in &on { self.uninstall(name)?; }
        let done = work(self);
        for name in &on {
            self.install(name).map_err(|e| format!("{} {name} is off now: {e}", done.as_ref().err().map_or("", String::as_str)).trim().to_string())?;
        }
        done
    }

    /// The older mods this one takes the place of, as far as they are on.
    fn replaced_on(&self, doc: &Doc) -> Res<Vec<String>> {
        let all: BTreeSet<String> = self.mods()?.into_iter().chain(self.state.installed.keys().cloned()).collect();
        // one that has no ready part in here yet stays: nothing would do its work
        let ready = |ids: &[String]| doc.ready().any(|p| ids.contains(&p.id));
        let listed = |m: &String| doc.replaces.iter().any(|(old, ids)| same(old, m) && ready(ids));
        // a broken mod cannot be judged, and does not stop the others
        Ok(all.into_iter().filter(listed).filter(|m| self.mode(m).is_ok_and(|mode| mode != Mode::Off)).collect())
    }

    /// The mod with parts that is on and has this older mod inside.
    /// Whether one of these mods has parts that do what the other one does, or both bring a library.
    pub(crate) fn same_work(&self, a: &str, b: &str) -> bool {
        let doc = |name: &str| self.parts(name).ok().flatten();
        let (one, two) = (doc(a), doc(b));
        let does = |doc: &Option<Doc>, name: &str| doc.as_ref().is_some_and(|doc| doc.replaces.keys().any(|old| same(old, name)));
        (one.is_some() && two.is_some()) || does(&one, b) || does(&two, a)
    }

    pub(crate) fn replaced_by(&self, name: &str) -> Res<Option<String>> {
        for other in self.noted() {
            let Ok(Some(doc)) = self.parts(&other) else { continue };
            let inside = |ids: &[String]| doc.ready().any(|p| ids.contains(&p.id));
            if doc.replaces.iter().any(|(old, ids)| same(old, name) && inside(ids)) && self.library_mode(&other, true)? != Mode::Off {
                return Ok(Some(other));
            }
        }
        Ok(None)
    }

    /// Every ready part, and whether it is wanted. Before the first choice: the parts of the older mods that are on, or
    /// all of them.
    fn wishes(&self, name: &str, doc: &Doc) -> Res<Wishes> {
        let ready: BTreeSet<String> = doc.ready().map(|p| p.id.clone()).collect();
        let waits: BTreeSet<String> = doc.ready().filter(|p| p.start.as_deref() == Some("off")).map(|p| p.id.clone()).collect();
        let on = if let Some(known) = self.state.more.parts.get(name) {
            // a new part starts on, but not when it waits for the player or a part it needs was switched off
            let off = |id: &&String| known.get(*id).map_or(waits.contains(*id), |on| !on);
            &ready - &doc.with_users(ready.iter().filter(off).cloned().collect())
        } else {
            let old = self.replaced_on(doc)?;
            let theirs = doc.replaces.iter().filter(|(key, _)| old.iter().any(|o| same(o, key))).flat_map(|(_, ids)| ids);
            let theirs = theirs.filter(|id| ready.contains(*id)).cloned().collect();
            let first = if old.is_empty() { ready.clone() } else { doc.with_needs(theirs) };
            &first - &doc.with_users(waits)
        };
        Ok(ready.into_iter().map(|id| (id.clone(), on.contains(&id))).collect())
    }

    /// Tells the library which parts are wanted; None: none at all.
    fn write_wishes(&self, name: &str, on: Option<&Wishes>) -> Res<()> {
        let ids: Vec<String> = match self.parts(name) {
            Ok(Some(doc)) => doc.ready().map(|p| p.id.clone()).collect(),
            _ => self.state.more.parts.get(name).into_iter().flat_map(|known| known.keys().cloned()).collect(),
        };
        let wanted = |id: &String| on.is_some_and(|on| on.get(id) == Some(&true));
        write_text(&self.program().join(talk::WISHES), &talk::write(ids.iter().map(|id| (id.as_str(), wanted(id)))))
    }

    /// When a file in FastballX's game folder was last written.
    fn written(&self, rel: &str) -> Option<SystemTime> {
        fs::metadata(self.program().join(rel)).and_then(|m| m.modified()).ok()
    }

    /// What the library said about its parts (started or not, and a sentence), if that is about this version and these
    /// wishes.
    fn answers(&self, name: &str) -> BTreeMap<String, (bool, String)> {
        let find = || {
            if self.written(talk::ANSWERS)? <= self.written(talk::WISHES)? {
                return None;
            }
            let bytes = fs::read(self.program().join(talk::ANSWERS)).ok()?;
            talk::read(&String::from_utf8_lossy(&bytes), &self.state.more.libraries.get(name)?.version)
        };
        find().unwrap_or_default()
    }

    /// Groups and parts for the page and the command line; None for the other kinds of mods.
    pub fn show_parts(&self, name: &str) -> Res<Option<(Vec<Group>, Vec<Shown>)>> {
        let Some(doc) = self.parts(name)? else { return Ok(None) };
        let wishes = self.wishes(name, &doc)?;
        let mut answers = if self.library_mode(name, true)? == Mode::On { self.answers(name) } else { BTreeMap::new() };
        let shown = doc.parts.into_iter().map(|part| {
            let on = wishes.get(&part.id) == Some(&true);
            let (problem, remark) = match answers.remove(&part.id).filter(|_| on) {
                Some((true, said)) => (None, Some(said)),
                Some((false, why)) => (Some(why), None),
                None => (None, None),
            };
            let remark = remark.or_else(|| self.along_note(&part.id).filter(|_| on));
            Shown { part, on, problem, remark }
        });
        Ok(Some((doc.groups, shown.collect())))
    }

    /// Sets these parts, and along with them what they need or what needs them. Also while the game runs: it counts from
    /// the next start.
    pub fn set_parts(&mut self, name: &str, set: &Wishes) -> Res<Along> {
        let name = self.pick(name)?;
        let doc = self.parts(&name)?.ok_or_else(|| format!("{name} has no parts."))?;
        for id in set.keys() {
            match doc.parts.iter().find(|p| p.id == *id) {
                None => return Err(format!("{name} has no part called \"{id}\".")),
                Some(p) if !p.ready => return Err(format!("{} is not ready yet.", p.name)),
                Some(_) => {}
            }
        }
        let asked = |on: bool| set.iter().filter(|(_, wish)| **wish == on).map(|(id, _)| id.clone()).collect();
        let (on, off) = (doc.with_needs(asked(true)), doc.with_users(asked(false)));
        if let Some(p) = doc.parts.iter().find(|p| on.contains(&p.id) && off.contains(&p.id)) {
            return Err(format!("{} cannot be on and off at once: one part needs another. Nothing was changed.", p.name));
        }
        let before = self.wishes(&name, &doc)?;
        let after: Wishes = before.iter().map(|(id, was)| (id.clone(), on.contains(id) || (*was && !off.contains(id)))).collect();
        let along = |now: bool| {
            let changed = doc.ready().filter(|p| !set.contains_key(&p.id) && before[&p.id] != now && after[&p.id] == now);
            changed.map(|p| p.name.clone()).collect()
        };
        let along = Along { also_on: along(true), also_off: along(false) };
        let in_use = self.library_mode(&name, true)? == Mode::On;
        let files = self.wanted_files(&name, &doc, &after);
        let noted = self.state.installed.get(&name).is_some_and(|noted| !noted.is_empty());
        let has_files = doc.parts.iter().any(|p| set.contains_key(&p.id) && !p.files.is_empty());
        let move_files = in_use && (files != self.wanted_files(&name, &doc, &before) || (has_files && self.files_mode(&name, true)? != Mode::On));
        if move_files && (noted || !files.is_empty()) {
            self.has_parts(&name)?; // that the files are there
        }
        // another form of the roster can belong to these parts
        let rosters = if in_use { (self.wanted_roster(&name, &before)?, self.wanted_roster(&name, &after)?) } else { (None, None) };
        if in_use && self.along_moves(&name, &before, &after) {
            drop(self.hold_game_closed()?);
        }
        if in_use {
            self.along_out(&name, &after)?;
        }
        if rosters.0 != rosters.1 {
            self.put_roster(&name, rosters.1.as_deref()).inspect_err(|_| self.along_in(&name))?;
        }
        let _closed = if move_files { self.hold_game_closed()? } else { None };
        let old = self.state.more.parts.insert(name.clone(), after.clone());
        let mut done = self.save();
        if done.is_ok() && move_files {
            done = self.set_files(&name, &files).map(|_| ());
        }
        if done.is_ok() && in_use {
            done = self.write_wishes(&name, Some(&after));
        }
        if let Err(e) = done {
            self.remember(&name, old);
            if rosters.0 != rosters.1 && let Err(e) = self.put_roster(&name, rosters.0.as_deref()) {
                return Err(e);
            }
            let back = if move_files { self.set_files(&name, &self.wanted_files(&name, &doc, &before)).map(|_| ()) } else { Ok(()) };
            self.along_in(&name);
            return Err(match back.and_then(|()| self.save()) {
                _ if e.contains("Nothing was changed") => e,
                Ok(()) if move_files => format!("{e} Everything is as it was before."),
                Ok(()) => format!("{e} Nothing was changed."),
                Err(_) => format!("{e} Look at the switches again before you play."),
            });
        }
        if move_files {
            let _ = self.note_stamps(&name);
        }
        if in_use {
            self.along_in(&name);
        }
        Ok(along)
    }

    fn remember(&mut self, name: &str, parts: Option<Wishes>) {
        match parts {
            Some(parts) => self.state.more.parts.insert(name.to_string(), parts),
            None => self.state.more.parts.remove(name),
        };
    }

    /// Switches a mod with parts on. Returns how many files were put in.
    pub(crate) fn parts_on(&mut self, name: &str) -> Res<usize> {
        let doc = self.parts(name)?.ok_or_else(|| format!("{name} has no parts."))?;
        let (source, own) = self.native(name)?;
        let held = self.hold_game_closed()?;
        if held.is_none() {
            return Err("FastballX has not built the game yet. Open FastballX once and let it do that.".into());
        }
        for other in self.noted().into_iter().filter(|other| other != name) {
            if self.library_mode(&other, false)? != Mode::Off || self.own_there(&other) {
                return Err(format!("{name} and {other} both put a {DLL} beside the game. Turn off {other} first."));
            }
            self.state.more.libraries.remove(&other); // what a power cut left of switching it off
        }
        let target = self.dll();
        let new = sum(&source)?;
        let now = if target.is_file() { Some(sum(&target)?) } else { None };
        let noted = self.state.more.libraries.get(name).cloned();
        let mut note = Library { version: doc.version.clone(), new, was: None, own: Sums::new() };
        for (file, path) in &own {
            note.own.insert(file.clone(), sum(path)?);
        }
        let old_own = noted.as_ref().map(|noted| noted.own.clone()).unwrap_or_default();
        let there = now.as_ref() == Some(&note.new);
        match (&now, noted) {
            (Some(now), Some(noted)) if *now == noted.new => {
                if noted.new != note.new || noted.version != note.version {
                    return Err(format!("{name} is on in an older form. Turn it off first, then on again."));
                }
                for (rel, path) in self.wanted_files(name, &doc, &self.wishes(name, &doc)?) {
                    if self.state.installed.get(name).and_then(|files| files.get(&rel)).is_some_and(|old| sum(&path).as_ref() != Ok(old)) {
                        return Err(format!("{name} is on in an older form. Turn it off first, then on again."));
                    }
                }
                note.was = noted.was;
            }
            (Some(now), Some(noted)) if noted.was.as_ref() == Some(now) => note.was = noted.was,
            (Some(now), _) if !there => {
                if !doc.known_dlls.iter().any(|known| known.eq_ignore_ascii_case(now)) {
                    return Err(format!("There is a {DLL} beside the game that is not from this manager: something else put it \
                                        there. Nothing was changed. It is {}.", target.display()));
                }
                note.was = Some(now.clone());
            }
            _ => {}
        }
        let missing = self.missing_own(name, &old_own, &note.own)?;
        let old_mods = self.replaced_on(&doc)?;
        let wishes = self.wishes(name, &doc)?;
        let library = if there { Ok(()) } else { self.bring_library(&source, &note) };
        if let Err(e) = library.and_then(|()| self.bring_own(&own, &note.own, &missing)) {
            let _ = fs::remove_file(beside(&target));
            self.tidy_own();
            return Err(format!("{e} Nothing was changed."));
        }
        // taking out an older mod may swap the game's program, which this would then no longer hold
        drop(held);
        let before = self.state.more.parts.insert(name.to_string(), wishes.clone());
        let files = self.wanted_files(name, &doc, &wishes);
        match self.finish_on(name, note, there, &old_mods, &wishes, &files) {
            Ok(count) => Ok(count + usize::from(!there)),
            // it was on before, at least partly: taking it out now would not be "as before"
            Err(e) if there => {
                self.tidy_own();
                Err(format!("{} Turn {name} off, then on again.", e.trim_end_matches(" Nothing was changed.")))
            }
            Err(e) => Err(self.undo_on(name, &old_mods, before, &e)),
        }
    }

    /// Which of the library's own files have to be brought. An error if one there is not ours, or from an older form.
    fn missing_own(&self, name: &str, old: &Sums, new: &Sums) -> Res<Vec<String>> {
        for (file, md5) in old.iter().filter(|(file, md5)| new.get(*file) != Some(*md5)) {
            let path = self.own(file);
            if path.is_file() && sum(&path)? == *md5 {
                return Err(format!("{name} is on in an older form. Turn it off first, then on again."));
            }
        }
        let mut missing = Vec::new();
        for (file, md5) in new {
            let path = self.own(file);
            if path.exists() {
                if sum(&path)? == *md5 {
                    continue;
                }
                // one that was noted as ours is damaged, and is replaced
                if !old.contains_key(file) {
                    return Err(format!("There is a {file} in the folder {OWN} beside the game that is not from this manager: something \
                                        else put it there. Nothing was changed. It is {}.", path.display()));
                }
            }
            missing.push(file.clone());
        }
        Ok(missing)
    }

    /// The missing ones of the library's own files, each beside its place.
    fn bring_own(&self, sources: &BTreeMap<String, PathBuf>, sums: &Sums, missing: &[String]) -> Res<()> {
        self.tidy_own(); // what lies beside a place from here on is whole
        if !missing.is_empty() {
            let folder = self.program().join(OWN);
            at(fs::create_dir_all(&folder), "make", &folder)?;
        }
        missing.iter().try_for_each(|file| copy_beside(&sources[file], &self.own(file), &sums[file]).map(|_| ()))
    }

    /// Clears half-written files out of the library's own folder, and the folder away if nothing is left in it.
    fn tidy_own(&self) {
        let folder = self.program().join(OWN);
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            if entry.file_name().to_string_lossy().ends_with(TEMP) {
                let _ = fs::remove_file(entry.path());
            }
        }
        let _ = fs::remove_dir(&folder); // refused unless it is empty
    }

    /// What can fail for lack of room, before the first change: the new library beside its place, and a safety copy of
    /// the earlier one.
    fn bring_library(&self, source: &Path, note: &Library) -> Res<()> {
        let target = self.dll();
        copy_beside(source, &target, &note.new)?;
        let (safe, Some(was)) = (self.kept_dll(), &note.was) else { return Ok(()) };
        if target.is_file() && !(safe.is_file() && sum(&safe)? == *was) {
            if let Some(folder) = safe.parent() {
                at(fs::create_dir_all(folder), "make", folder)?;
            }
            let part = copy_beside(&target, &safe, was)?;
            at(fs::rename(&part, &safe), "write", &safe)?;
        }
        Ok(())
    }

    fn finish_on(
        &mut self, name: &str, note: Library, there: bool, old_mods: &[String], wishes: &Wishes, files: &BTreeMap<String, PathBuf>,
    ) -> Res<usize> {
        // the parts are noted before the older mods go: after a power cut it is still known which were wanted
        self.save()?;
        for old in old_mods {
            self.uninstall(old)?;
        }
        let _closed = self.hold_game_closed()?;
        // noted before the swap: after a power cut the file is still known
        let (new, own) = (note.new.clone(), note.own.clone());
        self.state.more.libraries.insert(name.to_string(), note);
        self.state.more.stamps.retain(|key, _| !of_library(key));
        self.save()?;
        let mut count = self.set_files(name, files)?;
        self.write_wishes(name, Some(wishes))?;
        for path in own.keys().map(|file| self.own(file)).filter(|path| beside(path).exists()) {
            at(fs::rename(beside(&path), &path), "replace", &path)?;
            count += 1;
        }
        for (file, md5) in &own {
            if sum(&self.own(file))? != *md5 {
                return Err(format!("{file} did not arrive as it should."));
            }
        }
        let target = self.dll();
        if !there {
            at(fs::rename(beside(&target), &target), "replace", &target)?;
        }
        if sum(&target)? != new {
            return Err(format!("{DLL} did not arrive as it should."));
        }
        let _ = self.note_stamps(name); // without them looking only takes longer; the next PLAY tries again
        Ok(count)
    }

    /// Puts back what was there before a failed "on" and says how that went.
    fn undo_on(&mut self, name: &str, old_mods: &[String], parts: Option<Wishes>, e: &str) -> String {
        let e = e.trim_end_matches(" Nothing was changed.");
        let _ = fs::remove_file(beside(&self.dll()));
        self.tidy_own();
        let mut trouble = self.take_out(name, true).err();
        self.remember(name, parts);
        trouble = trouble.or(self.save().err());
        for old in old_mods {
            trouble = trouble.or(self.install(old).err());
        }
        match trouble {
            None => format!("{e} Everything is as it was before."),
            Some(why) if old_mods.is_empty() => format!("{e} It could not be put back either: {why} Turn {name} off."),
            Some(why) => format!("{e} It could not be put back either: {why} Turn {name} off, then turn on {} again.", old_mods.join(" and ")),
        }
    }

    /// Notes size and time of our files after a full check, so that looking stays quick.
    fn note_stamps(&mut self, name: &str) -> Res<()> {
        let mut paths = vec![(DLL.to_string(), self.dll())];
        let own = self.state.more.libraries.get(name).into_iter().flat_map(|note| note.own.keys());
        paths.extend(own.map(|file| (own_key(file), self.own(file))));
        if let Some(files) = self.state.installed.get(name).filter(|files| !files.is_empty()) {
            let game = self.game()?;
            paths.push((LIST.into(), self.program().join(LIST)));
            paths.extend(files.keys().map(|rel| (rel.clone(), game.join(rel))));
        }
        if paths.iter().all(|(key, path)| self.unchanged(key, path)) {
            return Ok(());
        }
        let now: Vec<_> = paths.into_iter().filter_map(|(key, path)| Some((key, stamp(&path)?))).collect();
        if self.whole_mode(name, false)? == Mode::On {
            self.state.more.stamps.extend(now);
            self.save()?;
        }
        Ok(())
    }

    /// Switches a mod with parts off. Returns how many files were taken out.
    pub(crate) fn parts_off(&mut self, name: &str) -> Res<usize> {
        self.take_out(name, false)
    }

    /// After ALL OFF: an entry whose library is gone from the game goes too, and so does the list of wishes when every part in it
    /// is off and no library is there to read it. The player's choice stays in the notes.
    pub(crate) fn sweep(&mut self) -> Res<()> {
        for name in self.noted() {
            if self.mode(&name) == Ok(Mode::Off) { self.parts_off(&name)?; }
        }
        // a copy that was cut off in the middle can be hundreds of megabytes; without the game's folder there is none to clear
        if let Ok(game) = self.game() {
            for rel in self.state.originals.keys() { let _ = fs::remove_file(beside(&game.join(rel))); }
        }
        let list = self.program().join(talk::WISHES);
        let off = |line: &str| line.trim().is_empty() || line.trim().ends_with("=0");
        if !self.dll().exists() && fs::read_to_string(&list).is_ok_and(|text| text.lines().all(off)) {
            let _ = fs::remove_file(&list);
        }
        Ok(())
    }

    /// `undo`: after a failed "on", where the earlier library must come back.
    fn take_out(&mut self, name: &str, undo: bool) -> Res<usize> {
        let Some(note) = self.state.more.libraries.get(name).cloned() else { return Ok(0) };
        let _closed = self.hold_game_closed()?;
        let target = self.dll();
        let mode = self.library_mode(name, false)?;
        if mode == Mode::Foreign {
            return Err(format!("{DLL} beside the game was changed by something else since. Nothing was changed. It is {}.", target.display()));
        }
        // the earlier library comes back too: the older mod it belongs to is not whole without it. A lost safety copy does
        // not stop switching off
        let kept = |was: &String| undo || sum(&self.kept_dll()).as_ref() == Ok(was);
        let back = note.was.filter(|was| mode == Mode::On && kept(was));
        if let Some(was) = &back {
            copy_beside(&self.kept_dll(), &target, was)?;
        }
        // without FastballX's folder there is nobody to tell; after a failed "on" the library matters more
        if self.program().is_dir() && let Err(e) = self.write_wishes(name, None) && !undo {
            return Err(format!("{e} Nothing was changed."));
        }
        let mut count = match self.set_files(name, &BTreeMap::new()) {
            Ok(count) => count,
            Err(e) => {
                let _ = fs::remove_file(beside(&target));
                if let (Mode::On, Ok(Some(doc))) = (mode, self.parts(name)) {
                    let _ = self.wishes(name, &doc).and_then(|on| self.write_wishes(name, Some(&on))); // PLAY writes them again
                }
                return Err(e);
            }
        };
        let _ = fs::remove_file(self.program().join(talk::ANSWERS)); // it no longer counts anyway
        if back.is_some() {
            at(fs::rename(beside(&target), &target), "put back", &target)?;
            count += 1;
        } else if target.is_file() && mode != Mode::Off {
            fs::remove_file(&target).map_err(|e| {
                format!("{} could not be taken out ({e}). All its parts are off. Turn the mod off once more.", target.display())
            })?;
            count += 1;
        }
        let _ = fs::remove_file(beside(&target)); // left by a power cut
        if back.is_none() { let _ = fs::remove_file(self.own(talk::DIARY)); } // the library writes it anew at every start
        // after the library, which reads them. One that was changed since is not ours any more and stays
        for (file, md5) in &note.own {
            let path = self.own(file);
            if path.is_file() {
                let gone = sum(&path).and_then(|now| if now == *md5 { at(fs::remove_file(&path), "take out", &path).map(|()| 1) } else { Ok(0) });
                count += gone.map_err(|e| format!("{e}. All its parts are off. Turn the mod off once more."))?;
            }
        }
        if !note.own.is_empty() {
            self.tidy_own();
        }
        self.state.more.libraries.remove(name);
        self.state.more.stamps.retain(|key, _| !of_library(key));
        self.state.more.silent.remove(name);
        self.save()?;
        Ok(count)
    }

    /// After an update of the manager: a mod with parts that is on with an older library than the one in its folder is taken out
    /// and put in again. Returns whether one was.
    pub fn renew_library(&mut self) -> Res<bool> {
        let mut old = false;
        for name in self.noted() {
            let Ok(Some(doc)) = self.parts(&name) else { continue };
            let Ok((library, _)) = self.native(&name) else { continue };
            let note = &self.state.more.libraries[&name];
            let other = doc.version != note.version || sum(&library)? != note.new;
            old |= other && self.library_mode(&name, false)? == Mode::On;
        }
        if old { self.with_parts_out(|_| Ok(()))?; }
        Ok(old)
    }

    // ---- before PLAY

    /// What has to be done before the game starts: the saves are copied once for each version of a mod with parts, and
    /// the wishes are written anew.
    pub fn before_play(&mut self) -> Res<()> {
        self.leave_note();
        self.along_settle();
        self.mend_list()?;
        for name in self.state.installed.keys().filter(|name| !self.state.more.libraries.contains_key(*name)) {
            // a file and its size in the list that do not fit together could stop the game in the middle
            if self.is_moving(name) || !self.sizes_fit(name)? {
                let card = self.card_of(name);
                return Err(format!("The game files of {card} are not complete. Switch {card} off, then on again, before you play."));
            }
        }
        for name in self.noted() {
            let _ = self.note_stamps(&name);
            let mode = self.library_mode(&name, true)?;
            // a game file and its size in the list that do not fit together could stop the game in the middle
            let files = self.state.installed.contains_key(&name) && self.files_mode(&name, true)? != Mode::On;
            let own = (mode == Mode::On || (mode == Mode::Off && self.own_there(&name))) && self.own_mode(&name, true) != Mode::On;
            if files || own {
                return Err(format!("The game files of {name} are not complete, perhaps after a repair of FastballX. Switch {name} on again, \
                                    or off, before you play."));
            }
            let version = self.state.more.libraries[&name].version.clone();
            if mode != Mode::Off && self.state.more.backed_up.get(&name) != Some(&version) {
                let stop = |e: String| format!("Your saves could not be backed up, so the game was not started. {e}");
                if self.backup(&format!("before {name} {version}"), None).map_err(stop)?.is_some() {
                    self.state.more.backed_up.insert(name.clone(), version);
                    self.state.more.backup_unsaid = Some(name.clone());
                    self.save()?;
                }
            }
            // a broken mod does not stop PLAY: what was last written stays
            let Ok(Some(doc)) = self.parts(&name) else { continue };
            let wishes = self.wishes(&name, &doc)?;
            self.write_wishes(&name, Some(&wishes).filter(|_| mode == Mode::On))?;
        }
        Ok(())
    }

    // ---- after PLAY

    fn reported(&self, started: SystemTime) -> bool {
        self.written(talk::ANSWERS).is_some_and(|time| time + SLACK >= started)
    }

    /// Notes which mods with parts did not report since `started`, the moment PLAY was pressed.
    pub fn look_for_report(&mut self, started: SystemTime) -> Res<()> {
        let seconds = started.duration_since(UNIX_EPOCH).unwrap_or_default().as_secs();
        let reported = self.reported(started);
        let mut changed = false;
        for name in self.noted() {
            if reported {
                changed |= self.state.more.silent.remove(&name).is_some();
            } else if self.library_mode(&name, true)? == Mode::On {
                changed |= self.state.more.silent.insert(name, seconds) != Some(seconds);
            }
        }
        if changed { self.save() } else { Ok(()) }
    }

    /// The sentence for a mod whose library did not report in the last game. A report from a later start ends it, also
    /// one that FastballX itself began.
    pub fn parts_problem(&self, name: &str) -> Option<String> {
        let started = UNIX_EPOCH + Duration::from_secs(*self.state.more.silent.get(name)?);
        if self.reported(started) {
            return None;
        }
        let shown = self.info(name).map_or(name.to_string(), |info| info.name);
        Some(format!("{shown} did not run in the last game. A FastballX update may have changed how mods are loaded."))
    }

    /// Copies the saves now. None: there are none yet.
    pub fn backup_saves(&mut self) -> Res<Option<PathBuf>> {
        self.backup(saves::BY_HAND, None)
    }

    pub(crate) fn backup(&mut self, label: &str, spare: Option<&str>) -> Res<Option<PathBuf>> {
        let _closed = self.hold_game_closed()?;
        let folder = self.home.join("saves");
        let Some(made) = saves::copy(&self.program().join("_sd"), &folder, label)? else { return Ok(None) };
        self.state.more.backups.push(made.clone());
        self.state.more.backups = saves::keep_newest(&folder, &self.state.more.backups, spare);
        self.save()?;
        Ok(Some(folder.join(made)))
    }

    /// The sentence for this mod's card that is shown once.
    pub fn parts_note(&mut self, name: &str) -> Option<String> {
        self.state.more.backup_unsaid.take_if(|unsaid| unsaid == name)?;
        let _ = self.save(); // at worst it is said twice
        Some("Your saves were backed up.".into())
    }
}
