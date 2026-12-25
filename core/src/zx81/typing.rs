//! Types text at a keyboard whose keys are whole words. What a line's keys are depends on what the ROM
//! wants when it gets there, so it's worked out then; and each key's held until the ROM's had it.

use super::bus::Bus;
use crate::state::{State, Sync};
use std::collections::VecDeque;

/// With SHIFT, in a key's code.
pub const SHIFTED: u16 = 0x100;
pub const ENTER: u16 = 0x60;
/// What waits half a second, and what waits as long as it takes for the ROM to want a key.
const PAUSE: u8 = 1;
pub const PATIENCE: char = '\u{2}';

#[derive(Default)]
pub struct Typist {
    text: VecDeque<u8>,
    keys: VecDeque<u16>,
    pub rows: [u8; 8],
    now: u16,
    /// Where it is in pressing a key: 0 is between them.
    phase: u8,
    wait: u8,
    /// How many keys the ROM had had when this went down, and times it's been tried.
    taken: u32,
    tries: u8,
    /// How long the ROM hasn't wanted a key.
    since: u16,
    patient: bool,
    /// It isn't the ROM that's reading the keys.
    hasty: bool,
}

const UP: u8 = 20;

impl Typist {
    pub fn add(&mut self, t: &str) {
        self.text.extend(t.replace('\r', "").bytes());
    }
    pub fn busy(&self) -> bool {
        !self.text.is_empty() || !self.keys.is_empty() || self.phase > 0 || self.wait > 0
    }

    /// A frame goes by.
    pub fn next(&mut self, b: &Bus) {
        if self.wait > 0 {
            self.wait -= 1;
            return;
        }
        if self.phase > 0 {
            return self.press(b);
        }
        if self.text.is_empty() && self.keys.is_empty() {
            return;
        }
        if b.waiting {
            (self.since, self.hasty, self.patient) = (0, false, false);
        } else {
            self.since = self.since.saturating_add(1);
            if self.patient || self.since < if self.hasty { 3 } else { 150 } {
                return;
            }
            self.hasty = true;
        }
        if self.keys.is_empty() {
            match self.text[0] {
                PAUSE => {
                    self.text.pop_front();
                    self.wait = 25;
                    return;
                }
                c if c == PATIENCE as u8 => {
                    self.text.pop_front();
                    self.patient = true;
                    return;
                }
                _ => self.line(b),
            }
        }
        if let Some(k) = self.keys.pop_front() {
            (self.now, self.phase) = (k, 1);
            self.press(b);
        }
    }

    /// Works out the keys for the next line of text.
    fn line(&mut self, b: &Bus) {
        let n = self.text.iter().position(|c| *c < 8 || *c == b'\n').unwrap_or(self.text.len());
        let line: Vec<u8> = self.text.drain(..n).collect();
        let line = String::from_utf8_lossy(&line).into_owned();
        let (flags, flagx) = (b.peek(0x4001), b.peek(if b.basic.zx80 { 0x4019 } else { 0x402D }));
        // (Each means the opposite of the other by this one.)
        let command = (flags & 4 != 0) == b.basic.zx80;
        let codes = match (b.waiting, flagx & 0x20 != 0) {
            (true, false) => b.basic.tokenise(&line, command, false).ok(),
            // (Numbers can be whole expressions; strings are what they are.)
            (true, true) if flagx & 0x40 != 0 => b.basic.tokenise(&line, false, false).ok(),
            _ => None,
        };
        let codes = codes.unwrap_or_else(|| b.basic.plain(&line));
        self.keys.extend(b.basic.keys(&codes));
        if self.text.front() == Some(&b'\n') {
            self.text.pop_front();
            self.keys.push_back(ENTER);
        }
    }

    fn press(&mut self, b: &Bus) {
        let (shift, k) = (self.now & SHIFTED != 0, self.now as u8);
        self.rows = [0; 8];
        // SHIFT goes down before its key and up after it, or it could be looked at in between.
        self.rows[0] = shift as u8;
        match self.phase {
            1 => {
                self.taken = b.taken;
                self.phase = if shift { 2 } else { 3 };
                if !shift {
                    self.press_key(k);
                }
            }
            2..UP => {
                let long = if self.hasty { self.phase >= 5 } else { self.phase >= 14 };
                if b.taken != self.taken || long {
                    if b.taken == self.taken && b.waiting && self.tries < 3 {
                        self.tries += 1;
                        self.keys.push_front(self.now);
                    } else {
                        self.tries = 0;
                    }
                    self.phase = UP;
                } else {
                    self.phase += 1;
                    self.press_key(k);
                }
            }
            _ => {
                self.rows = [0; 8];
                self.phase += 1;
                // (The ROMs won't have another until there's been none for five frames.)
                if self.phase > UP + 6 {
                    self.phase = 0;
                }
            }
        }
    }
    fn press_key(&mut self, k: u8) {
        self.rows[k as usize >> 4] |= 1 << (k & 7);
    }
}
impl Sync for Typist {
    fn sync(&mut self, s: &mut State) {
        s.deque(&mut self.text, 1 << 20);
        s.deque(&mut self.keys, 1 << 20);
        self.rows.sync(s);
        self.now.sync(s);
        self.phase.sync(s);
        self.wait.sync(s);
        self.taken.sync(s);
        self.tries.sync(s);
        self.since.sync(s);
        self.patient.sync(s);
        self.hasty.sync(s);
    }
}
