//! Reading and changing the game's LE90 databases (from the Switch manager's le90.py): PLAYERS.BIN and ROSTERS.BIN. A list
//! of table layouts ([DESC]) is followed by the tables ([DATA]); a record may own small child tables. A field is changed in
//! place, so every other byte and the size stay. A file that does not add up is refused.

use std::collections::BTreeMap;

use crate::Res;

#[derive(Clone, Copy)]
struct Field {
    offset: usize,
    size: usize,
}

#[derive(Default)]
struct Layout {
    fields: BTreeMap<String, Field>,
    size: usize,
}

pub struct Database {
    pub bytes: Vec<u8>,
    layouts: BTreeMap<String, Layout>,
    /// Table -> where each of its records starts.
    tables: BTreeMap<String, Vec<usize>>,
}

fn plain(raw: &[u8]) -> String {
    raw.iter().take_while(|b| **b != 0).map(|b| char::from(*b)).collect()
}

impl Database {
    pub fn read(bytes: Vec<u8>) -> Res<Self> {
        let mut out = Self { bytes, layouts: BTreeMap::new(), tables: BTreeMap::new() };
        out.parse().ok_or("The roster file is damaged, or this manager does not know its form.")?;
        Ok(out)
    }

    fn u32(&self, at: usize) -> Option<usize> {
        self.bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as usize)
    }

    fn u16(&self, at: usize) -> Option<usize> {
        self.bytes.get(at..at + 2).map(|b| usize::from(u16::from_le_bytes([b[0], b[1]])))
    }

    fn name(&self, at: usize) -> Option<String> {
        self.bytes.get(at..at + 16).map(plain)
    }

    /// Reads the layouts and returns where the tables begin.
    fn parse_layouts(&mut self) -> Option<usize> {
        let data = 8 + self.u32(4)?;
        if !self.bytes.starts_with(b"LE90") || self.bytes.get(8..14)? != b"[DESC]" || self.bytes.get(data..data + 6)? != b"[DATA]" {
            return None;
        }
        let mut at = 14;
        while at < data {
            let (name, count) = (self.name(at)?, self.u32(at + 20)?);
            at += 24;
            if count > data.checked_sub(at)? / 32 {
                return None;
            }
            let mut layout = Layout::default();
            for _ in 0..count {
                let field = Field { offset: layout.size, size: self.u16(at + 28)? };
                layout.fields.entry(plain(self.bytes.get(at..at + 22)?)).or_insert(field);
                layout.size += field.size;
                at += 32;
            }
            self.layouts.insert(name, layout);
        }
        Some(data)
    }

    fn parse(&mut self) -> Option<()> {
        let data = self.parse_layouts()?;
        let mut at = data + 6;
        while at < self.bytes.len() {
            let (name, starts, end) = self.rows(at)?;
            self.tables.entry(name).or_insert(starts);
            at = end;
        }
        (at == self.bytes.len()).then_some(())
    }

    /// The table that starts here: its name, where each record starts, and where it ends.
    fn rows(&self, mut at: usize) -> Option<(String, Vec<usize>, usize)> {
        let (name, size, count) = self.head(at)?;
        at += 20;
        let (mut starts, mut kinds) = (Vec::with_capacity(count), None::<Vec<String>>);
        for _ in 0..count {
            starts.push(at);
            at += size;
            let mut own = Vec::new();
            // child tables: the first record says which there can be
            while kinds.as_ref().is_none_or(|k| !k.is_empty()) && self.bytes.len() >= at + 20 {
                let child = self.name(at)?;
                if !self.layouts.contains_key(&child) || child == name || own.contains(&child) || kinds.as_ref().is_some_and(|k| !k.contains(&child)) {
                    break;
                }
                let (_, size, count) = self.head(at)?;
                at += 20 + size * count;
                own.push(child);
            }
            kinds.get_or_insert(own);
        }
        (at <= self.bytes.len()).then_some((name, starts, at))
    }

    /// The league inside a save of the game (unpacked). Among much else it holds the tables of a roster under names of its
    /// own: the longest list of players there is the league, and the ratings and clubs as many as belong to it. Here they
    /// get the names they have in a roster.
    pub fn read_save(bytes: Vec<u8>) -> Res<Self> {
        let mut out = Self { bytes, layouts: BTreeMap::new(), tables: BTreeMap::new() };
        out.parse_save().ok_or("This save has a layout the manager does not know, so it is left alone.")?;
        Ok(out)
    }

    fn parse_save(&mut self) -> Option<()> {
        let data = self.parse_layouts()?;
        let find = |name: &str| -> Vec<(usize, usize)> {
            let mut raw = name.as_bytes().to_vec();
            raw.resize(16, 0);
            let mut out = Vec::new();
            for at in data..self.bytes.len().saturating_sub(20) {
                if self.bytes[at] == raw[0] && self.bytes[at..at + 16] == raw[..] {
                    out.push((at, self.u32(at + 16).unwrap_or(0)));
                }
            }
            out
        };
        // the only one with this many records
        let one = |all: &[(usize, usize)], count: usize| { let mut fit = all.iter().filter(|(_, n)| *n == count); fit.next().filter(|_| fit.next().is_none()).map(|(at, _)| *at) };
        let men = find("D_PLR_PROFILE");
        let count = men.iter().map(|(_, n)| *n).filter(|n| (3000..10_000).contains(n)).max()?;
        let rosters = find("D_ROSTER_HLPR");
        let clubs = rosters.last()?.1;
        let places = [("PLR_PROFS", one(&men, count)?), ("PLR_ATT", one(&find("D_PLAYER_ATTS"), count)?),
                      ("D_ROSTER_HLPR", one(&rosters, clubs)?), ("D_TEAM_PROF", one(&find("D_TEAM_PROF"), clubs)?)];
        for (called, at) in places {
            let (name, starts, _) = self.rows(at)?;
            self.tables.insert(called.into(), starts);
            if name != called {
                let layout = self.layouts.remove(&name)?;
                self.layouts.insert(called.into(), layout);
            }
        }
        Some(())
    }

    /// Name, size of a record and number of records of the table that starts here.
    fn head(&self, at: usize) -> Option<(String, usize, usize)> {
        let (name, count) = (self.name(at)?, self.u32(at + 16)?);
        let size = self.layouts.get(&name)?.size;
        (count.checked_mul(size.max(1))? <= self.bytes.len().checked_sub(at + 20)?).then_some((name, size, count))
    }

    pub fn count(&self, table: &str) -> usize {
        self.tables.get(table).map_or(0, Vec::len)
    }

    fn span(&self, table: &str, row: usize, field: &str) -> Res<std::ops::Range<usize>> {
        let start = self.tables.get(table).and_then(|rows| rows.get(row));
        let place = self.layouts.get(table).and_then(|layout| layout.fields.get(field));
        match (start, place) {
            (Some(start), Some(place)) => Ok(start + place.offset..start + place.offset + place.size),
            _ => Err(format!("The roster has no {field} in {table}.")),
        }
    }

    pub fn get(&self, table: &str, row: usize, field: &str) -> Res<&[u8]> {
        Ok(&self.bytes[self.span(table, row, field)?])
    }

    pub fn get_mut(&mut self, table: &str, row: usize, field: &str) -> Res<&mut [u8]> {
        let span = self.span(table, row, field)?;
        Ok(&mut self.bytes[span])
    }

    /// A number of up to 8 bytes.
    pub fn int(&self, table: &str, row: usize, field: &str) -> Res<u64> {
        Ok(self.get(table, row, field)?.iter().take(8).rev().fold(0, |n, b| n << 8 | u64::from(*b)))
    }

    pub fn put_int(&mut self, table: &str, row: usize, field: &str, value: u64) -> Res<()> {
        let bytes = value.to_le_bytes();
        for (n, b) in self.get_mut(table, row, field)?.iter_mut().enumerate() {
            *b = bytes.get(n).copied().unwrap_or(0);
        }
        Ok(())
    }

    pub fn text(&self, table: &str, row: usize, field: &str) -> Res<String> {
        self.get(table, row, field).map(plain)
    }

    /// Writes a text that fits, with zeros behind it.
    pub fn put_text(&mut self, table: &str, row: usize, field: &str, text: &str) -> Res<()> {
        let raw: Option<Vec<u8>> = text.chars().map(|c| u8::try_from(u32::from(c)).ok()).collect();
        let to = self.get_mut(table, row, field)?;
        let raw = raw.filter(|raw| raw.len() < to.len()).ok_or_else(|| format!("\"{text}\" does not fit: up to 15 plain letters."))?;
        to.fill(0);
        to[..raw.len()].copy_from_slice(&raw);
        Ok(())
    }

    /// `bits` bits of a packed field, from bit `from` on.
    pub fn bits(&self, table: &str, row: usize, field: &str, (from, bits): (usize, usize)) -> Res<u16> {
        let raw = self.get(table, row, field)?;
        Ok((0..bits).filter(|n| raw.get((from + n) / 8).is_some_and(|b| b >> ((from + n) % 8) & 1 == 1)).fold(0, |value, n| value | 1 << n))
    }

    pub fn put_bits(&mut self, table: &str, row: usize, field: &str, (from, bits): (usize, usize), value: u16) -> Res<()> {
        let raw = self.get_mut(table, row, field)?;
        for n in 0..bits {
            let (at, bit) = ((from + n) / 8, 1 << ((from + n) % 8));
            let byte = raw.get_mut(at).ok_or_else(|| format!("The roster's {field} is shorter than the manager expects."))?;
            if value >> n & 1 == 1 { *byte |= bit } else { *byte &= !bit }
        }
        Ok(())
    }
}
