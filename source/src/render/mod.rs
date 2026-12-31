//! Makes the 512x512 pictures of career equipment (bats, gloves, shoes, guards ...) from the player's own files of the PS5 version.
//! The game is only read. The same files give the same bytes on every PC.
//!
//! Only `Banks` and `render` are for the outside.

mod bank;
mod bcn;
mod draw;
mod encode;
mod model;
mod slots;

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};

use serde::Deserialize;

pub type Res<T> = Result<T, String>;

/// Bytes of a finished picture.
pub const PICTURE: usize = 1 << 18;
const LIST: &str = "FRONTEND/EQUIPMENT/MLBEQUIPMENT.JSON";

/// A piece of equipment that has a renderer.
#[cfg(test)]
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Item { pub id: u32, pub kind: u32, pub maker: String, pub name: String }

#[derive(Deserialize)]
struct Gear { makers: Vec<Maker>, eqlist: Vec<Piece> }
#[derive(Deserialize)]
struct Maker { id: i64, name: String, #[serde(default)] abbrv: String }
#[derive(Deserialize)]
#[cfg_attr(not(test), allow(dead_code))]
struct Piece {
    id: u32, #[serde(rename = "type")] kind: u32, name: String, brand: i64,
    #[serde(default)] enb: i64, #[serde(default)] tier: i64, #[serde(default)] style: i64, #[serde(default)] modelname: String, #[serde(default)] gfxinfo: String,
}

/// What was read once and is needed again: the tables of the texture banks, the shared models, the text files. Give the same one to every
/// call, also from several threads at once. It holds no file open. About 40 MB when all items are made.
#[derive(Default)]
pub struct Banks {
    banks: Kept<bank::Bank>,
    models: Kept<model::Model>,
    texts: Kept<Vec<Vec<String>>>,
    gear: Kept<Gear>,
}

#[cfg(test)]
impl Banks { pub fn new() -> Banks { Banks::default() } }

type Slot<T> = Arc<Mutex<Option<Arc<T>>>>;
struct Kept<T>(Mutex<HashMap<PathBuf, Slot<T>>>);
impl<T> Default for Kept<T> { fn default() -> Self { Kept(Mutex::default()) } }
impl<T> Kept<T> {
    /// Another thread that wants the same file waits for the first. Errors are not kept.
    fn get(&self, path: &Path, open: impl FnOnce(&Path) -> Res<T>) -> Res<Arc<T>> {
        let slot = self.0.lock().unwrap_or_else(PoisonError::into_inner).entry(path.into()).or_default().clone();
        let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(kept) = &*slot { return Ok(kept.clone()) }
        Ok(slot.insert(Arc::new(open(path)?)).clone())
    }
}

fn gear(path: &Path) -> Res<Gear> {
    let text = std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
    serde_json::from_slice(&text).map_err(|e| format!("{} has another form than this version knows: {e}", path.display()))
}

#[cfg(test)]
/// The equipment that can be tried, in the order of the game's own list.
pub fn items(game: &Path) -> Res<Vec<Item>> {
    let gear = gear(&game.join(LIST))?;
    let maker = |id| gear.makers.iter().find(|m| m.id == id).map_or(String::new(), |m| m.name.clone());
    Ok(gear.eqlist.iter().filter(|p| p.enb != 0 && p.tier >= 0 && slots::KINDS.contains(&p.kind))
        .map(|p| Item { id: p.id, kind: p.kind, maker: maker(p.brand), name: p.name.trim().into() }).collect())
}

/// The picture of an item as 512x512 RGBA, row by row. None: this copy of the game has no model or texture for it.
pub fn pixels(game: &Path, id: u32, cache: &Banks) -> Res<Option<Vec<[u8; 4]>>> {
    let gear = cache.gear.get(&game.join(LIST), gear)?;
    let piece = gear.eqlist.iter().find(|p| p.id == id).ok_or_else(|| format!("There is no equipment {id}."))?;
    let maker = gear.makers.iter().find(|m| m.id == piece.brand);
    slots::picture(&slots::Game { path: game, cache }, piece, maker.map_or("", |m| &m.name), maker.map_or("", |m| &m.abbrv))
}

/// The picture of an item as the game's PS5 picture bank stores it: BC7, 262144 bytes. None: take a plain icon.
pub fn render(game: &Path, id: u32, cache: &Banks) -> Res<Option<Vec<u8>>> { Ok(pixels(game, id, cache)?.map(|px| encode(&px))) }

/// The place of a block (4x4 pixels) in the bank's order: tiles of 4x4 blocks, row by row.
fn place(x: usize, y: usize) -> usize { y & 3 | (x & 3) << 2 | (x >> 2) << 4 | (y >> 2) << 9 }

/// `px`: 512x512, row by row.
fn encode(px: &[[u8; 4]]) -> Vec<u8> {
    let empty = encode::block(&[[0; 4]; 16]);
    let mut out = vec![0; PICTURE];
    for y in 0..128 {
        for x in 0..128 {
            let block: bcn::Block = std::array::from_fn(|k| px[(4 * y + k / 4) * draw::SIZE + 4 * x + k % 4]);
            let at = place(x, y) * 16;
            out[at..at + 16].copy_from_slice(&if block.iter().all(|p| p[3] == 0) { empty } else { encode::block(&block) });
        }
    }
    out
}

/// A finished picture back to 512x512 RGBA, for tests; None when it has another length.
#[cfg(test)]
pub fn decode(picture: &[u8]) -> Option<Vec<[u8; 4]>> {
    if picture.len() != PICTURE { return None }
    let mut px = vec![[0; 4]; draw::SIZE * draw::SIZE];
    for y in 0..128 {
        for x in 0..128 {
            let at = place(x, y) * 16;
            for (k, p) in bcn::Format::Bc7.decode(&picture[at..at + 16]).into_iter().enumerate() { px[(4 * y + k / 4) * draw::SIZE + 4 * x + k % 4] = p; }
        }
    }
    Some(px)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Numbers for the tests, the same in every run.
    struct Dice(u64);
    impl Dice { fn roll(&mut self, n: usize) -> usize { self.0 ^= self.0 << 13; self.0 ^= self.0 >> 7; self.0 ^= self.0 << 17; (self.0 % n as u64) as usize } }

    #[test]
    fn picture_and_back() {
        let mut dice = Dice(7);
        let mut px = vec![[0u8; 4]; draw::SIZE * draw::SIZE];
        for (i, p) in px.iter_mut().enumerate() {
            let (x, y) = (i % 512, i / 512);
            if (x as i32 - 256).pow(2) + (y as i32 - 256).pow(2) < 40_000 { *p = [(x / 3) as u8, (y / 3) as u8, (dice.roll(8) + 100) as u8, 255]; }
        }
        let back = decode(&encode(&px)).unwrap();
        for (a, b) in px.iter().zip(&back) {
            assert!(a[3].abs_diff(b[3]) < 40);
            if a[3] == 255 && b[3] == 255 { assert!((0..3).all(|c| a[c].abs_diff(b[c]) < 40), "{a:?} {b:?}"); }
        }
        // the bytes are the same on every PC
        let sum = md5::Digest::finalize(<md5::Md5 as md5::Digest>::new_with_prefix(encode(&px))).iter().map(|b| format!("{b:02x}")).collect::<String>();
        assert_eq!(sum, "0ad9979b3fca4023b6309913399ecda3");
    }

    /// Damaged models and banks must give an answer, not a crash. Needs the folder of the game in GEAR_GAME; else it does nothing.
    #[test]
    fn damaged_files() {
        let Some(game) = std::env::var_os("GEAR_GAME").map(PathBuf::from) else { return };
        let (mut dice, folder) = (Dice(99), std::env::temp_dir().join(format!("gear-pictures-{}", std::process::id())));
        std::fs::create_dir_all(&folder).unwrap();
        let (about, data, bank) = (folder.join("a"), folder.join("b"), folder.join("c"));
        let mut good = 0;
        for name in ["PS4/OBJECTS/G4GAMEBAT#.PS4", "PS4/CHARACTERS/MASTERFILES/CATCHERMASK_FORCE3#.PS4", "PS4/CHARACTERS/ACCESSORIES/WRISTGUARDS/WRISTGUARD_NIKE#.PS4", "PS5/CHARACTERS/ACCESSORIES/SHOES/SHOES_ADIDAS_WARPSPEED#.MOD"] {
            let (one, two) = (std::fs::read(game.join(name.replace('#', ""))).unwrap(), std::fs::read(game.join(name.replace('#', ".0"))).unwrap());
            for _ in 0..60 {
                let (mut a, mut b) = (one.clone(), two.clone());
                for _ in 0..=dice.roll(12) {
                    let bytes = if dice.roll(3) > 0 { &mut a } else { &mut b };
                    // the heads are where it hurts
                    let near = if dice.roll(2) == 0 { bytes.len().min(4096) } else { bytes.len() };
                    let at = dice.roll(near);
                    bytes[at] = [0, 1, 127, 255, dice.roll(256) as u8][dice.roll(5)];
                    if dice.roll(20) == 0 { let n = dice.roll(bytes.len()); bytes.truncate(n.max(1)); }
                }
                std::fs::write(&about, &a).unwrap();
                std::fs::write(&data, &b).unwrap();
                if let Ok(m) = model::Model::open(&about, &data) {
                    let layer = draw::Layer::from(bank::Texture { width: 5, height: 3, px: vec![[0.7; 4]; 15], mask: false });
                    let meshes: Vec<_> = m.parts.iter().map(|p| draw::Mesh { pos: &m.pos, normal: &m.normal, tris: &p.tris, color: &layer, uv: m.nth_uv(p, 0), over: vec![(&layer, m.nth_uv(p, 1))], gloss: 0.2, cut: 0.5 }).collect();
                    if let Ok(Some(px)) = draw::draw(&meshes, &draw::turn(20, 10, 0), 0.05) { good += 1; assert_eq!(px.len(), 512 * 512); }
                }
            }
        }
        assert!(good > 50);
        let whole = std::fs::read(game.join("PS5/CHARACTERS/MASTERFILES/HEADGEARCOLLIDE_000.TEX")).unwrap();
        for _ in 0..1500 {
            let mut b = whole.clone();
            for _ in 0..=dice.roll(5) { let at = dice.roll(b.len().min(400)); b[at] = [0, 1, 127, 255, 22, 13, dice.roll(256) as u8][dice.roll(7)]; }
            if dice.roll(10) == 0 { let n = dice.roll(b.len()); b.truncate(n); }
            std::fs::write(&bank, &b).unwrap();
            if let Ok(bank) = bank::Bank::open(&bank) {
                let names: Vec<String> = bank.names().map(String::from).collect();
                for name in names { let _ = bank.texture(&name); }
            }
        }
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
