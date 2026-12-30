//! A roster as a pack of differences (`roster.pack` in the mod's folder): it holds only what is different from the game's own files,
//! and the finished files are made here from those. FBXROST1, u32 length, then deflated: u32 length and JSON (`results`), and for each
//! result its steps: how many bytes stay, then n * 2 + kind; kind 0: n new bytes follow, kind 1: n bytes of the game's own file from
//! the place that follows. Numbers have 7 bits a byte, the lowest first.

use std::fs;
use std::path::Path;

use md5::{Digest, Md5};
use serde::Deserialize;

use crate::equipment::Made;
use crate::{Loader, Res, at};

pub const FILE: &str = "roster.pack";
const MARK: &[u8] = b"FBXROST1";
const LARGEST: usize = 64 << 20;

#[derive(Deserialize)]
struct Head { results: Vec<Result_> }
#[derive(Deserialize)]
struct Result_ {
    from: String,
    md5: String,
    size: usize,
    to: Vec<String>,
    result: String,
    ops: usize,
}

fn sum(bytes: &[u8]) -> String { Md5::digest(bytes).iter().map(|b| format!("{b:02x}")).collect() }

fn number(ops: &mut &[u8]) -> Option<usize> {
    let mut out = 0usize;
    for shift in (0..35).step_by(7) {
        let (&byte, rest) = ops.split_first()?;
        *ops = rest;
        out |= usize::from(byte & 127) << shift;
        if byte < 128 { return Some(out) }
    }
    None
}

/// The steps on the game's own file. None: they do not fit it.
fn change(own: &[u8], mut ops: &[u8]) -> Option<Vec<u8>> {
    let (mut out, mut at) = (own.to_vec(), 0usize);
    while !ops.is_empty() {
        at = at.checked_add(number(&mut ops)?)?;
        let word = number(&mut ops)?;
        let end = at.checked_add(word >> 1)?;
        let new = if word & 1 == 1 {
            let from = number(&mut ops)?;
            own.get(from..from.checked_add(word >> 1)?)?
        } else {
            let (new, rest) = ops.split_at_checked(word >> 1)?;
            ops = rest;
            new
        };
        out.get_mut(at..end)?.copy_from_slice(new);
        at = end;
    }
    Some(out)
}

/// Makes the files of the pack in `folder`, from the game's own files. Everything is checked before the first one is written.
pub(crate) fn make(loader: &Loader, from: &Path, folder: &Path, files: &[&'static str]) -> Res<Vec<Made>> {
    let path = from.join(FILE);
    let damaged = || format!("{} is damaged. Get the mod again. Nothing was changed.", path.display());
    let packed = at(fs::read(&path), "read", &path)?;
    let rest = packed.strip_prefix(MARK).filter(|rest| rest.len() > 4).ok_or_else(damaged)?;
    let raw = miniz_oxide::inflate::decompress_to_vec_zlib_with_limit(&rest[4..], LARGEST).map_err(|_| damaged())?;
    let word = |bytes: &[u8]| bytes.first_chunk().map(|b| u32::from_le_bytes(*b) as usize);
    if word(rest) != Some(raw.len()) { return Err(damaged()) }
    let end = word(&raw).and_then(|n| n.checked_add(4)).filter(|end| *end <= raw.len()).ok_or_else(damaged)?;
    let head: Head = serde_json::from_slice(&raw[4..end]).map_err(|_| damaged())?;
    let mut ops = &raw[end..];
    let mut out: Vec<(&'static str, Vec<u8>, String)> = Vec::new();
    for r in head.results {
        let own = loader.own_file(&r.from).ok_or_else(|| format!("{} is missing in the game folder. Nothing was changed.", r.from))?;
        let own = at(fs::read(&own), "read", &own)?;
        if own.len() != r.size || sum(&own) != r.md5 {
            return Err(format!("This roster needs the game's own files of version 01.018.000, and {} is another one. Nothing was changed.", r.from));
        }
        let (mine, later) = ops.split_at_checked(r.ops).ok_or_else(damaged)?;
        ops = later;
        let new = change(&own, mine).filter(|new| sum(new) == r.result).ok_or_else(damaged)?;
        for to in r.to {
            let name = files.iter().find(|name| **name == to).ok_or_else(damaged)?;
            out.push((name, new.clone(), r.result.clone()));
        }
    }
    if files.iter().any(|name| out.iter().filter(|(to, ..)| to == name).count() != 1) { return Err(damaged()) }
    out.into_iter().map(|(name, bytes, md5)| {
        let to = folder.join(name);
        if let Some(up) = to.parent() { at(fs::create_dir_all(up), "make", up)?; }
        at(fs::write(&to, &bytes), "write", &to)?;
        Ok(Made { path: name, size: bytes.len() as u64, md5 })
    }).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn steps() {
        let own = b"abcdefghij";
        // two stay, two new; one stays, three from place 0
        assert_eq!(change(own, &[2, 4, b'X', b'Y', 1, 7, 0]).unwrap(), b"abXYeabcij");
        assert_eq!(change(own, &[]).unwrap(), own);
        for bad in [&[2u8, 4, b'X'][..], &[9, 4, 1, 2], &[2, 7, 9], &[0x80], &[0xff, 0xff, 0xff, 0xff, 0xff, 1], &[2]] { assert_eq!(change(own, bad), None, "{bad:?}"); }
        assert_eq!(number(&mut &[0x80, 1][..]), Some(128));
    }
}
