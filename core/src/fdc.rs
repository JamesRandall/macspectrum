//! The +3's µPD765A and its two drives. It isn't wired to interrupt or to
//! be told when to stop, so every transfer ends by running out of sectors.

use crate::disc::{Disc, Sector};
use crate::state::{State, Sync};
use crate::sync_fields;
use std::sync::Arc;

/// T states for a byte, and for a turn.
const BYTE: u64 = 113;
const TURN: u64 = 709_380;

#[derive(Clone, Copy, PartialEq, Default, Debug)]
enum Phase {
    #[default]
    Command,
    /// Finding the sector, or moving bytes.
    Read,
    Write,
    Format,
    /// Nothing for the CPU to do until it's over.
    Wait,
    Result,
}
impl Sync for Phase {
    fn sync(&mut self, s: &mut State) {
        let mut n = *self as u8;
        n.sync(s);
        *self = [Phase::Command, Phase::Read, Phase::Write, Phase::Format, Phase::Wait, Phase::Result][(n as usize).min(5)];
    }
}

#[derive(Default)]
pub struct Drive {
    pub disc: Option<Arc<Disc>>,
    pub cylinder: u8,
    /// When its seek ends, and where.
    seek: Option<(u64, u64)>,
    done: Option<u8>,
}
impl Sync for Drive {
    fn sync(&mut self, s: &mut State) {
        self.cylinder.sync(s);
        self.seek.sync(s);
        self.done.sync(s);
    }
}

#[derive(Default)]
pub struct Fdc {
    pub drives: [Drive; 2],
    pub motor: bool,
    /// When it'll be up to speed.
    ready_at: u64,
    phase: Phase,
    command: Vec<u8>,
    result: Vec<u8>,
    data: Vec<u8>,
    at: usize,
    /// When the next byte's there, or wanted.
    due: u64,
    step: u8,
    /// The sector being moved, where it is on its track.
    index: usize,
    done: usize,
    flags: [u8; 3],
    reads: usize,
    pub active_until: u64,
    pub writing: bool,
    /// Don't wait for the disc to turn (an option, not the machine).
    pub fast: bool,
    /// Head steps, for the sound of them.
    pub steps: u32,
    last: usize,
}
sync_fields!(Fdc { drives, motor, ready_at, phase, command, result, data, at, due, step, index, done, flags, reads, active_until, writing, last });

fn needs(c: u8) -> usize {
    match c & 31 {
        3 | 15 => 3,
        4 | 7 | 10 => 2,
        2 | 5 | 6 | 9 | 12 | 17 | 25 | 29 => 9,
        13 => 6,
        _ => 1,
    }
}

impl Fdc {
    pub fn reset(&mut self) {
        let [a, b] = std::mem::take(&mut self.drives);
        *self = Fdc { drives: [Drive { disc: a.disc, ..Drive::default() }, Drive { disc: b.disc, ..Drive::default() }], fast: self.fast, ..Fdc::default() };
    }

    pub fn set_motor(&mut self, now: u64, on: bool) {
        if on && !self.motor {
            self.ready_at = now + if self.fast { 0 } else { 1_200_000 };
        }
        self.motor = on;
    }

    fn unit(&self) -> usize {
        (self.command.get(1).copied().unwrap_or(0) & 1) as usize
    }
    fn head(&self) -> usize {
        (self.command.get(1).copied().unwrap_or(0) >> 2 & 1) as usize
    }
    fn is_ready(&self, now: u64, unit: usize) -> bool {
        self.motor && now >= self.ready_at && self.drives[unit].disc.is_some()
    }
    fn sectors(&self) -> &[Sector] {
        let d = &self.drives[self.unit()];
        let t = d.disc.as_ref().and_then(|x| x.track(d.cylinder as usize, if x.sides == 1 { 0 } else { self.head() }));
        t.map_or(&[], |t| &t.sectors)
    }

    /// When, from now, a sector's data comes round.
    fn wait_for(&self, now: u64, n: usize) -> u64 {
        if self.fast {
            return BYTE;
        }
        let s = self.sectors();
        let used: usize = 146 + s.iter().map(|s| 62 + s.size()).sum::<usize>();
        let gap = (6250usize.saturating_sub(used) / s.len().max(1)).max(8);
        let total = (146 + s.iter().map(|s| 62 + s.size() + gap).sum::<usize>()).max(6250) as u64;
        let before = 146 + 60 + s[..n].iter().map(|s| 62 + s.size() + gap).sum::<usize>() as u64;
        let at = before * TURN / total;
        (at + TURN - now % TURN) % TURN + BYTE
    }

    fn poll(&mut self, now: u64) {
        for i in 0..2 {
            if let Some((end, to)) = self.drives[i].seek {
                if now >= end {
                    self.drives[i].seek = None;
                    self.drives[i].cylinder = to as u8;
                    self.drives[i].done = Some(0x20 | i as u8);
                }
            }
        }
        match self.phase {
            Phase::Wait if now >= self.due => self.finish(),
            // The CPU was too slow for it. (There's a little grace.)
            Phase::Read if self.at < self.data.len() && now > self.due + BYTE * 6 => {
                self.flags[0] |= 0x40;
                self.flags[1] |= 0x10;
                self.finish();
            }
            Phase::Write | Phase::Format if now > self.due + BYTE * 6 => {
                self.flags[0] |= 0x40;
                self.flags[1] |= 0x10;
                self.finish();
            }
            _ => {}
        }
    }

    pub fn status(&mut self, now: u64) -> u8 {
        self.poll(now);
        let mut s = 0;
        for i in 0..2 {
            if self.drives[i].seek.is_some() || self.drives[i].done.is_some() {
                s |= 1 << i;
            }
        }
        s | match self.phase {
            Phase::Command => 0x80 | if self.command.is_empty() { 0 } else { 0x10 },
            Phase::Read => 0x70 | if now >= self.due { 0x80 } else { 0 },
            Phase::Write | Phase::Format => 0x30 | if now >= self.due { 0x80 } else { 0 },
            Phase::Wait => 0x10 | 0x20,
            Phase::Result => 0xD0,
        }
    }

    pub fn read(&mut self, now: u64) -> u8 {
        self.poll(now);
        match self.phase {
            Phase::Read if now >= self.due && self.at < self.data.len() => {
                self.active_until = now + 400_000;
                let v = self.data[self.at];
                self.at += 1;
                self.due += BYTE;
                if self.fast {
                    self.due = now + 16;
                }
                if self.at == self.data.len() {
                    self.next_sector(now);
                }
                v
            }
            Phase::Result => {
                let v = self.result.remove(0);
                if self.result.is_empty() {
                    self.phase = Phase::Command;
                }
                v
            }
            _ => 0xFF,
        }
    }

    pub fn write(&mut self, now: u64, v: u8) {
        self.poll(now);
        match self.phase {
            Phase::Command => {
                self.command.push(v);
                if self.command.len() >= needs(self.command[0]) {
                    self.execute(now);
                }
            }
            Phase::Write | Phase::Format if now >= self.due => {
                self.active_until = now + 400_000;
                self.data.push(v);
                self.due = if self.fast { now + 16 } else { self.due + BYTE };
                if self.phase == Phase::Format {
                    if self.data.len() == self.command[3] as usize * 4 {
                        self.format();
                    }
                } else if self.data.len() == 128 << (self.command[5] & 7) {
                    self.written(now);
                }
            }
            _ => {}
        }
    }

    fn respond(&mut self, r: &[u8]) {
        self.result = r.to_vec();
        self.command.clear();
        self.phase = Phase::Result;
    }

    fn execute(&mut self, now: u64) {
        let unit = self.unit();
        if self.command.len() > 1 && self.command[0] & 31 != 3 {
            self.last = unit;
        }
        self.flags = [(unit | self.head() << 2) as u8, 0, 0];
        self.at = 0;
        self.done = 0;
        self.data.clear();
        self.writing = false;
        let op = self.command[0] & 31;
        match op {
            3 => {
                self.step = 16 - (self.command[1] >> 4);
                self.command.clear();
            }
            4 => {
                let d = &self.drives[unit];
                let ready = self.is_ready(now, unit);
                let mut s = self.command[1] & 7;
                if ready {
                    s |= 0x20;
                }
                if d.cylinder == 0 {
                    s |= 0x10;
                }
                if let Some(x) = &d.disc {
                    if x.protected {
                        s |= 0x40;
                    }
                    if x.sides == 2 {
                        s |= 8;
                    }
                } else {
                    // (No disc: the write-protect sensor sees light.)
                    s |= 0x40;
                }
                self.respond(&[s]);
            }
            7 | 15 => {
                let to = if op == 7 { 0 } else { self.command[2] };
                let from = self.drives[unit].cylinder;
                let steps = from.abs_diff(to) as u64;
                self.steps += steps as u32;
                let each = if self.fast { 400 } else { self.step.max(1) as u64 * 8000 };
                if self.is_ready(now, unit) || op == 7 {
                    self.drives[unit].seek = Some((now + 200 + steps * each, to as u64));
                    self.active_until = now + steps * each;
                } else {
                    self.drives[unit].done = Some(0x48 | unit as u8);
                }
                self.command.clear();
            }
            8 => {
                let d = (0..2).find(|i| self.drives[*i].done.is_some());
                match d {
                    Some(i) => {
                        let (s, c) = (self.drives[i].done.take().unwrap(), self.drives[i].cylinder);
                        self.respond(&[s, c]);
                    }
                    None => self.respond(&[0x80]),
                }
            }
            2 | 5 | 6 | 9 | 10 | 12 | 13 | 17 | 25 | 29 if !self.is_ready(now, unit) => {
                self.flags[0] |= 0x48;
                self.finish();
            }
            10 => {
                let n = self.sectors().len();
                if n == 0 {
                    self.fail(now, 1);
                    return;
                }
                // Whichever comes next.
                let i = if self.fast { self.reads = (self.reads + 1) % n; self.reads } else { (0..n).min_by_key(|i| self.wait_for(now, *i)).unwrap() };
                let id = self.sectors()[i].id;
                self.command.resize(6, 0);
                self.command[2..6].copy_from_slice(&id);
                self.wait(now + self.wait_for(now, i));
            }
            5 | 9 | 13 if self.drives[unit].disc.as_ref().is_some_and(|d| d.protected) => {
                self.flags[0] |= 0x40;
                self.flags[1] |= 2;
                self.finish();
            }
            13 => {
                self.phase = Phase::Format;
                self.writing = true;
                self.due = now + BYTE;
            }
            2 | 5 | 6 | 9 | 12 => self.find(now),
            17 | 25 | 29 => {
                // (Nothing on the +3 scans.)
                self.finish();
            }
            _ => {
                self.respond(&[0x80]);
            }
        }
    }

    fn wait(&mut self, until: u64) {
        self.phase = Phase::Wait;
        self.due = until;
        self.active_until = until;
    }
    /// Two turns of looking, and it wasn't there.
    fn fail(&mut self, now: u64, st1: u8) {
        self.flags[0] |= 0x40;
        self.flags[1] |= st1;
        self.wait(now + if self.fast { BYTE } else { TURN * 2 });
    }

    /// Finds the sector the command names, and gets ready to move it.
    fn find(&mut self, now: u64) {
        let op = self.command[0] & 31;
        let id = [self.command[2], self.command[3], self.command[4], self.command[5]];
        let n = self.sectors().len();
        if n == 0 {
            return self.fail(now, 1);
        }
        let i = if op == 2 {
            if self.done >= n { None } else { Some(self.done) }
        } else {
            // (From where the last was, as there can be two the same.)
            let s = self.sectors();
            let from = if self.fast { self.index } else { (0..n).min_by_key(|i| self.wait_for(now, *i)).unwrap() };
            (0..n).map(|k| (from + k) % n).find(|i| s[*i].id == id)
        };
        let Some(i) = i else {
            let other = self.sectors().iter().map(|s| s.id[0]).find(|c| *c != id[0]);
            if let Some(c) = other {
                self.flags[2] |= if c == 0xFF { 2 } else { 0x10 };
            }
            return self.fail(now, 4);
        };
        self.index = i;
        let due = now + self.wait_for(now, i);
        let s = self.sectors()[i].clone();
        let deleted = s.st2 & 0x40 != 0;
        if matches!(op, 5 | 9) {
            self.phase = Phase::Write;
            self.writing = true;
            self.data.clear();
            self.due = due;
            return;
        }
        if op != 2 && deleted != (op == 12) {
            if self.command[0] & 0x20 != 0 {
                // Skips it.
                return if self.advance() { self.find(now) } else { self.finish() };
            }
            self.flags[2] |= 0x40;
        }
        self.reads += 1;
        let size = 128usize << (self.command[5] & 7);
        let size = if self.command[5] == 0 { (self.command[8] as usize).clamp(1, 128) } else { size };
        self.data = s.copy(self.reads).to_vec();
        self.data.resize(size, 0);
        self.at = 0;
        self.phase = Phase::Read;
        self.due = due;
    }

    /// On to the next sector: false if that was the last.
    fn advance(&mut self) -> bool {
        self.done += 1;
        let last = if self.command[0] & 31 == 2 { self.done >= self.command[6] as usize } else { self.command[4] == self.command[6] };
        if last {
            // It has to be told to stop, and nothing does.
            self.flags[0] |= 0x40;
            self.flags[1] |= 0x80;
        }
        self.command[4] = self.command[4].wrapping_add(1);
        !last
    }

    fn next_sector(&mut self, now: u64) {
        let s = &self.sectors()[self.index];
        let (st1, st2) = (s.st1 & 0x25, s.st2 & 0x21);
        if (st1 | st2) != 0 && self.command[0] & 31 != 2 {
            self.flags[0] |= 0x40;
            self.flags[1] |= st1;
            self.flags[2] |= st2;
            return self.finish();
        }
        // A sector with the other sort of mark ends it too.
        if self.flags[2] & 0x40 != 0 {
            self.flags[0] |= 0x40;
            return self.finish();
        }
        if self.advance() { self.find(now) } else { self.finish() }
    }

    fn written(&mut self, now: u64) {
        let (unit, head, i) = (self.unit(), self.head(), self.index);
        let deleted = self.command[0] & 31 == 9;
        let data = std::mem::take(&mut self.data);
        let c = self.drives[unit].cylinder as usize;
        if let Some(d) = &mut self.drives[unit].disc {
            let d = Arc::make_mut(d);
            d.writes += 1;
            let head = if d.sides == 1 { 0 } else { head };
            if let Some(s) = d.track_mut(c, head).and_then(|t| t.sectors.get_mut(i)) {
                s.data = data;
                s.copies = 1;
                s.st1 = 0;
                s.st2 = if deleted { 0x40 } else { 0 };
            }
        }
        if self.advance() { self.find(now) } else { self.finish() }
    }

    fn format(&mut self) {
        let (unit, head) = (self.unit(), self.head());
        let c = self.drives[unit].cylinder as usize;
        let (size, filler, gap) = (self.command[2], self.command[5], self.command[4]);
        if let Some(d) = &mut self.drives[unit].disc {
            let d = Arc::make_mut(d);
            d.writes += 1;
            let head = if d.sides == 1 { 0 } else { head };
            if let Some(t) = d.track_mut(c, head) {
                t.gap = gap;
                t.filler = filler;
                t.sectors = self.data.chunks(4).map(|i| Sector { id: [i[0], i[1], i[2], i[3]], data: vec![filler; 128 << (size & 7)], copies: 1, ..Sector::default() }).collect();
            }
        }
        self.finish();
    }

    fn finish(&mut self) {
        let mut id = [0; 4];
        for (i, v) in id.iter_mut().enumerate() {
            *v = self.command.get(2 + i).copied().unwrap_or(0);
        }
        self.writing = false;
        let f = self.flags;
        self.respond(&[f[0], f[1], f[2], id[0], id[1], id[2], id[3]]);
    }

    /// The drive last used.
    pub fn last_unit(&self) -> usize {
        self.last & 1
    }

    pub fn describe(&self) -> &'static str {
        match self.phase {
            Phase::Command => "Idle",
            Phase::Read => "Reading",
            Phase::Write => "Writing",
            Phase::Format => "Formatting",
            Phase::Wait => "Looking",
            Phase::Result => "Result",
        }
    }
}
