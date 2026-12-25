//! What's on discs: +3DOS's directory, and the +D's and DISCiPLE's.

use crate::disc::{Disc, Sector, Track};

/// What a Spectrum file is: BASIC with its line, code with its address.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Kind {
    /// 0 a program, 1 numbers, 2 strings, 3 code.
    pub kind: u8,
    /// The line it starts at, or its address.
    pub first: u16,
    /// Where a program's variables start.
    pub second: u16,
}
impl Kind {
    pub fn describe(&self) -> String {
        match self.kind {
            0 if self.first < 10000 => format!("Program, starts at line {}", self.first),
            0 => "Program".into(),
            1 => "Number array".into(),
            2 => "Character array".into(),
            _ => format!("Code at {}", self.first),
        }
    }
}
pub struct Entry {
    pub name: String,
    pub size: usize,
    pub kind: Option<Kind>,
    pub note: String,
}

fn word(d: &[u8], at: usize) -> u16 {
    d.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]))
}

// MARK: +3DOS

/// How CP/M has a disc laid out.
struct Layout {
    /// The first sector's number, sectors a track, tracks before the directory, bytes a block, and blocks of directory.
    first: u8,
    sectors: usize,
    reserved: usize,
    block: usize,
    directory: usize,
    blocks: usize,
}
fn layout(d: &Disc) -> Option<Layout> {
    let t = d.track(0, 0)?;
    let first = t.sectors.iter().map(|s| s.id[2]).min()?;
    let (sectors, count) = (t.sectors.len(), d.tracks.len());
    if t.sectors[0].size() != 512 {
        return None;
    }
    let make = |sectors: usize, reserved: usize, block: usize, directory: usize, tracks: usize| Layout { first, sectors, reserved, block, directory, blocks: (tracks - reserved.min(tracks)) * sectors * 512 / block };
    Some(match first {
        0xC1 => make(9, 0, 1024, 2, count),
        0x41 => make(9, 2, 1024, 2, count),
        _ => {
            // The boot sector says, unless it's never been written.
            let b = &t.sectors.iter().find(|s| s.id[2] == first)?.data;
            if b.len() >= 16 && b[0] < 4 && b[2] >= 40 && (8..=18).contains(&b[3]) && b[4] == 2 && b[0] != 0xE5 {
                make(b[3] as usize, b[5] as usize, 128 << b[6], (b[7] as usize).max(1), count)
            } else {
                make(sectors, 1, 1024, 2, count)
            }
        }
    })
}
impl Layout {
    fn wide(&self) -> bool {
        self.blocks > 256
    }
    /// The sectors of a block.
    fn sectors(&self, d: &Disc, b: usize) -> impl Iterator<Item = (usize, usize, u8)> + use<> {
        let (sides, per, first, at) = (d.sides, self.sectors, self.first, b * self.block / 512 + self.reserved * self.sectors);
        (at..at + self.block / 512).map(move |n| (n / per / sides, n / per % sides, first + (n % per) as u8))
    }
    fn read(&self, d: &Disc, b: usize) -> Vec<u8> {
        let mut out = vec![];
        for (c, h, r) in self.sectors(d, b) {
            let from = out.len();
            if let Some(s) = d.track(c, h).and_then(|t| t.sectors.iter().find(|s| s.id[2] == r)) {
                out.extend(&s.data[..s.data.len().min(512)]);
            }
            out.resize(from + 512, 0xE5);
        }
        out
    }
    fn write(&self, d: &mut Disc, b: usize, data: &[u8]) {
        let places: Vec<_> = self.sectors(d, b).collect();
        for ((c, h, r), part) in places.into_iter().zip(data.chunks(512)) {
            if let Some(s) = d.track_mut(c, h).and_then(|t| t.sectors.iter_mut().find(|s| s.id[2] == r)) {
                s.data = part.to_vec();
                s.data.resize(512, 0x1A);
                (s.copies, s.st1, s.st2) = (1, 0, 0);
            }
        }
    }
    fn entries(&self, d: &Disc) -> Vec<u8> {
        (0..self.directory).flat_map(|b| self.read(d, b)).collect()
    }
    fn store(&self, d: &mut Disc, e: &[u8]) {
        for (b, x) in e.chunks(self.block).enumerate() {
            self.write(d, b, x);
        }
        d.writes += 1;
    }
    fn numbers(&self, e: &[u8]) -> Vec<usize> {
        let l: Vec<usize> = if self.wide() { e[16..32].chunks(2).map(|w| word(w, 0) as usize).collect() } else { e[16..32].iter().map(|b| *b as usize).collect() };
        l.into_iter().filter(|b| *b != 0 && *b < self.blocks).collect()
    }
}
fn entry_name(e: &[u8]) -> String {
    let t = |b: &[u8]| b.iter().map(|c| (c & 0x7F) as char).collect::<String>().trim_end().to_string();
    let (n, x) = (t(&e[1..9]), t(&e[9..12]));
    if x.is_empty() { n } else { format!("{n}.{x}") }
}
/// A name as a directory has it: eight letters and three.
fn to_entry_name(n: &str) -> Result<[u8; 11], String> {
    let u = n.trim().to_uppercase();
    let (a, b) = u.split_once('.').unwrap_or((&u, ""));
    if a.is_empty() || a.len() > 8 || b.len() > 3 || !a.bytes().chain(b.bytes()).all(|c| c.is_ascii_graphic() && !b"<>.,;:=?*[]()|\\/".contains(&c)) {
        return Err(format!("“{n}” isn’t a name +3DOS can have: up to eight letters or digits, and three more after a full stop."));
    }
    let mut out = [b' '; 11];
    out[..a.len()].copy_from_slice(a.as_bytes());
    out[8..8 + b.len()].copy_from_slice(b.as_bytes());
    Ok(out)
}
/// +3DOS's 128 bytes at the front.
fn header(d: &[u8]) -> Option<(Kind, usize)> {
    (d.len() >= 128 && d.starts_with(b"PLUS3DOS\x1A") && d[..127].iter().fold(0u8, |a, b| a.wrapping_add(*b)) == d[127]).then(|| (Kind { kind: d[15], first: word(d, 18), second: word(d, 20) }, word(d, 16) as usize))
}
pub fn with_header(k: Kind, d: &[u8]) -> Vec<u8> {
    let mut h = b"PLUS3DOS\x1A\x01\x00".to_vec();
    h.extend((d.len() as u32 + 128).to_le_bytes());
    h.push(k.kind);
    h.extend((d.len() as u16).to_le_bytes());
    h.extend(k.first.to_le_bytes());
    h.extend(k.second.to_le_bytes());
    h.resize(127, 0);
    h.push(h.iter().fold(0u8, |a, b| a.wrapping_add(*b)));
    h.extend(d);
    h
}

pub fn cpm_list(d: &Disc) -> Option<(Vec<Entry>, usize)> {
    let l = layout(d)?;
    let e = l.entries(d);
    let mut used = l.directory;
    let mut out: Vec<Entry> = vec![];
    for x in e.chunks(32).filter(|x| x[0] < 16) {
        used += l.numbers(x).len();
        let name = entry_name(x);
        // (Each entry's extent, so the last says how long the file is.)
        let end = (x[12] as usize & 31 | (x[14] as usize) << 5) * 16384 + x[15] as usize * 128;
        match out.iter_mut().find(|o| o.name == name) {
            Some(o) => o.size = o.size.max(end),
            None => out.push(Entry { name, size: end, kind: None, note: if x[9] & 0x80 != 0 { "Read only".into() } else { String::new() } }),
        }
    }
    for o in &mut out {
        if let Some((k, n)) = cpm_read(d, &o.name).ok().and_then(|d| header(&d)) {
            (o.kind, o.size) = (Some(k), n);
        }
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    Some((out, l.blocks.saturating_sub(used) * l.block))
}
/// The file as it is on the disc, with its header if it has one.
pub fn cpm_read(d: &Disc, name: &str) -> Result<Vec<u8>, String> {
    let l = layout(d).ok_or("That disc isn’t one +3DOS can read.")?;
    let e = l.entries(d);
    let mut parts: Vec<&[u8]> = e.chunks(32).filter(|x| x[0] < 16 && entry_name(x).eq_ignore_ascii_case(name)).collect();
    if parts.is_empty() {
        return Err(format!("There’s no “{name}” on the disc."));
    }
    parts.sort_by_key(|x| (x[14], x[12]));
    let mut out = vec![];
    let mut end = 0;
    for x in parts {
        for b in l.numbers(x) {
            out.extend(l.read(d, b));
        }
        end = (x[12] as usize & 31 | (x[14] as usize) << 5) * 16384 + x[15] as usize * 128;
    }
    out.truncate(end);
    if header(&out).is_some() {
        out.truncate(u32::from_le_bytes(out[11..15].try_into().unwrap()) as usize);
    }
    Ok(out)
}
/// Without its header, and what that said.
pub fn cpm_extract(d: &Disc, name: &str) -> Result<(Vec<u8>, Option<Kind>), String> {
    let x = cpm_read(d, name)?;
    Ok(match header(&x) {
        Some((k, n)) => (x[128..(128 + n).min(x.len())].to_vec(), Some(k)),
        None => (x, None),
    })
}
pub fn cpm_delete(d: &mut Disc, name: &str) -> Result<(), String> {
    let l = layout(d).ok_or("That disc isn’t one +3DOS can read.")?;
    let mut e = l.entries(d);
    let mut any = false;
    for x in e.chunks_mut(32).filter(|x| x[0] < 16 && entry_name(x).eq_ignore_ascii_case(name)) {
        x[0] = 0xE5;
        any = true;
    }
    if !any {
        return Err(format!("There’s no “{name}” on the disc."));
    }
    l.store(d, &e);
    Ok(())
}
pub fn cpm_rename(d: &mut Disc, from: &str, to: &str) -> Result<(), String> {
    let l = layout(d).ok_or("That disc isn’t one +3DOS can read.")?;
    let n = to_entry_name(to)?;
    let mut e = l.entries(d);
    if e.chunks(32).any(|x| x[0] < 16 && entry_name(x).eq_ignore_ascii_case(to)) && !from.eq_ignore_ascii_case(to) {
        return Err(format!("There’s already a “{to}” on the disc."));
    }
    let mut any = false;
    for x in e.chunks_mut(32).filter(|x| x[0] < 16 && entry_name(x).eq_ignore_ascii_case(from)) {
        x[1..12].copy_from_slice(&n);
        any = true;
    }
    if !any {
        return Err(format!("There’s no “{from}” on the disc."));
    }
    l.store(d, &e);
    Ok(())
}
pub fn cpm_write(d: &mut Disc, name: &str, data: &[u8]) -> Result<(), String> {
    let l = layout(d).ok_or("That disc isn’t one +3DOS can read.")?;
    let n = to_entry_name(name)?;
    let _ = cpm_delete(d, name);
    let mut e = l.entries(d);
    let mut used = vec![false; l.blocks];
    used[..l.directory].fill(true);
    for x in e.chunks(32).filter(|x| x[0] < 16) {
        for b in l.numbers(x) {
            used[b] = true;
        }
    }
    let need = data.len().div_ceil(l.block);
    let free: Vec<usize> = (0..l.blocks).filter(|b| !used[*b]).take(need).collect();
    let per = if l.wide() { 8 } else { 16 };
    let slots: Vec<usize> = (0..e.len() / 32).filter(|i| e[i * 32] == 0xE5).take(need.div_ceil(per).max(1)).collect();
    if free.len() < need || slots.len() < need.div_ceil(per).max(1) {
        return Err("There’s no room for that on the disc.".into());
    }
    for (b, part) in free.iter().zip(data.chunks(l.block)) {
        let mut p = part.to_vec();
        p.resize(l.block, 0x1A);
        l.write(d, *b, &p);
    }
    for (i, slot) in slots.iter().enumerate() {
        let x = &mut e[slot * 32..][..32];
        x.fill(0);
        x[1..12].copy_from_slice(&n);
        // An entry has 128 records for each 16K it reaches; its number's that of the last.
        let bytes = (data.len() - (i * per * l.block).min(data.len())).min(per * l.block);
        let (before, records) = (i * per * l.block / 16384, bytes.div_ceil(128));
        let last = records.saturating_sub(1) / 128;
        let extent = before + last;
        (x[12], x[14], x[15]) = ((extent & 31) as u8, (extent >> 5) as u8, (records - last * 128) as u8);
        for (k, b) in free[(i * per).min(need)..((i + 1) * per).min(need)].iter().enumerate() {
            if l.wide() {
                x[16 + k * 2..18 + k * 2].copy_from_slice(&(*b as u16).to_le_bytes());
            } else {
                x[16 + k] = *b as u8;
            }
        }
    }
    l.store(d, &e);
    Ok(())
}

// MARK: The +D and DISCiPLE

fn mgt_sector(d: &Disc, t: u8, s: u8) -> Option<&Sector> {
    d.track(t as usize & 0x7F, (t >> 7) as usize)?.sectors.iter().find(|x| x.id[2] == s)
}
pub fn mgt_list(d: &Disc) -> Vec<Entry> {
    mgt_entries(d).into_iter().map(|(e, _)| Entry { name: e.0, size: e.1, kind: e.2, note: e.3.into() }).collect()
}
type MgtEntry = (String, usize, Option<Kind>, &'static str);
fn mgt_entries(d: &Disc) -> Vec<(MgtEntry, [u8; 256])> {
    let mut out = vec![];
    for t in 0..4 {
        for s in 1..=10 {
            let Some(x) = mgt_sector(d, t, s) else { continue };
            for e in x.data.chunks_exact(256).filter(|e| e[0] & 0x3F != 0) {
                let name = e[1..11].iter().map(|c| crate::zxbasic::character(*c)).collect::<String>().trim_end().to_string();
                let sectors = (e[11] as usize) << 8 | e[12] as usize;
                let k = Kind { kind: e[211], first: if e[211] == 0 { word(e, 218) } else { word(e, 214) }, second: word(e, 216) };
                let (kind, size, note) = match e[0] & 0x3F {
                    1..=4 => (Some(k), word(e, 212) as usize, ""),
                    5 => (None, 49152, "48K snapshot"),
                    9 => (None, 131072, "128K snapshot"),
                    7 => (Some(k), 6912, "Screen"),
                    6 => (None, sectors * 510, "Microdrive file"),
                    _ => (None, sectors * 510, "Other"),
                };
                out.push(((name, size, kind, note), e.try_into().unwrap()));
            }
        }
    }
    out
}
pub fn mgt_extract(d: &Disc, name: &str) -> Result<(Vec<u8>, Option<Kind>), String> {
    let (e, x) = mgt_entries(d).into_iter().find(|e| e.0.0.eq_ignore_ascii_case(name)).ok_or(format!("There’s no “{name}” on the disc."))?;
    let (mut t, mut s) = (x[13], x[14]);
    let mut out = vec![];
    // Each sector's last two bytes say where the next is.
    for _ in 0..1600 {
        let Some(b) = mgt_sector(d, t, s) else { break };
        out.extend(&b.data[..510]);
        (t, s) = (b.data[510], b.data[511]);
        if (t, s) == (0, 0) {
            break;
        }
    }
    if e.2.is_some() && out.len() > 9 {
        out.drain(..9);
    }
    out.truncate(e.1);
    Ok((out, e.2))
}

/// Formatted, as each system does it.
pub fn blank_plus3() -> Disc {
    let track = |t: u8| Track { gap: 0x2A, filler: 0xE5, sectors: [1, 6, 2, 7, 3, 8, 4, 9, 5].iter().map(|n| Sector { id: [t, 0, *n, 2], data: vec![0xE5; 512], copies: 1, ..Sector::default() }).collect() };
    let mut d = Disc { sides: 1, tracks: (0..40).map(track).collect(), protected: false, writes: 0 };
    // What the disc's like: one side, 40 tracks of 9 sectors, one kept back, 1K blocks and two for the directory.
    let b = d.tracks[0].sectors.iter_mut().find(|s| s.id[2] == 1).unwrap();
    b.data[..16].copy_from_slice(&[0, 0, 40, 9, 2, 1, 3, 2, 0x2A, 0x52, 0, 0, 0, 0, 0, 0]);
    d
}
pub fn blank_mgt() -> Disc {
    super::wd::plain(&[0; 819_200], 10, 512, 1, 2, false)
}
pub fn blank_trd() -> Disc {
    let mut d = vec![0; 655_360];
    // Its ninth sector: where there's room, 80 tracks of two sides, and that it's TR-DOS's.
    let i = &mut d[8 * 256..9 * 256];
    (i[0xE1], i[0xE2], i[0xE3], i[0xE4]) = (0, 1, 0x16, 0);
    i[0xE5..0xE7].copy_from_slice(&2544u16.to_le_bytes());
    i[0xE7] = 0x10;
    i[0xEA..0xF3].fill(b' ');
    i[0xF5..0xFD].copy_from_slice(b"Blank   ");
    super::wd::plain(&d, 16, 256, 1, 2, false)
}
/// SCL: TR-DOS's files, without a disc.
pub fn scl(d: &[u8]) -> Result<Disc, String> {
    if !d.starts_with(b"SINCLAIR") || d.len() < 9 {
        return Err("That isn’t an SCL file.".into());
    }
    let n = d[8] as usize;
    let mut image = vec![0u8; 655_360];
    let (mut at, mut sector) = (9 + n * 14, 16usize);
    for i in 0..n {
        let e = d.get(9 + i * 14..23 + i * 14).ok_or("That SCL file’s damaged.")?;
        let size = e[13] as usize;
        let x = d.get(at..at + size * 256).ok_or("That SCL file’s damaged.")?;
        if sector + size > 2560 || i >= 128 {
            return Err("There’s more in that SCL than fits on a disc.".into());
        }
        image[sector * 256..][..size * 256].copy_from_slice(x);
        image[i * 16..][..14].copy_from_slice(e);
        (image[i * 16 + 14], image[i * 16 + 15]) = ((sector % 16) as u8, (sector / 16) as u8);
        at += size * 256;
        sector += size;
    }
    let i = &mut image[8 * 256..9 * 256];
    (i[0xE1], i[0xE2], i[0xE3], i[0xE4]) = ((sector % 16) as u8, (sector / 16) as u8, 0x16, n as u8);
    i[0xE5..0xE7].copy_from_slice(&((2560 - sector) as u16).to_le_bytes());
    i[0xE7] = 0x10;
    i[0xEA..0xF3].fill(b' ');
    i[0xF5..0xFD].copy_from_slice(b"SCL     ");
    Ok(super::wd::plain(&image, 16, 256, 1, 2, false))
}
pub fn trd_list(d: &Disc) -> Vec<Entry> {
    let mut out = vec![];
    for s in 1..=8 {
        let Some(x) = d.track(0, 0).and_then(|t| t.sectors.iter().find(|x| x.id[2] == s)) else { break };
        for e in x.data.chunks_exact(16) {
            match e[0] {
                0 => return out,
                1 => continue,
                _ => {}
            }
            let name = e[..8].iter().map(|c| crate::zxbasic::character(*c)).collect::<String>().trim_end().to_string();
            let kind = match e[8] {
                b'B' => Some(Kind { kind: 0, first: 32768, second: word(e, 11) }),
                b'C' => Some(Kind { kind: 3, first: word(e, 9), second: 0 }),
                _ => None,
            };
            out.push(Entry { name: format!("{name}.{}", e[8] as char), size: word(e, 11) as usize, kind, note: String::new() });
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn a_plus3_disc_keeps_files() {
        let mut d = blank_plus3();
        let (_, room) = cpm_list(&d).unwrap();
        assert_eq!(room, 173 * 1024);
        let big: Vec<u8> = (0..40_000u32).map(|v| (v * 13 >> 3) as u8).collect();
        cpm_write(&mut d, "big.bin", &with_header(Kind { kind: 3, first: 32768, second: 0 }, &big)).unwrap();
        cpm_write(&mut d, "small", b"plain").unwrap();
        cpm_rename(&mut d, "SMALL", "tiny.txt").unwrap();
        let d = Disc::open(&d.save()).unwrap();
        let (l, _) = cpm_list(&d).unwrap();
        assert_eq!(l.iter().map(|e| (e.name.as_str(), e.size)).collect::<Vec<_>>(), [("BIG.BIN", 40_000), ("TINY.TXT", 128)]);
        let (b, k) = cpm_extract(&d, "big.bin").unwrap();
        assert!(b == big && k.unwrap().first == 32768);
    }
}
