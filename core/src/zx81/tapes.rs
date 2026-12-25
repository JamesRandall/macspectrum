//! Programs on tape: the files people keep them in, and the sound the machines make of them.
//! A 1 is nine pulses and a 0 four, then a gap. On the ZX81 a name goes first, its last character marked.

use crate::computer::Model;
use crate::media::extension;
use crate::tape::{Builder, Tape};

use super::bus::HZ;

const PULSE: u64 = 488;
const GAP: u64 = 4225;

/// A program as it goes on tape: the bytes from $4009 (or on a ZX80, $4000) to E_LINE.
#[derive(Clone)]
pub struct Program {
    /// In the machine's own characters. The ZX80's have none.
    pub name: Vec<u8>,
    pub data: Vec<u8>,
    pub zx80: bool,
}

fn word(d: &[u8], at: usize) -> usize {
    d.get(at..at + 2).map_or(0, |b| u16::from_le_bytes([b[0], b[1]]) as usize)
}

impl Program {
    /// Reads a .p, .81, .p81, .o or .80. `name` is the file's.
    pub fn read(name: &str, d: &[u8]) -> Option<Program> {
        let ext = extension(name);
        let zx80 = matches!(ext.as_str(), "o" | "80");
        if !zx80 && !matches!(ext.as_str(), "p" | "81" | "p81") {
            return None;
        }
        if zx80 {
            let p = Program { name: vec![], data: d.to_vec(), zx80 };
            return p.sound().then_some(p);
        }
        let stem = name.rsplit_once('.').map_or(name, |n| n.0);
        let codes: Vec<u8> = stem.bytes().filter_map(|c| match c.to_ascii_uppercase() {
            c @ b'0'..=b'9' => Some(c - b'0' + 0x1C),
            c @ b'A'..=b'Z' => Some(c - b'A' + 0x26),
            _ => None,
        }).take(16).collect();
        let plain = Program { name: if codes.is_empty() { vec![0x35] } else { codes }, data: d.to_vec(), zx80 };
        if ext != "p81" && plain.sound() {
            return Some(plain);
        }
        // With its name in front.
        Program::split(d, false).filter(|p| p.sound()).or(Some(plain).filter(|p| p.sound()))
    }
    /// What came off a tape.
    fn split(d: &[u8], zx80: bool) -> Option<Program> {
        if zx80 {
            return Some(Program { name: vec![], data: d.to_vec(), zx80 });
        }
        let n = d.iter().take(128).position(|c| c & 0x80 != 0)? + 1;
        let mut name = d[..n].to_vec();
        name[n - 1] &= 0x7F;
        Some(Program { name, data: d[n..].to_vec(), zx80 })
    }
    /// Whether its system variables make sense.
    fn sound(&self) -> bool {
        let (d, v, e) = if self.zx80 { (word(&self.data, 0xC), word(&self.data, 8), word(&self.data, 0xA)) } else { (word(&self.data, 3), word(&self.data, 7), word(&self.data, 0xB)) };
        let least = self.start() as usize;
        d >= least && v >= least && e > least && e <= least + self.data.len() + 1
    }
    /// How much more there is than it says.
    fn spare(&self) -> usize {
        (self.start() as usize + self.data.len()).abs_diff(word(&self.data, if self.zx80 { 0xA } else { 0xB }))
    }
    pub fn start(&self) -> u16 {
        if self.zx80 { 0x4000 } else { 0x4009 }
    }
    /// Whether the ZX81 runs on into it once it's loaded.
    pub fn starts_itself(&self) -> bool {
        !self.zx80 && word(&self.data, 0x20) != word(&self.data, 3)
    }
    pub fn bytes(&self) -> Vec<u8> {
        let mut b = self.name.clone();
        if let Some(l) = b.last_mut() {
            *l |= 0x80;
        }
        b.extend(&self.data);
        b
    }

    pub fn tape(&self, title: String) -> Tape {
        let mut b = Builder::new(HZ);
        // (The first pulse is high whatever it's of, so make it one nothing hears.)
        b.pulse(8);
        b.pulse(HZ);
        let bytes = self.bytes();
        b.begin(title, bytes.clone());
        for byte in &bytes {
            for k in 0..8 {
                let n = if byte << k & 0x80 != 0 { 9 } else { 4 };
                for i in 1..=n {
                    b.pulse(PULSE);
                    b.pulse(if i == n { GAP + PULSE } else { PULSE });
                }
            }
        }
        b.pulse(8);
        b.pulse(HZ * 2);
        b.finish()
    }
}

pub struct Found {
    pub from: u64,
    pub to: u64,
    pub program: Program,
}

/// Whose programs are on a recording, or a TZX, if they're for one of these.
pub fn on_tape(data: &[u8]) -> Option<&'static [Model]> {
    let t = Tape::is(data).then(|| Tape::open(data, HZ).ok())??;
    // (One can pass for the other: it's the one that's as long as it says.)
    let off = |zx80| programs(&t, zx80).iter().map(|f| f.program.spare()).min();
    match (off(false), off(true)) {
        (None, None) => None,
        (Some(a), b) if b.is_none_or(|b| a <= b) => Some(&[Model::Zx81, Model::Ts1000]),
        _ => Some(&[Model::Zx80]),
    }
}

/// The programs on a tape, by ear: so a recording's as good as a file, whichever way up it is.
pub fn programs(t: &Tape, zx80: bool) -> Vec<Found> {
    let mut out = vec![];
    let (mut at, mut from, mut short, mut bits, mut byte) = (0u64, 0u64, 0u32, 0u32, 0u8);
    let mut bytes: Vec<u8> = vec![];
    for p in t.pulses.iter().map(|p| (p & 0x7FFF_FFFF) as u64).chain([HZ]) {
        if p < 60 {
        } else if p < 1500 {
            if short == 0 && bits == 0 && bytes.is_empty() {
                from = at;
            }
            short += 1;
        } else {
            // 7 or 8 edges for a 0, and 17 or 18 for a 1.
            match short {
                5..=11 => (byte, bits) = (byte << 1, bits + 1),
                12..=22 => (byte, bits) = (byte << 1 | 1, bits + 1),
                _ => {}
            }
            short = 0;
            if bits == 8 {
                bytes.push(byte);
                (bits, byte) = (0, 0);
            }
            if p > 30_000 {
                if bytes.len() > 20 {
                    if let Some(program) = Program::split(&bytes, zx80).filter(|p| p.sound()) {
                        out.push(Found { from, to: at, program });
                    }
                }
                bytes.clear();
                bits = 0;
            }
        }
        at += p;
    }
    out
}
