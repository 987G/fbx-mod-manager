//! Reads the game's models: X (description: vertex layout as XML, buffer heads, draw groups, texture names) and X.0 (vertices, indices).
//!
//! Both are lists of chunks from byte 16 on: tag[8], u32 a, u32 length, data.

use std::path::Path;

use super::bank::{half, word};
use super::Res;

/// More than any model of the game has.
const TRIANGLES: usize = 4_000_000;
const VERTICES: usize = 2_000_000;
const RECORDS: usize = 20_000;
const FILE: u64 = 128 << 20;

pub struct Part { pub name: String, pub layout: usize, pub tris: Vec<[u32; 3]> }

/// A UV set of one layout. Vertices of other layouts have (0, 0) in it.
#[derive(Clone, Copy)]
pub struct Uv<'a> { pub base: usize, pub v: &'a [[f32; 2]] }

impl Uv<'_> {
    pub fn at(&self, vertex: u32) -> [f32; 2] { (vertex as usize).checked_sub(self.base).and_then(|n| self.v.get(n)).copied().unwrap_or_default() }
}

/// The vertices of all layouts stand behind each other.
type Set = (String, Vec<[f32; 2]>);

pub struct Model {
    pub textures: Vec<String>,
    pub pos: Vec<[f32; 3]>,
    pub normal: Vec<[f32; 3]>,
    /// For each layout its first vertex and its UV sets in order.
    layouts: Vec<(usize, Vec<Set>)>,
    pub parts: Vec<Part>,
}

struct Chunk<'a> { tag: &'a [u8], a: u32, data: &'a [u8] }

fn chunks(b: &[u8]) -> Vec<Chunk<'_>> {
    let (mut out, mut at) = (Vec::new(), 16);
    while let (Some(tag), Some(a), Some(size)) = (b.get(at..at + 8), word(b, at + 8), word(b, at + 12)) {
        if !tag.iter().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || *c == b'_') { break }
        let end = (at + 16).saturating_add(size as usize).min(b.len());
        out.push(Chunk { tag, a, data: &b[at + 16..end] });
        if end == b.len() { break }
        at = end;
    }
    out
}

fn first<'a>(list: &[Chunk<'a>], tag: &[u8]) -> Option<&'a [u8]> { list.iter().find(|c| c.tag == tag).map(|c| c.data) }

fn strings(b: Option<&[u8]>) -> Vec<String> {
    b.unwrap_or(&[]).split(|c| *c == 0).filter(|s| !s.is_empty()).map(|s| String::from_utf8_lossy(s).into_owned()).collect()
}

/// (head, inside) of each <tag ...> ... </tag>
fn blocks<'a>(mut text: &'a str, tag: &str) -> Vec<(&'a str, &'a str)> {
    let (open, close, mut out) = (format!("<{tag}"), format!("</{tag}>"), Vec::new());
    while let Some(at) = text.find(&open) {
        text = &text[at + open.len()..];
        let (Some(head), Some(end)) = (text.find('>'), text.find(&close)) else { break };
        if head < end { out.push((&text[..head], &text[head + 1..end])); }
        text = &text[end + close.len()..];
    }
    out
}

fn value<'a>(text: &'a str, key: &str) -> Option<&'a str> { text.split_once(key)?.1.split('"').next() }

#[derive(Clone, Copy, PartialEq)]
enum Kind { Half, Float, Byte, Share, Packed, Unused }

struct Attribute { name: String, kind: Kind, count: usize, bytes: Option<usize> }

fn attribute(head: &str, body: &str) -> Option<Attribute> {
    let formats: Vec<&str> = body.split("format=\"").skip(1).filter_map(|p| p.split('"').next()).collect();
    let packed = |f: &&str| f.starts_with("kFP_") && *f != "kFP_0_0_8";
    let size = |f: &str| match f { "kFloat_16" | "kSInt_Compressed" => Some(2), "kFloat_32" => Some(4), "kUInt_8" | "kFP_0_0_8" => Some(1), _ => None };
    // a form we do not know has no size: what stands behind it in the buffer cannot be read
    let bytes = if formats.iter().all(packed) { Some(4) } else { formats.iter().map(|f| size(f)).sum() };
    let kind = match formats.first().copied().unwrap_or("") {
        "kFloat_16" => Kind::Half, "kFloat_32" => Kind::Float, "kUInt_8" => Kind::Byte, "kFP_0_0_8" => Kind::Share, f if packed(&f) => Kind::Packed, _ => Kind::Unused,
    };
    Some(Attribute { name: value(head, "name=\"")?.into(), kind, count: if kind == Kind::Packed { 3 } else { formats.len() }, bytes })
}

/// A 16-bit float; the result is exact.
fn small_float(h: u16) -> f32 {
    let (sign, exp, frac) = (u32::from(h >> 15) << 31, u32::from(h >> 10 & 31), u32::from(h & 1023));
    match exp {
        0 => { let v = frac as f32 / 16_777_216.0; if sign > 0 { -v } else { v } }
        31 => f32::from_bits(sign | 0x7f80_0000 | frac << 13),
        _ => f32::from_bits(sign | (exp + 112) << 23 | frac << 13),
    }
}

/// The first N values of an attribute of one vertex; `b` holds at least its bytes.
fn read<const N: usize>(b: &[u8], a: &Attribute) -> [f32; N] {
    std::array::from_fn(|k| match a.kind {
        Kind::Half => small_float(half(b, 2 * k).unwrap_or(0)),
        Kind::Float => f32::from_bits(word(b, 4 * k).unwrap_or(0)),
        Kind::Byte => f32::from(b[k]),
        Kind::Share => f32::from(b[k]) / 255.0,
        Kind::Packed => {
            let v = (word(b, 0).unwrap_or(0) >> (10 * k) & 1023) as i32;
            ((if v >= 512 { v - 1024 } else { v }) as f64 / 511.0) as f32
        }
        Kind::Unused => 0.0,
    })
}

struct Head { count: usize, buffer: usize, stride: usize, layout: usize }

fn load(path: &Path) -> Res<Vec<u8>> {
    let failed = |e| format!("Could not read {}: {e}", path.display());
    if std::fs::metadata(path).map_err(failed)?.len() > FILE { return Err(format!("{} is too large.", path.display())) }
    std::fs::read(path).map_err(failed)
}

impl Model {
    pub fn open(about: &Path, data: &Path) -> Res<Model> {
        parse(&load(about)?, &load(data)?).ok_or_else(|| format!("The model {} is damaged or has another form than this version knows.", about.display()))
    }

    /// The UV set of this name for a part.
    pub fn uv(&self, part: &Part, name: &str) -> Option<Uv<'_>> {
        let (base, sets) = self.layouts.get(part.layout)?;
        sets.iter().find(|(n, _)| n == name).map(|(_, v)| Uv { base: *base, v })
    }

    /// The nth UV set of a part.
    pub fn nth_uv(&self, part: &Part, n: usize) -> Option<Uv<'_>> {
        let (base, sets) = self.layouts.get(part.layout)?;
        sets.get(n).map(|(_, v)| Uv { base: *base, v })
    }

    /// The first part of this name (any letters) that has triangles.
    pub fn part(&self, name: &str) -> Option<&Part> { self.parts.iter().find(|p| p.name.eq_ignore_ascii_case(name) && !p.tris.is_empty()) }
}

fn parse(about: &[u8], data: &[u8]) -> Option<Model> {
    let (about, data) = (chunks(about), chunks(data));
    let xml = String::from_utf8_lossy(first(&about, b"STRGINLA")?);
    let mut bodies: Vec<&str> = blocks(&xml, "InputLayout").into_iter().map(|b| b.1).collect();
    if bodies.is_empty() { bodies.push(&xml); }
    let mut layouts: Vec<Vec<Vec<Attribute>>> = Vec::new();
    for body in bodies {
        let buffers = blocks(body, "BufferDesc").into_iter()
            .map(|(_, inside)| blocks(inside, "AttributeDesc").into_iter().map(|(h, b)| attribute(h, b)).collect::<Option<Vec<_>>>());
        layouts.push(buffers.collect::<Option<_>>()?);
    }
    let heads = about.iter().find(|c| c.tag == b"CLAS_VBO")?;
    let vertices: Vec<&[u8]> = data.iter().filter(|c| c.tag == b"VOID_VBO").map(|c| c.data).collect();
    let mut buffers = Vec::new();
    for (k, raw) in (0..heads.a as usize).zip(&vertices) {
        let h = heads.data.get(k * 64..k * 64 + 12)?;
        let h = Head { count: word(h, 0)? as usize, buffer: word(h, 4)? as usize, stride: half(h, 8)?.into(), layout: half(h, 10)?.into() };
        // every vertex must really be in the file
        if h.count > 0 && (h.stride == 0 || h.count.checked_mul(h.stride)? > raw.len()) { return None }
        buffers.push((h, *raw));
    }
    let mut counts = vec![0usize; layouts.len()];
    for (h, _) in &buffers { if h.buffer == 0 && h.layout < counts.len() { counts[h.layout] = h.count; } }
    let bases: Vec<usize> = counts.iter().scan(0, |sum, n| { let at = *sum; *sum += n; Some(at) }).collect();
    let total: usize = counts.iter().sum();
    if total > VERTICES { return None }
    let mut model = Model {
        textures: strings(first(&about, b"STRGTEXN")), pos: vec![[0.0; 3]; total], normal: vec![[0.0; 3]; total],
        layouts: bases.iter().map(|b| (*b, Vec::new())).collect(), parts: Vec::new(),
    };
    let mut placed = false;
    for (h, raw) in &buffers {
        let Some(attributes) = layouts.get(h.layout).and_then(|l| l.get(h.buffer)) else { continue };
        if h.count == 0 || h.count != counts[h.layout] { continue }
        let (base, mut at) = (bases[h.layout], 0);
        for a in attributes {
            let from = at;
            let Some(bytes) = a.bytes else { break };
            at += bytes;
            let (three, uv) = (matches!(a.name.as_str(), "Position" | "Normal"), a.name.starts_with("UV"));
            if !three && !uv { continue }
            if at > h.stride || a.count < if three { 3 } else { 2 } { return None }
            let rows = raw.chunks_exact(h.stride).take(h.count).map(|row| &row[from..at]);
            if three {
                placed |= a.name == "Position";
                let to = if a.name == "Position" { &mut model.pos } else { &mut model.normal };
                for (to, row) in to[base..].iter_mut().zip(rows) { *to = read(row, a); }
            } else {
                let sets = &mut model.layouts[h.layout].1;
                if sets.len() < 100 && sets.iter().all(|(n, _)| *n != a.name) { sets.push((a.name.clone(), rows.map(|row| read(row, a)).collect())); }
            }
        }
    }
    if !placed { return None }
    model.parts = parts(&about, &data, &counts, &bases)?;
    Some(model)
}

/// The draw records, each with its triangles of the finest level. A layout has its own indices, and the vertices of its parts stand behind each other.
fn parts(about: &[Chunk], data: &[Chunk], counts: &[usize], bases: &[usize]) -> Option<Vec<Part>> {
    let layouts = counts.len();
    let mut indices: Vec<Vec<u32>> = Vec::new();
    for (k, c) in data.iter().filter(|c| c.tag == b"VOID_EBO").enumerate() {
        let mut n = c.a;
        if k == 0 && layouts == 1 { n = first(about, b"CLAS_EBO").and_then(|b| word(b, 8)).filter(|n| *n > 0).unwrap_or(n); }
        let n = n as usize;
        let wide = n > 8 && c.data.len() / 4 >= n && counts[k.min(layouts - 1)] > 0xffff;
        indices.push(if wide { c.data.chunks_exact(4).take(n).filter_map(|b| word(b, 0)).collect() } else { c.data.chunks_exact(2).take(n).filter_map(|b| half(b, 0)).map(u32::from).collect() });
    }
    let mut names = strings(first(about, b"STRGDGRP"));
    if !names.is_empty() { names.remove(0); }
    // a group may own several records: u32 how many, 0, u32 the first, 0
    let mut owners: Vec<usize> = Vec::new();
    for (i, g) in first(about, b"INT0DGRP").unwrap_or(&[]).chunks_exact(16).enumerate().take(names.len()) {
        let (n, from) = (word(g, 0)? as usize, word(g, 8)? as usize);
        if from != owners.len() || n > 4096 || owners.len() > 100_000 { owners.clear(); break }
        owners.extend(std::iter::repeat_n(i, n));
    }
    let name = |k: usize| {
        let i = if owners.is_empty() { Some(k) } else { owners.get(k).copied() };
        i.and_then(|i| names.get(i)?.split('|').nth(1)).map_or_else(|| format!("part{k}"), String::from)
    };
    let records = first(about, b"VOIDDRBL").unwrap_or(&[]);
    let marked = |at: usize| at.checked_add(64).is_some_and(|end| end <= records.len()) && word(records, at) == Some(0xffff_fffe);
    let mut places: Vec<usize> = first(about, b"INT0DRBL").unwrap_or(&[]).chunks_exact(16).filter_map(|t| Some(word(t, 8)? as usize)).collect();
    if places.is_empty() || !places.iter().all(|p| marked(*p)) { places = (0..records.len()).filter(|at| marked(*at)).collect(); }
    if places.len() > RECORDS { return None }
    let mut out: Vec<Part> = Vec::new();
    let (mut next, mut used, mut opened, mut layout, mut sum) = (vec![None; layouts], vec![0usize; layouts], 0, 0, 0);
    let mut cut = |start: usize, count: usize, layout: usize, used: usize| -> Option<Vec<[u32; 3]>> {
        let list = indices.get(layout.min(indices.len().checked_sub(1)?))?;
        let list = &list[start.min(list.len())..start.saturating_add(count).min(list.len())];
        sum += list.len() / 3;
        if sum > TRIANGLES { return None }
        // only triangles of the layout's own vertices
        let place = |v: u32| (v as usize + used < counts[layout]).then(|| (v as usize + used + bases[layout]) as u32);
        Some(list.chunks_exact(3).filter_map(|t| Some([place(t[0])?, place(t[1])?, place(t[2])?])).collect())
    };
    for (k, at) in places.into_iter().enumerate() {
        let (vertices, count, start) = (word(records, at + 12)? as usize, word(records, at + 48)?, word(records, at + 52)?);
        // the coarser levels follow: (count, start) pairs, each beginning where the last one ends
        let mut end = u64::from(start) + u64::from(count);
        for pair in records[at + 56..].chunks_exact(8).take(64) {
            let (n, from) = (word(pair, 0)?, word(pair, 4)?);
            if u64::from(from) != end || n == 0 || n > 0x100_0000 { break }
            end += u64::from(n);
        }
        // indices from 0 on open the next layout; else it is the layout whose last indices ended here
        if start == 0 && opened < layouts { layout = opened; opened += 1; }
        else if let Some(hit) = next.iter().position(|n| *n == Some(u64::from(start))) { layout = hit; }
        next[layout] = Some(end);
        out.push(Part { name: name(k), layout, tris: if indices.is_empty() { Vec::new() } else { cut(start as usize, count as usize, layout, used[layout])? } });
        used[layout] = used[layout].saturating_add(vertices);
    }
    if out.is_empty() && !indices.is_empty() { out.push(Part { name: "all".into(), layout: 0, tris: cut(0, usize::MAX, 0, 0)? }); }
    Some(out)
}
