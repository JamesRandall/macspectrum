//! Western Digital's floppy controllers: the 1770 and 1772 in the +D and
//! DISCiPLE, and the 1793 in the Beta 128.

use crate::disc::{Disc, Sector, Track};
use crate::sync_fields;
use std::sync::Arc;

/// T states for a byte, and a turn of the disc.
const BYTE: u64 = 112;
const TURN: u64 = 700_000;

#[derive(Default)]
pub struct Drive {
    pub disc: Option<Arc<Disc>>,
    pub cylinder: u8,
}
sync_fields!(Drive { cylinder });

#[derive(Default)]
pub struct Wd {
    pub drives: [Drive; 2],
    pub drive: u8,
    pub side: u8,
    command: u8,
    status: u8,
    pub track: u8,
    pub sector: u8,
    data: u8,
    outward: bool,
    buffer: Vec<u8>,
    at: usize,
    /// When the next byte's due, or the command's over.
    due: u64,
    /// The sector that's moving, on its track.
    index: usize,
    pub interrupt: bool,
    pub active_until: u64,
    pub writing: bool,
    pub fast: bool,
    pub steps: u32,
}
sync_fields!(Wd { drives, drive, side, command, status, track, sector, data, outward, buffer, at, due, index, interrupt, active_until, writing });

const BUSY: u8 = 1;
const DRQ: u8 = 2;
const LOST: u8 = 4;
const TRACK0: u8 = 4;
const CRC: u8 = 8;
const NOT_FOUND: u8 = 0x10;
const PROTECTED: u8 = 0x40;

impl Wd {
    pub fn reset(&mut self) {
        let [a, b] = std::mem::take(&mut self.drives);
        *self = Wd { drives: [a, b], fast: self.fast, sector: 1, ..Wd::default() };
    }
    fn disc(&self) -> Option<&Arc<Disc>> {
        self.drives[self.drive as usize & 1].disc.as_ref()
    }
    fn sectors(&self) -> &[Sector] {
        let c = self.drives[self.drive as usize & 1].cylinder as usize;
        self.disc().and_then(|d| d.track(c, self.side as usize)).map_or(&[], |t| &t.sectors)
    }
    fn is_type_1(&self) -> bool {
        self.command & 0x80 == 0
    }
    fn end(&mut self, now: u64) {
        self.status &= !(BUSY | DRQ);
        self.interrupt = true;
        self.writing = false;
        self.active_until = now + 3_500_000;
    }

    /// How far round to a sector, from now.
    fn wait_for(&self, now: u64, i: usize) -> u64 {
        if self.fast {
            return BYTE;
        }
        let n = self.sectors().len().max(1) as u64;
        let at = TURN * i as u64 / n + 4000;
        (at + TURN - now % TURN) % TURN + BYTE
    }

    fn poll(&mut self, now: u64) {
        if self.status & BUSY == 0 {
            return;
        }
        // Bytes the CPU didn't take in time are lost. (A little grace.)
        match self.command >> 4 {
            _ if self.is_type_1() => {
                if now >= self.due {
                    self.end(now);
                }
            }
            0x8 | 0x9 | 0xC | 0xE => {
                if self.at < self.buffer.len() {
                    if self.status & DRQ == 0 && now >= self.due {
                        self.data = self.buffer[self.at];
                        self.at += 1;
                        self.status |= DRQ;
                        self.due += BYTE;
                    } else if self.status & DRQ != 0 && now > self.due + BYTE * 4 {
                        self.status |= LOST;
                        self.end(now);
                    }
                } else if self.status & DRQ == 0 && now >= self.due {
                    self.finished(now);
                } else if self.status & DRQ != 0 && now > self.due + BYTE * 4 {
                    self.status |= LOST;
                    self.end(now);
                }
            }
            0xA | 0xB | 0xF => {
                if self.status & DRQ == 0 && now >= self.due {
                    if self.at < self.buffer.len() {
                        self.status |= DRQ;
                    } else {
                        self.written(now);
                    }
                } else if self.status & DRQ != 0 && now > self.due + BYTE * 8 {
                    self.status |= LOST;
                    if self.command >> 4 == 0xF {
                        self.written(now);
                    } else {
                        self.end(now);
                    }
                }
            }
            _ => {}
        }
    }

    /// A sector's been read: the next, if it's to go on.
    fn finished(&mut self, now: u64) {
        if self.command & 0xF0 == 0x90 && self.status & CRC == 0 {
            self.sector = self.sector.wrapping_add(1);
            self.find(now);
        } else {
            self.end(now);
        }
    }

    fn find(&mut self, now: u64) {
        let (track, sector) = (self.track, self.sector);
        let Some(i) = self.sectors().iter().position(|s| s.id[0] == track && s.id[2] == sector) else {
            // (Five turns of looking.)
            self.status |= NOT_FOUND;
            self.buffer.clear();
            self.at = 0;
            self.command &= 0x8F;
            self.due = now + if self.fast { BYTE } else { TURN * 5 };
            self.command = 0xC0 | self.command & 15;
            return;
        };
        self.index = i;
        let size = self.sectors()[i].size();
        let wait = self.wait_for(now, i);
        if self.command & 0xE0 == 0xA0 {
            self.buffer = vec![0; size];
            self.writing = true;
        } else {
            let s = self.sectors()[i].clone();
            self.buffer = s.copy(0).to_vec();
            self.buffer.resize(size, 0);
            self.status = self.status & !(CRC | 0x20) | if s.st1 & 0x20 != 0 { CRC } else { 0 } | if s.st2 & 0x40 != 0 { 0x20 } else { 0 };
        }
        self.at = 0;
        self.due = now + wait;
        self.active_until = now + wait + 4_000_000;
    }

    fn written(&mut self, now: u64) {
        let (drive, side, i) = (self.drive as usize & 1, self.side as usize, self.index);
        let c = self.drives[drive].cylinder as usize;
        let data = std::mem::take(&mut self.buffer);
        self.at = 0;
        let format = self.command >> 4 == 0xF;
        let deleted = self.command & 1 != 0;
        if let Some(d) = &mut self.drives[drive].disc {
            let d = Arc::make_mut(d);
            d.writes += 1;
            if format {
                let sectors = Self::parse(&data);
                while d.tracks.len() <= c * d.sides + side && c < 84 {
                    d.tracks.push(Track::default());
                }
                if let Some(t) = d.track_mut(c, side) {
                    t.sectors = sectors;
                }
            } else if let Some(s) = d.track_mut(c, side).and_then(|t| t.sectors.get_mut(i)) {
                *s = Sector { id: s.id, st2: if deleted { 0x40 } else { 0 }, data, copies: 1, ..Sector::default() };
            }
        }
        if self.command & 0xF0 == 0xB0 {
            self.sector = self.sector.wrapping_add(1);
            self.find(now);
        } else {
            self.end(now);
        }
    }

    /// Finds the sectors in a track as it's written: $FE and an ID, then $FB and data.
    fn parse(d: &[u8]) -> Vec<Sector> {
        let mut out = vec![];
        let mut i = 0;
        while i + 6 < d.len() {
            if d[i] == 0xFE && i > 0 && d[i - 1] == 0xF5 {
                let id = [d[i + 1], d[i + 2], d[i + 3], d[i + 4]];
                let size = 128usize << (id[3] & 3);
                if let Some(k) = (i + 5..(i + 90).min(d.len())).find(|k| matches!(d[*k], 0xFB | 0xF8) && d[k - 1] == 0xF5) {
                    let mut data = d[k + 1..(k + 1 + size).min(d.len())].to_vec();
                    data.resize(size, 0);
                    out.push(Sector { id, st2: if d[k] == 0xF8 { 0x40 } else { 0 }, data, copies: 1, ..Sector::default() });
                    i = k + size;
                }
            }
            i += 1;
        }
        out
    }

    pub fn write_command(&mut self, now: u64, v: u8) {
        self.poll(now);
        self.interrupt = false;
        if v & 0xF0 == 0xD0 {
            self.status &= !(BUSY | DRQ);
            self.writing = false;
            // (Afterwards the status is a type 1 command's.)
            self.command = 0;
            self.interrupt = v & 8 != 0;
            return;
        }
        if self.status & BUSY != 0 {
            return;
        }
        self.command = v;
        self.status = BUSY;
        self.buffer.clear();
        self.at = 0;
        self.active_until = now + 4_000_000;
        let d = self.drive as usize & 1;
        if self.is_type_1() {
            let was = self.drives[d].cylinder;
            match v >> 5 {
                0 if v & 0x10 == 0 => {
                    self.drives[d].cylinder = 0;
                    self.track = 0;
                }
                0 => {
                    let by = self.data as i32 - self.track as i32;
                    self.drives[d].cylinder = (was as i32 + by).clamp(0, 83) as u8;
                    self.track = self.data;
                }
                n => {
                    if n > 1 {
                        self.outward = n == 3;
                    }
                    let to = if self.outward { was.saturating_sub(1) } else { (was + 1).min(83) };
                    self.drives[d].cylinder = to;
                    if v & 0x10 != 0 {
                        self.track = if self.outward { self.track.wrapping_sub(1) } else { self.track.wrapping_add(1) };
                    }
                }
            }
            let steps = was.abs_diff(self.drives[d].cylinder);
            self.steps += steps as u32;
            self.due = now + if self.fast { 200 } else { 200 + steps.max(1) as u64 * 21_000 };
            if v & 4 != 0 && self.sectors().is_empty() {
                self.status |= NOT_FOUND;
            }
            return;
        }
        if self.disc().is_none() {
            // (Nothing turns, so nothing's ever found.)
            self.status |= NOT_FOUND;
            self.command = 0xC0;
            self.due = now + TURN;
            return;
        }
        if matches!(v >> 4, 0xA | 0xB | 0xF) && self.disc().is_some_and(|d| d.protected) {
            self.status |= PROTECTED;
            return self.end(now);
        }
        match v >> 4 {
            0x8..=0xB => self.find(now),
            0xC => {
                let n = self.sectors().len();
                if n == 0 {
                    self.status |= NOT_FOUND;
                    self.due = now + TURN;
                    return;
                }
                let i = if self.fast { self.index = (self.index + 1) % n; self.index } else { (0..n).min_by_key(|i| self.wait_for(now, *i)).unwrap() };
                self.buffer = self.sectors()[i].id.to_vec();
                self.buffer.extend([0, 0]);
                self.sector = self.buffer[0];
                self.due = now + self.wait_for(now, i);
            }
            0xE => self.end(now),
            _ => {
                self.buffer = vec![0; 6250];
                self.writing = true;
                self.due = now + BYTE;
            }
        }
    }

    pub fn read_status(&mut self, now: u64) -> u8 {
        self.poll(now);
        self.interrupt = false;
        let mut s = self.status;
        if self.is_type_1() {
            s &= !(DRQ | TRACK0);
            // The index hole goes by.
            if self.disc().is_some() && now % TURN < 14_000 {
                s |= 2;
            }
            if self.drives[self.drive as usize & 1].cylinder == 0 {
                s |= TRACK0;
            }
            if self.disc().is_some_and(|d| d.protected) {
                s |= PROTECTED;
            }
        }
        if now < self.active_until { s | 0x80 } else { s }
    }
    pub fn request(&mut self, now: u64) -> bool {
        self.poll(now);
        self.status & DRQ != 0 && !self.is_type_1()
    }
    pub fn read_data(&mut self, now: u64) -> u8 {
        self.poll(now);
        if self.status & DRQ != 0 && !self.writing {
            self.status &= !DRQ;
            if self.fast {
                self.due = now + 8;
            }
        }
        self.data
    }
    pub fn write_data(&mut self, now: u64, v: u8) {
        self.poll(now);
        self.data = v;
        if self.status & DRQ != 0 && self.writing && self.at < self.buffer.len() {
            self.buffer[self.at] = v;
            self.at += 1;
            self.status &= !DRQ;
            self.due = if self.fast { now + 8 } else { self.due + BYTE };
        }
    }
    pub fn describe(&self) -> &'static str {
        match self.command >> 4 {
            _ if self.status & BUSY == 0 => "Idle",
            0..=7 => "Seeking",
            0xA | 0xB => "Writing",
            0xF => "Formatting",
            _ => "Reading",
        }
    }
}

/// A plain image: every sector in order. MGT, IMG, TRD.
pub fn plain(d: &[u8], sectors: usize, size: usize, first: u8, sides: usize, together: bool) -> Disc {
    let per = sectors * size;
    let n = (d.len().div_ceil(per)).max(if sectors == 16 { 160 } else { 1 });
    let count = n.next_multiple_of(sides);
    let code = (size / 128).trailing_zeros() as u8;
    let tracks = (0..count).map(|t| {
        let (c, h) = (t / sides, t % sides);
        // (An IMG has all of one side, then all of the other.)
        let at = if together { (h * count / sides + c) * per } else { t * per };
        let one = |s: usize| {
            let mut data = d.get(at + s * size..).map_or(vec![], |b| b[..size.min(b.len())].to_vec());
            data.resize(size, 0);
            // (TR-DOS gives both sides' sectors head 0.)
            Sector { id: [c as u8, if sectors == 16 { 0 } else { h as u8 }, first + s as u8, code], data, copies: 1, ..Sector::default() }
        };
        Track { gap: 0x4E, filler: 0xE5, sectors: (0..sectors).map(one).collect() }
    });
    Disc { sides, tracks: tracks.collect(), protected: false, writes: 0 }
}
/// Back again.
pub fn to_plain(d: &Disc, sectors: usize, size: usize, first: u8, together: bool) -> Vec<u8> {
    let cylinders = d.tracks.len() / d.sides;
    let mut out = vec![];
    for t in 0..d.tracks.len() {
        let (c, h) = if together { (t % cylinders, t / cylinders) } else { (t / d.sides, t % d.sides) };
        for s in 0..sectors {
            let from = out.len();
            if let Some(x) = d.track(c, h).and_then(|t| t.sectors.iter().find(|x| x.id[2] == first + s as u8)) {
                out.extend(&x.data[..size.min(x.data.len())]);
            }
            out.resize(from + size, 0);
        }
    }
    out
}
