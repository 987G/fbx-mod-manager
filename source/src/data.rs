//! Data mods: `data.json` names places inside the game's own files, `data.bin` holds the new bytes.
//!
//! For changes that are small beside the file, such as a few pictures in a pack of 350 MB. The mod holds only checksums
//! of the old bytes; the bytes themselves are kept in `originals/places/<mod>.bin` before the first one is changed.
//! Whether such a mod is on is read from the files each time.

use std::collections::BTreeSet;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use md5::{Digest, Md5};
use serde::Deserialize;

use crate::{Mode, Res, at, beside, read_json};

#[derive(Deserialize)]
struct Patch {
    file: String,
    size: u64,
    at: u64,
    len: usize,
    old: String,
    new: String,
    from: usize,
}

#[derive(Deserialize)]
struct Doc {
    data: String,
    places: Vec<Patch>,
}

/// One checked place: `new` is what the mod puts there, `old` the md5 of what the game has there.
pub struct Place {
    pub file: String,
    size: u64,
    start: u64,
    old: String,
    new: Vec<u8>,
}

pub(crate) fn md5(bytes: &[u8]) -> String {
    Md5::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

pub fn overlap(a: &[Place], b: &[Place]) -> bool {
    let end = |p: &Place| p.start + p.new.len() as u64;
    a.iter().any(|x| b.iter().any(|y| x.file == y.file && x.start < end(y) && y.start < end(x)))
}

pub fn files(places: &[Place]) -> BTreeSet<String> {
    places.iter().map(|p| p.file.clone()).collect()
}

/// The places of a mod, sorted by file; none when it has no data.json.
pub fn read(folder: &Path) -> Res<Vec<Place>> {
    let path = folder.join("data.json");
    if !path.is_file() {
        return Ok(Vec::new());
    }
    let wrong = |what: String| format!("{} is not right: {what}", path.display());
    let doc: Doc = read_json(&path)?;
    if doc.data.contains(['/', '\\', ':']) {
        return Err(wrong(format!("the name {}", doc.data)));
    }
    let blob = folder.join(&doc.data);
    let blob = at(fs::read(&blob), "read", &blob)?;
    let mut out = Vec::new();
    for p in doc.places {
        let file = p.file.replace('\\', "/").to_uppercase();
        if file.contains(':') || file.split('/').any(|part| part.is_empty() || part.starts_with('.')) {
            return Err(wrong(format!("the file name {file}")));
        }
        let new = p.from.checked_add(p.len).and_then(|end| blob.get(p.from..end)).unwrap_or_default().to_vec();
        let fits = p.at.checked_add(p.len as u64).is_some_and(|end| end <= p.size);
        if new.is_empty() || !fits || md5(&new) != p.new || p.old == p.new {
            return Err(wrong(format!("the bytes for {file} at {}", p.at)));
        }
        out.push(Place { file, size: p.size, start: p.at, old: p.old, new });
    }
    out.sort_by(|a, b| (&a.file, a.start).cmp(&(&b.file, b.start)));
    if let Some(pair) = out.windows(2).find(|pair| overlap(&pair[..1], &pair[1..])) {
        return Err(wrong(format!("two places overlap in {}", pair[0].file)));
    }
    if out.is_empty() { Err(wrong("it names no places".into())) } else { Ok(out) }
}

/// What the game has at every place now. None: a file is missing, shorter or longer than the mod expects.
fn now(game: &Path, places: &[Place]) -> Option<Vec<Vec<u8>>> {
    let mut out = Vec::new();
    for group in places.chunk_by(|a, b| a.file == b.file) {
        let mut file = File::open(game.join(&group[0].file)).ok()?;
        if group.iter().any(|p| Some(p.size) != file.metadata().ok().map(|m| m.len())) {
            return None;
        }
        for place in group {
            let mut bytes = vec![0; place.new.len()];
            file.seek(SeekFrom::Start(place.start)).ok()?;
            file.read_exact(&mut bytes).ok()?;
            out.push(bytes);
        }
    }
    Some(out)
}

/// The old bytes of every place from the safety copy, if it is whole.
fn kept(safe: &Path, places: &[Place]) -> Option<Vec<Vec<u8>>> {
    let all = fs::read(safe).ok()?;
    let mut rest = all.as_slice();
    let mut out = Vec::new();
    for place in places {
        let (mine, more) = rest.split_at_checked(place.new.len())?;
        if md5(mine) != place.old {
            return None;
        }
        out.push(mine.to_vec());
        rest = more;
    }
    rest.is_empty().then_some(out)
}

/// A place cut off halfway by a power cut holds old and new bytes side by side: still ours, so it can be repaired.
fn judge(place: &Place, now: &[u8], old: Option<&Vec<u8>>) -> Mode {
    if now == place.new {
        Mode::On
    } else if md5(now) == place.old {
        Mode::Off
    } else if old.is_some_and(|old| now.iter().zip(old).zip(&place.new).all(|((n, o), w)| n == o || n == w)) {
        Mode::Partly
    } else {
        Mode::Foreign
    }
}

fn modes(game: &Path, safe: &Path, places: &[Place]) -> Option<Vec<Mode>> {
    let old = kept(safe, places);
    let found = now(game, places)?;
    Some(places.iter().zip(&found).enumerate().map(|(i, (p, n))| judge(p, n, old.as_ref().map(|o| &o[i]))).collect())
}

pub fn mode(game: &Path, safe: &Path, places: &[Place]) -> Mode {
    let Some(found) = modes(game, safe, places) else { return Mode::Foreign };
    let all = |mode| found.iter().all(|m| *m == mode);
    match () {
        _ if found.contains(&Mode::Foreign) => Mode::Foreign,
        _ if all(Mode::On) => Mode::On,
        _ if all(Mode::Off) => Mode::Off,
        _ => Mode::Partly,
    }
}

/// Which places have to be written (by number), after the old bytes are safe on the disk. Changes nothing in the game.
/// `repair`: writing was interrupted, so a place that holds anything else is ours too.
pub fn prepare(game: &Path, safe: &Path, places: &[Place], on: bool, repair: bool) -> Res<Vec<usize>> {
    let want = if on { Mode::On } else { Mode::Off };
    let found = modes(game, safe, places).ok_or("A file of the game is missing or has another size than this mod expects. Nothing was changed.")?;
    let whole = kept(safe, places).is_some();
    if let Some(i) = found.iter().position(|m| *m == Mode::Foreign).filter(|_| !(repair && whole)) {
        return Err(format!("{} holds something else where this mod makes its change. Nothing was changed.", places[i].file));
    }
    let work: Vec<usize> = (0..places.len()).filter(|i| found[*i] != want).collect();
    if work.is_empty() || whole {
        return Ok(work);
    }
    // the first time, only possible from the untouched files; a safety copy of another version goes
    if !found.iter().all(|m| *m == Mode::Off) {
        return Err(format!("The safety copy {} is missing or damaged. Nothing was changed.", safe.display()));
    }
    let old = now(game, places).ok_or("The game's files could not be read. Nothing was changed.")?.concat();
    if let Some(folder) = safe.parent() {
        at(fs::create_dir_all(folder), "make", folder)?;
    }
    let part = beside(safe);
    let mut file = at(File::create(&part), "write", &part)?;
    at(file.write_all(&old).and_then(|()| file.sync_all()), "write", &part)?;
    drop(file);
    at(fs::rename(&part, safe), "write", safe)?;
    if kept(safe, places).is_none() {
        return Err("The safety copy came out wrong. Nothing was changed.".into());
    }
    Ok(work)
}

/// Writes the new or the old bytes into the files and checks them.
pub fn write(game: &Path, safe: &Path, places: &[Place], work: &[usize], on: bool) -> Res<()> {
    let old = kept(safe, places).ok_or("The safety copy is damaged. Nothing was changed.")?;
    // every file is opened before the first one is changed
    let mut open = Vec::new();
    for group in work.chunk_by(|a, b| places[*a].file == places[*b].file) {
        let path = game.join(&places[group[0]].file);
        let file = at(OpenOptions::new().read(true).write(true).open(&path), "write", &path)?;
        let time = at(file.metadata().and_then(|m| m.modified()), "read", &path)?;
        open.push((file, time, path, group));
    }
    for (file, time, path, group) in &mut open {
        for i in group.iter() {
            let bytes = if on { &places[*i].new } else { &old[*i] };
            let done = file.seek(SeekFrom::Start(places[*i].start)).and_then(|_| file.write_all(bytes));
            done.map_err(|e| format!("Could not write {}: {e}. Turn the mod off to get the original back.", path.display()))?;
        }
        // the game's own index lists file times: keep the original's
        at(file.sync_all().and_then(|()| file.set_modified(*time)), "write", path)?;
    }
    drop(open);
    if mode(game, safe, places) != if on { Mode::On } else { Mode::Off } {
        return Err("The changes did not arrive as they should. Turn the mod off.".into());
    }
    Ok(())
}
