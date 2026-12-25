//! The QL's second processor, an 8049 that has the keyboard, the speaker and
//! what the serial ports hear. This does what its program does, a command at a
//! time, rather than running it: what the ROM and programs see is the same.

use crate::state::{State, Sync};
use crate::sync_fields;
use std::collections::VecDeque;

#[derive(Default)]
pub struct Ipc {
    /// A command as it comes, its bits after a 1.
    got: u32,
    command: Option<u8>,
    /// What's wanted after the command: bits still to come, and those that have.
    wanted: u8,
    given: u64,
    out: VecDeque<u8>,
    /// The bit it last answered with, and until when it's too busy for another.
    pub reply: bool,
    pub busy_until: u64,
    /// The keys, as KEYROW has them.
    pub rows: [u8; 8],
    /// Keys that have gone down and not been told of: which, and the shifts with it.
    keys: VecDeque<u8>,
    shifts: VecDeque<u8>,
    lost: bool,
    last: Option<u8>,
    /// Serial ports 1 and 2: whether they're open, and what's come in.
    pub open: [bool; 2],
    pub heard: [VecDeque<u8>; 2],
    pub beep: Beep,
}
sync_fields!(Keys { got, command, wanted, given, reply, busy_until, rows, lost, last, open });
struct Keys {
    got: u32,
    command: Option<u8>,
    wanted: u8,
    given: u64,
    reply: bool,
    busy_until: u64,
    rows: [u8; 8],
    lost: bool,
    last: Option<u8>,
    open: [bool; 2],
}
impl Sync for Ipc {
    fn sync(&mut self, s: &mut State) {
        let mut k = Keys { got: self.got, command: self.command, wanted: self.wanted, given: self.given, reply: self.reply, busy_until: self.busy_until, rows: self.rows, lost: self.lost, last: self.last, open: self.open };
        k.sync(s);
        (self.got, self.command, self.wanted, self.given, self.reply) = (k.got, k.command, k.wanted, k.given, k.reply);
        (self.busy_until, self.rows, self.lost, self.last, self.open) = (k.busy_until, k.rows, k.lost, k.last, k.open);
        s.deque(&mut self.out, 1024);
        s.deque(&mut self.keys, 64);
        self.last = self.last.map(|k| k & 63);
        s.deque(&mut self.shifts, 64);
        if self.keys.len() != self.shifts.len() {
            s.fail();
        }
        for h in &mut self.heard {
            s.deque(h, 1 << 24);
        }
        self.beep.sync(s);
    }
}

/// How long it takes over a bit, in the 68008's clocks.
const BUSY: u64 = 150;

impl Ipc {
    pub fn reset(&mut self) {
        let (rows, heard, noise) = (self.rows, std::mem::take(&mut self.heard), self.beep.noise);
        *self = Ipc { rows, heard, ..Default::default() };
        self.beep.noise = noise;
    }

    /// The keys that are down now.
    pub fn scan(&mut self, rows: [u8; 8]) {
        let shifts = (rows[7] & 1) << 2 | rows[7] & 2 | rows[7] >> 2 & 1;
        for r in 0..8 {
            let new = rows[r] & !self.rows[r] & if r == 7 { 0xF8 } else { 0xFF };
            for b in (0..8).filter(|b| new >> b & 1 != 0) {
                // (Counted from KEYROW's last row to its first.)
                let k = (7 - r as u8) << 3 | b;
                self.last = Some(k);
                if self.keys.len() < 7 {
                    self.keys.push_back(k);
                    self.shifts.push_back(shifts);
                } else {
                    self.lost = true;
                }
            }
        }
        self.rows = rows;
        if self.last.is_some_and(|k| rows[7 - (k as usize >> 3)] >> (k & 7) & 1 == 0) {
            self.last = None;
        }
    }

    fn answer(&mut self, v: u32, bits: u32) {
        for b in (0..bits).rev() {
            self.out.push_back((v >> b & 1) as u8);
        }
    }

    /// The main processor writes to the link: a bit for it, or asking for one.
    pub fn write(&mut self, v: u8, now: u64, protected: bool) {
        if v & 1 != 0 {
            // The link's let go.
            (self.got, self.command, self.wanted) = (0, None, 0);
            self.out.clear();
            return;
        }
        self.busy_until = now + BUSY;
        if let Some(b) = self.out.pop_front() {
            self.reply = b != 0;
            return;
        }
        let bit = v >> 1 & 1;
        self.reply = bit != 0;
        if self.command.is_some() {
            self.given = self.given << 1 | bit as u64;
            self.wanted -= 1;
        } else {
            self.got = self.got.max(1) << 1 | bit as u32;
            if self.got < 16 {
                return;
            }
            let c = (self.got & 15) as u8;
            (self.got, self.given) = (0, 0);
            self.command = Some(c);
            self.wanted = match c {
                9 | 12 | 13 => 4,
                10 => 64,
                15 => 8,
                _ => 0,
            };
        }
        if self.wanted == 0 {
            let c = self.command.take().unwrap_or(0);
            self.run(c, now, protected);
        }
    }

    fn run(&mut self, command: u8, now: u64, protected: bool) {
        let given = self.given;
        match command {
            0 => self.reset(),
            1 => {
                let heard = |i: usize| (self.open[i] && !self.heard[i].is_empty()) as u32;
                let v = (!self.keys.is_empty() || self.last.is_some()) as u32 | (self.beep.on() as u32) << 1 | heard(0) << 4 | heard(1) << 5 | (protected as u32) << 6;
                self.answer(v, 8);
            }
            2 | 3 => self.open[command as usize - 2] = true,
            4 | 5 => self.open[command as usize - 4] = false,
            6 | 7 => {
                let i = command as usize - 6;
                let n = if self.open[i] { self.heard[i].len().min(22) } else { 0 };
                self.answer(n as u32, 8);
                for _ in 0..n {
                    let b = self.heard[i].pop_front().unwrap();
                    self.answer(b as u32, 8);
                }
            }
            8 => {
                let n = self.keys.len() as u32;
                self.answer((self.last.is_some() as u32) << 3 | n, 4);
                for i in 0..n {
                    let (k, s) = (self.keys.pop_front().unwrap(), self.shifts.pop_front().unwrap());
                    let lost = self.lost && i == n - 1;
                    self.answer((lost as u32) << 3 | s as u32, 4);
                    self.answer(k as u32, 8);
                }
                self.lost = false;
            }
            9 => self.answer(self.rows[given as usize & 7] as u32, 8),
            10 => self.beep.start(given.to_be_bytes(), now),
            11 => self.beep.stop(),
            // (How sensitive the Microdrives are, and the baud rate it hears at.)
            12 | 13 => {}
            14 => {
                let v = self.beep.random() as u32;
                self.answer(v, 16);
            }
            _ => self.answer(given as u32, 8),
        }
    }
}

/// BEEP. The 8049 counts loops of 32 of its cycles, 43.6 µs, for pitches and lengths alike.
#[derive(Default, Clone)]
pub struct Beep {
    pitch: [u8; 2],
    interval: u16,
    duration: u16,
    step: i8,
    wrap: u8,
    /// How much is added at random to each pitch, and to each half of a wave.
    pub random: u8,
    fuzz: u8,

    sounding: bool,
    high: bool,
    now: u8,
    direction: i8,
    wraps: u8,
    /// When the wave turns, the pitch changes and it all ends, in elevenths of the 68008's clocks.
    turn: u64,
    change: u64,
    end: u64,
    pub noise: u16,
}
sync_fields!(Beep { pitch, interval, duration, step, wrap, random, fuzz, sounding, high, now, direction, wraps, turn, change, end, noise });

/// A loop in elevenths of a clock: 32 × 15 / 11 MHz.
const LOOP: u64 = 3600;

impl Beep {
    pub fn on(&self) -> bool {
        self.sounding
    }
    pub fn level(&self) -> bool {
        self.sounding && self.high
    }
    pub fn stop(&mut self) {
        (self.sounding, self.high) = (false, false);
    }
    fn random(&mut self) -> u16 {
        // (Its own generator isn't known; anything that looks random will do, so long as it repeats.)
        for _ in 0..16 {
            let n = self.noise.max(1);
            self.noise = n >> 1 ^ if n & 1 != 0 { 0xB400 } else { 0 };
        }
        self.noise
    }
    fn some(&mut self, how: u8) -> u8 {
        if how > 7 { (self.random() & ((1 << (how - 7)) - 1)) as u8 } else { 0 }
    }

    /// The ROM's eight bytes.
    fn start(&mut self, p: [u8; 8], now: u64) {
        self.pitch = [p[0], p[1]];
        (self.interval, self.duration) = (u16::from_le_bytes([p[2], p[3]]) & 0x7FFF, u16::from_le_bytes([p[4], p[5]]) & 0x7FFF);
        (self.step, self.wrap) = ((p[6] as i8) >> 4, p[6] & 15);
        (self.random, self.fuzz) = (p[7] >> 4, p[7] & 15);
        self.now = self.pitch[(self.step < 0) as usize];
        (self.direction, self.wraps, self.sounding, self.high) = (1, self.wrap, true, true);
        let t = now * 11;
        self.end = if self.duration == 0 { u64::MAX } else { t + self.duration as u64 * LOOP };
        self.change = if self.interval == 0 { u64::MAX } else { t + self.interval as u64 * LOOP };
        self.turn = t;
        self.half();
    }
    /// How long until the wave next turns.
    fn half(&mut self) {
        let p = self.now.wrapping_add(self.some(self.fuzz)).wrapping_sub(1) as u64;
        self.turn += (10 * p + 106) * LOOP / 10;
    }
    fn change_pitch(&mut self) {
        let [a, b] = self.pitch;
        if self.step == -8 {
            self.now = self.now.wrapping_sub(8);
        } else {
            let by = self.step as i16 * self.direction as i16;
            let to = self.now.wrapping_add(by as u8);
            if to > a.min(b) && to < a.max(b) {
                self.now = to;
            } else if self.wraps > 0 {
                self.now = if by < 0 { b } else { a };
                if self.wraps < 15 {
                    self.wraps -= 1;
                }
            } else {
                (self.now, self.wraps, self.direction) = (to, self.wrap, -self.direction);
            }
        }
        self.now = self.now.wrapping_add(self.some(self.random));
    }
    /// The clock at which it next does something.
    pub fn next(&self, now: u64) -> u64 {
        if self.sounding { (self.turn.min(self.change).min(self.end) / 11 + 1).max(now + 1) } else { u64::MAX }
    }
    pub fn run(&mut self, now: u64) {
        let t = now * 11;
        while self.sounding && self.turn.min(self.change).min(self.end) <= t {
            if self.end <= t {
                self.stop();
            } else if self.turn <= self.change {
                self.high = !self.high;
                self.half();
            } else {
                self.change += self.interval as u64 * LOOP;
                self.change_pitch();
            }
        }
    }
    pub fn describe(&self) -> serde_json::Value {
        serde_json::json!({"on": self.sounding, "pitch": self.now, "pitches": self.pitch, "interval": self.interval, "duration": self.duration, "step": self.step, "wrap": self.wrap, "random": self.random, "fuzz": self.fuzz})
    }
}
