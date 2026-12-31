//! What each kind of gear is made of: its model and part, its textures, the colours for what the game tints while it runs, and the view.
//!
//! The names stand in the game's own lists (MLBEQUIPMENT.JSON, ACC*.CSV) and in the models; here are the rules that lead to them.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use super::bank::{Bank, Texture};
use super::draw::{draw, times, turn, Layer, Mesh, Turn};
use super::model::{Model, Part, Uv};
use super::{Banks, Piece, Res};

/// Kinds in the game's list: 0 bat, 1 batting gloves, 2 cleats, 3 fielding glove, 7 eyewear, 8 bat grip, 9 elbow guard, 10 catcher mask,
/// 11 chest protector, 12 batter's shin guard, 13 compression sleeve, 14 wrist guard, 15 catcher's leg guards, 17 sliding mitt.
#[cfg(test)]
pub const KINDS: [u32; 14] = [0, 1, 2, 3, 7, 8, 9, 10, 11, 12, 13, 14, 15, 17];

const MASTER: &str = "CHARACTERS/MASTERFILES";
const BODIES: &str = "CHARACTERS/MASTERFILES/BODIES/STANDARDMALE";
const WORN: &str = "CHARACTERS/ACCESSORIES";
const PLAYER: &str = "CHARACTERS/MASTERFILES/PLAYERACC";
const SHOES: &str = "CHARACTERS/MASTERFILES/SHOES_ALLBRANDSTEXTURES";
const MITTS: &str = "CHARACTERS/MASTERFILES/SLIDINGMITT_TEXTURES";
const BATS: &str = "OBJECTS/G4BATTEXTURES";
const BAT_SKINS: &str = "OBJECTS/BATSKINS";
const BAT_GLOVES: &str = "CHARACTERS/MASTERFILES/G4BATGLOVESTEXTURES";
const GLOVES: [&str; 3] = ["CHARACTERS/MASTERFILES/GLOVEWEBSTEXTURES", "CHARACTERS/MASTERFILES/G4GLOVESALLTIERTEXTURES", "CHARACTERS/MASTERFILES/GLOVEBRANDLOGOSTEXTURES"];

type Picture = Res<Option<Vec<[u8; 4]>>>;
type Rgb = [f32; 3];

/// Goes on with the value, or ends with "no picture".
macro_rules! some { ($e:expr) => { match $e { Some(v) => v, None => return Ok(None) } } }

pub struct Game<'a> { pub path: &'a Path, pub cache: &'a Banks }

impl Game<'_> {
    fn bank(&self, name: &str) -> Res<Arc<Bank>> { self.cache.banks.get(&self.path.join(format!("PS5/{name}.TEX")), Bank::open) }

    /// A colour texture by its name, with or without "-color".
    fn texture(&self, bank: &str, name: &str) -> Res<Option<Texture>> {
        let name = name.to_lowercase();
        self.bank(bank)?.texture(&format!("{}-color", name.strip_suffix("-color").unwrap_or(&name)))
    }

    fn layer(&self, bank: &str, name: Option<&str>) -> Res<Option<Layer>> { Ok(match name { Some(n) => self.texture(bank, n)?.map(Layer::from), None => None }) }

    /// The files of a model: the PS5's own, else the PS4's.
    fn files(&self, name: &str) -> Option<(PathBuf, PathBuf)> {
        if name.contains("..") || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b"/_-.".contains(&b)) { return None }
        let name = name.to_uppercase();
        ["PS5/#.MOD", "PS4/#.PS4"].iter().find_map(|form| {
            let (path, end) = form.split_once('#')?;
            let files = (self.path.join(format!("{path}{name}{end}")), self.path.join(format!("{path}{name}.0{end}")));
            (files.0.is_file() && files.1.is_file()).then_some(files)
        })
    }

    fn model(&self, name: &str) -> Res<Option<Model>> { self.files(name).map(|(about, data)| Model::open(&about, &data)).transpose() }

    /// A model that many items use.
    fn shared(&self, name: &str) -> Res<Option<Arc<Model>>> {
        self.files(name).map(|(about, data)| self.cache.models.get(&about, |about| Model::open(about, &data))).transpose()
    }

    /// The rows of one of the game's text tables, without the remarks.
    fn table(&self, name: &str) -> Res<Arc<Vec<Vec<String>>>> {
        self.cache.texts.get(&self.path.join(format!("PS4/{MASTER}/ACCESSORIES/{name}.CSV")), |path| {
            let bytes = std::fs::read(path).map_err(|e| format!("Could not read {}: {e}", path.display()))?;
            Ok(String::from_utf8_lossy(&bytes).lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#'))
                .map(|l| l.split(',').map(|c| c.trim().to_string()).collect()).collect())
        })
    }

    /// Short name -> name of the part or texture.
    fn names(&self, table: &str) -> Res<HashMap<String, String>> {
        Ok(self.table(table)?.iter().filter_map(|r| Some((r.first()?.clone(), r.get(1)?.clone()))).collect())
    }
}

/// "a=1, b, c=2" -> a: "1", b: "", c: "2". The keys in small letters.
fn fields(text: &str) -> HashMap<String, &str> {
    text.split(',').map(str::trim).filter(|t| !t.is_empty()).map(|t| { let (k, v) = t.split_once('=').unwrap_or((t, "")); (k.trim().to_lowercase(), v.trim()) }).collect()
}

fn letters(text: &str) -> String { text.chars().filter(char::is_ascii_alphanumeric).collect() }

pub fn picture(game: &Game, piece: &Piece, maker: &str, short: &str) -> Picture {
    match piece.kind {
        0 => bat(game, piece, maker),
        1 => batting_glove(game, piece, maker),
        3 => fielding_glove(game, piece, short),
        7 => eyewear(game, piece),
        8 => grip(game, piece, maker),
        10 => mask(game, piece, maker),
        13 => sleeve(game, piece),
        2 | 9 | 11 | 12 | 14 | 15 | 17 => worn(game, piece),
        _ => Ok(None),
    }
}

// ---- colours. The game tints many textures while it runs; a picture has one fixed set of colours for each kind ------------------------

/// Runs over all texels; the result is opaque.
fn paint(t: &mut Texture, mut f: impl FnMut(Rgb, f32) -> Rgb) { for p in &mut t.px { let [r, g, b] = f([p[0], p[1], p[2]], p[3]); *p = [r, g, b, 1.0]; } }

fn mul(a: Rgb, b: Rgb) -> Rgb { [a[0] * b[0], a[1] * b[1], a[2] * b[2]].map(|v| v.clamp(0.0, 1.0)) }
fn grey(c: Rgb) -> f32 { (c[0] + c[1] + c[2]) / 3.0 }

/// Alpha = number of the tinted part in steps of 8: each gets its colour, by the light of the texel. Other numbers stay as they are.
fn tint_parts(t: &mut Texture, colours: &[(i32, Rgb)], full: f32) {
    paint(t, |c, a| {
        let part = (a * 255.0 / 8.0).round_ties_even() as i32 * 8;
        colours.iter().find(|(n, _)| *n == part).map_or(c, |(_, to)| mul([grey(c) / full; 3], *to))
    });
}

/// Grey texels are the ones the game tints.
fn tint_grey(t: &mut Texture, colour: Rgb, most: f32) {
    paint(t, |c, _| {
        let (mut lo, mut hi) = (c[0], c[0]);
        for v in c { if v < lo { lo = v } if v > hi { hi = v } }
        if hi - lo <= most { [c[0] * colour[0], c[1] * colour[1], c[2] * colour[2]] } else { c }
    });
}

/// Shoes: alpha below 0.6 = number of the tinted part in steps of 17. The largest part white, the others near black.
fn tint_shoe(t: &mut Texture) {
    let (mut sizes, mut all) = ([0usize; 16], 0);
    let part = |a: f32| (a * 255.0 / 17.0).round_ties_even() as usize & 15;
    for p in &t.px { if p[3] < 0.6 { sizes[part(p[3])] += 1; all += 1; } }
    if all * 2 < t.px.len() { return } // mostly finished artwork
    let most = (0..16).rev().max_by_key(|n| sizes[*n]).unwrap_or(0);
    paint(t, |c, a| if a < 0.6 { [((if part(a) == most { 0.93 } else { 0.13 }) * (0.55 + 0.6 * grey(c))).clamp(0.0, 1.0); 3] } else { c });
}

/// Bats that the player may tint have a low alpha everywhere: they get the colour of maple.
fn tint_bat(t: &mut Texture) {
    let tinted = t.px.iter().all(|p| p[3] < 0.5);
    paint(t, |c, _| if tinted { mul(c, [0.87 / 0.84, 0.71 / 0.62, 0.49 / 0.61]) } else { c });
}

/// Grips: alpha from 0.5 on is fixed print, below it the number of the tinted part in steps of 1/20.
fn tint_grip(t: &mut Texture, name: &str) {
    const DARK: [Rgb; 4] = [[0.07, 0.07, 0.08], [0.74, 0.10, 0.12], [0.10, 0.16, 0.38], [0.45, 0.45, 0.47]];
    const LIGHT: [Rgb; 4] = [[0.93, 0.93, 0.92], [0.74, 0.10, 0.12], [0.10, 0.16, 0.38], [0.45, 0.45, 0.47]];
    const CAMO: [Rgb; 4] = [[0.36, 0.38, 0.24], [0.17, 0.20, 0.12], [0.52, 0.44, 0.31], [0.10, 0.10, 0.08]];
    let (mut print, mut n) = (0.0, 0.0);
    for p in t.px.iter().filter(|p| p[3] >= 0.5) { print += f64::from(p[0] + p[1] + p[2]) / 3.0; n += 1.0; }
    let name = name.to_lowercase();
    let colours = if name.contains("camo") { CAMO } else if name.ends_with("_generic") || n > 0.0 && print / n < 0.5 { LIGHT } else { DARK };
    paint(t, |c, a| if a < 0.5 { mul(c, colours[((a * 20.0).round_ties_even() as usize).min(3)]) } else { c });
}

/// Sleeves: green = the cloth, blue = how much of the second colour, red = the line at the cuff; alpha = where the sleeve is.
fn tint_sleeve(t: &mut Texture) {
    const CLOTH: Rgb = [0.40, 0.42, 0.48];
    const SECOND: Rgb = [0.93, 0.93, 0.93];
    const LINE: Rgb = [0.80, 0.81, 0.84];
    for p in &mut t.px {
        let [r, g, b, a] = *p;
        let c: Rgb = std::array::from_fn(|i| ((CLOTH[i] * (0.40 + 0.85 * g) * (1.0 - b) + SECOND[i] * b) * (1.0 - r) + LINE[i] * r).clamp(0.0, 1.0));
        *p = [c[0], c[1], c[2], a];
    }
}

// ---- meshes ---------------------------------------------------------------------------------------------------------------------------

/// `logos`: textures over the colour, each with the name of its UV set.
fn mesh<'a>(m: &'a Model, p: &'a Part, color: &'a Layer, logos: &[(&'a Option<Layer>, &str)], gloss: f64) -> Mesh<'a> {
    let over = logos.iter().filter_map(|(l, uv)| Some((l.as_ref()?, m.uv(p, uv)))).collect();
    Mesh { pos: &m.pos, normal: &m.normal, tris: &p.tris, color, uv: m.uv(p, "UV_color"), over, gloss, cut: 0.0 }
}

fn coarse(p: &Part) -> bool { p.tris.is_empty() || p.name.to_lowercase().contains("lowlod") }

/// The colour textures a model names, without "-color".
fn colours(m: &Model) -> Vec<&str> { m.textures.iter().filter_map(|t| t.len().checked_sub(6).and_then(|n| t.get(n..)?.eq_ignore_ascii_case("-color").then(|| &t[..n]))).collect() }

/// The model's own colour texture and the one of its logos.
fn own_textures(m: &Model) -> (Option<&str>, Option<&str>) {
    let logos = |t: &&&str| t.to_lowercase().ends_with("_logos");
    let other = |t: &&&str| ["gray_", "helmet", "cap"].iter().any(|s| t.to_lowercase().starts_with(s));
    let all = colours(m);
    (all.iter().find(|t| !logos(t) && !other(t)).copied(), all.iter().find(logos).copied())
}

// ---- bats and grips -------------------------------------------------------------------------------------------------------------------

/// The barrel points up to the right.
fn bat_view() -> Turn { turn(90, 12, 42) }

fn bat(game: &Game, piece: &Piece, maker: &str) -> Picture {
    let text = format!("{},{}", piece.modelname, piece.gfxinfo);
    let f = fields(&text);
    let get = |key: &str, or| f.get(key).copied().unwrap_or(or);
    let open_end = get("cup", "").eq_ignore_ascii_case("off");
    // styles from 130 on are skins with their own texture: the bats of the legends
    let skin = if piece.style > 129 { skin(game, piece.style - 130)? } else { None };
    let (part, bank, colour, decal) = if let Some(skin) = skin {
        (String::new(), BAT_SKINS, skin, None)
    } else {
        let brand = match maker { "zGeneric" => "generic".into(), "Lizard Skins" => "lizardskin".into(), "Sam Bat" => "sambats".into(), "Cooperstown BatCo" => "cooperstown".into(), m => m.replace(' ', "") };
        let full = |v: &str| v.replace("$_", "bat_").replace("$(B)", &brand);
        (full(get("dg", "bat")), BATS, full(get("bclr", "bat")), f.get("tx").map(|t| full(t)))
    };
    let part = if !part.is_empty() && !part.eq_ignore_ascii_case("bat") { part } else if open_end { "bat_noCup".into() } else { "bat".into() };
    let m = some!(game.shared("OBJECTS/G4GAMEBAT")?);
    let part = some!(m.part(&part));
    let mut wood = some!(game.texture(bank, &colour)?);
    if wood.mask { return Ok(None) }
    tint_bat(&mut wood);
    let decal_uv = m.uv(part, "UV_logo0");
    let mut front = [1.0, 0.0];
    // no texture of the name: the game draws no decal
    let decal = match decal { Some(name) => game.texture(BATS, &name)?, None => None };
    let decal = decal.map(|mut t| {
        // the decal is only a stencil: dark ink on light wood, light ink on dark
        let light = wood.px.iter().map(|p| f64::from(p[0]) * 0.3 + f64::from(p[1]) * 0.59 + f64::from(p[2]) * 0.11).sum::<f64>() / wood.px.len() as f64;
        let ink = if light > 0.42 { [0.04; 3] } else { [0.93, 0.92, 0.88] };
        for p in &mut t.px { *p = [ink[0], ink[1], ink[2], if t.mask { p[0] } else { p[3] }]; }
        // where it sits on the bat: that side is turned to us
        let mut seen = vec![false; m.pos.len()];
        let mut sum = [0.0; 2];
        for v in part.tris.iter().flatten().map(|v| *v as usize) {
            if std::mem::replace(&mut seen[v], true) { continue }
            let [x, y] = decal_uv.map_or([-1.0; 2], |uv| uv.at(v as u32));
            if !(0.0..=1.0).contains(&x) || !(0.0..=1.0).contains(&y) { continue }
            let (x, y) = ((x * (t.width - 1) as f32) as usize, (y * (t.height - 1) as f32) as usize);
            let ink = f64::from(t.px[y * t.width + x][3]) + 1e-3;
            for (sum, n) in sum.iter_mut().zip(m.normal[v]) { *sum += f64::from(n) * ink; }
        }
        if sum[0] * sum[0] + sum[1] * sum[1] > 1e-12 { front = sum; }
        Layer::from(t)
    });
    // turned around the bat's own axis (z) by the angle between its front and us
    let view = bat_view();
    let us = [view[2][0], view[2][1]];
    let long = ((us[0] * us[0] + us[1] * us[1]) * (front[0] * front[0] + front[1] * front[1])).sqrt();
    let (c, s) = ((us[0] * front[0] + us[1] * front[1]) / long, (us[1] * front[0] - us[0] * front[1]) / long);
    let view = times(&view, &[[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]]);
    let wood = Layer::from(wood);
    draw(&[mesh(&m, part, &wood, &[(&decal, "UV_logo0")], 0.18)], &view, 0.04)
}

fn skin(game: &Game, number: i64) -> Res<Option<String>> {
    let (rows, names) = (game.table("ACCMODELS_BATSKINS")?, game.names("ACCPARTS_BATSKINS")?);
    let row = rows.iter().rfind(|r| r.len() > 5 && r[0] == "T" && r[1] == "SKIN" && r[2].parse() == Ok(number));
    Ok(row.and_then(|r| names.get(&r[5])).map(|n| { let n = n.to_lowercase(); n.strip_suffix("-color").unwrap_or(&n).to_string() }))
}

/// The handle of a bat with the grip around it.
fn grip(game: &Game, piece: &Piece, maker: &str) -> Picture {
    let bank = game.bank(BATS)?;
    let text = format!("{},{}", piece.modelname, piece.gfxinfo);
    let full = letters(maker).to_lowercase();
    let first: String = maker.to_lowercase().chars().skip_while(|c| !c.is_ascii_alphanumeric()).take_while(char::is_ascii_alphanumeric).collect();
    let other = full.strip_suffix('s').map_or_else(|| format!("{full}s"), String::from);
    // the bank's spelling of the maker
    let known = |b: &str| !b.is_empty() && bank.names().any(|n| n.strip_prefix("batgrip_").or_else(|| n.strip_prefix("bat_")).is_some_and(|n| n.split(|c: char| !c.is_ascii_alphanumeric()).next() == Some(b)));
    let brand = [full.as_str(), &other, &first, full.strip_prefix('z').unwrap_or("")].into_iter().find(|b| known(b)).unwrap_or(&full);
    let name = fields(&text).get("tx").copied().unwrap_or("$_$(B)").replace("$_", "batgrip_").replace("$(B)", brand);
    let (mut tape, mut wood) = (some!(game.texture(BATS, &name)?), some!(game.texture(BATS, "bat")?));
    if tape.mask { return Ok(None) }
    tint_grip(&mut tape, &name);
    tint_bat(&mut wood);
    let m = some!(game.shared("OBJECTS/G4GAMEBAT")?);
    let (bat, spiral, uv) = (some!(m.part("bat")), some!(m.part("batGrip_spiral")), some!(m.uv(some!(m.part("bat")), "UV_color")));
    let handle: Vec<[u32; 3]> = bat.tris.iter().filter(|t| t.iter().all(|v| m.pos[*v as usize][2] < -0.1)).copied().collect();
    let (tape, wood) = (Layer::from(tape), Layer::from(wood));
    // the wood shows from edge to edge and does not repeat
    let inside: Vec<[f32; 2]> = uv.v.iter().map(|uv| uv.map(|x| x.clamp(0.0, 1.0))).collect();
    let handle = Mesh { tris: &handle, over: vec![(&wood, Some(Uv { base: uv.base, v: &inside }))], ..mesh(&m, bat, &tape, &[], 0.18) };
    draw(&[handle, mesh(&m, spiral, &tape, &[], 0.18)], &bat_view(), 0.04)
}

// ---- batting gloves -------------------------------------------------------------------------------------------------------------------

fn batting_glove(game: &Game, piece: &Piece, maker: &str) -> Picture {
    // black shell, white fingers, grey trims
    const COLOURS: [(i32, Rgb); 6] = [(224, [0.13, 0.13, 0.15]), (256, [0.13, 0.13, 0.15]), (240, [0.30, 0.30, 0.33]), (208, [0.93, 0.93, 0.93]), (184, [0.55, 0.55, 0.58]), (0, [0.13, 0.13, 0.15])];
    let f = fields(&piece.gfxinfo);
    let base = piece.modelname.trim().replace("$_", "batglove_");
    let mut colour = some!(game.texture(BAT_GLOVES, &base)?);
    tint_parts(&mut colour, &COLOURS, 0.95);
    let colour = Layer::from(colour);
    let logo = if f.contains_key("nologo") { None } else { game.layer(BAT_GLOVES, Some(&format!("{base}_logos")))? };
    let hand = some!(game.shared(&format!("{BODIES}/G4BATGLOVE_L_MLB15"))?);
    let straps = some!(game.shared(&format!("{WORN}/BATTINGGLOVES/BAT_GLOVE_STRAPS"))?);
    let place = f.get("uv").map(|n| format!("UV_logo{n}")).unwrap_or_default();
    let shell = some!(hand.parts.first());
    let mut meshes = vec![mesh(&hand, shell, &colour, &[(&logo, &place)], 0.18)];
    if let Some(strap) = f.get("dg").and_then(|dg| strap(&straps, dg, &letters(maker))) {
        meshes.push(mesh(&straps, strap, &colour, &[(&logo, "UV_decal")], 0.18));
    }
    draw(&meshes, &turn(260, 35, 200), 0.06)
}

/// The strap of the item: by its name, else a numbered form of it, else any strap of the maker.
fn strap<'a>(m: &'a Model, dg: &str, maker: &str) -> Option<&'a Part> {
    let name = dg.replace("$_", "batGloveStrap_").replace("$(B)", maker).to_lowercase();
    let mut names = vec![format!("{name}_l")];
    if let Some(rest) = name.strip_prefix("batglovestrap_cooperstownbatco") { names.push(format!("batglovestrap_cooperstown{rest}_l")); }
    let full = |p: &&Part| !p.tris.is_empty();
    names.iter().find_map(|n| m.part(n))
        .or_else(|| names.iter().find_map(|n| m.parts.iter().filter(full).rfind(|p| p.name.to_lowercase().starts_with(&format!("{n}_")))))
        .or_else(|| m.parts.iter().filter(full).find(|p| { let p = p.name.to_lowercase(); p.starts_with(&format!("batglovestrap_{}", maker.to_lowercase())) && p.ends_with("_l") }))
}

// ---- fielding gloves ------------------------------------------------------------------------------------------------------------------

/// The game's tables give for maker, tier and kind of glove (IF, C): the parts, the textures, and the web.
fn fielding_glove(game: &Game, piece: &Piece, short: &str) -> Picture {
    // tan leather, darker laces and binding
    const COLOURS: [(i32, Rgb); 8] = [(0, [0.74, 0.48, 0.27]), (16, [0.74, 0.48, 0.27]), (32, [0.56, 0.35, 0.19]), (48, [0.70, 0.45, 0.25]),
        (64, [0.34, 0.21, 0.12]), (88, [0.80, 0.55, 0.32]), (104, [0.62, 0.40, 0.22]), (120, [0.70, 0.45, 0.25])];
    const WEBS: [&str; 7] = ["DG_PROI", "DG_PROH", "DG_1PC", "DG_2PC", "DG_TRAP", "DG_POST", "DG_BSKT"];
    let (names, models, webs) = (game.names("ACCPARTS_FIELDGLOVES")?, game.table("ACCMODELS_FIELDGLOVES")?, game.table("ACCMODELS_FGLOVEWEBS")?);
    let kind = if fields(&piece.gfxinfo).get("split") == Some(&"C") { "C" } else { "IF" };
    let find = |table: &'_ [Vec<String>], mark: &str, maker: &str, tier: i64, kind: &str| {
        table.iter().position(|r| r.len() >= 15 && r[0] == mark && r[1] == maker && r[2].parse() == Ok(tier) && r[3] == kind)
    };
    let maker = if models.iter().any(|r| r.len() >= 15 && r[0] == "T" && r[1] == short) { short } else { "GEN" };
    // no row for the tier: the nearest one of the maker, else the plain glove
    let nearest = || models.iter().enumerate().filter(|(_, r)| r.len() >= 15 && r[0] == "T" && r[1] == maker && r[3] == kind)
        .filter_map(|(n, r)| { let tier: i64 = r[2].parse().ok()?; Some((tier.abs_diff(piece.tier), tier, n)) }).min().map(|(_, _, n)| n);
    let row = &models[some!(find(&models, "T", maker, piece.tier, kind).or_else(|| find(&models, "T", maker, piece.tier, "IF")).or_else(nearest).or_else(|| find(&models, "T", "GEN", 0, kind)))];
    let web = &webs[some!(find(&webs, "1", maker, piece.tier, kind).or_else(|| find(&webs, "1", "GEN", 0, "IF")))];
    let (web_part, web_texture) = match WEBS.iter().position(|w| *w == web[6]) { Some(n) => (web[7].as_str(), &web[8 + n]), None if web[6] == "DG_ALL" => (web[7].as_str(), &web[8]), None => ("DG_PROI", &web[8]) };
    let named = |key: &str| if matches!(key, "DG_NONE" | "DG_ALL" | "TX_NOP") { None } else { names.get(key).map(String::as_str) };

    let texture = |name: &str| -> Res<Option<Texture>> { for bank in GLOVES { if let Some(t) = game.texture(bank, name)? { return Ok(Some(t)) } } Ok(None) };
    let layer = |name: Option<String>| -> Res<Option<Layer>> { Ok(match name { Some(n) => texture(&n)?.map(Layer::from), None => None }) };
    let leather = |name: Option<&str>| -> Res<Option<Layer>> {
        Ok(match name { Some(n) => texture(n)?.map(|mut t| { tint_parts(&mut t, &COLOURS, 0.42); Layer::from(t) }), None => None })
    };
    let base = some!(leather(named(&row[11]))?);
    let brand = layer(named(&row[13]).map(String::from))?;
    let tier = layer(named(&row[14]).map(|n| format!("{}_{n}", if kind == "C" { "catcher" } else { "infielder" })))?;
    let m = some!(game.shared(&format!("{BODIES}/{}", if kind == "C" { "G4GLOVECATCHER_L" } else { "G4GLOVEINFIELDER_L" }))?);
    let logos = [(&brand, "UV_brand"), (&tier, "UV_tier")];
    let body = some!(named(&row[8]).and_then(|n| m.part(n)));
    let mut meshes = vec![mesh(&m, body, &base, &logos, 0.12)];
    for key in [&row[9], &row[10]] { if let Some(p) = named(key).and_then(|n| m.part(n)) { meshes.push(mesh(&m, p, &base, &logos, 0.12)); } }
    let net = if kind == "C" { None } else { named(web_part).and_then(|n| m.part(n)) };
    let net_leather = if net.is_some() { leather(named(web_texture))? } else { None };
    if let Some(p) = net { meshes.push(mesh(&m, p, net_leather.as_ref().unwrap_or(&base), &logos, 0.12)); }
    draw(&meshes, &turn(330, 30, 0), 0.06)
}

// ---- eyewear, masks, sleeves ----------------------------------------------------------------------------------------------------------

fn eyewear(game: &Game, piece: &Piece) -> Picture {
    let m = some!(game.model(&format!("{WORN}/EYEWEAR/{}", piece.modelname.trim()))?);
    let (base, logos) = own_textures(&m);
    let mut colour = some!(game.texture(PLAYER, some!(base))?);
    tint_grey(&mut colour, [0.16, 0.16, 0.18], 0.12);
    let (colour, logo) = (Layer::from(colour), game.layer(PLAYER, logos)?);
    let meshes: Vec<_> = m.parts.iter().filter(|p| !coarse(p)).map(|p| mesh(&m, p, &colour, &[(&logo, "UV_color")], 0.35)).collect();
    draw(&meshes, &turn(40, 15, 0), 0.06)
}

/// The list names no model for most masks: they are named after the maker. The old form comes with the skull cap as further parts.
fn mask(game: &Game, piece: &Piece, maker: &str) -> Picture {
    let own = piece.modelname.trim().to_uppercase();
    let maker = letters(maker).to_uppercase();
    let maker = if maker == "UNDERARMOUR" { "UA".into() } else { maker };
    let plain = maker == "ZGENERIC";
    let named = [own.clone(), if plain { if piece.tier == 0 { "CATCHERMASK".into() } else { "CATCHERMASKNEW".into() } } else { format!("CATCHERMASKNEW_{maker}") }, format!("CATCHERMASK_{maker}")];
    // "CatcherMask_Evo" is the all-star form of the maker's mask
    let special = if own == "CATCHERMASK_EVO" { format!("CATCHERMASKASG_{maker}") } else { String::new() };
    let mut found = None;
    for name in [&special].into_iter().chain(&named).filter(|n| !n.is_empty()) {
        found = game.model(&format!("{MASTER}/{name}"))?.map(|m| (name.as_str(), m));
        if found.is_some() { break }
    }
    let (name, m) = some!(found);
    let (base, logos) = own_textures(&m);
    let mut colour = some!(game.texture(PLAYER, some!(base))?);
    tint_grey(&mut colour, [0.24, 0.25, 0.28], 1.0);
    // the plain masks name the logos of a maker
    let (colour, logo) = (Layer::from(colour), if plain { None } else { game.layer(PLAYER, logos)? });
    // of the old form the first part is the mask; the plain one keeps its straps, the others their padding
    let parts: Vec<&Part> = if m.parts.len() > 2 { let second = if name == "CATCHERMASK" { 1 } else { 2 }; vec![&m.parts[0], &m.parts[second]] } else { m.parts.iter().filter(|p| !coarse(p)).collect() };
    let meshes: Vec<_> = parts.into_iter().map(|p| mesh(&m, p, &colour, &[(&logo, "UV_color")], 0.3)).collect();
    draw(&meshes, &turn(30, 8, 0), 0.06)
}

/// A sleeve is a layer of the arm's texture: the arm of the body, drawn only where the sleeve is.
fn sleeve(game: &Game, piece: &Piece) -> Picture {
    let f = fields(&piece.gfxinfo);
    let mut cloth = some!(game.texture(PLAYER, some!(f.get("tx")))?);
    tint_sleeve(&mut cloth);
    let cloth = Layer::from(cloth);
    let body = some!(game.shared(&format!("{BODIES}/MALEBODY24"))?);
    let arm = some!(body.part("Arm_L"));
    let mut meshes = vec![Mesh { cut: 0.5, ..mesh(&body, arm, &cloth, &[], 0.25) }];
    // a pad on the elbow is a model of its own, seen from behind
    let name = piece.modelname.trim();
    let pad = if name.is_empty() { None } else { game.model(&format!("{WORN}/ELBOWGUARDS/{name}"))? };
    let (mut colour, mut logo) = (None, None);
    if let Some(m) = &pad {
        let (base, logos) = own_textures(m);
        let mut t = some!(game.texture(PLAYER, some!(base))?);
        tint_grey(&mut t, [0.62, 0.63, 0.67], 0.12);
        colour = Some(Layer::from(t));
        logo = game.layer(PLAYER, logos)?;
    }
    if let (Some(m), Some(colour)) = (&pad, &colour) {
        let part = some!(m.part(&format!("{name}_L")).or_else(|| m.parts.iter().find(|p| !p.tris.is_empty())));
        meshes.push(mesh(m, part, colour, &[(&logo, "UV_color")], 0.25));
    }
    draw(&meshes, &if pad.is_some() { turn(170, 10, -35) } else { turn(-10, 10, 35) }, 0.06)
}

// ---- shoes, guards, protectors, sliding mitts -----------------------------------------------------------------------------------------

fn worn(game: &Game, piece: &Piece) -> Picture {
    let f = fields(&piece.gfxinfo);
    let name = piece.modelname.trim().replace(' ', "");
    let (folder, bank, view) = match piece.kind {
        2 => ("SHOES", SHOES, turn(-55, 12, 0)),
        9 => ("ELBOWGUARDS", PLAYER, turn(-30, 10, 0)),
        11 => ("CHESTPROTECTORS", PLAYER, turn(-25, 8, 0)),
        12 => ("BATTERSHINGUARDS", PLAYER, turn(-35, 8, 0)),
        14 => ("WRISTGUARDS", PLAYER, turn(-30, 15, 0)),
        15 => ("CATCHERLEGGUARDS", PLAYER, turn(-35, 8, 0)),
        _ => ("SLIDINGMITTS", MITTS, turn(-70, 35, 0)),
    };
    let mitt = piece.kind == 17;
    let runner = mitt && name.eq_ignore_ascii_case("WristGuardRunner");
    if name.is_empty() || f.contains_key("offslot") { return Ok(None) }
    let m = if mitt { game.model(&format!("{WORN}/{folder}/SLIDING_MITTS"))? } else {
        match game.model(&format!("{WORN}/{folder}/{name}"))? {
            None if piece.kind != 2 => game.model(&format!("{WORN}/{folder}/{}_GENERIC", name.split('_').next().unwrap_or("")))?,
            m => m,
        }
    };
    let m = some!(m);

    // the textures: the ones the model names, or a set of its own ("tx=$jordan" on another maker's model)
    let all = colours(&m);
    let logos = |t: &&&str| t.to_lowercase().contains("logo");
    let set = if runner { Some(name.clone()) } else if mitt { Some(format!("slidingMitt_{}", name.replace("$_", ""))) } else {
        match f.get("tx").map(|t| format!("{name}_{}", t.trim_start_matches('$'))) { Some(set) if game.texture(bank, &set)?.is_some() => Some(set), _ => None }
    };
    let name = some!(set.as_deref().or_else(|| all.iter().find(|t| !logos(t)).copied()));
    // the wrist guard of the runner lies with the other gear of the player
    let mut base = some!(match game.texture(bank, name)? { None => game.texture(PLAYER, name)?, t => t });
    if piece.kind == 2 { tint_shoe(&mut base); }
    let base = Layer::from(base);
    let own_logo = all.iter().find(logos).copied();
    let logo = if runner || f.contains_key("nologo") { None } else {
        match &set { Some(set) => match game.layer(bank, Some(&format!("{set}_logos")))? { None => game.layer(bank, own_logo)?, l => l }, None => game.layer(bank, own_logo)? }
    };

    // left and right lie an arm apart: one side fills the frame
    let shown = |p: &&Part| {
        let n = p.name.to_lowercase();
        // the leg guards bring the pads behind the knee and a plain body for the cloth to bump into
        !coarse(p) && !n.contains("kneesavers") && !n.contains("collision") && match piece.kind { 9 | 14 => !(n.ends_with("_r") || n.ends_with("right") || n.contains("_r_")), 17 => n.contains(if runner { "wristguardrunner" } else { "slidingmitt" }), _ => true }
    };
    // each layout has its own names for the UVs: the first is the colour's, the second the logo's
    let meshes: Vec<_> = m.parts.iter().filter(shown).map(|p| {
        Mesh { uv: m.nth_uv(p, 0), over: logo.iter().filter_map(|l| Some((l, Some(m.nth_uv(p, 1)?)))).collect(), ..mesh(&m, p, &base, &[], 0.18) }
    }).collect();
    draw(&meshes, &view, 0.08)
}
