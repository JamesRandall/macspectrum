//! Interface 1: Microdrives, the network and RS232.

use crate::sync_fields;
use std::sync::Arc;

pub const SECTOR: usize = 543;
const HEADER: usize = 15;
pub const SECTORS: usize = 254;

/// A cartridge: an MDR file.
#[derive(Clone, PartialEq)]
pub struct Cartridge {
    /// 543 bytes a sector: a header's 15, then a record's 528.
    pub data: Vec<u8>,
    pub protected: bool,
    pub writes: u64,
    /// Which halves of sectors have a preamble that can be found: all, once it's formatted.
    formatted: Vec<bool>,
}
impl Cartridge {
    pub fn open(d: &[u8]) -> Result<Cartridge, String> {
        let n = d.len() / SECTOR;
        if !(10..=SECTORS).contains(&n) || d.len() % SECTOR > 1 {
            return Err("That isn’t a Microdrive cartridge: an MDR’s 543 bytes for each sector.".into());
        }
        Ok(Cartridge { data: d[..n * SECTOR].to_vec(), protected: d.len() % SECTOR == 1 && d[n * SECTOR] != 0, writes: 0, formatted: vec![true; n * 2] })
    }
    pub fn save(&self) -> Vec<u8> {
        let mut d = self.data.clone();
        d.push(self.protected as u8);
        d
    }
    fn sum(d: &[u8]) -> u8 {
        d.iter().fold(0u32, |a, b| (a + *b as u32) % 255) as u8
    }
    /// Formatted, with nothing on it, as FORMAT leaves one.
    pub fn blank(name: &str) -> Cartridge {
        let mut c = Cartridge { data: vec![0; SECTORS * SECTOR], protected: false, writes: 0, formatted: vec![true; SECTORS * 2] };
        for (i, s) in c.data.chunks_mut(SECTOR).enumerate() {
            (s[0], s[1]) = (1, (SECTORS - i) as u8);
            Self::name(&mut s[4..14], name);
            s[14] = Self::sum(&s[..14]);
            s[29] = Self::sum(&s[15..29]);
            s[542] = Self::sum(&s[30..542]);
        }
        c
    }
    fn name(to: &mut [u8], n: &str) {
        to.fill(b' ');
        for (t, c) in to.iter_mut().zip(n.chars().filter_map(crate::zxbasic::code)) {
            *t = c;
        }
    }
    fn text(d: &[u8]) -> String {
        d.iter().map(|c| crate::zxbasic::character(*c)).collect::<String>().trim_end().into()
    }
    pub fn title(&self) -> String {
        self.data.chunks(SECTOR).find(|s| s[0] & 1 != 0).map_or(String::new(), |s| Self::text(&s[4..14]))
    }
    /// The records of files: which sector, the file's name, the record's number, how much is in it, and if it's the last.
    fn records(&self) -> impl Iterator<Item = (usize, String, u8, usize, bool)> + '_ {
        self.data.chunks(SECTOR).enumerate().filter_map(|(i, s)| {
            let n = u16::from_le_bytes([s[17], s[18]]) as usize;
            let used = s[15] & 2 != 0 || n == 512;
            (s[15] & 1 == 0 && used && n <= 512 && s[19..29].iter().any(|c| *c > 32)).then(|| (i, Self::text(&s[19..29]), s[16], n, s[15] & 2 != 0))
        })
    }
    pub fn free(&self) -> usize {
        self.data.chunks(SECTOR).filter(|s| s[15] & 2 == 0 && s[17] == 0 && s[18] == 0).count() * 512
    }
    /// Names and contents, in the order they were found.
    pub fn files(&self) -> Vec<(String, Vec<u8>)> {
        let mut out: Vec<(String, std::collections::BTreeMap<u8, Vec<u8>>)> = vec![];
        for (i, name, n, length, _) in self.records() {
            let d = self.data[i * SECTOR + 30..][..length].to_vec();
            match out.iter_mut().find(|f| f.0 == name) {
                Some(f) => _ = f.1.entry(n).or_insert(d),
                None => out.push((name, [(n, d)].into())),
            }
        }
        out.into_iter().map(|(n, r)| (n, r.into_values().flatten().collect())).collect()
    }
    pub fn delete(&mut self, name: &str) -> bool {
        let l: Vec<usize> = self.records().filter(|r| r.1.eq_ignore_ascii_case(name)).map(|r| r.0).collect();
        for i in &l {
            let s = &mut self.data[i * SECTOR..][..SECTOR];
            (s[15], s[17], s[18]) = (0, 0, 0);
            s[29] = Self::sum(&s[15..29]);
        }
        self.writes += !l.is_empty() as u64;
        !l.is_empty()
    }
    pub fn rename(&mut self, from: &str, to: &str) -> bool {
        let l: Vec<usize> = self.records().filter(|r| r.1.eq_ignore_ascii_case(from)).map(|r| r.0).collect();
        for i in &l {
            let s = &mut self.data[i * SECTOR..][..SECTOR];
            Self::name(&mut s[19..29], to);
            s[29] = Self::sum(&s[15..29]);
        }
        self.writes += !l.is_empty() as u64;
        !l.is_empty()
    }
    /// `d` begins with the 9 bytes that say what sort of file it is.
    pub fn add(&mut self, name: &str, d: &[u8]) -> Result<(), String> {
        self.delete(name);
        let parts: Vec<&[u8]> = if d.is_empty() { vec![d] } else { d.chunks(512).collect() };
        let free: Vec<usize> = self.data.chunks(SECTOR).enumerate().filter(|(_, s)| s[15] & 2 == 0 && s[17] == 0 && s[18] == 0).map(|s| s.0).collect();
        if parts.len() > free.len() || parts.len() > 255 {
            return Err("There’s no room for that on the cartridge.".into());
        }
        // Every other sector, so there's time to deal with one before the next.
        let order: Vec<usize> = free.iter().step_by(2).chain(free.iter().skip(1).step_by(2)).copied().collect();
        for (n, (p, i)) in parts.iter().zip(order).enumerate() {
            let s = &mut self.data[i * SECTOR..][..SECTOR];
            s[15] = if n + 1 == parts.len() { 6 } else { 4 };
            s[16] = n as u8;
            s[17..19].copy_from_slice(&(p.len() as u16).to_le_bytes());
            Self::name(&mut s[19..29], name);
            s[29] = Self::sum(&s[15..29]);
            s[30..542].fill(0);
            s[30..30 + p.len()].copy_from_slice(p);
            s[542] = Self::sum(&s[30..542]);
        }
        self.writes += 1;
        Ok(())
    }
}

#[derive(Default)]
pub struct Drive {
    pub cartridge: Option<Arc<Cartridge>>,
    pub motor: bool,
    head: usize,
    moved: usize,
    most: usize,
    preamble: u8,
    last: u8,
    gap: u8,
    sync: u8,
}
sync_fields!(Drive { motor, head, moved, most, preamble, last, gap, sync });
impl Drive {
    fn step(&mut self) {
        self.head += 1;
        if self.head >= self.cartridge.as_ref().map_or(0, |c| c.data.len()) {
            self.head = 0;
        }
    }
    /// On to where the next header or record starts.
    fn settle(&mut self) {
        let n = self.cartridge.as_ref().map_or(0, |c| c.data.len());
        if n == 0 {
            return;
        }
        self.head %= n;
        while !matches!(self.head % SECTOR, 0 | HEADER) {
            self.step();
        }
        self.moved = 0;
        self.most = if self.head % SECTOR == 0 { HEADER } else { SECTOR - HEADER };
    }
    fn half(&self) -> usize {
        self.head / SECTOR * 2 + (self.head % SECTOR != 0) as usize
    }
}

pub struct If1 {
    pub drives: [Drive; 8],
    data: bool,
    clock: bool,
    cts: bool,
    /// The CPU's to be held at its next look at the network until a byte starts.
    pub hold: bool,
    pub hold_until: u64,
    /// When the network last fell quiet since then: that's a byte starting.
    pub fell: u64,
    /// The network: what this puts on it, and what's on it.
    pub net_out: bool,
    pub net_in: bool,
    /// When there was last something on it.
    pub net_used: u64,
    pub used: u64,
    pub writing: u64,
    /// When the next byte of tape's under the head.
    due: u64,
    pub serial: Serial,
}
impl Default for If1 {
    fn default() -> If1 {
        If1 { drives: Default::default(), data: false, clock: false, cts: false, hold: false, hold_until: 0, fell: 0, net_out: false, net_in: false, net_used: 0, used: 0, writing: 0, due: 0, serial: Serial::default() }
    }
}
sync_fields!(If1 { drives, data, clock, cts, hold, hold_until, fell, net_out, net_in, net_used, used, writing, due, serial });

impl If1 {
    pub fn running(&self) -> Option<usize> {
        self.drives.iter().position(|d| d.motor)
    }
    fn settle(&mut self) {
        for d in &mut self.drives {
            d.settle();
        }
    }
    /// The tape's own speed: how long to wait for its next byte.
    pub fn wait(&mut self, now: u64) -> u32 {
        const BYTE: u64 = 168;
        let w = if self.due > now + BYTE { 0 } else { self.due.saturating_sub(now) };
        self.due = now + w + BYTE;
        self.used = now;
        w as u32
    }

    pub fn read_data(&mut self) -> u8 {
        let mut v = 0xFF;
        for d in &mut self.drives {
            if let (true, Some(c)) = (d.motor, &d.cartridge) {
                if d.moved < d.most {
                    d.last = c.data[d.head];
                    d.step();
                }
                d.moved += 1;
                v &= d.last;
            }
        }
        v
    }
    pub fn read_status(&mut self) -> u8 {
        let mut v = 0xFF;
        for d in &mut self.drives {
            if let (true, Some(c)) = (d.motor, &d.cartridge) {
                if c.formatted[d.half()] {
                    if d.gap > 0 {
                        d.gap -= 1;
                    } else {
                        v &= 0xF9;
                        if d.sync > 0 {
                            d.sync -= 1;
                        } else {
                            (d.gap, d.sync) = (15, 15);
                        }
                    }
                }
                if c.protected {
                    v &= 0xFE;
                }
            }
        }
        self.settle();
        // (DTR's up: the printer's always ready. The network's never busy.)
        v & 0xEF
    }
    pub fn write_data(&mut self, now: u64, v: u8) {
        for d in &mut self.drives {
            let half = d.half();
            if let (true, Some(c)) = (d.motor, &mut d.cartridge) {
                if c.protected {
                    continue;
                }
                match (d.moved, v) {
                    (0, 0) => d.preamble = 1,
                    (1..=9, 0) | (10 | 11, 0xFF) => d.preamble += 1,
                    (0..=11, _) => d.preamble = 0,
                    _ => {}
                }
                if d.moved >= 12 && d.moved < d.most + 12 {
                    let c = Arc::make_mut(c);
                    if d.moved == 12 {
                        c.formatted[half] = d.preamble == 12;
                    }
                    c.data[d.head] = v;
                    c.writes += 1;
                    self.writing = now;
                    d.step();
                }
                d.moved += 1;
            }
        }
    }
    pub fn write_control(&mut self, now: u64, v: u8) {
        if v & 2 == 0 && self.clock {
            for i in (1..8).rev() {
                self.drives[i].motor = self.drives[i - 1].motor;
            }
            self.drives[0].motor = v & 1 == 0;
            self.used = now;
        }
        (self.data, self.clock, self.cts) = (v & 1 != 0, v & 2 != 0, v & 0x10 != 0);
        self.hold = v & 0x20 == 0 && !self.data;
        (self.hold_until, self.fell) = (now + 70_000, 0);
        if self.data {
            self.net_out = false;
        }
        self.settle();
    }
    pub fn read_net(&mut self) -> u8 {
        self.settle();
        // (Nothing comes in on RS232.)
        0x7E | self.net_in as u8
    }
    pub fn write_net(&mut self, now: u64, v: u8) {
        if self.data {
            self.serial.write(now, v & 1 != 0);
        } else {
            // What's sent is the other way up from what's heard.
            self.net_out = v & 1 == 0;
            if self.net_out {
                self.net_used = now;
            }
        }
        self.settle();
    }
}

/// Turns a line's ups and downs into bytes, as a printer at the other end would.
#[derive(Default)]
pub struct Serial {
    /// Idle is false: a start bit's true, and data's upside down.
    line: bool,
    /// When this byte started, and T states for a bit.
    start: u64,
    pub bit: u32,
    busy: bool,
    bits: u16,
    taken: u8,
    pub out: Vec<u8>,
}
sync_fields!(Serial { line, start, bit, busy, bits, taken, out });
impl Serial {
    pub fn write(&mut self, now: u64, level: bool) {
        self.run(now);
        if !self.busy && level && !self.line {
            (self.busy, self.start, self.bits, self.taken) = (true, now, 0, 0);
        }
        self.line = level;
    }
    /// Samples the middles of the bits that have gone by.
    pub fn run(&mut self, now: u64) {
        while self.busy && now >= self.start + (self.taken as u64 * 2 + 3) * self.bit.max(20) as u64 / 2 {
            self.bits |= (!self.line as u16) << self.taken;
            self.taken += 1;
            if self.taken == 8 {
                self.busy = false;
                self.out.push(self.bits as u8);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn files_go_on_and_come_off() {
        let mut c = Cartridge::blank("Test");
        let d: Vec<u8> = (0..3000u32).map(|v| (v * 7) as u8).collect();
        c.add("first", &d).unwrap();
        c.add("second", b"hello").unwrap();
        assert_eq!(c.title(), "Test");
        assert_eq!(c.files().iter().map(|f| (f.0.as_str(), f.1.len())).collect::<std::collections::BTreeMap<_, _>>(), [("first", 3000), ("second", 5)].into());
        assert!(c.files().iter().any(|f| f.1 == d));
        assert!(c.rename("first", "other") && c.delete("SECOND"));
        assert_eq!(c.files().len(), 1);
        let again = Cartridge::open(&c.save()).unwrap();
        assert!(again.files() == c.files() && !again.protected);
    }
}
