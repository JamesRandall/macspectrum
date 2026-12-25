//! Everything round the ZX80's and ZX81's Z80. The picture is made as the machines make it: the CPU runs
//! the display file above 32K, where opcodes without bit 6 read as NOPs and become characters, whose
//! patterns are fetched as the refresh address goes by. A television finds its own sync in what comes out.

use super::basic::Basic;
use super::printer::ZxPrinter;
use super::typing::Typist;
use crate::computer::{rgb, Input, Picture, Printer, Sound, Watch, OUTPUT_RATE};
use crate::psg::Psg;
use crate::state::{State, Sync};
use crate::tape::Deck;
use crate::z80;
use std::sync::Arc;

pub const HZ: u64 = 3_250_000;
pub const LINE: u64 = 207;
pub const WIDTH: usize = 352;
/// Where the picture starts: T states after the line's sync, and lines after the frame's.
const LEFT: i64 = 28;
const TOP: [i64; 2] = [12, 12];
/// The television. A sync pulse this long after the last starts a line, and it won't wait longer than the other.
const LINE_MIN: u64 = 170;
const LINE_MAX: u64 = 217;
/// Held down this long, sync isn't black any more: FAST does that, and the screen goes blank.
const FADES: u64 = 8300;
/// A pulse this long is the frame's, if there have been enough lines, and it won't wait for ever for that either.
const FRAME_SYNC: u64 = 300;
const LINES_MIN: u32 = 150;
const LINES_MAX: [u32; 2] = [335, 285];
/// From an interrupt's being acknowledged to the line's sync, and how long that is on a ZX81 and a ZX80.
const SYNC_AT: u64 = 16;
const SYNC_FOR: [u64; 2] = [16, 20];
/// A halted CPU's held by WAIT when an NMI comes, and gets to it this long after the sync starts, whichever T state it was
/// in. (The ROM counts its way from there to the first line of characters so that no line's longer than another: only 12 does that.)
const WAIT_FOR: u64 = 12;

// `mem` has the ROM, 64K where RAM can be, the QS board's characters, nothing, and somewhere for writes to go.
const RAM: usize = 0x2000;
const QS: usize = 0x12000;
const VOID: usize = 0x12400;
const SINK: usize = 0x12800;

const PAPER: u32 = rgb(238, 238, 238);
const INK: u32 = rgb(0, 0, 0);

/// What's fitted.
#[derive(Clone, Copy, PartialEq)]
pub struct Fitted {
    /// K of memory: 1, 2, 16, 32, 48 or 64.
    pub ram: u8,
    /// Pattern fetches reach RAM.
    pub wrx: bool,
    /// 0 none, 1 a CHR$128 board, 2 a QS one.
    pub characters: u8,
    pub printer: bool,
    pub zonx: bool,
    pub joystick: bool,
}
crate::sync_fields!(Fitted { ram, wrx, characters, printer, zonx, joystick });

pub struct Bus {
    pub now: u64,
    /// When something other than the CPU next has something to do.
    next: u64,
    pub mem: Vec<u8>,
    pub rom_size: usize,
    reads: [u32; 64],
    fetches: [u32; 64],
    writes: [u32; 64],
    pub fitted: Fitted,
    /// It's a ZX80: no NMIs, and lines only have syncs after interrupts.
    pub zx80: bool,
    pub sixty: bool,
    pub basic: Arc<Basic>,

    pub halted: bool,
    /// What was last on the address bus: A6 is the interrupt line.
    last: u16,
    character: u8,
    pending: bool,
    /// Which line of the characters.
    pub row: u8,
    pub hsync: bool,
    h_next: u64,
    pub vsync: bool,
    pub nmi_on: bool,
    nmi: bool,

    sync: bool,
    sync_at: u64,
    frame_sync: bool,
    line_start: u64,
    /// The last sync that came too soon.
    odd: u64,
    pub line: u32,
    drawn: u64,
    tv_next: u64,
    /// A byte a dot, 1 for ink: the frame so far, over the last one.
    raster: Vec<u8>,
    pub picture: Picture,

    pub sound: Sound,
    sound_at: u64,
    pub psg: Psg,
    tape_level: f32,
    tape_next: u64,
    pub tape_sound: bool,

    pub deck: Deck,
    /// Reads of the tape port one after another, faster than any keyboard needs.
    dense: u32,
    read_at: u64,
    pub listening: bool,
    pub saving: bool,

    pub printer: ZxPrinter,
    pub printed: Printer,
    pub input: Input,
    pub typist: Typist,
    tick_next: u64,
    /// The ROM's waiting for a key, and how many it's had.
    pub waiting: bool,
    pub taken: u32,
    pub watch: Option<Box<Watch>>,
}

/// Eight dots for each pattern.
static DOTS: [[u8; 8]; 256] = {
    let mut t = [[0; 8]; 256];
    let mut i = 0;
    while i < 2048 {
        t[i / 8][i % 8] = (i / 8 >> (7 - i % 8) & 1) as u8;
        i += 1;
    }
    t
};

impl Bus {
    pub fn new(fitted: Fitted, zx80: bool, sixty: bool, basic: Arc<Basic>) -> Bus {
        // A dot's 1/6.5 µs. Square ones would be at 7.375 MHz with 625 lines, and 6.136 with 525.
        let (height, aspect) = if sixty { (240, 0.944) } else { (288, 1.135) };
        let mut b = Bus {
            now: 0, next: 0, mem: vec![0; SINK + 1024], rom_size: 0x2000, reads: [0; 64], fetches: [0; 64], writes: [0; 64], fitted, zx80, sixty, basic,
            halted: false, last: 0, character: 0, pending: false, row: 0, hsync: false, h_next: SYNC_AT, vsync: false, nmi_on: false, nmi: false,
            sync: false, sync_at: 0, frame_sync: false, line_start: 0, odd: 0, line: 0, drawn: 0, tv_next: LINE_MAX, raster: vec![0; WIDTH * height], picture: Picture::new(WIDTH, height, aspect),
            sound: Sound::default(), sound_at: 0, psg: Psg::default(), tape_level: 0.0, tape_next: u64::MAX, tape_sound: true,
            deck: Deck::default(), dense: 0, read_at: 0, listening: false, saving: false,
            printer: ZxPrinter::default(), printed: Printer::default(), input: Default::default(), typist: Typist::default(), tick_next: 0, waiting: false, taken: 0, watch: None,
        };
        b.mem[VOID..SINK].fill(0xFF);
        // (The ZON X-81 has one loudspeaker.)
        b.psg.stereo = false;
        b
    }

    pub fn set_rom(&mut self, rom: &[u8]) {
        self.rom_size = rom.len();
        self.mem[..rom.len()].copy_from_slice(rom);
        self.remap();
        // A QS board's characters start as the ROM's, or there'd be nothing to read until some were made.
        for at in [QS, QS + 512] {
            self.mem[at..at + 512].copy_from_slice(&rom[rom.len() - 512..]);
        }
    }
    pub fn rom(&self) -> &[u8] {
        &self.mem[..self.rom_size]
    }
    pub fn forget(&mut self) {
        self.mem[RAM..QS].fill(0);
    }

    pub fn reset(&mut self) {
        (self.halted, self.last, self.pending, self.row, self.nmi_on, self.nmi) = (false, 0, false, 0, false, false);
        self.set_vsync(false);
        self.psg.reset();
        self.printer = ZxPrinter::default();
        self.deck.set_motor(self.now, false);
        (self.listening, self.saving, self.waiting, self.dense) = (false, false, false, 0);
        self.typist = Typist::default();
    }

    // MARK: Memory

    /// Where each 1K of the address space is in `mem`.
    pub fn remap(&mut self) {
        let k = self.fitted.ram as usize;
        for p in 0..64usize {
            let a = p << 10;
            let low = 0x4000 | a & 0x3FFF;
            // What's too small to fill its 16K comes round again, and M1 finds the display file above 48K whatever's there.
            let ram = match (a >> 14, k) {
                (1 | 3, ..=16) => Some(0x4000 | a & 0x3FFF & (k * 1024 - 1)),
                (3, 32) => Some(low),
                (1, _) | (2, 32..) | (3, 48..) => Some(a),
                (0, _) if a >= 0x2000 && (k == 64 || self.fitted.characters == 1) => Some(a),
                _ => None,
            };
            let at = if self.fitted.characters == 2 && a == 0x8400 { QS } else { ram.map_or(a & (self.rom_size - 1), |r| RAM + r) };
            self.reads[p] = at as u32;
            self.fetches[p] = if a >= 0xC000 && k > 16 { RAM + low } else { at } as u32;
            self.writes[p] = if at < RAM { SINK } else { at } as u32;
        }
    }
    #[inline(always)]
    pub fn peek(&self, a: u16) -> u8 {
        self.mem[self.reads[a as usize >> 10] as usize + (a as usize & 0x3FF)]
    }
    pub fn word(&self, a: u16) -> u16 {
        u16::from_le_bytes([self.peek(a), self.peek(a.wrapping_add(1))])
    }
    #[inline(always)]
    pub fn poke(&mut self, a: u16, v: u8) {
        self.mem[self.writes[a as usize >> 10] as usize + (a as usize & 0x3FF)] = v;
    }
    pub fn poke_word(&mut self, a: u16, v: u16) {
        self.poke(a, v as u8);
        self.poke(a.wrapping_add(1), (v >> 8) as u8);
    }
    pub fn is_rom(&self, a: u16) -> bool {
        self.reads[a as usize >> 10] < RAM as u32
    }
    pub fn is_qs(&self, a: u16) -> bool {
        self.reads[a as usize >> 10] == QS as u32
    }
    /// How far up the ROM finds memory: it only looks as far as 32K.
    pub fn top(&self) -> u16 {
        0x4000 + self.fitted.ram.min(16) as u16 * 1024
    }

    // MARK: Time

    #[inline(always)]
    fn advance(&mut self, t: u64) {
        self.now += t;
        if self.now >= self.next {
            self.events();
        }
    }
    fn schedule(&mut self) {
        self.next = self.h_next.min(self.tv_next).min(self.tick_next).min(self.tape_next);
    }
    #[inline(never)]
    fn events(&mut self) {
        self.schedule();
        while self.next <= self.now {
            let at = self.next;
            if at == self.h_next {
                self.toggle_hsync(at);
            } else if at == self.tv_next {
                if self.sync && !self.frame_sync && at == self.sync_at + FRAME_SYNC {
                    self.frame_sync = true;
                    if self.line >= LINES_MIN {
                        self.end_frame();
                    }
                } else {
                    self.new_line(at);
                }
                self.tune();
            } else if at == self.tick_next {
                self.tick(at);
            } else {
                self.hear(at);
            }
            self.schedule();
        }
    }

    fn toggle_hsync(&mut self, at: u64) {
        self.hsync = !self.hsync;
        if self.hsync {
            self.h_next = at + SYNC_FOR[self.zx80 as usize];
            self.row = if self.vsync { 0 } else { (self.row + 1) & 7 };
            self.nmi |= self.nmi_on;
        } else {
            self.h_next = if self.zx80 { u64::MAX } else { at + LINE - SYNC_FOR[0] };
        }
        self.sync_changed(at);
    }
    fn set_vsync(&mut self, on: bool) {
        if on == self.vsync {
            return;
        }
        self.vsync = on;
        if on {
            self.row = 0;
        }
        // (The same pin's the tape's MIC.)
        self.deck.write(self.now, !on);
        self.sync_changed(self.now);
        self.schedule();
    }

    // MARK: The television

    fn sync_changed(&mut self, at: u64) {
        let s = self.hsync || self.vsync;
        if s == self.sync {
            return;
        }
        self.paint(at);
        self.sync = s;
        if s {
            (self.sync_at, self.frame_sync) = (at, false);
            if at - self.line_start >= LINE_MIN {
                self.new_line(at);
            } else if (LINE - 7..LINE + 7).contains(&(at - self.odd)) {
                // Two at the right rate, but not where they were looked for: it falls into step.
                (self.line_start, self.drawn) = (at, at);
            } else {
                self.odd = at;
            }
        }
        self.tune();
    }
    /// When the television next does something of its own accord.
    fn tune(&mut self) {
        self.tv_next = self.line_start + LINE_MAX;
        if self.sync && !self.frame_sync {
            self.tv_next = self.tv_next.min(self.sync_at + FRAME_SYNC);
        }
    }
    fn new_line(&mut self, at: u64) {
        self.paint(at);
        (self.line_start, self.drawn) = (at, at);
        self.line += 1;
        if self.line >= LINES_MAX[self.sixty as usize] {
            self.end_frame();
        }
    }
    fn end_frame(&mut self) {
        self.line = 0;
        self.picture.number += 1;
        self.picture.ready = true;
        self.develop();
        self.sound_to(self.now);
    }
    /// The raster as the picture.
    fn develop(&mut self) {
        for (p, d) in self.picture.pixels.iter_mut().zip(&self.raster) {
            *p = if *d != 0 { INK } else { PAPER };
        }
    }
    /// Draws up to where the beam is.
    pub fn compose(&mut self) {
        self.paint(self.now);
        self.develop();
    }

    /// The row of the raster the beam's on.
    #[inline(always)]
    fn raster_row(&self) -> Option<usize> {
        let y = self.line as i64 - TOP[self.sixty as usize];
        (y >= 0 && (y as usize) < self.picture.height).then(|| y as usize * WIDTH)
    }
    /// Plain signal up to now: white, or sync's black.
    fn paint(&mut self, to: u64) {
        if to <= self.drawn {
            return;
        }
        if let Some(r) = self.raster_row() {
            let x = |t: u64| ((t as i64 - self.line_start as i64 - LEFT) * 2).clamp(0, WIDTH as i64) as usize;
            let (from, to) = (x(self.drawn), x(to));
            self.raster[r + from..r + to].fill((self.sync && self.drawn < self.sync_at + FADES) as u8);
        }
        self.drawn = to;
    }
    /// A character, with the refresh address on the bus.
    #[inline(always)]
    fn draw(&mut self, ir: u16) {
        self.pending = false;
        let (c, i) = (self.character as u16, ir >> 8);
        let board = self.fitted.characters;
        // The ULA drives the bottom nine lines of the ROM (and of a character board there); anything else sees all of IR.
        let p = if i < 0x20 || i < 0x40 && (board == 1 || self.fitted.ram < 64) {
            let at = (c & 63) << 3 | self.row as u16;
            if board == 2 && i >> 1 == 0xF {
                self.mem[QS + ((c & 0x80) << 2 | at) as usize]
            } else if board == 1 && i & 1 != 0 {
                self.peek((i & 0xFE) << 8 | (c & 0x80) << 2 | at)
            } else {
                self.peek((i & 0xFE) << 8 | at)
            }
        } else if self.fitted.wrx {
            self.peek(ir)
        } else {
            0xFF
        };
        let p = if c & 0x80 != 0 { !p } else { p };
        if self.sync {
            return;
        }
        self.paint(self.now);
        if let Some(r) = self.raster_row() {
            let x = (self.now as i64 - self.line_start as i64 - LEFT) * 2;
            let d = &DOTS[p as usize];
            if x >= 0 && x as usize + 8 <= WIDTH {
                self.raster[r + x as usize..][..8].copy_from_slice(d);
            } else {
                for (k, v) in d.iter().enumerate() {
                    if (0..WIDTH as i64).contains(&(x + k as i64)) {
                        self.raster[r + (x + k as i64) as usize] = *v;
                    }
                }
            }
        }
        self.drawn = self.now + 4;
    }

    // MARK: Sound, tape and keys

    pub fn sound_to(&mut self, now: u64) {
        // 8 of the chip's clocks, which are half the CPU's; or often enough for a tape.
        let step = if self.fitted.zonx { 16 } else { 64 };
        while self.sound_at + step <= now {
            self.sound_at += step;
            let (l, r) = if self.fitted.zonx { self.psg.tick() } else { (0.0, 0.0) };
            self.sound.add(l * 0.5 + self.tape_level, r * 0.5 + self.tape_level, step as f32, OUTPUT_RATE / HZ as f64);
        }
        for i in 0..3 {
            self.sound.levels[i] = self.sound.levels[i].max(std::mem::take(&mut self.psg.levels[i]));
        }
        self.sound.levels[3] = self.sound.levels[3].max(self.tape_level * 4.0);
    }
    /// While a tape's going round, it's listened to this often.
    fn hear(&mut self, at: u64) {
        self.sound_to(at);
        self.deck.run(self.now);
        let recording = self.deck.recording && self.deck.motor;
        let on = if recording { self.deck.output() } else { self.deck.running() && self.deck.level };
        self.tape_level = if on && self.tape_sound { 0.1 } else { 0.0 };
        self.tape_next = if recording || self.deck.running() { at + 64 } else { u64::MAX };
    }
    /// Runs the tape while a program's listening to it, or saving: these machines can't, so a person would.
    pub fn motor(&mut self) {
        let on = if self.deck.recording { self.saving } else { self.listening };
        if on != self.deck.motor {
            self.deck.set_motor(self.now, on);
            self.tape_next = self.now;
            self.schedule();
        }
    }
    /// The ROM's starting to save. The first thing on a tape should be high, as that's how it'll play back.
    pub fn begin_saving(&mut self) {
        self.saving = true;
        self.deck.write(self.now, true);
        self.motor();
        self.deck.write(self.now, !self.vsync);
    }

    /// Fifty times a second, or sixty.
    fn tick(&mut self, at: u64) {
        self.tick_next = at + HZ / if self.sixty { 60 } else { 50 };
        if self.listening && self.now - self.read_at > 100_000 {
            self.listening = false;
        }
        self.motor();
        let mut t = std::mem::take(&mut self.typist);
        t.next(self);
        self.typist = t;
    }

    fn keyboard(&mut self, port: u16) -> u8 {
        self.deck.run(self.now);
        if self.now - self.read_at < 2000 && !self.saving {
            self.dense += 1;
            if self.dense > 300 {
                self.deck.heard += 1;
                if !self.listening {
                    self.listening = true;
                    self.motor();
                }
            }
        } else {
            self.dense = 0;
        }
        self.read_at = self.now;
        let mut rows = self.typist.rows;
        for (r, k) in rows.iter_mut().zip(&self.input) {
            *r |= k;
        }
        let joy = self.input[8];
        if self.fitted.joystick && joy != 0 {
            // Up, down, left, right and fire are 7, 6, 5, 8 and 0.
            for (bit, key) in [(0, 0x43), (1, 0x44), (2, 0x34), (3, 0x42), (4, 0x40), (5, 0x40)] {
                if joy >> bit & 1 != 0 {
                    rows[key as usize >> 4] |= 1 << (key & 7);
                }
            }
        }
        let down = (0..8).filter(|r| port >> (8 + r) & 1 == 0).fold(0, |v, r| v | rows[r]) & 31;
        // Bit 6 is the link for 50 Hz.
        !down & 0x1F | 0x20 | (!self.sixty as u8) << 6 | (self.deck.running() && self.deck.level) as u8 * 0x80
    }

    #[inline(never)]
    fn note(&mut self, a: u16, v: u8, was: u8, write: bool, io: bool) {
        if let Some(w) = &mut self.watch {
            w.note(a as u32, v as u32, was as u32, write, io);
        }
    }

    // MARK: State

    pub fn sync(&mut self, s: &mut State) {
        // (Drawn up to now, and heard, so that it's the same however it got here.)
        if !s.loading() {
            self.paint(self.now);
            self.sound_to(self.now);
        }
        self.fitted.sync(s);
        self.now.sync(s);
        self.rom_size.sync(s);
        s.bytes(&mut self.mem[..VOID]);
        self.halted.sync(s);
        self.last.sync(s);
        self.row.sync(s);
        self.hsync.sync(s);
        self.h_next.sync(s);
        self.vsync.sync(s);
        self.nmi_on.sync(s);
        self.nmi.sync(s);
        self.sync.sync(s);
        self.sync_at.sync(s);
        self.frame_sync.sync(s);
        self.line_start.sync(s);
        self.odd.sync(s);
        self.line.sync(s);
        self.drawn.sync(s);
        self.tv_next.sync(s);
        s.bytes(&mut self.raster);
        self.picture.number.sync(s);
        self.sound_at.sync(s);
        self.psg.sync(s);
        self.deck.sync(s);
        self.tape_next.sync(s);
        self.dense.sync(s);
        self.read_at.sync(s);
        self.listening.sync(s);
        self.saving.sync(s);
        self.printer.sync(s);
        self.input.sync(s);
        self.typist.sync(s);
        self.tick_next.sync(s);
        self.waiting.sync(s);
        self.taken.sync(s);
        if s.loading() {
            if !matches!(self.rom_size, 0x1000 | 0x2000) || !matches!(self.fitted.ram, 1 | 2 | 16 | 32 | 48 | 64) {
                s.fail();
                (self.rom_size, self.fitted.ram) = (0x2000, 16);
            }
            self.remap();
            self.schedule();
            (self.pending, self.picture.ready, self.tape_level) = (false, false, 0.0);
        }
    }
}

impl z80::Bus for Bus {
    #[inline(always)]
    fn fetch(&mut self, a: u16) -> u8 {
        self.advance(4);
        let v = self.mem[self.fetches[a as usize >> 10] as usize + (a as usize & 0x3FF)];
        if a & 0x8000 != 0 && v & 0x40 == 0 && !self.halted {
            (self.character, self.pending) = (v, true);
            return 0;
        }
        v
    }
    #[inline(always)]
    fn refresh(&mut self, ir: u16) {
        self.last = ir;
        if self.pending {
            self.draw(ir);
        }
    }
    #[inline(always)]
    fn read(&mut self, a: u16) -> u8 {
        let v = self.peek(a);
        self.last = a;
        if self.watch.is_some() {
            self.note(a, v, v, false, false);
        }
        self.advance(3);
        v
    }
    #[inline(always)]
    fn write(&mut self, a: u16, v: u8) {
        self.last = a;
        if self.watch.is_some() {
            self.note(a, v, self.peek(a), true, false);
        }
        self.poke(a, v);
        self.advance(3);
    }
    fn input(&mut self, port: u16) -> u8 {
        self.last = port;
        self.advance(3);
        let mut v = 0xFF;
        if port & 1 == 0 {
            v &= self.keyboard(port);
            if !self.nmi_on {
                self.set_vsync(true);
            }
        }
        if port & 4 == 0 && self.fitted.printer {
            v &= self.printer.read(self.now, &mut self.printed);
        }
        if self.watch.is_some() {
            self.note(port, v, v, false, true);
        }
        self.advance(1);
        v
    }
    fn output(&mut self, port: u16, v: u8) {
        self.last = port;
        self.advance(3);
        if self.watch.is_some() {
            self.note(port, v, v, true, true);
        }
        self.set_vsync(false);
        if !self.zx80 {
            if port & 2 == 0 {
                self.nmi_on = false;
            }
            if port & 1 == 0 {
                self.nmi |= self.hsync && !self.nmi_on;
                self.nmi_on = true;
            }
        }
        if port & 4 == 0 && self.fitted.printer {
            self.printer.write(self.now, v, &mut self.printed);
        }
        if self.fitted.zonx {
            match port & 0xEF {
                0xCF => self.psg.selected = v & 15,
                0x0F => {
                    self.sound_to(self.now);
                    self.psg.write(v);
                }
                _ => {}
            }
        }
        self.advance(1);
    }
    fn acknowledge(&mut self) -> u8 {
        self.advance(7);
        // This is what the line's counted from.
        if self.hsync {
            self.toggle_hsync(self.now);
        }
        self.h_next = self.now + SYNC_AT;
        self.schedule();
        0xFF
    }
    #[inline(always)]
    fn idle(&mut self, a: u16, t: u32) {
        self.last = a;
        self.advance(t as u64);
    }
    #[inline(always)]
    fn take_nmi(&mut self) -> bool {
        if !self.nmi {
            return false;
        }
        self.nmi = false;
        if self.halted && self.hsync {
            let over = self.h_next - SYNC_FOR[0] + WAIT_FOR;
            self.advance(over.saturating_sub(self.now));
        }
        true
    }
    #[inline(always)]
    fn interrupting(&self) -> bool {
        self.last & 0x40 == 0
    }
}
