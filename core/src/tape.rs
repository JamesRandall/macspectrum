//! Tapes: TZX, TAP, CSW and WAV, as the edges the computer hears; and
//! what's saved to one, as a TZX. Times are in the machine's own T states.

use crate::state::{State, Sync};
use flate2::read::ZlibDecoder;
use std::io::Read;

/// The top bit is the level; the rest is how long. No time at all stops the tape (and with the top bit, only for a 48K machine).
const HIGH: u32 = 1 << 31;

#[derive(Clone, Debug)]
pub struct Block {
    /// The first pulse.
    pub pulse: usize,
    pub at: u64,
    pub name: String,
    /// What's in it, if it's bytes.
    pub data: Vec<u8>,
}

#[derive(Default)]
pub struct Tape {
    pub pulses: Vec<u32>,
    pub blocks: Vec<Block>,
    /// When each 4096th pulse starts, to find a time quickly.
    index: Vec<u64>,
    pub length: u64,
}

/// Makes a tape, an edge at a time.
pub struct Builder {
    t: Tape,
    level: bool,
    /// What a file's times are multiplied and divided by to be the machine's.
    pub scale: (u64, u64),
    hz: u64,
}

impl Builder {
    pub fn new(hz: u64) -> Builder {
        Builder { t: Tape::default(), level: false, scale: (1, 1), hz }
    }
    pub fn finish(self) -> Tape {
        self.t.indexed()
    }
    pub fn pulse(&mut self, t: u64) {
        let mut d = t * self.scale.0 / self.scale.1;
        self.level = !self.level;
        self.t.length += d;
        while d > 0 {
            let part = d.min(0x7FFF_FFFF);
            self.t.pulses.push(if self.level { HIGH } else { 0 } | part as u32);
            d -= part;
        }
    }
    /// Something starts here, with a name to show.
    pub fn begin(&mut self, name: String, data: Vec<u8>) {
        self.t.blocks.push(Block { pulse: self.t.pulses.len(), at: self.t.length, name, data });
    }
    /// The last edge finishes, then it's quiet.
    pub fn pause(&mut self, ms: u64) {
        if ms == 0 {
            return;
        }
        self.pulse(3500);
        if self.level {
            self.pulse(3500);
        }
        self.level = true;
        self.pulse(ms * 3500);
    }
    fn stop(&mut self) {
        self.t.pulses.push(0);
    }
    fn stop_if_48k(&mut self) {
        self.t.pulses.push(HIGH);
    }
    /// A block as the Spectrum's ROM saves it.
    pub fn standard(&mut self, data: &[u8], pause: u64) {
        self.begin(describe(data), data.to_vec());
        for _ in 0..if data.first().is_some_and(|f| *f < 128) { 8063 } else { 3223 } {
            self.pulse(2168);
        }
        self.pulse(667);
        self.pulse(735);
        self.bits(data, 8, 855, 1710);
        self.pause(pause);
    }
    fn bits(&mut self, d: &[u8], used: u8, zero: u64, one: u64) {
        for (i, b) in d.iter().enumerate() {
            let n = if i + 1 == d.len() && (1..8).contains(&used) { used } else { 8 };
            for k in 0..n {
                let t = if b << k & 0x80 != 0 { one } else { zero };
                self.pulse(t);
                self.pulse(t);
            }
        }
    }
}

struct Reader<'a> {
    d: &'a [u8],
    at: usize,
}
impl<'a> Reader<'a> {
    fn take(&mut self, n: usize) -> Result<&'a [u8], String> {
        let r = self.d.get(self.at..self.at.saturating_add(n)).ok_or("The tape’s file ends too soon.")?;
        self.at += n;
        Ok(r)
    }
    fn n(&mut self, bytes: usize) -> Result<u64, String> {
        Ok(self.take(bytes)?.iter().rev().fold(0, |v, b| v << 8 | *b as u64))
    }
}

fn tap(d: &[u8], b: &mut Builder) -> Result<(), String> {
    let mut r = Reader { d, at: 0 };
    while r.at < d.len() {
        let n = r.n(2)? as usize;
        let data = r.take(n).map_err(|_| "That isn’t a tape: they’re TZX, TAP, CSW or WAV.")?;
        if n > 0 {
            b.standard(data, 1000);
        }
    }
    Ok(())
}
/// Whether it could be a TAP: blocks that exactly fill it, with checksums that work.
pub fn is_tap(d: &[u8]) -> bool {
    let (mut at, mut good) = (0, 0);
    while at + 2 <= d.len() {
        let n = word(d, at) as usize;
        let Some(b) = d.get(at + 2..at + 2 + n) else { return false };
        good += (n > 1 && b.iter().fold(0, |a, b| a ^ b) == 0) as u32;
        at += 2 + n;
    }
    at == d.len() && good > 0
}
fn word(d: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([d[at], d[at + 1]])
}

impl Tape {
    pub fn is(d: &[u8]) -> bool {
        d.starts_with(b"ZXTape!\x1A") || d.starts_with(b"Compressed Square Wave\x1A") || d.starts_with(b"RIFF") && d.get(8..12) == Some(b"WAVE")
    }

    /// `hz` is the machine's clock.
    pub fn open(d: &[u8], hz: u64) -> Result<Tape, String> {
        let mut b = Builder::new(hz);
        if d.starts_with(b"ZXTape!\x1A") {
            // Its times are in a 48K's T states. (The 128's clock is so close that everyone uses them as they are.)
            if hz < 3_400_000 {
                b.scale = (hz, 3_500_000);
            }
            tzx(d, &mut b)?;
        } else if d.starts_with(b"Compressed Square Wave\x1A") {
            csw(d, &mut b)?;
        } else if d.starts_with(b"RIFF") {
            wav(d, &mut b)?;
        } else {
            tap(d, &mut b)?;
        }
        if b.t.pulses.is_empty() {
            return Err("There’s nothing on that tape.".into());
        }
        Ok(b.t.indexed())
    }

    fn indexed(mut self) -> Tape {
        let mut at = 0;
        for (i, p) in self.pulses.iter().enumerate() {
            if i % 4096 == 0 {
                self.index.push(at);
            }
            at += (p & !HIGH) as u64;
        }
        self.length = at;
        self
    }

    /// The pulse playing at a time, and when it started.
    fn find(&self, t: u64) -> (usize, u64) {
        let k = self.index.partition_point(|x| *x <= t).saturating_sub(1);
        let (mut i, mut at) = (k * 4096, self.index.get(k).copied().unwrap_or(0));
        while let Some(p) = self.pulses.get(i) {
            let d = (p & !HIGH) as u64;
            if at + d > t {
                break;
            }
            at += d;
            i += 1;
        }
        (i, at)
    }

    /// The files on it that a Spectrum would see, by their headers.
    pub fn files(&self) -> Vec<File> {
        let mut out: Vec<File> = vec![];
        for b in &self.blocks {
            if let Some(h) = Header::of(&b.data) {
                out.push(File { header: h, at: b.at });
            }
        }
        out
    }
}

pub struct File {
    pub header: Header,
    pub at: u64,
}

/// What a header block says about the one after it.
#[derive(Clone, Debug)]
pub struct Header {
    /// 0 is a program, 1 an array of numbers, 2 of strings, 3 code.
    pub kind: u8,
    pub name: String,
    pub length: u16,
    /// A program's autostart line (from 32768, none) or where code goes.
    pub first: u16,
    /// Where a program's variables start.
    pub second: u16,
}
impl Header {
    /// With its flag and checksum.
    pub fn of(d: &[u8]) -> Option<Header> {
        (d.len() == 19 && d[0] == 0 && d[1] < 4).then(|| Header { kind: d[1], name: d[2..12].iter().map(|c| crate::zxbasic::character(*c)).collect::<String>().trim().into(), length: word(d, 12), first: word(d, 14), second: word(d, 16) })
    }
    pub fn kind_name(&self) -> &'static str {
        ["Program", "Number array", "Character array", "Bytes"][self.kind as usize & 3]
    }
}

fn describe(d: &[u8]) -> String {
    if let Some(h) = Header::of(d) {
        return format!("{}: {}", h.kind_name(), if h.name.is_empty() { "unnamed" } else { &h.name });
    }
    match d.first() {
        Some(0xFF) => format!("Data, {} bytes", d.len().saturating_sub(2)),
        _ => format!("{} bytes", d.len()),
    }
}

fn tzx(d: &[u8], b: &mut Builder) -> Result<(), String> {
    let mut r = Reader { d, at: 10 };
    let mut repeat: Option<(usize, u64)> = None;
    let mut calls: Option<(usize, Vec<i16>)> = None;
    let mut starts = vec![];
    // (Where each block is, for the ones that jump.)
    {
        let mut s = Reader { d, at: 10 };
        while s.at < d.len() {
            starts.push(s.at);
            if skip(&mut s).is_err() {
                break;
            }
        }
    }
    let mut steps = 0;
    while r.at < d.len() {
        steps += 1;
        if steps > 100_000 || b.t.pulses.len() > 200_000_000 {
            return Err("That tape goes round for ever.".into());
        }
        let here = starts.iter().position(|s| *s == r.at).unwrap_or(0);
        let id = r.n(1)?;
        match id {
            0x10 => {
                let (pause, n) = (r.n(2)?, r.n(2)? as usize);
                let data = r.take(n)?;
                b.standard(data, pause);
            }
            0x11 => {
                let p: Vec<u64> = (0..6).map(|_| r.n(2)).collect::<Result<_, _>>()?;
                let (used, pause, n) = (r.n(1)? as u8, r.n(2)?, r.n(3)? as usize);
                let data = r.take(n)?;
                b.begin(describe(data), data.to_vec());
                for _ in 0..p[5] {
                    b.pulse(p[0]);
                }
                b.pulse(p[1]);
                b.pulse(p[2]);
                b.bits(data, used, p[3], p[4]);
                b.pause(pause);
            }
            0x12 => {
                let (t, n) = (r.n(2)?, r.n(2)?);
                b.begin("Tone".into(), vec![]);
                for _ in 0..n {
                    b.pulse(t);
                }
            }
            0x13 => {
                let n = r.n(1)?;
                b.begin("Pulses".into(), vec![]);
                for _ in 0..n {
                    let t = r.n(2)?;
                    b.pulse(t);
                }
            }
            0x14 => {
                let (zero, one, used, pause, n) = (r.n(2)?, r.n(2)?, r.n(1)? as u8, r.n(2)?, r.n(3)? as usize);
                let data = r.take(n)?;
                b.begin(format!("Pure data, {n} bytes"), data.to_vec());
                b.bits(data, used, zero, one);
                b.pause(pause);
            }
            0x15 => {
                let (t, pause, used, n) = (r.n(2)?, r.n(2)?, r.n(1)? as u8, r.n(3)? as usize);
                let data = r.take(n)?;
                b.begin("Recording".into(), vec![]);
                let (mut run, mut was) = (0, None);
                for (i, byte) in data.iter().enumerate() {
                    let bits = if i + 1 == n && (1..8).contains(&used) { used } else { 8 };
                    for k in 0..bits {
                        let v = byte << k & 0x80 != 0;
                        if was.is_some_and(|w| w != v) {
                            b.level = v;
                            b.pulse(run * t);
                            run = 0;
                        }
                        was = Some(v);
                        run += 1;
                    }
                }
                if let Some(w) = was {
                    b.level = !w;
                    b.pulse(run * t);
                }
                b.pause(pause);
            }
            0x18 => {
                let n = r.n(4)? as usize;
                let mut c = Reader { d: r.take(n)?, at: 0 };
                let (pause, rate, how) = (c.n(2)?, c.n(3)?, c.n(1)?);
                c.n(4)?;
                b.begin("Recording".into(), vec![]);
                let was = b.scale;
                b.scale = (b.hz, rate.max(1));
                rle(&c.d[c.at..], how, b)?;
                b.scale = was;
                b.pause(pause);
            }
            0x19 => {
                let n = r.n(4)? as usize;
                let g = r.take(n)?;
                generalised(g, b)?;
            }
            0x20 => {
                let ms = r.n(2)?;
                b.begin(if ms == 0 { "Stop the tape".into() } else { format!("Pause, {:.1} s", ms as f64 / 1000.0) }, vec![]);
                if ms == 0 { b.stop() } else { b.pause(ms) }
            }
            0x23 => {
                let to = here as i64 + r.n(2)? as u16 as i16 as i64;
                r.at = *starts.get(to.max(0) as usize).ok_or("That tape jumps to nowhere.")?;
            }
            0x24 => repeat = Some((r.at + 2, r.n(2)?)),
            0x25 => {
                if let Some((at, n)) = repeat {
                    if n > 1 {
                        repeat = Some((at, n - 1));
                        r.at = at;
                    } else {
                        repeat = None;
                    }
                }
            }
            0x26 => {
                let n = r.n(2)?;
                let mut l: Vec<i16> = (0..n).map(|_| r.n(2).map(|v| v as u16 as i16)).collect::<Result<_, _>>()?;
                l.reverse();
                if let Some(first) = l.pop() {
                    calls = Some((here, l));
                    r.at = *starts.get((here as i64 + first as i64).max(0) as usize).ok_or("That tape jumps to nowhere.")?;
                }
            }
            0x27 => {
                if let Some((from, l)) = &mut calls {
                    let to = match l.pop() {
                        Some(n) => *from as i64 + n as i64,
                        None => *from as i64 + 1,
                    };
                    r.at = starts.get(to.max(0) as usize).copied().unwrap_or(d.len());
                }
            }
            0x2A => {
                r.at += 4;
                b.begin("Stop the tape, on a 48K".into(), vec![]);
                b.stop_if_48k();
            }
            0x2B => {
                r.n(4)?;
                b.level = r.n(1)? == 0;
            }
            _ => {
                r.at -= 1;
                if skip(&mut r).is_err() {
                    break;
                }
            }
        }
    }
    Ok(())
}

/// Passes over a block.
fn skip(r: &mut Reader) -> Result<(), String> {
    let id = r.n(1)?;
    let n = match id {
        0x10 => { r.n(2)?; r.n(2)? }
        0x11 => { r.take(15)?; r.n(3)? }
        0x12 => 4,
        0x13 => r.n(1)? * 2,
        0x14 => { r.take(7)?; r.n(3)? }
        0x15 => { r.take(5)?; r.n(3)? }
        0x18 | 0x19 | 0x2A | 0x2B => r.n(4)?,
        0x20 | 0x23 | 0x24 => 2,
        0x21 | 0x30 => r.n(1)?,
        0x22 | 0x25 | 0x27 => 0,
        0x26 => r.n(2)? * 2,
        0x28 | 0x32 => r.n(2)?,
        0x31 => { r.n(1)?; r.n(1)? }
        0x33 => r.n(1)? * 3,
        0x34 => 8,
        0x35 => { r.take(16)?; r.n(4)? }
        0x40 => { r.n(1)?; r.n(3)? }
        0x5A => 9,
        // Anything newer says how long it is.
        _ => r.n(4)?,
    };
    r.take(n as usize).map(|_| ())
}

fn generalised(d: &[u8], b: &mut Builder) -> Result<(), String> {
    let mut r = Reader { d, at: 0 };
    let pause = r.n(2)?;
    let (totp, npp, asp) = (r.n(4)?, r.n(1)? as usize, r.n(1)? as usize);
    let (totd, npd, asd) = (r.n(4)?, r.n(1)? as usize, r.n(1)? as usize);
    let count = |n: usize| if n == 0 { 256 } else { n };
    let table = |r: &mut Reader, n: usize, pulses: usize| -> Result<Vec<(u8, Vec<u64>)>, String> {
        (0..n).map(|_| Ok((r.n(1)? as u8, (0..pulses).map(|_| r.n(2)).collect::<Result<_, String>>()?))).collect()
    };
    let play = |b: &mut Builder, (flags, l): &(u8, Vec<u64>)| {
        // (A pulse flips the level first.)
        match flags & 3 {
            1 => b.level = !b.level,
            2 => b.level = true,
            3 => b.level = false,
            _ => {}
        }
        for t in l.iter().take_while(|t| **t > 0) {
            b.pulse(*t);
        }
    };
    b.begin("Data (generalised)".into(), vec![]);
    if totp > 0 {
        let t = table(&mut r, count(asp), npp)?;
        for _ in 0..totp {
            let (s, n) = (r.n(1)? as usize, r.n(2)?);
            let s = t.get(s).ok_or("That tape’s damaged.")?;
            for _ in 0..n {
                play(b, s);
            }
        }
    }
    if totd > 0 {
        let n = count(asd);
        let t = table(&mut r, n, npd)?;
        let bits = usize::BITS - (n - 1).leading_zeros();
        let bits = bits.max(1) as usize;
        let data = &d[r.at..];
        for i in 0..totd as usize {
            let v = (0..bits).fold(0, |v, k| {
                let at = i * bits + k;
                v << 1 | (data.get(at / 8).copied().unwrap_or(0) >> (7 - at % 8) & 1) as usize
            });
            play(b, t.get(v).ok_or("That tape’s damaged.")?);
        }
    }
    b.pause(pause);
    Ok(())
}

fn rle(d: &[u8], how: u64, b: &mut Builder) -> Result<(), String> {
    let mut un = vec![];
    let d = if how == 2 {
        ZlibDecoder::new(d).take(1 << 30).read_to_end(&mut un).map_err(|e| e.to_string())?;
        &un[..]
    } else {
        d
    };
    let mut r = Reader { d, at: 0 };
    while r.at < d.len() {
        let n = match r.n(1)? {
            0 => r.n(4)?,
            n => n,
        };
        b.pulse(n);
    }
    Ok(())
}

fn csw(d: &[u8], b: &mut Builder) -> Result<(), String> {
    let mut r = Reader { d, at: 23 };
    let major = r.n(1)?;
    r.n(1)?;
    let (rate, how, flags);
    if major == 1 {
        (rate, how, flags) = (r.n(2)?, r.n(1)?, r.n(1)?);
        r.n(3)?;
    } else {
        rate = r.n(4)?;
        r.n(4)?;
        (how, flags) = (r.n(1)?, r.n(1)?);
        let extra = r.n(1)? as usize;
        r.take(16 + extra)?;
    }
    b.level = flags & 1 == 0;
    b.scale = (b.hz, rate.max(1));
    b.begin("Recording".into(), vec![]);
    rle(&d[r.at..], how, b)
}

fn wav(d: &[u8], b: &mut Builder) -> Result<(), String> {
    let mut r = Reader { d, at: 12 };
    let (mut channels, mut rate, mut bits, mut kind) = (1usize, 44_100, 8usize, 1);
    while r.at + 8 <= d.len() {
        let id = r.take(4)?;
        let n = (r.n(4)? as usize).min(d.len() - r.at);
        let c = r.take(n)?;
        r.at += n & 1;
        if id == b"fmt " {
            let mut f = Reader { d: c, at: 0 };
            (kind, channels, rate) = (f.n(2)?, f.n(2)?.max(1) as usize, f.n(4)?.max(1));
            f.n(6)?;
            bits = f.n(2)? as usize;
        } else if id == b"data" {
            if !matches!((kind, bits), (1 | 0xFFFE, 8 | 16 | 24) | (3, 32)) {
                return Err("That WAV’s in a format MacSpectrum can’t read: use 8 or 16 bits.".into());
            }
            let size = bits / 8 * channels;
            let samples = c.chunks_exact(size).map(|s| match bits {
                8 => s[0] as f32 - 128.0,
                16 => i16::from_le_bytes([s[0], s[1]]) as f32 / 256.0,
                24 => i16::from_le_bytes([s[1], s[2]]) as f32 / 256.0,
                _ => f32::from_le_bytes([s[0], s[1], s[2], s[3]]) * 128.0,
            });
            b.begin("Recording".into(), vec![]);
            b.scale = (b.hz, rate);
            // Off centre, or hissing: follow the middle, and want a real swing.
            let (mut mid, mut level, mut run) = (0f32, false, 0u64);
            let mut peak = 8f32;
            for v in samples {
                mid += (v - mid) * 0.002;
                let x = v - mid;
                peak = (peak * 0.9995).max(x.abs()).max(4.0);
                if (level && x < -peak * 0.12) || (!level && x > peak * 0.12) {
                    b.level = !level;
                    if run > 0 {
                        b.pulse(run);
                    }
                    level = !level;
                    run = 0;
                }
                run += 1;
            }
            b.level = !level;
            b.pulse(run);
        }
    }
    Ok(())
}

/// The tape deck.
#[derive(Default)]
pub struct Deck {
    pub tape: Option<std::sync::Arc<Tape>>,
    pub motor: bool,
    pub playing: bool,
    pub recording: bool,
    pulse: usize,
    left: u64,
    pub at: u64,
    pub level: bool,
    now: u64,
    /// What's being saved: how long between edges.
    recorded: Vec<u32>,
    last_edge: u64,
    out: bool,
    /// Edges the program has listened to: it's loading.
    pub heard: u64,
    /// Stop where a tape says a 48K machine should.
    pub is_48k: bool,
}

impl Sync for Deck {
    fn sync(&mut self, s: &mut State) {
        self.motor.sync(s);
        self.playing.sync(s);
        self.recording.sync(s);
        self.pulse.sync(s);
        self.left.sync(s);
        self.at.sync(s);
        self.level.sync(s);
        self.now.sync(s);
        self.last_edge.sync(s);
        self.out.sync(s);
        // (It's as long as it was then; what's come since goes.)
        let mut n = self.recorded.len();
        n.sync(s);
        if s.loading() {
            self.recorded.truncate(n);
        }
    }
}

impl Deck {
    /// For a machine that can't stop it: people had to.
    pub fn always_on(is_48k: bool) -> Deck {
        Deck { motor: true, is_48k, ..Deck::default() }
    }
    pub fn insert(&mut self, t: Option<std::sync::Arc<Tape>>) {
        self.playing = t.is_some();
        self.recording = false;
        self.tape = t;
        self.seek(0);
    }

    /// Winds it to a time.
    pub fn seek(&mut self, t: u64) {
        let Some(tape) = &self.tape else {
            (self.pulse, self.left, self.at) = (0, 0, 0);
            return;
        };
        let (i, start) = tape.find(t);
        self.pulse = i;
        self.at = t.min(tape.length);
        self.left = tape.pulses.get(i).map_or(0, |p| (p & !HIGH) as u64 - (self.at - start).min((p & !HIGH) as u64));
        self.level = tape.pulses.get(i).is_some_and(|p| p & HIGH != 0);
    }

    pub fn running(&self) -> bool {
        self.motor && self.playing && !self.recording && self.tape.is_some()
    }

    /// Brings it up to now.
    #[inline]
    pub fn run(&mut self, now: u64) {
        let mut d = now.saturating_sub(self.now);
        self.now = self.now.max(now);
        if !self.running() {
            return;
        }
        let tape = self.tape.as_ref().unwrap();
        while d > 0 {
            if self.left > d {
                self.left -= d;
                self.at += d;
                return;
            }
            d -= self.left;
            self.at += self.left;
            self.pulse += 1;
            let Some(p) = tape.pulses.get(self.pulse) else {
                (self.left, self.playing) = (0, false);
                return;
            };
            self.left = (p & !HIGH) as u64;
            if self.left == 0 && p & HIGH != 0 && !self.is_48k {
                continue;
            }
            if self.left == 0 {
                // It asks to be stopped here.
                self.playing = false;
                self.pulse += 1;
                self.left = tape.pulses.get(self.pulse).map_or(0, |p| (p & !HIGH) as u64);
                return;
            }
            self.level = p & HIGH != 0;
        }
    }

    pub fn set_motor(&mut self, now: u64, on: bool) {
        self.run(now);
        if on && !self.motor {
            self.last_edge = now;
        }
        if !on && self.motor && self.recording {
            self.recorded.push((now - self.last_edge).min(HIGH as u64 - 1) as u32);
        }
        self.motor = on;
    }

    pub fn write(&mut self, now: u64, level: bool) {
        if level != self.out && self.motor && self.recording {
            self.recorded.push((now - self.last_edge).min(HIGH as u64 - 1) as u32);
            self.last_edge = now;
        }
        self.out = level;
    }

    pub fn record(&mut self, on: bool) {
        self.recording = on;
        if on {
            self.recorded.clear();
        }
    }
    /// Records a block as the ROM would have saved it, at once.
    pub fn record_block(&mut self, now: u64, d: &[u8]) {
        self.recorded.push((now - self.last_edge).clamp(1, HIGH as u64 - 1) as u32);
        self.recorded.extend(std::iter::repeat_n(2168, if d.first().is_some_and(|f| *f < 128) { 8063 } else { 3223 }));
        self.recorded.extend([667, 735]);
        for b in d {
            for k in 0..8 {
                let t = if b << k & 0x80 != 0 { 1710 } else { 855 };
                self.recorded.extend([t, t]);
            }
        }
        self.recorded.push(3_500_000);
        self.last_edge = now;
    }
    /// The next block on the tape, if it's one the ROM could load: its number.
    pub fn next_rom_block(&self) -> Option<usize> {
        let t = self.tape.as_ref()?;
        let b = &t.blocks;
        let here = b.iter().rposition(|b| b.at <= self.at);
        for i in here.unwrap_or(0)..b.len() {
            let p = t.pulses.get(b[i].pulse).map_or(0, |p| p & !HIGH);
            let is_rom = !b[i].data.is_empty() && (1700..2700).contains(&p);
            // (There has to be enough of its leader left to hear.)
            if Some(i) == here && self.at > b[i].at + if is_rom { 2168 * 2000 } else { 0 } {
                continue;
            }
            if is_rom {
                return Some(i);
            }
            if !(b[i].name.starts_with("Pause") || b[i].name.starts_with("Stop")) {
                return None;
            }
        }
        None
    }
    /// Winds it past a block.
    pub fn skip_block(&mut self, i: usize) {
        if let Some(t) = self.tape.clone() {
            self.seek(t.blocks.get(i + 1).map_or(t.length, |b| b.at));
        }
    }
    pub fn recorded_time(&self) -> u64 {
        self.recorded.iter().map(|p| *p as u64).sum()
    }
    /// What's been saved, as a TZX.
    pub fn finish_recording(&mut self, hz: u64) -> Option<Vec<u8>> {
        self.recording = false;
        let p = std::mem::take(&mut self.recorded);
        (p.len() > 100).then(|| to_tzx(&p, hz))
    }
    pub fn output(&self) -> bool {
        self.out
    }
}

/// Finds the ROM's own sort of blocks in pulses, so other emulators can read
/// them. Anything else is kept as it sounded.
pub fn to_tzx(p: &[u32], hz: u64) -> Vec<u8> {
    let mut out = b"ZXTape!\x1A\x01\x14".to_vec();
    let near = |a: u32, b: u32| a.abs_diff(b) * 5 < b;
    let mut i = 0;
    let mut odd: Vec<u32> = vec![];
    let units = |t: u32| (t as u64 * 3_500_000 / hz).clamp(1, 65535) as u16;
    while i < p.len() {
        // A leader: a long run of the same.
        let mut n = i;
        while n + 1 < p.len() && near(p[n + 1], p[i]) {
            n += 1;
        }
        let run = n + 1 - i;
        if run < 500 || p[i] > 20_000 {
            odd.push(p[i]);
            i += 1;
            continue;
        }
        let one = (p[i + 10..i + run - 10].iter().map(|x| *x as u64).sum::<u64>() / (run as u64 - 20)) as u32;
        // Then a zero, and bytes.
        let mut k = n + 1;
        if k + 1 >= p.len() || p[k] > one * 3 / 4 {
            odd.extend(&p[i..k]);
            i = k;
            continue;
        }
        let sync = (p[k], p[k + 1]);
        k += 2;
        let (mut bits, mut zeros, mut zero_time) = (vec![], 0u64, 0u64);
        while k + 1 < p.len() && p[k] < one * 2 && p[k + 1] < one * 2 {
            let t = (p[k] + p[k + 1]) / 2;
            let bit = t > one * 3 / 4;
            if !bit {
                zeros += 1;
                zero_time += t as u64;
            }
            bits.push(bit);
            k += 2;
        }
        // (The last pulse runs into the silence after it.)
        if k < p.len() && p[k] < one * 2 {
            bits.push(p[k] > one * 3 / 4);
            k += 1;
        }
        // (And there's an edge to finish with, which isn't a bit.)
        if bits.len() % 8 == 1 && bits.len() > 8 {
            bits.pop();
        }
        let quiet = p.get(k).copied().unwrap_or(0);
        k += (quiet > 0) as usize;
        if !odd.is_empty() {
            if odd.len() > 20 {
                raw(&mut out, &odd, hz);
            }
            odd.clear();
        }
        let zero = zero_time.checked_div(zeros).unwrap_or(one as u64 / 2) as u32;
        let mut data: Vec<u8> = bits.chunks(8).map(|c| c.iter().enumerate().fold(0, |v, (i, b)| v | (*b as u8) << (7 - i))).collect();
        let used = if bits.len() % 8 == 0 { 8 } else { (bits.len() % 8) as u8 };
        if data.is_empty() {
            data.push(0);
        }
        out.push(0x11);
        for v in [units(one), units(sync.0), units(sync.1), units(zero), units(one), run.min(65535) as u16] {
            out.extend(v.to_le_bytes());
        }
        out.push(used);
        out.extend(((quiet as u64 * 1000 / hz).clamp(1, 60_000) as u16).to_le_bytes());
        out.extend(&(data.len() as u32).to_le_bytes()[..3]);
        out.extend(data);
        i = k;
    }
    if odd.len() > 20 {
        raw(&mut out, &odd, hz);
    }
    out
}

/// A CSW block, at 100 kHz.
fn raw(out: &mut Vec<u8>, p: &[u32], hz: u64) {
    let mut d = vec![];
    for t in p {
        match (*t as u64 * 100_000 / hz) as u32 {
            n @ 1..=255 => d.push(n as u8),
            n => {
                d.push(0);
                d.extend(n.max(1).to_le_bytes());
            }
        }
    }
    out.push(0x18);
    out.extend((d.len() as u32 + 10).to_le_bytes());
    out.extend(0u16.to_le_bytes());
    out.extend(&100_000u32.to_le_bytes()[..3]);
    out.push(1);
    out.extend((p.len() as u32).to_le_bytes());
    out.extend(d);
}

/// A TAP block: a flag, the bytes and a checksum.
pub fn tap_block(out: &mut Vec<u8>, flag: u8, d: &[u8]) {
    out.extend((d.len() as u16 + 2).to_le_bytes());
    out.push(flag);
    out.extend(d);
    out.push(d.iter().fold(flag, |a, b| a ^ b));
}
/// A Spectrum's header block, without its flag and checksum.
pub fn header(kind: u8, name: &str, length: u16, first: u16, second: u16) -> Vec<u8> {
    let mut h = vec![kind];
    h.extend(name.bytes().chain(std::iter::repeat(b' ')).take(10));
    for v in [length, first, second] {
        h.extend(v.to_le_bytes());
    }
    h
}
/// Code as a tape, with a loader that starts it.
pub fn code_tap(name: &str, at: u16, entry: u16, d: &[u8]) -> Vec<u8> {
    // 10 CLEAR VAL "n": LOAD ""CODE: RANDOMIZE USR VAL "n"
    let mut line = vec![0xFD, 0xB0, b'"'];
    line.extend((at.max(24000) - 1).to_string().bytes());
    line.extend([b'"', b':', 0xEF, b'"', b'"', 0xAF, b':', 0xF9, 0xC0, 0xB0, b'"']);
    line.extend(entry.to_string().bytes());
    line.extend([b'"', 0x0D]);
    let mut p = vec![0, 10];
    p.extend((line.len() as u16).to_le_bytes());
    p.extend(line);
    let mut out = vec![];
    tap_block(&mut out, 0, &header(0, name, p.len() as u16, 10, p.len() as u16));
    tap_block(&mut out, 0xFF, &p);
    tap_block(&mut out, 0, &header(3, name, d.len() as u16, at, 0x8000));
    tap_block(&mut out, 0xFF, d);
    out
}
