//! All equipment for Road to the Show: makes the three game files from the player's own originals. It knows nothing of the manager.
//!
//! Offline the game lists no equipment, because items come from its online packages. The items themselves are all there (models,
//! textures, names): this lists them as items to own, gives them their rarity and a picture, and says how many of each are owned.
//! What is our own lies in equipment.dat: the rarities by item number, and drawn icons for the slots. No game data is in it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Write};
use std::path::Path;

use md5::{Digest, Md5};
use serde::Deserialize;

use crate::render;

type Res<T> = Result<T, String>;

pub const INVENTORY: &str = "FRONTEND/RTTS/INVENTORYDATA.XML";
pub const OWNED: &str = "FRONTEND/RTTS/INVQUANTITYDATA.XML";
/// Only read: the names and numbers of the gear. The Switch version needs a change in it, the PS5 version does not (seen in the game).
pub const GEAR: &str = "FRONTEND/EQUIPMENT/MLBEQUIPMENT.JSON";
pub const PICTURES: &str = "PS5/LIVECONTENT/LIVE.TEX";
/// Size and md5 of the originals in version 01.018. Anything else is not touched.
pub const ORIGINALS: [(&str, u64, &str); 4] = [
    (INVENTORY, 45_568, "5a03d941a39ae8c5bab510b00b7ec723"),
    (OWNED, 1_976, "958299b2363563db3289c29cfd3d571f"),
    (GEAR, 317_095, "1988d5b11e6db4ac1f13076332c6b5b0"),
    (PICTURES, 1_328_085_392, "e426c1b726063e1d61929d15d4c89520"),
];
/// Free room the finished files need.
pub const ROOM: u64 = 1_500_000_000;
/// What `told` hears in all: the game's pictures once, and so much for each picture of a piece of gear, which takes as long.
pub const READS: u64 = 1_328_085_392 + PIECES * A_PICTURE + THE_END;
/// What the game's list has for the slots of a career.
const PIECES: u64 = 449;
/// Kept back until Windows has really written the file, so that the bar never stands full too early.
const THE_END: u64 = 200_000_000;
const A_PICTURE: u64 = 12_000_000;
/// Pictures made at the same time. The result is the same with any number.
const HANDS: usize = 4;

const OWN: &[u8] = include_bytes!("equipment.dat");
/// Our item numbers begin here; the game's own items are far below.
const FIRST: u32 = 800_000;
const RITUALS: u32 = FIRST + 900_100;
const SOCKS: u32 = FIRST + 900_014;
/// Pictures of rituals in version 01.018.
const RITUAL_COUNT: usize = 42;
const ENTRY: usize = 320;
const ICON: usize = 1 << 18;
/// The game's kind of gear -> the slot of a career player.
const SLOTS: [(u32, u32); 14] = [(0, 0), (1, 1), (3, 2), (2, 3), (10, 4), (11, 5), (15, 6), (9, 7), (12, 8), (14, 9), (13, 10), (8, 11), (7, 12), (17, 15)];
const NAMES: [&str; 16] = ["Bat", "Batting Gloves", "Fielding Glove", "Cleats", "Catcher Mask", "Chest Protector", "Leg Guards", "Elbow Guard",
    "Shin Guard", "Wrist Guard", "Compression Sleeve", "Bat Grip", "Eyewear", "Ritual", "Socks", "Sliding Mitt"];
const PLAIN: u8 = 2;

fn portrait(id: u32) -> String { format!("FBXMOD_EQ_{id}") }

/// The pictures of the gear, drawn from the game's own models and textures: number of the piece -> picture. What can't be drawn is
/// not in it and keeps the plain icon of its slot.
fn portraits(game: &Path, pieces: &[u32], told: &mut dyn FnMut(u64)) -> BTreeMap<u32, Vec<u8>> {
    let banks = render::Banks::default();
    let next = std::sync::atomic::AtomicUsize::new(0);
    let (done, got) = std::sync::mpsc::channel();
    let mut out = BTreeMap::new();
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(1, usize::from).min(HANDS) {
            let (done, next, banks) = (done.clone(), &next, &banks);
            scope.spawn(move || while let Some(id) = pieces.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                let picture = render::render(game, *id, banks).ok().flatten().filter(|p| p.len() == ICON);
                if done.send((*id, picture)).is_err() { break }
            });
        }
        drop(done);
        for (id, picture) in got { told(A_PICTURE); if let Some(picture) = picture { out.insert(id, picture); } }
    });
    out
}

#[derive(Deserialize)]
struct Head { items: Vec<(u32, u8)>, named: Vec<(String, u8, String)>, icons: Vec<(u32, u8)> }
#[derive(Deserialize)]
struct Gear { makers: Vec<Maker>, eqlist: Vec<Piece> }
#[derive(Deserialize)]
struct Maker { id: i64, name: String }
#[derive(Deserialize)]
struct Piece { id: u32, enb: u8, #[serde(rename = "type")] kind: u32, name: String, brand: i64, tier: i64, style: i64 }

struct Item { id: u32, slot: u32, brand: i64, style: i64, sock: i64, name: String, rarity: u8, picture: String }

/// A finished file: its path in the game folder, its size and its md5.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Made { pub path: &'static str, pub size: u64, pub md5: String }

fn hex(sum: Md5) -> String { sum.finalize().iter().map(|b| format!("{b:02x}")).collect() }
fn fnv(text: &str) -> String { format!("{:016x}", text.bytes().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(b)).wrapping_mul(0x100_0000_01b3))) }
fn said<T>(result: std::io::Result<T>, what: &str, path: &Path) -> Res<T> { result.map_err(|e| format!("Could not {what} {}: {e}", path.display())) }
fn quoted(text: &str) -> String { format!("\"{}\"", text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")) }
fn word(bytes: &[u8], at: usize) -> u32 { u32::from_le_bytes([bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]) }
fn put(bytes: &mut [u8], at: usize, value: u32) { bytes[at..at + 4].copy_from_slice(&value.to_le_bytes()); }

/// Another update of the game, or a file that something else changed.
fn foreign(rel: &str) -> String {
    format!("{rel} is not the file of game version 01.018. Turn off other mods that change it, or check your copy of the game. Nothing was changed.")
}

fn original(game: &Path, n: usize) -> Res<Vec<u8>> {
    let (rel, size, md5) = ORIGINALS[n];
    let path = game.join(rel);
    let bytes = said(fs::read(&path), "read", &path)?;
    if bytes.len() as u64 != size || hex(Md5::new_with_prefix(&bytes)) != md5 { return Err(foreign(rel)) }
    Ok(bytes)
}

/// The brands of the inventory list, by their names in small letters.
fn brands(list: &str) -> BTreeMap<String, i64> {
    list.split("<brand id=\"").skip(1).filter_map(|part| {
        let (id, rest) = part.split_once("\" name=\"")?;
        Some((rest.split('"').next()?.replace("^r^", "").trim().to_lowercase(), id.parse().ok()?))
    }).collect()
}

/// "RITUAL_BASEBALL_WAVE" -> "Baseball Wave"
fn title(stem: &str) -> String {
    stem.split('_').skip(1).map(|w| w.chars().enumerate().map(|(n, c)| if n == 0 { c.to_ascii_uppercase() } else { c.to_ascii_lowercase() }).collect::<String>())
        .collect::<Vec<_>>().join(" ")
}

/// Names that no rule makes readable: by item number, what stands behind the maker.
const SPECIAL: [(u32, &str); 18] = [
    (10, "Big Stick Elite 110"), (19, "Speedrevo Ace"), (79, "Pro Collection Hybrid"), (131, "Fresh Foam X3000 v7"), (176, "Batting Glove 2.0"), (195, "Lindor 2 Summer Storm"),
    (340, "Adizero 6.0 El Sazon"), (400, "Vintage Puerto Rico"), (466, "Pro-SRZ Double Extended"), (478, "Knit"), (493, "K. Griffey Jr. C271"), (558, "Pro-SRZ 2-Piece"),
    (606, "Miami Ice Cream"), (708, "B. O'Neil W70"), (723, "Miami Ice Cream"), (734, "2000s"), (751, "C. Papa Bell C28"), (717, "Runner Wrist Guard"),
];

/// The name of a piece of gear for the player: "Jordan" and "Jordan Fly" -> "Jordan Fly", "TheShow" and ": HWagner W107" -> "The Show H. Wagner W107".
fn called(id: u32, maker: &str, name: &str) -> String {
    let maker = match maker { "TheShow" => "The Show", "Vintage/NLB" => "Vintage", "Cooperstown BatCo" => "Cooperstown Bat Co", m if m.starts_with('z') => "", m => m };
    let name = SPECIAL.iter().find(|(n, _)| *n == id).map_or(name, |(_, special)| special);
    let mut name = name.replace('_', " ").replace("AllStar", "All-Star").trim_start_matches([':', ' ']).split_whitespace().collect::<Vec<_>>().join(" ");
    if maker == "The Show" {
        // the letters before the family name are initials
        let capitals = name.chars().take_while(char::is_ascii_uppercase).count();
        if capitals > 1 { name = name[..capitals - 1].chars().map(|c| format!("{c}. ")).collect::<String>() + &name[capitals - 1..]; }
    }
    if maker == "Under Armour" { name = name.trim_start_matches("UA ").to_string(); }
    // "Style1", "Gen2", "Vintage1"
    for word in ["Style", "Gen", "Vintage"] {
        if let Some(number) = name.strip_prefix(word).filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())) { name = format!("{word} {number}"); }
    }
    if let Some(first) = name.get(..1) { name = first.to_ascii_uppercase() + &name[1..]; }
    if maker.is_empty() || name == maker || name.starts_with(&format!("{maker} ")) { name } else { format!("{maker} {name}") }
}

fn items(gear: &Gear, list: &str, head: &Head, pictures: &BTreeSet<String>, drawn: &BTreeMap<u32, Vec<u8>>) -> Vec<Item> {
    let (makers, brands) = (gear.makers.iter().map(|m| (m.id, m.name.as_str())).collect::<BTreeMap<_, _>>(), brands(list));
    let rarity: BTreeMap<u32, u8> = head.items.iter().copied().collect();
    let named: BTreeMap<&str, (u8, &str)> = head.named.iter().map(|(k, r, name)| (k.as_str(), (*r, name.as_str()))).collect();
    let known = |key: &str| named.get(fnv(key).as_str()).copied().unwrap_or((PLAIN, ""));
    let mut out = Vec::new();
    for piece in &gear.eqlist {
        let Some(&(_, slot)) = SLOTS.iter().find(|(kind, _)| *kind == piece.kind) else { continue };
        // "OFF" stands in the game's list as a sliding mitt and is none
        if piece.enb == 0 || piece.tier < 0 || piece.name.trim() == "OFF" { continue }
        let maker = makers.get(&piece.brand).copied().unwrap_or("");
        let rarity = rarity.get(&piece.id).copied().unwrap_or(PLAIN);
        let rarity = if head.icons.contains(&(slot, rarity)) { rarity } else { PLAIN };
        out.push(Item {
            id: FIRST + piece.id, slot, brand: brands.get(&maker.to_lowercase()).copied().unwrap_or(-1), style: piece.style, sock: -1,
            name: called(piece.id, maker, &piece.name), rarity, picture: if drawn.contains_key(&piece.id) { portrait(piece.id) } else { icon(slot, rarity) },
        });
    }
    for (n, stem) in (0u32..).zip(pictures.iter().filter(|p| p.starts_with("RITUAL_"))) {
        out.push(Item { id: RITUALS + n, slot: 13, brand: 0, style: -1, sock: -1, name: if known(stem).1.is_empty() { title(stem) } else { known(stem).1.into() }, rarity: known(stem).0, picture: stem.clone() });
    }
    let socks = "SOCK_STANCE_THESHOW26";
    out.push(Item { id: SOCKS, slot: 14, brand: -1, style: -1, sock: 0, name: "Game Socks".into(), rarity: known("SOCKS").0,
        picture: if pictures.contains(socks) { socks.into() } else { String::new() } });
    out
}

fn icon(slot: u32, rarity: u8) -> String { format!("FBXMOD_SLOT{slot:02}_{rarity}") }

fn before_end(text: &str, lines: &str) -> Res<String> {
    let at = text.rfind("\t</items>").ok_or("The game's item list has another form than this version knows.")?;
    Ok(format!("{}{lines}{}", &text[..at], &text[at..]))
}

/// Writes and sums at the same time.
struct Out { file: BufWriter<File>, md5: Md5, size: u64 }
impl Out {
    fn add(&mut self, bytes: &[u8], path: &Path) -> Res<()> { self.md5.update(bytes); self.size += bytes.len() as u64; said(self.file.write_all(bytes), "write", path) }
}

/// The game's pictures with ours behind them: head, table, our entries, layouts, the old data, ours, 32 empty bytes for each entry.
fn pictures(from: &Path, to: &Path, icons: &[(String, &[u8])], told: &mut dyn FnMut(u64)) -> Res<Made> {
    const ODD: &str = "The game's file of pictures has another form than this version knows.";
    let mut file = said(File::open(from), "read", from)?;
    let mut sum = Md5::new();
    let mut head = [0u8; 48];
    said(file.read_exact(&mut head), "read", from)?;
    sum.update(head);
    let (stored, raw, count, gap) = (word(&head, 12) as usize, word(&head, 16), word(&head, 20) as usize, word(&head, 24) as usize);
    let start = 48 + count * ENTRY + gap;
    if head[..8] != *b"TX12PS5\0" || (start + stored + 32 * count) as u64 != ORIGINALS[3].1 { return Err(ODD.into()) }
    let mut table = vec![0u8; count * ENTRY + gap];
    said(file.read_exact(&mut table), "read", from)?;
    sum.update(&table);
    let shift = icons.len() * ENTRY;
    let small = |n: usize| u32::try_from(n).map_err(|_| ODD.to_string());
    let model = table[..count * ENTRY].chunks_exact(ENTRY).find(|e| e[..64].split(|b| *b == 0).next().is_some_and(|n| n.eq_ignore_ascii_case(b"ritual_gum"))).ok_or(ODD)?.to_vec();
    if word(&model, 0x50) as usize != ICON || model[0x54..0x58] != [0, 2, 0, 2] { return Err(ODD.into()) }
    for entry in table[..count * ENTRY].chunks_exact_mut(ENTRY) { let at = word(entry, 0x124); put(entry, 0x124, at + small(shift)?); }
    let more = icons.len() * ICON;
    put(&mut head, 12, small(stored + more)?); put(&mut head, 16, raw.checked_add(small(more)?).ok_or(ODD)?); put(&mut head, 20, small(count + icons.len())?);
    let mut out = Out { file: BufWriter::with_capacity(1 << 20, said(File::create(to), "write", to)?), md5: Md5::new(), size: 0 };
    out.add(&head, to)?;
    out.add(&table[..count * ENTRY], to)?;
    for (n, (name, bytes)) in icons.iter().enumerate() {
        let mut entry = model.clone();
        entry[..64].fill(0);
        entry[..name.len()].copy_from_slice(name.as_bytes());
        entry[0x40..0x48].copy_from_slice(&Md5::digest(bytes)[..8]);
        put(&mut entry, 0xc0, small(ICON)?); put(&mut entry, 0xc4, small(ICON)?);
        entry[0xd0..0xd4].copy_from_slice(&[0, 0, 1, 0]); // stored as it is, as some of the game's own
        put(&mut entry, 0x124, small(start + shift + stored + n * ICON)?);
        out.add(&entry, to)?;
    }
    out.add(&table[count * ENTRY..], to)?;
    let (mut left, mut buffer) = (stored, vec![0u8; 1 << 22]);
    while left > 0 {
        let n = left.min(buffer.len());
        said(file.read_exact(&mut buffer[..n]), "read", from)?;
        sum.update(&buffer[..n]);
        out.add(&buffer[..n], to)?;
        left -= n;
        if left % (64 << 20) < n { said(out.file.flush(), "write", to)?; said(out.file.get_ref().sync_data(), "write", to)?; }
        told(n as u64);
    }
    let mut rest = Vec::new();
    said(file.read_to_end(&mut rest), "read", from)?;
    sum.update(&rest);
    if hex(sum) != ORIGINALS[3].2 { return Err(foreign(PICTURES)) }
    for (_, bytes) in icons { out.add(bytes, to)?; }
    out.add(&vec![0u8; 32 * (count + icons.len())], to)?;
    let Out { file, md5, size } = out;
    let file = said(file.into_inner().map_err(std::io::IntoInnerError::into_error), "write", to)?;
    said(file.sync_all(), "write", to)?;
    told(THE_END);
    Ok(Made { path: PICTURES, size, md5: hex(md5) })
}

fn small(rel: &'static str, folder: &Path, bytes: &[u8]) -> Res<Made> {
    let path = folder.join(rel);
    said(fs::write(&path, bytes), "write", &path)?;
    Ok(Made { path: rel, size: bytes.len() as u64, md5: hex(Md5::new_with_prefix(bytes)) })
}

/// Makes the three files in `folder` (their folders are made there). `all`: every item is owned from the start; else none, for packs.
/// `told` hears how many more bytes are done, of about 1.33 GB. On an error none of the three is left in `folder`; the game is only read.
pub fn build(game: &Path, folder: &Path, all: bool, told: &mut dyn FnMut(u64)) -> Res<Vec<Made>> {
    let made = make(game, folder, all, told);
    if made.is_err() { for rel in [INVENTORY, OWNED, PICTURES] { let _ = fs::remove_file(folder.join(rel)); } }
    made
}

fn make(game: &Path, folder: &Path, all: bool, told: &mut dyn FnMut(u64)) -> Res<Vec<Made>> {
    let own = miniz_oxide::inflate::decompress_to_vec_zlib(OWN).map_err(|_| "The manager's own list of equipment is damaged.")?;
    let length = word(&own, 0) as usize;
    let head: Head = serde_json::from_slice(&own[4..4 + length]).map_err(|e| e.to_string())?;
    let bank = game.join(PICTURES);
    if said(fs::metadata(&bank), "read", &bank)?.len() != ORIGINALS[3].1 { return Err(foreign(PICTURES)) }
    let (list, owned, json) = (original(game, 0)?, original(game, 1)?, original(game, 2)?);
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).map_err(|e| e.to_string());
    let (list, owned) = (text(list)?, text(owned)?);
    let gear: Gear = serde_json::from_slice(&json).map_err(|e| e.to_string())?;
    let live = game.join("CROSS").join("LIVE");
    // every copy of version 01.018 has them: they stand in the game's own list of files
    let stems: BTreeSet<String> = fs::read_dir(&live).into_iter().flatten()
        .filter_map(|e| e.ok()?.file_name().to_str()?.to_uppercase().strip_suffix(".WEBP").map(String::from)).collect();
    if stems.iter().filter(|s| s.starts_with("RITUAL_")).count() != RITUAL_COUNT {
        return Err(format!("Your copy of the game is not complete: files are missing in {}. Nothing was changed.", live.display()));
    }
    let pieces: Vec<u32> = gear.eqlist.iter().filter(|p| p.enb != 0 && p.tier >= 0 && p.name.trim() != "OFF" && SLOTS.iter().any(|(kind, _)| *kind == p.kind)).map(|p| p.id).collect();
    let drawn = portraits(game, &pieces, told);
    let items = items(&gear, &list, &head, &stems, &drawn);
    for rel in [INVENTORY, PICTURES] { if let Some(up) = folder.join(rel).parent() { said(fs::create_dir_all(up), "make", up)?; } }
    let rows: String = items.iter().map(|i| format!(
        "\t\t<item brand_id=\"{}\" description={} id=\"{}\" is_new=\"0\" is_official=\"1\" name={} rarity_id=\"{}\" servoy_equipment_id=\"{}\" slot_type_id=\"{}\" sock_type_id=\"{}\" style_name=\"\" texture_name={} type_id=\"2\"/>\r\n",
        i.brand, quoted(NAMES[i.slot as usize]), i.id, quoted(&i.name), i.rarity, i.style, i.slot, i.sock, quoted(&i.picture))).collect();
    let mine: String = items.iter().filter(|_| all).map(|i| format!("\t\t<item id=\"{}\" quantity=\"1\"/>\r\n", i.id)).collect();
    let mut icons: Vec<_> = head.icons.iter().zip(own[4 + length..].chunks_exact(ICON)).map(|((slot, rarity), bytes)| (icon(*slot, *rarity), bytes)).collect();
    if icons.len() != head.icons.len() { return Err("The manager's own icons are damaged.".into()) }
    icons.extend(drawn.iter().map(|(id, bytes)| (portrait(*id), bytes.as_slice())));
    Ok(vec![
        small(INVENTORY, folder, before_end(&list, &rows)?.as_bytes())?, small(OWNED, folder, before_end(&owned, &mine)?.as_bytes())?,
        pictures(&bank, &folder.join(PICTURES), &icons, told)?,
    ])
}
