//! Zip files, as far as this program needs them: written whole from memory, read from memory after every entry was checked.

use miniz_oxide::deflate::compress_to_vec;
use miniz_oxide::inflate::decompress_to_vec_with_limit;

use crate::Res;

/// One file or folder in a zip.
#[derive(Debug, Clone)]
pub struct Entry {
    pub name: String,
    pub size: u64,
    pub flags: u16,
    /// The attributes of the system it was made on; the upper half holds the kind of file on Unix.
    pub attributes: u32,
    method: u16,
    crc: u32,
    packed: u64,
    start: u64,
}

impl Entry {
    pub fn is_folder(&self) -> bool {
        self.name.ends_with('/')
    }
}

fn crc32(data: &[u8]) -> u32 {
    let table: [u32; 256] = std::array::from_fn(|n| (0..8).fold(n as u32, |c, _| if c & 1 == 1 { 0xEDB8_8320 ^ (c >> 1) } else { c >> 1 }));
    !data.iter().fold(!0u32, |c, b| table[((c ^ u32::from(*b)) & 0xFF) as usize] ^ (c >> 8))
}

/// A zip of these files.
pub fn pack(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut list) = (Vec::new(), Vec::new());
    for (name, data) in files {
        let (start, packed) = (out.len() as u32, compress_to_vec(data, 6));
        let mut both = Vec::new(); // what the entry's own head and the list at the end share
        for n in [20u16, 0x800, 8, 0, 0x21] {
            both.extend(n.to_le_bytes()); // version, names in UTF-8, deflate, no time: 1 January 1980
        }
        for n in [crc32(data), packed.len() as u32, data.len() as u32] {
            both.extend(n.to_le_bytes());
        }
        both.extend((name.len() as u16).to_le_bytes());
        both.extend([0, 0]);
        out.extend(b"PK\x03\x04");
        out.extend(&both);
        out.extend(name.as_bytes());
        out.extend(packed);
        list.extend(b"PK\x01\x02\x14\x00");
        list.extend(&both);
        list.extend([0; 10]);
        list.extend(start.to_le_bytes());
        list.extend(name.as_bytes());
    }
    let (start, count) = (out.len() as u32, files.len() as u16);
    out.extend(&list);
    out.extend(b"PK\x05\x06\0\0\0\0");
    out.extend(count.to_le_bytes());
    out.extend(count.to_le_bytes());
    out.extend((list.len() as u32).to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0, 0]);
    out
}

fn number(data: &[u8], at: u64, bytes: usize) -> Option<u64> {
    let at = usize::try_from(at).ok()?;
    Some(data.get(at..at.checked_add(bytes)?)?.iter().rev().fold(0, |n, b| n << 8 | u64::from(*b)))
}

/// What a zip holds, from the list at its end.
pub fn entries(data: &[u8]) -> Res<Vec<Entry>> {
    read(data).ok_or_else(|| "it is damaged, or not a zip".to_string())?
}

fn read(data: &[u8]) -> Option<Res<Vec<Entry>>> {
    let first = data.len().saturating_sub(22 + 0xFFFF);
    let end = (first..=data.len().checked_sub(22)?).rev().find(|at| data[*at..].starts_with(b"PK\x05\x06"))? as u64;
    let (count, mut at) = (number(data, end + 10, 2)?, number(data, end + 16, 4)?);
    if count == 0xFFFF || at == 0xFFFF_FFFF {
        return Some(Err("it is larger than this manager can read".into()));
    }
    let mut out = Vec::new();
    for _ in 0..count {
        if number(data, at, 4)? != 0x0201_4B50 {
            return None;
        }
        let (long, extra, comment) = (number(data, at + 28, 2)?, number(data, at + 30, 2)?, number(data, at + 32, 2)?);
        let name = data.get(at as usize + 46..(at + 46 + long) as usize)?;
        let Ok(name) = String::from_utf8(name.to_vec()) else {
            return Some(Err("a file name in it cannot be read; use plain letters".into()));
        };
        out.push(Entry {
            name,
            flags: number(data, at + 8, 2)? as u16,
            method: number(data, at + 10, 2)? as u16,
            crc: number(data, at + 16, 4)? as u32,
            packed: number(data, at + 20, 4)?,
            size: number(data, at + 24, 4)?,
            attributes: number(data, at + 38, 4)? as u32,
            start: number(data, at + 42, 4)?,
        });
        at += 46 + long + extra + comment;
    }
    Some(Ok(out))
}

/// The bytes of one entry, checked.
pub fn open(data: &[u8], entry: &Entry) -> Res<Vec<u8>> {
    let broken = || format!("{} in it is damaged", entry.name);
    let packed = || {
        let at = entry.start;
        let begin = at + 30 + number(data, at + 26, 2)? + number(data, at + 28, 2)?;
        data.get(usize::try_from(begin).ok()?..usize::try_from(begin + entry.packed).ok()?)
    };
    let packed = packed().ok_or_else(broken)?;
    let out = match entry.method {
        0 => packed.to_vec(),
        8 => decompress_to_vec_with_limit(packed, entry.size as usize).map_err(|_| broken())?,
        _ => return Err(format!("{} in it is packed in a way this manager cannot read", entry.name)),
    };
    if out.len() as u64 != entry.size || crc32(&out) != entry.crc { Err(broken()) } else { Ok(out) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn there_and_back() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        let long = b"the same again ".repeat(5000);
        let zip = pack(&[("a.txt", b"hello"), ("f/ä.bin", &long), ("empty", b"")]);
        assert!(zip.len() < 2000);
        let list = entries(&zip).unwrap();
        assert_eq!(list.iter().map(|e| e.name.as_str()).collect::<Vec<_>>(), ["a.txt", "f/ä.bin", "empty"]);
        assert_eq!(open(&zip, &list[1]).unwrap(), long);
        assert_eq!(open(&zip, &list[2]).unwrap(), b"");
        for cut in 0..zip.len() {
            if let Ok(list) = entries(&zip[..cut]) {
                for e in list { let _ = open(&zip[..cut], &e); }
            }
        }
        let mut bad = zip.clone();
        bad[36] ^= 1; // inside the first file
        assert!(open(&bad, &list[0]).is_err());
    }
}
