//! The manager gets its own new versions. The old program fetches and checks the zip and puts the new program in its place; the
//! new one then changes the mods: what is on and different goes out with the old files and comes back with the new ones. If that
//! is cut off anywhere, the next start goes on with it.

use std::fs;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use serde_json::{Value, json};

use crate::sets::Set;
use crate::sha256::sha256;
use crate::{Loader, Mode, Res, at, collect, import, motions, names, net, read_json, write_text, zip};

pub(crate) static FETCHING: std::sync::Mutex<Option<(String, f32)>> = std::sync::Mutex::new(None);
fn fetching(now: Option<(String, f32)>) { *FETCHING.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = now; }

const OWNER: &str = "/987G/fbx-mod-manager/";
const PROGRAM: &str = "FBX Mod Manager.exe";
/// Where the version before the last update stays.
const BEFORE: &str = "version before";
/// The mods that came new with an update.
const FRESH: &str = "fresh.json";
/// The one folder in the zip.
const TOP: &str = "FBX Mod Manager/";
const LARGEST: u64 = 200 << 20;
const LARGEST_MOTIONS: u64 = 1 << 30;

#[derive(Deserialize)]
struct Release { #[serde(default)] draft: bool, assets: Vec<Asset> }
#[derive(Clone, Deserialize)]
struct Asset { name: String, size: u64, #[serde(default)] digest: Option<String>, browser_download_url: String }

impl Asset {
    fn fetch(&self, most: u64, told: &mut dyn FnMut(u64)) -> Res<Vec<u8>> {
        let path = self.browser_download_url.strip_prefix("https://github.com").filter(|p| p.starts_with(&format!("{OWNER}releases/download/")) && !p.contains(".."));
        let want = self.digest.as_deref().and_then(|d| d.strip_prefix("sha256:"));
        let (Some(path), Some(want)) = (path, want) else { return Err("This version can't be checked, so it wasn't downloaded. Get it from the download page.".into()) };
        if self.size > most { return Err("The download is larger than it should be.".into()) }
        let data = net::get("github.com", path, self.size, told)?;
        let sum: String = sha256(&data).iter().map(|b| format!("{b:02x}")).collect();
        if data.len() as u64 == self.size && sum.eq_ignore_ascii_case(want) { Ok(data) } else { Err("The download did not arrive whole. Try it again.".into()) }
    }
}

/// "0.6.10" as numbers, so that it comes after "0.6.9".
fn number(text: &str) -> Option<Vec<u32>> { text.split('.').map(|n| n.parse().ok()).collect::<Option<Vec<_>>>().filter(|n| (1..=4).contains(&n.len())) }

/// The newest file whose name is `before`, a version, and anything that starts with `after`.
fn newest(all: &[Release], before: &str, after: &str) -> Option<(Vec<u32>, String, Asset)> {
    all.iter().filter(|r| !r.draft).flat_map(|r| &r.assets).filter_map(|a| {
        let rest = a.name.strip_prefix(before)?;
        let end = rest.find(after)?;
        let ok = (a.name.ends_with(".zip") || a.name.ends_with(".fbxmotions")) && !a.name.contains(['/', '\\']);
        Some((number(&rest[..end]).filter(|_| ok)?, rest[..end].to_string(), a.clone()))
    }).max_by(|a, b| a.0.cmp(&b.0))
}

fn releases() -> Res<Vec<Release>> {
    let raw = net::get("api.github.com", &format!("/repos{OWNER}releases?per_page=10"), 4 << 20, &mut |_| {})?;
    serde_json::from_slice(&raw).map_err(|_| "GitHub's answer could not be read.".to_string())
}

fn same_tree(a: &Path, b: &Path) -> bool {
    let all = |root: &Path| { let mut out = Vec::new(); collect(root, &mut out).ok()?; let mut out: Vec<PathBuf> = out.iter().filter_map(|p| p.strip_prefix(root).ok().map(Path::to_path_buf)).collect(); out.sort(); Some(out) };
    let (x, y) = (all(a), all(b));
    x.is_some() && x == y && x.iter().flatten().all(|rel| fs::read(a.join(rel)).is_ok_and(|one| fs::read(b.join(rel)).is_ok_and(|two| one == two)))
}

fn copy_all(from: &Path, to: &Path) -> std::io::Result<()> {
    fs::create_dir_all(to)?;
    for entry in fs::read_dir(from)?.flatten() {
        let (one, there) = (entry.path(), to.join(entry.file_name()));
        if one.is_dir() { copy_all(&one, &there)?; } else { fs::copy(&one, &there)?; }
    }
    Ok(())
}

fn folder(home: &Path) -> PathBuf { home.join("update") }

impl Loader {
    /// Why this copy does not update itself; None: it does.
    fn stays(&self) -> Option<&'static str> {
        let own = [names::NOW, names::OLD].iter().any(|name| self.info(name).is_ok_and(|info| info.version.starts_with("0.0.")));
        if own || self.home.join("no-update.txt").exists() { return Some("This copy has a test version in it, so it doesn't update itself.") }
        None
    }

    /// Looks for newer versions. "manager": there is one, "ready": it is here already, "motions": a newer file than the one built.
    pub fn update_check(&self) -> Res<Value> {
        if let Some(why) = self.stays() { return Ok(json!({"stays": why})) }
        let all = releases()?;
        let mine = number(env!("CARGO_PKG_VERSION")).unwrap_or_default();
        let new = newest(&all, "FBX-Mod-Manager-", "-").filter(|(n, ..)| *n > mine).map(|(_, text, _)| text);
        let ready = new.is_some() && fs::read_to_string(folder(&self.home).join("ready.txt")).ok() == new;
        let built = self.built().and_then(|b| number(&b.version));
        let motions = newest(&all, "Real-Pitching-Motions-", ".fbxmotions").map(|(n, text, a)| json!({"version": text, "size": a.size, "newer": built.is_some_and(|b| n > b)}));
        Ok(json!({"manager": new, "ready": ready, "motions": motions, "before": self.update_before()}))
    }

    /// Fetches the newest version and unpacks it beside this one. Nothing of what is in use changes.
    pub fn update_get(&self) -> Res<Value> {
        if let Some(why) = self.stays() { return Err(why.into()) }
        let all = releases()?;
        let Some((_, version, asset)) = newest(&all, "FBX-Mod-Manager-", "-") else { return Err("There is no newer version.".into()) };
        fetching(Some((version.clone(), 0.0)));
        #[allow(clippy::cast_precision_loss, clippy::cast_possible_truncation)]
        let data = asset.fetch(LARGEST, &mut |n| fetching(Some((version.clone(), (n as f64 / asset.size.max(1) as f64).min(1.0) as f32))));
        fetching(None);
        let data = data?;
        let place = folder(&self.home);
        if place.join("was.json").exists() { return Err("The last update is not finished yet. Start the manager again.".into()) }
        if place.exists() { at(fs::remove_dir_all(&place), "clear", &place)?; }
        let new = place.join("new");
        let made = (|| {
            let entries = zip::entries(&data)?;
            let mut seen = std::collections::BTreeSet::new();
            for entry in &entries {
                if let Some(why) = import::problem(entry, &mut seen) { return Err(format!("{} in it has {why}", entry.name)) }
                let Some(rel) = entry.name.strip_prefix(TOP).filter(|rel| !rel.is_empty() && !entry.is_folder()) else { continue };
                let target = new.join(rel);
                if let Some(parent) = target.parent() { at(fs::create_dir_all(parent), "make", parent)?; }
                at(fs::write(&target, zip::open(&data, entry)?), "write", &target)?;
            }
            let program = fs::read(new.join(PROGRAM)).unwrap_or_default();
            let library = [names::OLD, names::NOW].iter().any(|name| new.join("mods").join(name).join("native/version.dll").is_file());
            if !program.starts_with(b"MZ") || !library { return Err("something is missing in it".to_string()) }
            write_text(&place.join("ready.txt"), &version)
        })();
        if let Err(e) = made {
            let _ = fs::remove_dir_all(&place);
            return Err(format!("The new version could not be unpacked: {e}. Nothing was changed."));
        }
        Ok(json!({"version": version}))
    }

    /// Puts the new program in this one's place; Windows lets a running program be renamed. The caller then starts it and ends.
    pub fn update_swap(&self) -> Res<PathBuf> {
        drop(self.hold_game_closed()?);
        if self.fastballx_is_open() { return Err("FastballX is open. Close it first, then update.".into()) }
        let (place, own) = (folder(&self.home), self.home.join(PROGRAM));
        if !place.join("ready.txt").is_file() { return Err("The new version is not here yet.".into()) }
        let (new, old, part) = (place.join("new").join(PROGRAM), place.join("old.exe"), self.home.join("FBX Mod Manager.part"));
        // whole on the disk first: what is left are two renames
        let copied = fs::copy(&new, &part).and_then(|_| fs::OpenOptions::new().write(true).open(&part)).and_then(|file| file.sync_all());
        if let Err(e) = copied {
            let _ = fs::remove_file(&part);
            return Err(format!("The new program could not be put in its place ({e}). Nothing was changed."));
        }
        write_text(&place.join("from.txt"), env!("CARGO_PKG_VERSION"))?;
        let _ = fs::remove_file(&old);
        at(fs::rename(&own, &old), "move", &own)?;
        #[cfg(feature = "trial")]
        if std::env::var("FBX_BETWEEN").is_ok() { std::thread::sleep(std::time::Duration::from_secs(4)); }
        if let Err(e) = fs::rename(&part, &own) {
            let _ = fs::rename(&old, &own);
            let _ = fs::remove_file(&part);
            return Err(format!("The new program could not be put in its place ({e}). Nothing was changed."));
        }
        Ok(own)
    }

    fn fastballx_is_open(&self) -> bool {
        let program = self.config.fastballx.join("FastballX.exe");
        fs::OpenOptions::new().write(true).open(program).is_err_and(|e| e.raw_os_error() == Some(32)) // 5 is a folder without the right to write, not an open program
    }

    /// The version before the last update, if it is still here.
    pub fn update_before(&self) -> Option<String> {
        let kept = self.home.join(BEFORE);
        let version = fs::read_to_string(kept.join("version.txt")).ok()?;
        (kept.join(PROGRAM).is_file() && number(&version).is_some()).then_some(version)
    }

    /// Back to the version before: it is made ready like a new one, and goes in the same way.
    pub fn update_back(&mut self) -> Res<PathBuf> {
        let Some(version) = self.update_before() else { return Err("The version before is no longer here.".into()) };
        drop(self.hold_game_closed()?);
        if self.fastballx_is_open() { return Err("FastballX is open. Close it first.".into()) }
        let (place, kept) = (folder(&self.home), self.home.join(BEFORE));
        if place.join("was.json").exists() { return Err("The last update is not finished yet. Start the manager again.".into()) }
        if place.exists() { at(fs::remove_dir_all(&place), "clear", &place)?; }
        let new = place.join("new");
        at(copy_all(&kept, &new), "copy", &kept)?;
        // an older version knows the mod by its older name only
        let renamed = number(&version).is_some_and(|n| n < names::SINCE.to_vec());
        if renamed { names::change(&self.home, names::NOW, names::OLD)?; *self = Loader::new(&self.home)?; }
        let _ = fs::remove_file(new.join("version.txt"));
        let _ = fs::remove_file(new.join(FRESH));
        for name in read_json::<Vec<String>>(&kept.join(FRESH)).unwrap_or_default() {
            if !self.mods()?.contains(&name) { continue }
            if let Some((owner, _)) = self.roster_owner()? && self.rosters_on(&owner)?.contains(&name) { self.put_roster(&owner, None)?; }
            if self.mode(&name)? != Mode::Off { self.uninstall(&name)?; }
            let from = self.home.join("mods").join(&name);
            at(fs::create_dir_all(place.join("gone")), "make", &place)?;
            at(fs::rename(&from, place.join("gone").join(&name)), "move", &from)?;
        }
        write_text(&place.join("ready.txt"), &version)?;
        self.update_swap().inspect_err(|_| {
            // still this version: what was taken out for the older one belongs here
            for entry in fs::read_dir(place.join("gone")).into_iter().flatten().flatten() { let _ = fs::rename(entry.path(), self.home.join("mods").join(entry.file_name())); }
            let _ = fs::remove_dir_all(&place);
            if renamed { let _ = names::settle(&self.home); }
        })
    }

    /// What the update took out stays here as the version before.
    fn keep_before(&self, place: &Path) -> std::io::Result<()> {
        let (old, kept) = (place.join("old.exe"), self.home.join(BEFORE));
        let version = fs::read_to_string(place.join("from.txt")).unwrap_or_else(|_| "0.6.8".into()); // the only one that did not say
        if !old.is_file() { return Ok(()) }
        if kept.exists() { fs::remove_dir_all(&kept)?; }
        fs::create_dir_all(&kept)?;
        fs::rename(place.join("gone"), kept.join("mods"))?;
        let _ = fs::rename(place.join(FRESH), kept.join(FRESH));
        fs::rename(&old, kept.join(PROGRAM))?;
        fs::write(kept.join("version.txt"), version)
    }

    /// The new program's part, at its first start and after every one that was cut off. Returns what to say, if anything.
    pub fn update_finish(&mut self) -> Res<Option<String>> {
        names::settle(&self.home)?;
        *self = Loader::new(&self.home)?;
        let place = folder(&self.home);
        let new = place.join("new");
        let version = fs::read_to_string(place.join("ready.txt")).unwrap_or_default();
        let _ = fs::remove_file(self.home.join("FBX Mod Manager.part")); // a swap that was cut off
        // fetched, but the old program is still the one that runs
        if !new.is_dir() || number(&version) != number(env!("CARGO_PKG_VERSION")) { return Ok(None) }
        drop(self.hold_game_closed()?);
        let was: Set = if place.join("was.json").exists() { read_json(&place.join("was.json"))? } else {
            let _ = self.code_again(); // FastballX may have been updated just before
            let now = self.as_now()?;
            write_text(&place.join("was.json"), &json!(now).to_string())?;
            now
        };
        let gone = place.join("gone");
        at(fs::create_dir_all(&gone), "make", &gone)?;
        let mods: Vec<String> = fs::read_dir(new.join("mods")).into_iter().flatten().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        for name in mods {
            let (from, to) = (new.join("mods").join(&name), self.home.join("mods").join(&name));
            if same_tree(&from, &to) { continue }
            if to.exists() {
                if self.mode(&name)? != Mode::Off { self.uninstall(&name)?; }
                let _ = fs::remove_dir_all(gone.join(&name));
                at(fs::rename(&to, gone.join(&name)), "move", &to)?;
            }
            else {
                // noted before it is there: going back takes it out again, because the older version may not know such a mod
                let mut first: Vec<String> = read_json(&place.join(FRESH)).unwrap_or_default();
                if !first.contains(&name) { first.push(name.clone()); write_text(&place.join(FRESH), &json!(first).to_string())?; }
            }
            at(fs::create_dir_all(self.home.join("mods")), "make", &self.home)?;
            at(fs::rename(&from, &to), "write", &to)?;
        }
        for entry in fs::read_dir(&new).into_iter().flatten().flatten().filter(|e| e.path().is_file() && e.file_name() != PROGRAM) {
            let _ = fs::copy(entry.path(), self.home.join(entry.file_name())); // texts
        }
        // a roster is never in before it is chosen: said once, or the update would seem to change nothing
        let fresh: Vec<String> = read_json(&place.join(FRESH)).unwrap_or_default();
        let roster = fresh.iter().filter_map(|name| self.info(name).ok()).find(|info| info.makes.as_deref() == Some("roster"));
        let news = roster.map_or(String::new(), |info| format!(" New: {}. Choose them at the top of the card of Real Baseball Overhaul, then start a new save.", info.name));
        let known = self.mods()?;
        let to = Set { mods: was.mods.into_iter().filter(|(name, _)| known.contains(name)).collect(), ..was };
        let back = self.go(&to);
        let _ = self.keep_before(&place); // only the way back: the update itself is done
        at(fs::remove_dir_all(&place), "clear", &place).or_else(|_| fs::remove_file(place.join("was.json")).and_then(|()| fs::remove_file(place.join("ready.txt"))).map_err(|e| e.to_string()))?;
        back.map_err(|e| format!("Version {version} is in, but not every mod could be switched on again: {e}"))?;
        Ok(Some(format!("FBX Mod Manager {version} is in. Your mods are switched as before.{news}")))
    }

    /// Fetches the real pitching motions and builds them, all in one.
    pub fn motions_get(&mut self) -> Res<Value> {
        drop(self.hold_game_closed()?);
        let _quiet = motions::Quiet;
        motions::step("Looking at your game's files", 0.0);
        if self.motions_fit().is_err() { let _ = self.put_right(); }
        self.motions_fit()?;
        motions::step("Looking for the file", 0.0);
        let Some((.., asset)) = newest(&releases()?, "Real-Pitching-Motions-", ".fbxmotions") else { return Err("The motions could not be found on the download page.".into()) };
        let size = asset.size.max(1);
        #[allow(clippy::cast_precision_loss)]
        let data = asset.fetch(LARGEST_MOTIONS, &mut |n| motions::step(&format!("Downloading: {} of {} MB", n / 1_000_000, size / 1_000_000), n as f64 / size as f64))?;
        let file = self.home.join("motions.download");
        at(fs::write(&file, data), "write", &file)?;
        let done = self.add_motions(&file);
        let _ = fs::remove_file(&file);
        done.map(|shown| json!(shown))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn which_is_newest() {
        let one = |name: &str| Asset { name: name.into(), size: 1, digest: None, browser_download_url: String::new() };
        let all = vec![Release { draft: false, assets: ["FBX-Mod-Manager-0.6.9-simulation-0.1.1-beta.zip", "FBX-Mod-Manager-0.6.9-simulation-0.1.1-beta.zip.sha256", "Real-Pitching-Motions-2.fbxmotions", "Real-Pitching-Motions-3.fbxmotions.sha256"].map(one).into() },
            Release { draft: false, assets: vec![one("FBX-Mod-Manager-0.6.10-simulation-0.2-beta.zip"), one("FBX-Mod-Manager-x-y.zip")] }, Release { draft: true, assets: vec![one("FBX-Mod-Manager-9.0-a.zip")] }];
        assert_eq!(newest(&all, "FBX-Mod-Manager-", "-").unwrap().1, "0.6.10");
        assert_eq!(newest(&all, "Real-Pitching-Motions-", ".fbxmotions").unwrap().1, "2");
        assert!(newest(&all, "Other-", "-").is_none() && number("0.6.x").is_none());
        for (url, digest) in [("https://github.com/someone/else/releases/download/a.zip", Some("sha256:00")), ("https://github.com/987G/fbx-mod-manager/releases/download/../x", Some("sha256:00")), ("https://github.com/987G/fbx-mod-manager/releases/download/t/a.zip", None)] {
            let asset = Asset { digest: digest.map(String::from), browser_download_url: url.into(), ..one("a.zip") };
            assert!(asset.fetch(10, &mut |_| {}).unwrap_err().contains("can't be checked"), "{url}");
        }
    }
}
