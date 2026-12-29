//! SHARE (from the Switch manager's share.py): a mod as a zip that other players can add. It holds only what any manager
//! can take in without running anything: whole files of the game and programs stay out, and the answer says what did.

use std::fs;
use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::{Loader, Res, at, collect, import, read_json, zip};

const FOLDER: &str = "Shared mods";
const MAX_BYTES: u64 = 300_000_000;
const KEYS: [&str; 8] = ["name", "author", "version", "description", "env", "ask_off", "originals", "makes"];
const TEXTS: [&str; 5] = ["readme", "license", "licence", "copying", "notes"];

impl Loader {
    /// Saves the share zip of a mod. Returns where it is and what was left out ("files/ (9 files)").
    pub fn share(&self, id: &str) -> Res<(PathBuf, Vec<String>)> {
        if !self.mods()?.iter().any(|m| m == id) {
            return Err("There is no such mod to share.".into());
        }
        let folder = self.home.join("mods").join(id);
        let name = self.info(id)?.name;
        if self.has_parts(id)? || folder.join("native").exists() {
            return Err(format!("{name} runs a program of its own, so it can't be shared as a zip."));
        }
        if self.code(id)?.is_empty() && self.data(id)?.is_empty() && self.info(id)?.env.is_empty() {
            return Err(format!("{name} is made of whole files of the game, which can't be passed on, so there is nothing to share."));
        }
        let doc: Map<String, Value> = read_json(&folder.join("mod.json"))?;
        let kept: Map<String, Value> = doc.into_iter().filter(|(key, _)| KEYS.contains(&key.as_str())).collect();
        let blob = read_json::<Value>(&folder.join("data.json")).ok().and_then(|doc| doc["data"].as_str().map(str::to_lowercase));
        let wanted = |rel: &str| {
            let low = rel.to_lowercase();
            let text = TEXTS.iter().any(|t| low.starts_with(t)) && (low.ends_with(".txt") || low.ends_with(".md") || !low.contains('.'));
            !rel.contains('/') && (text || ["code.json", "data.json", "changelog.txt", "preview.png", "preview.jpg"].contains(&low.as_str()) || blob.as_ref() == Some(&low))
        };
        let mut paths = Vec::new();
        collect(&folder, &mut paths)?;
        paths.sort();
        let mut files = vec![(format!("{id}/mod.json"), format!("{}\n", serde_json::to_string_pretty(&kept).map_err(|e| e.to_string())?).into_bytes())];
        let (mut left, mut total) = (Vec::<(String, usize)>::new(), 0);
        for path in paths {
            let rel = path.strip_prefix(&folder).unwrap_or(&path).to_string_lossy().replace('\\', "/");
            if rel == "mod.json" || import::is_junk(&rel) {
                continue;
            }
            if wanted(&rel) && !path.is_symlink() {
                total += at(fs::metadata(&path), "read", &path)?.len();
                if total > MAX_BYTES {
                    return Err(format!("{name} is too big to share (over {} MB).", MAX_BYTES / 1_000_000));
                }
                files.push((format!("{id}/{rel}"), at(fs::read(&path), "read", &path)?));
                continue;
            }
            let top = rel.split_once('/').map_or(rel.clone(), |(top, _)| format!("{top}/"));
            match left.iter_mut().find(|(name, _)| *name == top) {
                Some((_, count)) => *count += 1,
                None => left.push((top, 1)),
            }
        }
        let list: Vec<(&str, &[u8])> = files.iter().map(|(name, data)| (name.as_str(), data.as_slice())).collect();
        let packed = zip::pack(&list);
        // the same checks another manager makes when it is added
        zip::entries(&packed).and_then(|all| import::check(&all)).map_err(|e| format!("The share zip of {name} would not add as a mod ({e})"))?;
        let out = self.home.join(FOLDER);
        at(fs::create_dir_all(&out), "make", &out)?;
        let (target, part) = (out.join(format!("{id}.zip")), out.join(format!("{id}.zip.part")));
        at(fs::write(&part, packed).and_then(|()| fs::rename(&part, &target)), "write", &target)?;
        let left = left.into_iter().map(|(name, count)| match count {
            _ if !name.ends_with('/') => name,
            1 => format!("{name} (1 file)"),
            n => format!("{name} ({n} files)"),
        }).collect();
        Ok((target, left))
    }
}
