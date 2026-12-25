//! Microdrives: the tape going round in each, a byte at a time, and the files QDOS puts on it.

use crate::state::{State, Sync};
use crate::sync_fields;
use serde_json::{json, Value};
use std::sync::Arc;

/// Bytes round the loop: at 40 µs each, eight seconds.
const SLOT: usize = 784;
const CELLS: usize = 255 * SLOT;
/// Where the ends of the tape are joined, which nothing can be recorded on. FORMAT
/// looks for it: a cartridge with no bad sectors at all isn't one it believes in.
const JOIN: usize = CELLS - 110;
/// A byte's time in the 68008's clocks.
const BYTE: u64 = 300;
/// Something was recorded in a cell, rather than it having been erased.
const ON: u16 = 0x100;

/// A sector in a .mdv file, and where things are in it: preamble, header, preamble, block's header, preamble, data, and a tail that's only there from formatting.
const SECTOR: usize = 686;
pub const IMAGE: usize = 255 * SECTOR;
const HEADER: usize = 12;
const BLOCK: usize = 40;
const DATA: usize = 52;
const TAIL: usize = 566;

/// What the map says of sectors that aren't a file's.
const FREE: u8 = 0xFD;
const MAP: u8 = 0xF8;

/// Preambles: ten zeros (or six) and two FFs.
const SYNC: [u8; 12] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0xFF, 0xFF];

fn sum(d: &[u8]) -> [u8; 2] {
    d.iter().fold(0x0F0Fu16, |s, b| s.wrapping_add(*b as u16)).to_le_bytes()
}

#[derive(Clone)]
pub struct Cartridge {
    tape: Vec<u16>,
    pub protected: bool,
    pub writes: u64,
    /// The file it came from, as long as nothing's changed it.
    file: Option<Arc<Vec<u8>>>,
}

impl Cartridge {
    pub fn is(d: &[u8]) -> bool {
        d.len() == IMAGE && d.chunks(SECTOR).any(|s| s[HEADER] == 0xFF && s[..HEADER] == SYNC)
    }
    pub fn open(d: &[u8]) -> Result<Cartridge, String> {
        if !Cartridge::is(d) {
            return Err("That isn’t a Microdrive cartridge’s file.".into());
        }
        let mut c = Cartridge { tape: vec![0; CELLS], protected: false, writes: 0, file: Some(Arc::new(d.to_vec())) };
        for (s, t) in d.chunks(SECTOR).zip(c.tape.chunks_mut(SLOT)) {
            if s[HEADER] != 0xFF {
                continue;
            }
            let mut put = |at: usize, d: &[u8]| t[at..at + d.len()].iter_mut().zip(d).for_each(|(c, b)| *c = *b as u16 | ON);
            put(0, &SYNC);
            put(12, &s[HEADER..HEADER + 16]);
            // (A gap of 2.8 ms, as FORMAT leaves.)
            put(98, &SYNC);
            put(110, &s[BLOCK..BLOCK + 4]);
            put(114, &SYNC[4..]);
            put(122, &s[DATA..DATA + 514]);
        }
        Ok(c)
    }
    /// One that's been through FORMAT, with nothing on it.
    pub fn blank(name: &str, random: u16) -> Cartridge {
        Cartridge::open(&format(name, random)).unwrap()
    }

    /// The .mdv file for what's on the tape now.
    pub fn image(&self) -> Vec<u8> {
        if let Some(f) = &self.file {
            return f.to_vec();
        }
        let mut out = vec![0; IMAGE];
        // From a blank bit before the start, so nothing's cut in two.
        let from = (0..CELLS).rev().find(|i| self.tape[*i] & ON == 0).unwrap_or(0);
        let (mut at, mut slot) = (from, None);
        let mut next = 0;
        while at < from + CELLS {
            let mut run: Vec<u8> = vec![];
            while at < from + CELLS && self.tape[at % CELLS] & ON != 0 {
                run.push(self.tape[at % CELLS] as u8);
                at += 1;
            }
            at += 1;
            let find = |d: &[u8]| d.windows(3).position(|w| w == [0, 0xFF, 0xFF]).map(|i| i + 3);
            let Some(body) = find(&run).map(|i| &run[i..]) else { continue };
            if body.len() >= 16 && body[0] == 0xFF && sum(&body[..14]) == body[14..16] {
                if next == 255 {
                    break;
                }
                let s = &mut out[next * SECTOR..][..SECTOR];
                s[..HEADER].copy_from_slice(&SYNC);
                s[HEADER..HEADER + 16].copy_from_slice(&body[..16]);
                (slot, next) = (Some(next), next + 1);
            } else if let (Some(n), true) = (slot, body.len() > 4) {
                let Some(d) = find(&body[4..]).map(|i| &body[4 + i..]).filter(|d| d.len() >= 514) else { continue };
                let s = &mut out[n * SECTOR..][..SECTOR];
                s[28..BLOCK].copy_from_slice(&SYNC);
                s[BLOCK..BLOCK + 4].copy_from_slice(&body[..4]);
                s[44..DATA].copy_from_slice(&SYNC[4..]);
                s[DATA..TAIL].copy_from_slice(&d[..514]);
            }
        }
        out
    }
    /// Does something to the files on it, as `Files` has them.
    pub fn change<T>(&mut self, f: impl FnOnce(&mut Files) -> Result<T, String>) -> Result<T, String> {
        let mut files = Files::open(self.image())?;
        let v = f(&mut files)?;
        let c = Cartridge::open(&files.image)?;
        (self.tape, self.file) = (c.tape, c.file);
        self.writes += 1;
        Ok(v)
    }
}

// MARK: The drives

#[derive(Default, Clone)]
pub struct Drive {
    pub cartridge: Option<Arc<Cartridge>>,
    at: u32,
}

/// What the head's making of the bytes that pass.
#[derive(Clone, Copy, PartialEq, Default)]
enum Head {
    /// Waiting for a zero; for two FFs after it; and then passing bytes on.
    #[default]
    Lost,
    Zeros,
    Half,
    Synced,
}

pub struct Microdrives {
    pub drives: [Drive; 8],
    /// A bit for each drive that's been selected, as they're strung together.
    pub selected: u8,
    /// The next byte's time: u64::MAX with the motors off.
    pub next: u64,
    /// The last byte read, and whether it's still wanted.
    pub byte: u8,
    pub ready: bool,
    /// Nothing's coming off the tape.
    pub gap: bool,
    quiet: u8,
    head: Head,
    wrote: bool,
}
impl Default for Microdrives {
    fn default() -> Self {
        Microdrives { drives: Default::default(), selected: 0, next: u64::MAX, byte: 0, ready: false, gap: true, quiet: 255, head: Head::Lost, wrote: false }
    }
}
impl Sync for Microdrives {
    fn sync(&mut self, s: &mut State) {
        for d in &mut self.drives {
            d.at.sync(s);
            if d.at as usize >= CELLS {
                s.fail();
                d.at = 0;
            }
        }
        let mut h = self.head as u8;
        let mut r = Rest { selected: self.selected, next: self.next, byte: self.byte, ready: self.ready, gap: self.gap, quiet: self.quiet, wrote: self.wrote };
        h.sync(s);
        r.sync(s);
        self.head = [Head::Lost, Head::Zeros, Head::Half, Head::Synced][h as usize & 3];
        (self.selected, self.next, self.byte, self.ready, self.gap, self.quiet, self.wrote) = (r.selected, r.next, r.byte, r.ready, r.gap, r.quiet, r.wrote);
    }
}
struct Rest {
    selected: u8,
    next: u64,
    byte: u8,
    ready: bool,
    gap: bool,
    quiet: u8,
    wrote: bool,
}
sync_fields!(Rest { selected, next, byte, ready, gap, quiet, wrote });

/// Bits of the control register.
const SELECT: u8 = 1;
const CLOCK: u8 = 2;
pub const WRITE: u8 = 4;
const ERASE: u8 = 8;

impl Microdrives {
    pub fn running(&self) -> bool {
        self.selected != 0
    }
    /// The drive that's going: with more than one, the first's what's heard.
    pub fn current(&self) -> Option<usize> {
        (self.selected != 0).then(|| self.selected.trailing_zeros() as usize)
    }
    pub fn protected(&self) -> bool {
        self.current().and_then(|d| self.drives[d].cartridge.as_ref()).is_some_and(|c| c.protected)
    }
    pub fn deselect(&mut self) {
        (self.selected, self.next, self.gap, self.ready, self.quiet) = (0, u64::MAX, true, false, 255);
    }

    pub fn control(&mut self, was: u8, v: u8, now: u64) {
        if was & CLOCK != 0 && v & CLOCK == 0 {
            let on = self.selected;
            self.selected = self.selected << 1 | v & SELECT;
            if self.selected == 0 {
                self.deselect();
            } else if on == 0 {
                self.next = now + BYTE;
            }
        }
        if was & WRITE != 0 && v & WRITE == 0 && std::mem::take(&mut self.wrote) {
            if let Some(c) = self.current().and_then(|d| self.drives[d].cartridge.as_mut()) {
                Arc::make_mut(c).writes += 1;
            }
        }
        // Any write starts it looking for a preamble again.
        self.head = Head::Lost;
        self.ready = false;
    }

    /// The tape moves on a byte. `out` is one waiting to be written; true if it's taken.
    pub fn cell(&mut self, control: u8, out: Option<u8>) -> bool {
        self.next += BYTE;
        let Some(n) = self.current() else { return false };
        for d in 0..8 {
            if self.selected >> d & 1 != 0 {
                self.drives[d].at = (self.drives[d].at + 1) % CELLS as u32;
            }
        }
        let d = &mut self.drives[n];
        let Some(c) = &mut d.cartridge else {
            self.gap = true;
            return control & WRITE != 0 && out.is_some();
        };
        if control & (WRITE | ERASE) != 0 {
            (self.gap, self.ready, self.quiet) = (true, false, 255);
            let writing = control & WRITE != 0;
            let v = if writing { out.map_or(0, |b| b as u16 | ON) } else { 0 };
            if !c.protected && (d.at as usize) < JOIN && c.tape[d.at as usize] != v {
                let c = Arc::make_mut(c);
                c.tape[d.at as usize] = v;
                c.file = None;
                self.wrote |= writing;
            }
            return writing && out.is_some();
        }
        let v = c.tape[d.at as usize];
        if v & ON == 0 {
            self.quiet = self.quiet.saturating_add(1);
            if self.quiet >= 8 {
                self.gap = true;
            }
            self.head = Head::Lost;
            return false;
        }
        (self.gap, self.quiet) = (false, 0);
        self.head = match (self.head, v as u8) {
            (Head::Synced, b) => {
                (self.byte, self.ready) = (b, true);
                Head::Synced
            }
            (_, 0) => Head::Zeros,
            (Head::Zeros, 0xFF) => Head::Half,
            (Head::Half, 0xFF) => Head::Synced,
            _ => Head::Lost,
        };
        false
    }
}

// MARK: Files

/// A freshly formatted cartridge.
fn format(name: &str, random: u16) -> Vec<u8> {
    let mut d = vec![0; IMAGE];
    let mut title = [b' '; 10];
    title.iter_mut().zip(name.chars()).for_each(|(t, c)| *t = super::screen::byte(c));
    // (A real one always loses a few sectors where the tape's joined and where formatting ends.)
    const GOOD: usize = 252;
    for (i, s) in d.chunks_mut(SECTOR).enumerate() {
        if i > GOOD {
            break;
        }
        let number = GOOD - i;
        s[..12].copy_from_slice(&SYNC);
        (s[12], s[13]) = (0xFF, number as u8);
        s[14..24].copy_from_slice(&title);
        s[24..26].copy_from_slice(&random.to_be_bytes());
        s[28..40].copy_from_slice(&SYNC);
        s[40] = FREE;
        s[44..52].copy_from_slice(&SYNC[4..]);
        for p in s[52..564].chunks_mut(2) {
            p.copy_from_slice(&[0xAA, 0x55]);
        }
        seal(s);
    }
    let directory = GOOD - 8;
    let slot = |n: usize| (GOOD - n) * SECTOR;
    let map = &mut d[slot(0)..][..SECTOR];
    map[BLOCK] = MAP;
    for n in 0..256 {
        let e = if n == 0 { MAP } else if n == directory { 0 } else if n <= GOOD { FREE } else { 0xFF };
        (map[DATA + 2 * n], map[DATA + 2 * n + 1]) = (e, 0);
    }
    map[DATA + 510..DATA + 512].copy_from_slice(&(directory as u16 * 2).to_be_bytes());
    seal(map);
    let s = &mut d[slot(directory)..][..SECTOR];
    s[BLOCK] = 0;
    s[DATA..DATA + 512].fill(0);
    s[DATA + 3] = 64;
    seal(s);
    d
}
/// Works out a sector's checksums.
fn seal(s: &mut [u8]) {
    for (from, to) in [(HEADER, 26), (BLOCK, 42), (DATA, 564)] {
        let c = sum(&s[from..to]);
        s[to..to + 2].copy_from_slice(&c);
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Entry {
    /// Which file it is: where it is in the directory.
    pub number: usize,
    pub name: String,
    /// Its bytes, less the header.
    pub size: usize,
    /// 0 data, 1 a program, 2 relocatable code.
    pub kind: u8,
    /// How much room a program wants for its data.
    pub space: u32,
    /// Seconds since 1961.
    pub updated: u32,
}
impl Entry {
    fn read(number: usize, d: &[u8]) -> Option<Entry> {
        let long = |i: usize| u32::from_be_bytes([d[i], d[i + 1], d[i + 2], d[i + 3]]);
        let n = u16::from_be_bytes([d[14], d[15]]) as usize;
        (long(0) >= 64 && (1..=36).contains(&n)).then(|| Entry {
            number, name: d[16..16 + n].iter().map(|b| super::screen::character(*b)).collect(), size: long(0) as usize - 64, kind: d[5], space: long(6), updated: long(52),
        })
    }
    fn bytes(&self) -> [u8; 64] {
        let mut d = [0; 64];
        d[..4].copy_from_slice(&(self.size as u32 + 64).to_be_bytes());
        d[5] = self.kind;
        d[6..10].copy_from_slice(&self.space.to_be_bytes());
        let n: Vec<u8> = self.name.chars().map(super::screen::byte).take(36).collect();
        d[15] = n.len() as u8;
        d[16..16 + n.len()].copy_from_slice(&n);
        d[52..56].copy_from_slice(&self.updated.to_be_bytes());
        d
    }
}

/// The files in a .mdv file.
pub struct Files {
    pub image: Vec<u8>,
    /// Which slot each numbered sector's in.
    slots: [Option<u8>; 256],
}
impl Files {
    pub fn open(image: Vec<u8>) -> Result<Files, String> {
        let mut slots = [None; 256];
        for (i, s) in image.chunks(SECTOR).enumerate() {
            if s[HEADER] == 0xFF && slots[s[HEADER + 1] as usize].is_none() {
                slots[s[HEADER + 1] as usize] = Some(i as u8);
            }
        }
        if slots[0].is_none() {
            return Err("That cartridge isn’t formatted.".into());
        }
        Ok(Files { image, slots })
    }
    fn sector(&self, n: usize) -> Option<&[u8]> {
        self.slots[n].map(|s| &self.image[s as usize * SECTOR + DATA..][..512])
    }
    fn write(&mut self, n: usize, header: [u8; 2], d: &[u8]) {
        let Some(s) = self.slots[n] else { return };
        let s = &mut self.image[s as usize * SECTOR..][..SECTOR];
        s[28..BLOCK].copy_from_slice(&SYNC);
        s[BLOCK..BLOCK + 2].copy_from_slice(&header);
        s[44..DATA].copy_from_slice(&SYNC[4..]);
        s[DATA..DATA + 512].fill(0);
        s[DATA..DATA + d.len()].copy_from_slice(d);
        seal(s);
    }
    pub fn title(&self) -> String {
        let s = self.slots[0].unwrap() as usize * SECTOR;
        self.image[s + 14..s + 24].iter().map(|b| super::screen::character(*b)).collect::<String>().trim_end().into()
    }
    fn map(&self) -> Vec<u8> {
        self.sector(0).unwrap().to_vec()
    }
    fn save_map(&mut self, m: &[u8]) {
        self.write(0, [MAP, 0], m);
    }
    /// Sectors free, and all there are.
    pub fn space(&self) -> (usize, usize) {
        let m = self.map();
        let l = m.chunks(2).take(255);
        (l.clone().filter(|e| e[0] == FREE).count(), l.filter(|e| e[0] < 0xFE).count())
    }
    /// A file's bytes, header and all, by its number.
    fn bytes(&self, file: usize) -> Vec<u8> {
        let m = self.map();
        let find = |block: usize| (0..255).find(|n| m[2 * n] as usize == file && m[2 * n + 1] as usize == block);
        let mut out = vec![];
        for b in 0..255 {
            let Some(s) = find(b).and_then(|n| self.sector(n)) else { break };
            out.extend_from_slice(s);
        }
        let n = out.get(..4).map_or(0, |b| u32::from_be_bytes([b[0], b[1], b[2], b[3]])) as usize;
        out.truncate(n);
        out
    }
    pub fn list(&self) -> Vec<Entry> {
        self.bytes(0).chunks_exact(64).enumerate().skip(1).filter_map(|(i, d)| Entry::read(i, d)).collect()
    }
    pub fn find(&self, name: &str) -> Result<Entry, String> {
        self.list().into_iter().find(|e| e.name.eq_ignore_ascii_case(name)).ok_or_else(|| format!("There’s no “{name}” on the cartridge."))
    }
    pub fn read(&self, e: &Entry) -> Vec<u8> {
        let d = self.bytes(e.number);
        d.get(64..).unwrap_or(&[]).to_vec()
    }
    fn free(&mut self, file: usize) {
        let mut m = self.map();
        for e in m.chunks_mut(2).take(255).filter(|e| e[0] as usize == file) {
            e.copy_from_slice(&[FREE, 0]);
        }
        self.save_map(&m);
    }
    /// Writes a whole file, by number.
    fn put(&mut self, file: usize, d: &[u8]) -> Result<(), String> {
        let mut m = self.map();
        let mut last = u16::from_be_bytes([m[510], m[511]]) as usize / 2;
        let top = (0..255).rev().find(|n| m[2 * n] < 0xFE).unwrap_or(0);
        for (b, part) in d.chunks(512).enumerate() {
            let had = (0..255).find(|n| m[2 * n] as usize == file && m[2 * n + 1] as usize == b);
            // As QDOS does it: some way on from the last, so there's time between them.
            let mut n = if last > 13 { last - 13 } else { (last + top + 1).saturating_sub(13).min(top) };
            let n = match had {
                Some(n) => n,
                None => {
                    let mut tries = 0;
                    while m[2 * n] != FREE {
                        n = if n == 0 { top } else { n - 1 };
                        tries += 1;
                        if tries > 256 {
                            return Err("The cartridge is full.".into());
                        }
                    }
                    n
                }
            };
            (m[2 * n], m[2 * n + 1]) = (file as u8, b as u8);
            self.write(n, [file as u8, b as u8], part);
            last = n;
        }
        m[510..512].copy_from_slice(&(last as u16 * 2).to_be_bytes());
        self.save_map(&m);
        Ok(())
    }
    fn set_entry(&mut self, number: usize, e: &[u8; 64]) -> Result<(), String> {
        let mut d = self.bytes(0);
        if d.len() < 64 * (number + 1) {
            d.resize(64 * (number + 1), 0);
            let n = (d.len() as u32).to_be_bytes();
            d[..4].copy_from_slice(&n);
        }
        d[64 * number..][..64].copy_from_slice(e);
        self.put(0, &d)
    }
    pub fn add(&mut self, name: &str, d: &[u8], kind: u8, space: u32, updated: u32) -> Result<(), String> {
        let name: String = name.chars().take(36).collect();
        if name.is_empty() {
            return Err("It needs a name.".into());
        }
        let old = self.find(&name).ok();
        let had = old.as_ref().map_or(0, |e| (e.size + 64).div_ceil(512));
        let room = (self.space().0 + had) * 512;
        // (The directory might need another sector.)
        if d.len() + 64 + 512 > room {
            return Err(format!("“{name}” doesn’t fit: it’s {}K, and the cartridge has {}K free.", d.len().div_ceil(1024), room / 1024));
        }
        if let Some(e) = &old {
            self.free(e.number);
        }
        let dir = self.bytes(0);
        let number = old.map(|e| e.number).or_else(|| dir.chunks_exact(64).enumerate().skip(1).find(|(i, d)| Entry::read(*i, d).is_none()).map(|(i, _)| i)).unwrap_or((dir.len() / 64).max(1));
        let e = Entry { number, name, size: d.len(), kind, space, updated }.bytes();
        self.put(number, &[&e, d].concat())?;
        self.set_entry(number, &e)
    }
    pub fn delete(&mut self, name: &str) -> Result<(), String> {
        let e = self.find(name)?;
        self.free(e.number);
        self.set_entry(e.number, &[0; 64])
    }
    pub fn rename(&mut self, name: &str, to: &str) -> Result<(), String> {
        let mut e = self.find(name)?;
        if to.is_empty() || to.chars().count() > 36 {
            return Err("A name’s 1 to 36 characters long.".into());
        }
        if self.find(to).is_ok_and(|o| o.number != e.number) {
            return Err(format!("There’s a “{to}” already."));
        }
        e.name = to.into();
        let h = e.bytes();
        let mut d = self.bytes(e.number);
        d[..64].copy_from_slice(&h);
        self.put(e.number, &d)?;
        self.set_entry(e.number, &h)
    }

    pub fn describe(&self) -> Value {
        let (free, all) = self.space();
        json!({
            "format": "Microdrive cartridge", "title": self.title(), "free": free / 2, "sectors": all, "freeSectors": free,
            "files": self.list().iter().map(|e| json!({"name": e.name, "size": e.size, "type": e.kind, "kind": self.kind(e), "dataSpace": if e.kind == 1 { json!(e.space) } else { Value::Null }, "updated": e.updated})).collect::<Vec<_>>(),
        })
    }
    fn kind(&self, e: &Entry) -> &'static str {
        match e.kind {
            1 => "Program",
            2 => "Relocatable code",
            _ => {
                let d = self.read(e);
                let n = d.iter().take_while(|b| b.is_ascii_digit()).count();
                let text = !d.is_empty() && d.iter().take(512).all(|b| matches!(b, 9 | 10 | 12 | 13 | 32..=0xBF));
                if text && (n > 0 && d.get(n) == Some(&b' ')) { "SuperBASIC" } else if text { "Text" } else { "Data" }
            }
        }
    }
}

/// A file from elsewhere: how QDOS is to see it. Programs often come with their data space after them, as "XTcc".
pub fn program(d: &[u8]) -> (u8, u32) {
    match d.len().checked_sub(8) {
        Some(n) if &d[n..n + 4] == b"XTcc" => (1, u32::from_be_bytes([d[n + 4], d[n + 5], d[n + 6], d[n + 7]])),
        _ => (0, 0),
    }
}

/// The files in a ZIP made on a QL, with the types and data spaces their extra fields keep.
pub fn zipped(d: &[u8]) -> Result<Vec<(String, Vec<u8>, u8, u32)>, String> {
    let files = crate::zip::files(d)?;
    let n = |at: usize, k: usize| d.get(at..at + k).map_or(0, |b| b.iter().rev().fold(0usize, |v, b| v << 8 | *b as usize));
    let mut headers = std::collections::HashMap::new();
    let end = (0..d.len().saturating_sub(21)).rev().take(70_000).find(|i| d[*i..].starts_with(b"PK\x05\x06")).unwrap_or(0);
    let mut at = n(end + 16, 4);
    while d.get(at..).is_some_and(|d| d.starts_with(b"PK\x01\x02")) {
        let (name, extra, comment) = (n(at + 28, 2), n(at + 30, 2), n(at + 32, 2));
        let title = String::from_utf8_lossy(d.get(at + 46..at + 46 + name).unwrap_or(&[])).into_owned();
        let mut x = at + 46 + name;
        while x + 4 <= at + 46 + name + extra {
            let size = n(x + 2, 2);
            // QDOS's is the file's 64-byte header, after some words to say so.
            if n(x, 2) == 0xFB4A && size >= 64 {
                if let Some(h) = d.get(x + 4 + size - 64..x + 4 + size) {
                    headers.insert(title.clone(), (h[5], u32::from_be_bytes([h[6], h[7], h[8], h[9]])));
                }
            }
            x += 4 + size;
        }
        at += 46 + name + extra + comment;
    }
    Ok(files.into_iter().map(|(name, d)| {
        let (kind, space) = headers.get(&name).copied().unwrap_or_else(|| program(&d));
        (name.replace(['/', '.'], "_"), d, kind, space)
    }).collect())
}
